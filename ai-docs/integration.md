# Component Integration

This page owns component boundaries, dependency direction, and artifact
handoffs. [Coding rules](coding-rules.md) owns dependency declaration policy;
the [documentation index](README.md) identifies the owners of detailed
contracts.

## Current workspace

The root [Cargo.toml](../Cargo.toml) contains three Rust 2024 members:

```text
graph-cli ──> graph-core <── graph-web ──> embedded HTML/CSS/JavaScript
```

`graph-core/src/client.rs` owns pooled HTTP clients, connection settings and
Graph boundary validation. `model.rs` owns normalized resource data.
`operations.rs` owns search and browsing; `engine.rs` owns transient jobs;
`download.rs` owns recursive transfers and output handling.

`graph-cli` is a thin Clap frontend. `graph-web/src/lib.rs` owns Axum routing,
session checks and events; `main.rs` owns startup. Browser modules live in
`graph-web/static/` and are compiled into the executable through `include_str!`.
No frontend build tool or separate static files are required at runtime.

The core never depends on Axum or either frontend. Shared dependency versions
and local crate paths are inherited from `workspace.dependencies`.

The [Graph client](graph-api.md), [job engine](jobs.md), [download engine](downloads.md),
[HTTP API](web-api.md), [browser interface](ui.md), [connections](connections.md)
and [result format](results-format.md) each have one contract owner.

## Adding components

When introducing a component, add its responsibility, source location, allowed
dependency direction, and any build-time or runtime handoffs here. Link to the
canonical owner of each API, format, lifecycle, or configuration contract;
do not duplicate the contract on this page.

Update the component map in the [documentation index](README.md) and the
relevant [verification guidance](testing.md) in the same change.
