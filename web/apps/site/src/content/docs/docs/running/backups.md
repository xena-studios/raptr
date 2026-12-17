---
title: Backups
description: Small, incremental backups of your server on a schedule, copied to a drive or S3 storage, with whole or single-file restores.
---

Raptr backs up a server's saves and settings: for Minecraft, the whole folder (worlds,
configs, plugins and mods). For games Steam installs, it leaves out the game's own files,
which a reinstall puts back, and says so on the **Backups** tab.

## How they work

Backups are **incremental and deduplicated**: a file that hasn't changed since the last
backup isn't stored again, and everything is compressed. So frequent backups cost little
disk space, and each one is still a complete copy you can restore on its own.

## Making one

Open the **Backups** tab and click **Back up now**. The arrow next to it has **Back up
with a note…**, so it's easy to find again. A server can be running while you back it
up; for Minecraft, Raptr tells the server to save first so the world on disk is up to
date.

Raptr also backs up before risky changes: an update, a version change, a world reset or
a restore.

## Automatic backups

Click **Schedule** on the **Backups** tab. Turn on **Back up automatically** and pick how
often: every hour, 2, 3, 6 or 12 hours, or once a day. The tab then says when the next
one is.

The same dialog sets what this computer keeps. By default that's the newest 6 automatic
backups, plus the newest from each of the last 7 days and each of the last 4 weeks
(about 4 weeks back). **Just the latest**, **Long history** or **Your own** numbers change
it. Older automatic backups are deleted; **backups you make yourself are never deleted
for you**.

A [schedule](/docs/running/schedules/) can back up too, for example before a nightly
restart.

## Databases

If the server has [databases](/docs/running/databases/), **Include its databases** puts
them in each backup, so a restore can put them back as well.

## Destinations: a copy somewhere else

Backups on this computer don't survive it failing, being lost or wiped. A destination is
a second place backups are copied to:

- **A folder:** an external drive, a NAS, or a folder that syncs (iCloud Drive, Dropbox).
- **S3 storage:** **Backblaze B2**, **Cloudflare R2**, **Amazon S3**, **Wasabi**, or
  **Other S3-compatible** (MinIO, Garage, a NAS's S3 service). You give it a bucket and an
  access key; Raptr shows where to make them.

Add one in **Settings → Backups → Add a destination**, or from a server's **Backups** tab
(**Add a destination**). **Check it works** tests it before you save. Turn on **Encrypt
backups with a password** so nobody with access to the folder or bucket can read them.
Keep that password somewhere safe: without it, nobody can open those backups, Raptr
included.

Then, on each server's **Backups** tab, click **Copy backups here** under the destination.
Raptr copies each new backup there after it's made, and only the changed pieces travel.
Each destination keeps its own history, longer than this computer by default: the newest
3, plus one a day for 14 days, one a week for 8 weeks and one a month for 6 months.
**What to keep there…** in its **⋯** menu changes that, and **Stop copying here** stops
(backups already there stay).

Several computers can share one destination: each keeps its backups in its own folder
there, `<machine-id>/<server-id>`, so they never mix.

## Restoring

Stop the server first. Raptr backs up the current files before a restore, so you can
undo it.

- **Everything:** click **Restore** on a backup. A backup that's only at a destination is
  downloaded first. If it holds databases, you choose whether to put them back too.
- **Just some files:** click **Files** on a backup to browse it like a folder, tick the
  files or folders you want, and put them back. Handy for one player's data or a config
  you broke. What's there now goes to the server's trash.

The list shows where each backup is (**This computer**, or a destination's name). A
backup's **⋯** menu can add a note, copy it to another destination, or delete it.

## Where backups live

In the servers folder (**Settings → Storage**), next to (not inside) each server's
folder, so deleting a server's files doesn't take its backups with it. See
[Where Raptr keeps things](/docs/data-folder/).
