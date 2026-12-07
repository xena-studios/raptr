# @raptr/protocol

Raptr's control protocol for TypeScript: the one way the React app talks to an engine.

- `src/gen/`: types generated from the Rust protocol by ts-rs (`pnpm gen:protocol` at the
  web root). Never edited by hand; CI fails if they're out of date.
- `src/client.ts`: the typed client, `raptr.call("start", { id })`, and the event stream.
- `src/transports/`: `tauri` (the desktop app's `rpc` command and `subscribe` channel),
  `fake` (an engine in the browser, for UI work and tests), later `websocket` (Raptr Cloud).

The source is consumed as TypeScript directly (no build step). See
[decision 0007](../../../docs/decisions/0007-stack.md).
