# Architecture

How Raptr fits together, and where to put new things. For what the app does,
see the [README](../README.md); for per-OS details, [PLATFORMS.md](PLATFORMS.md).

## Coming from Pterodactyl

| Pterodactyl | Raptr |
|---|---|
| Panel | The Raptr app: `raptr-desktop` and the React app in `web/apps/app` |
| Wings | The engine, `raptr-core` (headless: `raptr serve`) |
| Eggs | `eggs/<category>/<name>/` (`egg.yaml` in `RPTR_v2`: PTDL_v2 as YAML with a `raptr:` block, plus `install.sh`) |
| Yolks, installers | `yolks/`: `raptr-yolks:<lang>_<version>`, `raptr-installers:debian`, `raptr-steamcmd:debian` |

Unlike Pterodactyl, the panel and the engine usually run on the same computer, in one
app. See [0006 Naming](decisions/0006-naming.md).

## Crates

| Crate | Binary | Role |
|---|---|---|
| `crates/raptr-core` | `raptr-fake-server` (tests only, `src/bin/fake_server.rs`) | The engine. No UI code: servers on disk, downloads, processes and containers, backups, schedules, the control API, Raptr's own updates and crash reports. |
| `crates/raptr-cli` | `raptr` | `raptr serve` (the engine headless), `raptr mcp` (the MCP server for AI tools), and every other command: a client of the owner when one runs, else the engine in-process. |
| `crates/raptr-desktop` | `raptr-desktop` | The Tauri 2 shell: owns a `Core`, the tray / menu-bar icon and the control socket, and serves `rpc` and `subscribe` to the web view ([0007](decisions/0007-stack.md)). Ships as `Raptr.app` / Raptr for Windows and Linux, with `raptr` bundled. |
| `crates/raptr-relay` | `raptr-relay` | Our own game relay for `name.raptr.games` addresses (after 1.0; a placeholder today). Separate from Raptr Cloud by design ([0002](decisions/0002-link-and-tunnel.md)). |

