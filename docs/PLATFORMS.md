# Platforms

Raptr runs on macOS, Windows and Linux. The engine is the same everywhere;
what differs is which game servers have a build for your OS and how the app sits in
the background.

**Windows and Linux are early in 0.1.** CI builds and tests them, but the app hasn't been
run on real Windows and Linux machines yet (it's on the
[owner's checklist](ROADMAP.md#the-owners-checklist-before-shipping)).

## At a glance

| | macOS 12.3+ | Windows 10 (1809+) / 11 | Linux x64 (Ubuntu 22.04+, Debian 12+, Fedora 38+) |
|---|---|---|---|
| Installer | `.dmg` (Apple Silicon and Intel) | `.exe` (NSIS, per-user, no admin) | `.deb`, `.AppImage` |
| Minecraft Java (Paper, Fabric, Forge, …) | ✓ | ✓ | ✓ |
| Minecraft Bedrock | Docker only | ✓ | ✓ (x64 only) |
| Terraria | ✓ | ✓ | ✓ |
| Steam games (Valheim, Palworld, Rust, …) | Docker, Intel Macs only ("Not on Apple Silicon") | ✓ | ✓ (x64 only) |
| Pterodactyl eggs | Docker | Docker | Docker |
| Menu bar / tray icon | ✓ (menu bar) | ✓ (notification area, colour icon) | ✓ (AppIndicator, colour icon; GNOME needs the AppIndicator extension) |
| Keep servers running with the window closed | ✓ | ✓ | ✓ (with a tray; see below) |
| Open at login | ✓ (LaunchAgent) | ✓ (Run key) | ✓ (XDG autostart) |
| The `raptr` command | in the `.app` (`Contents/MacOS`) | next to the app | `/usr/bin` |
| Headless (`raptr serve`) | ✓ (launchd service from `install.sh`) | ✓ (no service or `install.ps1` yet) | ✓ (systemd user service from `install.sh`; x64 and arm64, static, any glibc) |
| Reached as another machine (SSH) | ✓ | not yet (it can reach others) | ✓ |

## Where your data lives

| OS | Folder |
|---|---|
| macOS | `~/Library/Application Support/Raptr` |
| Windows | `%LOCALAPPDATA%\Xena Studios\Raptr` |
| Linux | `$XDG_DATA_HOME/raptr` (usually `~/.local/share/raptr`) |

On Windows the app itself is installed in `%LOCALAPPDATA%\Raptr` (Tauri's per-user
installer). Data has its own folder, so updating or uninstalling the app never touches it.

`RAPTR_HOME` overrides it on every OS. Servers, their backups and the trash can live
somewhere else, such as an external drive: Settings → Storage.

## Requirements

**Everywhere**
- Java is downloaded per server (Eclipse Temurin), so nothing to install for Minecraft.
- A container engine is only needed for servers that run in a container: Docker Desktop,
  OrbStack (macOS), Colima, Rancher Desktop, Podman (rootless or rootful; Podman machine
  on macOS and Windows) or Docker Engine (Linux). Raptr finds them by `DOCKER_HOST`, the
  current Docker context and each engine's usual socket or pipe; `raptr containers` lists
  what answers and `raptr containers use <engine>` picks one when several do.
- Linux with SELinux enforcing (Fedora, RHEL): server folders are mounted with a shared
  label (`:z`). Rootless Podman keeps your user id inside containers (`keep-id`), so
  server files stay yours.

**macOS**
- Apple Silicon: Intel-only servers (and Java 8, which has no Apple Silicon build) need
  Rosetta: `softwareupdate --install-rosetta`. The doctor checks for it.
- Releases are signed with a Developer ID and notarised, the app and the `.dmg` both
  (release.yml checks them with Gatekeeper). Builds without the Developer ID, such as
  dry runs and local builds, are ad-hoc signed: their first open needs System Settings →
  Privacy & Security → Open Anyway. "Damaged" means quarantined:
  `xattr -cr /Applications/Raptr.app`.
- macOS 15+ asks once for local network access (UPnP and players on your network);
  `NSLocalNetworkUsageDescription` in `crates/raptr-desktop/Info.plist` says why.

**Windows**
- Windows Defender Firewall asks the first time a server listens on a port; allow it on
  private networks so friends on your LAN can join.
- Unsigned builds trigger SmartScreen ("More info" → "Run anyway").
- Docker Desktop uses the `npipe` named pipe; no setup needed.
- Servers that stop with Ctrl-C (Valheim, Palworld, Satisfactory) get a real Ctrl-C in
  their hidden console, so they save before exiting; if that fails they are killed after
  the stop timeout.

**Linux**
- WebKitGTK 4.1 and GTK 3, X11 or Wayland. The `.deb` pulls them in; the AppImage
  bundles them and needs `libfuse2` (or run it with `--appimage-extract-and-run`).
- SteamCMD needs 32-bit libraries: `sudo apt install lib32gcc-s1` (Debian/Ubuntu).
- Servers run as your user; under Docker Engine, containers run as your UID so files
  stay yours.
- If Raptr crashes, the kernel ends its servers too (`PR_SET_PDEATHSIG`).

## Running in the background

Closing the window leaves servers running and Raptr in the menu bar / notification area /
tray (Settings → "Running in the background"); the window's web view is closed, so only
the engine stays in memory.

On a Linux desktop without a tray (GNOME without the AppIndicator extension), or if the
tray fails to start, closing the window works like quitting: if servers are running, Raptr asks first, then stops them so
they can save. It never keeps running invisibly. Run servers headless with `raptr serve`
instead if you want them up without a window.

## Building from source

See [CONTRIBUTING.md](../CONTRIBUTING.md#setup) for what to install. Then:

```sh
pnpm --dir web install
pnpm --dir web tauri build             # the app and its installer for this OS
cargo build --release -p raptr-cli     # the raptr command alone
```

The release workflow (rebuilt for Tauri in [roadmap](ROADMAP.md) phase 5) keeps the file
names raptr.dev links to: `raptr-macos-arm64.dmg`, `raptr-macos-x64.dmg`,
`raptr-windows-x64-setup.exe`, `raptr-linux-x64.deb`/`.AppImage`, the `raptr` command
alone as `raptr-cli-{linux-x64,linux-arm64,macos-arm64,macos-x64}.tar.gz` (the Linux ones
static, built with musl, so they run on older distributions too), and `SHA256SUMS`. How a
release is made: [RELEASING.md](RELEASING.md). The Windows icon (`assets/icons/app/raptr.ico`) is generated by
`scripts/make-windows-icon.py`.
