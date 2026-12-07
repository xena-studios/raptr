/** Stops a subscription. */
export type Unsubscribe = () => void;

/** Carries protocol calls and events between the app and an engine. */
export interface Transport {
  /** Calls one engine method and resolves with its result (rejects with its error). */
  call(method: string, params?: Record<string, unknown>): Promise<unknown>;
  /** Receives the engine's events until the returned function is called. */
  subscribe(onEvent: (event: unknown) => void): Unsubscribe;
}