Raptr Cloud (`cloud.raptr.dev`) is a Cloudflare Worker in `web/apps/cloud`: accounts
(email, with GitHub, Google and Discord, and passkeys and authenticator apps as second
factors), teams, pairing, and a per-machine Durable Object relaying end-to-end encrypted
sessions between clients and engines. Its wire contract is [the Link protocol](link-protocol.md).
The UI is the React app in `web/apps/app`; it reaches the engine only through
`@raptr/protocol` (see [The desktop app](#the-desktop-app)).

Everything the app and CLI can do is a call on the core. Keep logic there; the app
only lays things out and reacts to events.

The desktop binary isn't called `raptr`/`Raptr` because it sits in the same folder as
the `raptr` command, and Windows and macOS file names ignore case.

### `crates/raptr-core/src`

| Module | What lives there |
|---|---|
| `server/` | [`Core`], the handle, and everything it does to a server: `create`, `presets` (making one from a preset), `import` (bringing in an existing server), `config`, `files`, `addons`, `lifecycle` (start/stop/kill), `state` (the state machine and events), `install`, `update` (safe updates: check for newer builds, update with automatic rollback), `idle` (stop when nobody is playing), `memory` (the memory guide), `players` and `worlds` (Minecraft); plus `tools` (Java choice, MOTD, version changes, mclo.gs), `doctor`, and `diagnose/` (the crash explainer: rules in `diagnose/rules.rs`, fixes). |
| `runtime/` | What a server runs on: `backend` (Native or Docker), `supervisor` (one running process), `stats` (samples running servers; also keeps the computer awake via `awake` and stops empty servers via `server/idle`), `awake`, `docker/`, `java`, `steam`, `download`, `archive`. |
| `catalog/` | Kinds of server: `recipe`, `eggs`, `library` (also which entries can run on this CPU), `configfile`, `presets` (read from `presets/`), `detect` (what kind of server an imported folder holds), and `providers/` (versions and downloads per game). |
| `storage/` | On disk: `paths`, `store` (each server's `raptr.toml`), `files/` (paths kept inside the server's folder, archives, downloads), `trash`, `backup/`, `activity`, `settings`. |
| `minecraft/` | `ping` and `motd`, `properties`, `modrinth` (add-ons), `modpack` (`.mrpack`), `players` (whitelist, ops, bans, console replies) and `worlds`. |
| `integrations/` | `control/` (the control API: `methods`, `game` for players and worlds, `console` capture, the blocking `client`), `agent_guide` (`AGENTS.md` and `CLAUDE.md` in each server folder), `tools` (finding editors, terminals and AI assistants (Claude Code, Codex, Gemini CLI), opening paths in them, "Ask AI"), `ai_tools` (adding `raptr mcp` to AI tools' configs), `link/` (Raptr Cloud: pairing, `link.toml`, the engine socket, link tokens and E2E), `playit/` (share online), `network` (UPnP), `alerts` (webhooks), `updates` (the servers an app update stopped, started again after; the update itself is Tauri's updater in `raptr-desktop`). |
| `schedules/` | Multi-step schedules (the daily restart and automatic backups are schedules too) and the one scheduler loop (`run.rs`): schedules once a minute, old trash hourly. |
| `crash.rs` | Raptr's own crashes: the panic hook that writes `<data>/crashes/`, and reading the last one back. |
| `fuzzing.rs` | What the fuzz targets in `fuzz/` call (feature `fuzzing`); not an API. |
| `model.rs`, `error.rs` | Shared types (`ServerConfig`, `ServerState`, `Event`, …) and the one `Error` type. |

### `crates/raptr-cli/src`

| Module | What lives there |
|---|---|
| `main.rs` | Argument parsing, the usage text, and which commands go to the owner. |
| `commands/` | One module per group: `serve`, `run`, `remote` (status/start/stop/send/console, and list/create/import, through the owner), `create` (recipes, library, presets, import, modpacks), `game` (players and worlds), `addons`, `schedules`, `share`, `tools`, `egg` (import, export, check), `db` (databases), `blueprint`, `machines` (SSH machines), `proxy` (`raptr proxy` for SSH), `link` (Raptr Cloud), `update` (`raptr update`). |
| `mcp/` | `raptr mcp`: the stdio MCP protocol and launching an owner (`mod.rs`), the tool table and reply summaries (`tools.rs`). |

### The desktop app

The shell, the protocol and the screens are done ([roadmap](ROADMAP.md), phases 3 and
4).

| Where | What lives there |
|---|---|
| `crates/raptr-desktop` | `main.rs` (startup, owning the data folder, quitting, logs), `engine.rs` (the `rpc`, `subscribe` and `unsubscribe` commands, each for a machine: `local` goes to `control::Server::call` and `events`, another to `remote.rs`), `remote.rs` (one connection per other machine: `ssh … raptr proxy`, or a Raptr Cloud session run by `cloud.rs`), `cloud.rs` (Raptr Cloud: the sign-in and device key in `cloud.toml`, its HTTP API, the device-code sign-in, and each Cloud machine's end-to-end encrypted session), `machine_cmds.rs` (connection states, `~/.ssh/config` hosts, a terminal on a machine, saving downloads), `window.rs` (made on demand, destroyed on close), `tray.rs`, `notify.rs`, `tauri.conf.json` and `capabilities/` (what the web view may call). No app logic. |
| `web/apps/app` | The React app: `routes/` (pages; `routes/server/` has a file or folder per server tab: console, files, backups, …), `components/` (shadcn/ui, restyled), `lib/` (the clients, queries, live stores, formatting). The same app is the web and phone app at `cloud.raptr.dev` (`build:web`, below), served by Raptr Cloud's Worker. |
| `web/packages/protocol` | `protocol.json` (every method's JSON Schema, written by the engine's tests) and the TypeScript generated from it (never edited by hand), the typed client, and the transports: `tauri`, `fake` (an in-browser engine, machines and Raptr Cloud for UI work and tests) and `websocket` (`CloudSession`, through Raptr Cloud). `cloud.ts` is the Cloud HTTP API's client and shapes; `link/` is the Link wire's crypto (base64url, Ed25519, the end-to-end encryption), shared with `web/apps/cloud`. |
| `web/packages/tokens` | The design tokens, shared with the site. |

#### Other machines in the app

The app talks to more than one engine: this computer's (the machine `local`) and each
machine added over SSH ([decision 0011](decisions/0011-beta-and-remote-machines.md)).

- **One client, cache and event stream per machine.** `lib/machine.tsx` makes each
  machine's `RaptrClient`, its own TanStack `QueryClient` (so the same server id on two
  machines never shares a cache entry) and its `Live` (the event subscription that patches
  that cache), and `<MachineProvider>` hands them to the screens. Screens use
  `useMachine()`, never a module-level client; outside a provider it's this computer's, so
  with no machines added the app behaves as it always did.
- **Routes.** This computer's servers keep `/servers/$id/…`; another machine's are
  `/m/$machine/servers/$id/…`, rendering the same components inside that machine's
  provider. `lib/link.tsx` wraps the router's `Link`, `Navigate` and `useNavigate` so a
  screen's links stay on its machine.
- **Local-only methods.** The protocol marks methods that need the computer you're at
  (`LOCAL_ONLY`, generated); `useCan()` hides them on other machines, and the files tab and
  New server use the chunked upload and download methods instead of paths.
- **The desktop's connections.** For a machine other than `local`, `remote.rs` opens
  `ssh … raptr proxy` (through `integrations::machines`) the first time it's needed,
  matches replies to requests by JSON-RPC id, sends the engine one subscription that
  covers every subscriber and gives each the events its filter wants, reconnects with a
  growing pause, and closes after five idle minutes with no subscribers. Its state
  (`connecting`, `connected`, `reconnecting`, `offline`, `not_installed`, `not_running`,
  `update_needed`) reaches the window as `machine-state` events. The web view never runs
  `ssh` itself.
- **The fake engine** has two made-up machines (`FakeMachines`: `box` with servers of its
  own, `pi` without Raptr), so dev mode (`?machines`) and e2e cover all of this.

#### Raptr Cloud in the app

Machines can also be reached through Raptr Cloud ([the Link protocol](link-protocol.md)),
from the desktop app and from the web app.

- **Machine ids.** Cloud machines keep Cloud's ids (`mch_…`, with an underscore); SSH
  machines' ids never have one (lowercase letters, digits and dashes), so both share
  `/m/$machine/…` and one `Machines` routes by the id (`lib/raptr.ts`). The list the
  sidebar shows (`lib/machine-list.ts`) is the engine's `machines_list` plus the account's
  `GET /v1/machines`. A machine reachable both ways (its `hello.link_machine_id` names a
  Cloud machine) shows once, by SSH unless set otherwise (`lib/twins.ts`), and this
  computer's own Cloud entry never shows.
- **Who runs the session.** On the desktop, Rust: `cloud.rs` holds the device token and
  the P-256 device key in `<data>/cloud.toml` (0600), so neither enters the web view; the
  window calls the HTTP API through `cloud_request` (JSON) and `cloud_upload` (raw
  bytes: a profile picture), and `rpc`/`subscribe` for a Cloud
  machine go to `remote.rs`'s bookkeeping with `cloud::supervise` running the socket. In
  the web app, the page: `CloudSession` (`@raptr/protocol`) with WebCrypto, the device key
  non-extractable in IndexedDB (`lib/device-key.ts`), and each machine's Ed25519 key pinned
  on first sight. Both renew the link token at 80% of its life, ping, reconnect with a
  jittered backoff, and report the same states as SSH machines.
- **Signing in.** The web app signs in with an emailed link, GitHub, Google, Discord or a
  passkey (`@simplewebauthn/browser`), with Cloud's session cookie; the desktop uses the
  device authorization flow (a code approved in the system browser at `/device`). What
  only a browser on Cloud's origin can do, adding a passkey or connecting a provider (its
  OAuth cookie lives in the browser that starts it), the desktop opens in the web app
  (`/?settings=security`), and its fresh checks take an authenticator or recovery code.
  "Link this computer" calls the engine's `link_start` and claims the code for the
  signed-in account at once.
- **The web app** (`pnpm --filter @raptr/app build:web`, into `dist-web/`): no engine of
  its own (`lib/web-local.ts` answers the few app-level calls from the browser's storage),
  only Cloud machines. Raptr Cloud's Worker serves it (static assets with a single-page
  fallback) from the same origin as the API (`VITE_RAPTR_CLOUD_URL`, default
  `https://cloud.raptr.dev`), so its strict CSP's `connect-src` is `'self'` and that
  origin's WebSocket, as a `<meta>` and in `_headers`; the `/signin`, `/pair?code=`,
  `/device?code=` and `/invite#token=` pages (old `/invite/<token>` links still open); and
  a PWA manifest, icons and a service worker (`src/sw.js`) that precaches the shell (the
  entry script, stylesheet and fonts), so it opens offline, and leaves the API alone. Phones get the
  sidebar as a drawer. `?web` shows it in dev mode against the made-up Cloud
  (`FakeCloud`, whose relay runs the real handshake), as e2e does.

## The core handle, its runtime, and events

`Core::new(paths)` loads recipes and saved servers and starts a small multi-threaded
tokio runtime that the core owns. `Core` is cheap to clone. Its methods are either
plain calls (`servers()`, `start(id)`, `rename(…)`) or return a `'static` future that
runs on the core's runtime and can be awaited from any executor (the CLI uses
`Core::block_on`).

