---
title: Updates and crash reports
description: How Raptr updates itself, the stable and beta channels, and the crash reports it keeps on your computer.
---

## Updates

Raptr looks for a new version when it opens and twice a day, with one request to
GitHub. Nothing about you is sent. When there is one, the sidebar says so ("Update to
Raptr 0.1.1"). Nothing installs until you press it.

**Settings → General → Updates** has the switches:

- **Check for new versions of Raptr** (on by default). Off, Raptr never asks; **Check
  now** still works.
- **Channel**: **Stable** gets finished releases; **Beta** also gets prereleases, sooner,
  and sometimes new bugs.

### What updating does

1. Downloads the new version and checks its signature: every release is signed by the
   Raptr project, and a download that doesn't match is thrown away.
2. Stops your running servers so they save their worlds. Raptr runs them, so they
   can't keep going while it's replaced.
3. Installs, opens again, and starts the servers it stopped.

| Installed from | How it updates |
| --- | --- |
| macOS `.dmg` | The new `Raptr.app` replaces the old one, then opens. |
| Windows installer | The installer runs and opens Raptr when it's done. |
| Linux AppImage | The AppImage file is replaced, then opens. |
| Linux `.deb` | The new `.deb` installs (your password is asked for, as for any package), then Raptr opens. |

A copy of Raptr you built yourself can't update itself; it says so and points to the
releases.

`raptr serve` on a server updates with `raptr update`. For your other machines, see
[Your servers on another machine](/docs/other-machines/#updates). For your game servers'
own updates, see [Server updates](/docs/running/updates/).

## Crash reports

If Raptr (or `raptr serve`) closes unexpectedly, it writes a report to the `crashes`
folder in its [data folder](/docs/data-folder/): the version, your OS, where it failed,
and the last log lines. Passwords, tokens, webhook addresses and your home folder's path
are hidden.

The next time it opens, a notice at the top says Raptr closed unexpectedly, with **Copy
report** and a way to dismiss it. `raptr serve` prints where the report is.

**Settings → About → Copy the last crash report** copies the newest one again, to paste
into a [GitHub issue](https://github.com/xena-studios/raptr/issues).

Raptr never sends reports or usage data anywhere.
