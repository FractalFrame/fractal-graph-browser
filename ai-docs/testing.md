# Development and Testing

Follow the [coding rules](coding-rules.md). The [integration guide](integration.md)
owns the component and dependency map; the [documentation index](README.md)
routes to component-specific verification when components exist.

## Workspace checks

Run from the repository root:

```text
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo test --workspace
node scripts/test-ui.mjs
```

Use `--offline` after dependencies are fetched. Integration tests bind ephemeral
loopback listeners; the execution environment must permit local TCP connections.
Tests use synthetic tokens and metadata and never contact Microsoft Graph.

`graph-core/tests/flows.rs` covers paging/deduplication, manual token replacement
at a failed page, partial outcomes, throttling, application paging limits,
recursive download structure, redirect credential stripping, byte budgets,
cancellation cleanup, memory accounting and concurrent browsing.
`graph-cli/tests/commands.rs` runs the actual executable from another working
directory and verifies search export and executable-relative downloaded output.
`graph-web/tests/http.rs` covers embedded UI delivery, session/Origin/Host
checks, local result pagination, export and SSE. `scripts/test-ui.mjs` checks
JSON import shape/credential rejection, sequential include/exclude rules and
step counts, file-parent/container navigation targets, pagination and formatting.

## Browser verification

```powershell
cargo run -p graph-web --example mock-demo -- --bind 127.0.0.1:0
```

Open the unique local URL printed by the process. Port zero requests an unused
port from the OS; the preview never connects to an existing production interface.
This example uses a synthetic in-process Graph
server and connection. Search `invoice`, open the Invoices folder, test file
and folder menus/downloads, export/re-import JSON, and use a second tab for
site search/navigation. The example writes synthetic downloads below its own
executable directory. Stop it before rebuilding the example on Windows.

Check keyboard/focus behavior, narrow and desktop layouts, stale-response
handling and concise UI copy. Verify the [theme toggle](ui.md) in both themes,
including results, status badges, notices, menus and Properties. Check that
the choice survives reload and that switching still works with local storage
unavailable. Real tenant access remains a separate smoke test
using an externally obtained access token with suitable permissions.

Use focused package tests during development and verify affected consumers
when changing a shared contract. Add actual platform requirements, fixtures,
integration commands, and test ownership here or in linked component pages
as they are introduced. Do not document unimplemented harnesses or claim
checks passed when they could not run.