State changes come back as `Event`s on `Core::events()`: `ServersChanged`,
`StateChanged`, `Console`, `Stats`, `Players`, `BusyChanged`, `BackupsChanged`,
`Activity`, … Past 20,000 queued events, console lines and stats are dropped; state
changes never are.

In the desktop app, `subscribe` forwards these events to the web view in batches (at
most ~60 a second); the React app keeps live data (state, stats, console) in small stores
that each widget subscribes to, and writes console lines straight into xterm.js.

Each server has a state machine (`ServerState`: Installing, InstallFailed, Offline,
Starting, Running, Stopping, Crashed) kept in `server/state.rs`; `server/lifecycle.rs` checks
it before doing anything, and `runtime/supervisor.rs` drives one process from spawn to
exit.

## Eggs, recipes and the library

Every kind of server is an egg ([eggs/README.md](../eggs/README.md)). The engine
compiles an egg into **recipes** (`catalog/recipe.rs`), the form it runs: variables, the
start command, when it's ready, how to stop it, config files to write, add-on kinds.
An egg makes up to two: one that runs in a container (from its images and install
script) and one that runs on this computer (from its `native:` block, whose `provider`
in `catalog/providers/` lists versions and resolves downloads: PaperMC, Mojang, Fabric,
Forge, SteamCMD, …). Presets (`presets/*.yaml`, `catalog/presets.rs`) name an egg, run
on this computer, and add settings, `server.properties` lines, add-ons and a backup
schedule.

