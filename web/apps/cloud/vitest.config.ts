import { cloudflareTest, readD1Migrations } from "@cloudflare/vitest-plugin";
import { defineConfig } from "vitest/config";
import { pemFromPkcs8, pkcs8FromSeed } from "./src/link/ed25519.ts";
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
          },
        },
      }),
    ],
    test: {
      setupFiles: ["./test/helpers/setup.ts"],
    },
  };
});
