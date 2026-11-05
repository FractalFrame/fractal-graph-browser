use crate::{client::Result, engine::Context, model::normalize, *};
use percent_encoding::percent_decode_str;
use reqwest::Method;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
};
use url::Url;

fn required<'a>(value: &'a Option<String>, name: &str) -> Result<&'a str> {
    value
        .as_deref()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| GraphError::new("invalid_input", format!("Supply {name}")))
}

fn site_url(context: &Context, reference: &ResourceRef) -> Result<Url> {
    if let Some(id) = &reference.site_id {
        return Ok(context.client().endpoint(&["sites", id]));
    }
    let url = Url::parse(required(&reference.site_url, "a site URL or site ID")?)
        .map_err(|_| GraphError::new("invalid_input", "Invalid site URL"))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(GraphError::new("invalid_input", "Site URLs must use HTTPS"));
    }
    let mut endpoint = context
        .client()
        .endpoint(&["sites", &format!("{}:", url.host_str().unwrap())]);
    {
        let mut path = endpoint.path_segments_mut().unwrap();
        for segment in url
            .path_segments()
            .into_iter()
            .flatten()
            .filter(|v| !v.is_empty())
        {
            path.push(&percent_decode_str(segment).decode_utf8_lossy());
        }
    }
    Ok(endpoint)
}