- **Eggs** (`catalog/egg/`): Raptr's egg format (`mod.rs`, `RPTR_v2`: Pterodactyl's
  `PTDL_v2` as YAML, with the install script in `install.sh` and Raptr's features in a
  `raptr:` block), Pterodactyl and Pelican import and `PTDL_v2` export (`ptdl.rs`), and
  `compile.rs`, which turns an egg into a recipe. Eggs always run in Docker, with the egg's
  own images and install script, the way Pterodactyl's Wings runs them. Imported eggs live
  in `<data>/eggs/<id>/`.
- **The library** (`catalog/library.rs`) is the eggs in `eggs/`, packed into the binary
  by `crates/raptr-core/build.rs`, one entry each. An entry says whether it runs on this
  computer (`native`), in a container (`container`), or both; "Run in" picks
  (`Core::library_backend`: on this computer when it can, unless "Prefer containers" is
  on). The images they run in are built from `yolks/` (`raptr-yolks`,
  `raptr-installers`, `raptr-steamcmd`).

## Native and Docker backends

A server runs on one backend (`model::BackendKind`, chosen when it's made; the default
is the recipe's first). **Native** (`runtime/backend.rs`) runs a normal child process
in its own process group (a job object on Windows), so stopping and killing reach
everything it started. **Docker** (`runtime/docker/`) talks to any Docker-API engine
(Docker Desktop, Docker Engine, OrbStack, Colima, Rancher Desktop, Podman; found and
picked in `docker/engine.rs`) and runs hardened containers. The supervisor
sees the same calls for both.

## The control API, `raptr serve` and MCP

Exactly one process owns a data folder's servers: the desktop app, or `raptr serve`
on a machine without a window ([decision 0001](decisions/0001-control-protocol.md)).
`integrations/control/` serves JSON-RPC 2.0, one object per line, on `<data>/control.sock`
(owner-only) or, on Windows, a loopback port with a token in `<data>/control.json`.
Destructive methods need `"confirm": true`. Winning that endpoint (`control::Server::start`),
with an exclusive lock on `<data>/owner.lock`, is what makes a process the owner: only
then does it start the owner's background jobs (`Core::start_owner_jobs`: schedules and
trash emptying, blueprint watching, database hosts' launch check and daily dumps, the
playit.gg agent, clearing `tmp/`), so a CLI command that makes its own `Core` never
touches the owner's. The `hello` reply says `"window": true` for the app.

