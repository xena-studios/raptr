import type { Event, SubscribeParams } from "./gen/protocol";

/** Stops a subscription. */
export type Unsubscribe = () => void;

/** Carries protocol calls and events between the app and an engine. */
export interface Transport {
  /** Calls one engine method; resolves with its result, rejects with an {@link RpcError}. */
  call(method: string, params: object): Promise<unknown>;
  /** Receives the engine's events until the returned function is called. */
  subscribe(filter: SubscribeParams, onEvent: (event: Event) => void): Unsubscribe;
}

/** A method failed. `code` is the JSON-RPC error code (see {@link ErrorCode}). */
export class RpcError extends Error {
  constructor(
    readonly code: number,
    message: string,
  ) {
    super(message);
    this.name = "RpcError";
  }

  /** It needs the user's yes first: call again with `confirm: true`. */
  get needsConfirm(): boolean {
    return this.code === ErrorCode.NeedsConfirm;
  }

  /** It changed since it was read (`write_file` with `expected_modified`): reload, or save again without it. */
  get isConflict(): boolean {
    return this.code === ErrorCode.Conflict;
  }

  /** A protected server's power action through Raptr Cloud needs a reason: ask, then call again with `reason`. */
  get needsReason(): boolean {
    return this.code === ErrorCode.ReasonRequired;
  }

  /** It doesn't exist (any more): an unknown server, or an add-on its source doesn't have. */
  get isNotFound(): boolean {
    return this.code === ErrorCode.NotFound;
  }
}

export const ErrorCode = {
  Parse: -32700,
  InvalidRequest: -32600,
  NoMethod: -32601,
  InvalidParams: -32602,
  /** The engine refused (unknown server, wrong state, an I/O error). */
  Failed: -32000,
  /** A destructive method without `confirm: true`. */
  NeedsConfirm: -32001,
  Unauthorized: -32002,
  /** It changed since the caller read it (`write_file` with `expected_modified`). */
  Conflict: -32003,
  /** The caller isn't allowed to (their role or grants, or a protected server). */
  Forbidden: -32004,
  /** A protected server's power action through Raptr Cloud, without a `reason`. */
  ReasonRequired: -32005,
  /** No such thing: an unknown (or deleted) server, or an add-on its source doesn't have. */
  NotFound: -32006,
} as const;

/** Turns whatever a transport rejected with into an {@link RpcError}. */
export function toRpcError(error: unknown): RpcError {
  if (error instanceof RpcError) return error;
  if (error && typeof error === "object" && "code" in error && "message" in error) {
    return new RpcError(Number(error.code), String(error.message));
  }
  return new RpcError(ErrorCode.Failed, error instanceof Error ? error.message : String(error));
}
