# 0010: Databases

Status: accepted (2026-12-12); stages 1, 2 and 3 built, with MySQL 8.4 and MongoDB as well (note, 2026-12-17: the `databases` grants are not built; see "Remote and organisations")

## Context

Plugins and mods want a database as soon as there's more than one server, or a lot of
data: LuckPerms shared across a network, CoreProtect's block log, LiteBans, Plan, an
economy plugin, a Discord bot, a web map, a game's own API. Today people run MariaDB by
hand, paste passwords into five config files, and find out the database was never backed
up when they need it.

Pterodactyl's answer is "database hosts": an admin points the panel at a MySQL server
they run themselves, and the panel makes a database and user per server. That's too
little for Raptr's users (most don't have a MySQL server) and assumes an admin.

Raptr should run the database for you, wire it into the servers that use it, back it up,
and never lose it.

## Decision

Raptr runs **database hosts**: MariaDB first, then PostgreSQL and Valkey
(Redis-compatible), each in a container on the container engine game servers use
(decision 0008). A host holds **databases**, each with its own user and password. A
database is **linked** to the servers that use it: Raptr hands them the connection
details and can write them into known plugins' configs, moving the plugin's existing
data across. Backups, blueprints, the AI tools and (later) remote access cover them.

### Principles

1. **One click for the common case.** "New database" on a server's page is all most
   people do: Raptr makes a MariaDB host the first time, a database and user in it, links
   it, and shows what to put in the plugin's config (or puts it there). Hosts, engines and
   versions are there for those who want them, never in the way.
2. **Never lost.** Every host is dumped on a schedule from day one, before every
   update, delete and restore, and Raptr notices when a host's data has gone (a reset
   container engine) and offers the newest dump.
3. **Never exposed by default.** Hosts listen on 127.0.0.1 and on private container
   networks only. Admin users can't sign in from the network at all. Nothing is
   forwarded on the router or tunnelled. Opening one to the LAN or internet is a
   separate, explicit step with an allowlist and TLS.
4. **Least privilege.** Each database has its own user that can reach only it. Each
   container server can reach only the hosts it's linked to.
5. **The database is data, not the server.** Deleting a server unlinks its databases,
   never deletes them. Deleting a database or host takes a final dump first.
6. **Same habits as servers.** Hosts start, stop, show logs, back up, update safely and
   roll back the way game servers do, in the same places.

### What runs where

| | Native game server (on this computer) | Container game server |
| --- | --- | --- |
| Reaches the host at | `127.0.0.1:<port>` | `db-<host>:<engine port>` on that host's network |
| Port | Raptr's own range (13306+ MariaDB, 14306+ MySQL, 15432+, 16379+, 19017+ MongoDB), published on 127.0.0.1 only | not published for it |

- **Engines and versions.** MariaDB 11.4 LTS first (what Minecraft plugins want). Then
  PostgreSQL 17 and Valkey 8 (Valkey rather than Redis: same protocol, BSD licence).
  Official images, pinned by their multi-arch index digest in a versions table like the
  yolks', with the patch releases Raptr has tested. MySQL 8.4 and MongoDB only if asked
  for (MongoDB was: see "MongoDB" below). MariaDB starts with `utf8mb4` / `utf8mb4_unicode_ci` and the default
  authentication old Java drivers (bundled in plugins) understand; tested against the
  MySQL Connector/J and MariaDB Connector/J versions popular plugins ship.
