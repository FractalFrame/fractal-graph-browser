# Jobs

Owner: `graph-core/src/engine.rs`. See [Graph API](graph-api.md),
[Downloads](downloads.md), [Web API](web-api.md) and [Result format](results-format.md).

Search, browse and download commands create independent Tokio tasks. Properties
requests run directly in the interactive lane. Every job records its connection,
kind, state, revision, timestamps, counts, message and completion reason. No
metadata lock is held across network or file I/O.

States are `queued`, `running`, `auth_required`, `completed`, `partial`,
`failed` and `cancelled`. Authentication pauses retain the current request and
await explicit resume after [manual token replacement](connections.md).
Cancellation and elapsed-time limits interrupt retry waits and transfers as
well as requests. Stopping a collection preserves rows; stopping a transfer
preserves completed files.

Completion reasons include `exhausted`, `downloaded`, `user_limited`,
`service_limited`, `resource_limited`, `partial`, `cancelled` and error codes.
Only clean operations are completed; incomplete outcomes remain partial/failed.
An optional max-results limit applies to unique retained rows. Time limits
measure the whole job, including authentication waits. Default job request rate
is two/second and the connection's shared rate is an additional limit.

The default result accounting budgets are 64 MiB/job and 256 MiB/process,
estimated as twice serialized normalized row size plus per-row overhead. Limits
produce explicit partial outcomes. There are at most 128 retained jobs; release
terminal jobs to free their result budget and slot. Active jobs cannot be
released. No automatic eviction of referenced results occurs. Error detail lists
retain their first 1,000 entries; aggregate failure counts continue increasing.

Broadcast events contain job IDs and revisions; buffers hold 256 events. Slow
subscribers resynchronize from snapshots instead of blocking producers. A tab
closing does not cancel jobs. Restarting the server clears all connections,
jobs and results. Only explicit JSON exports and downloaded files persist.
