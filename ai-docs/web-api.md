# Web API

Owner: `graph-web/src/lib.rs`. [Jobs](jobs.md), [Connections](connections.md),
[Downloads](downloads.md) and [Result format](results-format.md) own semantics.

`graph-web` binds to loopback, default `127.0.0.1:8787`. Assets are embedded;
there is no runtime dependency on a source tree. Bootstrap with
`GET /api/bootstrap`: the response sets an HttpOnly SameSite=Strict session
cookie and returns a CSRF value, connection summaries and output directory.
The cookie name includes the listening port so separate local instances do not
overwrite one another's session cookie.
Subsequent API calls require that cookie; mutation calls require `X-FGB-CSRF`.
Host/Origin and cross-site checks restrict access to the local application.
No CORS wildcard is enabled. Responses disable caching, framing and sniffing;
CSP restricts scripts, workers and connections to the application's origin.

| Method and path | Request or response |
|---|---|
| `GET /api/connections` | Token-free connection summaries |
| `POST /api/connections` | Connection input including `access_token` |
| `PATCH /api/connections/{id}` | Validated partial connection input |
| `DELETE /api/connections/{id}` | Clear credentials and cancel dependent work |
| `POST /api/searches` | `connection_id`, `query`, optional `target`, `scope`, `limits`, `page_size`; returns 202 + job |
| `POST /api/browse` | `connection_id`, `resource`, optional `limits`; returns 202 + job |
| `POST /api/items/properties` | `connection_id`, `resource`; returns normalized live item |
| `POST /api/downloads` | `connection_id`, `resource`, optional `options`; returns 202 + job |
| `GET /api/jobs` | Retained job summaries |
| `GET /api/jobs/{id}` | Current job summary |
| `GET /api/jobs/{id}/results?offset=0&limit=200` | Local rows, total and revision; maximum 1,000 rows/call |
| `GET /api/jobs/{id}/export` | Entire result snapshot with JSON attachment headers |
| `POST /api/jobs/{id}/cancel` | Cancel job |
| `POST /api/jobs/{id}/resume` | Resume authentication-paused job |
| `DELETE /api/jobs/{id}` | Release a terminal job and its in-memory rows |
| `GET /api/events` | SSE job events and resynchronization notifications |

Example search body:

```json
{"connection_id":"connection-id","query":"invoice","target":"driveItem","limits":{"request_rate":2,"max_results":5000}}
```

`limits` supports `max_results`, `max_seconds`, `request_rate`. Download options
support `parallel`, `bandwidth`, `max_files`, `max_bytes`, `limits`; byte/rate
values are numeric bytes, bytes/second or requests/second as appropriate.
Resource references are defined in [Result format](results-format.md).

API JSON bodies are capped at 1 MiB; imports stay browser-local. Errors are
`{"error":{"code":"...","message":"...","request_id":null}}` with appropriate
4xx/5xx statuses. SSE emits `job` events containing `job_id` and `revision`,
initial/lag-recovery `sync` events, and 15-second keepalives. Snapshot recovery
uses the jobs/results routes; it never restarts a Graph operation.
