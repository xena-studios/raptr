# Changelog

All notable changes are listed here. Raptr follows [Semantic Versioning](https://semver.org)
and [Conventional Commits](https://www.conventionalcommits.org).

## [Unreleased]

### Added

- **Private GitHub repos on every machine:** connect GitHub where you link a blueprint, or
  with `raptr github login` (`--machine` for another machine), and that machine reads its
  private blueprints, releases and Actions artifacts with one token. It stays on the
  machine, and SSH keys and Git sign-ins you already have keep working. A GitHub repo is
  also tried over SSH when nothing else can read it.
- A linked server says when its blueprint's repo can't be read any more (an expired token,
  for one), and what to do about it.

### Changed

- A blueprint's `port` and a newer `version` now reach servers that already follow it, at
  their next sync. A port in use is left alone. A version is installed after a backup, is
  put back if it doesn't work, and never goes down.
- **Sync before every start** is only for a blueprint you trust, as syncing new commits at
  the next start already was: both skip the preview.
- Through Raptr Cloud, only a machine's admins can link its first server to a private repo.
- A blueprint you don't trust can't bring plugins from another owner's private repo.
- An address with a password or token in it is refused when linking a blueprint.

### Fixed

- A blueprint sync brings the commit its preview showed. One that waited for the next start
  (after a new secret or a database's port change, too) took the branch's newest commit,
  even from a blueprint you don't trust.
- Files ticked to replace are replaced when a sync waits for the next start.
- Servers of a network that sync at the same moment get the same generated secret.
- A server made from a blueprint in a container gets the blueprint's `version` instead of the
  newest one.
- When Git can't read a repo, the message names the machine, the repo and the fix, instead
  of "and the repository exists". A Git command that hangs is ended.

## [0.1.1]

[Release notes](docs/releases/v0.1.1.md).

### Added

- The blueprint action downloads a released raptr instead of compiling it when
  `raptr-version` is a release tag (`v0.2.0`), and checks it against the release's
  `SHA256SUMS`. A branch or commit still compiles. A boot test in CI drops from about
  twenty minutes of building to seconds.
- `raptr blueprint test --dev` and `apply --dev` take each plugin that has a `dev` path from
  that file when it exists, as dev mode does. A repo that builds its own plugins can now
  boot-test them in the workflow that built them, before any artifact is published.
- **Blueprint profiles:** a blueprint can say what differs on some machines.
  `[profiles.local.servers.survival]` gives a server its own `memory`, `java` heap and
  flags, `variables` and `port`, and a link picks one profile (when linking, making
  servers from a blueprint, or later in Settings → Blueprint). So one blueprint runs on
  a laptop and on the production machine. `raptr blueprint apply` and `test` take
  `--profile <name>`.
- **Guest engines:** `raptr serve --guest <app>` is an engine another app (Swoop) starts
  for itself. When the Raptr app opens, it takes the servers over (`handoff`): they stop
  to save and start again in the app, instead of the app saying "already running".
- **Which pack a server came from:** `server_status` has `modpack`, the Modrinth pack a
  server was made from (modpack_create with a version), so another app can hand players
  the same pack.

### Fixed

- `raptr blueprint test` can boot a server whose egg only runs in a container (NanoLimbo):
  it stopped with "Pick what kind of server to make."
- **Raptr stuck on "Raptr is still starting":** when Swoop started its guest engine again
  just as the app took its servers over, the app never got the data folder. It now asks
  that guest to hand over too, and otherwise works as a client of whichever engine owns
  the folder (also `raptr serve`, where it used to say "already running" and quit),
  owning it once that engine goes. The window waits for the engine rather than fail.
- **A kicked player stayed listed:** a Minecraft server's join and leave lines (a kick or
  a ban included) change who's on at once, rather than at the next ping, up to 10 seconds
  later.

## [0.1.0]

The first release, a beta (Raptr stays at 0.x until 1.0). [Release
notes](docs/releases/v0.1.0.md).

### Added
- **Desktop app** (Tauri 2 and React) for macOS, Windows and Linux: servers in a sidebar;
  a server page with console, files (Monaco editor, trash), players, worlds, config,
  add-ons, backups, databases, schedules, network, activity and settings; New server;
  app settings. Light, dark, high-contrast and calm looks, text size, keyboard
  shortcuts. Runs in the menu bar or tray, notifies on crashes and finished installs,
  keeps the computer awake while servers run, and stops empty servers if asked.
- **Server library:** 352 games and apps from eggs (Raptr's `RPTR_v2` format;
  Pterodactyl and Pelican eggs import and export). Minecraft (Paper, Purpur, Folia,
  Fabric, Forge, NeoForge, Vanilla, Velocity, Bedrock), Terraria and Steam games run
  natively; the rest in a container (Docker, Podman, OrbStack, Colima, Rancher Desktop).
- **Presets:** Survival with friends (asks who can join), Modded: Fabric + performance,
  Creative build server, Valheim, Palworld and Terraria setups. Memory guide; imports of
  a server folder or a backup; a Modrinth modpack from New server (search Modrinth, or a
  `.mrpack` file); Export server to a zip that imports again.
- **Running servers:** crash explainer with one-press fixes and Ask AI; Share log to
  mclo.gs (the last 200, 1,000 or 5,000 lines, previewed, secrets and IPs hidden); safe
  updates with automatic rollback; players, whitelists, ops, bans and worlds; Modrinth
  add-ons; Thunderstore, uMod and Steam Workshop
  mods; activity log; webhook alerts.
- **Backups:** incremental and deduplicated, with restore; scheduled every N hours;
  copies at destinations (a folder, or S3-compatible storage, optionally encrypted);
  retention per place; manual backups never pruned.
- **Schedules:** multi-step (warn, wait, back up, restart, update, command).
- **Sharing:** LAN address, UPnP, a connection check, your own domain, and Share online
  through playit.gg.
- **Databases:** MariaDB, MySQL, PostgreSQL, Valkey and MongoDB hosts in containers,
  linked to servers and wired into known plugins, with dumps, imports and exports, a
  browser, updates with rollback, alerts, read-only users, and LAN or internet access
  with an allowlist and TLS.
- **Blueprints:** servers described in Git, with locked add-ons and releases.
- **Other machines:** add a machine over SSH (`raptr proxy`); install and update Raptr
  there; root logins get a `raptr` user.
- **Raptr Cloud** (cloud.raptr.dev, optional, free): accounts by email link, GitHub,
  Google or Discord; passkeys and authenticator apps as second factors, with recovery
  codes; the web and phone app (installable); machines linked by code and reached
  through an end-to-end encrypted relay; desktop sign-in by device code.
- **Teams:** organisations with Owner, Admin, Operator, Viewer and Guest roles,
  per-server and per-group grants, invites by link or email, protected servers, an
  audit log with CSV export, machine transfers, service accounts and API tokens.
- **AI tools:** `raptr mcp` with 182 tools in groups (a core set by default,
  `--tools` for more), set up from Settings → AI tools for Claude Code, Codex, Gemini
  CLI, Cursor, VS Code, Windsurf, Zed and T3 Code; Ask AI; editor and terminal choice.
- **`raptr` command:** `serve`, `mcp`, `proxy`, `link`, `update` and commands for
  everything the app does; `install.sh` with a systemd or launchd service.
- **Data folder:** versioned with migrations; Settings → Storage moves servers, backups
  and the trash elsewhere.
- **Updates:** signed, stable and beta channels; crash reports kept locally.
- **Uninstall:** Settings → About → "Remove Raptr from this computer…", `raptr
  uninstall` and `install.sh --uninstall` remove the command, the service, login items,
  AI tool entries and the Cloud link; data and containers only if asked.
- **Quality:** a typed protocol (226 methods with permissions) shared by the app, CLI and
  AI tools; Playwright and axe on the fake engine; contract tests; fuzzing; measured
  [performance budgets](docs/PERFORMANCE.md).

### Known issues
- GNOME without the AppIndicator extension has no tray; closing the window quits.
- WebKitGTK performance on Linux isn't measured yet.
- The phone app's safe areas on iOS aren't checked on a device yet.
- A Windows computer can't be reached as another machine (no service yet).

[Unreleased]: https://github.com/xena-studios/raptr/compare/v0.1.1...HEAD
[0.1.1]: https://github.com/xena-studios/raptr/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/xena-studios/raptr/releases/tag/v0.1.0
