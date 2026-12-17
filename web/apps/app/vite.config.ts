import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import babel from "@rolldown/plugin-babel";
import tailwindcss from "@tailwindcss/vite";
import react, { reactCompilerPreset } from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

// Tauri sets TAURI_ENV_* while it runs `tauri dev` / `tauri build`.
const platform = process.env.TAURI_ENV_PLATFORM;
const debug = Boolean(process.env.TAURI_ENV_DEBUG);
const version: string = JSON.parse(
  readFileSync(new URL("./package.json", import.meta.url), "utf8"),
).version;

/**
 * The web app (`build:web`, `--mode web`), served by Raptr Cloud's Worker from its own
 * origin (cloud.raptr.dev; web/apps/cloud/wrangler.jsonc): its strict CSP (scripts from
 * itself only; connections to itself only, the WebSocket included), the PWA's manifest and
 * shell-only service worker, and `_headers` for the static assets. Every page the app has
 * (/signin, /device, /pair, /invite/<token>, …) is index.html: the Worker's single-page
 * fallback serves it for any path that isn't a file.
 */
function webApp(cloudUrl: string): Plugin {
  // The app and the API share an origin. 'self' covers the API; the WebSocket is named
  // as well, for browsers whose 'self' doesn't match ws: and wss:.
  const cloud = new URL(cloudUrl);
  const ws = `${cloud.protocol === "https:" ? "wss:" : "ws:"}//${cloud.host}`;
  const csp = [
    "default-src 'self'",
    "script-src 'self'",
    "style-src 'self' 'unsafe-inline'",
    "img-src 'self' data: https:",
    "font-src 'self'",
    "worker-src 'self' blob:",
    "manifest-src 'self'",
    `connect-src 'self' ${ws}`,
    "base-uri 'self'",
    "form-action 'self'",
    "object-src 'none'",
  ].join("; ");
  // The page's background in each scheme (@raptr/tokens): the browser's bars and the
  // installed app's splash match it.
  const dark = "#0F0808";
  const light = "#F9F6F5";
  return {
    name: "raptr-web-app",
    enforce: "post",
    transformIndexHtml(html) {
      return html.replace(
        '<meta charset="UTF-8" />',
        `<meta charset="UTF-8" />
    <meta http-equiv="Content-Security-Policy" content="${csp}" />
    <meta name="theme-color" media="(prefers-color-scheme: dark)" content="${dark}" />
    <meta name="theme-color" media="(prefers-color-scheme: light)" content="${light}" />
    <meta name="apple-mobile-web-app-capable" content="yes" />
    <meta name="apple-mobile-web-app-status-bar-style" content="black-translucent" />
    <link rel="manifest" href="/manifest.webmanifest" />
    <link rel="apple-touch-icon" href="/pwa/apple-touch-icon.png" />`,
      );
    },
    generateBundle(_, bundle) {
      const emit = (fileName: string, source: string) =>
        this.emitFile({ type: "asset", fileName, source });
      emit(
        "manifest.webmanifest",
        JSON.stringify(
          {
            id: "/",
            name: "Raptr",
            short_name: "Raptr",
            description: "Your game servers, from anywhere.",
            start_url: "/",
            scope: "/",
            display: "standalone",
            background_color: dark,
            theme_color: dark,
            icons: [
              { src: "/pwa/icon-192.png", sizes: "192x192", type: "image/png" },
              { src: "/pwa/icon-512.png", sizes: "512x512", type: "image/png" },
              // Full-bleed, the mark inside the safe zone (scripts/make-maskable-icon.mjs).
              {
                src: "/pwa/maskable-512.png",
                sizes: "512x512",
                type: "image/png",
                purpose: "maskable",
              },
            ],
          },
          null,
          2,
        ),
      );
      // What the first screen needs, fetched when the service worker installs: the entry
      // script and what it imports at once, their stylesheets, and the fonts.
      const precache = new Set<string>(["/manifest.webmanifest"]);
      const add = (name: string) => {
        const file = bundle[name];
        if (!file || precache.has(`/${name}`)) return;
        precache.add(`/${name}`);
        if (file.type !== "chunk") return;
        for (const css of file.viteMetadata?.importedCss ?? []) precache.add(`/${css}`);
        for (const dep of file.imports) add(dep);
      };
      for (const file of Object.values(bundle))
        if (file.type === "chunk" && file.isEntry) add(file.fileName);
      for (const name of Object.keys(bundle))
        if (/\.woff2$/.test(name) && !/codicon/.test(name)) precache.add(`/${name}`);
      const list = [...precache].sort();
      // A new id whenever any built file changes: a new cache, and the app's "Reload".
      const build = createHash("sha256")
        .update(Object.keys(bundle).sort().join("\n"))
        .digest("hex")
        .slice(0, 12);
      emit(
        "sw.js",
        readFileSync(new URL("./src/sw.js", import.meta.url), "utf8")
          .replace("__BUILD__", build)
          .replace(`["__PRECACHE__"]`, JSON.stringify(list)),
      );
      // Cloudflare's static assets (and Pages) read this: the CSP as a real header too,
      // with what a <meta> can't say, and no caching of the service worker itself.
      emit(
        "_headers",
        `/*\n  Content-Security-Policy: ${csp}; frame-ancestors 'none'\n  X-Content-Type-Options: nosniff\n  Referrer-Policy: strict-origin-when-cross-origin\n  Permissions-Policy: camera=(), microphone=(), geolocation=()\n/sw.js\n  Cache-Control: no-cache\n/assets/*\n  Cache-Control: public, max-age=31536000, immutable\n`,
      );
    },
  };
}