- **MySQL 8.4 LTS** (as built, 2026-12-12), for plugins and apps that want MySQL itself.
  It runs as MariaDB does in every respect below, with MySQL's own clients (`mysql`,
  `mysqldump`) and SQL where they differ: `MYSQL_ROOT_HOST=localhost` and
  `MYSQL_ROOT_PASSWORD_FILE`, no binary log or X protocol, dumps with
  `--set-gtid-purged=OFF`, `ALTER INSTANCE RELOAD TLS`, connections ended by id (it has
  no `KILL USER`), and `CHECK TABLE` after an update (its image has no `mysqlcheck`).
  Its users sign in with `mysql_native_password`, turned back on with
  `--mysql-native-password=ON`: MySQL 8.4's default, `caching_sha2_password`, needs TLS
  or the server's RSA key ("Public Key Retrieval is not allowed"), and plugins'
  default settings connect without TLS (AdvancedBan's and LiteBans' `useSSL=false`)
  through old drivers (the server's MySQL Connector/J, LiteBans' 8.0.29). Native
  passwords work with every one of them; the live plugin test checks LuckPerms,
  CoreProtect, Plan and AdvancedBan against MySQL 8.4. Only the 8.4 line, so no major
  moves: 9.x drops `mysql_native_password`.
  Its client has no `--sandbox`: Raptr runs it with `--skip-commands` and
  `--skip-system-command` (only `delimiter`, which dumps need, and `\C` are left; `use`
  goes to the server as SQL), so
  `system`, `\!`, `source` and `tee` in an imported file or the SQL editor never run.
- **Networks.** Each host has its own container network (`raptr-db-<host>`), and a
  container server joins the networks of the hosts it's linked to, and no others. So an
  imported egg can't reach databases it wasn't given. Container servers keep publishing
  their own ports as now; the networks add only names (`db-<host>`). On rootless
  Podman, name lookup needs netavark with aardvark-dns: Raptr checks and says so.
- **Ports.** From Raptr's own range, not 3306/5432/6379, so a MySQL already on the
  computer (running now or started later, on 127.0.0.1 or 0.0.0.0) never clashes. The
  port is checked at every start; if it's taken, Raptr names what holds it, picks
  another, and rewrites connected plugins' files.
- **Storage.** A named volume per host (`raptr-db-<host>`), not a folder bind mount:
  bind mounts are slow for databases on macOS engines and break Postgres permissions on
  rootless Podman. The volume lives inside the container engine, so dumps are what's
  kept safe (below).
- **Limits.** Memory (default 512 MB for MariaDB and Postgres, 128 MB for Valkey, with
  engine settings sized to it), optional CPU share, max connections. Stops get 60
  seconds before a kill, not Docker's 10.
- **Valkey** has one keyspace per host, and its ACLs can't fence off numbered
  databases. So each Valkey database is its own small host.
- **Without a container engine** the Databases page explains it and offers the same
  setup help as container servers. No native database engine in this decision: MariaDB
  and Valkey have no official portable builds for macOS (an open question below).

### Starting and stopping with servers

A desktop isn't a data centre. A host starts when a linked server starts and stops a few
minutes after the last linked server stops; "Keep running" opts out, for a bot or website
that uses it too.

When a server with a linked database starts:

1. If the container engine isn't running, Raptr starts it where it can (OrbStack, Docker
   Desktop, Podman machine) and says so in the console.
2. It starts the host and waits for it to answer, up to 2 minutes, showing "Waiting for
   the LuckPerms database…".
3. If the engine or host doesn't come up, the server doesn't start, with the reason
   ("Docker isn't running, and LuckPerms' database needs it") and two buttons: try
   again, or "Start without it" for this start.

### Databases, users and links

- **Names.** A database made from a server is `<server>_<label>` (`survival_luckperms`);
  one made on a host is just its label. Labels are letters, digits and `_`.
