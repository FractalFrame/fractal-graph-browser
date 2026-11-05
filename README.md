# Fractal Graph Browser

Local SharePoint and OneDrive for Business search, browsing and background
downloads using a supplied Microsoft Graph bearer token. Includes a CLI and
an Axum server with an embedded, dependency-free browser interface.

## Run

```powershell
cargo run -p graph-web
```

Open [the local interface](http://127.0.0.1:8787), set a connection, and search
or open a site/drive. Files download only through the Download action. Output
lives in `downloads/` beside the executable, including when launched from a
different working directory. Tokens and result collections remain in memory;
export/import JSON to retain results.

Build both executables with `cargo build --release --workspace`. They are
`target/release/graph-web.exe` and `target/release/graph-cli.exe` on Windows.
The server binds to loopback and defaults to port 8787.

## CLI

```powershell
# Alternatively pass --access-token explicitly.
graph-cli search --query 'invoice path:"https://contoso.sharepoint.com/sites/Finance"' --request-rate 2 --export results.json
graph-cli sites --query Finance
graph-cli list --site 'https://contoso.sharepoint.com/sites/Finance'
graph-cli list --drive-id '<drive-id>' --item-id '<folder-id>'
graph-cli properties --drive-id '<drive-id>' --item-id '<item-id>'
graph-cli download --drive-id '<drive-id>' --item-id '<item-id>' --parallel 4 --bandwidth 8MiB/s
```

The CLI reads `GRAPH_ACCESS_TOKEN` when `--access-token` is omitted. Use
`graph-cli --help` and subcommand help for limits and resource addressing.
Application-token searches require `--application --region <region>`.

An access token cannot renew itself. Obtain a replacement externally, update
the UI connection, then resume authentication-paused jobs. No refresh-token or
OAuth sign-in flow is implemented. See [Connections](ai-docs/connections.md).

Search collects all API-retrievable pages automatically. User limits, service
limits and failures produce explicit partial outcomes. Graph Search's
application-token deep-paging restrictions still apply. See
[Graph API behavior](ai-docs/graph-api.md).

## Repository layout

| Path | Purpose |
|---|---|
| [AGENTS.md](AGENTS.md) | Agent entry point and documentation routing |
| [ai-docs/](ai-docs/README.md) | Current engineering contracts and coding rules |
| [crates/](crates/README.md) | Rust workspace members |
| [plans/](plans/README.md) | Implementation plans and investigations |
| [Cargo.toml](Cargo.toml) | Workspace membership and shared dependencies |

Start with the [documentation index](ai-docs/README.md) before changing the
repository. Follow the [coding rules](ai-docs/coding-rules.md) and
[development and testing guide](ai-docs/testing.md).
