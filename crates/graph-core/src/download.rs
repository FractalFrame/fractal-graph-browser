use crate::{
    client::{RateLimiter, Result},
    engine::Context,
    operations, *,
};
use futures_util::{StreamExt, stream::FuturesUnordered};
use reqwest::Method;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
    path::{Component, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::io::AsyncWriteExt;

pub(crate) fn safe_name(name: &str) -> String {
    let mut name: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(120)
        .collect();
    name = name.trim_end_matches([' ', '.']).to_owned();
    if name.is_empty() || name == "." || name == ".." {
        name = "_".into();
    }
    let first = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    if ["CON", "PRN", "AUX", "NUL"].contains(&first.as_str())
        || (first.len() == 4
            && (first.starts_with("COM") || first.starts_with("LPT"))
            && matches!(first.as_bytes()[3], b'1'..=b'9'))
    {
        name.insert(0, '_');
    }
    name
}

fn reject_link(path: &Path) -> Result<()> {
    if let Ok(metadata) = std::fs::symlink_metadata(path) {
        let mut linked = metadata.file_type().is_symlink();
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            linked |= metadata.file_attributes() & 0x400 != 0;
        }
        if linked {
            return Err(GraphError::new(
                "unsafe_path",
                "Download path contains a filesystem link or junction",
            ));
        }
    }
    Ok(())
}

fn checked_directory(path: &Path) -> Result<()> {
    // Walk the existing ancestors before creating anything; never follow a
    // junction/symlink as part of the output hierarchy.
    let mut current = PathBuf::new();
    for component in path.components() {
        if matches!(component, Component::ParentDir) {
            return Err(GraphError::new(
                "unsafe_path",
                "Parent traversal in output path",
            ));
        }
        current.push(component);
        reject_link(&current)?;
        if !current.exists() {
            std::fs::create_dir(&current).map_err(GraphError::io)?;
        }
        if !current.is_dir() {
            return Err(GraphError::new(
                "io_error",
                "Output directory is obstructed by a file",
            ));
        }
    }
    Ok(())
}

fn unique_child(parent: &Path, item: &Item, used: &mut HashMap<String, String>) -> PathBuf {
    let name = safe_name(&item.name);
    let key = format!("{}|{}", parent.display(), name.to_lowercase());
    if !used.contains_key(&key) {
        used.insert(key, item.key.clone());
        return parent.join(name);
    }
    let mut hash = DefaultHasher::new();
    item.key.hash(&mut hash);
    let suffix = format!("{:08x}", hash.finish());
    let path = Path::new(&name);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(&name);
    let extension = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| format!(".{s}"))
        .unwrap_or_default();
    let mut counter = 0;
    loop {
        let name = format!("{stem}--{suffix}-{counter}{extension}");
        let key = format!("{}|{}", parent.display(), name.to_lowercase());
        if let std::collections::hash_map::Entry::Vacant(entry) = used.entry(key) {
            entry.insert(item.key.clone());
            return parent.join(name);
        }
        counter += 1;
    }
}

struct Budget {
    written: AtomicU64,
    bandwidth: RateLimiter,
    options: DownloadOptions,
}

