---
title: Where Raptr keeps things
description: Raptr's data folder on macOS, Windows and Linux, what's in it, and how to keep your servers on another drive.
---

Everything Raptr makes lives in one folder, its **data folder**: your servers, their
backups, settings, keys and logs. **Settings → About** and `raptr doctor` show where it is.

## Where it is

| System | Data folder |
|---|---|
| macOS | `~/Library/Application Support/Raptr` |
| Windows | `%LOCALAPPDATA%\Xena Studios\Raptr` |
| Linux | `~/.local/share/raptr` (or `$XDG_DATA_HOME/raptr`) |

Set `RAPTR_HOME` to put it anywhere else. The app, the `raptr` command and `raptr serve`
all read it, so they always agree.

On Windows, the app itself is installed in `%LOCALAPPDATA%\Raptr`. That's a different
folder from the data folder: removing or reinstalling the app doesn't touch your servers.

The data folder is private to your user: Raptr makes it readable only by you, and closes
it again if something opened it to others.

## What's in it

| | |
|---|---|
| `servers/` | One folder per server: its worlds, configs, plugins and mods |
| `backups/` | Each server's backups, next to (not inside) its folder |
| `trash/` | Files you deleted, kept for 7 days |
| `settings.toml` | The app's settings |
| `logs/` | Raptr's own log, one file a day, the last 7 kept |
| `crashes/` | Reports from when Raptr itself closed unexpectedly |
| `runtimes/` | The Java versions and SteamCMD Raptr downloaded |
| `databases/` | Your database hosts' settings and sealed passwords |
| `version.toml` | The folder's format version |

There's more (keys for Raptr Cloud and your machines, blueprint state, caches);
[docs/ARCHITECTURE.md](https://github.com/xena-studios/raptr/blob/main/docs/ARCHITECTURE.md#the-data-folder)
lists all of it. Leave the files alone while Raptr runs, apart from what's inside a
server's own folder.

### Versions and updates

`version.toml` says which format the folder is in. When a new Raptr needs a change, it
updates the folder by itself the first time it opens, one step at a time, before
anything else. An older Raptr won't open a folder a newer one has updated: it says so
instead of guessing. So update rather than go back to an older version.

## Keep servers on another drive

Big worlds, modpacks and backups add up. To keep them on another disk (an external drive,
a second SSD), open **Settings → Storage**:

1. Under **Servers folder**, click **Change…** and pick an empty folder on the other
   drive.
2. Confirm **Move**. Running servers stop while everything is copied and checked, then
   start again. The old copy is removed once the new one is in place.

This moves your **servers, their backups and the trash**. Settings, keys, secrets and
logs stay in the data folder. **Move back to the data folder** undoes it the same way.
If a move is cut short (Raptr quits, the power goes), the next start undoes it: the old
copy was never touched.

Keep the drive connected while Raptr runs. If it's missing when Raptr opens, Raptr says
so instead of making empty servers.

## On a server without a screen

`raptr serve` uses the same data folder as the app would for that user: on Linux,
`~/.local/share/raptr` of the user it runs as (`raptr`, if the app set it up for you as
root). See [Running headless](/docs/headless/).

## Removing Raptr

Removing the app leaves the data folder, so your servers are still there if you install
Raptr again. To remove everything, see [Uninstall Raptr](/docs/uninstall/).
