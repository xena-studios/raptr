# Raptr

**The easiest way to host game servers on your own computer.** Minecraft and 350+ other
games and apps, with mods, plugins, backups and schedules built in, sharing online without
touching your router, and first-class control from Claude Code and other AI tools.
Fast, light and open source.

> **Status:** building toward 1.0. See the [roadmap](docs/ROADMAP.md).

## What it does
- **Make a server in a couple of clicks:** Minecraft (Paper, Purpur, Fabric, Forge,
  NeoForge, Vanilla, Bedrock, …) natively, and 350+ games and apps from Raptor's egg
  library in Docker. Pterodactyl eggs work too.
- **Run it well:** a live console, players, a file manager with trash, Modrinth add-ons and
  modpacks, incremental backups, schedules, crash explanations, safe updates.
- **Share it:** your LAN address, UPnP, or one toggle for a public address via playit.gg.
- **Let AI help:** `raptr mcp` gives Claude Code, Cursor, VS Code, Zed, Codex and Gemini
  CLI tools to create, run and fix your servers.
- **Lives in your menu bar:** servers keep running with the window closed.

## Install
Downloads will be at [raptr.dev](https://raptr.dev) for macOS, Windows and Linux. On a
Linux server, `raptr serve` runs the engine headless.

## Build from source
```sh
cargo run -p raptr-desktop     # the app
cargo run -p raptr-cli -- help # the raptr command
```
See [CONTRIBUTING.md](CONTRIBUTING.md) for requirements and checks.

## Documentation
- [docs/ROADMAP.md](docs/ROADMAP.md): what's next
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): how it fits together
- [docs/decisions](docs/decisions/): why things are the way they are

## Licence
Raptr is free and open source under the [GNU AGPL-3.0](LICENSE). Fork it and improve it;
if you share a modified version, or run one as a service for others, publish its source
under the same licence. Contributions use the [DCO](CONTRIBUTING.md#developer-certificate-of-origin-dco).

The licence covers the code. The Raptr name and logos are Xena Studios marks: forks are
welcome, but please give yours its own name and icon.
