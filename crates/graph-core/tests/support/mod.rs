#![allow(dead_code)]
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{OriginalUri, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::any,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Request {
    pub path: String,
    pub auth: String,
    pub agent: String,
    pub body: Value,
}
#[derive(Clone)]
pub struct Mock {
    pub base: String,
    pub requests: Arc<Mutex<Vec<Request>>>,
    pub throttled: Arc<AtomicUsize>,
}
pub struct Server {
    pub mock: Mock,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub async fn start() -> Server {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let mock = Mock {
        base,
        requests: Arc::new(Mutex::new(Vec::new())),
        throttled: Arc::new(AtomicUsize::new(0)),
    };
    let app = Router::new().fallback(any(handle)).with_state(mock.clone());
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    Server { mock, task }
}
pub fn item(id: &str, name: &str, folder: bool) -> Value {
    let mut value = json!({"id":id,"name":name,"size":6,"lastModifiedDateTime":"2026-11-05T10:00:00Z","webUrl":format!("https://example.sharepoint.com/sites/Test/Documents/{name}"),"parentReference":{"driveId":"d","id":"root","siteId":"s"},"eTag":"etag-1","@microsoft.graph.downloadUrl":"https://private.example/signed?token=DO-NOT-EXPORT"});
    value[if folder { "folder" } else { "file" }] = if folder {
        json!({"childCount":4})
    } else {
        json!({"mimeType":"text/plain"})
    };
    value
}
fn hit(value: Value) -> Value {
    json!({"hitId":format!("search-{}",value["id"].as_str().unwrap()),"rank":1,"summary":"<c0>Invoice</c0>","resource":value})
}
async fn handle(
    State(mock): State<Mock>,
    OriginalUri(uri): OriginalUri,
    method: Method,
    headers: HeaderMap,
    bytes: Bytes,
) -> Response {
    let path = uri.path().to_owned();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let agent = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    mock.requests.lock().unwrap().push(Request {
        path: uri.to_string(),
        auth: auth.clone(),
        agent,
        body: body.clone(),
    });
    if path.starts_with("/blob/") {
        assert!(auth.is_empty(), "Graph credentials reached content server");
        if path.ends_with("slow") {
            let stream = futures_util::stream::unfold(0, |count| async move {
                if count == 20 {
                    return None;
                }
                tokio::time::sleep(Duration::from_millis(40)).await;
                Some((Ok::<_, std::io::Error>(vec![b'x'; 8192]), count + 1))
            });
            return (
                [(header::CONTENT_LENGTH, "163840")],
                Body::from_stream(stream),
            )
                .into_response();
        }
        return (
            [(header::CONTENT_TYPE, "application/octet-stream")],
            "hello!",
        )
            .into_response();
    }
    if auth.is_empty() {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error":{"message":"Missing token"}})),
        )
            .into_response();
    }
    if path.ends_with("/search/query") && method == Method::POST {
        let query = body["requests"][0]["query"]["queryString"]
            .as_str()
            .unwrap_or("");
        let offset = body["requests"][0]["from"].as_u64().unwrap_or(0);
        if auth == "Bearer expired" && offset >= 2 {
            return (StatusCode::UNAUTHORIZED, Json(json!({"error":{"code":"InvalidAuthenticationToken","message":"Expired token"}}))).into_response();
        }
        if query == "throttle" && mock.throttled.fetch_add(1, Ordering::Relaxed) == 0 {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                [(header::RETRY_AFTER, "0")],
                Json(json!({"error":{"message":"Try later"}})),
            )
                .into_response();
        }
        let target = body["requests"][0]["entityTypes"][0]
            .as_str()
            .unwrap_or("driveItem");
        let (hits, more, total) = if target == "site" {
            (
                vec![hit(
                    json!({"@odata.type":"#microsoft.graph.site","id":"s","displayName":"Test site","webUrl":"https://example.sharepoint.com/sites/Test"}),
                )],
                false,
                1,
            )
        } else if query == "missing-parent" {
            let mut resource = item("a", "Invoice.txt", false);
            resource["parentReference"]
                .as_object_mut()
                .unwrap()
                .remove("id");
            (vec![hit(resource)], false, 1)
        } else if query == "preview" {
            (
                (0..180)
                    .map(|index| {
                        let prefix = ["Invoice", "Budget", "Proposal", "Notes"][index % 4];
                        let mut row = hit(item(
                            &format!("preview-{index}"),
                            &format!("{prefix} {index:03}.txt"),
                            false,
                        ));
                        row["summary"] = json!(format!("Quarterly <c0>{prefix}</c0> review for the Finance team <ddd/> Supporting documents &amp; approval context for project {index:03}."));
                        row
                    })
                    .collect(),
                false,
                180,
            )
        } else if query == "appwide" {
            (
                (offset..offset + 500)
                    .map(|index| {
                        hit(item(
                            &format!("f{index}"),
                            &format!("Invoice {index}.txt"),
                            false,
                        ))
                    })
                    .collect(),
                true,
                5000,
            )
        } else if query == "repeat" {
            (vec![hit(item("a", "Invoice.txt", false))], true, 100)
        } else if query == "empty" {
            (vec![], false, 0)
        } else if offset == 0 {
            (
                vec![
                    hit(item("root", "Invoices", true)),
                    hit(item("a", "Invoice.txt", false)),
                ],
                true,
                4,
            )
        } else if offset == 2 {
            (
                vec![
                    hit(item("a", "Invoice.txt", false)),
                    hit(item("b", "Budget.txt", false)),
                ],
                true,
                4,
            )
        } else {
            (vec![hit(item("c", "Report.txt", false))], false, 4)
        };
        return Json(json!({"value":[{"hitsContainers":[{"hits":hits,"total":total,"moreResultsAvailable":more}]}]})).into_response();
    }
    if path.ends_with("/content") {
        let id = path.split('/').rev().nth(1).unwrap();
        return (
            StatusCode::FOUND,
            [(header::LOCATION, format!("{}/blob/{id}", mock.base))],
        )
            .into_response();
    }
    if path.ends_with("/children") {
        if path.contains("/empty/") {
            return Json(json!({"value":[]})).into_response();
        }
        if uri.query() == Some("page=2") {
            return Json(
                json!({"value":[item("c","report?.txt",false),item("d","report*.txt",false)]}),
            )
            .into_response();
        }
        return Json(json!({"value":[item("a","Invoice.txt",false),item("b","CON.txt",false),item("empty","Empty folder",true)],"@odata.nextLink":format!("{}{}?page=2",mock.base,path)})).into_response();
    }
    if path.ends_with("/drives") {
        return Json(json!({"value":[{"id":"d","name":"Documents","driveType":"documentLibrary","webUrl":"https://example.sharepoint.com/sites/Test/Documents"}]})).into_response();
    }
    if path.contains("/sites/") && !path.contains("/lists/") {
        return Json(json!({"id":"s","displayName":"Test site","siteCollection":{"hostname":"example.sharepoint.com"},"webUrl":"https://example.sharepoint.com/sites/Test"})).into_response();
    }
    if path.ends_with("/drives/d")
        || path.ends_with("/me/drive")
        || (path.contains("/users/") && path.ends_with("/drive"))
    {
        return Json(json!({"id":"d","name":"Documents","driveType":"documentLibrary","webUrl":"https://example.sharepoint.com/sites/Test/Documents"})).into_response();
    }
    if path.contains("/items/") || path.ends_with("/driveItem") || path.ends_with("/root") {
        let id = path.rsplit('/').next().unwrap_or("a");
        let mut value = item(
            id,
            match id {
                "root" => "Invoices",
                "empty" => "Empty folder",
                "slow" => "Large.txt",
                _ => "Invoice.txt",
            },
            matches!(id, "root" | "empty"),
        );
        if id == "slow" {
            value["size"] = json!(163840);
        }
        return Json(value).into_response();
    }
    (
        StatusCode::NOT_FOUND,
        Json(json!({"error":{"message":format!("Mock route missing: {path}")}})),
    )
        .into_response()
}
