# Yolks: Raptr's images

The containers the [server library](../eggs)'s eggs run in, named the way
Pterodactyl names its own:

| Image | What it's for |
|---|---|
| `ghcr.io/xena-studios/raptr-yolks:<tag>` | Runs servers (the tags below) |
| `ghcr.io/xena-studios/raptr-installers:debian` | Runs eggs' install scripts |
| `ghcr.io/xena-studios/raptr-steamcmd:debian` | Runs SteamCMD and Source games |

Small, multi-arch where the runtime is, rebuilt every week with the base images'
security updates, and smoke-tested the way Wings runs servers before anything is
published.

| `raptr-yolks` tag (or image) | Base | CPUs |
|---|---|---|
| `java_8`, `java_11`, `java_17`, `java_21`, `java_25` | Eclipse Temurin JRE (Ubuntu) | amd64, arm64 |
| `nodejs_22`, `nodejs_24`, `nodejs_26` | Node.js (Debian slim) | amd64, arm64 |
| `python_3.11` … `python_3.15` | Python (Debian slim) | amd64, arm64 |
| `php_8.3`, `php_8.4`, `php_8.5` | FrankenPHP (PHP in Caddy) with Composer and the common extensions (Debian) | amd64, arm64 |
| `ruby_3.3`, `ruby_3.4`, `ruby_4.0` | Ruby (Debian slim), with a compiler and libraries for gems' native extensions | amd64, arm64 |
| `dotnet_8`, `dotnet_10` | .NET SDK, with the ASP.NET Core runtime (Ubuntu) | amd64, arm64 |
| `bun_1`, `deno_2` | Bun, Deno (Debian) | amd64, arm64 |
| `go_1.26`, `go_1.27`, `rust_1` | Go, Rust toolchains (Debian) | amd64, arm64 |
| `debian` | Debian 13 slim with common libraries, for servers that ship their own binaries | amd64, arm64 |
| `box64` | Debian, with Debian's Box64 on arm64 to run x86-only servers (Bedrock) | amd64, arm64 |
| `raptr-steamcmd:debian` | Debian 13 slim with the 32-bit libraries SteamCMD and Source games need, plus libcurl-gnutls and SQLite | amd64 |
| `raptr-installers:debian` | Debian slim with what install scripts use (curl, jq, unzip, git, …) | amd64, arm64 |

Only supported releases: Java's long-term ones, Node's LTS and current,
Python's, PHP's and Ruby's maintained versions, .NET's LTS. A version leaves when its
upstream support ends.

## What every image does

- **Works the way Wings runs servers:** as the servers' user (no account
  in the image is needed), with a read-only root filesystem and a tmpfs
  `/tmp`. `HOME` is `/home/container`, the server's folder; nothing is
  written anywhere else, so caches point there too (`GOPATH`,
  `CARGO_HOME`, `DENO_DIR`, NuGet's in `HOME`, Ruby's `GEM_HOME`,
  Composer's and Caddy's data).
- **Starts eggs unchanged:** the entrypoint (`entrypoint.sh`) behaves like
  the Pterodactyl and Pelican yolks': it sets `TZ` and `INTERNAL_IP`, turns
  `{{VAR}}` in `STARTUP` into `${VAR}`, and evaluates it in
  `/home/container`, under `tini` so signals reach the server.
- **`gh-release`** (`raptr-installers`): GitHub releases without GitHub's
  API, whose anonymous limit (60 requests an hour per address) shared
  hosts and CI runners run out of. `gh-release tag <owner/repo> [latest|<tag>]`
  resolves a release, `gh-release assets <owner/repo> <tag>` lists its files
  with GitHub's SHA-256s, and `gh-release download <owner/repo> <tag>
  <asset> <file>` downloads one and checks it.
- **Has nothing to install at start:** curl, git, jq, and the runtime are
  in the image. `raptr-installers` has what most install scripts use. A few
  run `apt-get` in the install container, which is thrown away afterwards:
  some download Debian packages and keep only the libraries the server
  needs in its folder (Mosquitto, ZNC, Prosody, NadekoBot, OpenArena,
  Freeciv), and some install a tool they need: a compiler to build the
  server from source (Luanti, Odamex, One Hour One Life, Simutrans), or
  7-Zip (SPT).

## Changing them

`images.json` lists every image and tag: its Dockerfile's folder, the `VERSION` it's
built with, its CPUs, and the command and output its smoke test checks.
`test.sh <local image> <image:tag>` runs the smoke test locally. The **Yolks** workflow (`.github/workflows/yolks.yml`)
builds every image natively on each CPU for a pull request (publishing
nothing), and publishes on `main`, weekly, and on demand. Eggs refer to
the tags (`ghcr.io/xena-studios/raptr-yolks:java_21`). Once the images are published,
pin them by digest (`…:java_21@sha256:…`) so a rebuild reaches servers only when an egg
changes; the engine pulls pinned images by digest.

## Database images

Database hosts (decision 0010) run the official MariaDB, PostgreSQL and Valkey images,
not yolks: each version's tested patch releases are pinned by their multi-arch index
digest in [`versions.json`](../crates/raptr-core/src/databases/versions.json). The
**Database images** workflow (`.github/workflows/db-images.yml`) runs with the weekly
rebuild and fails when a pinned digest is gone, and flags a newer patch release to test
(`scripts/check-db-images.sh`). Add one only once it's been out two weeks.
