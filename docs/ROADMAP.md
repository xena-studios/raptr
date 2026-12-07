# Raptr roadmap

Raptr is the easiest way to run a game server (or anything else) yourself: on your own
computer first, then on any machine you own, then reachable by anyone without touching a
router. Fast, light, robust, simple by default, with every tool there when you need it,
and first-class control from Claude Code and other AI tools.

Why things are the way they are: [docs/decisions](decisions/). How it's built:
[0008 Full stack](decisions/0008-full-stack.md) (with its 1.0 amendment).

| Release | What people get |
|---|---|
| **1.0** | Raptr for Mac, Windows and Linux (GPUI), with playit.gg sharing, and raptr.dev |
| **2** | Your servers on any machine, from desktop, web and phone; teams (Raptr Cloud) |
| **3** | Share online with our own addresses (`name.raptr.games`) |

Rules throughout: light, fast, robust, polished, **not over-engineered**; no telemetry by
default; AGPL-3.0; every commit signed off (DCO), no AI co-author lines.

---

## Release 1: Raptr 1.0

Raptr 1.0 is built fresh in this repo, using the Raptor Desktop prototype as reference
(its engine, app, library and tests were hardened and reviewed; port, don't reinvent).

### Layout
```
crates/
  raptr-core/      the engine: servers, runtimes, Docker, eggs, library, backups,
                   schedules, files, add-ons, control API, playit.gg, AI tools
  raptr-cli/       the `raptr` binary: serve (headless), mcp, control commands
  raptr-desktop/   the GPUI app (Raptr.app / Raptr.exe), ships `raptr` inside
library/           Raptor's egg library, vendored (scripts/sync-library.sh)
recipes/           built-in recipes (TOML)
assets/            fonts, icons, themes
web/               pnpm workspace: apps/site (Astro + Starlight, raptr.dev),
                   packages/tokens (design tokens shared with the desktop theme)
docs/              ROADMAP, ARCHITECTURE, decisions/, research/
scripts/           sync-library, check-cross, check-dco, icons
.github/           CI, release, DCO, templates, dependabot
```

### Milestone A: foundation (port + rename)
- [ ] Port the engine, CLI and GPUI app from the prototype into the layout above, named
      **Raptr** ([0007](decisions/0007-naming.md)): crates `raptr-*`, one `raptr` CLI
      binary (`raptr serve`, `raptr mcp`, `raptr start|stop|status|send|console|…`),
      `Raptr.app` with bundle id `dev.raptr.app`, `RAPTR_HOME`, data folder "Raptr", the
      MCP server named `raptr`, CLAUDE.md/AGENTS.md naming Raptr.
- [ ] First-run import of an existing Raptor Desktop data folder (servers, settings, backups).
- [ ] `raptr serve`: the engine headless (control socket, schedules, playit), for servers
      and CI; the desktop app stays the owner when it's open.
- [ ] Workspace lints, toolchain pin, cargo-deny, CI (macOS/Windows/Linux), DCO check,
      release workflow, cross-check script; every test from the prototype passing.
- [ ] Docs: README, ARCHITECTURE, CONTRIBUTING, SECURITY, CHANGELOG.

### Milestone B: effortless self-hosting (1.0 features)
- [ ] **Keep awake and auto-stop:** no system sleep while a server runs; optional stop
      after N minutes with no players (per server).
- [ ] **Crash explainer:** recognise common crashes (out of memory, wrong Java, missing or
      incompatible mods/plugins, port in use, corrupt world, EULA) and say what happened in
      plain words with a fix button where possible; "Ask Claude" opens Claude Code in the
      server folder with the crash context.
- [ ] **Safe updates:** "a new build is out" → back up, update, start, roll back
      automatically if it doesn't reach Running.
- [ ] **Players and worlds:** whitelist, ops, bans, kick from the player list; upload,
      download, reset and switch worlds; set the seed.
- [ ] **Presets:** "Survival with friends", "Modded (Fabric + performance mods)",
      "Creative build server".
- [ ] **Memory guide:** suggested RAM from the machine and the game; warn before
      over-committing.
- [ ] **Bring your own server:** import an existing server folder (detect its type) or a
      Pterodactyl/Raptor backup.

### Milestone C: release quality
- [ ] In-app updates from GitHub Releases with signed update manifests (beta and stable
      channels); a local crash log with "copy report".
- [ ] Fuzz tests for the egg parser, config writers and control protocol.
- [ ] Steam eggs on Apple Silicon: a clear message (32-bit SteamCMD can't run under
      emulation) instead of a failed install.
- [ ] Code review pass and fixes; UI polish pass; performance check (idle CPU/memory).
- [ ] Packaging: macOS .app/.dmg (signing and notarisation when secrets exist), Windows
      NSIS, Linux .deb/AppImage, all from CI on a `v*` tag (draft release).
- [ ] Version 1.0.0, changelog, release notes.

### Milestone D: raptr.dev
- [ ] Astro site in `web/apps/site`: landing, features, OS-aware `/download`,
      `/install.sh` (for `raptr serve` on Linux), `/pricing` placeholder for Raptr Cloud,
      `/blog`, and Starlight docs at `/docs` (getting started, the server library,
      sharing online, Claude Code and AI tools, backups and schedules, `raptr serve`,
      troubleshooting).
- [ ] The Raptr look ("The Console"): Signal Red on ink, Hanken Grotesk + JetBrains Mono,
      from the shared design tokens. Fast: static, no client JS except where needed.
- [ ] Deployable to Cloudflare (Workers static assets); deploy is the owner's call.

### The owner's checklist before shipping
- Register `raptr.dev` and `raptr.games` (Cloudflare, Xena Studios); trademark search for
  "Raptr"; point `raptorpanel.net` at `raptr.dev`.
- Add signing secrets (Apple Developer ID, Windows code signing) and the update-signing key.
- Confirm with playit.gg that launching their downloaded agent is fine.
- Try the app on real Windows and Linux machines.
- Make the repo public and publish the draft release.

---

## Release 2: remote servers and teams
Protocol for remote use (subscribe stream, per-device tokens, roles and per-server grants,
chunked files); the engine as its own process with the window as a client; `raptr serve`
as a system service; SSH remote; Raptr Cloud ([0002](decisions/0002-link-and-tunnel.md),
[0006](decisions/0006-organisations.md)): accounts, passkeys, pairing, organisations,
audit log, API tokens; the React app on the web (`app.raptr.dev`) and phones
(installable, then Capacitor), then as the desktop UI; move servers between machines;
push notifications; status pages; org templates.

## Release 3: Share online with our own relay
Minecraft Java MVP on `raptr.games`, UDP games, regions, wake on join, custom domains,
plans. playit.gg stays an option.

## Watch list
NSH 1.0; official GPUI mobile; Slint as a desktop fallback.
