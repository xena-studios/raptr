# @raptr/protocol

Raptr's control protocol for TypeScript: the one way the React app talks to an engine.

- `src/protocol.json`: every method's parameter and result JSON Schema and the event
  schema, written by the engine (`RAPTR_WRITE_PROTOCOL=1 cargo test -p raptr-core
  protocol`).
- `src/gen/protocol.ts`: the TypeScript types generated from it (`pnpm --filter
  @raptr/protocol gen`; `check` fails when it's stale). Never edited by hand.
- `src/client.ts`: `RaptrClient`, typed by method: `raptr.call("start", { id })`,
  `raptr.subscribe(onEvent, filter)`.
- Transports: `@raptr/protocol/tauri` (the desktop app's `rpc` and `subscribe` commands),
  `@raptr/protocol/fake` (`FakeEngine`, a believable engine in the browser for UI work and
  tests), and `LineTransport` (JSON-RPC over any line-based connection: the control
  socket, and Raptr Cloud's WebSocket later).

Tests: `pnpm --filter @raptr/protocol test`. With `RAPTR_BIN` pointing at a built `raptr`,
the contract test also drives a real `raptr serve` with the generated client.

See [decision 0007](../../../docs/decisions/0007-stack.md).
