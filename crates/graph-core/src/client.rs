use reqwest::{Client, Method, Response, header};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fmt,
    sync::{Arc, RwLock},
    time::{Duration, SystemTime},
};
use tokio::{
    sync::{Mutex, Semaphore},
    time::Instant,
};
use url::Url;

pub const DEFAULT_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64)";
pub type Result<T> = std::result::Result<T, GraphError>;

#[derive(Clone, Debug, Serialize)]
pub struct GraphError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
}
impl GraphError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            request_id: None,
        }
    }
    pub(crate) fn io(error: std::io::Error) -> Self {
        Self::new("io_error", error.to_string())
    }
}
impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for GraphError {}

#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConnectionInput {
    pub label: Option<String>,
    pub access_token: Option<String>,
    pub user_agent: Option<String>,
    pub tenant_id: Option<String>,
    pub token_kind: Option<String>,
    pub region: Option<String>,
    pub request_rate: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ConnectionInfo {
    pub id: String,
    pub label: String,
    pub user_agent: String,
    pub tenant_id: Option<String>,
    pub token_kind: String,
    pub region: Option<String>,
    pub request_rate: f64,
    pub has_token: bool,
    pub revision: u64,
}

struct Credentials {
    info: ConnectionInfo,
    token: String,
}
pub(crate) struct Connection {
    state: RwLock<Credentials>,
    pub limiter: RateLimiter,
}
impl Connection {
    pub fn new(id: String, input: ConnectionInput) -> Result<Self> {
        let value = Self {
            state: RwLock::new(Credentials {
                info: ConnectionInfo {
                    id,
                    label: "Graph connection".into(),
                    user_agent: DEFAULT_USER_AGENT.into(),
                    tenant_id: None,
                    token_kind: "delegated".into(),
                    region: None,
                    request_rate: 4.0,
                    has_token: false,
                    revision: 0,
                },
                token: String::new(),
            }),
            limiter: RateLimiter::new(),
        };
        value.update(input)?;
        if !value.info().has_token {
            return Err(GraphError::new("invalid_input", "Supply an access token"));
        }
        Ok(value)
    }
    pub fn info(&self) -> ConnectionInfo {
        self.state.read().unwrap().info.clone()
    }
    pub fn update(&self, input: ConnectionInput) -> Result<ConnectionInfo> {
        // Validate the entire patch before mutating any settings.
        if let Some(rate) = input.request_rate {
            if !rate.is_finite() || !(0.01..=100.0).contains(&rate) {
                return Err(GraphError::new(
                    "invalid_input",
                    "Connection rate must be 0.01–100 requests/sec",
                ));
            }
        }
        if input
            .token_kind
            .as_deref()
            .is_some_and(|v| v != "delegated" && v != "application")
        {
            return Err(GraphError::new(
                "invalid_input",
                "Token kind must be delegated or application",
            ));
        }
        if let Some(agent) = &input.user_agent {
            header::HeaderValue::from_str(agent)
                .map_err(|_| GraphError::new("invalid_input", "Invalid User-Agent header"))?;
            if agent.is_empty() {
                return Err(GraphError::new(
                    "invalid_input",
                    "User-Agent cannot be empty",
                ));
            }
        }
        let token = input.access_token.map(|v| {
            v.trim()
                .strip_prefix("Bearer ")
                .unwrap_or(v.trim())
                .to_owned()
        });
        if let Some(token) = &token {
            if token.is_empty()
                || header::HeaderValue::from_str(&format!("Bearer {token}")).is_err()
            {
                return Err(GraphError::new("invalid_input", "Invalid bearer token"));
            }
        }
        let mut state = self.state.write().unwrap();
        if let Some(v) = token {
            state.token = v;
        }
        if let Some(v) = input.label {
            state.info.label = v.chars().take(120).collect();
        }
        if let Some(v) = input.user_agent {
            state.info.user_agent = v;
        }
        if let Some(v) = input.tenant_id {
            state.info.tenant_id = Some(v);
        }
        if let Some(v) = input.token_kind {
            state.info.token_kind = v;
        }
        if let Some(v) = input.region {
            state.info.region = (!v.trim().is_empty()).then(|| v.trim().to_owned());
        }
        if let Some(v) = input.request_rate {
            state.info.request_rate = v;
        }
        state.info.has_token = !state.token.is_empty();
        state.info.revision += 1;
        Ok(state.info.clone())
    }
    pub fn clear(&self) {
        let mut state = self.state.write().unwrap();
        state.token.clear();
        state.info.has_token = false;
    }
    fn credentials(&self) -> (String, String) {
        let state = self.state.read().unwrap();
        (state.token.clone(), state.info.user_agent.clone())
    }
}

