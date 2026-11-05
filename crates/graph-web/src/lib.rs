use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{get, patch, post},
};
use graph_core::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{convert::Infallible, sync::Arc, time::Duration};

#[derive(Clone)]
pub struct App {
    pub engine: Engine,
    session: String,
    session_cookie: String,
    csrf: String,
    hosts: Arc<Vec<String>>,
}
impl App {
    pub fn new(engine: Engine, port: u16) -> Self {
        Self {
            engine,
            session: uuid::Uuid::new_v4().to_string(),
            session_cookie: format!("fgb_session_{port}"),
            csrf: uuid::Uuid::new_v4().to_string(),
            hosts: Arc::new(vec![
                format!("127.0.0.1:{port}"),
                format!("localhost:{port}"),
                format!("[::1]:{port}"),
            ]),
        }
    }
}

struct ApiError(GraphError);
impl From<GraphError> for ApiError {
    fn from(value: GraphError) -> Self {
        Self(value)
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match self.0.code.as_str() {
            "not_found" => StatusCode::NOT_FOUND,
            "auth_required" | "session_required" => StatusCode::UNAUTHORIZED,
            "access_denied" => StatusCode::FORBIDDEN,
            "resource_limited" => StatusCode::TOO_MANY_REQUESTS,
            "network_error" | "graph_error" | "invalid_response" => StatusCode::BAD_GATEWAY,
            _ => StatusCode::BAD_REQUEST,
        };
        (status, Json(json!({"error":self.0}))).into_response()
    }
}
type ApiResult<T> = Result<T, ApiError>;

pub fn router(app: App) -> Router {
    Router::new()
        .route(
            "/",
            get(|| async {
                asset(
                    "text/html; charset=utf-8",
                    include_str!("../static/index.html"),
                )
            }),
        )
        .route(
            "/app.css",
            get(|| async { asset("text/css; charset=utf-8", include_str!("../static/app.css")) }),
        )
        .route(
            "/theme.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../static/theme.js"),
                )
            }),
        )
        .route(
            "/app.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../static/app.js"),
                )
            }),
        )
        .route(
            "/api.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../static/api.js"),
                )
            }),
        )
        .route(
            "/results.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../static/results.js"),
                )
            }),
        )
        .route(
            "/events-worker.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../static/events-worker.js"),
                )
            }),
        )
        .route("/api/bootstrap", get(bootstrap))
        .route("/api/connections", get(connections).post(create_connection))
        .route(
            "/api/connections/{id}",
            patch(update_connection).delete(delete_connection),
        )
        .route("/api/searches", post(search))
        .route("/api/browse", post(browse))
        .route("/api/items/properties", post(properties))
        .route("/api/downloads", post(download))
        .route("/api/jobs", get(jobs))
        .route("/api/jobs/{id}", get(job).delete(release))
        .route("/api/jobs/{id}/results", get(results))
        .route("/api/jobs/{id}/export", get(export))
        .route("/api/jobs/{id}/cancel", post(cancel))
        .route("/api/jobs/{id}/resume", post(resume))
        .route("/api/events", get(events))
        .layer(DefaultBodyLimit::max(1024 * 1024))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

fn asset(mime: &'static str, body: &'static str) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, mime)], body)
}

