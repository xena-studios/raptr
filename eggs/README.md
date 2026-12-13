# Eggs

Every game and app in Raptr's server library is an egg: what the server is, which image it
runs in, how to install it and how to start it. Raptr's eggs are Pterodactyl's eggs written
as YAML, so anyone who has written a Pterodactyl or Pelican egg can read and write them,
and they import and export both ways without losing anything.

## An egg is a folder

```
eggs/<category>/<name>/
  egg.yaml      the egg (format RPTR_v2)
  install.sh    the install script, a real file you can lint and run (optional)
  icon.png      96 px (optional)
```

Categories: `minecraft`, `steam` (SteamCMD games), `standalone` (other games), `voice`,
`software` (apps and services), `generic` (language runtimes).

## egg.yaml

It's Pterodactyl's `PTDL_v2` egg, field for field, with three differences:

1. The `config` sections are YAML, not JSON inside strings.
2. The install script is `install.sh` next to the egg (`scripts.installation.script`
   names it, and must be `install.sh`).
3. A `raptr:` block holds Raptr's features.

`features:` takes Raptr's names next to Pterodactyl's, and they decide the pages a
server gets: `players` (who's on, the whitelist, ops, bans) and `worlds` for Minecraft
Java and Bedrock servers, `properties` for server.properties setting by setting, and
`tuning` for the optimizer on Java servers. A proxy lists none of them. An egg that
lists none (one from Pterodactyl) gets what its game has; a name its game can't have is
left out.

```yaml
# yaml-language-server: $schema=../../egg.schema.json
meta:
  version: RPTR_v2
name: 'Minecraft: Paper'
author: support@raptr.dev
description: Paper, the fast Minecraft Java server …
features: [eula, java_version, pid_limit,   # Pterodactyl's features
           players, worlds, properties, tuning]   # and Raptr's: the server's pages
docker_images:                              # label: image; the first is the default
  Java 21: ghcr.io/xena-studios/raptr-yolks:java_21
startup: java -Xms128M -jar {{SERVER_JARFILE}} nogui
config:
  files:                                    # Pterodactyl's config file parsers
    server.properties:
      parser: properties
      find:
        server-port: '{{server.build.default.port}}'
  startup:
    done: ')! For help, type '              # the line that means it's up
  stop: stop                                # left out when it's `stop`
scripts:
  installation:
    script: install.sh
    container: ghcr.io/xena-studios/raptr-installers:debian
    entrypoint: bash
variables:
- name: Version
  description: The Minecraft version, or latest.
  env_variable: MINECRAFT_VERSION
  default_value: latest
  rules: nullable|string|max:32             # Laravel rules, as on Pterodactyl
raptr:
  arch: [amd64, arm64]                      # CPU types it runs on
  port: { default: 25565, protocol: tcp }   # the port players join on; tcp, udp or both
  admin_ports: [WEB_ADMIN_PORT]             # ports only admin tools use (see Ports)
  stop_timeout: 2m                          # how long a stop may take (30s when left out)
  console: { announce: 'say {text}' }       # how to tell every player something; and
                                            # `commands: false` when the game takes none
  players: { query: minecraft }             # or `source` (Steam's A2S), with `port`: a
                                            # variable, or `+1` / `-1` next to the game's
                                            # or `console`, with `join` and `leave`
                                            # patterns whose `name` group is the player
  mods:                                     # other games' mods: thunderstore or umod,
    source: thunderstore                    # where they go by the mod-loader setting,
    community: valheim                      # and what the egg installs itself
    variable: MOD_LOADER
    dirs: { bepinex: BepInEx/plugins }
    skip: [denikson-BepInExPack_Valheim]
  workshop: { app_id: 346110, variable: MOD_ID, apply: restart }   # Steam Workshop items
  worlds:                                   # other games' worlds: where their files
    dirs: [saves/Worlds]                    # are, a world's main file, and the
    files: '*.wld'                          # setting that picks the one it plays
    variables: [WORLD_NAME]
  addons:                                   # Modrinth add-ons and where they go
    plugins: { loaders: [paper, spigot, bukkit], dir: plugins, version: MINECRAFT_VERSION }
  backup:                                   # around a backup of a running server
    pre: [save-off, save-all flush]
    post: [save-on]
    wait_for: 'regex:Saved the (game|world)'
    timeout: 5m
    skip: [Engine, ShooterGame/Binaries]    # the game's own files: left out of backups
                                            # and left alone by restores (Steam games
                                            # also skip steamcmd and steamapps)
  install: { timeout: 30m }
  source: { repo: xena-studios/raptr, path: eggs/minecraft/paper }
  license: MIT
  credits: [Based on the Paper egg in pterodactyl/game-eggs (MIT)]
  certified: true
  test: { tier: fast, memory_mib: 3072, command: list, expect: 'There are 0' }
```

Defaults are left out: `user_viewable` and `user_editable` (true), `field_type` (`text`),
`stop` (`stop`), and anything empty. A `stop` of `^C` sends Ctrl-C, and `^SIGTERM` (or
another `^SIG…`) that signal, the way Wings does.

**Ports.** Variables ending in `PORT` are ports the server listens on, and Docker
publishes them. Admin ports are published on this computer only, never forwarded on the
router or tunnelled: those named `…RCON…`, `…TELNET…`, `…WEB_ADMIN…`, `…TXA…` (txAdmin),
`…QUERY_SSH…`, `…QUERY_HTTP…` (TeamSpeak's query), `…MANAGEMENT…` or `…REMOTEAPI…`, and any
the egg lists in `raptr.admin_ports` (list them there even when the name already says so,
so the egg is clear). Game, voice, web and git-over-SSH ports (Gitea's `SSH_PORT`) are for
everyone, so they stay public. The ports of servers an egg
connects to (`DB_PORT`, `EMAIL_PORT`, `JAVA_PORT`, …) are plain numbers. Give `port.default`
a port none of the egg's other port variables start on: the library test checks.

**Memory.** A new server gets 2 GB, or the `test.memory_mib` it was tested with when
that's more. The first line points editors at
[`egg.schema.json`](egg.schema.json), so VS Code (with the YAML extension) and Zed check
and complete eggs as you type.

The images come from [`yolks/`](../yolks): `raptr-yolks:<lang>_<version>` to run,
`raptr-installers:debian` for install scripts, `raptr-steamcmd:debian` for SteamCMD games.

## Running without a container: `native:`

An egg can also run on this computer, as a normal program, when it has a `native:` block.
It's what the built-in Minecraft, Terraria and Steam servers use:

```yaml
native:
  game: 'Minecraft: Java Edition'
  provider: papermc        # lists versions and downloads: papermc, mojang, fabric, forge,
                           # neoforge, purpur, velocity, bedrock, steamcmd, terraria, none
  runtime: java            # downloads the Java the version needs
  eula: minecraft
  startup:
    command: '{{java}} -Xms{{MEMORY}}M -Xmx{{MEMORY}}M {{jvm_flags}} -jar server.jar nogui'
    done: [Done (, For help, type]
  variables:
  - { key: MEMORY, label: Memory (MB), type: int, default: '2048', min: 512, max: 65536 }
  - { key: PORT, label: Port, type: port, default: '25565', advanced: true }
  config_files:
  - { path: server.properties, format: properties, set: { server-port: '{{PORT}}' } }
```

`startup.command` can be one string or one per OS (`windows`, `macos`, `linux`). An egg
with both a container side and `native:` lets people pick **Run in** when they make a
server. Eggs with only `native:` (like `minecraft/custom-java`) set `raptr.unlisted` when
they're only made another way.

## Import and export

```sh
raptr egg import egg-something.json    # Pterodactyl or Pelican (PTDL_v1/v2, JSON or YAML)
raptr egg export minecraft/paper --out paper.json   # PTDL_v2 for Pterodactyl or Pelican
raptr egg check eggs/steam/valheim     # what the library test checks, and shellcheck;
                                       # --strict also fails on warnings
```

Exports carry the `raptr:` block in an `x-raptr` key that Pterodactyl and Pelican ignore
(`--plain` leaves it out), so Raptr → JSON → Raptr loses nothing. Imported eggs are saved in
Raptr's data folder as `eggs/<id>/egg.yaml` and `install.sh`.

## Changing eggs

Edit `egg.yaml` and `install.sh`, then `cargo test -p raptr-core egg` (every egg must parse,
be in canonical form, round-trip through Pterodactyl JSON, and pass `raptr egg check`'s checks)
and `raptr egg check --strict`. If a
change to the format rewrites eggs, `RAPTR_WRITE_EGGS=1 cargo test -p raptr-core
every_library_egg` puts them all back in canonical form, and `RAPTR_WRITE_SCHEMA=1 cargo test
-p raptr-core schema` refreshes the schema. After adding or removing eggs, refresh the site's
game list with `pnpm --filter @raptr/site library`. Credits for eggs based on others' work are
in each egg and in [NOTICE](NOTICE).
