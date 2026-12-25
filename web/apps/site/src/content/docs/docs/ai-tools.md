---
title: AI tools
description: Let your AI tool (Claude Code, Codex, Gemini CLI, Cursor and others) create, run and fix your game servers through raptr mcp.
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

Click **Set up** next to one. Raptr adds a `raptr` entry to that tool's MCP settings and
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

- **macOS:** inside the app (`/Applications/Raptr.app/Contents/MacOS/raptr`). Move Raptr
  to Applications first: run from the download or the open `.dmg`, its path doesn't
  last, and **Set up** says so.
- **Windows:** next to `raptr-desktop.exe`, in the install folder (`%LOCALAPPDATA%\Raptr`).
- **Linux `.deb`:** on your `PATH` (`/usr/bin/raptr`).
- **Linux AppImage:** the AppImage's own copy disappears when it closes, so **Set up**
  copies `raptr` to `~/.local/share/raptr/bin/raptr` (and links `~/.local/bin/raptr` to
  it if that's free) and gives your AI tools that path. Use it by hand too.

Other tools take the same command in their MCP settings, under the name `raptr`.

## Tool groups

Each tool takes up some of your AI tool's attention, and some AI tools only take so
many, so `raptr mcp` offers the **core** tools by default: what hosting a server takes
day to day. The rest come in groups you turn on:

<!-- generated: tool-groups (cargo test -p raptr-core protocol; RAPTR_WRITE_PROTOCOL=1 rewrites it) -->
| Group | What's in it | Tools |
|---|---|---|
| `core` | servers, start and stop, console, files, players, add-ons, backups, schedules, settings, updates and crash help (always on) | 36 |
| `games` | Minecraft worlds, and other games' worlds, mods and Steam Workshop items | 13 |
| `databases` | database hosts and databases | 55 |
| `blueprints` | servers described in Git | 17 |
| `network` | addresses, reachability checks, UPnP and playit.gg sharing | 13 |
| `advanced` | more file and backup tools, backup destinations, imports and exports, modpacks, eggs, game versions, activity and container engines | 49 |
<!-- end: tool-groups -->

Turn groups on in **Settings → AI tools**, under **What they can use** (Worlds and game
mods, Databases, Blueprints, Network and sharing, Everything else), then click **Update**
next to the tools you set up before. By hand, use `--tools`. Core is always on, and `--tools all` offers every
tool:

```sh
claude mcp add --scope user raptr -- raptr mcp --tools core,databases
codex mcp add raptr -- raptr mcp --tools all
```

If your AI tool asks for a tool that's off, Raptr tells it which group to turn on.

## How it works

The Raptr app is the one program that runs your servers. `raptr mcp` doesn't run
anything itself: it passes each request to the app over a private, local connection that
only your user account can use. If the app isn't open, `raptr mcp` starts it in the
background.

The connection between your AI tool and Raptr stays on your computer. What the AI tool
does with what it reads (server names, console lines, file contents) is up to the tool:
most send your conversation, and what their tools return, to their model provider.

### Servers on another machine

To let an AI tool work with the servers on a machine you reach over SSH, give it
`raptr mcp --machine <id>` (a machine from `raptr machines`, or an SSH host):

```sh
claude mcp add --scope user raptr-box -- raptr mcp --machine box
```

It talks to that machine's Raptr through `ssh box raptr proxy`, and starts it there if
it isn't running. Tools that open things on your computer (an editor, a terminal) or
copy files from it aren't offered for another machine.

### Through Raptr Cloud, with an API token

For a machine in a Raptr Cloud organisation (a CI job, a script, an AI agent on a server
of its own), make a service account and an API token for it in **Settings → API tokens**
(see [Teams](/docs/teams/)), save the token in a file only you can read, and give your AI tool
`raptr mcp --cloud <machine> --token-file <path>`, where `<machine>` is the machine's name
or id:

```sh
claude mcp add --scope user raptr-prod -- raptr mcp --cloud prod-box --token-file ~/.raptr-token   # Claude Code
codex mcp add raptr-prod -- raptr mcp --cloud prod-box --token-file ~/.raptr-token                 # Codex
gemini mcp add --scope user raptr-prod raptr mcp --cloud prod-box --token-file ~/.raptr-token      # Gemini CLI
```

Instead of `--token-file`, you can set `RAPTR_CLOUD_TOKEN`. A self-hosted Cloud takes
`--cloud-url <url>` (or `RAPTR_CLOUD_URL`).

The session is end-to-end encrypted, like the app's. A token expires after 90 days
unless you chose otherwise when you made it. The AI tool is offered only the
tools the token's role and grants allow: a viewer's token can read status and the
console but gets no start or stop, and only an admin's gets the tools that change Raptr
itself (creating servers, databases). The machine checks every call too. What the tool
does shows in the activity log as the service account ("Deploy bot (operator) via Raptr
Cloud (CI token)"), and on a protected server it has to give a reason for starting,
stopping or restarting.

## Asking before anything destructive

Some tools need an explicit confirmation. Raptr refuses the first request and tells the AI
tool to ask you, so you always get to say yes or no first:

<!-- generated: asks-first (cargo test -p raptr-core protocol; RAPTR_WRITE_PROTOCOL=1 rewrites it) -->
- **Deletes or replaces something:** `delete_server`, `delete_file`, `game_mods_remove`, `game_world_delete`, `db_host_delete`, `db_host_restore`, `db_host_go_back`, `database_delete`, `database_restore`, `database_import`, `database_row_delete`, `database_key_delete`, `database_document_delete`, `database_reader_remove`, `backup_restore`, `backup_restore_files`, `backup_destination_delete`, `world_reset`, `trash_purge`, `trash_empty`, `backup_delete`, `addon_remove`, `schedule_delete`.
- **Can run code on this computer, open a server to the internet or send data away:** `import_server`, `egg_import`, `db_host_reach_set`, `db_host_update`, `database_password`, `database_use_plugin`, `database_export`, `database_row_save`, `database_query`, `database_query_kill`, `database_key_set`, `database_document_save`, `database_reader_password`, `database_reader_rotate`, `backup_destination_test`, `backup_destination_save`, `files_pull`, `share_log`, `playit_share`, `upnp_forward`, `blueprint_link`, `blueprint_sync`, `blueprint_save`, `blueprint_create`, `blueprint_network_power`, `blueprint_trust`.
<!-- end: asks-first -->

## The tools

Every tool `raptr mcp` can offer, and the group it's in. Your AI tool also gets each
one's full description and parameters.

<!-- generated: tools (cargo test -p raptr-core protocol; RAPTR_WRITE_PROTOCOL=1 rewrites it) -->
| Tool | Group | What it does | Asks you first |
|---|---|---|---|
| `list_servers` | core | List the game servers in Raptr: id, game, version, state (running, stopped, starting, crashed, installing…), port and players. |  |
| `server_status` | core | One server in detail: state, last error and (after a crash or failed install) a diagnosis in plain words with a suggested fix, players (with names), port and the address to join, memory and CPU, folder, and which add-on kinds it takes. |  |
| `eggs_search` | core | Search every kind of server Raptr can make: the egg library (games and apps, e.g. "paper", "valheim", "redis", "teamspeak", "minecraft proxy") and eggs the user imported. |  |
| `versions` | core | Game versions an egg that runs on this computer offers (Paper, Fabric, Forge, Vanilla, …), newest first; stable only unless include_unstable. |  |
| `create_server` | core | Make a new server from an egg (or a preset) and start installing it (downloads happen in the background). |  |
| `import_server` | advanced | Bring an existing server into Raptr: a server folder on this computer, or a .zip/.tar.gz of one (a Pterodactyl backup, a Raptr export). | yes |
| `modpacks_search` | advanced | Search Modrinth for Minecraft modpacks that run on Fabric, Forge or NeoForge (Quilt packs aren't supported). |  |
| `modpack_versions` | advanced | A modpack's versions that Raptr can run, newest first, with the Minecraft versions and loaders each is for. |  |
| `modpack_plan` | advanced | What making a server from a modpack version (or a .mrpack file) takes, before anything is made: its loader and version, Minecraft version, suggested memory, and how many files the server downloads. |  |
| `modpack_create` | advanced | Make a Minecraft server from a Modrinth modpack version (or a .mrpack file): the right loader, every server-side mod and the pack's settings. |  |
| `egg_import` | advanced | Import an egg so servers can be made from it: a Pterodactyl or Pelican egg (PTDL_v1/PTDL_v2, JSON or YAML) or a Raptr egg folder, from a path on this computer or an https URL. | yes |
| `egg_export` | advanced | An egg as Pterodactyl egg JSON (PTDL_v2), which imports into a Pterodactyl or Pelican panel. |  |
| `delete_server` | core | Delete a stopped server and its whole folder, worlds included. | yes |
| `start` | core | Start a server. |  |
| `start_without_databases` | advanced | Start a server once without getting its linked databases ready, for when a database host won't start (start failed saying so). |  |
| `stop` | core | Stop a server gracefully (it saves first). |  |
| `restart` | core | Stop a server gracefully, then start it again. |  |
| `kill` | core | End a server's process right away. |  |
| `send_command` | core | Type a command into a running server's console, in the game's own words (Minecraft: "say hi", "op Steve"; ARK: "ServerChat hi"; Source games: "say hi"). |  |
| `console_tail` | core | Recent console output of a server. |  |
| `list_files` | core | List a folder in a server's files. |  |
| `read_file` | core | Read a text file in a server's folder (up to 4 MB), e.g. server.properties or logs/latest.log. |  |
| `write_file` | core | Write a text file in a server's folder. |  |
| `delete_file` | core | Move a file or folder in a server's folder to its trash (restorable for 7 days). | yes |
| `addons_search` | core | Search Modrinth for plugins, mods or datapacks that fit a server's game version and loader, by words and categories, 30 a page. |  |
| `addon_project` | advanced | An add-on's full Modrinth page for a server: long description, gallery, authors, license, links, the versions that fit the server with changelogs, what it requires and whether it's installed. |  |
| `addon_categories` | advanced | The Modrinth categories a server's add-ons can be searched by. |  |
| `addons_install` | core | Install an add-on from Modrinth (and what it requires) into a server: its newest fitting version, or one picked from addon_project. |  |
| `addons_list` | core | The add-ons installed in a server, as Modrinth knows them, optionally with available updates. |  |
| `game_mods_search` | games | Search a non-Minecraft game's mod site for mods that fit it: Thunderstore (Valheim's BepInEx mods) or uMod (Rust's Oxide and Carbon plugins), 30 at a time, most downloaded first. |  |
| `game_mods_list` | games | The mods in a non-Minecraft game's mod folder (Thunderstore packages, uMod plugins). |  |
| `game_mods_install` | games | Install a mod from game_mods_search into a non-Minecraft game, with the mods it needs (Thunderstore). |  |
| `game_mods_remove` | games | Remove a mod (to the server's trash, restorable for 7 days). | yes |
| `game_worlds_list` | games | A non-Minecraft game's worlds (Valheim, Terraria, tModLoader, tShock, Factorio): each world's files, size and last save, and which one the server plays. |  |
| `game_world_switch` | games | Make a non-Minecraft game play another world from its next start; a new name makes a new world. |  |
| `game_world_delete` | games | Move one of a stopped non-Minecraft game's worlds to its trash (restorable for 7 days). | yes |
| `workshop_list` | games | A game's Steam Workshop items (ARK, CS2, Garry's Mod, Conan, Squad), with their names and pictures from Steam. |  |
| `workshop_set` | games | Set a game's Steam Workshop items (ids or links, the whole list). |  |
| `db_hosts_list` | databases | The database hosts Raptr runs (MariaDB, MySQL, PostgreSQL, Valkey or MongoDB, each in a container), with their engine, state, port on this computer, memory and how many databases each holds. |  |
| `db_host_create` | databases | Make a database host (MariaDB, MySQL, PostgreSQL, Valkey or MongoDB in a container, reachable only from this computer and the servers linked to it). |  |
| `db_host_power` | databases | Start, stop or restart a database host. |  |
| `db_host_settings` | databases | A database host's memory (used from its next start) and whether it keeps running when no linked server runs. |  |
| `db_host_delete` | databases | Delete a database host and every database in it (a final backup is kept for 30 days). | yes |
| `db_host_logs` | databases | A database host's recent log lines, newest last. |  |
| `db_host_keep_data` | databases | For a database host whose data is gone: use the data the container engine has for it now (it's back after switching engines back), and start it. |  |
| `db_host_reach` | databases | Who can connect to a database host from other computers (off by default: only this computer and its linked servers), the allowed addresses, the port, whether Raptr is listening, refused connections, and how a client elsewhere connects with TLS. |  |
| `db_host_reach_set` | databases | Open a database host to other computers on the local network or the internet, change who may connect (addresses and networks), or close it (off). | yes |
| `db_host_ca` | databases | A database host's CA certificate (PEM), for clients on other computers to verify its TLS certificate against, optionally saved to a new file. |  |
| `db_host_backups` | databases | A database host's backups (dumps of its databases), newest first. |  |
| `db_host_backup` | databases | Back up a database host's databases now. |  |
| `db_host_restore` | databases | Put a database host's databases back as they were in one of its backups (what's there now is backed up first). | yes |
| `db_host_updates` | databases | What a database host can update to: a newer patch release of its version (an update in place) and newer versions (major moves), plus how its latest update went (steps, and whether it rolled back) and, after a major move, the version it can go back to. |  |
| `db_host_update` | databases | Update a database host; every server linked to it must be stopped first. | yes |
| `db_host_go_back` | databases | Within 7 days of a major move, put a database host back on the version and data it had before. | yes |
| `databases_list` | databases | Databases, or one server's linked databases: their host, name, user, size and the servers they're linked to. |  |
| `database_create` | databases | Make a database with its own user and link it to a server: the server gets its address and password as environment variables (LABEL_DB_* for MariaDB, MySQL, PostgreSQL and MongoDB, with LABEL_MONGODB_URI for MongoDB; LABEL_REDIS_* for Valkey) and {{db.<label>.*}} in templates from its next start. |  |
| `database_delete` | databases | Delete a database and everything in it (its host is backed up first). | yes |
| `database_link` | databases | Link a database to another server (a network sharing one LuckPerms database). |  |
| `database_unlink` | databases | Stop a server using a database; the database stays. |  |
| `database_connection` | databases | How to reach a database, for a server (its address depends on how the server runs) or from this computer, and the variables the server gets. |  |
| `database_password` | databases | A database's password. | yes |
| `database_password_rotate` | databases | Give a database a new password; linked servers get it from their next start and plugin settings Raptr wrote are updated. |  |
| `database_plugins` | databases | The plugins on a server whose database settings Raptr can write (LuckPerms…), whether each has data of its own, and the database it uses. |  |
| `database_use_plugin` | databases | Switch a plugin on a server to one of its linked databases, moving the plugin's existing data across where Raptr can (it may restart the server). | yes |
| `database_backups` | databases | The backups that hold a database: its host's own (dumps of every database in it) and its servers' backups (which include their linked databases), newest first. |  |
| `database_restore` | databases | Put one database back as it was in a backup from database_backups (its host's or a server's), leaving the server's files and other databases alone. | yes |
| `database_import` | databases | Run a .sql or .sql.gz file on this computer into a database, as the database's own user (so it can't touch anything else), in the background. | yes |
| `database_export` | databases | Save a database to a .sql.gz file on this computer, in the background: its tables, data, routines, triggers and events, never other databases, users or passwords. | yes |
| `database_jobs` | databases | Database imports, exports and host backups, newest first: what each is doing, how far it's got and how it ended (finished ones stay listed for 10 minutes). |  |
| `database_job_cancel` | databases | Stop a running database import (the database is put back as it was) or export (the unfinished file is removed). |  |
| `db_host_metrics` | databases | How a database host is doing: its state and uptime, CPU and memory, what its data takes on disk and the disk's free space, open connections against the most it takes, and each database's size. |  |
| `db_host_activity` | databases | What happened to a database host, newest first: starts, stops, crashes, backups and alerts (disk nearly full, connections near the most it takes, a scheduled backup that failed) and their recoveries. |  |
| `database_tables` | databases | The tables and views in a MariaDB, MySQL or PostgreSQL database (a MongoDB database's collections and views), with the engine's estimate of their rows (documents) and their size. |  |
| `database_table` | databases | A table's structure: its columns (type, null or not, default), primary key and indexes. |  |
| `database_rows` | databases | A page of a table's rows (100 by default), sorted and filtered, read-only. |  |
| `database_row_save` | databases | Change one row of a table by its primary key, or add a row (without key). | yes |
| `database_row_delete` | databases | Delete one row of a table by its primary key. | yes |
| `database_query` | databases | Run SQL in a MariaDB, MySQL or PostgreSQL database as its own user (never an admin), with a timeout and a row cap. | yes |
| `database_queries` | databases | The connections of a database's users and the queries they're running now (MariaDB, MySQL or PostgreSQL; MongoDB: their operations). |  |
| `database_query_kill` | databases | Stop a running query from database_queries (the connection stays). | yes |
| `database_keys` | databases | A page of a Valkey database's keys matching a pattern, with each one's type and time to live. |  |
| `database_key` | databases | A Valkey key's value: a string, or a page of a hash's, list's, set's, sorted set's or stream's items. |  |
| `database_key_set` | databases | Set a Valkey key to a string, optionally expiring. | yes |
| `database_key_delete` | databases | Delete a Valkey key. | yes |
| `database_documents` | databases | A page of a MongoDB collection's documents (50 by default) as extended JSON, optionally filtered and sorted, read-only. |  |
| `database_document_save` | databases | Replace one document of a MongoDB collection by its _id, or add one (without document_id). | yes |
| `database_document_delete` | databases | Delete one document of a MongoDB collection by its _id. | yes |
| `database_find` | databases | Look for documents in a MongoDB collection: a find (filter, projection, sort, limit) or an aggregation pipeline, written as extended JSON. |  |
| `database_reader` | databases | A database's read-only user (for a dashboard or a report) and how to reach the database as it from this computer, if it has one. |  |
| `database_reader_add` | databases | Give a database a read-only user: it can read that database and nothing else. |  |
| `database_reader_password` | databases | The password of a database's read-only user. | yes |
| `database_reader_rotate` | databases | Give a database's read-only user a new password: whatever signs in with the old one stops working. | yes |
| `database_reader_remove` | databases | Remove a database's read-only user; whatever signs in as it stops working. | yes |
| `backups_list` | core | A server's backups, newest first. |  |
| `backup_create` | core | Back a server up now, optionally with a note. |  |
| `backup_restore` | core | Replace a stopped server's files with a backup (the current files are backed up first), and put back the linked databases it holds (all by default; choose with databases, [] for none; the servers using them must be stopped). | yes |
| `backup_files` | advanced | What's in a backup: the files and folders in one of its folders, with sizes, and whether the server's copy has changed since. |  |
| `backup_restore_files` | advanced | Put chosen files or folders back from a backup into a stopped server (what's there now goes to its trash first). | yes |
| `backups_overview` | advanced | A server's backups at a glance: space used here, which automatic backups are kept, when the next is due, and each destination it copies to with how copying is going. |  |
| `backup_settings_set` | advanced | Change which automatic backups a server keeps here and at its destinations, which destinations it copies to, and whether its backups include its linked databases. |  |
| `backup_copy` | advanced | Copy one backup to a destination now, in the background (backups_overview shows progress). |  |
| `backup_label` | advanced | Give a backup a note, or remove it. |  |
| `backup_destinations_list` | advanced | Where backups can be copied: folders (external drives, NAS) and S3-compatible storage, with the servers using each. |  |
| `backup_destination_test` | advanced | Check a destination works (writes, reads and deletes a test file) before saving it, and list backups already there. | yes |
| `backup_destination_save` | advanced | Add a destination, or change one (leave the S3 secret out to keep it). | yes |
| `backup_destination_delete` | advanced | Remove a destination, optionally deleting the backups stored there. | yes |
| `update_check` | core | Whether a newer build of the server's game version is out (Paper/Purpur/Folia/Velocity builds, Fabric loader, Forge/NeoForge, Bedrock, and Steam games' builds), and whether a newer game version exists (reported only: changing version is the user's call). |  |
| `update_server` | core | Safely update the server to the newest build of its game version: warns players and stops it, backs up, installs, starts it and watches it for a minute, rolling back to the backup automatically if it doesn't run. |  |
| `settings_get` | advanced | Raptr's app settings and data folder. |  |
| `players_list` | core | A Minecraft server's players: who's online, whether the whitelist is on, and the whitelist, operators and bans (Bedrock: the allowlist). |  |
| `player_action` | core | Change a Minecraft player's access: kick, ban, unban, op, deop, whitelist_add, whitelist_remove, or whitelist_on/whitelist_off (no player). |  |
| `worlds_list` | games | A Minecraft server's worlds (folders with level.dat): name, folders, size, last played, which one is active, and the seed set for new worlds. |  |
| `world_switch` | games | Make another world the one a stopped Minecraft server plays (sets level-name). |  |
| `world_reset` | games | Back up a stopped Minecraft server, then delete a world so a new one is made at the next start. | yes |
| `world_seed` | games | Set the seed (level-seed) for worlds made from now on; existing worlds don't change. |  |
| `server_settings` | core | A server's settings: name, its egg's settings (memory, ports, game options) with their values, autostart, restart after a crash, UPnP, stop when empty, automatic updates and backups, Java version and MOTD (Minecraft). |  |
| `server_settings_set` | core | Change a server's settings: pass only what changes. |  |
| `change_version` | advanced | Move a stopped server to another game version (from versions): it's backed up first, then reinstalled. |  |
| `reinstall` | advanced | Run a stopped server's install again (downloads its files again, and a Steam game has every file checked; worlds and settings stay). |  |
| `disk_usage` | advanced | How much space a server's folder takes and how much is free on its disk, in bytes. |  |
| `file_create` | advanced | Make an empty file, or a folder, in a server's files. |  |
| `file_rename` | advanced | Rename a file or folder in a server's files. |  |
| `files_move` | advanced | Move files or folders into another folder of the same server. |  |
| `file_duplicate` | advanced | Copy a file or folder beside itself ("name copy.ext"). |  |
| `files_compress` | advanced | Pack files or folders of one folder into a .zip or .tar.gz beside them. |  |
| `file_extract` | advanced | Unpack a .zip, .tar.gz or .tar in its folder. |  |
| `server_export` | advanced | Save a whole server, settings and all, as one .zip that import_server takes on another computer (Export server). |  |
| `files_pull` | advanced | Start downloading a file from a public http(s) address into a server's folder (up to 10 GB). | yes |
| `transfers_list` | advanced | A server's downloads, SFTP imports and exports, newest first: how far each has got, and how it ended (finished ones stay listed for 10 minutes). |  |
| `transfer_cancel` | advanced | Stop a running download, SFTP import or export. |  |
| `trash_list` | advanced | What's in a server's trash (deleted files, kept 7 days). |  |
| `trash_restore` | advanced | Put something from a server's trash back where it was. |  |
| `trash_purge` | advanced | Delete something from a server's trash for good. | yes |
| `trash_empty` | advanced | Delete everything in a server's trash for good. | yes |
| `backup_delete` | advanced | Delete one of a server's backups: everywhere, or only from some places (this computer, destinations). | yes |
| `addon_update` | advanced | Update an installed add-on to its newest version for the server's game version. |  |
| `addon_set_enabled` | advanced | Turn an installed add-on on or off (it stays installed). |  |
| `addon_remove` | core | Remove an installed add-on. | yes |
| `schedules_list` | core | A server's schedules: when each runs (a time, every few minutes, monthly, once, cron, or on start, crash or when empty), its steps (command, wait, warn, wait for empty, backup, restart, stop, start, update), whether it's on, when it runs next and how its last run went. |  |
| `schedule_templates` | core | Ready-made schedules for a server (nightly restart with a warning, backups every few hours, updates overnight, backup when everyone leaves…) to pass to schedule_save, and whether its game can announce and count players. |  |
| `schedule_preview` | advanced | What a schedule's timing means in words and its next runs, before saving it. |  |
| `schedule_save` | core | Add a schedule to a server, or change one (pass its id). |  |
| `schedule_set_enabled` | advanced | Turn a schedule on or off. |  |
| `schedule_delete` | advanced | Delete a schedule. | yes |
| `schedule_run` | advanced | Run a schedule's steps now. |  |
| `activity_list` | advanced | What happened to a server, newest first: starts, stops, crashes, installs, settings, backups, file and add-on changes, schedule runs. |  |
| `activity_export` | advanced | Export activity as JSON or CSV (newest first, up to 600 KiB): one server's, or every server's, optionally only since a time. |  |
| `share_log_preview` | core | The end of a server's log as share_log would upload it to mclo.gs (the last lines of logs/latest.log, or of the console for games without one), with passwords, tokens, IP addresses and the home folder hidden. |  |
| `share_log` | core | Upload a log share_log_preview showed to mclo.gs, exactly as shown, and return its link to paste where someone's helping. | yes |
| `apply_fix` | core | Apply the fix server_status's diagnosis suggests (more memory, another Java version, a free port, an add-on…). |  |
| `network_info` | network | How people reach a server: its address on this network, its ports, whether UPnP forwards them, and its playit.gg address. |  |
| `connection_test` | network | Test whether a running server can be reached from the internet at this network's public address. |  |
| `router_info` | network | The router's internet address (via UPnP), and whether the provider shares it (CGNAT), which stops port forwarding. |  |
| `playit_share` | network | Give a server a playit.gg address anyone on the internet can join, without port forwarding. | yes |
| `playit_unshare` | network | Stop sharing a server through playit.gg. |  |
| `network_check` | network | Check step by step why people might not be able to join: the server runs, answers on this computer and on the network, the firewall, the router and its forwards, the internet and playit.gg. |  |
| `port_check` | network | Whether a port is free for a server: not used by another Raptr server or another app. |  |
| `upnp_mappings` | network | The port forwards the router has (via UPnP): which go to this computer and which Raptr server each is for. |  |
| `upnp_forward` | network | Forward a running server's ports on the router now (via UPnP), without restarting it. | yes |
| `upnp_unforward` | network | Remove a server's port forwards from the router. |  |
| `domain_check` | network | The DNS records a domain needs to lead to a server (A or CNAME, and SRV for a port other than the default), and whether each is there. |  |
| `server_list_ping` | network | How a running Minecraft Java server looks in the multiplayer list: its description, players, version, icon and latency. |  |
| `activity_summary` | advanced | A server's recent days: uptime, starts, crashes, backups and the most players on, with how many activity entries there are of each kind. |  |
| `playit_account` | network | Whether a playit.gg account is linked to Raptr. |  |
| `container_engines` | advanced | The container engines on this computer that answer (Docker, Podman, OrbStack, Colima, Rancher Desktop…) and which one Raptr uses. |  |
| `doctor` | core | Raptr's checks: what could stop servers working on this computer (containers, Java, ports, the router, disk space), with fixes. |  |
| `github_status` | blueprints | Whether the machine is signed in to GitHub for blueprints and plugins in private repos, as whom, and when that ends. |  |
| `blueprint_servers` | blueprints | What a blueprint brings, before anything is made or linked: a raptr-blueprint.toml in a Git repo (or a folder on this computer) describing servers' files, plugins and settings. |  |
| `blueprint_link` | blueprints | Link a server to one of a blueprint's servers, so its files and plugins can sync from Git. | yes |
| `blueprint_unlink` | blueprints | Stop syncing a server from its blueprint. |  |
| `blueprint_status` | blueprints | Whether a server is linked to a blueprint, where, and its last sync. |  |
| `blueprint_preview` | blueprints | What syncing a linked server from its blueprint would change now: files added, updated or removed, plugin versions, files changed on the server since the last sync (kept unless taken), settings, databases it makes, links or unlinks (never deletes), and secrets still to fill in. |  |
| `blueprint_sync` | blueprints | Sync a linked server from its blueprint. | yes |
| `blueprint_save` | blueprints | Save a server as a blueprint in a new folder on this computer: what it runs, its plugins (pinned when Modrinth knows them, otherwise copied), its config files with passwords and tokens taken out as secrets, its linked databases (their details as templates, never their passwords), and the lock. | yes |
| `blueprint_releases` | blueprints | A linked server's syncs, newest first: commit, when, what changed and whether it worked (a failed one was undone). |  |
| `blueprint_pin` | blueprints | Pin a linked server to a commit (to roll back, or hold it at a release), or with no commit, have it follow its branch again. |  |
| `blueprint_promote` | blueprints | Pin a linked server to exactly what another server following the same blueprint last synced and started with (promote dev to production). |  |
| `blueprint_create` | blueprints | Make a blueprint's servers here (all of them, or the ones named): each linked to it, grouped under its name, with free ports, and synced once installed. | yes |
| `blueprint_network` | blueprints | The servers here following the same blueprint as this one (its network), in start order, with their state. |  |
| `blueprint_network_power` | blueprints | Start, stop, restart or sync every server of a blueprint's network, one at a time in start order (stop in reverse), each waiting for the one before; a restarting server's players wait on the network's fallback server. | yes |
| `blueprint_dev` | blueprints | Dev mode for a server linked to a blueprint in a folder on this computer: its plugins come from your own builds (their dev paths), and a change to them or the blueprint's files syncs by itself (restarting it when it runs). |  |
| `blueprint_settings` | blueprints | Change how a linked server syncs: before every start, what it does when its branch gets new commits (off, notify, or sync at the next start, for a trusted blueprint only), and which of the blueprint's profiles it uses (its memory, heap, JVM flags, variables and port change at the next sync). |  |
| `blueprint_trust` | blueprints | Trust a linked server's blueprint, or stop trusting it: a trusted blueprint can sync into a server on this computer (where its plugins run as the user) and sync new commits by itself. | yes |
<!-- end: tools -->

## Ask AI about a crash

When a server crashes, its page has **Ask AI**: it opens your AI assistant (Claude Code,
Codex, Gemini CLI or another installed one) in a terminal in the server's folder with the
crash already in its prompt. Pick which one under **AI assistant** in **Settings → Editors
& terminals**; otherwise Raptr uses the first one it finds. See [When a server crashes](/docs/running/crashes/).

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
