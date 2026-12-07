---
title: AI tools
description: Let Claude Code, Codex, Gemini CLI, Cursor, VS Code, Zed and other AI tools create, run and fix your game servers through Raptr's built-in MCP server, raptr mcp.
---

Raptr works with the AI tool you already use: Claude Code, Codex, Gemini CLI, Cursor,
VS Code, Windsurf, Zed, T3 Code, or anything else that speaks
[MCP](https://modelcontextprotocol.io). Its MCP server is built in, so AI tools can
work with your servers the way you do: list them, make or import them, start and stop
them, watch the console, type commands, edit files, install add-ons, make backups,
update them safely, and manage players and worlds.

Ask in plain words, for example:

- "Make me a Paper 1.21 server called smp and start it."
- "Why did my Fabric server crash? Read the console and fix it."
- "Install EssentialsX and LuckPerms on smp, then restart it."
- "Back up smp, then set the view distance to 8."
- "Whitelist Alex and Sam on smp, and make Alex an operator."
- "Is there a newer Paper build for smp? Update it if so."

## Set it up

Open **Settings → AI tools**. Raptr lists the AI tools it found on your computer:

- Claude Code
- Codex
- Gemini CLI
- Cursor
- VS Code (Copilot)
- Windsurf
- Zed

Click **SET UP** next to one. Raptr adds a `raptr` entry to that tool's MCP settings and
keeps a copy of the original file next to it (ending in `.raptr-backup`). If it can't
safely change a file (for example, a JSON file with comments), it leaves it alone and
gives you the snippet to paste yourself.

T3 Code uses your Claude Code and Codex setup, so set those up and it works too.

### By hand

The command every tool runs is `raptr mcp`, under the name `raptr`:

```sh
claude mcp add --scope user raptr -- raptr mcp     # Claude Code
codex mcp add raptr -- raptr mcp                   # Codex
gemini mcp add --scope user raptr raptr mcp        # Gemini CLI
```

If `raptr` isn't on your `PATH`, use the full path to the binary that ships with the app:
on macOS it's inside the app bundle (`/Applications/Raptr.app/Contents/MacOS/raptr`), on
Windows it's next to `Raptr.exe`, and the Linux packages put it on your `PATH`. Other
tools take the same command in their MCP settings, under the name `raptr`.

## How it works

The Raptr app is the one program that runs your servers. `raptr mcp` doesn't run
anything itself: it passes each request to the app over a private, local connection that
only your user account can use. If the app isn't open, `raptr mcp` starts it in the
background.

Nothing goes over the internet: your AI tool talks to Raptr on your computer.

## Asking before anything destructive

Deleting a server, a backup, a schedule, an add-on or a file, restoring a backup, emptying the
trash and resetting a world need an explicit confirmation. Raptr refuses the first request and tells the AI tool to ask you, so you
always get to say yes or no first.

## The tools

| Tool | What it does |
|---|---|
| `list_servers` | Your servers and their states |
| `server_status` | One server's state, players, address, CPU and memory, and after a crash, [what went wrong](/docs/running/crashes/) and the suggested fix |
| `eggs_search` | Search every kind of server: the [server library](/docs/library/) and eggs you imported, with how each runs here |
| `versions` | The versions a game that runs on your computer has |
| `create_server` | Make a new server from an egg or a preset, on your computer or in a container |
| `egg_import`, `egg_export` | [Import an egg](/docs/eggs/) (Pterodactyl or Pelican), or export one as Pterodactyl JSON |
| `import_server` | [Bring in an existing server](/docs/getting-started/import/) from a folder or archive |
| `delete_server` | Delete a server (asks you first) |
| `start`, `stop`, `restart`, `kill` | Power controls |
| `send_command` | Type a command into the console |
| `console_tail` | Read recent console output, and only what's new since last time |
| `list_files`, `read_file`, `write_file` | Work with the server's files |
| `delete_file` | Delete a file (asks you first) |
| `file_create`, `file_rename`, `files_move`, `file_duplicate`, `files_compress`, `file_extract` | Organise the server's files |
| `trash_list`, `trash_restore` | See and restore deleted files (kept 7 days) |
| `trash_purge`, `trash_empty` | Delete from the trash for good (asks you first) |
| `addons_search`, `addons_list`, `addons_install` | Plugins, mods and datapacks from Modrinth |
| `addon_update`, `addon_set_enabled` | Update an add-on, or turn it on or off |
| `addon_remove` | Remove an add-on (asks you first) |
| `backups_list`, `backup_create` | See and make backups |
| `backup_restore`, `backup_delete` | Restore or delete a backup (asks you first) |
| `schedules_list`, `schedule_templates`, `schedule_save`, `schedule_set_enabled`, `schedule_run` | [Schedules](/docs/running/schedules/): restarts, backups, commands and updates on a timer |
| `schedule_delete` | Delete a schedule (asks you first) |
| `activity_list` | What happened to a server, newest first |
| `apply_fix` | Apply the fix a crash's diagnosis suggests |
| `network_info`, `connection_test`, `router_info` | How people reach a server, and whether the internet can |
| `playit_account`, `playit_share`, `playit_unshare` | Share a server through playit.gg without port forwarding |
| `container_engines`, `doctor` | The container engines found, and Raptr's checks for common problems |
| `update_check` | Whether a newer build of the server's version is out |
| `update_server` | [Update to it safely](/docs/running/updates/): back up, update, start, roll back by itself if it doesn't run (no confirmation needed, since nothing is lost) |
| `settings_get` | Raptr's app settings |
| `server_settings`, `server_settings_set` | A server's settings (memory, ports, game options, autostart, restart after a crash, stop when empty, automatic backups and updates, Java, MOTD), and changing them |
| `change_version`, `reinstall`, `disk_usage` | Move to another game version (backed up first), install again, and how much space it takes |
| `players_list` | A Minecraft server's players online, whitelist, operators and bans |
| `player_action` | Kick, ban, unban, op, deop, add to or remove from the whitelist, or turn it on or off |
| `worlds_list` | A Minecraft server's worlds, which one it plays, and the seed for new ones |
| `world_switch` | Make another world the one the server plays |
| `world_reset` | Back up, then delete a world so a new one is made (asks you first) |
| `world_seed` | Set the seed for new worlds |

## Ask AI about a crash

When a server crashes, its page has **ASK AI**: it opens your AI assistant (Claude Code,
Codex or Gemini CLI) in a terminal in the server's folder with the crash already in its
prompt. Pick which one in **Settings → AI tools**; otherwise Raptr uses the first one it
finds. See [When a server crashes](/docs/running/crashes/).

## AGENTS.md and CLAUDE.md

Every server's folder gets an `AGENTS.md` (read by Codex, Cursor, Gemini CLI and most
other tools) and a `CLAUDE.md` (the same text, for Claude Code). They describe the server: what it is, its version, its
port, where things are, and how to drive it with Raptr. So an AI tool opened in a
server's folder knows what it's looking at.

Raptr keeps them up to date as the server changes. Once you edit one, it's yours and
Raptr stops touching it.

## Open in your editor or terminal

Right-click in the **Files** tab to open a file or the whole folder in your editor, or a
terminal (or your AI assistant) in the server's folder. Pick which in **Settings → Editors & terminals**.
From a terminal: `raptr tools` lists what Raptr found, and `raptr open <server>` opens a
server's folder. See [Command line](/docs/cli/).
