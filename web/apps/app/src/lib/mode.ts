// Which app this is: the desktop app (Tauri), the web app for cloud.raptr.dev (a build made
// with `pnpm --filter @raptr/app build:web`: no engine of its own, only machines through
// Raptr Cloud), or a plain browser in dev mode, against made-up servers.

export const inDesktop = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const params =
  typeof location === "undefined" ? new URLSearchParams() : new URLSearchParams(location.search);

/** The web app's own build for cloud.raptr.dev (`build:web`), not dev mode or a test build. */
export const webRelease = import.meta.env.VITE_RAPTR_WEB === "1" && import.meta.env.PROD;

/** Dev mode, or the build the e2e tests run against (`vite build --mode e2e`). */
const testable = import.meta.env.DEV || import.meta.env.MODE === "e2e";

/** The web app: no engine on this computer, only Raptr Cloud machines. In dev mode (and
 *  the e2e build), `?web` shows it against the made-up Cloud. */
export const webBuild =
  !inDesktop && (import.meta.env.VITE_RAPTR_WEB === "1" || (testable && params.has("web")));

/** Running against the made-up test servers (and the made-up Cloud) rather than real ones.
 *  `?fake` forces them. Never in the web app's own build: it ships without them. */
export const usingFake = webRelease ? false : params.has("fake") || !inDesktop;

/** This app's version (the web app has no engine to ask). */
export const appVersion: string = import.meta.env.VITE_RAPTR_VERSION ?? "0.0.0";

/** Raptr's source code (AGPL-3.0: the web app links to it, section 13). */
export const SOURCE_URL = "https://github.com/xena-studios/raptr";
