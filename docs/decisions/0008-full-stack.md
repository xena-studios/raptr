# 0008: Full stack: Rust for everything that runs servers, one React UI for every screen

Status: accepted (2026-12-07). **Amended for 1.0:** the owner skipped the Tauri gate, so Raptr 1.0 ships on the GPUI desktop app; the React app (web, phone, then desktop) follows after 1.0.
Supersedes in part: [0003](0003-ui-toolkit.md) (desktop toolkit), [0005](0005-website-and-web-client.md) (web client toolkit)

## Context
Raptr must run on desktop (macOS, Windows, Linux), the web and phones, be fast and light,
and be quick to build and maintain. Spikes compared GPUI, NSH and Slint for the desktop
([0003](0003-ui-toolkit.md)); none was clearly better, and none covers web and phone well.
Writing each screen once matters more than a small runtime edge, as long as the desktop
stays light.

## Decision

### Shape
- **The engine runs as its own process** (`raptr serve`): it owns servers, the tray/menu-bar
  icon (a small native part of the engine, no web view) and the control socket. Closing or
  crashing a window never stops a server; the UI updates and restarts on its own; local
  and remote machines work the same way ([0001](0001-control-protocol.md)).
- **One React UI** for desktop, web and phone. It **only speaks the protocol**, through one
  data layer with interchangeable transports: the local socket (desktop, via Tauri),
  WebSocket through Raptr Cloud (web, phone, remote machines). Screens never know which.
- **The desktop window is a client.** When it closes, its web view is destroyed, so the
  idle footprint is the engine and tray alone (target ~20–30 MB).

### Rust (engine, CLI, desktop shell, relay)
- Rust (pinned toolchain), tokio, reqwest (rustls), bollard, serde, zstd, sysinfo.
- `raptr` binary: `serve`, `mcp`, start/stop/console…, `login`/`link`.
- Protocol: JSON-RPC 2.0; Rust types exported to TypeScript with **specta**
  (`@raptr/protocol`); a protocol version in `hello` ("please update" for old clients);
  contract tests run the real engine against the generated client in CI.
- Desktop shell: **Tauri 2** (pending the spike): only bundled files, a strict CSP, a
  capability allow-list exposing just the commands the UI needs; signed updater with
  **beta** and **stable** channels.
- Relay: tokio + quinn + rustls, PROXY protocol v2 ([0002](0002-link-and-tunnel.md)).
- Quality: fmt, clippy, cargo-deny, cargo-fuzz (eggs, config writers, protocol).

### The React app (`web/apps/app`)
- **React 19 + React Compiler + TypeScript + Vite**; TanStack Router, Query, Virtual and
  Store (live stats in a store; each widget subscribes to its own slice).
- **Tailwind CSS v4 + shadcn/ui (Radix)**, reusing the Raptor web panel's components.
- **xterm.js (WebGL)** console: lines are written straight into it, never through React
  state. **CodeMirror 6** editor, **uPlot** charts.
- Passkeys via @simplewebauthn/browser.
- **Mobile-first components:** responsive, touch-sized (44 px targets), bottom navigation
  on narrow screens, so the phone app is the same screens.
- **i18n from day one** (Lingui); **axe** accessibility checks in CI.
- **Ladle** component workbench and a **fake engine** (replays realistic consoles, stats,
  states) for UI work and Playwright tests.
- Biome, Vitest, Playwright.

### Platforms
| Platform | Shell |
|---|---|
| Desktop | Tauri 2 window over the engine process (fallback: the GPUI app) |
| Web | `app.raptr.dev`, static on Cloudflare |
| Phone | Installable web app first, then **Capacitor** (push, biometrics, `raptr://` links) |

### Raptr Cloud (`api.raptr.dev`)
Cloudflare **Workers + Hono** (TypeScript). **Durable Objects** per machine (WebSocket
hibernation) keep live per-machine state in their built-in SQLite; **D1 + Drizzle** holds
only accounts, orgs and the machine registry. R2, Queues, passkeys
(@simplewebauthn/server), Turnstile, short-lived ed25519 tokens verified by the engine,
Cloudflare Email Routing/Sending, Zod, Vitest (Workers pool), wrangler.

### Site and shared
- `raptr.dev`: **Astro + Starlight** + Tailwind.
- **One design-token file** generates CSS variables (app, site, phone) and a GPUI theme
  (fallback).
- Monorepo: `crates/` (core, cli, desktop, link, relay), `web/` (pnpm: apps/app,
  apps/site, apps/cloud; packages/protocol, ui, tokens), `mobile/` (Capacitor).
- CI on GitHub Actions; Cloudflare deploys. No telemetry by default; opt-in crash reports
  (self-hosted GlitchTip). AGPL-3.0 with DCO ([0004](0004-licence.md)).

## The gate: Phase 0d spike
A Tauri + React spike in the same harness as the others: engine as a separate process,
the console flood (xterm.js WebGL), 5,000 files, tray, window visible and hidden, **and
the footprint after closing the window** (web view destroyed).
- **Pass:** within ~1.5× of the GPUI spike's memory and CPU while open, near-idle when
  hidden, ~20–30 MB with the window closed → Tauri desktop as above.
- **Fail:** keep the GPUI app for the desktop; the React app serves web and phone.

## Release rule
The port never blocks 1.0. If porting every screen would delay Raptr 1.0 by weeks, ship
1.0 on the existing GPUI app and release the React desktop app in 1.x once it matches.

## 1.0 amendment (2026-12-07)
Raptr 1.0 is the GPUI desktop app (the release rule above). For 1.0 the engine stays in
the desktop process (proven, simplest) and also runs headless as `raptr serve`; splitting
the desktop window into a pure protocol client arrives with the React desktop app after
1.0, when it pays for itself. Everything else in this record (protocol, React app for web
and phone, Raptr Cloud, relay, site) stands for releases 2 and 3; the Astro site ships
with 1.0.