pub(crate) async fn resolve(context: &Context, reference: &ResourceRef) -> Result<Item> {
    let client = context.client();
    let mut assumed_drive = reference.drive_id.clone();
    let url = match reference.kind {
        ResourceKind::Site => site_url(context, reference)?,
        ResourceKind::Me => {
            if context.connection.info().token_kind == "application" {
                return Err(GraphError::new(
                    "invalid_input",
                    "Application tokens need an explicit site, drive or user ID",
                ));
            }
            client.endpoint(&["me", "drive"])
        }
        ResourceKind::User => {
            client.endpoint(&["users", required(&reference.user_id, "a user ID")?, "drive"])
        }
        ResourceKind::Drive => {
            client.endpoint(&["drives", required(&reference.drive_id, "a drive ID")?])
        }
        ResourceKind::Item => {
            if let (Some(drive), Some(id)) = (&reference.drive_id, &reference.item_id) {
                client.endpoint(&["drives", drive, "items", id])
            } else if let (Some(site), Some(list), Some(id)) = (
                &reference.site_id,
                &reference.list_id,
                &reference.list_item_id,
            ) {
                client.endpoint(&["sites", site, "lists", list, "items", id, "driveItem"])
            } else {
                let mut drives = Vec::new();
                if let Some(drive) = &reference.drive_id {
                    drives.push(
                        context
                            .json(Method::GET, client.endpoint(&["drives", drive]), None)
                            .await?,
                    );
                } else if reference.site_id.is_some() || reference.site_url.is_some() {
                    let site = context
                        .json(Method::GET, site_url(context, reference)?, None)
                        .await?;
                    let id = site["id"].as_str().ok_or_else(|| {
                        GraphError::new("invalid_response", "Site response has no ID")
                    })?;
                    let mut next = Some(client.endpoint(&["sites", id, "drives"]));
                    let mut seen = HashSet::new();
                    while let Some(url) = next {
                        if !seen.insert(url.to_string()) {
                            return Err(GraphError::new("invalid_response", "Repeated drive page"));
                        }
                        let value = context.json(Method::GET, url, None).await?;
                        let page = value["value"].as_array().ok_or_else(|| {
                            GraphError::new("invalid_response", "Invalid drive listing")
                        })?;
                        drives.extend(page.iter().cloned());
                        if drives.len() > 10_000 {
                            return Err(GraphError::new(
                                "resource_limited",
                                "Too many document libraries to resolve item",
                            ));
                        }
                        next = value["@odata.nextLink"]
                            .as_str()
                            .map(|s| client.continuation(s))
                            .transpose()?;
                    }
                }
                let web = reference.web_url.as_ref().and_then(|u| Url::parse(u).ok());
                let mut candidates = Vec::new();
                for drive in &drives {
                    if let Some(id) = drive["id"].as_str() {
                        let path = if let Some(path) = &reference.path {
                            Some(path.clone())
                        } else if let (Some(web), Some(base)) = (
                            &web,
                            drive["webUrl"].as_str().and_then(|s| Url::parse(s).ok()),
                        ) {
                            let prefix = base.path().trim_end_matches('/');
                            if web.origin() == base.origin()
                                && web.path().starts_with(&format!("{prefix}/"))
                            {
                                Some(
                                    percent_decode_str(&web.path()[prefix.len() + 1..])
                                        .decode_utf8_lossy()
                                        .into_owned(),
                                )
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        if let Some(path) = path {
                            candidates.push((id.to_owned(), path));
                        }
                    }
                }
                candidates.sort_by_key(|(_, path)| path.len());
                let (drive, path) = candidates.into_iter().next().ok_or_else(|| GraphError::new("unresolved_item", "Item has insufficient IDs; open its site/library or supply a drive and item ID"))?;
                assumed_drive = Some(drive.clone());
                if path.is_empty() {
                    client.endpoint(&["drives", &drive, "root"])
                } else {
                    let mut url = client.endpoint(&["drives", &drive, "root:"]);
                    {
                        let mut segments = url.path_segments_mut().unwrap();
                        for part in path.trim_matches('/').split('/') {
                            segments.push(part);
                        }
                    }
                    url
                }
            }
        }
    };
    let mut value = context.json(Method::GET, url, None).await?;
    if matches!(
        reference.kind,
        ResourceKind::Me | ResourceKind::User | ResourceKind::Drive
    ) {
        value["@odata.type"] = json!("#microsoft.graph.drive");
    } else if reference.kind == ResourceKind::Site {
        value["@odata.type"] = json!("#microsoft.graph.site");
    }
    let mut item = normalize(&value, assumed_drive.as_deref(), None);
    if item.reference.site_id.is_none() {
        item.reference.site_id = reference.site_id.clone();
    }
    Ok(item)
}

pub(crate) async fn search(context: &Context, request: &SearchRequest) -> Result<String> {
    let mut query = request.query.clone();
    if let Some(scope) = &request.scope {
        let url = if let Some(url) = &scope.site_url {
            url.clone()
        } else {
            context
                .json(Method::GET, site_url(context, scope)?, None)
                .await?["webUrl"]
                .as_str()
                .ok_or_else(|| GraphError::new("invalid_response", "Site has no web URL"))?
                .to_owned()
        };
        let parsed = Url::parse(&url)
            .map_err(|_| GraphError::new("invalid_input", "Invalid search scope URL"))?;
        if parsed.scheme() != "https" || url.contains(['"', '\r', '\n']) {
            return Err(GraphError::new("invalid_input", "Invalid search scope URL"));
        }
        query = format!("({query}) AND path:\"{url}\"");
    }
    context.update(|i| {
        i.metadata["effective_query"] = json!(query);
        i.message = "Collecting search results".into();
    });
    let connection = context.connection.info();
    if connection.token_kind == "application" && connection.region.is_none() {
        return Err(GraphError::new(
            "invalid_input",
            "Application search needs a region in connection settings",
        ));
    }
    let mut offset = 0;
    let mut seen_pages = HashSet::new();
    loop {
        if connection.token_kind == "application" && offset > 1000 {
            return Err(GraphError::new(
                "service_limited",
                "Application-token deep-paging limit reached; narrow the query or scope",
            ));
        }
        let mut entry = json!({"entityTypes":[request.target], "query":{"queryString":query},"from":offset,"size":request.page_size});
        if let Some(region) = &connection.region {
            entry["region"] = json!(region);
        }
        let body = json!({"requests":[entry]});
        let value = context
            .json(
                Method::POST,
                context.client().endpoint(&["search", "query"]),
                Some(&body),
            )
            .await?;
        let containers = value
            .pointer("/value/0/hitsContainers")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                GraphError::new(
                    "invalid_response",
                    "Graph search response has no hitsContainers",
                )
            })?;
        if containers.len() != 1 {
            return Err(GraphError::new(
                "invalid_response",
                "Expected one search hits container",
            ));
        }
        let container = &containers[0];
        let empty = Vec::new();
        let hits = container["hits"].as_array().unwrap_or(&empty);
        let more = container["moreResultsAvailable"].as_bool().ok_or_else(|| {
            GraphError::new(
                "invalid_response",
                "Search response has no completeness flag",
            )
        })?;
        let mut hasher = DefaultHasher::new();
        serde_json::to_string(hits)
            .unwrap_or_default()
            .hash(&mut hasher);
        if more && (hits.is_empty() || !seen_pages.insert(hasher.finish())) {
            return Err(GraphError::new(
                "service_limited",
                "Graph returned an empty or repeated page while reporting more results",
            ));
        }
        for hit in hits {
            let resource = hit
                .get("resource")
                .ok_or_else(|| GraphError::new("invalid_response", "Search hit has no resource"))?;
            let mut item = normalize(resource, None, Some(hit));
            if request.target == "site" {
                let mut site = resource.clone();
                site["@odata.type"] = json!("#microsoft.graph.site");
                item = normalize(&site, None, Some(hit));
            }
            context.push(item)?;
        }
        offset += hits.len();
        context.update(|i| {
            i.pages += 1;
            i.reported_total = container["total"].as_u64();
            i.message = format!("{} results collected", i.collected);
        });
        if !more {
            return Ok("exhausted".into());
        }
        if context
            .limits
            .max_results
            .is_some_and(|limit| context.info().collected >= limit)
        {
            return Err(GraphError::new("user_limited", "Result limit reached"));
        }
    }
}

