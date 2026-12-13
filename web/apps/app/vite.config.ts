import { fileURLToPath } from "node:url";
import babel from "@rolldown/plugin-babel";
import tailwindcss from "@tailwindcss/vite";
import react, { reactCompilerPreset } from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// Tauri sets TAURI_ENV_* while it runs `tauri dev` / `tauri build`.
const platform = process.env.TAURI_ENV_PLATFORM;
const debug = Boolean(process.env.TAURI_ENV_DEBUG);

export default defineConfig({
  plugins: [react(), babel({ presets: [reactCompilerPreset()] }), tailwindcss()],
  resolve: { alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) } },
  // Keep Rust's errors on screen, and the port Tauri expects (tauri.conf.json devUrl).
  clearScreen: false,
  server: { port: 5173, strictPort: true },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  build: {
    // The oldest web views Raptr supports: WebView2 (Chromium) and Safari 15.4 (macOS 12.3+).
    target: platform === "windows" ? "chrome105" : "safari15.4",
    minify: !debug,
    sourcemap: debug,
  },
});