pub(crate) async fn download(context: &Context, request: &DownloadRequest) -> Result<String> {
    let root_item = operations::resolve(context, &request.resource).await?;
    if !matches!(root_item.kind.as_str(), "file" | "folder" | "drive") {
        return Err(GraphError::new(
            "invalid_input",
            "Download a file, folder or document library; open a site to choose its library",
        ));
    }
    checked_directory(&context.engine.inner.download_root)?;
    let root_name = if root_item.kind == "file" {
        Path::new(&root_item.name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&root_item.name)
    } else {
        &root_item.name
    };
    let base = safe_name(root_name);
    let mut counter = 0;
    let root = loop {
        let name = if counter == 0 {
            base.clone()
        } else {
            format!("{base}--{}-{counter}", &context.info().id[..8])
        };
        let path = context.engine.inner.download_root.join(name);
        match std::fs::create_dir(&path) {
            Ok(()) => break path,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => counter += 1,
            Err(error) => return Err(GraphError::io(error)),
        }
    };
    context.update(|i| {
        i.output_path = Some(root.to_string_lossy().into_owned());
        i.resource = Some(root_item.clone());
        i.message = "Enumerating selected items".into();
    });
    let mut folders = VecDeque::new();
    let mut files = VecDeque::new();
    let mut visited = HashSet::new();
    let mut queued = HashSet::new();
    let mut names = HashMap::new();
    let mut limited = false;
    if root_item.kind == "file" {
        files.push_back((root_item.clone(), root.join(safe_name(&root_item.name))));
        context.push(root_item)?;
    } else {
        folders.push_back((root_item, root.clone()));
    }
    while let Some((folder, directory)) = folders.pop_front() {
        if !visited.insert(folder.key.clone()) {
            continue;
        }
        checked_directory(&directory)?;
        let children = match operations::children(context, &folder).await {
            Ok(children) => children,
            Err(error) => {
                context.failure(folder.name, error.to_string(), false);
                continue;
            }
        };
        for item in children {
            if item.remote {
                context.failure(item.name, "Shortcut to another location was skipped; open it explicitly to download its target", true);
                continue;
            }
            let target = unique_child(&directory, &item, &mut names);
            if item.kind == "folder" {
                context.push(item.clone())?;
                folders.push_back((item, target));
            } else if item.kind == "file" {
                if !queued.insert(item.key.clone()) {
                    continue;
                }
                if request
                    .options
                    .max_files
                    .is_some_and(|max| files.len() >= max)
                {
                    limited = true;
                    break;
                }
                context.push(item.clone())?;
                files.push_back((item, target));
            } else {
                context.failure(
                    item.name,
                    "This resource has no downloadable file stream",
                    true,
                );
            }
        }
        if limited {
            break;
        }
    }
    context.update(|i| {
        i.files_discovered = files.len();
        i.message = "Downloading selected files".into();
    });
    let budget = Arc::new(Budget {
        written: AtomicU64::new(0),
        bandwidth: RateLimiter::new(),
        options: request.options.clone(),
    });
    let mut pending = FuturesUnordered::new();
    loop {
        while pending.len() < request.options.parallel {
            let Some((item, path)) = files.pop_front() else {
                break;
            };
            pending.push(transfer(context.clone(), item, path, budget.clone()));
        }
        let Some(result) = pending.next().await else {
            break;
        };
        if let Err(error) = result {
            if matches!(error.code.as_str(), "user_limited" | "cancelled") {
                return Err(error);
            }
        }
    }
    if limited {
        return Err(GraphError::new(
            "user_limited",
            "File-count limit reached; admitted files were downloaded",
        ));
    }
    let info = context.info();
    if info.files_failed > 0 || info.files_skipped > 0 {
        return Err(GraphError::new(
            "partial",
            format!(
                "{} completed, {} failed, {} skipped",
                info.files_done, info.files_failed, info.files_skipped
            ),
        ));
    }
    Ok("downloaded".into())
}

