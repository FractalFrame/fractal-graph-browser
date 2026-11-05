# Graph browser design and implementation plan

Status: implemented and verified with synthetic Graph responses, 5 November 2026.

Verification: all 11 Rust tests pass, including the executable CLI flow;
browser checks cover streaming search, file/folder downloads, site navigation,
independent tabs, properties, token replacement and JSON export/import.
Release builds and UI data checks pass. Real-tenant verification requires a
user-provided access token and has not been performed. Current behavior is
documented in the [engineering index](../ai-docs/README.md).

Build a local Rust application for searching SharePoint and OneDrive content,
browsing sites, document libraries, folders and files, and explicitly downloading
selected files or complete folders. A supplied Graph bearer token authorizes raw
HTTP requests. The same backend serves a small CLI and an Axum application with
embedded, dependency-free HTML, CSS and JavaScript.

Follow the existing [coding rules](../ai-docs/coding-rules.md),
[integration documentation](../ai-docs/integration.md), and
[verification guidance](../ai-docs/testing.md). This plan describes future
behavior; current contract pages will change alongside implementation.

## Architecture

| Crate | Responsibility |
|---|---|
| `graph-core` | Typed Graph client, query construction, item resolution, search collection, browsing, download engine, limits, cancellation, and in-memory jobs |
| `graph-cli` | Clap commands exercising the same backend: search, sites, list, properties, and download |
| `graph-web` | Axum routes, command dispatch, events, application session, and embedded static interface; Clap startup options and anyhow error context |

`graph-cli` and `graph-web` depend on `graph-core`. The core has no Axum or UI
dependency. Web handlers validate application commands and dispatch them; the
core is the single owner of actual Graph HTTP request construction.

```text
crates/
  graph-core/src/
  graph-cli/src/
  graph-web/
    src/
    static/
      index.html
      app.css
      app.js
      api.js
      results.js
      events-worker.js
```

Use Tokio and reqwest for asynchronous work, Serde/serde_json for data, Clap for
the executable interfaces, and Axum for HTTP. Use typed core errors so the UI
can distinguish authentication, permissions, throttling, missing items and local
I/O failures; use anyhow at executable boundaries. All dependency declarations
belong in root `workspace.dependencies`. Use builders for connection, search and
download configurations. No Graph SDK, frontend framework, npm build or CDN is
needed. Embed static assets into the web executable.

