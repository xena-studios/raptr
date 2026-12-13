// Raptr's control protocol for TypeScript: the one way the React app talks to an engine.
//
// Every call is a JSON-RPC method of the engine (the same ones `raptr` and `raptr mcp`
// use), typed from the engine's own schema (src/gen/protocol.ts, generated from
// protocol.json). Which transport carries them is decided once, at startup: Tauri on the
// desktop (`@raptr/protocol/tauri`), the fake engine in a browser
// (`@raptr/protocol/fake`), WebSocket through Raptr Cloud later (`LineTransport`).

export { RaptrClient } from "./client";
export { type Compat, compatible, parseVersion } from "./compat";
export * from "./gen/protocol";
export { LineTransport } from "./jsonrpc";
export {
  type ConnectionState,
  type ConnectionStateName,
  isUsable,
  LOCAL,
  MachineStates,
  type Machines,
} from "./machines";
export { ErrorCode, RpcError, type Transport, toRpcError, type Unsubscribe } from "./transport";