async fn guard(State(app): State<App>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let cross_site =
        headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) == Some("cross-site");
    if !app.hosts.iter().any(|allowed| allowed == host) || cross_site {
        return ApiError(GraphError::new(
            "access_denied",
            "Use this application through its local address",
        ))
        .into_response();
    }
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        if !app
            .hosts
            .iter()
            .any(|host| origin == format!("http://{host}"))
        {
            return ApiError(GraphError::new(
                "access_denied",
                "Cross-origin commands are not allowed",
            ))
            .into_response();
        }
    }
    if request.uri().path().starts_with("/api/") && request.uri().path() != "/api/bootstrap" {
        let expected = format!("{}={}", app.session_cookie, app.session);
        let cookie = headers
            .get(header::COOKIE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !cookie.split(';').any(|value| value.trim() == expected) {
            return ApiError(GraphError::new(
                "session_required",
                "Reload the local application to establish a session",
            ))
            .into_response();
        }
        if !matches!(
            *request.method(),
            axum::http::Method::GET | axum::http::Method::HEAD
        ) && headers.get("x-fgb-csrf").and_then(|v| v.to_str().ok()) != Some(&app.csrf)
        {
            return ApiError(GraphError::new(
                "access_denied",
                "Missing application request token",
            ))
            .into_response();
        }
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    headers.insert("content-security-policy", HeaderValue::from_static("default-src 'self'; script-src 'self'; style-src 'self'; connect-src 'self'; worker-src 'self'; img-src 'self' data:; base-uri 'none'; frame-ancestors 'none'; form-action 'self'"));
    response
}

async fn bootstrap(State(app): State<App>) -> impl IntoResponse {
    let cookie = format!(
        "{}={}; HttpOnly; SameSite=Strict; Path=/",
        app.session_cookie, app.session
    );
    (
        [(header::SET_COOKIE, cookie)],
        Json(
            json!({"csrf":app.csrf,"connections":app.engine.connections(),"download_root":app.engine.download_root(),"default_user_agent":DEFAULT_USER_AGENT}),
        ),
    )
}
async fn connections(State(app): State<App>) -> Json<Value> {
    Json(json!(app.engine.connections()))
}
async fn create_connection(
    State(app): State<App>,
    Json(input): Json<ConnectionInput>,
) -> ApiResult<Json<ConnectionInfo>> {
    Ok(Json(app.engine.create_connection(input)?))
}
async fn update_connection(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(input): Json<ConnectionInput>,
) -> ApiResult<Json<ConnectionInfo>> {
    Ok(Json(app.engine.update_connection(&id, input)?))
}
async fn delete_connection(
    State(app): State<App>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    app.engine.delete_connection(&id)?;
    Ok(StatusCode::NO_CONTENT)
}
async fn search(
    State(app): State<App>,
    Json(input): Json<SearchRequest>,
) -> ApiResult<impl IntoResponse> {
    Ok((StatusCode::ACCEPTED, Json(app.engine.search(input)?)))
}
async fn browse(
    State(app): State<App>,
    Json(input): Json<BrowseRequest>,
) -> ApiResult<impl IntoResponse> {
    Ok((StatusCode::ACCEPTED, Json(app.engine.browse(input)?)))
}
async fn download(
    State(app): State<App>,
    Json(input): Json<DownloadRequest>,
) -> ApiResult<impl IntoResponse> {
    Ok((StatusCode::ACCEPTED, Json(app.engine.download(input)?)))
}
#[derive(Deserialize)]
struct Properties {
    connection_id: String,
    resource: ResourceRef,
}
async fn properties(
    State(app): State<App>,
    Json(input): Json<Properties>,
) -> ApiResult<Json<Item>> {
    Ok(Json(
        app.engine
            .properties(&input.connection_id, input.resource)
            .await?,
    ))
}
async fn jobs(State(app): State<App>) -> Json<Vec<JobInfo>> {
    Json(app.engine.jobs())
}
async fn job(State(app): State<App>, Path(id): Path<String>) -> ApiResult<Json<JobInfo>> {
    Ok(Json(app.engine.job(&id)?))
}
#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    offset: usize,
    #[serde(default = "page_limit")]
    limit: usize,
}
fn page_limit() -> usize {
    200
}
async fn results(
    State(app): State<App>,
    Path(id): Path<String>,
    Query(page): Query<Page>,
) -> ApiResult<Json<Value>> {
    let items = app.engine.results(&id, page.offset, page.limit)?;
    let job = app.engine.job(&id)?;
    Ok(Json(
        json!({"items":items,"total":job.collected,"revision":job.revision,"offset":page.offset}),
    ))
}
async fn export(State(app): State<App>, Path(id): Path<String>) -> ApiResult<Response> {
    let snapshot = app.engine.export(&id)?;
    let name = format!("attachment; filename=results-{}.json", snapshot.job.id);
    let mut response = Json(snapshot).into_response();
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&name).unwrap(),
    );
    Ok(response)
}
async fn cancel(State(app): State<App>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    app.engine.cancel(&id)?;
    Ok(StatusCode::NO_CONTENT)
}
async fn resume(State(app): State<App>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    app.engine.resume(&id)?;
    Ok(StatusCode::NO_CONTENT)
}
async fn release(State(app): State<App>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    app.engine.release(&id)?;
    Ok(StatusCode::NO_CONTENT)
}
async fn events(
    State(app): State<App>,
) -> Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>> {
    let mut receiver = app.engine.subscribe();
    let stream = async_stream::stream! {
        yield Ok(Event::default().event("sync").data("{}"));
        loop {
            match receiver.recv().await {
                Ok(event) => yield Ok(Event::default().event("job").id(format!("{}:{}",event.job_id,event.revision)).json_data(event).unwrap()),
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => yield Ok(Event::default().event("sync").data("{}")),
                Err(_) => break,
            }
        }
    };
    Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}
