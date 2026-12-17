import { cloudflareTest, readD1Migrations } from "@cloudflare/vitest-plugin";
import { pemFromPkcs8, pkcs8FromSeed } from "@raptr/protocol/link";
import { defineConfig } from "vitest/config";
import { TEST_SIGNING_SEED } from "./test/helpers/seed.ts";

export default defineConfig(async () => {
  const migrations = await readD1Migrations(new URL("./migrations", import.meta.url).pathname);
  return {
    plugins: [
      cloudflareTest({
        wrangler: { configPath: "./wrangler.jsonc" },
        miniflare: {
          bindings: {
            TEST_MIGRATIONS: migrations,
            LINK_SIGNING_KEY: pemFromPkcs8(pkcs8FromSeed(TEST_SIGNING_SEED)),
            // Every sign-in provider on (their HTTP calls are stubbed in tests).
            GITHUB_CLIENT_ID: "gh-client",
            GITHUB_CLIENT_SECRET: "gh-secret",
            GOOGLE_CLIENT_ID: "google-client",
            GOOGLE_CLIENT_SECRET: "google-secret",
            DISCORD_CLIENT_ID: "discord-client",
            DISCORD_CLIENT_SECRET: "discord-secret",
            // Emails are logged, not sent (helpers/setup.ts keeps them).
            EMAIL_DEV_LOG: "1",
            // Far above what the tests send in a day (test/budget.test.ts tries the cap).
            EMAIL_DAILY_LIMIT: "1000000",
          },
        },
      }),
    ],
    test: {
      setupFiles: ["./test/helpers/setup.ts"],
    },
  };
});