pub(crate) struct RateLimiter {
    next: Mutex<Instant>,
}
impl RateLimiter {
    pub fn new() -> Self {
        Self {
            next: Mutex::new(Instant::now()),
        }
    }
    pub async fn wait(&self, rate: f64, units: usize) {
        if units > 1 {
            let end = {
                let mut next = self.next.lock().await;
                *next = (*next).max(Instant::now()) + Duration::from_secs_f64(units as f64 / rate);
                *next
            };
            tokio::time::sleep_until(end).await;
        } else {
            // Do not reserve an arbitrarily long queue of future request
            // slots: new interactive work must be able to compete promptly.
            loop {
                let wait = {
                    let mut next = self.next.lock().await;
                    let now = Instant::now();
                    if *next <= now {
                        *next = now + Duration::from_secs_f64(1.0 / rate);
                        return;
                    }
                    *next
                };
                tokio::time::sleep_until(wait).await;
            }
        }
    }
}

#[derive(Clone)]
pub(crate) struct GraphClient {
    pub base: Url,
    http: Client,
    content_http: Client,
    interactive: Arc<Semaphore>,
    background: Arc<Semaphore>,
    test_mode: bool,
}
impl GraphClient {
    pub fn new(base: &str) -> Result<Self> {
        let base = Url::parse(&format!("{}/", base.trim_end_matches('/')))
            .map_err(|_| GraphError::new("invalid_input", "Invalid Graph base URL"))?;
        let test_mode = base.scheme() == "http"
            && matches!(base.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
        if !test_mode
            && (base.scheme() != "https" || base.host_str() != Some("graph.microsoft.com"))
        {
            return Err(GraphError::new(
                "invalid_input",
                "Graph base must be Microsoft Graph HTTPS or a loopback HTTP mock",
            ));
        }
        let build = || {
            Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(60))
                .build()
                .map_err(|_| GraphError::new("network_error", "Unable to initialize HTTP client"))
        };
        let http = build()?;
        let content_http = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .build()
            .map_err(|_| {
                GraphError::new("network_error", "Unable to initialize download client")
            })?;
        Ok(Self {
            base,
            http,
            content_http,
            interactive: Arc::new(Semaphore::new(4)),
            background: Arc::new(Semaphore::new(4)),
            test_mode,
        })
    }
    pub fn endpoint(&self, segments: &[&str]) -> Url {
        let mut url = self.base.clone();
        {
            let mut path = url.path_segments_mut().unwrap();
            path.pop_if_empty();
            for segment in segments {
                path.push(segment);
            }
        }
        url
    }
    pub fn continuation(&self, value: &str) -> Result<Url> {
        let url = Url::parse(value)
            .map_err(|_| GraphError::new("invalid_response", "Invalid Graph continuation URL"))?;
        if url.origin() != self.base.origin()
            || !url.path().starts_with(self.base.path())
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(GraphError::new(
                "invalid_response",
                "Graph continuation left the configured API boundary",
            ));
        }
        Ok(url)
    }
    pub async fn request(
        &self,
        connection: &Connection,
        method: Method,
        url: Url,
        body: Option<&Value>,
        interactive: bool,
    ) -> Result<Response> {
        self.continuation(url.as_str())?;
        let gate = if interactive {
            &self.interactive
        } else {
            &self.background
        };
        let mut last = GraphError::new("network_error", "Graph request failed");
        for attempt in 0..5 {
            let permit = gate
                .acquire()
                .await
                .map_err(|_| GraphError::new("cancelled", "Request queue closed"))?;
            connection
                .limiter
                .wait(connection.info().request_rate, 1)
                .await;
            let (token, agent) = connection.credentials();
            if token.is_empty() {
                return Err(GraphError::new("auth_required", "Set a Graph access token"));
            }
            let mut request = self
                .http
                .request(method.clone(), url.clone())
                .bearer_auth(&token)
                .header(header::USER_AGENT, agent);
            if let Some(body) = body {
                request = request.json(body);
            }
            let response = request.send().await;
            drop(permit);
            let response = match response {
                Ok(response) => response,
                Err(_) => {
                    last = GraphError::new("network_error", "Graph connection failed or timed out");
                    tokio::time::sleep(Duration::from_millis(250 << attempt)).await;
                    continue;
                }
            };
            let status = response.status();
            if status.is_success() || status.is_redirection() {
                return Ok(response);
            }
            let retry = response
                .headers()
                .get(header::RETRY_AFTER)
                .and_then(|h| h.to_str().ok())
                .and_then(|v| {
                    v.parse::<u64>().ok().map(Duration::from_secs).or_else(|| {
                        httpdate::parse_http_date(v)
                            .ok()
                            .map(|t| t.duration_since(SystemTime::now()).unwrap_or_default())
                    })
                });
            let request_id = response
                .headers()
                .get("request-id")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            let code = match status.as_u16() {
                401 => "auth_required",
                403 => "access_denied",
                404 => "not_found",
                429 => "throttled",
                _ => "graph_error",
            };
            let value: Value = read_json(response).await.unwrap_or(Value::Null);
            let message = value
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("Graph returned an unsuccessful response");
            last = GraphError {
                code: code.into(),
                message: message
                    .replace(&token, "[redacted]")
                    .chars()
                    .take(1000)
                    .collect(),
                request_id,
            };
            if status.as_u16() == 429 || status.is_server_error() {
                if attempt < 4 {
                    tokio::time::sleep(retry.unwrap_or(Duration::from_millis(500 << attempt)))
                        .await;
                    continue;
                }
            }
            return Err(last);
        }
        Err(last)
    }
    pub async fn content(
        &self,
        connection: &Connection,
        mut response: Response,
    ) -> Result<Response> {
        for _ in 0..5 {
            if response.status().is_success() {
                return Ok(response);
            }
            if !response.status().is_redirection() {
                return Err(GraphError::new(
                    "download_error",
                    format!("Content server returned {}", response.status()),
                ));
            }
            let location = response
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    GraphError::new("invalid_response", "Download redirect has no Location")
                })?;
            let url = response
                .url()
                .join(location)
                .map_err(|_| GraphError::new("invalid_response", "Invalid download redirect"))?;
            let host = url.host_str().unwrap_or("");
            let local_mock = self.test_mode && url.origin() == self.base.origin();
            let literal_private = host.parse::<std::net::IpAddr>().is_ok();
            if !local_mock
                && (url.scheme() != "https"
                    || literal_private
                    || host.eq_ignore_ascii_case("localhost")
                    || host.ends_with(".localhost"))
            {
                return Err(GraphError::new(
                    "invalid_response",
                    "Unsafe download redirect",
                ));
            }
            if !url.username().is_empty() || url.password().is_some() {
                return Err(GraphError::new(
                    "invalid_response",
                    "Invalid content URL credentials",
                ));
            }
            response = self
                .content_http
                .get(url)
                .header(header::USER_AGENT, connection.info().user_agent)
                .send()
                .await
                .map_err(|_| {
                    GraphError::new("network_error", "Content connection failed or timed out")
                })?;
        }
        Err(GraphError::new(
            "download_error",
            "Too many download redirects",
        ))
    }
}

pub(crate) async fn read_json(mut response: Response) -> Result<Value> {
    let mut data = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| GraphError::new("network_error", "Graph response was interrupted"))?
    {
        if data.len() + chunk.len() > 16 * 1024 * 1024 {
            return Err(GraphError::new(
                "resource_limited",
                "Graph page exceeds 16 MiB",
            ));
        }
        data.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&data)
        .map_err(|_| GraphError::new("invalid_response", "Graph returned invalid JSON"))
}
