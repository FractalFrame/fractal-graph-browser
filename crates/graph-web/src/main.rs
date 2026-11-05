use anyhow::{Result, bail};
use clap::Parser;
use graph_core::{ConnectionInput, DEFAULT_USER_AGENT, Engine};
use std::net::SocketAddr;

#[derive(Parser)]
#[command(about = "Local SharePoint and OneDrive search, browser and background downloader")]
struct Options {
    #[arg(long, default_value = "127.0.0.1:8787")]
    bind: SocketAddr,
    #[arg(long, env = "GRAPH_ACCESS_TOKEN", hide_env_values = true)]
    access_token: Option<String>,
    #[arg(long, default_value = DEFAULT_USER_AGENT)]
    user_agent: String,
    #[arg(long)]
    tenant_id: Option<String>,
    #[arg(long)]
    application: bool,
    #[arg(long)]
    region: Option<String>,
    #[arg(long, default_value_t = 4)]
    parallel_downloads: usize,
    #[arg(
        long,
        default_value = "https://graph.microsoft.com/v1.0",
        help = "Graph API base; loopback HTTP is supported for mock testing"
    )]
    graph_base_url: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    let options = Options::parse();
    if !options.bind.ip().is_loopback() {
        bail!("Bind to a loopback address; this application handles local bearer credentials");
    }
    let engine = Engine::builder()
        .graph_base(options.graph_base_url)
        .parallel_downloads(options.parallel_downloads)
        .build()?;
    if let Some(token) = options.access_token {
        engine.create_connection(ConnectionInput {
            access_token: Some(token),
            user_agent: Some(options.user_agent),
            tenant_id: options.tenant_id,
            token_kind: Some(
                if options.application {
                    "application"
                } else {
                    "delegated"
                }
                .into(),
            ),
            region: options.region,
            ..ConnectionInput::default()
        })?;
    }
    let listener = tokio::net::TcpListener::bind(options.bind).await?;
    let address = listener.local_addr()?;
    println!("Fractal Graph Browser: http://{address}");
    println!("Downloads: {}", engine.download_root().display());
    let app = graph_web::App::new(engine, address.port());
    axum::serve(listener, graph_web::router(app))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
