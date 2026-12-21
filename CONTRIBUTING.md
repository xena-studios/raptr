# Contributing

Thanks for helping. Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) first: it says
where things live and where new ones go. Setup and checks are below; the
[roadmap](docs/ROADMAP.md) says what's being built.

## Layout

```
crates/raptr-core/     the engine (no UI): servers, runtimes, containers, eggs, backups and
                       destinations, schedules, files, add-ons, databases, blueprints, the
                       control API, machines over SSH, the Raptr Cloud link, playit.gg
crates/raptr-cli/      the `raptr` binary: serve, mcp, proxy, link, update and the control
                       commands
crates/raptr-desktop/  the Tauri shell (Raptr.app / Raptr for Windows and Linux)
crates/raptr-relay/    our own game relay (planned for after 1.0; a placeholder today)
web/apps/app/          the React app: the desktop UI, and the web and phone app at
                       cloud.raptr.dev
web/apps/site/         raptr.dev (Astro + Starlight), install.sh and the legal pages
web/apps/cloud/        Raptr Cloud on Cloudflare Workers: accounts, teams, pairing and the
                       end-to-end encrypted relay for remote sessions
web/packages/protocol/ generated protocol types, the typed client, its transports and the
                       Link crypto
web/packages/tokens/   design tokens shared by the app and the site
eggs/                  the server library: one folder per egg (egg.yaml, install.sh, icon.png)
yolks/                 the images eggs run in (raptr-yolks, raptr-installers, raptr-steamcmd)
presets/               ready-made setups (YAML) that name an egg
schemas/               the blueprint JSON Schema
assets/                brand/ (logo sources and the press kit) and icons/ (app and tray icons)
fuzz/                  cargo-fuzz targets (nightly, not a workspace member)
docs/                  ROADMAP, ARCHITECTURE, PLATFORMS, RELEASING, BRAND, PERFORMANCE,
                       EGG-QA, link-protocol, decisions/, releases/
scripts/               check-cross, check-dco, check-lock-age, brand, icons and image checks
.github/               CI (Rust, web, Cloud, site, yolks, fuzz, databases), release, DCO
                       check, templates (Renovate is renovate.json at the root)
```

`web/` is a pnpm workspace with its own README.

**Brand:** the name, logos, colours and voice are in [docs/BRAND.md](docs/BRAND.md). Logo
files are drawn from `assets/brand/source/` by `node scripts/brand.mjs`; never edit a
generated copy.

## Setup