pub(crate) async fn children(context: &Context, item: &Item) -> Result<Vec<Item>> {
    let drive = required(&item.reference.drive_id, "a drive ID")?;
    let url = if item.kind == "drive" {
        context
            .client()
            .endpoint(&["drives", drive, "root", "children"])
    } else {
        context.client().endpoint(&[
            "drives",
            drive,
            "items",
            required(&item.reference.item_id, "an item ID")?,
            "children",
        ])
    };
    let mut items = Vec::new();
    let mut memory = 0;
    collect_pages(context, url, Some(drive), |item| {
        memory += serde_json::to_vec(&item).map_or(0, |v| v.len()) * 2 + 512;
        if memory > 16 * 1024 * 1024 {
            return Err(GraphError::new(
                "resource_limited",
                "A single folder's metadata exceeds 16 MiB",
            ));
        }
        items.push(item);
        if items.len() > 100_000 {
            return Err(GraphError::new(
                "resource_limited",
                "A folder exceeds 100,000 children",
            ));
        }
        Ok(())
    })
    .await?;
    Ok(items)
}

async fn collect_pages(
    context: &Context,
    initial: Url,
    drive: Option<&str>,
    mut accept: impl FnMut(Item) -> Result<()>,
) -> Result<()> {
    let mut next = Some(initial);
    let mut seen = HashSet::new();
    while let Some(url) = next {
        if !seen.insert(url.to_string()) {
            return Err(GraphError::new(
                "service_limited",
                "Graph repeated a listing continuation",
            ));
        }
        let value = context.json(Method::GET, url, None).await?;
        let rows = value["value"].as_array().ok_or_else(|| {
            GraphError::new("invalid_response", "Graph listing has no value array")
        })?;
        for row in rows {
            accept(normalize(row, drive, None))?;
        }
        context.update(|i| {
            i.pages += 1;
            i.message = format!("{} items collected", i.collected);
        });
        next = value["@odata.nextLink"]
            .as_str()
            .map(|url| context.client().continuation(url))
            .transpose()?;
    }
    Ok(())
}

pub(crate) async fn browse(context: &Context, reference: &ResourceRef) -> Result<String> {
    let item = resolve(context, reference).await?;
    context.update(|i| {
        i.resource = Some(item.clone());
        i.message = format!("Opening {}", item.name);
    });
    if item.kind == "site" {
        let site = required(&item.reference.site_id, "a site ID")?;
        collect_pages(
            context,
            context.client().endpoint(&["sites", site, "drives"]),
            None,
            |mut item| {
                item.kind = "drive".into();
                item.reference.kind = ResourceKind::Drive;
                item.reference.drive_id = item.properties["id"].as_str().map(str::to_owned);
                item.reference.item_id = None;
                item.reference.site_id = Some(site.into());
                item.parent = Some(ResourceRef {
                    kind: ResourceKind::Site,
                    site_id: Some(site.into()),
                    ..ResourceRef::default()
                });
                context.push(item)
            },
        )
        .await?;
    } else if matches!(item.kind.as_str(), "drive" | "folder") {
        let drive = required(&item.reference.drive_id, "a drive ID")?;
        let url = if item.kind == "drive" {
            context
                .client()
                .endpoint(&["drives", drive, "root", "children"])
        } else {
            context.client().endpoint(&[
                "drives",
                drive,
                "items",
                required(&item.reference.item_id, "an item ID")?,
                "children",
            ])
        };
        collect_pages(context, url, Some(drive), |mut child| {
            if child.reference.site_id.is_none() {
                child.reference.site_id = item.reference.site_id.clone();
            }
            context.push(child)
        })
        .await?;
    } else {
        return Err(GraphError::new(
            "invalid_input",
            "This item is a file, not a folder",
        ));
    }
    Ok("exhausted".into())
}