- `raptr serve` (`crates/raptr-cli/src/commands/serve.rs`) makes a `Core`, wins the
  endpoint (or refuses: the app or another `serve` has it), starts the servers set to
  start with Raptr, and runs until Ctrl-C or SIGTERM, then stops them so they save.
  Schedules, alerts and playit.gg run inside the core, so they work the same headless.
- `raptr mcp` (`crates/raptr-cli/src/mcp/`) is a stdio MCP server for Claude Code, Codex, Gemini CLI and
  other AI tools. It owns nothing: each tool is a control call. When nothing listens, it
  starts the desktop app with `--background` if it's installed (next to `raptr`, or in
  the usual install folders), else `raptr serve`, detached, and waits for it.
- The other commands send `status`, `start`, `stop`, `send`, `console`… to the owner
  with `control::Client`; `list` and `create` go through the owner when one runs; the
  rest (`run`, `versions`, `addons`, …) start a `Core` of their own.
- **Other machines** (decision 0011, step 1). `raptr proxy` joins stdin and stdout to
  the machine's endpoint byte for byte (on Windows it says the token `hello` itself), so
  `ssh box raptr proxy` is a full connection. `integrations/machines.rs` keeps the list
  (`<data>/machines.toml`, 0600) and the transport: the system `ssh` (BatchMode, keys
  and agent only, a new host key accepted once) as an async line stream for the desktop
  app, `BlockingProxy` for `control::Client::connect_ssh` (the CLI's `--machine`,
  `raptr mcp --machine`), `run` for installing, starting or updating Raptr there, and
  `classify`, which turns ssh's stderr and exit code into plain-language errors.
  Files reach a machine with the chunked methods (`file_upload_*`, `file_download`,
  `staging_upload_begin` for an archive to import; `storage/files/upload.rs`).
  `protocol::compatible` is the version rule (same major, one minor apart), mirrored in
  `@raptr/protocol` and tested against the same examples.
