# @raptr/cloud

Raptr Cloud at `api.raptr.dev`: accounts (passkeys), organisations with roles and
per-server grants, pairing machines, and the remote-access relay for the control protocol.
**Release 2**; today it's a placeholder that answers `/health`.

- Cloudflare Workers + Hono; a Durable Object per machine; D1 for accounts and orgs.
- Engines connect out to it over WebSocket and speak the same JSON-RPC protocol as the
  desktop app ([0001](../../../docs/decisions/0001-control-protocol.md)); the React app
  reaches them through `@raptr/protocol`'s `websocket` transport.
- Decisions: [0002](../../../docs/decisions/0002-link-and-tunnel.md),
  [0005](../../../docs/decisions/0005-organisations.md),
  [0007](../../../docs/decisions/0007-stack.md).

```sh
pnpm --filter @raptr/cloud dev     # wrangler dev on http://localhost:8787
```

Player traffic never goes through here: that's the relay (`crates/raptr-relay`, release 3).
