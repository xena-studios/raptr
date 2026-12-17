---
title: Uninstall Raptr
description: Remove Raptr from macOS, Windows or Linux, the app and the raptr command, keep or delete your servers, and unlink from Raptr Cloud.
---

Removing Raptr takes away everything it set up on your computer. Your servers, backups
and settings stay unless you choose to delete them, so you can install Raptr again later
and carry on.

## What Raptr leaves on a computer

| Thing | Where | Removed |
| --- | --- | --- |
| The `raptr` command (from `install.sh`) | `~/.local/bin/raptr`, or `/usr/local/bin/raptr` as root | Always |
| The `raptr` service (from `install.sh`) | macOS: `~/Library/LaunchAgents/dev.raptr.serve.plist` and `~/Library/Logs/raptr.log`. Linux: `~/.config/systemd/user/raptr.service` | Always |
| Opening at login | macOS: `~/Library/LaunchAgents/Raptr.plist`. Windows: the `Raptr` value in the Run key. Linux: `~/.config/autostart/Raptr.desktop` | Always |
| Raptr in your AI tools | The `raptr` entry in Claude Code, Codex, Cursor, VS Code, Windsurf, Zed and Gemini CLI settings (T3 Code uses Claude Code's and Codex's) | Always. Only Raptr's entry goes; the rest of each file stays as it was |
| The Raptr Cloud link and sign-in | `link.toml` and `cloud.toml` in the data folder | Always. Raptr Cloud is told when it can be reached |
| The app's window data and caches | Named `dev.raptr.desktop`, in your user's Library, AppData or `~/.local/share`, `~/.cache` and `~/.config` | Always |
| The data folder: servers, backups, settings, keys and logs | See [the data folder](#the-data-folder) | Only if you choose |
| The folder servers were moved to (**Settings → Storage**) | Wherever you picked | Only if you choose, and only Raptr's parts of it |
| Database and server containers, volumes and networks, and Raptr's images | Your container engine (Docker, OrbStack, Podman…) | Only if you choose, and only Raptr's |

The first time Raptr changed an AI tool's settings, it kept a copy of the original file
beside it (`<file>.raptr-backup`). Those copies stay; delete them if you don't need them.

## In the app

1. Open **Settings → About** and click **Remove Raptr from this computer…**.
2. Check the list of what goes. To delete your servers, backups and databases too, tick
   **Also delete my servers and backups**. It shows how much space that frees, and it
   can't be undone.
3. Click **Remove Raptr**. Running servers stop first, so they save.
4. Raptr says how to delete the app itself (below), then **Quit Raptr**.

Then delete the app:

- **macOS:** drag **Raptr** from Applications to the Trash.
- **Windows:** **Settings → Apps → Installed apps** (or **Apps & features**), find
  **Raptr** and choose **Uninstall**.
- **Linux:** installed from the `.deb`, run `sudo apt remove raptr`. An AppImage: delete
  the `.AppImage` file.

### Uninstalling on Windows without the app

Uninstalling Raptr from **Settings → Apps** also stops it opening at login and takes it
out of your AI tools, so nothing points at the deleted app. It never deletes your
servers: the uninstaller's **Delete the application data** box only clears the app's
window data. When it's done, it says where your servers still are.

## The `raptr` command and the service

On a machine where you ran the install script:

```sh
curl -fsSL https://raptr.dev/install.sh | sh -s -- --uninstall
```

or, with `raptr` still there:

```sh
raptr uninstall
```

It lists what it will remove and asks first. It stops `raptr serve` (and so your
servers, which save), unlinks the machine from Raptr Cloud, and removes the service, the
`raptr` command and Raptr's entries in your AI tools. Your data stays, and it prints
where.

- `--purge` also deletes the data folder, the folder servers were moved to, and Raptr's
  containers, database volumes and networks.
- `--yes` skips the question, for scripts.
- As root, `install.sh --uninstall --user raptr` removes Raptr from the user `raptr` that
  `--user raptr` made, and turns its lingering off. Delete the user afterwards with
  `sudo userdel -r raptr` if nothing else uses it.

On Linux, the install script turns on lingering for your user so `raptr serve` keeps
running after you log out. Removing Raptr leaves it on, as other services may need it;
`sudo loginctl disable-linger $USER` turns it off.

## The data folder

Your servers, backups, settings, keys and logs live here:

| System | Data folder |
| --- | --- |
| macOS | `~/Library/Application Support/Raptr` |
| Windows | `%LOCALAPPDATA%\Xena Studios\Raptr` |
| Linux | `~/.local/share/raptr` (`$XDG_DATA_HOME/raptr`) |

`RAPTR_HOME` puts it somewhere else. If you moved servers in **Settings → Storage**, the
servers, their backups and the trash are in the folder you picked, and the data folder
keeps settings, keys and logs. **Settings → About** shows the data folder;
**Settings → Storage** shows both.

## Removing your data later

If you kept your data and now want it gone, delete the data folder (and the folder
servers were moved to, if any). Raptr's database data lives in container volumes; to
remove those too:

```sh
docker ps -a --filter label=raptr.data          # Raptr's database containers
docker volume ls --filter label=raptr.data      # their data
docker ps -a --filter label=dev.raptr.server    # servers' containers
```

Remove them with `docker rm -f`, `docker volume rm` and `docker network rm`. Raptr's
images start with `ghcr.io/xena-studios/raptr-`.

## Raptr Cloud

Removing Raptr unlinks the machine and signs the computer out. When Raptr Cloud can't be
reached (or Raptr wasn't running), finish there:

- **Unlink a machine:** right-click it in the Raptr app's sidebar and choose
  **Unlink…**, or run `raptr unlink` on it.
- **Sign a computer out:** **Settings → Devices** at
  [cloud.raptr.dev](https://cloud.raptr.dev), then remove it.
- **Delete your account:** **Settings → Profile → Delete account…**. Your sign-ins,
  devices and personal organisation go for good, and your machines are unlinked. Servers
  keep running on them. Organisations you share stay with their other owners.