- **Users.** Each database has one user with full rights on it and nothing else
  (MariaDB `GRANT ALL ON db.*`; Postgres the database's owner with `PUBLIC` revoked;
  Valkey its host's only user). A read-only user can be added later, for a dashboard.
- **Links.** A database can be linked to many servers (a network's LuckPerms), a server
  to up to 10 databases. Linking from another server is how a network shares one.
- **Orphans.** A database no server is linked to stays, marked "not used by any
  server", until deleted (with its final dump kept for 30 days).
- **What a linked server gets**, at every start:
  - Environment variables, named by the link's label: `LUCKPERMS_DB_HOST`,
    `LUCKPERMS_DB_PORT`, `…_DB_NAME`, `…_DB_USER`, `…_DB_PASSWORD`, `…_DATABASE_URL`
    (Valkey: `…_REDIS_HOST`, `…_REDIS_PORT`, `…_REDIS_PASSWORD`, `…_REDIS_URL`). A
    server's first database also gets the unprefixed `DB_HOST` … `DATABASE_URL`, except
    any the server's egg declares itself: an egg's own variables always win. The host and
    port are the right ones for how the server runs.
  - The same values in config templates: egg config files and blueprint templates can
    say `{{db.luckperms.host}}`, `{{db.luckperms.password}}`, …. A template naming a
    database the server isn't linked to stops the start with "Link a database called
    luckperms first" (templates already fail on unknown names). The `db.` prefix is
    Raptr's own and doesn't clash with Pterodactyl's `{{server.…}}` and `{{env.…}}`,
    which eggs' imports already translate.

### Connect a plugin

For plugins that keep their database settings in a file Raptr knows (LuckPerms first,
then CoreProtect, LiteBans, Plan, AdvancedBan, CMI), the server's Databases tab offers
"Use for LuckPerms":

1. **Check what's there.** If the plugin already has data in its own file storage (H2,
   SQLite), switching would start it empty. Raptr says so, and:
   - **LuckPerms:** moves it across with LuckPerms' own tools: `/lp export` while it
     still uses the file, switch, restart, `/lp import`.
   - **Plan:** its own `/plan db move sqlite mysql` (and `/plan accept`) with the
     database's details written but SQLite still picked, then switch and restart, as its
     wiki says.
   - **Others** without a migration Raptr can drive (CoreProtect's is Patreon-only,
     LiteBans' and CMI's give nothing to wait for, AdvancedBan has none): asks first
     (`start_empty`), keeps the old files, and links the plugin's own migration notes.

   A move replaces what's in the database, so it goes only into one no other server
   uses and with no tables yet, after a dump of its host ("Before moving …'s data").
2. **Write the settings** (storage type, address, database, user, password) and keep
   them in step: a new password or port is rewritten into the file.

As built (2026-12-12): each plugin lists the engines it works with and the keys that
differ for each. LuckPerms and LiteBans take MariaDB, MySQL and PostgreSQL
(`storage-method` / `sql.driver` written to match); CoreProtect, Plan, AdvancedBan and CMI
speak MySQL's protocol only, so MariaDB and MySQL. Only those are offered, and a
database of another engine is refused. A docker test (`tests/database_plugins.rs`, with
`RAPTR_PLUGIN_TESTS=1`) runs real Paper with LuckPerms, CoreProtect, Plan and AdvancedBan
against each engine, through "Use for …", including LuckPerms' and Plan's moves. It
found that LuckPerms adds `.json.gz` to an export's name, so Raptr asks for
`lp export raptr-move`.
LiteBans and CMI are paid, so theirs are checked against their documentation only.

The list is data (`plugins-db.yaml`: plugin, file, format, keys, how to tell it has local
data, its migration steps), like eggs, so adding one is a pull request without code.

### Passwords

- 32 random letters and digits, made by the engine, stored in
  `<data>/databases/secrets.json` (0600, sealed with a 0600 key file next to it; the OS
  keychain is an extra for later).
- **Admin users never leave the container**, and are set up so the network can't use
  them: MariaDB `MARIADB_ROOT_HOST=localhost` with a random root password; Postgres a
  `pg_hba.conf` that rejects `postgres` from any address; Valkey's `default` user off,
  with only the database's user. Raptr does admin work by running the engine's own
  client in the container (`exec`), passing SQL and passwords on stdin, never as
  command-line arguments (which `exec inspect` and process lists show). Initial
  passwords go in through `*_FILE` secrets, not environment variables.
- **Where a database's password does end up**, by design, because the plugin needs it:
  - the plugin config files Raptr writes, which are inside the server's folder and so in
    its backups;
  - a container server's environment, which `docker inspect` shows to anyone who can
    run Docker on this computer.

  Raptr remembers which files hold one. Save as blueprint and blueprint repos never
  contain them (rendered files are written to the server, never back into the repo).
  The AI tools' `read_file` shows those values as `‹password hidden›`.
- **Never** in `raptr.toml`, logs, the activity log, AI guides, error messages or the
  database's own dumps' names.
- Shown in the app on "Show password" and copied with one click; rotated with "New
  password" (linked servers get it at their next start, connected plugins' files are
  rewritten). For AI tools, `database_password` needs `"confirm": true`.

### Backups

