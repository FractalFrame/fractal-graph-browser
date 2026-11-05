//! Local synthetic fixture server for browser verification; never contacts Graph.
#[path = "../../graph-core/tests/support/mod.rs"]
mod support;
use clap::Parser;
use graph_core::*;
use std::net::SocketAddr;

#[derive(Parser)]
struct Options {
    #[arg(long, default_value = "127.0.0.1:0")]
    bind: SocketAddr,
}

#[tokio::main]
async fn main() {
    let options = Options::parse();
    assert!(
        options.bind.ip().is_loopback(),
        "Preview must bind to loopback"
    );
    let mock = support::start().await;
    let engine = Engine::builder()
        .graph_base(format!("{}/v1.0", mock.mock.base))
        .build()
        .unwrap();
    engine
        .create_connection(ConnectionInput {
            label: Some("Synthetic test workspace".into()),
            access_token: Some("synthetic-token".into()),
            request_rate: Some(100.0),
            ..ConnectionInput::default()
        })
        .unwrap();
    let listener = tokio::net::TcpListener::bind(options.bind).await.unwrap();
    let address = listener.local_addr().unwrap();
    println!("Synthetic browser test: http://{address}");
    axum::serve(
        listener,
        graph_web::router(graph_web::App::new(engine, address.port())),
    )
    .await
    .unwrap();
}
