---
title: Command line
description: Every raptr command, for scripting your servers or running Raptr without a window, with --json output for scripts and AI tools.
---

The `raptr` command does from a terminal what the app does: make servers, start and stop
them, read the console, install add-ons, and more. It ships with the app:

| OS | Where `raptr` is |
|---|---|
| macOS | Inside the app: `/Applications/Raptr.app/Contents/MacOS/raptr` |
| Windows | Next to `Raptr.exe` |
| Linux (`.deb`) | On your `PATH` (`/usr/bin/raptr`) |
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

## Making servers

```sh
raptr recipes                    # the built-in kinds of server
raptr versions minecraft-paper   # versions of one (default: minecraft-paper)
raptr create smp --recipe minecraft-paper --version 1.21.4 --accept-eula
raptr presets                    # ready-made setups
raptr create friends --preset survival-with-friends --accept-eula
raptr import ~/old-server --name smp --accept-eula   # a folder, .zip or .tar.gz
raptr library valheim            # search the whole server library
raptr library create steam/valheim my-valheim --set SERVER_NAME="Our world"
raptr modpack search "better minecraft"
raptr modpack create pack <version> --accept-eula
raptr egg import egg-something.json            # a Pterodactyl or Pelican egg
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

## Checking things

```sh
raptr doctor     # common problems and how to fix them
raptr containers # the container engines here, and which one Raptr uses
raptr network    # this computer's addresses, and what the router says
raptr tools      # editors, terminals and AI tools found here
raptr open smp --editor zed     # open a server's folder (or --terminal)
```

## For scripts and AI tools

Add `--json` to `recipes`, `versions`, `list`, `doctor`, `tools`, `addons list` and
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
