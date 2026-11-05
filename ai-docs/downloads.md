# Downloads

Owner: `graph-core/src/download.rs`. [Graph API](graph-api.md) owns resource
resolution and [Jobs](jobs.md) owns scheduling/cancellation.

A Download command re-resolves the selected file, folder or drive. Sites are not
download targets. Folder traversal drains child pages, collects unique file
identities, preserves empty directories and records inaccessible/unsupported
items. Shortcuts are skipped during recursive traversal; explicitly selecting
a shortcut resolves its target. A folder listing is limited to 100,000 children
and 16 MiB of estimated normalized metadata. Collected metadata also consumes
the job/process [result budgets](jobs.md). Enumeration precedes file transfers.

Default output is `<executable-directory>/downloads/`, never relative to the
launch working directory. File roots use their filename stem; folder/drive roots
use the selected name. Each job reserves a distinct directory. Existing roots
get a suffix; intra-tree case/name collisions get stable identity suffixes.
Sanitize Windows device names, separators, controls and trailing periods/spaces.
Reject traversal and symlink/reparse-point ancestors. An unwritable output root
is an error; there is no silent fallback destination.

GET the item's Graph `/content` endpoint and follow fresh Graph-issued content
locations with a separate client that has no Authorization header. Redirects
are bounded to five hops and require HTTPS/public hostnames outside loopback
mock mode. Signed URLs are never retained in result/export data. Content read
timeout is 60 seconds. [Graph content contract](https://learn.microsoft.com/en-us/graph/api/driveitem-get-content?view=graph-rest-1.0).

Transfers use bounded chunks and temporary `.part` files in the destination
directory. Validate available content length and captured item size; persist
without clobbering an existing destination. Transient/expired-location failures
retry from a fresh URL/temp file up to three attempts. Cancellation/error drops
unfinished temporary files. A process crash can leave partial files; no restart
resume or blind range append is implemented.

Global concurrency defaults to four file transfers; job parallelism is 1–16.
Optional bandwidth is aggregate bytes/second across workers. The max-files
budget counts admitted unique files. The max-bytes budget counts bytes admitted
for writing, including retried/partial work. Received bytes are reported
separately and may include an in-flight chunk beyond the write cap. Budgets and
request deadlines interrupt transfers; completed files remain. Failures/skips
yield a partial folder outcome and per-item diagnostics.
