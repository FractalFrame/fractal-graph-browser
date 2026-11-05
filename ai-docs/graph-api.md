# Graph API

Owner: `graph-core/src/client.rs` and `operations.rs`. See
[Connections](connections.md) for credentials, [Result format](results-format.md)
for identities, [Jobs](jobs.md) for execution and [Downloads](downloads.md) for
file-content handling.

The default API base is `https://graph.microsoft.com/v1.0`. The executables
accept a loopback HTTP mock base for testing. Other upstream origins are not
accepted. Graph continuation URLs must remain within the base's origin and
path. IDs are encoded as URL path segments. Imported URLs are never fetched as
arbitrary HTTP resources.

Search sends `POST /search/query` with one request, entity type `driveItem` or
`site`, KQL `queryString`, `from` and `size`. Default page size is 200; accepted
range is 1–500. A separate site scope becomes a grouped `AND path:"..."`
restriction. A supplied site ID is resolved to its web URL first.

Advance offsets by raw hits, deduplicate normalized results separately and
continue while `moreResultsAvailable` is true. Only explicit service exhaustion
produces `completion: exhausted`. Empty or repeated pages claiming more results
produce a service-limited outcome. Reported totals do not control the loop.
Application search requires a region and stops before requesting offsets above
1,000. The endpoint supports work/school search; personal-account search is not
implemented. [Search API](https://learn.microsoft.com/en-us/graph/api/search-query?view=graph-rest-1.0),
[application restrictions](https://learn.microsoft.com/en-us/graph/search-concept-searchall).

Supported browsing routes are sites by ID or hostname/path; site `drives`;
delegated `me/drive`; explicit `users/{id}/drive` and `drives/{id}`;
`drives/{drive}/items/{item}`; root/item `children`; and
`sites/{site}/lists/{list}/items/{item}/driveItem`. Listings drain every
`@odata.nextLink`. User-facing pagination reads local job results.

Resolve missing item IDs through a known SharePoint list reference or a
validated path relative to a matching document library's web URL. A search hit
ID is not assumed to be a drive-item ID. Normalize explicit `remoteItem`
references to target identity. Unknown/unresolvable hits remain displayable.

Requests share pooled clients, per-connection rate limits and separate
interactive/background semaphore lanes. Retry transient network errors and
HTTP 429/5xx up to five attempts. Honor integer or HTTP-date `Retry-After`;
otherwise use bounded exponential delays. Graph errors preserve request IDs
while bearer strings are redacted. Metadata pages are bounded to 16 MiB.
Connect timeout is 15 seconds; metadata request timeout is 60 seconds.
