#[path = "../../graph-core/tests/support/mod.rs"]
mod support;
use graph_core::*;
use serde_json::{Value, json};
use std::time::Duration;

#[tokio::test]
async fn browser_api_serves_ui_protects_commands_and_exports_complete_search() {
    let graph = support::start().await;
    let temp = tempfile::tempdir().unwrap();
    let engine = Engine::builder()
        .graph_base(format!("{}/v1.0", graph.mock.base))
        .download_root(temp.path())
        .build()
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let base = format!("http://{address}");
    let app = graph_web::router(graph_web::App::new(engine.clone(), address.port()));
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let http = reqwest::Client::new();
    let page = http.get(&base).send().await.unwrap();
    assert_eq!(page.status(), 200);
    assert!(page.text().await.unwrap().contains("Search your workspace"));
    assert_eq!(
        http.post(format!("{base}/api/connections"))
            .json(&json!({"access_token":"fake"}))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    let initial = http
        .get(format!("{base}/api/bootstrap"))
        .send()
        .await
        .unwrap();
    let cookie = initial.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let initial: Value = initial.json().await.unwrap();
    let client = reqwest::Client::builder()
        .default_headers({
            let mut headers = reqwest::header::HeaderMap::new();
            headers.insert("cookie", cookie.parse().unwrap());
            headers.insert(
                "x-fgb-csrf",
                initial["csrf"].as_str().unwrap().parse().unwrap(),
            );
            headers
        })
        .build()
        .unwrap();
    let rejected = client
        .post(format!("{base}/api/connections"))
        .header("Origin", "https://evil.example")
        .json(&json!({"access_token":"fake"}))
        .send()
        .await
        .unwrap();
    assert_eq!(rejected.status(), 403);
    let connection: Value = client
        .post(format!("{base}/api/connections"))
        .json(&json!({"access_token":"private-token","request_rate":100}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!connection.to_string().contains("private-token"));
    let request =
        json!({"connection_id":connection["id"],"query":"invoice","limits":{"request_rate":100}});
    let job: Value = client
        .post(format!("{base}/api/searches"))
        .json(&request)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = job["id"].as_str().unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if engine.job(id).unwrap().state.terminal() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let before = graph.mock.requests.lock().unwrap().len();
    let rows: Value = client
        .get(format!("{base}/api/jobs/{id}/results?offset=1&limit=1"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(rows["items"].as_array().unwrap().len(), 1);
    let export = client
        .get(format!("{base}/api/jobs/{id}/export"))
        .send()
        .await
        .unwrap();
    assert!(export.headers().contains_key("content-disposition"));
    let export: Value = export.json().await.unwrap();
    assert_eq!(export["items"].as_array().unwrap().len(), 4);
    assert_eq!(export["job"]["completion"], "exhausted");
    assert_eq!(graph.mock.requests.lock().unwrap().len(), before);
    assert!(!export.to_string().contains("DO-NOT-EXPORT"));
    let events = client
        .get(format!("{base}/api/events"))
        .send()
        .await
        .unwrap();
    assert!(
        events.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    assert_eq!(
        client
            .get(format!("{base}/api/jobs"))
            .header("Host", "evil.example")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    server.abort();
}
