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
  type CloudApiToken,
  type CloudApiTokenCreated,
  type CloudAuditEntry,
  type CloudDevice,
  CloudError,
  type CloudGrant,
  type CloudIdentity,
  type CloudInvite,
  type CloudInviteCreated,
  type CloudInvitePreview,
  type CloudMachine,
  type CloudMe,
  type CloudMember,
  type CloudOrg,
  type CloudProvider,
  type CloudRole,
  type CloudSecondStep,
  type CloudServiceAccount,
  type CloudSignInMethods,
  type CloudSignInResult,
  type CloudToken,
  DEFAULT_CLOUD_URL,
  type DeviceCode,
  type HttpMethod,
  httpCloud,
  isCloudMachine,
  looksLikeCode,
  normalizeCode,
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
export * from "./names";
export {
  ALL_PERMISSIONS,
  allowed,
  type Caller,
  type CallerPerms,
  changesWhatRuns,
  FINE_PERMISSIONS,
  type FinePermission,
  grantsNothing,
  NATIVE_LOCKED,
  NATIVE_LOCKED_SETTINGS,
  NATIVE_REFUSAL,
  nativeLocked,
  OWNER_CALLER,
  readPerms,
  type ServerRef,
} from "./perms";
export {
  type CloudInviteGrant,
  type GrantTarget,
  ORG_ROLES,
  type OrgRole,
  ROLE_PERMS,
} from "./teams";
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
