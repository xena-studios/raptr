---
title: Files
description: Browse, edit, upload and download your server's files in Raptr's file manager, with a trash that keeps deleted files for 7 days.
---

The **Files** tab is your server's folder: worlds, config files, plugins and mods, logs.

## Getting around

- The folders on the left (**Hide the folders** if you need room).
- **Filter this folder** to find a file by name.
- Click a folder to open it, a file to edit it. Right-click (or the **⋯** on a row) for
  everything else.
- **File settings** switches to double-click, shows hidden files, wraps long lines and
  turns on **Save as you type**.

## Editing

Text files (`server.properties`, YAML and JSON configs, scripts) open in the built-in
editor. Save, and the change is written straight away. Most servers only read their
config files when they start, so restart the server afterwards. **F1** in the editor
lists every command with its keys.

Prefer your own editor? Right-click a file or folder and choose **Open in your editor**,
or **Open a terminal here** on a folder. Pick which editor and terminal in
**Settings → Editors & terminals**.

## Adding files

**New** at the top has:

- **File** and **Folder**, to make empty ones.
- **Add files from this computer…** (**Upload files…** on another machine). You can also
  drag files or folders from your computer onto the list.
- **Download from a link…** fetches a file straight into the folder, handy for a plugin
  or a world download.
- **Copy from another server (SFTP)…** copies files in from another host, with its
  address and a password or key.

## Moving, copying, archives

Right-click for **Rename…**, **Make a copy**, **Move to…**, **Copy path**,
**Download** or **Save a copy…**. On a `.zip` (or another archive), **Extract here**.
Select files and choose **Compress…** to pack them into one.

## The trash

**Move to trash** moves files to the trash, not off your disk. Open **Trash** (under the
folders) to **Restore** a file or delete it for good. Files in the trash are deleted for
good after **7 days**; **Empty the trash** clears it now.

## Safe by design

Raptr never reads or writes through a link a server placed in its folder that points
outside it, so a misbehaving server can't use Raptr to touch your other files.

Stop the server before you change world files: it may overwrite them while it runs. A
[backup](/docs/running/backups/) first is a good habit.
