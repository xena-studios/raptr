---
title: Backups
description: Incremental, deduplicated backups of your server that you can browse and restore a single file from, made by hand or on a schedule.
---

Raptr backs up a server's whole folder: worlds, configs, plugins and mods.

## How they work

Backups are **incremental and deduplicated**: a file that hasn't changed since the last
backup isn't stored again, and everything is compressed (zstd). So frequent backups cost
little disk space, and each one is still a complete snapshot you can restore on its own.

## Making one

Open the **Backups** tab and click **BACK UP NOW**. A server can be running while you
back it up; for Minecraft, Raptr tells the server to save first so the world on disk is
up to date.

## Automatic backups

Click **BACK UP AUTOMATICALLY** to add the **Automatic backup** schedule (every 6 hours;
change it in [Schedules](/docs/running/schedules/)). The **Daily restart** schedule also
backs up before it restarts.

Raptr keeps the newest **10** automatic backups and deletes older ones; change the number
on the **Backups** tab. Backups you make by hand are never deleted automatically.

Raptr also backs up before risky changes, like moving a server to another version.

## Restoring

Stop the server first.

- **Everything:** click **RESTORE** on a backup to put the whole server back as it was.
- **Just some files:** open a backup to browse it like a folder, search it, tick the
  files or folders you want, and click **RESTORE SELECTED**. Handy for getting back one
  player's data or a config you broke.

## Where backups live

In Raptr's data folder, next to (not inside) the server's folder, so deleting a server's
files doesn't take its backups with it. They're on the same disk, though: for real
safety, copy important worlds somewhere else now and then too.