async fn transfer(context: Context, item: Item, path: PathBuf, budget: Arc<Budget>) -> Result<()> {
    let _permit = context
        .engine
        .inner
        .download_slots
        .acquire()
        .await
        .map_err(|_| GraphError::new("cancelled", "Download queue closed"))?;
    let result = async {
        let parent = path
            .parent()
            .ok_or_else(|| GraphError::new("unsafe_path", "Invalid download destination"))?;
        checked_directory(parent)?;
        reject_link(&path)?;
        if path.exists() {
            return Err(GraphError::new("io_error", "Destination already exists"));
        }
        let reference = &item.reference;
        let drive = reference
            .drive_id
            .as_deref()
            .ok_or_else(|| GraphError::new("unresolved_item", "File has no drive ID"))?;
        let id = reference
            .item_id
            .as_deref()
            .ok_or_else(|| GraphError::new("unresolved_item", "File has no item ID"))?;
        let url = context
            .client()
            .endpoint(&["drives", drive, "items", id, "content"]);
        let mut last = GraphError::new("download_error", "Transfer failed");
        for attempt in 0..3 {
            let part = tempfile::Builder::new()
                .prefix(".")
                .suffix(".part")
                .tempfile_in(parent)
                .map_err(GraphError::io)?;
            let mut file = tokio::fs::File::from_std(part.reopen().map_err(GraphError::io)?);
            let outcome = async {
                let response = context.response(Method::GET, url.clone(), None).await?;
                let response = context
                    .client()
                    .content(&context.connection, response)
                    .await?;
                let expected = response.content_length();
                let mut stream = response.bytes_stream();
                let mut received = 0u64;
                let mut progress = Instant::now();
                while let Some(chunk) = stream.next().await {
                    let chunk = chunk.map_err(|_| {
                        GraphError::new("network_error", "File transfer was interrupted")
                    })?;
                    {
                        let mut data = context.job.data.lock().unwrap();
                        data.info.bytes += chunk.len() as u64;
                    }
                    for bytes in chunk.chunks(64 * 1024) {
                        if let Some(rate) = budget.options.bandwidth {
                            budget.bandwidth.wait(rate as f64, bytes.len()).await;
                        }
                        let length = bytes.len() as u64;
                        budget
                            .written
                            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                                used.checked_add(length).filter(|total| {
                                    budget.options.max_bytes.is_none_or(|max| *total <= max)
                                })
                            })
                            .map_err(|_| {
                                GraphError::new("user_limited", "Total download byte limit reached")
                            })?;
                        file.write_all(bytes).await.map_err(GraphError::io)?;
                        received += length;
                    }
                    if progress.elapsed() >= Duration::from_millis(200) {
                        context.update(|i| {
                            i.message = format!(
                                "Downloading {} · {} files complete",
                                item.name, i.files_done
                            )
                        });
                        progress = Instant::now();
                    }
                }
                if expected.is_some_and(|expected| received != expected)
                    || item.size.is_some_and(|size| received != size)
                {
                    return Err(GraphError::new(
                        "download_error",
                        "File size changed or the transfer was incomplete",
                    ));
                }
                file.flush().await.map_err(GraphError::io)?;
                Ok(received)
            }
            .await;
            drop(file);
            match outcome {
                Ok(received) => {
                    reject_link(parent)?;
                    reject_link(&path)?;
                    part.persist_noclobber(&path)
                        .map_err(|error| GraphError::io(error.error))?;
                    context.update(|i| {
                        i.files_done += 1;
                        i.saved_bytes += received;
                    });
                    return Ok(());
                }
                Err(error) => {
                    last = error;
                    if !matches!(last.code.as_str(), "network_error" | "download_error")
                        || attempt == 2
                    {
                        break;
                    }
                    // A retry obtains a fresh Graph-issued content location and
                    // starts a new temporary file; it never appends blindly.
                    tokio::time::sleep(Duration::from_millis(250 << attempt)).await;
                }
            }
        }
        Err(last)
    }
    .await;
    if let Err(error) = &result {
        context.failure(item.name, error.to_string(), false);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_names_cannot_become_paths_or_devices() {
        for source in ["..", ".", "CON", "LPT1.txt", "a/b\\c:d", "trailing. "] {
            let name = safe_name(source);
            assert!(!name.contains(['/', '\\', ':']));
            assert!(!name.ends_with(['.', ' ']));
            assert_ne!(name.to_uppercase(), "CON");
            assert_ne!(name.to_uppercase(), "LPT1.TXT");
        }
    }
    #[test]
    fn existing_output_is_never_reused_as_a_job_root() {
        let temp = tempfile::tempdir().unwrap();
        let obstruction = temp.path().join("file");
        std::fs::write(&obstruction, b"keep").unwrap();
        assert!(checked_directory(&obstruction.join("nested")).is_err());
        assert_eq!(std::fs::read(obstruction).unwrap(), b"keep");
    }
}
