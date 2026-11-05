# Fractal Graph Browser Documentation

This directory is the canonical current engineering reference. Document
detailed behavior once, in the page that owns the contract, and link to that
page from its consumers.

## How to navigate

1. Start with the ownership index below.
2. Follow the owner for the contract or workflow being changed.
3. Follow component-specific links when components are introduced.

## Canonical ownership

| Subject | Canonical documentation |
|---|---|
| Compatibility, configuration, dependencies, and documentation rules | [Coding rules](coding-rules.md) |
| Component boundaries, dependency direction, and artifact handoffs | [Component integration](integration.md) |
| Workspace development and verification commands | [Development and testing](testing.md) |
| Credentials, connection settings and manual token replacement | [Connections](connections.md) |
| Graph request construction, addressing and collection completeness | [Graph API](graph-api.md) |
| Scheduling, job lifecycle, retention and resource limits | [Jobs](jobs.md) |
| Recursive transfers, output paths and transfer budgets | [Downloads](downloads.md) |
| Local HTTP routes, session guard and SSE | [Web API](web-api.md) |
| Interface interactions, local view state and browser events | [Browser interface](ui.md) |
| Normalized result records and JSON interchange | [Result format](results-format.md) |

## Component map

`graph-core` owns the shared client and operations; `graph-cli` invokes it
directly; `graph-web` exposes it through a local HTTP API and serves static
browser assets. See [Component integration](integration.md) for the source map.

## Documentation maintenance

Keep this index concise. When adding a component or moving a contract, update
the owner, this index, and affected cross-references in the same change.
Current contract pages describe current behavior directly; index only current
contract pages and current measurements. Consumer pages link to the owner
instead of copying layouts, constant tables, algorithms, or lifecycle rules.

See the [repository overview](../README.md) for the folder layout and planning
entry point, and the [crate guide](../crates/README.md) for adding Rust members.
