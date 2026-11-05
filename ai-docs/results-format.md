# Result format

Owner: `graph-core/src/model.rs` and browser validator `static/results.js`.
See [Graph API](graph-api.md) for resolution, [Jobs](jobs.md) for completion,
[Web API](web-api.md) for transport and [UI](ui.md) for interactions.

A normalized row contains `key`, `name`, `kind`, optional `size`, `modified`,
`web_url`, `rank`, `reference`, optional `parent`, `summary`, `remote`, and
allowlisted captured `properties`. Kinds are `file`, `folder`, `site`, `drive`,
and unclassified `item`. Canonical identity uses drive/item pairs for items,
site identity/URL for sites and drive ID for libraries. Unresolved hits retain
their search identity until explicitly resolved; a hit ID is not a file ID.

Resource references contain a `kind` (`site`, `drive`, `me`, `user`, `item`) and
optional `site_id`, `site_url`, `drive_id`, `item_id`, `user_id`, `list_id`,
`list_item_id`, `path`, `web_url`. No arbitrary fetch URL is accepted. Unknown
reference input fields are rejected. All data from Graph/imports is displayed
as text; summaries never execute HTML. The [interface](ui.md) displays a readable
excerpt beneath each search item's name while exports preserve the original
Graph summary string.

JSON export has this envelope:

```json
{
  "format": "fractal-graph-browser-results",
  "schema_version": 1,
  "captured_at": 1793872800,
  "job": {"kind":"search","state":"completed","message":"Complete"},
  "items": []
}
```

Actual exports contain the full current job summary, including original query,
scope, reported totals and completion reason. Export holds a consistent job
snapshot and includes every collected row, independent of displayed page.
Running snapshots preserve their running status. Only the current schema is
accepted; there are no migration readers.

Allowlisted properties omit bearer credentials, signed download URLs and Graph
continuation URLs. Import rejects unknown envelope/row/reference fields,
duplicate identities, invalid resource kinds, credential-bearing field names,
excessive nesting and invalid row metadata. Imports are capped at 64 MiB and
100,000 rows. Validate before replacing the displayed collection.

Import occurs wholly in browser memory with its captured timestamp/status.
Captured properties, pagination, sorting and re-export work without a token.
Remote navigation, live properties and downloading require explicit actions
and a selected connection. Imported references confer no authority: the backend
re-resolves them through Graph. No token or server connection is imported.
