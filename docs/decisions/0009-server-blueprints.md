# 0009: Server blueprints (servers from Git)

Status: accepted (2026-12-11); built in #67–#75 (stages 1 to 3). Trust, and what's not
built yet, corrected after the December 2026 audit (marked below).

## Context

Our own servers already live in Git, each repo its own way:

| | MostWanted, Airfields | AnchoredSMP, EffectDupe |
| --- | --- | --- |
| Servers per repo | a game server and an API | a network: proxy, survival, event, limbo, backend |
| Configs | whole files in `server/files/`, copied over | overlays holding only the keys we set, merged in; two can land on one file |
| Plugins | `manifest.json`, each pinned with its sha512 | a name and a source (Modrinth, Hangar, GeyserMC); CI locks "the newest the boot tests ran" |
| Our own jars | a GitHub release (`server`) | an Actions artifact |
| Eggs | Pterodactyl JSON in the repo | built by `build.py` into `deploy/eggs/built/`, two of them for our own software |
| Secrets | `.tmpl` files with `${NAME}`, filled in by `start.sh` | hidden egg variables |
| One-off setup | `setup/luckperms.txt`, pasted into the console | in code |
| Applied by | `install.sh` + `start.sh` (a Reinstall) | `scripts/provision.py` |
| Checked by | `test.sh` boots a copy | `expect_log` / `health` after each restart |

Each repo re-invents the same five jobs: put files in, put pinned jars in, fill in
secrets, apply it safely, and check it started. Raptr should do them, one way, so that
a repo of configs is all a server needs, from a single Paper server to a network.

## Decision

A **blueprint** is a server, or several, described in Git. It's one file in the repo,
`raptr-blueprint.toml`, and its lock, `raptr-blueprint.lock`. In the app it's called a
blueprint: "Link a blueprint", "New server from a blueprint". Basic users never need to
know it's Git or TOML. Advanced users get the file, the CLI and CI.

### Principles

1. **Declarative, never scripts.** Raptr never runs a repo's scripts: no install
   scripts, no Git hooks, no build commands, nothing a folder's `.git/config` names.
   Everything those scripts did is something you declare, so it can be previewed,
   checked and rolled back. But a blueprint's jars and plugins are code that runs
   wherever its servers run, so declaring isn't enough to make anyone's repo safe: see
   [Trust](#trust).
2. **The lock decides what's installed.** Every jar Raptr installs (the server software
   and each plugin) is an exact file with a checksum in the lock. The blueprint says what
   you want; the lock says exactly what you get, like `Cargo.lock`.
3. **Raptr owns only what it put there.** It keeps a list of what it placed. What leaves
   the blueprint leaves the server. Worlds, plugin data, logs and anything else are
   never touched.
4. **Nothing changes before everything is ready.** Every download is fetched and checked
   first. Then it's applied, checked against the server's log, and rolled back by itself
   if the server doesn't start.
5. **Small to begin, as big as you need.** A repo with no blueprint file works: the
   folder you pick is copied over the server. Each feature below is optional, and adding
   one never changes the others.

### The file

`raptr-blueprint.toml` lives anywhere in the repo: Raptr looks at the root, `server/` and
`deploy/`, or you point it at a path. A JSON Schema (`raptr-blueprint.schema.json`,
generated from the Rust types like the egg schema) gives editors autocomplete and
errors.

```toml
format = 1
name = "AnchoredSMP"                  # shown in Raptr; servers are grouped under it

[servers.survival]
egg = "minecraft/folia"               # from the library, or { path = "…" } in the repo
version = "26.3"
memory = 24576                        # MiB
java = { heap = "80%", flags = "-XX:+UseZGC -XX:+ZGenerational" }
layers = ["backend", "survival"]
plugins = ["viaversion", "viabackwards", "packetevents", "floodgate", "chunky", "anchored-survival"]
variables = { ANCHOREDSMP_NETWORK_NAME = "survival" }
secrets = ["DB_PASSWORD", "FORWARDING_SECRET"]
check = ["Done (", "as survival on Folia"]
```

