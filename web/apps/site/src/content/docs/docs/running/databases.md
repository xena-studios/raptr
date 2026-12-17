---
title: Databases
description: Give plugins and mods a MariaDB, MySQL, PostgreSQL, Valkey or MongoDB database in one click, with backups, a browser and updates.
---

Some plugins and mods keep their data in a database: LuckPerms, CoreProtect, LiteBans,
Plan, many network plugins. Raptr runs the database for you, next to your servers.

A **database host** is one database engine, running in a container (so you need a
[container engine](/docs/library/), like Docker or OrbStack, in **Settings →
Containers**). It holds any
number of **databases**, each with its own user that can reach only that database.
Raptr picks the version, sets it up, backs it up and keeps it updated.

| Engine | For |
|---|---|
| **MariaDB** | Most Minecraft plugins (the default) |
| **MySQL** | Plugins that ask for MySQL by name |
| **PostgreSQL** | Apps and plugins that use Postgres |
| **Valkey** | A Redis-compatible cache and message bus, for networks |
| **MongoDB** | Plugins and bots that keep documents |

## Give a server a database

Open the server's **Databases** tab.

- **New database** makes one for this server, named after it. Pick the engine; the first
  time, Raptr sets up a MariaDB host (or the one you picked) for you.
- **Link an existing one** gives the server a database you already have.

The server gets each database's details from its next start: the address, port, name,
user and password as variables (`DB_HOST`, `DB_PORT`, `DB_NAME`, `DB_USER`,
`DB_PASSWORD`, `DATABASE_URL`, and the same with the database's own prefix, like
`LUCKPERMS_DB_HOST`). The tab lists them, with the password behind **Show password** and
**New password** to change it.

**Unlink** takes a database away from the server. The database itself stays.

### Use for a plugin

For plugins whose settings Raptr knows (LuckPerms, CoreProtect, LiteBans, Plan,
AdvancedBan and CMI), **Use for a plugin** writes the database's address, user and
password into the plugin's own config, and keeps them up to date. If the plugin already
has data in its own files, Raptr says what happens to it: some plugins' data is moved
across for you (the server restarts), and for others Raptr points to the plugin's own
tools.

## The Databases page

The **Databases** button at the bottom of the sidebar opens every host: its state,
version, port and memory, with **Restart** and **Stop**. **New database host** makes
another, say a PostgreSQL next to your MariaDB.

A host's page has:

- **Health:** uptime, CPU, memory, connections, data size and free disk, live while the
  page is open.
- **Databases:** each with its connection details, and:
  - **Browse:** tables and rows (or keys for Valkey, collections and documents for
    MongoDB), with filters, editing, and a box for SQL. Queries are read-only unless you
    say otherwise.
  - **Import…** a `.sql` or `.sql.gz` file (a mongodump archive for MongoDB, an `.rdb`
    snapshot for Valkey). Stop the servers using it first. Raptr backs the host up
    before, and puts it back if the import fails.
  - **Export…** saves that one database to a file, with no other databases, users or
    passwords in it.
  - **Restore…** puts one database back from a backup, leaving the others alone.
- **Version:** small updates install in place, backed up first and checked after; one
  that doesn't check clean is rolled back by itself. A move to a newer major version
  copies the data across and keeps the old data for 7 days, in case you want to go back.
- **Settings:** its memory, and **Keep running**. Off (the default), a host starts with
  the servers that use it and stops a few minutes after the last one does.
- **Access from other computers**, below.
- **Backups**, **Activity** and **Logs**.

## Backups

Every host is backed up once a day, and before every change that could lose data (an
import, an update, a restore). **Back up now** on its page makes one by hand.

A server's own backups can hold its databases too: turn on **Include its databases** in
its **Backups** tab, and restoring the backup can put them back with the files.

## Access from other computers

Off unless you open it. Servers on this computer, and the ones using a host's databases,
never need it: it's for an app or a server on another computer.

**Open to the local network…** or **Open to the internet…** lets in only the addresses
you list, on a port you pick, with TLS if you want it, and can forward the port on your
router (UPnP). The page shows how a client connects, and who was turned away lately. For
the internet, Raptr looks up your internet address so it can show the one to use
(**Settings → General → Look up this network's internet address**).

## Alerts

With a webhook set in **Settings → Alerts**, Raptr posts to Discord or Slack when a host
stops by itself, its disk is nearly full, its connections stay near the most it takes, or
a scheduled backup fails. Each can be turned off there. **Settings → Checks** also
checks each host.

## From a terminal and AI tools

```sh
raptr db                                   # your hosts and databases
raptr db create luckperms --server smp     # a database for a server
raptr db shell <database>                  # the engine's own shell
raptr db query <database> "SELECT 1"       # read-only unless --write
raptr db import <database> dump.sql
raptr db export <database> backup.sql
```

AI tools get the database tools when you turn on the **Databases** group in
**Settings → AI tools**. See the [command line](/docs/cli/) and
[AI tools](/docs/ai-tools/).
