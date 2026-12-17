// End-to-end flows against the fake engine in a browser: WebKit (the web view on macOS
// and Linux) and Chromium (WebView2 on Windows).
import { defineConfig, devices } from "@playwright/test";

// `RAPTR_E2E_PORT` runs a second copy alongside (another checkout's dev server).
const port = Number(process.env.RAPTR_E2E_PORT) || 5199;
// `RAPTR_E2E_BUILT=1` (CI, and `pnpm e2e:build`) tests the built app, as people get it:
// `vite build --mode e2e` (the fake engine and Cloud kept in) served as static files. Its
// code is all there at once; the dev server compiles each screen the first time it's
// opened, which a busy machine turns into a long "Loading…". Otherwise, the dev server.
const built = process.env.RAPTR_E2E_BUILT === "1";
const perf = /perf\.spec\.ts$/;
const webkit = { ...devices["Desktop Safari"], viewport: { width: 1180, height: 760 } };
const chromium = { ...devices["Desktop Chrome"], viewport: { width: 1180, height: 760 } };

export default defineConfig({
  testDir: "e2e",
  fullyParallel: true,
  retries: process.env.CI ? 1 : 0,
  reporter: process.env.CI ? "github" : "list",
  use: {
    baseURL: `http://localhost:${port}`,
    viewport: { width: 1180, height: 760 },
    colorScheme: "dark",
    // No transitions or animations (the app honours reduced motion): a check or a click
    // never lands on something half faded in or still moving.
    reducedMotion: "reduce",
  },
  projects: [
    {
      name: "webkit",
      use: webkit,
      testIgnore: perf,
    },
    {
      name: "chromium",
      use: chromium,
      testIgnore: perf,
    },
    // The frame-time check measures the machine as much as the app, so it runs on its
    // own: after everything else, one test at a time (`pnpm e2e:perf`, its own CI step).
    // Even a bare `playwright test` keeps it apart, through the dependencies.
    {
      name: "perf-webkit",
      use: webkit,
      testMatch: perf,
      workers: 1,
      dependencies: ["webkit", "chromium"],
    },
    {
      name: "perf-chromium",
      use: chromium,
      testMatch: perf,
      workers: 1,
      dependencies: ["perf-webkit"],
    },
  ],
  webServer: {
    command: built
      ? `vite preview --mode e2e --port ${port} --strictPort --bypass-lock`
      : `vite --port ${port} --strictPort --bypass-lock`,
    port,
    reuseExistingServer: !process.env.CI,
  },
});
