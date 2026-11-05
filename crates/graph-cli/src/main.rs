use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};
use graph_core::*;
use std::{path::PathBuf, time::Duration};

#[derive(Parser)]
#[command(
    about = "Search, browse and download Microsoft Graph files using a supplied bearer token"
)]
struct Cli {
    #[arg(
        long,
        env = "GRAPH_ACCESS_TOKEN",
        global = true,
        hide_env_values = true
    )]
    access_token: Option<String>,
    #[arg(long, global = true, default_value = DEFAULT_USER_AGENT)]
    user_agent: String,
    #[arg(long, global = true)]
    tenant_id: Option<String>,
    #[arg(long, global = true)]
    application: bool,
    #[arg(long, global = true)]
    region: Option<String>,
    #[arg(
        long,
        global = true,
        default_value = "https://graph.microsoft.com/v1.0",
        help = "Graph API base; loopback HTTP is supported for mock testing"
    )]
    graph_base_url: String,
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    Search(Search),
    Sites(Search),
    List(List),
    Properties(Resource),
    Download(Download),
}
#[derive(Args)]
struct LimitArgs {
    #[arg(long, default_value_t = 2.0)]
    request_rate: f64,
    #[arg(long)]
    max_results: Option<usize>,
    #[arg(long)]
    max_seconds: Option<u64>,
}
impl LimitArgs {
    fn limits(&self) -> Limits {
        Limits {
            request_rate: self.request_rate,
            max_results: self.max_results,
            max_seconds: self.max_seconds,
        }
    }
}
#[derive(Args)]
struct Search {
    #[arg(long)]
    query: String,
    #[arg(long)]
    site: Option<String>,
    #[arg(long)]
    site_id: Option<String>,
    #[arg(long, default_value_t = 200)]
    page_size: usize,
    #[arg(long)]
    export: Option<PathBuf>,
    #[command(flatten)]
    limits: LimitArgs,
}
#[derive(Args)]
struct Resource {
    #[arg(long)]
    site: Option<String>,
    #[arg(long)]
    site_id: Option<String>,
    #[arg(long)]
    drive_id: Option<String>,
    #[arg(long)]
    item_id: Option<String>,
    #[arg(long)]
    user_id: Option<String>,
    #[arg(long)]
    path: Option<String>,
    #[arg(
        long,
        help = "Open the delegated user's OneDrive (default without other IDs)"
    )]
    me: bool,
}
impl Resource {
    fn reference(&self) -> ResourceRef {
        let kind = if self.item_id.is_some() || self.path.is_some() {
            ResourceKind::Item
        } else if self.drive_id.is_some() {
            ResourceKind::Drive
        } else if self.site_id.is_some() || self.site.is_some() {
            ResourceKind::Site
        } else if self.user_id.is_some() {
            ResourceKind::User
        } else {
            ResourceKind::Me
        };
        ResourceRef {
            kind,
            site_url: self.site.clone(),
            site_id: self.site_id.clone(),
            drive_id: self.drive_id.clone(),
            item_id: self.item_id.clone(),
            user_id: self.user_id.clone(),
            path: self.path.clone(),
            ..ResourceRef::default()
        }
    }
}
#[derive(Args)]
struct List {
    #[command(flatten)]
    resource: Resource,
    #[command(flatten)]
    limits: LimitArgs,
    #[arg(long)]
    export: Option<PathBuf>,
}
#[derive(Args)]
struct Download {
    #[command(flatten)]
    resource: Resource,
    #[command(flatten)]
    limits: LimitArgs,
    #[arg(long, default_value_t = 4)]
    parallel: usize,
    #[arg(long, value_parser = parse_bytes, help = "Aggregate transfer cap, e.g. 8MiB/s")]
    bandwidth: Option<u64>,
    #[arg(long)]
    max_files: Option<usize>,
    #[arg(long, value_parser = parse_bytes)]
    max_bytes: Option<u64>,
}
fn parse_bytes(input: &str) -> std::result::Result<u64, String> {
    let input = input.trim().trim_end_matches("/s").to_ascii_lowercase();
    let (number, multiplier) = [
        ("gib", 1024f64.powi(3)),
        ("mib", 1024f64.powi(2)),
        ("kib", 1024f64),
        ("gb", 1e9),
        ("mb", 1e6),
        ("kb", 1e3),
        ("b", 1.0),
    ]
    .into_iter()
    .find_map(|(suffix, multiplier)| {
        input
            .strip_suffix(suffix)
            .map(|number| (number, multiplier))
    })
    .unwrap_or((&input, 1.0));
    let value = number
        .parse::<f64>()
        .map_err(|_| "Use a positive number with optional KiB/MiB/GiB suffix")?
        * multiplier;
    if !value.is_finite() || value < 1.0 || value >= u64::MAX as f64 {
        return Err("Invalid byte limit".into());
    }
    Ok(value as u64)
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let engine = Engine::builder().graph_base(cli.graph_base_url).build()?;
    let connection = engine.create_connection(ConnectionInput {
        access_token: Some(
            cli.access_token
                .context("Supply --access-token or GRAPH_ACCESS_TOKEN")?,
        ),
        user_agent: Some(cli.user_agent),
        tenant_id: cli.tenant_id,
        token_kind: Some(
            if cli.application {
                "application"
            } else {
                "delegated"
            }
            .into(),
        ),
        region: cli.region,
        ..ConnectionInput::default()
    })?;
    let sites = matches!(&cli.command, Command::Sites(_));
    let (job, export) = match cli.command {
        Command::Search(request) | Command::Sites(request) => {
            let target = if sites { "site" } else { "driveItem" };
            let scope =
                (request.site.is_some() || request.site_id.is_some()).then_some(ResourceRef {
                    kind: ResourceKind::Site,
                    site_url: request.site,
                    site_id: request.site_id,
                    ..ResourceRef::default()
                });
            let job = engine.search(SearchRequest {
                connection_id: connection.id,
                query: request.query,
                target: target.into(),
                scope,
                limits: request.limits.limits(),
                page_size: request.page_size,
            })?;
            (job, request.export)
        }
        Command::List(request) => (
            engine.browse(BrowseRequest {
                connection_id: connection.id,
                resource: request.resource.reference(),
                limits: request.limits.limits(),
            })?,
            request.export,
        ),
        Command::Properties(resource) => {
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &engine
                        .properties(&connection.id, resource.reference())
                        .await?
                )?
            );
            return Ok(());
        }
        Command::Download(request) => (
            engine.download(DownloadRequest {
                connection_id: connection.id,
                resource: request.resource.reference(),
                options: DownloadOptions {
                    parallel: request.parallel,
                    bandwidth: request.bandwidth,
                    max_files: request.max_files,
                    max_bytes: request.max_bytes,
                    limits: request.limits.limits(),
                },
            })?,
            None,
        ),
    };
    let mut events = engine.subscribe();
    let result = loop {
        let status = engine.job(&job.id)?;
        if status.state.terminal() || status.state == JobState::AuthRequired {
            break status;
        }
        tokio::select! {
            _ = tokio::signal::ctrl_c() => { engine.cancel(&job.id)?; },
            _ = events.recv() => {},
            _ = tokio::time::sleep(Duration::from_secs(1)) => {},
        }
    };
    let output = serde_json::to_string_pretty(&engine.export(&job.id)?)?;
    if let Some(path) = export {
        tokio::fs::write(&path, &output)
            .await
            .with_context(|| format!("Cannot write {}", path.display()))?;
        eprintln!(
            "Exported {} results to {}",
            result.collected,
            path.display()
        );
    } else {
        println!("{output}");
    }
    eprintln!("{}", result.message);
    if result.state == JobState::AuthRequired {
        engine.cancel(&job.id)?;
        bail!("Replace the token and rerun the command; web jobs can resume in place");
    }
    if result.state != JobState::Completed && result.completion.as_deref() != Some("user_limited") {
        bail!("Operation ended with {:?}", result.state);
    }
    Ok(())
}
