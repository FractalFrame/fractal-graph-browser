use crate::{
    ConnectionInfo, ConnectionInput, GraphError,
    client::{Connection, GraphClient, RateLimiter, Result, read_json},
    model::*,
};
use reqwest::{Method, Response};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{Semaphore, broadcast, watch};
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Running,
    AuthRequired,
    Completed,
    Partial,
    Failed,
    Cancelled,
}
impl JobState {
    pub fn terminal(&self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Partial | Self::Failed | Self::Cancelled
        )
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Failure {
    pub name: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct JobInfo {
    pub id: String,
    pub connection_id: String,
    pub kind: String,
    pub state: JobState,
    pub completion: Option<String>,
    pub message: String,
    pub created_at: u64,
    pub updated_at: u64,
    pub revision: u64,
    pub collected: usize,
    pub reported_total: Option<u64>,
    pub pages: usize,
    pub bytes: u64,
    pub saved_bytes: u64,
    pub files_discovered: usize,
    pub files_done: usize,
    pub files_failed: usize,
    pub files_skipped: usize,
    pub errors: Vec<Failure>,
    pub output_path: Option<String>,
    pub resource: Option<Item>,
    pub metadata: Value,
}
#[derive(Clone, Serialize)]
pub struct JobEvent {
    pub job_id: String,
    pub revision: u64,
}

pub(crate) struct JobData {
    pub info: JobInfo,
    pub items: Vec<Item>,
    pub seen: HashSet<String>,
    pub memory: usize,
}
pub(crate) struct Job {
    pub data: Mutex<JobData>,
    pub cancel: CancellationToken,
    pub resume: watch::Sender<u64>,
}

pub(crate) struct Inner {
    pub client: GraphClient,
    connections: Mutex<HashMap<String, Arc<Connection>>>,
    jobs: Mutex<HashMap<String, Arc<Job>>>,
    pub events: broadcast::Sender<JobEvent>,
    pub download_root: PathBuf,
    pub download_slots: Semaphore,
    pub memory: AtomicUsize,
    max_job_bytes: usize,
    max_total_bytes: usize,
    max_jobs: usize,
}

#[derive(Clone)]
pub struct Engine {
    pub(crate) inner: Arc<Inner>,
}

pub struct EngineBuilder {
    base: String,
    download_root: Option<PathBuf>,
    parallel: usize,
    job_bytes: usize,
    total_bytes: usize,
    max_jobs: usize,
}
impl Default for EngineBuilder {
    fn default() -> Self {
        Self {
            base: "https://graph.microsoft.com/v1.0".into(),
            download_root: None,
            parallel: 4,
            job_bytes: 64 * 1024 * 1024,
            total_bytes: 256 * 1024 * 1024,
            max_jobs: 128,
        }
    }
}
impl EngineBuilder {
    pub fn graph_base(mut self, base: impl Into<String>) -> Self {
        self.base = base.into();
        self
    }
    pub fn download_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.download_root = Some(root.into());
        self
    }
    pub fn parallel_downloads(mut self, value: usize) -> Self {
        self.parallel = value;
        self
    }
    pub fn memory_limits(mut self, job_bytes: usize, total_bytes: usize) -> Self {
        self.job_bytes = job_bytes;
        self.total_bytes = total_bytes;
        self
    }
    pub fn build(self) -> Result<Engine> {
        if !(1..=16).contains(&self.parallel)
            || self.job_bytes < 1024
            || self.total_bytes < self.job_bytes
        {
            return Err(GraphError::new(
                "invalid_input",
                "Invalid engine concurrency or memory limits",
            ));
        }
        let root = match self.download_root {
            Some(root) => root,
            None => std::env::current_exe()
                .map_err(GraphError::io)?
                .parent()
                .ok_or_else(|| GraphError::new("io_error", "Cannot locate executable directory"))?
                .join("downloads"),
        };
        let (events, _) = broadcast::channel(256);
        Ok(Engine {
            inner: Arc::new(Inner {
                client: GraphClient::new(&self.base)?,
                connections: Mutex::new(HashMap::new()),
                jobs: Mutex::new(HashMap::new()),
                events,
                download_root: root,
                download_slots: Semaphore::new(self.parallel),
                memory: AtomicUsize::new(0),
                max_job_bytes: self.job_bytes,
                max_total_bytes: self.total_bytes,
                max_jobs: self.max_jobs,
            }),
        })
    }
}

impl Engine {
    pub fn builder() -> EngineBuilder {
        EngineBuilder::default()
    }
    pub fn subscribe(&self) -> broadcast::Receiver<JobEvent> {
        self.inner.events.subscribe()
    }
    pub fn download_root(&self) -> &std::path::Path {
        &self.inner.download_root
    }
    pub fn connections(&self) -> Vec<ConnectionInfo> {
        let mut connections: Vec<_> = self
            .inner
            .connections
            .lock()
            .unwrap()
            .values()
            .map(|c| c.info())
            .collect();
        connections.sort_by(|a, b| a.id.cmp(&b.id));
        connections
    }
    pub fn create_connection(&self, input: ConnectionInput) -> Result<ConnectionInfo> {
        let connection = Arc::new(Connection::new(Uuid::new_v4().to_string(), input)?);
        let info = connection.info();
        let mut connections = self.inner.connections.lock().unwrap();
        if connections.len() >= 16 {
            return Err(GraphError::new(
                "resource_limited",
                "At most 16 in-memory connections are supported",
            ));
        }
        connections.insert(info.id.clone(), connection);
        Ok(info)
    }
    pub fn update_connection(&self, id: &str, input: ConnectionInput) -> Result<ConnectionInfo> {
        self.connection(id)?.update(input)
    }
    pub fn delete_connection(&self, id: &str) -> Result<()> {
        let connection = self
            .inner
            .connections
            .lock()
            .unwrap()
            .remove(id)
            .ok_or_else(|| GraphError::new("not_found", "Connection not found"))?;
        connection.clear();
        for job in self.inner.jobs.lock().unwrap().values() {
            if job.data.lock().unwrap().info.connection_id == id {
                job.cancel.cancel();
            }
        }
        Ok(())
    }
    fn connection(&self, id: &str) -> Result<Arc<Connection>> {
        self.inner
            .connections
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or_else(|| GraphError::new("not_found", "Connection not found; set a token first"))
    }
    pub fn jobs(&self) -> Vec<JobInfo> {
        let mut jobs: Vec<_> = self
            .inner
            .jobs
            .lock()
            .unwrap()
            .values()
            .map(|j| j.data.lock().unwrap().info.clone())
            .collect();
        jobs.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        jobs
    }
    pub fn job(&self, id: &str) -> Result<JobInfo> {
        Ok(self.find_job(id)?.data.lock().unwrap().info.clone())
    }
    fn find_job(&self, id: &str) -> Result<Arc<Job>> {
        self.inner
            .jobs
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or_else(|| {
                GraphError::new(
                    "not_found",
                    "Job not found; it may have been released or the server restarted",
                )
            })
    }
    pub fn results(&self, id: &str, offset: usize, limit: usize) -> Result<Vec<Item>> {
        Ok(self
            .find_job(id)?
            .data
            .lock()
            .unwrap()
            .items
            .iter()
            .skip(offset)
            .take(limit.min(1000))
            .cloned()
            .collect())
    }
    pub fn export(&self, id: &str) -> Result<ResultExport> {
        let job = self.find_job(id)?;
        let data = job.data.lock().unwrap();
        Ok(ResultExport {
            format: "fractal-graph-browser-results",
            schema_version: 1,
            captured_at: now(),
            job: data.info.clone(),
            items: data.items.clone(),
        })
    }
    pub fn cancel(&self, id: &str) -> Result<()> {
        self.find_job(id)?.cancel.cancel();
        Ok(())
    }
    pub fn resume(&self, id: &str) -> Result<()> {
        let job = self.find_job(id)?;
        if job.data.lock().unwrap().info.state != JobState::AuthRequired {
            return Err(GraphError::new(
                "invalid_input",
                "Only authentication-paused jobs can resume",
            ));
        }
        job.resume.send_modify(|revision| *revision += 1);
        Ok(())
    }
    pub fn release(&self, id: &str) -> Result<()> {
        let mut jobs = self.inner.jobs.lock().unwrap();
        let job = jobs
            .get(id)
            .ok_or_else(|| GraphError::new("not_found", "Job not found"))?;
        let data = job.data.lock().unwrap();
        if !data.info.state.terminal() {
            return Err(GraphError::new(
                "invalid_input",
                "Cancel active jobs before releasing them",
            ));
        }
        self.inner.memory.fetch_sub(data.memory, Ordering::Relaxed);
        drop(data);
        jobs.remove(id);
        Ok(())
    }
    pub fn search(&self, request: SearchRequest) -> Result<JobInfo> {
        request.limits.validate()?;
        if request.query.trim().is_empty()
            || request.query.len() > 8192
            || !(1..=500).contains(&request.page_size)
            || !matches!(request.target.as_str(), "driveItem" | "site")
        {
            return Err(GraphError::new(
                "invalid_input",
                "Supply a query, target driveItem/site, and page size 1–500",
            ));
        }
        let metadata = query_metadata(&request);
        self.start(
            &request.connection_id.clone(),
            "search",
            request.limits.clone(),
            metadata,
            Command::Search(request),
        )
    }
    pub fn browse(&self, request: BrowseRequest) -> Result<JobInfo> {
        request.limits.validate()?;
        self.start(
            &request.connection_id.clone(),
            "browse",
            request.limits.clone(),
            json!({"resource":request.resource}),
            Command::Browse(request),
        )
    }
    pub fn download(&self, request: DownloadRequest) -> Result<JobInfo> {
        request.options.validate()?;
        self.start(
            &request.connection_id.clone(),
            "download",
            request.options.limits.clone(),
            json!({"resource":request.resource,"options":request.options}),
            Command::Download(request),
        )
    }
    pub async fn properties(&self, connection_id: &str, reference: ResourceRef) -> Result<Item> {
        let context = self.context(connection_id, "properties", Limits::default(), Value::Null)?;
        crate::operations::resolve(&context, &reference).await
    }
    fn context(
        &self,
        connection_id: &str,
        kind: &str,
        limits: Limits,
        metadata: Value,
    ) -> Result<Context> {
        let connection = self.connection(connection_id)?;
        let job = Arc::new(Job {
            data: Mutex::new(JobData {
                info: JobInfo {
                    id: Uuid::new_v4().to_string(),
                    connection_id: connection_id.into(),
                    kind: kind.into(),
                    state: JobState::Queued,
                    completion: None,
                    message: "Queued".into(),
                    created_at: now(),
                    updated_at: now(),
                    revision: 0,
                    collected: 0,
                    reported_total: None,
                    pages: 0,
                    bytes: 0,
                    saved_bytes: 0,
                    files_discovered: 0,
                    files_done: 0,
                    files_failed: 0,
                    files_skipped: 0,
                    errors: Vec::new(),
                    output_path: None,
                    resource: None,
                    metadata,
                },
                items: Vec::new(),
                seen: HashSet::new(),
                memory: 0,
            }),
            cancel: CancellationToken::new(),
            resume: watch::channel(0).0,
        });
        Ok(Context {
            engine: self.clone(),
            connection,
            job,
            limits,
            rate: Arc::new(RateLimiter::new()),
            interactive: kind == "browse" || kind == "properties",
            auth_pause: kind != "properties",
        })
    }
    fn start(
        &self,
        connection: &str,
        kind: &str,
        limits: Limits,
        metadata: Value,
        command: Command,
    ) -> Result<JobInfo> {
        let context = self.context(connection, kind, limits, metadata)?;
        let initial = context.info();
        {
            let mut jobs = self.inner.jobs.lock().unwrap();
            if jobs.len() >= self.inner.max_jobs {
                return Err(GraphError::new(
                    "resource_limited",
                    "Job limit reached; release completed jobs",
                ));
            }
            jobs.insert(initial.id.clone(), context.job.clone());
        }
        tokio::spawn(async move {
            context.update(|i| {
                i.state = JobState::Running;
                i.message = "Starting".into();
            });
            let work = async {
                match command {
                    Command::Search(request) => crate::operations::search(&context, &request).await,
                    Command::Browse(request) => {
                        crate::operations::browse(&context, &request.resource).await
                    }
                    Command::Download(request) => {
                        crate::download::download(&context, &request).await
                    }
                }
            };
            let deadline = async {
                match context.limits.max_seconds {
                    Some(seconds) => tokio::time::sleep(Duration::from_secs(seconds)).await,
                    None => std::future::pending::<()>().await,
                }
            };
            let result = tokio::select! {
                result = work => result,
                _ = context.job.cancel.cancelled() => Err(GraphError::new("cancelled", "Cancelled")),
                _ = deadline => Err(GraphError::new("user_limited", "Elapsed-time limit reached")),
            };
            context.job.cancel.cancel();
            context.update(|info| match result {
                Ok(reason) => {
                    info.state = JobState::Completed;
                    info.completion = Some(reason);
                    info.message = "Complete".into();
                }
                Err(error) => {
                    info.state = if error.code == "cancelled" {
                        JobState::Cancelled
                    } else if matches!(
                        error.code.as_str(),
                        "user_limited" | "service_limited" | "resource_limited" | "partial"
                    ) || info.collected > 0
                        || info.files_done > 0
                    {
                        JobState::Partial
                    } else {
                        JobState::Failed
                    };
                    info.completion = Some(error.code);
                    info.message = error.message;
                }
            });
        });
        Ok(initial)
    }
}

enum Command {
    Search(SearchRequest),
    Browse(BrowseRequest),
    Download(DownloadRequest),
}

#[derive(Clone)]
pub(crate) struct Context {
    pub engine: Engine,
    pub connection: Arc<Connection>,
    pub job: Arc<Job>,
    pub limits: Limits,
    rate: Arc<RateLimiter>,
    interactive: bool,
    auth_pause: bool,
}
impl Context {
    pub fn client(&self) -> &GraphClient {
        &self.engine.inner.client
    }
    pub fn info(&self) -> JobInfo {
        self.job.data.lock().unwrap().info.clone()
    }
    pub fn update(&self, update: impl FnOnce(&mut JobInfo)) {
        let event = {
            let mut data = self.job.data.lock().unwrap();
            update(&mut data.info);
            data.info.updated_at = now();
            data.info.revision += 1;
            JobEvent {
                job_id: data.info.id.clone(),
                revision: data.info.revision,
            }
        };
        let _ = self.engine.inner.events.send(event);
    }
    pub fn failure(&self, name: String, error: impl Into<String>, skipped: bool) {
        self.update(|i| {
            if skipped {
                i.files_skipped += 1;
            } else {
                i.files_failed += 1;
            }
            if i.errors.len() < 1000 {
                i.errors.push(Failure {
                    name,
                    message: error.into(),
                });
            }
        });
    }
    pub fn push(&self, item: Item) -> Result<()> {
        let cost = serde_json::to_vec(&item)
            .map_err(|_| GraphError::new("invalid_response", "Cannot normalize item"))?
            .len()
            * 2
            + 512;
        {
            let mut data = self.job.data.lock().unwrap();
            if data.seen.contains(&item.key) {
                return Ok(());
            }
            if self
                .limits
                .max_results
                .is_some_and(|limit| data.items.len() >= limit)
            {
                return Err(GraphError::new("user_limited", "Result limit reached"));
            }
            if data.memory + cost > self.engine.inner.max_job_bytes
                || self
                    .engine
                    .inner
                    .memory
                    .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                        (used + cost <= self.engine.inner.max_total_bytes).then_some(used + cost)
                    })
                    .is_err()
            {
                return Err(GraphError::new(
                    "resource_limited",
                    "In-memory result budget reached; export results or narrow the query",
                ));
            }
            data.memory += cost;
            data.seen.insert(item.key.clone());
            data.items.push(item);
            data.info.collected = data.items.len();
        }
        Ok(())
    }
    pub async fn response(
        &self,
        method: Method,
        url: Url,
        body: Option<&Value>,
    ) -> Result<Response> {
        let mut resume = self.job.resume.subscribe();
        loop {
            self.rate.wait(self.limits.request_rate, 1).await;
            let result = self
                .client()
                .request(
                    &self.connection,
                    method.clone(),
                    url.clone(),
                    body,
                    self.interactive,
                )
                .await;
            match result {
                Err(error) if error.code == "auth_required" && self.auth_pause => {
                    if resume.has_changed().unwrap_or(false) {
                        resume.borrow_and_update();
                        continue;
                    }
                    self.update(|i| {
                        i.state = JobState::AuthRequired;
                        i.message = "Access token rejected".into();
                    });
                    tokio::select! { _ = resume.changed() => {}, _ = self.job.cancel.cancelled() => return Err(GraphError::new("cancelled", "Cancelled")) }
                    self.update(|i| {
                        i.state = JobState::Running;
                        i.message = "Resuming".into();
                    });
                }
                result => return result,
            }
        }
    }
    pub async fn json(&self, method: Method, url: Url, body: Option<&Value>) -> Result<Value> {
        let response = self.response(method, url, body).await?;
        if !response.status().is_success() {
            return Err(GraphError::new(
                "invalid_response",
                "Unexpected redirect from Graph metadata endpoint",
            ));
        }
        read_json(response).await
    }
}
