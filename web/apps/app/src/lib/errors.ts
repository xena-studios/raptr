import { RpcError } from "@raptr/protocol";

/** A sentence for the person from whatever went wrong. */
export function message(error: unknown): string {
  if (error instanceof RpcError) return error.message;
  if (error instanceof Error) return error.message;
  return String(error);
}

/** Puts an error in the app's log (inside the desktop app) as well as the console. */
export function report(error: unknown): void {
  console.error(error);
  if ("__TAURI_INTERNALS__" in window) {
    // A failure here is dropped: reporting it would come back here (unhandledrejection).
    void import("@tauri-apps/api/core")
      .then(({ invoke }) =>
        invoke("log_error", {
          message: error instanceof Error ? (error.stack ?? error.message) : String(error),
        }),
      )
      .catch(() => {});
  }
}
