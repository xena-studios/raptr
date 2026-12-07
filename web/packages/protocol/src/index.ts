// Raptr's control protocol for TypeScript.
//
// The React app reaches the engine only through this package. Every call is a JSON-RPC
// method of the engine (the same ones `raptr` and `raptr mcp` use); events arrive on one
// subscription. Which transport carries them (Tauri on the desktop, the fake engine in a
// browser, WebSocket through Raptr Cloud later) is decided once, at startup.
//
// Phase 1 of the roadmap fills in `gen/` (types generated from Rust by ts-rs) and types
// `call` by method name.

export type { Transport, Unsubscribe } from "./transport";