- **Dumps, from stage 1.** `mariadb-dump --single-transaction --routines --triggers
  --events` (consistent for InnoDB, which every plugin uses; other tables are flagged),
  `pg_dump -Fc`, and for Valkey `BGSAVE` then `valkey-cli --rdb -` streamed out. Run in
  the host's container, stored in Raptr's backup store with the same chunking, retention
  and destinations as server backups.
- **One file per database** (as built, 2026-12-12): a MariaDB or MySQL host's backup
  holds a `db-<database>.sql.gz` each, so one database goes back alone without cutting
  a file apart (routines' bodies can hold any line, `-- Current Database:` too). An
  older backup's single `dump.sql.gz` is still read: whole for the host, and for one
  database only when its markers are the host's databases, each once, in the order
  Raptr dumps them; otherwise it's refused.
- **A host's own schedule**: daily by default, keep 7, and "Back up now". Always one
  before an update, a restore, a delete (kept 30 days) and a password-free export.
- **Lost data noticed.** Each host remembers its volume's identity. If the volume is gone
  (the engine was reset, or Settings → Containers switched to another engine), the host
  shows "Its data is gone" with the newest dump and "Restore it". `raptr doctor` checks
  the same.
- **With its servers** (stage 2): a server's backup includes dumps of its linked
  databases, so restoring a server can bring its data back to the same moment; restoring
  one database alone is a choice in the restore dialog, after a safety dump. Only a
  database still linked to that server, and the same one (not deleted and made again
  under its name), goes back; one shared with other servers isn't ticked to start with.
- **Import and export** (stage 2): run a `.sql` / `.sql.gz` (or Postgres dump) from a
  file, or export one, as a job with progress and cancel. The file runs as the
  database's own user, from a client running as `nobody` (MariaDB's with `--sandbox`,
  MySQL's with its own commands off, and no local files), so client commands in it (`\!`, `\copy`, `LOAD DATA LOCAL`)
  can't read the admin's sign-in files.

### Updates

Patch updates (11.4.x → 11.4.y) are offered like server builds: dump, update (MariaDB
upgrades its own files, `MARIADB_AUTO_UPGRADE`), start, check it answers and its tables
check clean, and roll back to the old image and the dump otherwise. Major versions
(MariaDB 11.4 → 11.8, Postgres 17 → 18) are a separate, explicit move: dump and restore
into a new volume, the old one kept 7 days for "Go back".

As built (stage 3): the versions table is `crates/raptr-core/src/databases/versions.json`
(per engine its lines, oldest first, the first being what new hosts get, and each line's
tested releases pinned by digest; only images out two weeks), and a host records the
exact image it runs. A patch update needs every linked server stopped (what they'd write
during it would be lost if it rolls back to the dump), dumps ("Before update to 11.4.14"), makes the
container again on the new image with the same volume, waits until it answers and checks
it (`mariadb-check` of every table; a query in each PostgreSQL database; Valkey `PING`
and `DBSIZE`); otherwise it goes back to the old image, and puts the dump back when the
new MariaDB had the volume (it may have upgraded its system tables) or the old release
doesn't check clean. A major move needs every linked server stopped: dump ("Before
moving to 11.8.9"), a new volume (`raptr-db-<scope>-<host>-<line>-<random>`), the new
version set up on it, the dump and the users with their passwords put in, a check, and
only then is it the host's; any failure leaves the host on its old, untouched volume, and
a move Raptr closed during is undone at the next launch. "Go back" dumps what's there
("Before going back to 11.4") and returns to the old volume and image; old volumes are
removed after 7 days, never one a host uses. Methods `db_host_updates`,
`db_host_update` (ask first), `db_host_go_back` (destructive); `raptr db update <host>
[--to <version>] [--yes]` and `raptr db go-back <host> --yes`. The weekly **Database
images** workflow checks every pinned digest is still there and flags newer patches.

### The app

- **Sidebar**: a "Databases" entry under the servers, with each host's state dot.
- **Databases page**: the hosts (engine and version, state, port, memory, databases,
  size), "New database host". A host's page: its databases (size, linked servers,
  connection details), console and logs, settings (memory, version, keep running),
  backups.
