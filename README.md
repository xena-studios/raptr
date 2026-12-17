# Raptr

**The easiest way to host game servers on your own computer.** Minecraft and 350+ other
games and apps, with mods, plugins, backups and schedules built in, sharing online without
touching your router, and first-class control from the AI tools you already use: Claude Code, Codex, Gemini CLI,
Cursor, VS Code, Zed and more.
Fast, light and open source.

> **Status:** heading for the first release, `0.1.0`, a beta: the desktop app, the engine
> and the `raptr` command, your servers on other machines (SSH and Raptr Cloud, with the
> web and phone app) and teams. See the [roadmap](docs/ROADMAP.md).

## What it does
- **Make a server in a couple of clicks:** Minecraft (Paper, Purpur, Folia, Fabric, Forge,
  NeoForge, Vanilla, Velocity, Bedrock), Terraria and the big Steam games run natively,
  with the right Java downloaded for you; 350+ more games and apps from Raptr's eggs
  run in Docker, and any Pterodactyl egg works too.
- **Start right:** presets ("Survival with friends", "Modded: Fabric + performance",
  "Creative build server"), a memory guide that suggests how much RAM to give, and
  importing an existing server folder or a Pterodactyl backup.
- **Run it well:** a live console, players and worlds (whitelist, ops, bans, upload,
  switch, reset), a file manager with trash, Modrinth add-ons and modpacks, incremental
  backups and schedules.
- **When it breaks:** the crash explainer says what happened in plain words with a
  one-press fix, and **Ask AI** opens your assistant (Claude Code, Codex or Gemini CLI)
  in the server's folder with the crash in its prompt. Safe updates back up, update, and
  roll back by themselves if the server doesn't come up.
- **Share it:** your LAN address, UPnP, or one toggle for a public address via playit.gg.
- **Let AI help:** `raptr mcp` gives Claude Code, Codex, Gemini CLI, Cursor, VS Code,
  Windsurf and Zed tools to create, run, update and fix your servers, and manage their
  players and worlds. Settings → AI tools sets it up.
- **Lives in your menu bar:** servers keep running with the window closed, the computer
  stays awake while they run, and an empty server can stop itself. Raptr updates itself
  (signed) and keeps crash reports on your computer. No account, no telemetry.

## Install
Download Raptr from [raptr.dev/download](https://raptr.dev/download/) or the
[latest release](https://github.com/xena-studios/raptr/releases/latest):

| | |
|---|---|
| macOS 12.3+ | `raptr-macos-arm64.dmg` (Apple Silicon) or `raptr-macos-x64.dmg` (Intel) |
| Windows 10 (1809+) / 11 | `raptr-windows-x64-setup.exe` |
| Linux x64 (Ubuntu 22.04+, Debian 12+, Fedora 38+) | `raptr-linux-x64.deb` or `raptr-linux-x64.AppImage` |

The `raptr` command ships inside the app. See [Install Raptr](https://raptr.dev/docs/getting-started/install/).

### On a server: `raptr serve`
On a Linux (or macOS) machine without a screen, install just the `raptr` command and run
the engine headless:

```sh
curl -fsSL https://raptr.dev/install.sh | sh    # installs raptr and runs it as a service
raptr serve
```

Then drive it with `raptr create`, `raptr start <id>`, `raptr console <id> --follow`, … from the same
machine (`raptr help` lists them). See [Running headless](https://raptr.dev/docs/headless/).

### AI tools
Settings → AI tools → **SET UP** next to your tool, or by hand:

```sh
claude mcp add --scope user raptr -- raptr mcp     # Claude Code
codex mcp add raptr -- raptr mcp                   # Codex
gemini mcp add --scope user raptr raptr mcp        # Gemini CLI
```

Cursor, VS Code, Windsurf, Zed and anything else that speaks MCP take the same command,
`raptr mcp`, under the name `raptr`. Then ask: "Make me a Paper server called smp and
start it", or "Why did smp crash? Fix it." See [AI tools](https://raptr.dev/docs/ai-tools/).

## Build from source
Needs [rustup](https://rustup.rs) (the toolchain is pinned in `rust-toolchain.toml`),
Node 24 with pnpm, and on Linux the web view's libraries (see
[CONTRIBUTING.md](CONTRIBUTING.md#setup)).

```sh
pnpm --dir web install
pnpm --dir web desktop                 # the app (Tauri + React), with hot reload
pnpm --dir web app                     # the React app in a browser, on the fake engine
cargo run -p raptr-cli -- help         # the raptr command
cargo run -p raptr-cli -- serve        # the engine headless
cargo test --workspace                 # the tests
```

Rust: `raptr-core` (the engine), `raptr-cli` (the `raptr` binary), `raptr-desktop` (the
Tauri shell), `raptr-relay` (the game relay, release 3). TypeScript, in `web/`: `apps/app`
(the React app), `apps/site` (raptr.dev), `apps/cloud` (Raptr Cloud, release 2),
`packages/protocol` and `packages/tokens`. See [CONTRIBUTING.md](CONTRIBUTING.md) for the
checks to run before a pull request.

## Documentation
- [raptr.dev/docs](https://raptr.dev/docs/): the user guide (source in [web/apps/site](web/apps/site))
- [web/README.md](web/README.md): the website and design tokens
- [CHANGELOG.md](CHANGELOG.md): what's in each release
- [docs/ROADMAP.md](docs/ROADMAP.md): what's next
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): how it fits together
- [docs/decisions](docs/decisions/): why things are the way they are
- [docs/BRAND.md](docs/BRAND.md): the name, logos, colours and voice, and the press kit

## Licence
Raptr is free and open source under the [GNU AGPL-3.0](LICENSE). Fork it and improve it;
if you share a modified version, or run one as a service for others, publish its source
under the same licence. Contributions use the [DCO](CONTRIBUTING.md#developer-certificate-of-origin-dco).

The licence covers the code. The Raptr name and logos are Xena Studios marks: forks are
welcome, but please give yours its own name and icon. What you may do with the name and
logos is in [docs/BRAND.md](docs/BRAND.md#using-the-raptr-name-and-logo).
