# Rust Crates

Rust workspace members belong in this directory. The
[integration guide](../ai-docs/integration.md) owns their dependency direction.

| Crate | Purpose |
|---|---|
| `graph-core` | Shared Graph client, resource resolution, jobs and downloads |
| `graph-cli` | Direct command-line frontend |
| `graph-web` | Local Axum API and embedded static interface |

## Adding a crate

1. Create the crate under `crates/`, using `cargo new --lib --vcs none
   crates/<crate-name>` for a library or `--bin` for an application.
2. Register its path in the root manifest's `workspace.members` list.
3. Declare third-party and local crate dependencies at the workspace root,
   then inherit them in member manifests as required by the
   [coding rules](../ai-docs/coding-rules.md).
4. Add the component's owning documentation to the
   [documentation index](../ai-docs/README.md) and record its boundaries in
   the [integration guide](../ai-docs/integration.md).
5. Follow the [development and testing guide](../ai-docs/testing.md).

Introduce crate families only when actual components need them.
