# Changelog

All notable changes are listed here. Raptr follows [Semantic Versioning](https://semver.org)
and [Conventional Commits](https://www.conventionalcommits.org).

## [Unreleased]

## [0.1.0]

The first release, a beta (Raptr stays at 0.x until 1.0): the desktop app (Tauri and
React) around the engine, the `raptr` command, and raptr.dev. [Release
notes](docs/releases/v0.1.0.md).

### Added
- **The desktop app:** a sidebar of servers, the server page (console, files, players,
  worlds, add-ons, backups, schedules, network, activity, settings), New server (the
  library, presets, import a server or an egg), and app settings (appearance, containers,
  editors and terminals, AI tools, alerts, checks). Light, dark, high contrast and calm
  looks; text size; keyboard shortcuts. Lives in the menu bar or tray; notifications for
  crashes and finished installs.
- **The engine** (`raptr-core`): servers native or in a container (Docker, Podman,
  OrbStack, Colima, Rancher Desktop), eggs (Pterodactyl-compatible, with Raptr's own
  features), the crash explainer and its fixes, safe updates with rollback, backups,
  schedules, players and worlds, Modrinth add-ons, playit.gg sharing, UPnP, webhooks.
- **The control protocol:** one typed contract (84 methods and the event stream) for the
  app, the `raptr` command and AI tools; the TypeScript client is generated from it.
- **`raptr`:** `serve` (headless), `mcp` (the MCP server for Claude Code, Codex, Gemini
  CLI, Cursor and others) and commands for everything the app does.
- **Updates and releases:** the app updates itself from signed GitHub releases (stable
  and beta); crash reports stay on your computer with Copy report; the release workflow
  builds macOS, Windows and Linux with `raptr` inside.
- **Raptr Cloud accounts:** email-based (sign in with an emailed link, or GitHub, Google
  or Discord where a Cloud sets them up), with optional two-factor authentication by
  passkey or authenticator app and recovery codes; a passkey also signs in on its own.
  With 2FA on, every change to the ways in takes a fresh check with a factor you already
  have, and each change is emailed to you.
  Raptr Cloud lives at cloud.raptr.dev. Its emails come from
  notifications@cloud.raptr.dev with replies to support@raptr.dev, in plain text and HTML,
  and opening a link only asks: a button signs in or confirms, so mail scanners can't use
  it up.
- **Quality:** Playwright flows and axe checks on the fake engine, contract tests against
  a real engine, fuzzed egg parsing, and measured [performance budgets](docs/PERFORMANCE.md).

[Unreleased]: https://github.com/xena-studios/raptr/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/xena-studios/raptr/releases/tag/v0.1.0
