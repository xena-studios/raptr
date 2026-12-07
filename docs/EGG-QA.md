# Egg QA (2026-12-07)

Live run of the server library on an Apple Silicon Mac (arm64) with OrbStack
(Docker API 1.56, containerd image store), with a fresh `RAPTR_HOME`.

For each egg: `raptr library create <entry> …` with the variables and
files from the egg's `raptr.yaml` `test:` section, a free port, then `run`, wait
for **Running** (the egg's done line, within `test.done_timeout`), check
`test.config` (our config-file editing), send `test.command` and look for
`test.expect`, read the player count where there is one, then `stop`.

"emulated" means the egg is amd64-only (`arch: [amd64]`) and ran as `linux/amd64`.

| Egg | Result | Notes |
|---|---|---|
| minecraft/nanolimbo | pass | command ok; players 0/100 |
| minecraft/gate | pass | players 0/1000 (Go proxy) |
| minecraft/waterfall | pass | proxy; command ok; players 0/1 |
| minecraft/canvasmc | pass | Paper fork; command ok; players 0/20 |
| minecraft/nukkit | pass | Bedrock; command ok |
| minecraft/pocketmine-mp | pass | Bedrock, emulated; command ok |
| minecraft/leaf | fail (upstream) | install script: `api.leafmc.one` doesn't resolve (NXDOMAIN); the egg's download site, not ours |
| generic/nodejs | pass | test files; console echo ok |
| generic/python | pass | test files; console echo ok |
| generic/go | pass | test files (with a module download); console echo ok |
| voice/mumble | pass | `murmur.ini` port written |
| voice/teamspeak | pass after fix | done line is `regex:…`, never matched: fixed |
| voice/ergo | pass | `ircd.yaml` port written |
| voice/inspircd | pass after fix | emulated; installer pulled the arm image (fixed: platform), then refused to run as root (fixed: non-root user) |
| software/uptime-kuma | pass | |
| software/ntfy | pass | admin user created at start |
| software/pocketbase | pass | superuser created at start |
| software/nats | pass | JetStream on |
| software/gotify | pass | |
| standalone/teeworlds | pass | |
| standalone/ddnet | pass | |
| standalone/openttd | pass | emulated; command ok |
| standalone/mindustry | pass | command ok |
| standalone/luanti | pass | |
| steam/assetto-corsa | pass | arm64 build, no SteamCMD |
| steam/soldat | fail (environment) | 32-bit SteamCMD segfaults under OrbStack's x86 emulation (`qemu: uncaught target signal 11`), also in a plain `docker run --platform linux/amd64` without our hardening |

**24 of 26 pass.** The library has no database eggs (Redis, Postgres, MariaDB), so
NATS and PocketBase stand in for them.

## Fixed in our importer/runtime

- **Intel-only eggs on ARM** (152 eggs) now run under emulation: install and server
  containers ask for `linux/amd64` on pull and create (was: the installer pulled the
  ARM image and the server's x86 download failed, or the egg was refused outright).
- **Containers ran as root on macOS/Windows.** Pterodactyl's Wings never runs servers
  as root, and eggs are written for that; InspIRCd refuses to start as root. Servers
  now run as Wings' uid (988:988) there, and as the file owner on Linux, as before.
- **`regex:` done lines** (56 eggs, e.g. TeamSpeak's `regex:VirtualServerBase.*listening on`)
  were matched as plain text, so those servers stayed "Starting" forever.
- **Digest-pinned images** (`name:tag@sha256:…`, which is most of the library) were
  pulled by tag; they're now pulled and run by digest.

## Still broken

- **SteamCMD eggs on Apple Silicon.** Nearly every Steam egg installs through 32-bit
  SteamCMD, which crashes under QEMU's i386 emulation in OrbStack. Fixing it needs a
  box86/box64-based SteamCMD in the egg images (Raptr's yolks), not the app.
- Source (A2S) player counts are unit-tested, but couldn't be checked live for the
  reason above.
