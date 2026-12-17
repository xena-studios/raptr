# 0007: Stack: Rust for everything that runs servers, one React UI for every screen

Status: accepted (2026-12-07); what changed while building is in the note at the end

## Context
Raptr runs on desktop (macOS, Windows, Linux), later on the web and phones, and must be
fast, light, and quick to build and maintain. Writing each screen once matters more than
the last few megabytes, as long as the desktop stays light.

## Shape
- **The engine** (`raptr-core`, Rust) owns servers. On the desktop it runs inside the
  app's Rust process; without a window it runs as `raptr serve`. Exactly one owner per data
  folder ([0001](0001-control-protocol.md)): the app refuses to start its engine when
  `raptr serve` owns the folder, and says so.
- **The desktop app is Tauri 2 + React.** The web view runs in its own OS process
  (WKWebView, WebView2, WebKitGTK), so a UI crash never stops a server, and there's no
  second process to install, start or keep in sync. **Closing the window destroys the web
  view**; the engine, the tray / menu-bar icon and the control socket stay.
- **One React UI** for desktop, web and phone. It **only speaks the protocol**.

## The protocol
- JSON-RPC 2.0, the same methods for the app, the CLI, `raptr mcp` and (release 2) Raptr
  Cloud, through one data layer with interchangeable transports:
  - `tauri`: one Tauri command, `rpc(method, params)`, plus a `Channel` for events. No
    other Tauri commands for app logic.
  - `fake`: an in-browser engine (realistic consoles, stats, states) for UI work, tests
    and screenshots without Rust.
  - `websocket` (release 2): the same calls through Raptr Cloud, for web and phone.
- **Typed end to end, from one source.** The types live in Rust (`raptr-core`'s `protocol`
  module) with one derive, schemars: each method's JSON Schema builds `raptr mcp`'s tool
  list, and the same schemas (`web/packages/protocol/src/protocol.json`) generate the
  TypeScript types of `@raptr/protocol`. Adding a method is one Rust change; the
  TypeScript types and the MCP tool follow. (Chosen over ts-rs: one derive instead of
  two, and the schema MCP needs anyway is the single source.)
- `subscribe` streams the engine's events (state, console, stats, players, activity,
  busy). Console lines and stats may drop under load; state changes never do.
- A protocol version in `hello` ("please update" for old clients); contract tests run the
  real engine against the generated client.

## Rust
- Pinned toolchain; tokio, reqwest (rustls), bollard, serde, zstd, sysinfo.
- `raptr` binary: `serve`, `mcp`, start/stop/console/…, later `login`/`link`.
- Desktop shell: Tauri 2 with its plugins, nothing custom where a plugin exists:
  single-instance, window-state, notification, autostart, log (one daily file for the
  engine and the web view), opener, dialog, updater (signed, beta and stable channels),
  and Tauri's tray. Only bundled files, a strict CSP, and a capability file that allows
  `rpc`, `subscribe` and those plugins and nothing else.
- Relay (after 1.0): tokio + quinn + rustls, PROXY protocol v2 ([0002](0002-link-and-tunnel.md)).
- Quality: fmt, clippy, cargo-deny, cargo-fuzz (eggs, config writers, protocol).

## The React app (`web/apps/app`)
- React 19 + React Compiler, TypeScript (strict), Vite.
- TanStack Router (code-based routes; URLs matter once the app is on the web).
- **Live data, kept simple:** TanStack Query for everything requested, and one small store
  fed by `subscribe` for what changes on its own. Console lines skip React and go straight
  into xterm.js. No other state library.
- Tailwind CSS v4 + shadcn/ui on Base UI, themed from `@raptr/tokens`.
- xterm.js (WebGL, falling back to the DOM renderer by itself), Monaco for the file and
  SQL editors (CodeMirror 6 was planned; see the note at the end); uPlot and TanStack
  Virtual were planned but haven't been needed.
- Fonts: Hanken Grotesk and JetBrains Mono, Latin and Latin Extended only; everything a
  machine says is in JetBrains Mono, so it looks the same in every web view.
- Mobile-first components (44 px targets, bottom navigation on narrow screens), so the
  phone app is the same screens.
- Biome, Vitest, Playwright (against the fake engine), axe checks.
- **Not yet:** translations (Lingui when there's a translator), a component workbench, a
  shared `packages/ui` (components live in the app until the site needs one).

## Platforms
| Platform | Shell |
|---|---|
| Desktop | Tauri 2, engine in-process; `.app`/`.dmg`, NSIS `.exe`, `.deb`, AppImage, with `raptr` bundled. macOS 12.3+, Windows 10 (1809+) and 11, Linux with WebKitGTK 4.1 |
| Headless | `raptr serve` (Linux, macOS, Windows) |
| Web (release 2) | `cloud.raptr.dev`, static assets on Raptr Cloud's Worker |
| Phone (release 2) | The installable web app; a native wrapper (Tauri mobile or Capacitor) only when push needs one |

WebKitGTK is the slowest web view, so Linux is checked from the start, not at the end.

## Raptr Cloud (`cloud.raptr.dev`, release 2)
Cloudflare **Workers + Hono** (TypeScript). **Durable Objects** per machine (WebSocket
hibernation) keep live per-machine state in their SQLite; **D1 + Drizzle** holds only
accounts, orgs and the machine registry. R2, Queues, passkeys (@simplewebauthn), Turnstile,
short-lived ed25519 tokens verified by the engine, Zod, Vitest, wrangler.

## Site and shared
- `raptr.dev`: Astro + Starlight + Tailwind ([0004](0004-website-and-web-app.md)).
- One design-token file (`@raptr/tokens`) for the app and the site.
- Monorepo: `crates/` (core, cli, desktop, relay), `eggs/` and `yolks/`, `web/` (pnpm:
  apps/app, apps/site, apps/cloud; packages/protocol, tokens).
- CI on GitHub Actions; Cloudflare deploys. No telemetry by default. AGPL-3.0 with DCO
  ([0003](0003-licence.md)).

## Budgets (checked before 1.0)
- Window closed, servers idle: engine + tray **≤ 40 MB**, ~0% CPU.
- Window open, idle: **≤ 150 MB** in total on macOS and Linux, no steady CPU. Windows gets
  its own number after measuring WebView2 (often 80–120 MB on its own).
- Console flood (10,000 lines/s): the window stays responsive; nothing grows unbounded.
- Cold start to an interactive window: **≤ 1 s** on a recent Mac.

## As built (note, 2026-12-17)
- **Monaco, not CodeMirror 6**, for the file editor and the database editor. It loads as
  its own chunk with its workers when an editor opens ([PERFORMANCE.md](../PERFORMANCE.md)).
  uPlot and TanStack Virtual haven't been needed so far.
- **Raptr Cloud** is Workers + Hono with D1 and one Durable Object per machine, as
  planned, but with plain SQL and small validators instead of Drizzle and Zod, and
  without R2, Queues or Turnstile. Passkeys use `@simplewebauthn/server`; link tokens are
  Ed25519, as planned. See [the Link protocol](../link-protocol.md), "Decisions".
- **Web and phone** shipped in 0.1 (the "release 2" above), as the installable web app.