Everything a server can have:

| Key | What it does |
| --- | --- |
| `egg` | The server type. A library id (`"minecraft/paper"`), or `{ path = "deploy/eggs/built/egg-x.json" }` for an egg in the repo (see [Eggs in the repo](#eggs-in-the-repo)). |
| `version` | The game version, as the egg's provider names it. Its build is pinned in the lock. |
| `memory`, `java` | Memory in MiB; for Java eggs, the heap as a share of it and extra JVM flags. Most custom eggs only existed to set these. |
| `layers` | Named groups of files, applied in order (below). |
| `files` | Files for this server only, the same shapes as a layer. |
| `plugins` | Named plugins, defined once (below). |
| `variables` | The egg's variables that aren't secret. |
| `secrets` | Names of values that never go in Git (below). |
| `check` | Log lines that mean "it started fine". Without it, the egg's own "done" line counts. |
| `once` | Console commands run once in the server's life, from a file: `once = "server/setup/luckperms.txt"`. |
| `schedules`, `backups` | Raptr's own schedules and backup settings, in the same shape as the app saves them. |
| `after` | Servers to start first, and stop after: `after = ["backend"]`. |
| `port` | The port it wants. When it's taken on this computer, Raptr picks one and fills it in wherever it's used (below). |
| `databases` | Databases it uses, by label, from `[databases]`: made once for the blueprint and shared (decision 0010). |

### Profiles: what differs on some machines

Added 2026-12-22. A blueprint has one `memory`, one heap and one set of JVM flags for
each server, and the same blueprint runs on more than one machine: a laptop with a
quarter of production's memory, a test network that mustn't carry production's flags (a
proxy's `-Dmojang.sessionserver=…` for a listing service, say). A profile is those
differences, named, in the file:

```toml
[servers.survival]
memory = 12800
java = { heap = "10240" }

[profiles.local.servers.survival]
memory = 4096
java = { heap = "3072" }

[profiles.local.servers.proxy]
java = { flags = "" }                 # none of production's flags
```

- **What a profile may change:** `memory`, `java` (`heap` and `flags`, each by itself;
  `flags = ""` takes the server's away), `variables` (set over the server's) and `port`.
  Nothing else: files, plugins, the egg and its version are what make it the same
  server everywhere, and a profile that could swap them would be a second blueprint.
- **A link names at most one profile**, picked when a server is linked or a blueprint's
  servers are made, and changeable later. No profile is the blueprint as written, so a
  blueprint's own values should be production's, and profiles the exceptions.
- **It's applied when the blueprint is read**, before anything else looks at it. The
  preview, the sync, `${MEMORY}` in templates and a new server's first settings all see
  one server, already as this machine gets it. Changing a link's profile shows up in the
  next preview as settings changes like any other.
- **A link whose profile the blueprint no longer has doesn't sync**: it says which
  profiles there are. Falling back to the blueprint as written would silently give a
  laptop production's memory.
- **In Git, not on the machine.** The other way was overrides kept with each link. They
  need no format change, but nothing would review or test them, and "why does it run
  with 4 GB here?" would have no answer in the repo. `raptr blueprint test --profile
  local` boots what a machine with that profile runs.

### Files: copy, merge, seed

Files come in layers. A layer is a list, defined once and used by name, so servers that
share configs don't repeat them:

```toml
[layers.backend]
merge = [
  { file = "deploy/config/backend/spigot.yml", into = "spigot.yml" },
  { file = "deploy/config/backend/paper-global.yml", into = "config/paper-global.yml" },
  { file = "deploy/config/backend/eula.properties", into = "eula.txt", create = true },
]

[layers.survival]
merge = [
  { file = "deploy/config/survival/server.properties", into = "server.properties" },
  { file = "deploy/config/survival/folia-global.yml", into = "config/paper-global.yml" },
]
seed = [{ file = "maps/spawn.schem", into = "plugins/FastAsyncWorldEdit/schematics/spawn.schem" }]
```

Three ways to put a file in:

- **`copy`**: whole files, or a whole folder, copied over the server's. Replaces what's
  there. `copy = "server/files"` is MostWanted's and Airfields' `install.sh`.
- **`merge`**: sets only the keys in the overlay and keeps the rest of the server's file,
  comments included. Properties, YAML, JSON, TOML and INI. With `create = true` a missing
  file is made. Several overlays can merge into one file, in order. This is the one to
  prefer: when a plugin update adds settings, the server's file gets them and the overlay
  doesn't go stale.
- **`seed`**: written only when it's missing, then never touched again. For files the
  game changes itself: a map, a first `whitelist.json`, a starting config.

A file ending in `.tmpl` is filled in before every start, and the filled copy only exists
in the server's folder (below). `remove = ["plugins/OldThing.jar"]` removes files the
blueprint doesn't own, once, for moving a hand-made server over.

**From whole files to overlays.** "Make overlays from this server" compares each config
with what a fresh install of the same version writes, and saves only the keys you
changed, comments kept. That's how `server/files/` turns into overlays without doing it
by hand (and it's how [Save as blueprint](#making-a-blueprint-from-a-server) writes
configs).

### Plugins (and any other jar)

Defined once, used by name, from one of five sources:

```toml
[plugins.viaversion]
hangar = "ViaVersion"                  # newest release; or version = "5.12.2"

[plugins.packetevents]
modrinth = "packetevents"

[plugins.geyser]
geysermc = "geyser"

[plugins.oldthing]
path = "server/jars/OldThing.jar"      # a jar committed to the repo

[plugins.anchored-survival]
github = "xena-studios/anchoredsmp"
artifact = "plugins"                   # an Actions artifact from the commit, or
inside = "AnchoredSurvival.jar"        #   release = "server" and asset = "…" for a release
replaces = ["AnchoredSMP-*.jar"]       # older names it cleans up
dev = "gamemodes/survival/build/libs/AnchoredSurvival.jar"   # what your own build makes (dev mode)

[plugins.anchored-backend]
github = "xena-studios/anchoredsmp"
artifact = "plugins"
inside = "AnchoredBackend.jar"
dir = "."                              # the server's folder, not plugins/: it's the server itself
```

`url = "…"` with `sha512 = "…"` is the fifth source. A release or artifact that's an
archive (an Actions artifact always is; a release asset may be a `.zip` or `.tar.gz`)
names the jar in it with `inside`. `file` renames it on the server; otherwise it keeps
its own name. A plugin names the loader it wants only when
it isn't the server's.

**The lock.** `raptr-blueprint.lock` holds, for each server, its software build and every
plugin's file name, URL and sha512. Raptr installs exactly that. It's made two ways:

- **In the app:** "Update plugins" finds the newest of each (or the pinned version),
  shows what changes, and writes the lock, which you commit.
- **In CI:** `raptr blueprint lock --update`, then `raptr blueprint test`. A scheduled
  workflow that opens a pull request with the changes replaces Renovate for plugins.
  AnchoredSMP's "tested-latest" is exactly this.

A plugin from `github` changes with every commit, so it's looked up when Raptr syncs that
commit: a release by its tag, or an Actions artifact from a push run for the synced
commit (or, built in another repo, the newest push run on that repo's default branch;
never a pull request's run, which anyone with a fork can make). Its file's hash is kept
with the release, not in the lock, and rolling back to that release installs exactly
that file again. The GitHub sign-in only ever goes to GitHub's API for the repo the
blueprint names; a lock pin with no checksum, or an address that isn't `https://`, is
refused.

### Eggs in the repo

`egg = { path = "…" }` takes a Pterodactyl JSON egg or a Raptr `egg.yaml` folder from the
repo. Raptr imports it as that repo's egg, separate from the user's own eggs, and records
its hash in the lock.

- A sync that changes it says how: "the start command changed", "the install script
  changed". A changed install script offers a reinstall; a changed start command needs a
  confirm.
- **It always runs in Docker.** Its `native:` block (running directly on the computer) is
  ignored unless the repo is trusted (below).
- Most custom eggs aren't needed: `memory` and `java` set the heap and flags on a library
  egg. Only software of your own, like AnchoredLimbo and AnchoredBackend, needs an egg,
  and usually one that just runs a jar the blueprint puts in.

### Secrets and values

```toml
[secrets]
DB_PASSWORD = { ask = "The PostgreSQL password" }
TEBEX_SECRET = { ask = "Tebex's secret key", optional = true }
FORWARDING_SECRET = { generate = true }   # made once; the same on every server that names it
```

- **`ask`**: asked for once when the blueprint is linked, kept in Raptr's data folder
  (readable only by the user), never in Git and never in exports. One that's
  `optional` and left unset is empty.
- **`generate`**: Raptr makes a random value once. Every server in the blueprint that
  names it gets the same one: Velocity's forwarding secret, a shared API key.
- They reach the server as the egg's variables of the same name and in `.tmpl` files as
  `${NAME}`. `${NAME:-default}` gives a default. There's no other templating: no
  conditionals, no loops, and no escaping: a value goes in as it is, so quote it in
  the file as its format needs (a password with a `"` in a JSON file needs care). A
  file filled in with a secret is never saved back into a blueprint.
- A template sees only what the blueprint declares for its server: its `variables`,
  its `secrets`, its `databases`, and the built-ins below. The server's other settings
  and other databases stay out of reach.
- **Built in:** `${SERVER_NAME}`, `${MEMORY}`, `${PORT}`, and each other server's
  `${servers.<name>.port}` and `${servers.<name>.address}`.

### Networks

A blueprint with several servers is a network, and Raptr treats it as one:

- **One group.** Its servers are grouped under the blueprint's name in the sidebar, with
  "Start all" and "Stop all", in `after` order (backend, then limbo and the game servers,
  then the proxy; stopping is the reverse).
- **Wired up for you.** Servers find each other through `${servers.<name>.port}`, so a
  proxy's `velocity.toml.tmpl` lists its backends without hard-coded ports. Each
  server's port is filled in even when Raptr had to move it.
- **Shared secrets** with `generate`, above.
- **Restarts one at a time.** "Start all", "Restart all" and a sync that needs restarts
  go server by server, each waiting for its `check` before the next. Players on a game
  server are sent to `limbo` first (the proxy's `send` command, when both run here),
  when the blueprint names one: `[network] proxy = "proxy", fallback = "limbo"`.

### Linking, syncing and releases

**Linking** picks a repo (GitHub, any Git URL, or a folder on this computer), a branch or
tag, and the blueprint's servers to make, or an existing server to follow one of them.
Before anything is linked, Raptr shows what the blueprint brings: "4 servers, 11 plugins,
Folia 26.3, 2 eggs from the repo".

**Syncing**, every time:

1. **Fetch** the commit; read the blueprint and the lock.
2. **Stage**: download every jar and check its hash. One failure, and nothing changes.
3. **Preview** what changes: files, plugin versions, the egg, settings. Files changed
   on the server since the last sync are marked, and you choose: keep the server's, or
   take the blueprint's. Nothing is overwritten silently.
4. **Apply**: copy what's about to be replaced, then write. If the server is running:
   "at the next restart", or "restart now" (warning players and waiting until it's
   empty, as schedules do).
5. **Check**: watch the log for `check`. If it doesn't start, everything is put back
   by itself and the sync is marked failed. A sync that fails while it's being written
   is put back too. A server synced while stopped is checked at its next start: a
   failed check is said and logged and marks the release failed, but isn't undone by
   itself (roll back from the history).

**What it syncs** is the commit the preview showed. A sync that waits for the next start
keeps that commit and the files ticked to replace; a refill (a new secret, a database's
port) uses the commit last synced. Only a trusted blueprint's opt-ins take the newest.
The blueprint's `port` applies when it's free, and its `version` only upwards, after a
backup.

**When it syncs**, each opt-in: by hand, before every start, as a "Sync" schedule step,
or when new commits are found (Raptr looks every few minutes; a desktop app can't take
webhooks). Syncing new commits at the next start, and dev mode, skip the preview, so
they're for trusted blueprints only. The preview lists the `once` commands a sync
will run.

**Releases.** Each sync is a release: the commit, the lock, what changed and whether it
started. The server's page shows "main · a1b2c3d · 2 behind".

- **Follow or pin.** A dev server follows `main`; a production server is pinned to a
  tag or commit.
- **Promote.** On a pinned server, "Promote" moves it to exactly what another server
  (dev) runs and passed its check.
- **Roll back** to any earlier release in one click.

### Dev mode

A server can follow a folder on this computer, your checkout, instead of a remote. Then:

- Configs and overlays come from your working copy, uncommitted changes included.
- Each plugin's `dev` path is watched. When your build (Gradle, IntelliJ) finishes, Raptr
  copies the new jar in and restarts the server, or waits until it's empty.

You build with your own tools; Raptr picks up the result. Production servers only ever
take CI's builds through the lock.

### Making a blueprint from a server

Most people won't start with a repo: they'll have a server they've set up by hand. **Save
as blueprint** (on the server's page, or on a group of servers) writes the blueprint for
them, and is the easiest way in.

1. **What it runs.** The egg, version, memory, Java flags, the egg's variables, and
   Raptr's own schedules and backup settings.
2. **Its plugins (and mods).** Each jar is looked up by its hash on Modrinth (Raptr does
   this already for the Add-ons tab; Hangar isn't looked at yet). Found: a named plugin
   pinned to that exact version, and its line in the lock. Not found: left out, and
   listed for you to add: commit the jar to the repo (`path`) or give a URL.
3. **Its configs, as overlays.** Raptr makes a throwaway copy of the same egg and version,
   starts it once to get the default files, and keeps only the keys that differ, with
   their comments. Files with no defaults to compare to (your own plugin's config) are
   kept whole. "Whole files instead" is one switch away, for people who'd rather.
4. **Secrets taken out.** Values that look secret are never written: the egg's hidden
   variables, and config keys like `password`, `token`, `secret`, `key` or database
   URLs with a password in them. Each becomes a `${NAME}` in a `.tmpl` file and a
   `[secrets]` entry. JSON and XML are read whole, whatever their layout; a JSON or
   XML file it can't read is left out rather than kept with a secret in it. The result
   lists every secret it found, so nothing secret reaches Git by accident.
5. **Left out by default:** worlds, logs, caches, libraries, plugin data (databases,
   `userdata/`, `playerdata/`), and anything bigger than 1 MB. The preview is a tree of
   what's in and what's out, and you can tick or untick anything.
6. **Where it goes:** a folder on this computer, and the server is then linked to it
   (trusted: it's your own), so the next change can come from the blueprint. (Not built
   yet: a **new private GitHub repo** that Raptr creates, commits and pushes.)

**Several servers at once** make one blueprint with a server each. Raptr also spots what a
network has in common:
- overlays that are the same on several servers become a shared layer
- a value that's the same secret on several servers, like a forwarding secret, becomes
  one `generate`d secret
- another server's port written into a config (a proxy's backends) becomes
  `${servers.<name>.port}`
- the order to start them in, from what points at what

**Saving later changes** (not built yet). For a server linked to a folder on this
computer (dev mode, or a blueprint you saved there), **Save changes to blueprint** would
write what's changed on the server since the last sync back into that folder, as the
same overlays. You'd review and commit them with your own Git tools. Raptr never commits
or pushes for you.

`raptr blueprint init <server…> [--into <folder>] [--whole-files]` does the same from the
command line.

### Trust

Plugins, eggs and configs from a repo are code. Basic users shouldn't be forced into
containers for their own blueprints, and nobody should run a stranger's plugins as
themselves without saying so. So each link has a **trusted** setting, off by default:

- **New servers from a blueprint** first show what it brings (its plugins, eggs from the
  repo, `once` commands) and say plainly that its jars and plugins are code. Untrusted,
  its servers run in containers (an egg's `native:` block is ignored). With no container
  engine running, nothing is made until you tick "I trust this blueprint"; then they run
  on this computer.
- **Linking** a server shows the preview first. A server that runs on this computer only
  syncs from a blueprint you trust; the preview says so, and why.
- Trusted, a blueprint can also sync new commits at the next start or before every start,
  and use dev mode.
  Untrusted, every change goes through the preview.
- Your own are easy to trust: the checkbox starts ticked for a folder on this computer,
  and Save as blueprint links the server trusted. Trust someone else's only when you'd
  run their plugins anyway. An AI tool can't trust a blueprint without asking you.

Git runs as the machine's `git`, with hooks turned off and a time limit. Each machine has
one GitHub sign-in (`github_connect`, `raptr github login`): a pasted token kept in
`<data>/github.json` (0600), used for Git, releases and Actions artifacts. Git gets it from
a credential helper that answers for `https://github.com` only and reads it from the
environment, so it's never on a command line, in an address or in `raptr.toml`. Without
one, or when it isn't enough, the machine's own Git sign-ins and SSH keys are tried, and
`gh`'s sign-in is used when it's there. An address with a password in it is refused.

A machine's sign-in reads more than a teammate may, so through Raptr Cloud, without
machine-wide `admin`, a repo has to be one anyone can read, or one a server they see
already follows. And an untrusted blueprint can't take a plugin from another owner's
private repo.

### The command line and CI

The same code, without the app:

- `raptr blueprint check`: reads and validates the blueprint and lock; plain-words errors
  with line numbers. Fast, no network.
- `raptr blueprint lock [--update]`: resolves plugins and writes the lock.
- `raptr blueprint test [server]`: makes a throwaway copy, boots it and waits for `check`.
  Replaces each repo's `test.sh` and boot tests.
- `raptr blueprint apply <server> <folder>`: applies to a folder outside Raptr, for a
  panel install or a test machine. Replaces `install.sh`.
- `raptr blueprint init <server…>`: writes a blueprint from existing servers (see
  [Making a blueprint from a server](#making-a-blueprint-from-a-server)).
- `raptr blueprint link | sync | status | promote | rollback`: what the app does.

A GitHub Action, `xena-studios/raptr-blueprint`, sets up `raptr` and runs `check`, `test`
and `lock`. The MCP tools match the CLI; syncing, promoting and linking ask the user
first when an AI tool starts them.

### What it isn't

Left out on purpose; each can come later if someone needs it:

- **Committing server changes for you.** Committing and pushing stays with your own Git
  tools.
- **Building in Raptr.** CI builds, and dev mode picks up your local builds.
- **Panels and remote machines** (panel uuids, nodes, allocations, A/B proxies). That's
  `provision.py`'s job until Raptr's remote servers.
- **Several copies of one blueprint server** (proxy a and b). The blueprint names
  servers; running two of one is the next step after networks.

## Examples

### MostWanted: one server, whole files, pinned plugins

`server/raptr-blueprint.toml`:

```toml
format = 1
name = "MostWanted"

[servers.game]
egg = "minecraft/leaf"
version = "26.3"
memory = 5632
java = { heap = "4096" }
files = { copy = "server/files" }
plugins = ["luckperms", "viaversion", "grimac", "libertybans", "xutilities", "zchat", "fancynpcs", "fancyholograms", "fastasyncworldedit", "mostwanted"]
secrets = ["DB_PASSWORD", "TEBEX_SECRET"]
once = "server/setup/luckperms.txt"
check = ["Done (", "MostWanted enabled"]

[plugins.luckperms]
modrinth = "luckperms"
version = "v5.5.71-bukkit"

[plugins.mostwanted]
github = "xena-studios/mostwanted"
release = "server"
asset = "mostwanted-server.tar.gz"
inside = "core.jar"
file = "MostWanted.jar"
replaces = ["core-*.jar"]

[secrets]
DB_PASSWORD = { ask = "The PostgreSQL password" }
TEBEX_SECRET = { ask = "Tebex's secret key", optional = true }
```

`manifest.json` becomes the lock (the same files and sha512s). `install.sh` and `start.sh`
are no longer needed for Raptr. The `.tmpl` files stay as they are.

### AnchoredSMP: a network

`deploy/raptr-blueprint.toml`, shortened (the layers and plugins are as above):

```toml
format = 1
name = "AnchoredSMP"

[network]
proxy = "proxy"
fallback = "limbo"

[servers.proxy]
egg = "minecraft/velocity"
memory = 2048
port = 25565
layers = ["proxy"]
plugins = ["anchored-network", "geyser", "floodgate"]
secrets = ["FORWARDING_SECRET", "DB_PASSWORD"]
after = ["survival", "event", "limbo"]

[servers.survival]
egg = "minecraft/folia"
version = "26.3"
memory = 24576
java = { heap = "80%" }
layers = ["backend", "survival"]
plugins = ["viaversion", "viabackwards", "packetevents", "floodgate", "chunky", "anchored-survival"]
secrets = ["FORWARDING_SECRET", "DB_PASSWORD"]
after = ["backend"]
check = ["Done (", "as survival on Folia"]

[servers.limbo]
egg = { path = "deploy/eggs/built/egg-anchoredlimbo.json" }
memory = 512
plugins = ["anchored-limbo"]
secrets = ["FORWARDING_SECRET"]

[servers.backend]
egg = { path = "deploy/eggs/built/egg-anchoredbackend.json" }
memory = 768
plugins = ["anchored-backend"]
secrets = ["DB_PASSWORD"]

[secrets]
FORWARDING_SECRET = { generate = true }
DB_PASSWORD = { ask = "The PostgreSQL password" }
```

`velocity.toml.tmpl` in the proxy's layer lists the backends as
`survival = "127.0.0.1:${servers.survival.port}"`. The plugin lock CI makes today becomes
`raptr-blueprint.lock`. `provision.py` keeps the panel's part.

## Order of work

1. **Blueprints on one server.** The file, `copy`/`merge`/`seed`, `.tmpl` and secrets,
   the lock with `modrinth`, `hangar`, `geysermc`, `url` and `path` plugins, repo eggs,
   `java` and `memory`, and the sync (stage, preview, apply, check, roll back). Linking in
   the app, and `check`, `lock` and `apply` in the CLI. **Save as blueprint** for one
   server into a folder: plugins by hash, whole-file configs, secrets taken out.
   MostWanted runs on this.
2. **CI and releases.** GitHub releases and Actions artifacts, `test`, the GitHub Action,
   releases with follow/pin, promote and roll back, finding new commits. Save as
   blueprint gets overlays (from a throwaway copy's defaults). (Not built yet: a new
   private GitHub repo, and **Save changes to blueprint**.)
3. **Networks and dev mode.** Several servers per blueprint, `after`, Start/Stop all,
   `${servers.*}`, generated secrets shared between servers, one-at-a-time restarts with
   a fallback, and dev mode. Save as blueprint for a group, with shared layers, secrets
   and ports found. AnchoredSMP and EffectDupe run on this.

## Why not…

- **…make the server folder a Git checkout?** Worlds, logs and plugin data would fight
  with `.gitignore`, and every change the game makes to a config would be a conflict.
  Applying on top keeps Git for what people write and the server folder for what the
  game writes.
- **…run the repo's install script, like Pterodactyl?** It would work for our repos and
  make linking anyone else's repo dangerous. Declaring what the scripts did keeps it
  safe, and lets Raptr preview, check and roll back.
- **…keep each repo's own manifest?** Four formats, four test scripts and four deploy
  scripts doing the same jobs. One format means one tested path, and every Raptr user
  can use it.
