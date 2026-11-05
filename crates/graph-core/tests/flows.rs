mod support;
use graph_core::*;
use std::time::Duration;

fn engine(server: &support::Server, root: &std::path::Path) -> Engine {
    Engine::builder()
        .graph_base(format!("{}/v1.0", server.mock.base))
        .download_root(root)
        .build()
        .unwrap()
}
fn connect(engine: &Engine, token: &str) -> ConnectionInfo {
    engine
        .create_connection(ConnectionInput {
            access_token: Some(token.into()),
            request_rate: Some(100.0),
            ..ConnectionInput::default()
        })
        .unwrap()
}
fn limits() -> Limits {
    Limits {
        request_rate: 100.0,
        max_seconds: Some(10),
        ..Limits::default()
    }
}
fn search(id: &str, query: &str) -> SearchRequest {
    SearchRequest {
        connection_id: id.into(),
        query: query.into(),
        target: "driveItem".into(),
        scope: None,
        limits: limits(),
        page_size: 2,
    }
}
fn reference(id: &str) -> ResourceRef {
    ResourceRef {
        drive_id: Some("d".into()),
        item_id: Some(id.into()),
        ..ResourceRef::default()
    }
}
async fn finished(engine: &Engine, id: &str) -> JobInfo {
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let job = engine.job(id).unwrap();
            if job.state.terminal() {
                return job;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn drains_search_pages_without_dedup_corrupting_offset_and_strips_signed_urls() {
    let server = support::start().await;
    let temp = tempfile::tempdir().unwrap();
    let engine = engine(&server, temp.path());
    let connection = connect(&engine, "test-token");
    let job = engine.search(search(&connection.id, "invoice")).unwrap();
    let result = finished(&engine, &job.id).await;
    assert_eq!(result.state, JobState::Completed);
    assert_eq!(result.collected, 4);
    assert_eq!(result.pages, 3);
    let offsets: Vec<_> = server
        .mock
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.path.ends_with("/search/query"))
        .map(|r| r.body["requests"][0]["from"].as_u64().unwrap())
        .collect();
    assert_eq!(offsets, [0, 2, 4]);
    let before = server.mock.requests.lock().unwrap().len();
    engine.results(&job.id, 2, 1).unwrap();
    assert_eq!(server.mock.requests.lock().unwrap().len(), before);
    let export = serde_json::to_string(&engine.export(&job.id).unwrap()).unwrap();
    assert!(!export.contains("DO-NOT-EXPORT"));
    assert!(!export.contains("test-token"));
    assert!(
        server
            .mock
            .requests
            .lock()
            .unwrap()
            .iter()
            .all(|request| request.agent == DEFAULT_USER_AGENT)
    );
    assert!(
        !server
            .mock
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|r| r.path.contains("/content"))
    );
}

#[tokio::test]
async fn manual_token_replacement_resumes_the_failed_page_and_preserves_collected_rows() {
    let server = support::start().await;
    let temp = tempfile::tempdir().unwrap();
    let engine = engine(&server, temp.path());
    let connection = connect(&engine, "expired");
    let job = engine.search(search(&connection.id, "invoice")).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if engine.job(&job.id).unwrap().state == JobState::AuthRequired {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(engine.job(&job.id).unwrap().collected, 2);
    engine
        .update_connection(
            &connection.id,
            ConnectionInput {
                access_token: Some("fresh".into()),
                ..ConnectionInput::default()
            },
        )
        .unwrap();
    engine.resume(&job.id).unwrap();
    assert_eq!(finished(&engine, &job.id).await.state, JobState::Completed);
    let requests = server.mock.requests.lock().unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.body["requests"][0]["from"] == 0)
            .count(),
        1
    );
    assert!(requests.iter().any(|r| r.auth == "Bearer fresh"));
}

#[tokio::test]
async fn user_limits_and_repeated_pages_are_partial_not_false_complete() {
    let server = support::start().await;
    let temp = tempfile::tempdir().unwrap();
    let engine = engine(&server, temp.path());
    let connection = connect(&engine, "test");
    let mut request = search(&connection.id, "invoice");
    request.limits.max_results = Some(1);
    let job = engine.search(request).unwrap();
    let result = finished(&engine, &job.id).await;
    assert_eq!(result.state, JobState::Partial);
    assert_eq!(result.completion.as_deref(), Some("user_limited"));
    assert_eq!(result.collected, 1);
    let job = engine.search(search(&connection.id, "repeat")).unwrap();
    let result = finished(&engine, &job.id).await;
    assert_eq!(result.state, JobState::Partial);
    assert_eq!(result.completion.as_deref(), Some("service_limited"));
}

