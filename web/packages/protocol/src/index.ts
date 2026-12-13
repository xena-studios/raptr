// Raptr's control protocol for TypeScript: the one way the React app talks to an engine.
//
// Every call is a JSON-RPC method of the engine (the same ones `raptr` and `raptr mcp`
// use), typed from the engine's own schema (src/gen/protocol.ts, generated from
// protocol.json). Which transport carries them is decided once, at startup: Tauri on the
// desktop (`@raptr/protocol/tauri`), the fake engine in a browser
// (`@raptr/protocol/fake`), or Raptr Cloud's relay in the browser build (`CloudSession`,
// the `websocket` transport, with end-to-end encryption).

export { RaptrClient } from "./client";
export {
  type CloudApi,
  type CloudApiTokenInfo,
  type CloudAuditEntry,
  type CloudDevice,
  CloudError,
  type CloudGrant,
  type CloudInvite,
  type CloudInviteGrant,
  type CloudInvitePreview,
  type CloudMachine,
  type CloudMe,
  type CloudMember,
  type CloudNewApiToken,
  type CloudNewInvite,
  type CloudOrg,
  type CloudServiceAccount,
  type CloudToken,
  DEFAULT_CLOUD_URL,
  type DeviceCode,
  type GrantTarget,
  type HttpMethod,
  httpCloud,
  isCloudMachine,
  looksLikeCode,
  normalizeCode,
  ORG_ROLES,
  type OrgRole,
  ROLE_PERMS,
  toCloudError,
  wsUrl,
} from "./cloud";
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
export {
  ALL_PERMISSIONS,
  allowed,
  type Caller,
  type CallerPerms,
  FINE_PERMISSIONS,
  type FinePermission,
  grantsNothing,
  OWNER_CALLER,
  readPerms,
  type ServerRef,
} from "./perms";
export { ErrorCode, RpcError, type Transport, toRpcError, type Unsubscribe } from "./transport";
export {
  CloseCode,
  CloudMachines,
  CloudSession,
  type CloudSessionOptions,
  type CloudSessionSource,
  MAX_PLAINTEXT,
  SessionStop,
  type WebSocketLike,
} from "./websocket";
