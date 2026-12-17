# Contributing

Thanks for helping. Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) first: it says
where things live and where new ones go. Setup and checks are below; the
[roadmap](docs/ROADMAP.md) says what's being built.

## Layout

```
crates/raptr-core/     the engine (no UI): servers, runtimes, containers, eggs, backups,
                       schedules, files, add-ons, control API, playit.gg, AI tools, import
crates/raptr-cli/      the `raptr` binary: serve, mcp and the control commands
crates/raptr-desktop/  the Tauri shell (Raptr.app / Raptr for Windows and Linux)
crates/raptr-relay/    the game relay (release 3, placeholder)
web/apps/app/          the React app (the desktop UI; web and phone later)
web/apps/site/         raptr.dev (Astro + Starlight)
web/apps/cloud/        Raptr Cloud on Cloudflare Workers (release 2, placeholder)
web/packages/protocol/ generated protocol types, the typed client and its transports
web/packages/tokens/   design tokens shared by the app and the site
eggs/                  the server library: one folder per egg (egg.yaml, install.sh, icon.png)
yolks/                 the images eggs run in (raptr-yolks, raptr-installers, raptr-steamcmd)
presets/               ready-made setups (YAML) that name an egg
assets/                brand/ (logo masters and the press kit) and icons/ (app and tray icons)
fuzz/                  cargo-fuzz targets (nightly, not a workspace member)
docs/                  ROADMAP, ARCHITECTURE, PLATFORMS, EGG-QA, BRAND, decisions/
scripts/               check-cross, check-dco, make-windows-icon
.github/               CI (Rust, web, yolks, fuzz), DCO check, templates, Dependabot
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

Then:

```sh
pnpm --dir web install
pnpm --dir web desktop                 # the app, with hot reload
pnpm --dir web app                     # the React app in a browser, on the fake engine
cargo run -p raptr-cli -- help         # the raptr command
cargo run -p raptr-cli -- serve        # the engine headless
```

Set `RAPTR_HOME` to a scratch folder so testing never touches your real servers.

Installers: `pnpm --dir web tauri build`; see [docs/PLATFORMS.md](docs/PLATFORMS.md).

## Checks

CI runs these on macOS, Windows and Linux; run them before you push:

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
scripts/check-cross.sh        # type-checks Windows and Linux from macOS
cargo deny check              # optional locally: cargo install cargo-deny
```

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
Dependabot waits 14 days (`cooldown`), and `scripts/check-lock-age.mjs` fails a pull
request whose `Cargo.lock` or `pnpm-lock.yaml` adds a younger version. A security fix
that can't wait gets the `security-fix` label, which turns that failure into a warning.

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
by bots such as Dependabot are exempt.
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

