---
title: Move a server to another computer
description: Take a Raptr server, with its worlds, plugins and settings, to another computer or machine, and pick it up there.
---

A Raptr server is a folder: its worlds, configs, plugins and mods. Moving it means
getting that folder to the other computer and letting Raptr there take it over.

A Minecraft server can keep running: Raptr pauses saving while it exports. Stop any other
server first, so nothing changes while it's copied.

## Export, then import

1. On the old computer, open the server's **⋯** menu and choose **Export server…** (it's
   also in the server's **Settings → Storage**). Raptr saves the server as one `.zip`,
   with its settings, and shows the progress.
2. Get the file to the other computer (a USB stick, a shared folder, a cloud drive).
3. On the other computer, open **New server → Import**, pick the `.zip` under **A
   server**, and **Import**. Raptr works out what it is and sets it up.

For a machine you manage over SSH or through Raptr Cloud, **Import** offers **Upload a
server (.zip)** instead: Raptr uploads the file to that machine and sets it up there.

## Or copy the folder yourself

This works with any version of Raptr:

1. Open the server's **Settings** tab and click **Show in Finder** (or Explorer, or your
   file manager) next to **Folder**.
2. Copy that folder to the other computer, or zip it first.
3. There, **New server → Import**, and pick the folder or the archive.

Raptr copies the files in and leaves the original alone. Delete the old server once the
new one runs.

## What comes along, and what doesn't

- **Comes along:** everything in the server's folder: worlds, configs, plugins, mods and
  datapacks.
- **Check on the new computer:** its schedules and automatic backups, sharing online
  (playit.gg is linked once per computer), and its address, which changes with the
  computer: tell your players.
- **Stays behind:** its backups, and the databases it uses. Export a database from its
  **Databases** tab with **Export…** and bring it in with **Import…** on the new one (see
  [Databases](/docs/running/databases/)).

## For servers you rebuild often

To keep a server's setup in Git and make the same server on any machine, use a
[blueprint](/docs/blueprints/): **Settings → Blueprint → Save as blueprint** on the old
one, then **Link a blueprint** on a new server. A blueprint carries files, plugins and
settings, not worlds.

## Bringing servers from somewhere else

Servers from other apps, hosting companies and Pterodactyl backups import the same way:
see [Import a server](/docs/getting-started/import/).