- **A server's Databases tab** (every server, Minecraft or not): its linked databases
  with connection details, the variable names it gets, Show password, New password,
  Use for a plugin, Unlink; "New database" and "Link an existing one".
- **Later: a browser.** Tables and rows (edit by primary key), structure, a SQL editor
  with streamed results and a timeout, running queries with Kill; a key browser for
  Valkey. Read-only users browse in a read-only transaction.

  As built (stage 3): a database's own page (Browse on its host's page and a server's
  Databases tab). Everything runs as the database's user or its read-only user, never
  an admin, through the engine's client in the container, run as `nobody` (never root:
  it can't read `/etc/raptr` or the TLS key) and signed in with a file in a folder only
  it can read, made for the run and removed after. MariaDB's client is sandboxed, MySQL's runs none of its own commands;
  `psql` gets each statement as its own `-c` argument, so its own commands (`\!`,
  `\copy`) and lexer never see the SQL. Results come in machine-readable form (`mariadb
  --xml --binary-as-hex`, `psql --csv` with a random NULL word and a line of Raptr's
  after each statement, `valkey-cli --json`), so NULL, the text `NULL`, tabs, line
  breaks and bytes come through exactly; values over 16 KB are cut, and results are
  read as they come, a page of each kept (see "Limits lifted" below). Queries are read-only unless allowed: they run as the database's read-only user
  (made, not shown, when it has none), so the engine's rights keep them from changing
  anything whatever their SQL says, in a read-only transaction too; statements that
  would leave it or reach outside the database (`COMMIT`, `SET … TRANSACTION`, `\…`,
  MariaDB's `use`/`source`) are refused before they run, for a clear message. 30
  seconds by default (the engine's own limit, and Raptr ends the connection, by the id
  the run printed first, and the client if it's still going), 500 rows of each result
  at a time. Rows are edited by primary key only. Running queries (and Kill) are those
  of the database's own and read-only users. Valkey's keys come a page at a time with
  `SCAN`; only strings are set here.

  **Read-only users** (`<user>_ro`): MariaDB and MySQL `SELECT, SHOW VIEW` on the database; a
  PostgreSQL role with `CONNECT`, `USAGE` on its user's schemas, `SELECT` on their tables
  and default privileges for tables made later (a removed one stays as a role that can't
  sign in, so older backups that grant it something still restore); a Valkey ACL user
  `-@all +@read -@write -@dangerous` on every key (read at once with `ACL LOAD`, no restart). Passwords
  sealed like the others (`reader:<database>`), made again after every restore. Methods:
  `database_tables`, `database_table`, `database_rows`, `database_row_save`
  (`ask_first`), `database_row_delete` (destructive), `database_query` (`ask_first` when
  `write`), `database_queries`, `database_query_kill` (`ask_first`), `database_keys`,
  `database_key`, `database_key_set` (`ask_first`), `database_key_delete` (destructive),
  `database_reader`, `database_reader_add`, `database_reader_password` (`ask_first`),
  `database_reader_rotate`, `database_reader_remove` (destructive). CLI: `raptr db query
  <db> "<sql>" [--write] [--reader]`.

### Blueprints

A blueprint can declare databases and link them, so a network's shared LuckPerms is one
block (decision 0009):

```toml
[databases.luckperms]
engine = "mariadb"

[servers.survival]
databases = ["luckperms"]
```

Linking or creating servers from it makes the host (or reuses the blueprint's), the
database and the links; templates and plugin connections fill in the rest. Passwords
never go in the repo.

As built (stage 2): `[databases.<label>]` takes `engine` (default `mariadb`; or `mysql`,
`postgres`, `valkey`) and
`plugins` (set up with "Use for …" when that's only writing their settings; a plugin with
data of its own is left to the Databases tab, and the preview says so). A server lists
them with `databases = [...]`, by label. The database is made once per blueprint
(`<blueprint>_<label>`) and remembered in each server's blueprint state, so its network
shares it; a server already using a database by that label keeps it. One that leaves the
blueprint is unlinked at the next sync, never deleted. Save as blueprint writes the
server's linked databases and turns their details into `{{db.<label>.…}}` (the files
plugins were connected in, and any file holding the password), and refuses to save if a
password is left anywhere.

### The engine, CLI and AI tools

- Protocol methods: `db_hosts_list`, `db_host_create`, `db_host_power`,
  `db_host_settings`, `db_host_delete` (confirm), `databases_list`,
  `database_create`, `database_delete` (confirm), `database_link`, `database_unlink`,
  `database_password` (confirm for AI tools), `database_password_rotate`,
  `database_use_for_plugin`, `database_backup`, `database_restore` (confirm); later
  `database_import`, `database_export`, `database_query` (read-only unless confirmed).
- CLI: `raptr db ls`, `raptr db create`, `raptr db shell <db>` (the engine's own client
  in the container, signed in as the database's user), `raptr db dump`.
- Events: host state, database changes, backup progress, like servers'.
- `raptr doctor`: hosts answer, data is where it should be, disks aren't full, nothing
  is published beyond 127.0.0.1 unless asked.

### Remote and organisations

The engine owns all of this, so a remote engine (release 2) has databases the same way.
Decision 0005 gains two grants: `databases` (see, create, link, back up) and
`databases.secrets` (show and rotate passwords; open to LAN or internet). The audit log
records database actions, never passwords or query text.

*Note, 2026-12-17:* the two grants weren't built for 0.1. Every database method needs
`admin` on the machine, so through Raptr Cloud only owners and admins work with
databases.

### Limits lifted (as built, after stage 3)

- **Results stream and page.** The SQL clients' output is read as it comes (`mariadb
  --quick`, `psql` with `FETCH_COUNT`), a page of each result kept and the rest
  counted, so memory is bounded by the page. Each result says where its rows start and
  how many it has; `database_query` takes a `page` (statement, result, offset): the
  same read-only SQL runs again up to that statement, skips to the offset and stops
  once the page is there. SQL run with changes allowed is never run twice, so it isn't
  paged. Tables page with `LIMIT`/`OFFSET` as before.
- **`DELIMITER` and dollar quotes.** The editor reads MariaDB's `DELIMITER` lines as its
  client does (procedures, functions and triggers) and sends each such statement with a
  random delimiter of its own; client commands stay refused. PostgreSQL's `$$ … $$` and
  `$tag$ … $tag$` bodies are one string. Imports go through the clients, which handle
  both.
- **Valkey's files.** Exported as a `.rdb` snapshot (`valkey-cli --rdb`, as its user, as
  `nobody`); imported in place of its data after a dump, once the file starts as a
  snapshot (`REDIS`/`VALKEY` and a version) and `valkey-check-rdb` (as `nobody`) reads it
  through; if the host doesn't come up on it, the dump goes back.
- **Valkey loses a second at most.** `appendonly yes`, `appendfsync everysec`,
  `aof-use-rdb-preamble yes`. A volume with only `dump.rdb` (hosts from before, or a
  backup or import just put there, marked `.raptr-load-rdb`) gets it as the base of a
  new append-only file at start, so no data is lost turning it on.
- **Valkey users change live.** New, rotated or removed read-only users and new
  passwords are a new users file read with `ACL LOAD` (database users may run only that
  of the admin commands; only Raptr writes the file). A host with no user yet, or
  started before, restarts as before.
- **Patch updates are journaled** (`patches` in `state.json`, from the dump until the
  end). One cut short is finished with its check, or its going back done again, at the
  next launch or before the host's next start: it never runs an unchecked image.
- **The internet address** (for hosts open to the internet) comes from api.ipify.org,
  icanhazip.com, ifconfig.me and Cloudflare's trace, asked in turn over IPv4 until two
  agree, with bare requests; not asked offline, and off with a setting.

### MongoDB

As built (asked for after stage 3): MongoDB is a fifth engine, `mongodb`, with
collections of documents instead of tables. Everything a host and a database do works
for it; what differs is below.

- **Image.** The official `mongo` image, 8.0 (8.0.38; 8.0.34 refuses to start on Linux
  6.19 and newer, SERVER-121912) and 9.0 for a major move, pinned by multi-arch index digest in the versions
  table like the others. Its licence is the SSPL (MariaDB's is the GPL, PostgreSQL's its
  own, Valkey's BSD); Raptr runs the image as published and doesn't bundle it.
- **Host.** Port 19017+ on this computer (27017 inside), 39017+ for other computers:
  ranges no other engine's search reaches (MariaDB 13306+, MySQL 14306+, PostgreSQL
  15432+, Valkey 16379+ and its TLS 17379+, each up to 1000 ports; other computers 33306+,
  34306+, 35432+ and 36379+, up to 100);
  512 MB by default, WiredTiger's cache half of what's left after 256 MB (at least its
  0.25 GB), `--maxConns` sized like MariaDB's connections, `--auth` always, 60 seconds to
  stop. No server-side JavaScript (`--noscripting`: `$where`, `$function`, `$accumulator`,
  mapReduce), so nothing, not even a read-only find, can run code or take more memory than
  the host has; existing hosts get it at their next start. Its volume holds `/data/db`.
- **Admin.** Not the image's `MONGO_INITDB_*` setup: Raptr makes `root` in `admin` itself,
  through MongoDB's localhost exception, the first time its own commands run in the
  container, then restricts it to signing in from inside the container
  (`authenticationRestrictions`, `clientSource` 127.0.0.1 and ::1), so the network can't
  use it. Its password is in a script `mongosh` loads (`/etc/raptr/root.js`) and a config
  file the database tools read (`/etc/raptr/tools.yaml`), both 0600 and root's. Raptr's
  admin work is JavaScript fed to `mongosh` on stdin, every value in it a JSON string
  (never code), and readiness is `db.adminCommand({ping: 1}).ok`. `mongosh` keeps no logs
  and sends no telemetry (`/etc/mongosh.conf`).
- **Databases and users.** Each database's user lives in that database, so `authSource`
  is the database itself, and has `readWrite` and `dbAdmin` on it and nothing else.
  Names `admin`, `local` and `config` are MongoDB's own (refused for MongoDB databases
  only). Sizes are `dbStats`' storage and index sizes. Deleting a database drops its
  users first (dropping a database leaves them).
- **Linked servers.** `…_DB_HOST`, `…_DB_PORT`, `…_DB_NAME`, `…_DB_USER`,
  `…_DB_PASSWORD`, `…_DATABASE_URL` and `…_MONGODB_URI`, the URL being
  `mongodb://user:password@host:port/<database>?authSource=<database>`; the same
  `{{db.<label>.*}}` templates and networks as the others. A server's first MongoDB
  database also gets `MONGODB_URI` unprefixed; the unprefixed `DB_*` and `DATABASE_URL`
  stay its first SQL database's, whatever order they were linked in.
- **Backups.** `mongodump --archive --gzip` of each database alone (its collections,
  indexes and views, never its users), a file per database as MariaDB's and MySQL's now
  are: `<database>.archive` in a host's backups and
  `.raptr-databases/<host>/<database>.archive` in a server's. Put back with
  `mongorestore --drop` after the database is dropped (its file read through first),
  with `--nsFrom '$db$.$coll$' --nsTo '<database>.$coll$'` so a dump goes into the
  database it's restored to whatever its name was, and never into `admin`, `local` or
  `config`; then the users with their saved passwords.
- **Import and export.** A mongodump archive (`.archive`, `.archive.gz`) goes in with
  `mongorestore` as the database's own user (its rights reach no other database), the
  archive's collections replacing those of the same name, from a client running as
  `nobody` signed in with a file made for the job; a collection's documents as extended
  JSON (`.json`, `.json.gz`: one per line or an array, the collection named after the
  file) with `mongoimport`. An export is a `.archive.gz`.
- **Browser.** A database's collections (and views), a page of documents as extended
  JSON (relaxed to read; canonical, every type exact, to edit), one document replaced,
  added or deleted by its `_id`, and finds: a filter, projection, sort and limit, or an
  aggregation pipeline. Finds always run as the database's read-only user (made, not
  shown, when it has none), so they can't change anything whatever they say; `$out` and
  `$merge` are refused before they run, for a clear message. What the person typed is
  only ever a JSON string given to `EJSON.parse` in Raptr's script, never JavaScript:
  shell syntax is refused ("write it as extended JSON"), and so are `$where`, `$function`,
  `$accumulator` and `$code` anywhere in it. A document is found by `{_id: {$eq: …}}`, so
  an `_id` that looks like an operator is only ever a value. Running operations (and Kill)
  are `$currentOp`'s for the database's two users. Methods `database_documents`,
  `database_document_save` (`ask_first`), `database_document_delete` (destructive),
  `database_find` (read-only); `database_tables` lists collections. CLI:
  `raptr db find <db> <collection> [<filter>] [--projection …] [--sort …] [--pipeline …]`.
  Finds page like the SQL editor's results: each says where its documents start and
  whether there are more, and `offset` asks for the next page (a find's `skip`, a
  pipeline's `$skip` before its `$limit`; finds are read-only, so running one again is
  safe).
- **Read-only users** (`<user>_ro`): a user in the database with its `read` role.
- **Updates.** A patch keeps the volume and its feature compatibility version; a major
  move (8.0 → 9.0) is the same dump-and-restore into a new volume as the others, so the
  new version starts at its own feature compatibility version and nothing needs
  `setFeatureCompatibilityVersion`. The check after either validates every collection and
  needs the feature compatibility version to be the host's version line. Patch updates
  are journaled like the others': one cut short is finished with that check (or rolled
  back) before the host next starts.
- **Other computers.** MongoDB has no STARTTLS and one port, so it runs with
  `--tlsMode preferTLS` (its certificate and key in one file): linked servers keep
  connecting in plain on that port, as with the other engines, and Raptr's forwarder
  passes a connection from another computer only if its first bytes are a TLS
  ClientHello record (`0x16 0x03`, handshake type 1) that `mongod` wouldn't take for a
  plaintext message (whose length can end in `0x16`; bytes 8 to 11, its `responseTo`,
  must not be 0 or -1), closing anything else (the protocol has no way to say why first). A new
  certificate is read with `rotateCertificates`.
- **Use for a plugin.** LuckPerms works with MongoDB too (`mongodb: { storage-method:
  MongoDB }` in its `engines` in `plugins-db.yaml`; it signs in to the database itself,
  as Raptr's users do). No other plugin does.
- **Not SQL.** No `DELIMITER` lines or run comments, no SQL editor: finds instead.

## Stages

1. **MariaDB for Minecraft.** MariaDB hosts (create, start, stop, delete, logs,
   settings, start with their servers, the engine-not-running path); per-host networks;
   databases, users and links; environment variables and `{{db.*}}` templates;
   passwords as above; dumps on a schedule and before every risky step, lost-data
   detection; Use for LuckPerms, with its data moved across; the Databases page and the
   server tab; protocol, CLI and AI tools.
   Tested by: a fake server linked natively and in a container getting the right host
   and port; a host on a taken port moving; the admin user refused from the network; a
   password never in logs, activity, guides or a saved blueprint; a deleted volume found
   and restored from its dump; LuckPerms' H2 data arriving in MariaDB.
2. **More engines and plugins, backups with servers, blueprints.** PostgreSQL and
   Valkey; CoreProtect, LiteBans, Plan, AdvancedBan, CMI; linked databases in server
   backups and restoring one alone; import and export; `[databases]` in blueprints.
3. **Browser, updates, reach.** The browser; patch and major updates with rollback;
   metrics and alerts (down, disk, connections); LAN or internet access with an
   allowlist and TLS (a per-host CA); read-only users; MySQL and MongoDB if wanted
   (MongoDB is built: see "MongoDB").

## Answers (2026-12-12)

1. A container engine is required for now; no native database engine.
2. MariaDB first, then PostgreSQL and Valkey; MySQL and MongoDB only if asked for.
3. Hosts start and stop with their servers, with "Keep running" to opt out.
4. Server backups include their linked databases by default (stage 2).
5. A "Databases" entry in the sidebar.
6. Windows: Docker Desktop and Podman first; Docker Engine inside WSL 2 later.

## Consequences

- Most people get a working, backed-up database without knowing what a host is; those
  who run networks get one shared database and no passwords in config repos.
- Databases need a container engine, like most non-Minecraft eggs.
- Container servers start joining container networks (only their hosts'), the first
  step to container servers reaching each other by name later (a proxy and its
  backends).
- The pinned database images join the yolks' release checks.