- **Who may call what.** Every method in `protocol::METHODS` names a `Permission`
  (decision 0005's, plus `admin`) and says whether it's `local_only` (it needs the
  computer you sit at). Each connection has a `control::Caller`; `authorize` checks it
  before dispatch. The `Owner` (the socket, an SSH proxy, the app's window) may do
  everything; a `Link` caller (Raptr Cloud) holds its link token's `perms` and is
  refused every `local_only` method. `Caller::may_see` filters each subscriber's events.
- **Raptr Cloud** (decision 0011, step 2; [the Link protocol](link-protocol.md)).
  `integrations/link/` pairs (`link_start`: a code from Cloud, then a signed poll) and
  saves `<data>/link.toml` (0600: the machine's Ed25519 key, the pinned Cloud key).
  While linked, the owner (`control::Server::start` calls `Link::refresh`) keeps one
  outbound WebSocket (`client.rs`: tokio-tungstenite with rustls and ring, signed auth,
  ping, jittered backoff). Each relayed session is checked (`token.rs`), handshaken and
  sealed (`e2e.rs`: P-256, HKDF-SHA256, AES-256-GCM), and runs as a
  `control::RemoteSession`: the same request handling and subscriptions as a socket
  connection, with a `Caller::Link` and `Actor::Cloud` for the activity log. The socket
  loop owns all session state; each session has a worker (its requests, in order) and a
  pump (sealing its output into a bounded queue).
- Settings → AI tools registers `"<the raptr next to the app>" mcp` under the name
  `raptr` (`integrations/ai_tools.rs`). From an AppImage that's a copy in the data
  folder's `bin/` (the mount goes away); a Mac app not yet in Applications is asked to
  move first.

## The data folder

`storage::paths::Paths`. By default `~/Library/Application Support/Raptr` (macOS),
`%LOCALAPPDATA%\Xena Studios\Raptr` (Windows; `%LOCALAPPDATA%\Raptr` is the app's
install folder, which data never shares) or `$XDG_DATA_HOME/raptr`, usually `~/.local/share/raptr`
(Linux); `RAPTR_HOME` overrides it everywhere. The engine, the `raptr` command, the
desktop app and `install.sh`'s service all use `Paths::default_location`, so they agree.
A folder in a pre-0.1 default place (`dev.raptr.Raptr`, Roaming `raptr\Raptr\data`) is
moved to the new one at startup when the new one isn't there yet; its database
containers keep their names (`docker_scope` in `version.toml`).

The folder is made 0700 (Unix) before anything writes in it, logs included, and one
that's open to other users is closed again at each start.

```
version.toml           the folder's format (`format = 1`): see "Versions and migrations"
storage.toml           where servers are kept when it isn't here (Settings → Storage), and
                       the journal of a move under way
owner.lock             held by the process that owns the folder (the app or `raptr serve`)
control.sock | control.json   the control endpoint (and its token on Windows)
settings.toml          app settings (0600: it can hold a webhook address)
machines.toml          machines reached over SSH (0600)
link.toml              this machine's link to Raptr Cloud: its key and the pinned Cloud key (0600)
github.json            this machine's GitHub sign-in: its token, for private repos (0600)
cloud.toml             the desktop app's Raptr Cloud sign-in: device token, device key, pinned
                       machine keys (0600)
backup-destinations.json   where backups are copied, with S3 keys and encryption keys (0600);
                       the previous copy is kept as .bak
records/<id>.toml      what runs on this computer for each server (backend, egg, Java flags),
                       outside the server's folder so the server can't change it
configs/               old: servers' settings from one development build, moved back on load
activity/<id>.jsonl    the activity log
databases/             state.json (hosts, databases, links; earlier copies as
                       state.json.<time>.bak), secrets.json + secrets.key (sealed
                       passwords, 0600), tls/<host>-ca.pem
blueprints/<id>/       a linked server's state.json (what Raptr put in it), secrets.json
                       (0600), releases.json and undo/ copies
repos/                 git repos fetched for blueprints, and their snapshots
eggs/                  imported eggs (a folder each) and the library entries servers use
runtimes/java/<major>  runtimes/steamcmd
cache/                 icons/, heads/, players.json, resume.json, blueprint/ (plugins by hash)
playit/                the playit.gg agent, its state and its secret
bin/                   a copy of `raptr` for AI tools when the app runs from an AppImage
logs/                  the app's daily logs (7 kept)
crashes/               Raptr's own crash reports

These live beside the servers: here, or in the folder picked in Settings → Storage:
servers/<id>/          the server's own files, CLAUDE.md and AGENTS.md, and raptr.toml: its
                       settings (read-only in its container; Raptr's file tools won't change it)
backups/<id>/          chunks/, objects/ and snapshots/ (one manifest each), remote/;
                       backups/_db-<host>/ for database hosts' dumps
trash/<id>/            deleted files, kept 7 days
tmp/                   downloads, unpacked imports and uploads in progress (emptied at start)
raptr-storage.toml     (in a picked folder only) marks it as Raptr's
```

**Storage elsewhere** (`storage::location`). Servers, their backups, the trash and
`tmp/` can live in a folder the person picks; settings, keys, secrets and logs never
leave the data folder. A move refuses a folder that isn't empty, is inside the data
folder (or holds it), is synced by iCloud Drive, OneDrive, Dropbox or Google Drive, or
is too small. It marks every server busy, stops the running ones, holds the database
hosts' locks, copies everything (each file read back and checked against its SHA-256),
switches `storage.toml`, removes the old copy and starts the servers again.
`storage.toml` is the journal: a move cut short is undone at the next start (the old
copy was never touched), and an old copy left after the switch is removed then. A
picked folder that isn't there (a drive not connected) stops Raptr from opening with a
clear message, rather than showing no servers.

### Versions and migrations

`storage::version`: `version.toml` holds one `format` number for the whole folder.

- A build opens a folder of its own format or older. A newer one is refused, in the app
  (a dialog) and the `raptr` command, with nothing changed (`raptr update` still runs).
- Older folders are brought up to date by ordered steps (`version::STEPS`) before
  anything is loaded, each safe to repeat, with the marker written after each step, and
  only while no other Raptr has the folder open. The first run writes the marker.
- **The rule:** a change an older build would get wrong bumps `FORMAT` and adds a step.
  That's renaming, removing or changing the meaning of anything stored, or adding a field
  to a file an older build rewrites unless that file keeps unknown fields. The files
  rewritten wholesale keep what they don't know (`#[serde(flatten)] extra`):
  `settings.toml`, each `raptr.toml`, `databases/state.json`, `backup-destinations.json`
  (and each destination in it). Adding a top-level field there needs no bump; adding one
  inside a nested record (a database host, a schedule) does.
- **Fail closed.** Only a missing file means "empty". A file that can't be read is an
  error and is never saved over: `backup-destinations.json` (changes fail),
  `databases/state.json` (databases stay off, saying why), blueprint state and secrets,
  `link.toml`, `machines.toml`, `storage.toml`, `version.toml`. `settings.toml` is the one
  exception: a damaged one is kept as `settings.toml.bak` and defaults are used.
- `crates/raptr-core/tests/fixtures/data-0.1/` is the 0.1 folder, with fake secrets.
  Every later build must open it, save its files back unchanged and migrate it
  (`storage/fixture_tests.rs`). Never edit it to make a test pass: a new format gets a
  fixture of its own.

## Where to add things

- **A server type.** An egg in `eggs/<category>/<name>/` (see
  [eggs/README.md](../eggs/README.md)). To make it run without a container too, give it
  a `native:` block; if that needs version lists or downloads, add a provider (below).
- **A provider.** A module in `catalog/providers/` with `versions` and `resolve`
  functions, a `ProviderKind` variant in `catalog/recipe.rs`, and match arms in
  `catalog/providers/mod.rs`.
- **A server tab.** A file (or folder) in `web/apps/app/src/routes/server/` and an entry
  in `routes/server/tabs.tsx`. It reads and writes through `@raptr/protocol`; if it needs something
  the protocol lacks, add a method first (below), then use it.
- **A protocol method** (for the app, the CLI and MCP). Its parameter and result types in
  `crates/raptr-core/src/protocol/types.rs` (field docs are what AI tools read), an entry
  in `protocol::METHODS` (its description, read-only or destructive, the permission it
  needs, and `local_only` if it needs this computer), and its handler in
  `integrations/control/methods.rs` (or `eggs.rs`, `game.rs`). `raptr mcp` offers it as a
  tool by itself; add a line to `summarize` in `crates/raptr-cli/src/mcp/tools.rs` if the
  reply needs one. Then `RAPTR_WRITE_PROTOCOL=1 cargo test -p raptr-core protocol`
  refreshes `web/packages/protocol/src/protocol.json`, which the TypeScript client is
  generated from.
- **A core feature.** Put the logic in the module that owns the data, and the public
  call on `Core` in the matching `server/*.rs` file.

[`Core`]: ../crates/raptr-core/src/server/mod.rs