Reuse pooled HTTP clients. Axum supports SSE responses, and Tokio semaphores
provide asynchronous concurrency control. These are suitable building blocks
for the proposed job engine. [reqwest client](https://docs.rs/reqwest/latest/reqwest/struct.Client.html),
[Axum SSE](https://docs.rs/axum/latest/axum/response/sse/index.html),
[Tokio semaphore](https://docs.rs/tokio/latest/tokio/sync/struct.Semaphore.html).

## Connections and tokens

A collapsible Connection panel contains a masked bearer-token input, Set or
Update and Clear actions, optional tenant ID, site URL or ID, an outbound
User-Agent field, and advanced token-kind and region settings. The default
outbound User-Agent is exactly:

```text
Mozilla/5.0 (Windows NT 10.0; Win64; x64)
```

The server sets this header on outbound HTTP requests. It does not depend on
changing the browser's own User-Agent.

Keep credentials in memory behind opaque connection IDs. Tabs may share a
connection, but their queries, scopes, selected rows and navigation histories
remain independent. Updating a connection's token is explicit and affects that
connection's subsequent requests, including its jobs. Show that scope in the
panel. Use a new connection when changing tenant or account; replacing an expired
access token should preserve the same identity. Do not move existing jobs silently
to another connection.

The server never returns stored tokens, includes them in URLs, writes them to
disk, logs them, or exports them. Clear the input after submission. Optional JWT
claim inspection provides display hints only; Graph determines actual access.
The application cannot renew an access token. The user obtains a new access
token externally, pastes it into connection settings and explicitly resumes
paused jobs. No refresh token, OAuth sign-in or token acquisition is implemented.

An optional tenant ID provides context; it neither replaces the tenant in a
token nor locates a particular site's document libraries. Site IDs and site
URLs supply browsing/search scope. Application-token searches also require a
region. The target search service is SharePoint Online and OneDrive for
Business: `/search/query` does not support personal Microsoft accounts.
[Query permissions](https://learn.microsoft.com/en-us/graph/api/search-query?view=graph-rest-1.0),
[search request region](https://learn.microsoft.com/en-us/graph/api/resources/searchrequest?view=graph-rest-1.0).

Bind the web application to loopback by default. Protect local command routes
with an application session and same-origin checks, particularly token updates
and download creation. Requests carry a connection ID rather than repeatedly
returning Graph credentials to JavaScript.

## Search collection and completeness

Provide Files and folders and Sites search modes. Use raw
`POST https://graph.microsoft.com/v1.0/search/query`, with `driveItem` or `site`
as the selected entity type. Keep the user's KQL intact. A separate scope
control can add a grouped restriction such as:

```text
(invoice OR receipt) AND path:"https://contoso.sharepoint.com/sites/Finance"
```

Display the effective query before submission. Resolve a supplied site ID to its
site URL before constructing a path restriction. Do not confuse site IDs,
drive IDs, list-item IDs and drive-item IDs. The Graph search documentation
describes KQL path restrictions and entity-specific search.
[SharePoint and OneDrive search](https://learn.microsoft.com/en-us/graph/search-concept-files).

One Search action starts one background collection job. The backend fetches
Graph pages automatically, streams arriving results, and continues until the
service reports no more results or an explicit stopping condition applies.
Changing the displayed page never triggers another Graph search.

Graph itself requires paging. Its overview describes an upper page size of
1,000 for SharePoint/OneDrive and suggests 200; the searchRequest reference
currently says 500. Start with 200 and keep the configured ceiling conservative
at 500 until validated against the target service. Neither number is a total
result limit. [Search paging overview](https://learn.microsoft.com/en-us/graph/api/resources/search-api-overview?view=graph-rest-1.0),
[searchRequest reference](https://learn.microsoft.com/en-us/graph/api/resources/searchrequest?view=graph-rest-1.0).

Application-permission searches have a documented deep-paging restriction,
including offsets above 1,000. Such tokens cannot promise arbitrary exhaustive
retrieval. Expose the limitation and support narrowing the query/scope; do not
silently partition the query or substitute a different search operation.
[Application-permission limitations](https://learn.microsoft.com/en-us/graph/search-concept-searchall).

Collection rules:

- Increment the remote offset by the raw hits consumed, before deduplication.
- Deduplicate by canonical resource identity when it is available. Preserve
  distinct unresolved hits until identity can be established.
- Preserve rank, reported totals and search provenance. Reported totals are
  informative; service exhaustion determines completion.
- Detect empty or repeated pages that still claim more results; stop visibly
  with a partial result and diagnostic instead of looping.
- Keep collected rows usable and exportable after cancellation or an error.
- Record completion separately from lifecycle: exhausted, user-limited,
  cancelled, service-limited, authentication-required, resource-limited or failed.

Search controls include optional maximum results, elapsed-time budget and
requests per second. Unset result limits mean collect all API-retrievable
matches. Process and per-job memory budgets are explicit resource limits;
hitting one must produce a visible partial outcome, never silent truncation or
automatic disk persistence. Search collection fetches metadata only. File
downloads always require a separate user action.

## Resource identity and browsing

Normalize rows into file, folder, site, drive or unsupported-item records with
name, optional size/type/timestamps, web URL, parent reference and available
site/drive/item/list identifiers. A search hit ID is not automatically a
drive-item ID. If the response lacks a usable drive/item pair, resolve through
known site/list identifiers or a validated drive-relative path when the user
opens, inspects or downloads the item. Retain unresolved rows for display.

| Operation | Graph request |
|---|---|
| Open site by URL | `GET /sites/{hostname}:/{relative-path}` |
| Open known site | `GET /sites/{site-id}` |
| List document libraries | `GET /sites/{site-id}/drives` |
| Open delegated user's OneDrive | `GET /me/drive` |
| Open explicit user/drive with suitable permissions | `GET /users/{user-id}/drive` or `GET /drives/{drive-id}` |
| Read item/properties | `GET /drives/{drive-id}/items/{item-id}` |
| Browse root or folder | `GET /drives/{drive-id}/root/children` or `GET /drives/{drive-id}/items/{item-id}/children` |
| Resolve a SharePoint list item to a file/folder | `GET /sites/{site-id}/lists/{list-id}/items/{item-id}/driveItem` |

Use the documented [site addressing](https://learn.microsoft.com/en-us/graph/api/site-getbypath?view=graph-rest-1.0),
[drive listing](https://learn.microsoft.com/en-us/graph/api/drive-list?view=graph-rest-1.0),
[item addressing](https://learn.microsoft.com/en-us/graph/api/driveitem-get?view=graph-rest-1.0),
and [folder children](https://learn.microsoft.com/en-us/graph/api/driveitem-list-children?view=graph-rest-1.0)
operations. Drain each folder listing's `@odata.nextLink` automatically and
paginate the collected listing inside the application. `/me` applies to
delegated connections; application connections use explicit resource IDs.

Resolve `remoteItem` references to their target identity for explicit
navigation or download. Recursive download traversal stays within the selected
tree and does not automatically cross shortcuts into other drives; report
skipped references. Track visited identities to prevent cycles.
[Remote-item identity](https://learn.microsoft.com/en-us/graph/api/resources/remoteitem?view=graph-rest-1.0).

Keep an actual resource-parent link distinct from browser Back and Return to
search. Resolve missing parent IDs on demand. At a drive root, Up returns to the
site/library selection where applicable. Navigation responses carry a view
generation so a late result cannot replace a newer folder view.

## Background jobs and multiple tabs

Each operation has an ID, connection ID, kind, lifecycle, progress, cancellation
handle, timestamps and completion reason. Search and listing jobs retain their
results in memory. Download jobs retain their queue and per-file outcomes there.
Use short-held metadata locks; hold no shared lock across network or file I/O.

Separate interactive metadata work, search collection and file-transfer work
into bounded scheduling lanes. Reserve capacity for browsing and token updates
while downloads run. Start with four concurrent file transfers, configurable
globally and per job. Apply request-rate limits across a connection as well as
per job, so opening tabs does not multiply the allowed request rate.

On HTTP 429, honor `Retry-After`; use bounded retry/backoff for transient
failures. Respect the user's overall deadline while waiting. Authentication
failures pause affected operations for token replacement and explicit resume;
permissions failures become actionable outcomes. Retries consume the same rate
budget as ordinary requests. [Graph throttling guidance](https://learn.microsoft.com/en-us/graph/throttling).

Commands use JSON HTTP requests. SSE carries batched results, job updates and
completion events, with job IDs and sequence numbers. Reconnecting clients can
recover a snapshot and missing result ranges from the in-memory job store. A
slow subscriber must not block the job; bound replay buffers and resynchronize
when necessary. Closing a tab does not cancel an explicitly started download.

Use one shared SSE connection through a same-origin SharedWorker, multiplexing
updates to tabs. This avoids allocating one permanent connection per job or
per tab. Feature-detect the worker and use short snapshot polling when it is
unavailable. Browser SSE connection limits matter when several tabs are open.
[SSE behavior](https://developer.mozilla.org/en-US/docs/Web/API/Server-sent_events/Using_server-sent_events),
[SharedWorker](https://developer.mozilla.org/en-US/docs/Web/API/SharedWorker).

Application state is transient: no SQLite, database, localStorage, IndexedDB,
automatic result files or persisted tokens. Keep active/referenced jobs until
released; make retention of unreferenced completed jobs bounded and explicit.
A server restart clears jobs and connection state. Completed downloaded files
and explicitly exported JSON remain on disk.

## Downloads

The Download action starts a backend job for the explicitly chosen file,
folder or document-library root. Downloading a folder recursively enumerates
its children, preserving relative structure and empty directories. Sites
navigate to their document libraries; they do not trigger site-wide downloads.

Use `GET /drives/{drive-id}/items/{item-id}/content` to obtain a fresh download
location. Graph returns a redirect to a temporary preauthenticated URL. Follow
that location with a separate HTTP client carrying no Graph Authorization
header. Use Graph-issued locations immediately and obtain new ones as needed.
Do not accept saved/imported download URLs as fetch targets.
[Download content contract](https://learn.microsoft.com/en-us/graph/api/driveitem-get-content?view=graph-rest-1.0).

Write below the executable's directory, independent of the working directory:

```text
<executable-directory>/downloads/Invoices/2026/invoice.pdf
<executable-directory>/downloads/report/report.pdf
```

The first example selects folder Invoices; the second selects file report.pdf
and uses its stem as the job directory. Reserve a distinct root for every job,
adding a suffix when a root already exists. Within the tree, use deterministic
source-identity suffixes for sanitized-name collisions. Report an unwritable
executable directory instead of silently writing elsewhere.

Stream bytes into bounded buffers and `.part` files; finalize completed files
without overwriting existing output. Constrain every path to the download root,
sanitize Windows names/reserved names and separators, detect case-insensitive
collisions, and reject traversal and symlink/junction escapes. Coordinate output
reservations across concurrent jobs. Treat unknown sizes honestly and report
files that disappear, change or become inaccessible during traversal/transfer.

Download controls include parallel file count, Graph request rate, an aggregate
bytes-per-second cap, optional file-count/total-byte limits, and cancellation.
Enforce aggregate byte limits during streaming, including unknown-length files;
parallel workers share the same byte budget. The total-byte limit counts bytes
admitted for writing, including partial and repeated transfers. Received bytes
are reported separately and can include an in-flight chunk beyond the cap. The file limit
counts distinct selected files admitted to the queue. Count attempted transfer
bytes against bandwidth limits, including retries. Keep completed files on cancel,
remove the current job's unfinished temporary files, and expose per-file failures
or skipped items. A partial folder outcome is never displayed as fully complete.
Crash leftovers may include `.part` files; restart-resume is outside the initial
implementation and must not be implied by ordinary retry support.

## Static interface behavior

Use a compact application bar with connection status, search input, type/scope
controls and a collapsible advanced section for limits. Show breadcrumbs above
a sortable results table; show jobs/downloads in a persistent drawer. Use system
fonts, CSS and native browser APIs. Stream counts and rows without resetting
focus or selection. Use stable row keys and render only the current local page.

Required interactions:

- Click a site or library to navigate into it.
- Click a folder to navigate into it; show an explicit Parent directory row
  and clickable breadcrumbs.
- Click or right-click a file to open its context menu.
- Right-click a folder to open the same context menu.
- The context menu offers Open directory, Download and Properties. Open directory
  opens a container or a file's parent in Browse. Disable Download for unsupported
  resources, such as site records, with a clear reason.
- Properties shows captured metadata first and can explicitly refresh live
  metadata. It never previews or downloads file content automatically.
- Provide keyboard equivalents, visible focus, Escape to dismiss, adjacent
  validation messages, and distinct empty, loading, partial, expired-token,
  access-denied and failed states.

Query edits, browser page changes and switching between Search and Browse do
not stop unrelated jobs. Each tab owns its current view and navigation state.
The jobs drawer can show operations for the selected connection and allows
explicit cancellation, retry/resume where supported, and inspection of failures.

## JSON export and import

Export the entire collected result set, independent of the visible UI page,
using a single current schema. Include format/schema identifiers, query and
scope, collection time, completion reason, counts and normalized records with
their resource references and captured properties. A snapshot exported while
collection is running remains clearly marked as an in-progress snapshot.

Exclude tokens, Authorization headers, connection secrets, Graph continuation
URLs and temporary download URLs. Accept only the current schema; no legacy
readers or migrations. Validate shape, record count and import size. Parse as
data and render names/summaries as text, never executable HTML.

Import occurs in browser memory, enables local pagination, sorting and captured
properties immediately, and sends no Graph request. Label the collection as
imported with its original timestamp/completeness. Navigating to remote contents,
refreshing properties or downloading requires a separately selected live
connection and an explicit user action. Imported IDs/URLs grant no authority:
the backend re-resolves requested resources through Graph.

## Proposed application API and CLI

| Route | Purpose |
|---|---|
| `GET /api/connections` | Connection labels/status only; no stored tokens |
| `POST /api/connections` | Create an in-memory connection |
| `PATCH /api/connections/{id}` | Explicit token/settings update |
| `DELETE /api/connections/{id}` | Clear credentials and stop dependent work |
| `POST /api/searches` | Start a search-collection job; return its ID |
| `POST /api/browse` | Start a site/library/folder-listing job |
| `POST /api/items/properties` | Resolve/read current metadata |
| `POST /api/downloads` | Start an explicitly requested download job |
| `GET /api/jobs` and `GET /api/jobs/{id}` | Inspect jobs and current progress |
| `GET /api/jobs/{id}/results` | Read collected local result ranges for rendering/recovery |
| `GET /api/jobs/{id}/export` | Export a result snapshot as JSON |
| `POST /api/jobs/{id}/cancel` and `/resume` | Cancel work or resume an authentication-paused job |
| `GET /api/events` | Shared SSE stream |

Use typed resource references rather than exposing an arbitrary HTTP proxy.
Import needs no server route. Return structured error codes and safe messages;
include Graph request IDs for diagnosis without credentials.

Illustrative PowerShell CLI commands, with `--access-token` also available
through the `GRAPH_ACCESS_TOKEN` environment variable:

```powershell
graph-cli search --access-token $env:GRAPH_ACCESS_TOKEN --query 'invoice path:"https://contoso.sharepoint.com/sites/Finance"' --max-results 5000 --request-rate 2 --export results.json
graph-cli sites --query Finance
graph-cli list --drive-id '<drive-id>' --item-id '<folder-id>'
graph-cli properties --drive-id '<drive-id>' --item-id '<item-id>'
graph-cli download --drive-id '<drive-id>' --item-id '<file-or-folder-id>' --parallel 4 --bandwidth 8MiB/s
graph-web --bind 127.0.0.1:8787
```

The CLI invokes the core directly, enabling Graph and download behavior to be
tested before the web interface exists. Startup may omit credentials so they
can be supplied through the UI.

## Implementation sequence and acceptance

1. **Core contracts and executable skeletons.** Add the three crates, inherited
   dependencies and `downloads/` ignore. Establish the typed commands, resource
   identity, error and event models. Introduce documentation owners as behavior
   is implemented: `connections.md`, `graph-api.md`, `jobs.md`, `downloads.md`,
   `web-api.md`, `ui.md` and `results-format.md` under `ai-docs/`. Link consumers
   to those owners and update the existing integration map.
2. **Raw Graph client and CLI.** Implement connection builders, exact User-Agent,
   request construction, metadata/site/drive resolution, children paging,
   throttling and a streaming single-file download. Exercise all paths through
   the CLI with mocked HTTP; perform live smoke tests when a token is supplied.
3. **Search and download job engine.** Implement complete available result
   collection, deduplication, terminal reasons, cancellation, memory budgets,
   recursive downloads, output reservations and shared rate/byte limits.
4. **Axum API and events.** Add the typed routes, memory-only connections/jobs,
   SSE snapshots/recovery, local-session checks, static embedding and responsive
   scheduling across simultaneous operations.
5. **Browser UX and JSON workflow.** Build Search/Browse views, required click
   behavior, the item context menu, properties, connection editing, job drawer,
   local pagination, offline imports and complete-result exports. Add the shared
   event worker and polling fallback.
6. **Integration and delivery.** Verify two or more tabs searching, browsing,
   updating tokens and downloading concurrently. Check packaging from a working
   directory different from the executable's directory, update CLI help and
   current engineering docs, and run formatting/workspace checks and tests.

Acceptance tests should demonstrate observable behavior:

- Multiple Graph pages drain from one Search action; changing a local results
  page performs no additional Graph request.
- Duplicate hits do not corrupt offsets; service limits, malformed/repeated
  pages, user caps and errors preserve rows and correct completeness metadata.
- A search can collect metadata while a large file and a recursive folder job
  run; folder navigation remains responsive in another tab.
- No file-content endpoint is requested before an explicit Download action.
- Every child page is traversed; empty folders, denied/deleted files, shortcuts
  and name collisions yield correct output or visible per-item outcomes.
- Aggregate rate/byte limits hold across workers; retries/cancellation leave no
  falsely completed files and cannot overwrite another job's destination.
- A redirected content request never carries the Graph bearer token.
- Expired tokens preserve collected results; replacement and explicit resume
  continue the correct connection's job without changing another tab's view.
- Export/import round-trips all rows and completeness; import works without a
  token, causes zero Graph requests and persists no browser database state.
- Event reconnection/slow tabs recover from local snapshots without restarting
  Graph operations, and a closed tab does not stop its background download.
- Output stays under executable-relative `downloads/`, including adversarial
  names, case collisions and filesystem links; unwritable output is reported.

Keep test fixtures synthetic. Mock transient failures, authentication errors,
Graph redirects and paging boundaries deterministically. Real tenant access is
an optional live verification step using a user-provided token, not a unit-test
dependency.
