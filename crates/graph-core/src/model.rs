use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ResourceKind {
    Site,
    Drive,
    Me,
    User,
    #[default]
    Item,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ResourceRef {
    pub kind: ResourceKind,
    pub site_id: Option<String>,
    pub site_url: Option<String>,
    pub drive_id: Option<String>,
    pub item_id: Option<String>,
    pub user_id: Option<String>,
    pub list_id: Option<String>,
    pub list_item_id: Option<String>,
    pub path: Option<String>,
    pub web_url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    pub key: String,
    pub name: String,
    pub kind: String,
    pub size: Option<u64>,
    pub modified: Option<String>,
    pub web_url: Option<String>,
    pub reference: ResourceRef,
    pub parent: Option<ResourceRef>,
    pub rank: Option<u64>,
    pub summary: String,
    pub remote: bool,
    pub properties: Value,
}

fn string(value: &Value, pointer: &str) -> Option<String> {
    value.pointer(pointer)?.as_str().map(str::to_owned)
}

pub(crate) fn normalize(value: &Value, drive: Option<&str>, hit: Option<&Value>) -> Item {
    let remote = value.get("remoteItem").filter(|v| !v.is_null());
    let source = remote.unwrap_or(value);
    let type_name = value["@odata.type"].as_str().unwrap_or("");
    let kind = if type_name.ends_with(".site") || value.get("siteCollection").is_some() {
        "site"
    } else if type_name.ends_with(".drive") || value.get("driveType").is_some() {
        "drive"
    } else if source.get("folder").is_some_and(|v| !v.is_null()) {
        "folder"
    } else if source.get("file").is_some_and(|v| !v.is_null()) {
        "file"
    } else {
        "item"
    };
    let site_id = string(source, "/parentReference/siteId")
        .or_else(|| string(source, "/sharepointIds/siteId"));
    let drive_id = string(source, "/parentReference/driveId").or_else(|| drive.map(str::to_owned));
    let item_id = string(source, "/id");
    let web_url = string(value, "/webUrl").or_else(|| string(source, "/webUrl"));
    let mut reference = ResourceRef {
        site_id: site_id.clone(),
        drive_id: drive_id.clone(),
        item_id: item_id.clone(),
        list_id: string(source, "/sharepointIds/listId")
            .or_else(|| string(source, "/parentReference/sharepointIds/listId")),
        list_item_id: string(source, "/sharepointIds/listItemId")
            .or_else(|| string(source, "/parentReference/sharepointIds/listItemId")),
        web_url: web_url.clone(),
        ..ResourceRef::default()
    };
    if kind == "site" {
        reference.kind = ResourceKind::Site;
        reference.site_id = item_id.clone();
        reference.site_url = web_url.clone();
        reference.item_id = None;
    } else if kind == "drive" {
        reference.kind = ResourceKind::Drive;
        reference.drive_id = item_id.clone();
        reference.item_id = None;
    }
    let key = match kind {
        "site" => format!(
            "site:{}",
            item_id
                .as_deref()
                .or(web_url.as_deref())
                .unwrap_or("unknown")
        ),
        "drive" => format!("drive:{}", item_id.as_deref().unwrap_or("unknown")),
        _ => match (&drive_id, &item_id) {
            (Some(drive), Some(id)) => format!("item:{drive}:{id}"),
            _ => format!(
                "hit:{}",
                hit.and_then(|h| h["hitId"].as_str())
                    .unwrap_or_else(|| web_url.as_deref().unwrap_or("unknown"))
            ),
        },
    };
    let parent = string(source, "/parentReference/id").map(|id| ResourceRef {
        drive_id,
        item_id: Some(id),
        site_id,
        ..ResourceRef::default()
    });
    Item {
        key,
        name: string(value, "/name")
            .or_else(|| string(value, "/displayName"))
            .or_else(|| string(source, "/name"))
            .unwrap_or_else(|| "Unnamed item".into()),
        kind: kind.into(),
        size: source["size"].as_u64(),
        modified: string(source, "/lastModifiedDateTime"),
        web_url,
        reference,
        parent,
        rank: hit.and_then(|h| h["rank"].as_u64()),
        summary: hit.and_then(|h| h["summary"].as_str()).unwrap_or("").into(),
        remote: remote.is_some(),
        properties: safe_properties(value),
    }
}

pub(crate) fn safe_properties(value: &Value) -> Value {
    // Deliberate allowlist: Graph continuation and signed content URLs never
    // enter the application result/export model.
    let mut object = serde_json::Map::new();
    for key in [
        "id",
        "name",
        "displayName",
        "size",
        "createdDateTime",
        "lastModifiedDateTime",
        "webUrl",
        "eTag",
        "cTag",
        "file",
        "folder",
        "parentReference",
        "sharepointIds",
        "createdBy",
        "lastModifiedBy",
        "description",
        "driveType",
        "siteCollection",
    ] {
        if let Some(v) = value.get(key) {
            object.insert(key.into(), strip_secrets(v));
        }
    }
    Value::Object(object)
}

fn strip_secrets(value: &Value) -> Value {
    match value {
        Value::Object(object) => Value::Object(
            object
                .iter()
                .filter(|(key, _)| {
                    let key = key.to_ascii_lowercase();
                    !key.contains("token")
                        && !key.contains("authorization")
                        && !key.contains("downloadurl")
                        && !key.contains("nextlink")
                })
                .map(|(key, value)| (key.clone(), strip_secrets(value)))
                .collect(),
        ),
        Value::Array(array) => Value::Array(array.iter().map(strip_secrets).collect()),
        value => value.clone(),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    pub max_results: Option<usize>,
    pub max_seconds: Option<u64>,
    pub request_rate: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_results: None,
            max_seconds: None,
            request_rate: 2.0,
        }
    }
}

