---
title: Files
description: Browse, edit, upload and download your server's files in Raptr's file manager, with a trash that keeps deleted files for 7 days.
---

The **Files** tab is your server's folder: worlds, config files, plugins and mods, logs.

## Getting around

- The folder tree on the left (hide it with **Hide the folder tree** if you need room).
- **Search this folder** to find a file by name.
- Double-click a folder to open it, a file to edit it.

## Editing

Text files (`server.properties`, YAML and JSON configs, scripts) open in the built-in
editor. Save, and the change is written straight away. Most servers only read their
config files when they start, so restart the server afterwards.

Prefer your own editor? Right-click a file or folder and choose **Open in…** or
**Open with…**: Raptr finds Zed, VS Code, Cursor, Windsurf, VSCodium, Sublime Text,
IntelliJ IDEA, Nova, Notepad++, T3 Code, terminal editors and terminals on your computer.
Pick your favourites in **Settings → Editors & terminals**.

## Adding files

- Drag files or folders from your computer onto the list (**Drop files or folders
  here**), or use **Upload files…**.
- **Download from URL…** fetches a file straight into the folder, handy for a plugin
  or a world download.
- **New file…** and **New folder…** make empty ones.

## Archives

Right-click a `.zip` (or another archive) and choose **Extract here**. Select files and
choose **Compress** to pack them into one.

## The trash

Deleting moves files to the trash, not off your disk. Open the trash to **Put it back**
or delete a file for good. Files in the trash are deleted for good after **7 days**;
**EMPTY TRASH** clears it now.

## Safe by design

Raptr never reads or writes through a link a server placed in its folder that points
outside it, so a misbehaving server can't use Raptr to touch your other files.

Stop the server before you change world files: it may overwrite them while it runs. A
[backup](/docs/running/backups/) first is a good habit.
