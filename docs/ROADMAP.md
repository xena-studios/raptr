# Raptr roadmap

Raptr is the easiest way to run a game server (or anything else) yourself: on your own
computer first, then on any machine you own, then reachable by anyone without touching a
router. Fast, light, robust, simple by default, with every tool there when you need it,
and first-class control from the AI tools people already use (Claude Code, Codex, Gemini
CLI, Cursor, VS Code, Zed, …).

How it's built: [0007 Stack](decisions/0007-stack.md). How things are named:
[0006 Naming](decisions/0006-naming.md). Every decision and its reasons:
[docs/decisions](decisions/).

| Release | What people get |
|---|---|
| **0.1** (a beta) | Raptr for Mac, Windows and Linux (Tauri + React), playit.gg sharing, raptr.dev, your servers on any machine (SSH and Raptr Cloud, with the web and phone app) and teams ([0011](decisions/0011-beta-and-remote-machines.md)) |
| **0.2, 0.3, …** | One minor version per big release, still a beta |
| **1.0** | Real Windows and Linux runs behind it, formats frozen |
| **After 1.0** | Share online with our own addresses (`name.raptr.games`) |

Rules throughout:
- Light, fast, robust, polished, **not over-engineered**; no telemetry by default; AGPL-3.0.
- One branch and pull request per phase (or smaller piece), squash-merged with a
  [Conventional Commits](https://www.conventionalcommits.org) title; every commit signed
  off (DCO), no AI co-author lines.
- **Formats freeze at 1.0, not before.** Until then the egg format and the protocol
  change freely. The **data folder** doesn't: from 0.1 people have real servers
  in it, so every change to stored state comes with a migration and a test. From 1.0 all
  of them are promises: versioned, with migrations.
- Supported systems: macOS 12.3+ (Apple Silicon and Intel), Windows 10 (1809+) and 11,
  Linux x64 with WebKitGTK 4.1 (Ubuntu 22.04+, Debian 12+, Fedora 38+).

---

## Raptr 0.1: the app

### Where we are
*Updated 2026-12-17.* Everything 0.1 holds is built and merged, and the December 2026
audit's first round of fixes (Phase 1) is in:

- **The desktop app** (Tauri 2 and React) around the engine, through the design pass:
  every screen below, the tray or menu bar, notifications, signed updates.
- **The engine and the `raptr` command:** `serve`, `proxy`, `link`, `update`, the control
  commands, and `mcp` with **182 tools in groups** (a core set of 36 on by default;
  `games`, `databases`, `blueprints`, `network` and `advanced` opt in with `--tools` or
  the app's AI tools settings). 226 protocol methods, each with a permission.
- **The library:** 352 games and apps from eggs, their yolks, six presets.
- **Running servers:** the crash explainer, "Ask AI" and Share log (mclo.gs), safe
  updates, players and worlds, the memory guide, imports, modpacks from Modrinth or a
  `.mrpack`, Export server, keep-awake and auto-stop, backups with destinations
  (folders and S3-compatible storage) and real schedules, playit.gg, databases (MariaDB,
  MySQL, PostgreSQL, Valkey, MongoDB), blueprints.
- **The data folder** has a version and migrations from 0.1 on, and Settings → Storage
  can keep servers somewhere else.
- **Other machines and teams:** machines over SSH; Raptr Cloud live at cloud.raptr.dev
  (accounts by email with GitHub, Google and Discord, passkeys and authenticator apps,
  the web and phone app, end-to-end encrypted sessions); teams with roles, per-server
  grants, invites, protected servers, the audit log, service accounts and API tokens.
- **Removing it:** `raptr uninstall`, `install.sh --uninstall` and Settings → About →
  "Remove Raptr from this computer…" (#155).
- **Around it:** raptr.dev with the docs and the legal pages, fuzz targets, cargo-deny,
  CI, and a release workflow that signs, checks and drafts releases.

**What's left for 0.1.0** (all on [the owner's checklist](#the-owners-checklist-before-shipping)):
the first runs on real Windows and Linux machines, the signing secrets (Apple, Windows
and the updater key in the `release` environment), and a release dry run from `main`
with them before tagging.

### Layout
```
crates/
  raptr-core/        the engine; its protocol module is the contract every client uses
  raptr-cli/         the `raptr` binary: serve, mcp, proxy, link, update, control commands
  raptr-desktop/     the Tauri 2 shell: engine in-process, tray, rpc + subscribe, plugins,
                     SSH and Raptr Cloud sessions
  raptr-relay/       our own game relay (after 1.0; a placeholder for now)
web/                 pnpm workspace
  apps/app/          the React app: the desktop UI, and the web and phone app
  apps/site/         raptr.dev (Astro + Starlight)
  apps/cloud/        Raptr Cloud, cloud.raptr.dev (Workers, D1, Durable Objects)
  packages/protocol/ generated types, the typed client, transports (tauri, fake, websocket)
  packages/tokens/   design tokens → CSS variables and the Tailwind theme
eggs/               every kind of server: <category>/<name>/{egg.yaml, install.sh, icon.png}
presets/            ready-made setups that name an egg (survival with friends, …)
yolks/              the images eggs run in: raptr-yolks, raptr-installers, raptr-steamcmd
fuzz/  assets/  docs/  scripts/  .github/
```

### Phase 0: eggs and runtimes ([0008](decisions/0008-eggs-and-runtimes.md))
Before the protocol, because its types (server types, "run in", create) depend on it.
1. [x] The `egg.yaml` model (`RPTR_v2`), its JSON Schema, `install.sh` loading, and
       Pterodactyl/Pelican import and `PTDL_v2` export, with round-trip tests.
       `eggs/NOTICE` credits the community eggs ours are based on (MIT and others).
2. [x] Convert the 352 eggs with the importer (JSON + `raptr.yaml` → `egg.yaml` +
       `install.sh`); every egg round-trips YAML → PTDL JSON → YAML unchanged.
3. [x] `native:`: the 16 recipes move into eggs, `recipes/` goes, presets become YAML.
4. [x] One catalog entry per egg; "Run in" (Automatic, on this computer, in a container)
       and the "Prefer containers" setting; servers store their egg and runtime.
5. [x] Container engines: Docker contexts, Podman (rootless `keep-id`, SELinux labels,
       Podman machine sockets and pipes), Rancher Desktop on Windows; Settings →
       Containers to pick one; per-OS install suggestions; Podman in CI.
6. [x] `raptr egg import|export|check`; protocol and MCP use `egg` and `run_in`
       (`eggs_search`, `egg_import`, `egg_export` replace `list_recipes` and
       `library_search`); the fuzz target reads YAML and checks export → import.
7. [x] Docs: `eggs/README.md` (the format), "Write or import an egg" on raptr.dev, the
       site's game list from `egg.yaml`.

### Phase 1: the protocol as a contract
- [x] A `protocol` module in `raptr-core`: typed params and results for every method,
      shared by the control socket, MCP and the app; protocol version in `hello`.
- [x] `subscribe`: the core's events as a stream on the control socket (and in-process
      for the desktop window), with the existing back-pressure rules.
- [x] TypeScript types generated into `@raptr/protocol` from the protocol's JSON Schema
      (`protocol.json`), checked so they can't drift.
- [x] `raptr mcp` builds its tools from the same types (JSON Schema via schemars), so
      the app, the CLI and AI tools can't disagree.
- [x] `@raptr/protocol`: the typed client (`raptr.call("start", { id })`), the `tauri`
      transport and the `fake` engine.
- [x] Contract test: the real engine over the socket against the generated client.

### Phase 2: the desktop shell
- [x] `raptr-desktop` owns a `Core`, wins the control endpoint (or explains who owns it),
      and serves `rpc` and `subscribe` to the web view.
- [x] Window lifecycle: close destroys the web view; tray / menu-bar icon with servers;
      quit asks when servers run, then stops them so they save.
- [x] `--background` (what `raptr mcp` starts), single instance, window state, open at
      login (the engine's setting), notifications (crashes, failed installs, "ready" when
      not in front).
- [x] Logs (one daily file in the data folder for the engine and the web view's errors)
      and crash reports.
- [x] Capabilities and CSP locked down.
- [ ] On real Linux and Windows machines: tray, console flood and packaging on WebKitGTK;
      the Windows memory budget measured and set (needs those machines; see phase 5).

### Design pass (before phase 3)
- [x] Clickable mockups of the key screens (sidebar, server page, console, new-server flow,
      settings), light and dark, reviewed before any UI code, so phase 3 and 4 are
      assembly rather than discovery. *(2026-12-17: done as a design pass across every
      screen after phase 4 instead, #133.)*

### Phase 3: the frame and design system
- [x] Tailwind theme from `@raptr/tokens`; fonts (Hanken Grotesk, JetBrains Mono, Latin
      only); shadcn/ui on Base UI themed from the tokens, light and dark.
- [x] Data layer: TanStack Query for calls, one store fed by `subscribe` for live state;
      console lines straight into xterm.js (WebGL, DOM fallback).
- [x] App frame: sidebar (servers, state, new server), server page with tabs, Settings,
      routing, keyboard shortcuts (⌘1…⌘9, ⌘N, ⌘,, text size), empty and error states.
- [x] Fake-engine mode (`pnpm dev` in a browser) for every screen.

### Phase 4: the screens
- [x] **Welcome** and **New server**: pick a game, presets, import (folder, backup),
      the library picker, configure (version, memory guide, port), install progress.
- [x] **Server page**: header and banners (state, address, start/stop, updates,
      crash diagnosis with fix buttons and "Ask AI"), **Console** (xterm.js, history,
      command input), **Network** (LAN, UPnP, playit.gg), **Players and worlds**,
      **Files** (tree, list, Monaco editor, upload, trash), **Backups** (browser,
      restore), **Schedules** (editor), **Add-ons** (Modrinth; modpacks from New server, #154), **Activity**,
      **Settings** (server and Minecraft settings, auto-stop, memory).
- [x] **App settings**: general, your tools (editors, terminals, "Open in…"), AI tools
      (Claude Code, Codex, Gemini CLI, Cursor, VS Code, Zed, Windsurf, T3 Code; which
      assistant "Ask AI" opens), updates, about. No AI tool gets top billing anywhere.

### Phase 5: release quality
- [x] Updater plugin with beta and stable channels (replaces the engine's `updates`
      module); crash log with "copy report".
- [ ] Yolks published (`raptr-yolks`, `raptr-installers`, `raptr-steamcmd`) and every
      egg pinned to their digests: `yolks.yml` builds them once Actions runs (the
      owner's checklist); eggs use tags until then.
- [x] Release workflow: `tauri build` on macOS (arm64, x64), Windows, Linux; `raptr` as a
      sidecar; the CLI-only tarballs for `install.sh`; `SHA256SUMS`; draft release;
      signing and notarisation when secrets exist (Windows through
      `.github/scripts/sign-windows.ps1`). The Tauri updater key replaces
      `scripts/update-key.sh` and the engine's minisign manifest.
- [x] Playwright flows on the fake engine; axe checks; Vitest for the data layer.
- [x] Budgets from [0007](decisions/0007-stack.md#budgets-checked-before-10)
      measured and written to `docs/PERFORMANCE.md`.
- [x] Review pass and polish pass.
- [ ] Real Windows and Linux runs (the owner's checklist).
- [x] Site: screenshots of the new app, download page and docs checked; version
      `0.1.0`, changelog, release notes. *(2026-12-17: the changelog and release notes
      rewritten to cover everything 0.1 holds, after the audit found them describing
      the desktop app alone.)*
- [ ] A release dry run from `main` with the real signing keys (`release.yml`, "signed";
      [RELEASING.md](RELEASING.md#dry-run)).

### The owner's checklist before shipping
1. **GitHub Actions billing**, so CI and releases run.
2. **Domains:** `raptr.dev` and `raptr.games`; trademark search for "Raptr".
3. **Signing secrets**, in the `release` environment ([RELEASING.md](RELEASING.md)): Apple Developer ID and notarisation (`APPLE_CERTIFICATE`,
   `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD`,
   `APPLE_TEAM_ID`); without them the Mac app is ad-hoc signed. Windows code signing:
   CAs no longer hand out `.pfx` files (keys live on an HSM since 2023), so use Azure
   Trusted Signing: an account and certificate profile, and an app registration with
   the signer role; its `AZURE_TENANT_ID`, `AZURE_CLIENT_ID` and `AZURE_CLIENT_SECRET`
   as secrets, and `AZURE_SIGNING_ENDPOINT` (e.g. `https://eus.codesigning.azure.net`),
   `AZURE_SIGNING_ACCOUNT` and `AZURE_SIGNING_PROFILE` as variables. (A `.pfx` still
   works: `WINDOWS_CERTIFICATE`, base64, and `WINDOWS_CERTIFICATE_PASSWORD`.) With
   neither, the installer is unsigned. And the updater key: `pnpm tauri signer generate`,
   the private key and its password as `TAURI_SIGNING_PRIVATE_KEY` and
   `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` secrets, the public key as the
   `RAPTR_UPDATER_PUBKEY` variable (the release checks one signature against it).
4. **playit.gg:** confirm launching their downloaded agent is fine.
5. **Test** on real Windows and Linux machines (and measure the budgets there,
   [docs/PERFORMANCE.md](PERFORMANCE.md)).
6. **Yolks:** run `yolks.yml`, then pin each egg's image to the published digest. Make
   the three GHCR packages public (`raptr-yolks`, `raptr-installers`, `raptr-steamcmd`:
   Package settings → Change visibility); packages first pushed while the repository
   was private stay private, and `yolks.yml` fails until anyone can pull them.
7. **Dry run:** the release workflow from `main` with "signed" ticked, then the checks in
   [RELEASING.md](RELEASING.md#dry-run).
8. **Legal review** of the privacy policy and terms (the open items are listed in the
   pull request that last changed them): a postal address, an EU/UK representative, a
   DMCA agent, the venue, the trademark search, Mojang's entity name, game logos, age
   limits.
9. **Ship:** private vulnerability reporting (on since 2026-12-17), tag `v0.1.0` (the
   release workflow makes the draft with `docs/releases/v0.1.0.md`), publish the draft
   (which points the update manifests at it and rebuilds the site).

---

## Later (0.2 and on)
Bulk egg import from a repository folder (Pelican's egg repositories and the like);
`raptr egg test` (run an egg's `test:` section for real); moving a server between
running natively and in a container; the file editor refusing to save over a file that
changed on disk while it was open; a Windows service and `install.ps1` for headless
Windows machines; expiring and rotating desktop sign-ins; the `raptr://` link and the
live demo on raptr.dev ([0004](decisions/0004-website-and-web-app.md)).

## Raptr 0.1: remote servers and teams
Also in 0.1, built in three steps, all done: machines over SSH, then Raptr Cloud with the
web and phone app, then teams. The plan and its pull requests:
[0011](decisions/0011-beta-and-remote-machines.md).

Built: roles and per-server grants checked in the engine
([0005](decisions/0005-organisations.md)), chunked files; `raptr serve` as a service
(systemd and launchd); SSH machines; Raptr Cloud ([0002](decisions/0002-link-and-tunnel.md)):
accounts, sign-in by email link, GitHub, Google, Discord or passkey, two-factor checks,
pairing, organisations, invites by link and email, the audit log, API tokens; the same
React app on the web (`cloud.raptr.dev`, `websocket` transport, separate from the Astro
site: [0004](decisions/0004-website-and-web-app.md)) and on phones as an installable web
app.

Later: a live demo on raptr.dev from the fake engine; moving servers between machines;
push notifications (then Tauri mobile or Capacitor); status pages; org templates;
maintenance windows and approvals.

## After 1.0: Share online with our own relay
Minecraft Java MVP on `raptr.games`, UDP games, regions, wake on join, custom domains,
plans. playit.gg stays an option.

## Watch list
Tauri mobile vs Capacitor for the phone app; Lingui once there's a translator.