export default defineConfig(({ mode }) => {
  const web = mode === "web";
  // The build the e2e tests run against (`--mode e2e`): the desktop app's, with the fake
  // engine and Cloud (as a plain browser gets them) and `?web`.
  const e2e = mode === "e2e";
  const cloudUrl = process.env.VITE_RAPTR_CLOUD_URL || "https://cloud.raptr.dev";
  return {
    plugins: [
      react(),
      babel({ presets: [reactCompilerPreset()] }),
      tailwindcss(),
      ...(web ? [webApp(cloudUrl)] : []),
    ],
    resolve: { alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) } },
    define: {
      "import.meta.env.VITE_RAPTR_VERSION": JSON.stringify(version),
      ...(web
        ? {
            "import.meta.env.VITE_RAPTR_WEB": JSON.stringify("1"),
            "import.meta.env.VITE_RAPTR_CLOUD_URL": JSON.stringify(cloudUrl),
          }
        : {}),
    },
    // Keep Rust's errors on screen, and the port Tauri expects (tauri.conf.json devUrl).
    clearScreen: false,
    server: { port: 5173, strictPort: true },
    envPrefix: ["VITE_", "TAURI_ENV_"],
    build: {
      // The web app has its own folder, which Raptr Cloud's Worker serves.
      outDir: web ? "dist-web" : e2e ? "dist-e2e" : "dist",
      // The oldest web views Raptr supports: WebView2 (Chromium) and Safari 15.4 (macOS
      // 12.3+); the web app asks the same of browsers (iOS 15.4+).
      target: platform === "windows" ? "chrome105" : "safari15.4",
      minify: !debug,
      sourcemap: debug,
      // The e2e build names each screen's chunk by its file (assets/routes/new-<hash>.js
      // for src/routes/new.tsx), so a test can cut one off, as a deploy would.
      ...(e2e && {
        rollupOptions: {
          output: {
            chunkFileNames: ({ facadeModuleId }: { facadeModuleId: string | null }) => {
              const route = facadeModuleId?.match(/\/src\/(routes\/.+)\.tsx$/)?.[1];
              return route ? `assets/${route}-[hash].js` : "assets/[name]-[hash].js";
            },
          },
        },
      }),
    },
  };
});
