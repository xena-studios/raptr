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
 * The web app for app.raptr.dev (`build:web`, `--mode web`): its strict CSP (scripts from
 * itself only; connections to the Raptr Cloud origin only), the PWA's manifest and
 * shell-only service worker, `_headers` for the static host, and copies of index.html at
 * /pair, /device, /signin and /signin/email so links from outside load on any static host, and as
 * 404.html for /invite/<token> (hosts that serve it for unknown paths; Cloudflare's
 * single-page fallback serves index.html anyway).
 */
function webApp(cloudUrl: string): Plugin {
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
    `connect-src ${cloud.origin} ${ws}`,
    "base-uri 'self'",
    "form-action 'self'",
    "object-src 'none'",
  ].join("; ");
  const build = Date.now().toString(36);
  return {
    name: "raptr-web-app",
    enforce: "post",
    transformIndexHtml(html) {
      return html.replace(
        '<meta charset="UTF-8" />',
        `<meta charset="UTF-8" />
    <meta http-equiv="Content-Security-Policy" content="${csp}" />
    <meta name="theme-color" content="#0b0d10" />
    <meta name="apple-mobile-web-app-capable" content="yes" />
    <meta name="apple-mobile-web-app-status-bar-style" content="black-translucent" />
    <link rel="manifest" href="/manifest.webmanifest" />
    <link rel="apple-touch-icon" href="/pwa/apple-touch-icon.png" />`,
      );
    },
    generateBundle(_options, bundle) {
      const emit = (fileName: string, source: string) =>
        this.emitFile({ type: "asset", fileName, source });
      emit(
        "manifest.webmanifest",
        JSON.stringify(
          {
            name: "Raptr",
            short_name: "Raptr",
            description: "Your game servers, from anywhere.",
            start_url: "/",
            scope: "/",
            display: "standalone",
            background_color: "#0b0d10",
            theme_color: "#0b0d10",
            icons: [
              { src: "/pwa/icon-192.png", sizes: "192x192", type: "image/png" },
              { src: "/pwa/icon-512.png", sizes: "512x512", type: "image/png" },
              {
                src: "/pwa/icon-512.png",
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
      emit(
        "sw.js",
        readFileSync(new URL("./src/sw.js", import.meta.url), "utf8").replace("__BUILD__", build),
      );
      // Cloudflare's static assets (and Pages) read this: the CSP as a real header too,
      // with what a <meta> can't say, and no caching of the service worker itself.
      emit(
        "_headers",
        `/*\n  Content-Security-Policy: ${csp}; frame-ancestors 'none'\n  X-Content-Type-Options: nosniff\n  Referrer-Policy: strict-origin-when-cross-origin\n  Permissions-Policy: camera=(), microphone=(), geolocation=()\n/sw.js\n  Cache-Control: no-cache\n/assets/*\n  Cache-Control: public, max-age=31536000, immutable\n`,
      );
      const index = bundle["index.html"];
      if (index && index.type === "asset")
        for (const page of ["pair", "device", "signin", "signin/email"])
          emit(`${page}/index.html`, String(index.source));
      if (index && index.type === "asset") emit("404.html", String(index.source));
    },
  };
}

export default defineConfig(({ mode }) => {
  const web = mode === "web";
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
      // The web app has its own folder, deployed to app.raptr.dev on its own.
      outDir: web ? "dist-web" : "dist",
      // The oldest web views Raptr supports: WebView2 (Chromium) and Safari 15.4 (macOS
      // 12.3+); the web app asks the same of browsers (iOS 15.4+).
      target: platform === "windows" ? "chrome105" : "safari15.4",
      minify: !debug,
      sourcemap: debug,
    },
  };
});
