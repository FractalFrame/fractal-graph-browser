# Connections

Owner: `graph-core/src/client.rs`. [Web API](web-api.md) owns transport and
[Jobs](jobs.md) owns authentication-paused operation behavior.

Connections contain an opaque ID, label, bearer token, outbound User-Agent,
optional tenant ID/region, token kind (`delegated` or `application`), request
rate and revision. Defaults are delegated, four Graph requests/second, and:

```text
Mozilla/5.0 (Windows NT 10.0; Win64; x64)
```

Connection input patches validate completely before mutation. Omitted fields
retain their values. The token is an opaque string; a pasted `Bearer ` prefix
is removed. Token values never appear in connection responses, logs or exports.
Up to 16 connections live in server memory. Clearing one removes its credentials
and cancels its jobs. Use a new connection when changing account/tenant; an
existing job retains its connection ID. The tenant ID is context only.

There is no automatic token renewal. After Graph returns HTTP 401, a background
job pauses at its current request. Obtain another access token externally,
update the connection and explicitly resume the job. Concurrent requests waiting
on that job are awakened together; collected pages are retained. CLI commands
cannot receive an interactive replacement, so they export retained results and
exit with a diagnostic instead. No refresh tokens or OAuth client credentials
are accepted or stored. Access tokens authorize API calls; refresh tokens are
separate credentials used to acquire new access tokens.
[Microsoft access tokens](https://learn.microsoft.com/en-us/entra/identity-platform/access-tokens),
[Microsoft refresh tokens](https://learn.microsoft.com/en-us/entra/identity-platform/refresh-tokens).

Replacing a token affects subsequent requests in every tab/job using the
connection. Already issued preauthenticated content transfers can finish;
pending Graph requests use the replacement. Live Properties calls return an
authentication error directly instead of creating paused jobs.