The compiler version is pinned in `rust-toolchain.toml`; with
[rustup](https://rustup.rs) installed, `cargo` picks it up by itself. The app also needs
Node 24 and pnpm (`corepack enable`).

- **macOS:** the Xcode command line tools (`xcode-select --install`).
- **Windows:** Visual Studio Build Tools with the "Desktop development with C++"
  workload (MSVC and the Windows SDK).
- **Windows:** WebView2 comes with Windows 10/11.
- **Linux (Debian/Ubuntu):** the web view and tray libraries Tauri links against:

  ```sh
  sudo apt install pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev \
    libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev
  ```

Then, from the repository's root:

```sh
pnpm --dir web install                 # once, and after pulling
pnpm --dir web desktop                 # the desktop app, with hot reload
pnpm --dir web app                     # the React app in a browser, on the fake engine
pnpm --dir web site                    # raptr.dev
pnpm --dir web cloud                   # Raptr Cloud under wrangler dev
cargo run -p raptr-cli -- help         # the raptr command
cargo run -p raptr-cli -- serve        # the engine headless
```

Set `RAPTR_HOME` to a scratch folder so testing never touches your real servers:
`RAPTR_HOME=/tmp/raptr-dev pnpm --dir web desktop`.

`desktop` and `app` both serve the React app on port 5173, the port Tauri's dev window
expects. To run the browser app on another port, pass it on:
`pnpm --dir web --filter @raptr/app dev --port 5300`. In the browser, the app runs on a
fake engine in the page, so no Rust build is needed; `?machines` adds made-up SSH
machines and `?web` shows the web app against a made-up Raptr Cloud.

The first `desktop` or `cargo` run compiles the workspace, which takes a few minutes.

Installers: `pnpm --dir web tauri build`; see [docs/PLATFORMS.md](docs/PLATFORMS.md).

### Scripts

`web/package.json` runs these from the root with `pnpm --dir web <script>`:

| Script | What it does |
|---|---|
| `desktop` | the desktop app (`tauri dev`), with hot reload |
| `app` | the React app in a browser, on the fake engine |
| `site` | raptr.dev's dev server |
| `cloud` | Raptr Cloud under `wrangler dev` |
| `tauri` | the Tauri CLI, run in `crates/raptr-desktop` (`tauri build`, `tauri signer …`) |
| `check` | Biome, then type checks for every package, and that the brand files are up to date |
| `format` | Biome, writing its fixes |
| `test` | Vitest for the protocol package, the app and Cloud |
| `e2e` | Playwright flows for the app (WebKit and Chromium) on the fake engine, against the dev server |
| `e2e:build` | the same flows against the built app, as CI runs them (`vite build --mode e2e`) |
| `e2e:perf` | the console flood measurement in [docs/PERFORMANCE.md](docs/PERFORMANCE.md) |
| `build` | builds the tokens, the desktop app's UI, the web app, Cloud and the site |

## Checks

CI runs these on macOS, Windows and Linux; run them before you push:

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
scripts/check-cross.sh        # type-checks Windows and Linux from macOS
cargo deny check              # optional locally: cargo install cargo-deny

pnpm --dir web check          # Biome and the type checks
pnpm --dir web test
pnpm --dir web build
pnpm --dir web e2e            # when you change the app
```

The e2e flows need Playwright's browsers once (`pnpm --dir web/apps/app exec playwright
install chromium webkit`) and serve the app on port 5199; set `RAPTR_E2E_PORT` to use
another.

`scripts/check-cross.sh` catches code behind `#[cfg(windows)]` or
`#[cfg(target_os = "linux")]` that doesn't build. It needs no cross toolchain: build
scripts get a stub C compiler, and output goes to `target/cross`.

Lints are set once in the root `Cargo.toml` (`[workspace.lints]`): no `dbg!`, `todo!`
or `unimplemented!`, every `unsafe` block has a `// SAFETY:` comment, and
`#[must_use]` results are used.

Tests:
- Core unit tests sit next to the code (`mod tests`, or `tests.rs` beside a folder
  module). Integration tests are in `crates/raptr-core/tests/`, one file per area,
  with shared fixtures in `tests/common/mod.rs`.
- They run `raptr-fake-server` (`crates/raptr-core/src/bin/fake_server.rs`) instead of
  a real game, so they're fast and offline. Every test gets its own temp folder and a
  free port; never use a fixed port or rely on test order.
- The Docker test skips itself when Docker isn't running.
- The tests that need Docker for real (database hosts, the SSH machine, image pulls)
  are `#[ignore]`d, so `cargo test` lists them as ignored rather than passing them.
  Run them with `RAPTR_DOCKER_TESTS=1 cargo test -p raptr-core -- --ignored`; the
  Database tests workflow runs them on Linux.

## Fuzzing

`fuzz/` holds [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) targets for the
parsers that read what Raptr didn't write: eggs in every format Raptr imports, which must
also survive export and import unchanged (`egg`),
each config file writer (`config_properties`, `config_ini`,
`config_json`, `config_yaml`, `config_xml`: editing a file must never panic, and
making the same edit again must change nothing), control API request lines
(`control_request`), and archive entry names (`archive_paths`: the path checks, and
unpacking zips and tars the ways Raptr does, which must keep every file in its folder).
It isn't a workspace member and needs nightly:

```sh
rustup toolchain install nightly
cargo install cargo-fuzz --version 0.13.2 --locked
python3 fuzz/seed.py                 # seeds fuzz/corpus/ from eggs/ and fixtures
cd fuzz
cargo +nightly fuzz list
cargo +nightly fuzz run config_json -- -max_total_time=120
cargo +nightly fuzz run config_json artifacts/config_json/crash-…   # reproduce one
```

The targets reach crate-private parsers through `raptr_core::fuzzing` (the `fuzzing`
feature). A crash is a bug in `raptr-core`: fix it there and add a unit test with the
input. `.github/workflows/fuzz.yml` type-checks the targets on every pull request that
touches `crates/` or `fuzz/`, runs every target for two minutes each week and uploads
any crash as an artifact. `fuzz/Cargo.lock` is committed, like the root one.

## Code style

- Keep logic in `crates/raptr-core`; the app lays things out and reacts to events, the
  CLI parses arguments and prints. The React app talks to the engine only through
  `@raptr/protocol`, never through its own Tauri commands.
- Files stay under ~800 lines. When one grows past that, split it into a folder
  module along its natural seams (see `server/` or `integrations/control/`).
- Each module starts with a short `//!` doc saying what's in it.
- Errors: the core's `Error` (`crates/raptr-core/src/error.rs`); `anyhow` only in the CLI.
- TypeScript: strict, formatted and linted by Biome (`pnpm --dir web check`). Components
  are function components; no `any`.
- Words in the UI are plain: "server", "add-on", "on this computer", not "recipe",
  "egg" or "backend".
- Not over-engineered: the simplest thing that is robust.

## Dependencies

Add one only when it's truly needed, pinned to an exact version that was published
**at least 14 days ago** (check crates.io or npm). The rule is enforced three ways:
pnpm refuses younger versions (`minimumReleaseAge` in `web/pnpm-workspace.yaml`),
Renovate waits 14 days (`minimumReleaseAge` in the studio's Renovate settings,
[`xena-studios/.github`](https://github.com/xena-studios/.github/blob/main/renovate-config.json),
which `renovate.json` extends), and
`scripts/check-lock-age.mjs` fails a pull request whose `Cargo.lock` or `pnpm-lock.yaml`
adds a younger version. A security fix that can't wait gets the `security-fix` label
(Renovate adds it to its security PRs), which turns that failure into a warning.

## Developer Certificate of Origin (DCO)

Raptr uses the [Developer Certificate of Origin 1.1](https://developercertificate.org/)
instead of a CLA. You keep the copyright to your contributions, and they're licensed under
the project's licence (AGPL-3.0). Every commit must be signed off:

```sh
git commit -s -m "feat(console): copy the selection"
```

This adds `Signed-off-by: Your Name <you@example.com>`, certifying you wrote the change
(or have the right to submit it) under the project's licence. The name and email must
match the commit author; CI checks it on pull requests (`scripts/check-dco.sh`). Commits
by bots such as Renovate are exempt.
Forgot? `git commit --amend -s`, or `git rebase --signoff main` for a branch.

## Commits

Work happens on a branch per piece of work (`feat/eggs-yaml`, `docs/…`) with a pull
request into `main`, squash-merged, so its title becomes the commit: write it as a
Conventional Commit. Small, one change each, every commit building. Messages follow
[Conventional Commits](https://www.conventionalcommits.org): a type, an optional scope
(`core`, `cli`, `desktop`, `app`, `protocol`, `site`, `library`, …), and what changed:

```
feat(app): copy the console selection
fix(core): match regex done lines in eggs
refactor(core): split server/files into paths, archives and downloads
docs: explain the protocol transports
```

Types: `feat`, `fix`, `perf`, `refactor`, `docs`, `test`, `build`, `ci`, `chore`. A
breaking change to the protocol or the data folder gets a `!` (`feat(protocol)!: …`) and a
`BREAKING CHANGE:` line in the body.

Add a line to `CHANGELOG.md` under "Unreleased" for anything a user would notice.

## Releases

Raptr is at 0.x: one minor version per big release (0.2, 0.3, …) until 1.0, when the
formats freeze. A maintainer tags a release with git (`v0.1.0`); the release workflow
builds, signs and checks every app and CLI archive and drafts the GitHub release from
`docs/releases/v<version>.md`, and publishing the draft points the app's updater at it.
How to cut one, dry runs included, is in [docs/RELEASING.md](docs/RELEASING.md).

Until 1.0 the egg format and the protocol may change, but the data folder may not break:
every change to what Raptr stores comes with a migration and a test (see "Versions and
migrations" in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md#versions-and-migrations)).

## The server library

The games and apps that run in Docker are eggs, one folder each in `eggs/<category>/<name>/`
(`egg.yaml`, `install.sh`, `icon.png`), packed into the engine at build time. The format,
how to import and export eggs, and the commands that check them are in
[eggs/README.md](eggs/README.md). Notes from running every egg for real are in
[docs/EGG-QA.md](docs/EGG-QA.md).

## Running a server without a container

An egg runs on this computer too when it has a `native:` block: the game's name, the
`provider` that lists versions and downloads it, the Java it needs, the start command
(per OS when it differs), its settings, and the config files Raptr edits. See
`eggs/minecraft/paper/egg.yaml` for a full one and [eggs/README.md](eggs/README.md) for
the format. A new provider is a module in `crates/raptr-core/src/catalog/providers/`.