impl Limits {
    pub fn validate(&self) -> crate::client::Result<()> {
        if !self.request_rate.is_finite() || self.request_rate <= 0.0 || self.request_rate > 100.0 {
            return Err(crate::GraphError::new(
                "invalid_input",
                "Request rate must be greater than 0 and at most 100 requests/sec",
            ));
        }
        if self.max_results == Some(0) || self.max_seconds == Some(0) {
            return Err(crate::GraphError::new(
                "invalid_input",
                "Limits must be positive when supplied",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchRequest {
    pub connection_id: String,
    pub query: String,
    #[serde(default = "default_target")]
    pub target: String,
    #[serde(default)]
    pub scope: Option<ResourceRef>,
    #[serde(default)]
    pub limits: Limits,
    #[serde(default = "default_page_size")]
    pub page_size: usize,
}
fn default_target() -> String {
    "driveItem".into()
}
fn default_page_size() -> usize {
    200
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrowseRequest {
    pub connection_id: String,
    pub resource: ResourceRef,
    #[serde(default)]
    pub limits: Limits,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DownloadOptions {
    pub parallel: usize,
    pub bandwidth: Option<u64>,
    pub max_files: Option<usize>,
    pub max_bytes: Option<u64>,
    pub limits: Limits,
}
impl Default for DownloadOptions {
    fn default() -> Self {
        Self {
            parallel: 4,
            bandwidth: None,
            max_files: None,
            max_bytes: None,
            limits: Limits::default(),
        }
    }
}
impl DownloadOptions {
    pub fn validate(&self) -> crate::client::Result<()> {
        self.limits.validate()?;
        if !(1..=16).contains(&self.parallel)
            || self.bandwidth == Some(0)
            || self.max_files == Some(0)
            || self.max_bytes == Some(0)
        {
            return Err(crate::GraphError::new(
                "invalid_input",
                "Parallelism must be 1–16; download limits must be positive",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DownloadRequest {
    pub connection_id: String,
    pub resource: ResourceRef,
    #[serde(default)]
    pub options: DownloadOptions,
}

#[derive(Clone, Debug, Serialize)]
pub struct ResultExport {
    pub format: &'static str,
    pub schema_version: u32,
    pub captured_at: u64,
    pub job: crate::JobInfo,
    pub items: Vec<Item>,
}

pub(crate) fn query_metadata(request: &SearchRequest) -> Value {
    json!({"query":request.query,"target":request.target,"scope":request.scope,"limits":request.limits})
}
