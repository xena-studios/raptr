---
title: Command line
description: Every raptr command, for scripting your servers or running Raptr without a window, with --json output for scripts and AI tools.
---

The `raptr` command does from a terminal what the app does: make servers, start and stop
them, read the console, install add-ons, and more. It ships with the app:

| OS | Where `raptr` is |
|---|---|
| macOS | Inside the app: `/Applications/Raptr.app/Contents/MacOS/raptr` |
| Windows | Next to `raptr-desktop.exe`, in the install folder (`%LOCALAPPDATA%\Raptr`) |
| Linux (`.deb`) | On your `PATH` (`/usr/bin/raptr`) |
| Linux (AppImage) | Inside the AppImage; setting up an AI tool copies it to `~/.local/share/raptr/bin/raptr` and links it as `~/.local/bin/raptr` |
| Linux server | Installed by [install.sh](/docs/headless/) to `~/.local/bin` or `/usr/local/bin` |

Run `raptr help` for the full list, and `raptr version` for the version.

## Who runs the servers

Exactly one program owns your servers at a time: the Raptr app when it's open, or
`raptr serve` on a machine without a screen. Commands that change a running server
(`start`, `stop`, `send`, `console`…) talk to that owner, so the app's window sees every
change. If the app isn't open, open it (or run `raptr serve`) first.

## Controlling servers

```sh
raptr list                       # your servers and their states
raptr status smp                 # state, players, address, memory and CPU (and why it crashed)
raptr start smp
raptr stop smp
raptr restart smp
raptr kill smp                   # ends it at once; unsaved work is lost
raptr send smp say hello         # type a command into the console
raptr console smp --tail 50      # the last 50 console lines
raptr console smp --follow       # keep watching
```

Servers are named by their id (shown by `raptr list`).

`raptr run smp` starts a server right here, in this terminal, and attaches to its
console: type commands, and Ctrl-C or Ctrl-D stops it. It's for when neither the app nor
`raptr serve` is running.

## Making servers

```sh
raptr versions minecraft/paper   # versions of a game (default: minecraft/paper)
raptr create smp --egg minecraft/paper --version 1.21.4 --accept-eula
raptr presets                    # ready-made setups
raptr create friends --preset survival-with-friends --accept-eula
raptr import ~/old-server --name smp --accept-eula   # a folder, .zip or .tar.gz
raptr library valheim            # search the whole server library
raptr library create steam/valheim my-valheim --set SERVER_NAME="Our world"
raptr modpack search "better minecraft"
raptr modpack versions <project>   # its versions, newest first
raptr modpack plan <version>       # what a version would install, before making anything
raptr modpack create pack <version> --accept-eula
raptr egg import egg-something.json            # a Pterodactyl or Pelican egg
raptr egg import https://example.com/egg.json  # or from a web address
raptr egg export minecraft/paper --out paper.json   # back out as Pterodactyl JSON
raptr egg check my-egg/                         # check an egg before sharing it
```

`create` also takes `--set KEY=VALUE` (any of the server's variables, like the port) and
`--backend native|container` (on this computer or in a container; without it, Raptr
runs servers on this computer when it can).

## Players and worlds (Minecraft)

```sh
raptr players smp                       # online, whitelist, operators, bans
raptr players smp ban Steve griefing    # also: kick, unban, op, deop
raptr players smp whitelist add Alex    # also: whitelist remove, whitelist on|off
raptr worlds smp                        # the server's worlds
raptr worlds smp switch creative        # play another world (server stopped)
raptr worlds smp seed 12345             # the seed for new worlds
raptr worlds smp reset --yes            # back up, then start the world over
raptr worlds smp download world world.zip
raptr worlds smp upload my-world.zip
```

## Add-ons, schedules, sharing

```sh
raptr addons smp plugin search essentials
raptr addons smp plugin install essentialsx
raptr addons smp plugin list
raptr addons smp mod update <file>      # also: remove, disable, enable
raptr schedules smp templates
raptr schedules smp add 1               # add a template by number
raptr schedules smp run <schedule>
raptr share link                        # link playit.gg once
raptr share smp on                      # share a server online
```

## Databases

A database host is MariaDB, MySQL, PostgreSQL, Valkey or MongoDB in a container; each
host holds databases for your servers. These commands go through the app or
`raptr serve`.

```sh
raptr db                                   # your hosts and databases
raptr db create luckperms --server smp     # a database for a server (Raptr picks or makes a host)
raptr db create cache --engine valkey
raptr db shell <database>                  # the engine's own shell
raptr db query <database> "SELECT 1"       # read-only unless --write
raptr db import <database> dump.sql
raptr db export <database> backup.sql
raptr db dump <host>                       # back up a whole host
raptr db update <host> --to <version>      # also: go-back <host> --yes
raptr db reach <host> lan                  # open it to your network (or internet, off)
raptr db ca <host> --out ca.pem            # its TLS certificate, for clients
```

`raptr help` lists every option (`find` for MongoDB, readers, TLS and more).

## Blueprints

A [blueprint](/docs/blueprints/) describes servers in a Git repository
(`raptr-blueprint.toml`).

```sh
raptr blueprint check                      # check it and its lock
raptr blueprint lock --update              # pin every plugin, looking for newer ones
raptr blueprint apply smp ./out --locked   # put one of its servers into a folder
raptr blueprint init smp ./my-blueprint    # save one of your servers as a blueprint
raptr blueprint test --accept-eula         # boot a throwaway copy of each and check it starts
```

`raptr blueprint` on its own explains every option.

## Checking things

```sh
raptr doctor     # common problems and how to fix them
raptr containers # the container engines here, and which one Raptr uses
raptr containers use podman     # pick one (or auto)
raptr network    # this computer's addresses, and what the router says
raptr tools      # editors, terminals and AI tools found here
raptr open smp --editor zed     # open a server's folder (or --terminal)
```

## For scripts and AI tools

Add `--json` to `versions`, `list`, `doctor`, `tools`, `addons list` and
`addons search`, `schedules list`, `players`, `worlds`, and the server commands
(`status`, `start`, …) for machine-readable output:

```sh
raptr list --json
```

## The two special commands

- `raptr serve` runs Raptr without a window: the servers, schedules and sharing. See
  [Running headless](/docs/headless/).
- `raptr mcp` is the MCP server for AI tools. You don't run it yourself; your AI tool
  does. See [AI tools](/docs/ai-tools/).

## A different data folder

Raptr keeps everything (servers, backups, settings) in its data folder; `raptr doctor`
prints where it is. Set `RAPTR_HOME` to use another folder, for example on a bigger disk:

```sh
RAPTR_HOME=/srv/raptr raptr serve
```
