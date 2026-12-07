---
title: Updates and crash reports
description: How Raptr updates itself, the stable and beta channels, and the crash reports it keeps on your computer.
---

## Updates

Raptr looks for a new version when it opens and every 12 hours, with one request to
GitHub. When there is one, the sidebar, **Settings → About** and the menu bar icon say
so ("Update to 1.0.1"). Nothing installs until you press **Update**.

**Settings → Updates** has the switches:

- **Check for updates** (on by default). Off, Raptr never asks; **Check now** still works.
- **Channel**: **Stable** gets finished releases; **Beta** also gets prereleases, sooner.

### What Update does

1. Downloads the file for your system and checks it: the release's `latest.json` is
   signed by the Raptr project (minisign), and the file must match the SHA-256 in it.
   A file that doesn't match is thrown away.
2. Stops your running servers so they save their worlds. Raptr runs them, so they
   can't keep going while it's replaced.
3. Installs and opens again, and starts the servers it stopped.

| Installed from | How it updates |
| --- | --- |
| macOS `.dmg` | The new `Raptr.app` replaces the old one in one step, then opens. |
| Windows installer | The installer runs with a progress bar and opens Raptr when done. |
| Linux AppImage | The AppImage file is replaced, then opens. |
| Linux `.deb` | Opens the download page: installing a `.deb` needs `sudo`. |

If Raptr can't write to the folder it's installed in, or a release isn't signed,
**Update** opens the release page to download it yourself.

## Crash reports

If Raptr (or `raptr serve`) closes unexpectedly, it writes a report to the `crashes`
folder in its data folder: the version, your OS, where it failed, and the last log
lines. Passwords, tokens, webhook addresses and your home folder's path are hidden.

The next time it opens, the sidebar says **Raptr closed unexpectedly** with **Copy
report** and **Dismiss**. `raptr serve` prints where the report is.

**Settings → About → Copy report** copies the version, OS, settings (without the
webhook), your servers, recent log lines and the last crash. **Open an issue** copies it
and opens a new GitHub issue to paste it into.

Raptr never sends reports or usage data anywhere.