#[tokio::test]
async fn folder_download_drains_children_preserves_empty_dirs_and_never_leaks_auth() {
    let server = support::start().await;
    let temp = tempfile::tempdir().unwrap();
    let engine = engine(&server, temp.path());
    let connection = connect(&engine, "private-token");
    let job = engine
        .download(DownloadRequest {
            connection_id: connection.id,
            resource: reference("root"),
            options: DownloadOptions {
                limits: limits(),
                ..DownloadOptions::default()
            },
        })
        .unwrap();
    let result = finished(&engine, &job.id).await;
    assert_eq!(
        result.state,
        JobState::Completed,
        "{} {:?}",
        result.message,
        result.errors
    );
    assert_eq!(result.files_done, 4);
    let root = std::path::PathBuf::from(result.output_path.unwrap());
    assert!(root.join("Empty folder").is_dir());
    assert_eq!(std::fs::read(root.join("Invoice.txt")).unwrap(), b"hello!");
    assert_eq!(std::fs::read(root.join("_CON.txt")).unwrap(), b"hello!");
    let files: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files.len(), 5);
    assert!(files.iter().all(|name| !name.ends_with(".part")));
    assert_eq!(
        files
            .iter()
            .filter(|name| name.starts_with("report"))
            .count(),
        2
    );
    let requests = server.mock.requests.lock().unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.path.starts_with("/blob/"))
            .count(),
        4
    );
    assert!(
        requests
            .iter()
            .filter(|r| r.path.starts_with("/blob/"))
            .all(|r| r.auth.is_empty())
    );
}

#[tokio::test]
async fn download_limits_cancel_cleanup_and_navigation_run_concurrently() {
    let server = support::start().await;
    let temp = tempfile::tempdir().unwrap();
    let engine = engine(&server, temp.path());
    let connection = connect(&engine, "test");
    let job = engine
        .download(DownloadRequest {
            connection_id: connection.id.clone(),
            resource: reference("slow"),
            options: DownloadOptions {
                bandwidth: Some(163840),
                limits: limits(),
                ..DownloadOptions::default()
            },
        })
        .unwrap();
    let browse = engine
        .browse(BrowseRequest {
            connection_id: connection.id.clone(),
            resource: ResourceRef {
                kind: ResourceKind::Me,
                ..ResourceRef::default()
            },
            limits: limits(),
        })
        .unwrap();
    assert_eq!(
        finished(&engine, &browse.id).await.state,
        JobState::Completed
    );
    assert!(!engine.job(&job.id).unwrap().state.terminal());
    engine.cancel(&job.id).unwrap();
    assert_eq!(finished(&engine, &job.id).await.state, JobState::Cancelled);
    let root = engine.job(&job.id).unwrap().output_path.unwrap();
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 0);
    let job = engine
        .download(DownloadRequest {
            connection_id: connection.id,
            resource: reference("a"),
            options: DownloadOptions {
                max_bytes: Some(3),
                limits: limits(),
                ..DownloadOptions::default()
            },
        })
        .unwrap();
    let result = finished(&engine, &job.id).await;
    assert_eq!(result.completion.as_deref(), Some("user_limited"));
    assert_eq!(result.files_done, 0);
}

#[tokio::test]
async fn throttle_is_retried_and_application_deep_paging_is_reported() {
    let server = support::start().await;
    let temp = tempfile::tempdir().unwrap();
    let engine = engine(&server, temp.path());
    let connection = connect(&engine, "test");
    let job = engine.search(search(&connection.id, "throttle")).unwrap();
    assert_eq!(finished(&engine, &job.id).await.state, JobState::Completed);
    engine
        .update_connection(
            &connection.id,
            ConnectionInput {
                token_kind: Some("application".into()),
                region: Some("EUR".into()),
                ..ConnectionInput::default()
            },
        )
        .unwrap();
    let job = engine.search(search(&connection.id, "appwide")).unwrap();
    let result = finished(&engine, &job.id).await;
    assert_eq!(result.completion.as_deref(), Some("service_limited"));
    assert_eq!(result.collected, 1500);
}

#[tokio::test]
async fn invalid_connection_updates_are_atomic_and_memory_limits_keep_partial_results() {
    let server = support::start().await;
    let temp = tempfile::tempdir().unwrap();
    let engine = Engine::builder()
        .graph_base(format!("{}/v1.0", server.mock.base))
        .download_root(temp.path())
        .memory_limits(5000, 5000)
        .build()
        .unwrap();
    let connection = connect(&engine, "test");
    assert!(
        engine
            .update_connection(
                &connection.id,
                ConnectionInput {
                    label: Some("changed".into()),
                    request_rate: Some(-1.0),
                    ..ConnectionInput::default()
                }
            )
            .is_err()
    );
    assert_eq!(engine.connections()[0].label, connection.label);
    let job = engine.search(search(&connection.id, "invoice")).unwrap();
    let result = finished(&engine, &job.id).await;
    assert_eq!(result.completion.as_deref(), Some("resource_limited"));
    assert!(result.collected > 0);
    engine.release(&job.id).unwrap();
    assert!(engine.job(&job.id).is_err());
}
