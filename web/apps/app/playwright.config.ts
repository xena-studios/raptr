// End-to-end flows against the fake engine in a browser: WebKit (the web view on macOS
// and Linux) and Chromium (WebView2 on Windows).
import { defineConfig, devices } from "@playwright/test";

const port = 5199;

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
      use: { ...devices["Desktop Safari"], viewport: { width: 1180, height: 760 } },
    },
    {
      name: "chromium",
      use: { ...devices["Desktop Chrome"], viewport: { width: 1180, height: 760 } },
    },
  ],
  webServer: {
    command: `vite --port ${port} --strictPort --bypass-lock`,
    port,
    reuseExistingServer: !process.env.CI,
  },
});
