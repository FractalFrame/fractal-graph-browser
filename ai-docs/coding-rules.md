# Coding Rules

These rules apply across every component indexed by the
[documentation home](README.md). Component ownership and dependency direction
are defined in [Component integration](integration.md).

## Compatibility

Implement and accept only the codebase's current contracts and data formats.
Do not add alternate readers, writers, aliases, migration paths, or version
bridges.

When a contract changes, update the code and data format directly to the new
contract.

## Configuration

Use the builder pattern when complex items need configuration.

Prefer builders when construction requires multiple parameters, optional
settings, validation, staged setup, or defaults that should remain explicit at
the call site.

## Dependencies

Add dependencies only to the root `Cargo.toml` under `[workspace.dependencies]`.

Workspace members must depend on shared dependencies through workspace
inheritance only:

```toml
[dependencies]
serde.workspace = true
```

Do not put dependency versions directly in member crate manifests.

## Documentation

Document each contract in one canonical owner page. Other pages may summarize
the consequence for their component, but must link to the owner instead of
copying layouts, constant tables, algorithms, or lifecycle rules.

Keep the ownership index in [the documentation home](README.md) current. When a
behavior changes, update its owner and every affected cross-reference in the
same change. Current contract pages must state behavior directly and link only
to current contract or measurement pages.
