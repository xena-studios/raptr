---
title: Blueprints
description: Keep a server's files, plugins and settings in Git, and sync them to Raptr. From one Paper server to a whole network.
---

A **blueprint** describes servers in a Git repo: what they run, their config files,
their plugins (pinned to exact files) and the secrets they need. Link a server to it and
Raptr keeps the server in line with it: you see every change before it happens, and a
change that stops the server starting is undone by itself.

Raptr never runs a blueprint's scripts: no install scripts, no Git hooks. But its jars
and plugins are code, and they run wherever its servers run. So a blueprint you don't
trust runs its servers in containers, and only a blueprint you trust can sync into a
server that runs on this computer (see [Trust](#trust)).

## Start from a server you have

In the app: the server's **Settings** → **Blueprint** → **Save as blueprint**. Raptr writes
a new folder:

- `raptr-blueprint.toml`: what the server runs, its memory and settings, its plugins.
- `raptr-blueprint.lock`: each plugin pinned to an exact file and checksum.
- `server/files/`: its config files. Passwords, tokens and keys are taken out and become
  `${NAME}` in `.tmpl` files; their values stay in Raptr.
- Plugins nobody publishes are left out and listed, for you to add (commit the jar and
  name it with `path`, or give a `url` with its `sha512`).

JSON and XML configs are read whole to take secrets out; one Raptr can't read is left
out and listed, rather than kept with a password in it.

Put the folder in Git (`git init`, then push it to GitHub) to share it or keep its history.

From a terminal: `raptr blueprint init <server> <folder> [--link]`.

## Link a server to a blueprint

**Settings** → **Blueprint** → **Link a blueprint**: a GitHub repo (`owner/repo`), any Git
link, or a folder on this computer, and optionally a branch. Raptr shows what a first sync
would change. For a private repo, [connect GitHub](#private-repos) on that machine first.

Each sync:

1. fetches the commit and downloads every plugin, checking each one;
2. shows what changes: files added, updated or removed, plugin versions, settings, and
   files someone changed on the server since the last sync (kept unless you tick them);
3. writes it, keeping a copy of what it replaces;
4. if the server was running, restarts it and waits for it to start (and for its `check`
   lines). If it doesn't, everything is put back and it runs as before. A sync that fails
   while it's being written is put back too. A stopped server is checked at its next
   start: if its `check` lines don't come, Raptr says so and marks the sync failed, and you
   can roll back from **History**.

When its branch gets new commits (Raptr looks every 10 minutes), Raptr can let you know.
For a blueprint you trust, it can also sync at the next start by itself, or **sync before
every start**.

You get what you looked at: a sync brings the commit its preview showed, even when it waits
for the next start and the branch has moved on. A changed secret or database port fills the
files in again from the commit the server already has.

The blueprint's `port` and `version` reach servers you already have, too:

- A port something else on the machine uses is left alone, and the preview says so. When it
  changes, the rest of the network (a proxy's server list) is filled in at its next start.
- A newer `version` is installed after a backup; if it doesn't install, or the server was
  running and doesn't start on it, everything is put back. An older one is never installed:
  it couldn't open the newer world. Servers made from a modpack keep the pack's version.

### Private repos

Each machine reads the repo by itself, so each one needs to be able to. Connect GitHub on
the machine your servers run on, once, for its blueprints and their plugins:

- **In the app**, where you link a blueprint: **Connect GitHub**. For another machine, over
  SSH or Raptr Cloud, open a server there first: the sign-in goes to that machine.
- **From a terminal** on the machine: `raptr github login`, or from yours,
  `raptr github login --machine <host>`.

Both ask for a token. [Make a fine-grained one](https://github.com/settings/personal-access-tokens/new)
for only the repos it needs, with read-only access to **Contents** and **Actions**. (An
organisation may have to approve it.) Raptr keeps it in its data folder's `github.json`,
readable by you only, and sends it only to GitHub: it's never in a server's settings, a log
or a server's container. When it expires, Raptr says which machine can't read which repo,
and the servers keep running as they are; connect a new one the same way.

Without a token, Raptr uses the sign-in the machine's `git` already has: an SSH key (a
deploy key is fine), or a credential helper. That's also how private repos anywhere other
than GitHub work. Don't put a password or token in the address: Raptr refuses one that has
it.

In a team, only admins of the machine connect GitHub or link its first server to a private
repo. A blueprint you don't trust can't bring plugins from someone else's private repo.

### Trust

A blueprint's jars and plugins are code. Each link has **I trust this blueprint**, off by
default (on for a folder on this computer, and for a blueprint you saved yourself):

- **From a blueprint…** shows what it brings first. Untrusted, its servers run in
  containers; with no container engine running, they're only made once you trust it.
- A server that runs on this computer only syncs from a blueprint you trust. The preview
  says so.
- Only a trusted blueprint can sync new commits by itself or use dev mode, because those
  skip the preview.

Trust your own blueprints, and other people's only when you'd run their plugins anyway.

**History** lists every sync. **Roll back** pins the server to an earlier one; **Use what
… runs** pins it to exactly what another server (say, your test server) last ran.

## A whole network

A blueprint can describe several servers: a proxy, game servers, a limbo, a backend.
**New server** → **From a blueprint…** makes them all at once, each linked to it and
grouped under its name, with free ports. Servers following the same blueprint are a
**network**:

- they find each other: `${servers.survival.port}` and `${servers.survival.address}` in a
  `.tmpl` file are that server's port and address here, so a proxy's `velocity.toml` lists
  its backends without hard-coded ports;
- a generated secret (`FORWARDING_SECRET = { generate = true }`) is the same on all of them;
- **Start all**, **Stop all**, **Restart all** and **Sync all** go one server at a time,
  in the order `after` gives (stopping in reverse), each waiting for the one before to
  start and pass its `check`;
- with `[network] proxy = "proxy"` and `fallback = "limbo"`, a server restarting (for
  **Restart all** or a sync) first has its players sent to the fallback through the proxy.

```toml
[network]
proxy = "proxy"
fallback = "limbo"

[servers.proxy]
egg = "minecraft/velocity"
after = ["survival", "limbo"]     # starts after these
files = { copy = "proxy" }        # proxy/velocity.toml.tmpl uses ${servers.survival.address}
secrets = ["FORWARDING_SECRET"]

[secrets]
FORWARDING_SECRET = { generate = true }
```

## Databases

A blueprint can declare the databases its servers use. Raptr makes each one once for the
blueprint (in a host of its engine that Raptr runs, made the first time), links it to every server that
lists it, and, with `plugins`, sets those plugins up to use it, as **Use for LuckPerms**
does. A network's shared LuckPerms is one block:

```toml
[databases.luckperms]
engine = "mariadb"                # the default; or "mysql", "postgres", "valkey", "mongodb"
plugins = ["luckperms"]           # set up to use it on each server that lists it

[servers.survival]
databases = ["luckperms"]

[servers.lobby]
databases = ["luckperms"]
```

- The table's name is the database's **label**: letters, digits and `_`, starting with a
  letter. Servers get it as `LUCKPERMS_DB_HOST`, `LUCKPERMS_DB_PASSWORD`, … and `.tmpl` files
  as `{{db.luckperms.host}}`, `{{db.luckperms.port}}`, `{{db.luckperms.name}}`,
  `{{db.luckperms.user}}`, `{{db.luckperms.password}}` and `{{db.luckperms.url}}`.
- A Valkey database (Redis-compatible) gets a small host of its own. Servers get it as
  `CACHE_REDIS_HOST`, `CACHE_REDIS_PORT`, `CACHE_REDIS_USER`, `CACHE_REDIS_PASSWORD` and
  `CACHE_REDIS_URL`, and templates as `{{db.cache.host}}` and so on (no `.name`).
- A MongoDB database gets the same `DB_*` variables and templates as MariaDB's, and
  `DOCS_MONGODB_URI` too: `mongodb://user:password@host:port/docs?authSource=docs`.
- `plugins` works with the engines each plugin does: LuckPerms with MariaDB, MySQL,
  PostgreSQL and MongoDB; LiteBans with MariaDB, MySQL and PostgreSQL; CoreProtect, Plan,
  AdvancedBan and CMI with MariaDB and MySQL. Raptr writes the right driver for the
  engine (LuckPerms' `storage-method: MySQL`, say).
- A server that already uses a database by that label (linked by hand) keeps it, and it
  becomes the blueprint's.
- A plugin with data in its own files (LuckPerms' H2) isn't switched by a sync: the preview
  says so, and **Use for LuckPerms** on the server's Databases tab moves its data across.
- A database that leaves the blueprint (or a server's list) is unlinked from the server at
  its next sync. It's never deleted: it stays in **Databases** until you delete it there.
- Passwords never go in the repo. **Save as blueprint** writes a server's linked databases
  and turns their details in its configs into `{{db.…}}`; a password left anywhere stops
  the save.
- Outside Raptr, `raptr blueprint apply` fills `{{db.luckperms.password}}` from
  `LUCKPERMS_DB_PASSWORD` in the environment (or `.env`), and `raptr blueprint test` gives
  them stand-in values (no database is made for a test).

## Profiles

One blueprint often runs on more than one machine: your own computer, with less memory,
and the machine players join. A **profile** is what differs on some of them:

```toml
[servers.survival]
egg = "minecraft/paper"
memory = 12800                    # what production gets
java = { heap = "10240" }

[profiles.local.servers.survival]
memory = 4096                     # what a machine with the "local" profile gets
java = { heap = "3072" }

[profiles.local.servers.proxy]
java = { flags = "" }             # without the proxy's production flags
```

- A profile can change a server's `memory`, `java` (`heap` and `flags`, each by itself;
  `flags = ""` takes the server's flags away), `variables` and `port`. What it leaves
  out stays as the blueprint has it. Files, plugins and the server type are the same
  everywhere.
- Pick the profile when you link a server or make servers **From a blueprint…**, and
  change it later in **Settings** → **Blueprint** → **Profile**. The sync preview shows
  what changes ("Memory: 12800 → 4096 MB").
- **None** is the blueprint as written, so write the blueprint for production and make
  profiles the exceptions.
- If a server's profile is removed from the blueprint, its syncs stop and say which
  profiles there are, rather than quietly running it with other values.
- From a terminal, `raptr blueprint apply` and `raptr blueprint test` take
  `--profile <name>`, and `raptr blueprint check` lists a blueprint's profiles.

## Dev mode

Link a server to your own checkout (a folder on this computer), trust it, and turn on
**Dev mode**:
plugins come from where your build writes them (each plugin's `dev` path), and when a
build finishes, or you change a config in the blueprint, Raptr syncs the server by itself,
restarting it if it runs.

```toml
[plugins.our-plugin]
github = "me/my-network"          # what everyone else gets
artifact = "plugins"
inside = "OurPlugin.jar"
dev = "build/libs/OurPlugin.jar"  # what dev mode uses
```

## The file

```toml
#:schema https://raw.githubusercontent.com/xena-studios/raptr/main/schemas/raptr-blueprint.schema.json
format = 1
name = "My network"

[servers.survival]
egg = "minecraft/paper"           # from the library, or { path = "eggs/my-egg" } in the repo
version = "1.21.4"
memory = 8192
java = { heap = "80%", flags = "-XX:+UseZGC" }
layers = ["backend"]
files = { copy = "server/files" }
plugins = ["viaversion", "luckperms", "our-plugin"]
secrets = ["DB_PASSWORD"]
databases = ["luckperms"]         # from [databases]
check = ["Done (", "Enabling LuckPerms"]

[layers.backend]                  # files several servers share
merge = [{ file = "config/spigot.yml", into = "spigot.yml" }]
seed = [{ file = "maps/spawn.schem", into = "plugins/WorldEdit/schematics/" }]

[plugins.viaversion]
hangar = "ViaVersion"             # newest that fits; or version = "5.12.3"

[plugins.luckperms]
modrinth = "luckperms"

[plugins.our-plugin]
github = "me/my-network"
artifact = "plugins"              # from Actions; or release = "server" + asset = "…"
inside = "OurPlugin.jar"

[secrets]
DB_PASSWORD = { ask = "The database password" }

[databases.luckperms]             # made once, shared by the servers that list it
plugins = ["luckperms"]
```

Editors that read `#:schema` (VS Code with Even Better TOML, IntelliJ) complete and check it.

### Files

- **`copy`**: whole files or a folder, copied over the server's.
- **`merge`**: only the keys in the overlay change; the rest of the server's file stays,
  comments included. Properties, YAML, JSON, TOML and INI. Prefer it: when a plugin
  update adds settings, the server's file gets them.
- **`seed`**: written only when missing, then left to the server (maps, first configs).
- **`remove`**: files removed once, for moving a hand-made server over.

A file ending in `.tmpl` is filled in from what the blueprint declares for the server: its
`variables` and `secrets` as `${NAME}` (or `${NAME:-default}`; an optional secret left
unset is empty), its `databases`' details as `{{db.luckperms.password}}`, and
`${SERVER_NAME}`, `${PORT}`, `${MEMORY}` and the network's `${servers.*}`. Values go in
as they are, with no escaping, so quote them as the file's format needs. What Raptr put in, it owns: a file that leaves the blueprint leaves
the server. Worlds, logs and plugin data are never touched.

### Plugins

One source each: `modrinth`, `hangar`, `geysermc`, `url` (with `sha512`), `github`
(`release` + `asset`, or `artifact`), or `path` (a jar in the repo). `inside` takes a jar out
of a `.zip` or `.tar.gz`; `dir` puts it somewhere other than the plugin folder; `replaces`
cleans up older names.

`raptr-blueprint.lock` pins Modrinth, Hangar, GeyserMC and URL plugins, each with its
checksum (one without is refused). Update it in the app, or with
`raptr blueprint lock --update`, and commit it. GitHub plugins follow the synced commit and
need a [GitHub sign-in](#private-repos) for Actions artifacts (in CI, `GITHUB_TOKEN`): an artifact
comes from a push run for that commit (or, from another repo, its default branch), never a
pull request's. The file each one gave is kept with the sync, so rolling back gets the same
file again.

## Other games

Blueprints work with every game and app in the library, not only Minecraft:

- **Settings:** `variables` are the game's own settings (`WORLD`, `MAX_PLAYERS`, …). A
  secret with the same name as one of them (Valheim's `PASSWORD`, Rust's `RCON_PASS`) is
  set as that setting; the preview never shows its value.
- **Config files:** `ini` (Unreal games' `GameUserSettings.ini`, Palworld), `json`,
  `properties` and `yaml` merge as above; `cfg` merges files with one setting per line,
  the key first (`hostname "My server"` in a Source or Rust `server.cfg`).
- **Mods:** a game without a plugin folder of its own needs `dir` for each one
  (`dir = "BepInEx/plugins"`, `dir = "oxide/plugins"`), and its mods come from `url`,
  `github` or `path`: Modrinth, Hangar and GeyserMC are Minecraft's.
- **Save as blueprint** finds a game's configs wherever they are: in any `config`, `cfg`
  or `settings` folder (`ShooterGame/Saved/Config/…`, `BepInEx/config`), and the files its
  server type sets.

`once = "setup.txt"` types each line of a file into the server's console the first time it
runs with it (lines starting with `#` are skipped): ranks, permissions, a first world
border. A changed file runs again, once. The sync's preview lists the commands it will run.

## In CI

```yaml
- uses: actions/checkout@v7
- uses: xena-studios/raptr/actions/blueprint@main
  with:
    command: test          # or check, or lock
    accept-eula: true      # for the throwaway copies (Minecraft's EULA)
    dummy-secrets: true
```

A repo that builds its own plugins tests them in the same workflow: build them, leave
each jar at its plugin's `dev` path, and add `args: --dev`. Without it a `github` plugin
comes from a finished Actions run, which the run that's still going isn't.

From a terminal:

```sh
raptr blueprint check                      # the file and its lock, no network
raptr blueprint lock --update              # pin the newest plugins
raptr blueprint test --accept-eula         # boot each server and wait for its check lines
raptr blueprint test --profile local       # the same, as a machine with that profile runs it
raptr blueprint test --dev                 # with the plugins this checkout just built (their `dev` paths)
raptr blueprint apply survival ./server    # put one server into a folder (outside Raptr)
```
