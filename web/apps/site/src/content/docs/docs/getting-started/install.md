---
title: Install Raptr
description: Download and install Raptr on macOS (Apple Silicon or Intel), Windows or Linux, or install the raptr command on a server.
---

Raptr is one app for macOS, Windows and Linux. It's free, and nothing needs to be set up
first: Raptr downloads Java and each server itself.

Get the installer for your computer from the [download page](/download/).

:::caution[Windows and Linux are early]
The Windows and Linux builds are early: not yet tested on real machines. They should
work; if something doesn't, please
[open an issue](https://github.com/xena-studios/raptr/issues).
:::

## macOS

Raptr runs on macOS 12.3 (Monterey) or later, on Apple Silicon (M1 and newer) and Intel Macs. Pick
the `.dmg` that matches your Mac: if you're not sure, open the Apple menu → **About This Mac** and
look for "Chip: Apple M…" (Apple Silicon) or "Processor: Intel".

1. Open the `.dmg`.
2. Drag **Raptr** into **Applications**.
3. Open Raptr from Applications.

If macOS says Raptr can't be opened (or "Apple could not verify" it), the build you have
isn't signed by Apple yet. Press **Done**, then open **System Settings → Privacy &
Security**, scroll down to the message about Raptr and press **Open Anyway**. You only
need to do this once. (On macOS 15 and newer, right-click → **Open** no longer skips this.)

If macOS says Raptr "is damaged and can't be opened", it means the download is
quarantined, not broken. In Terminal, run
`xattr -cr /Applications/Raptr.app`, then open it again.

On Apple Silicon, a few servers are made only for Intel and need Rosetta. Raptr tells you
when; see [Apple Silicon](/docs/library/#apple-silicon).

## Windows

Early: not yet tested on real machines. Raptr runs on Windows 10 (version 1809 or later) and 11. Run the `.exe` installer. It installs just for you, so
it doesn't ask for an administrator.

If Windows SmartScreen says "Windows protected your PC", the build isn't signed yet.
Click **More info**, then **Run anyway**.

The first time a server starts, Windows Defender Firewall asks whether to let it on the
network. Allow it on **private networks** so friends on your Wi-Fi can join.

## Linux

Early: not yet tested on real machines. Raptr runs on 64-bit (x64) Linux with X11 or Wayland and WebKitGTK 4.1: Ubuntu 22.04,
Debian 12, Fedora 38 or anything newer.

- **Debian, Ubuntu and friends:** install the `.deb`, for example
  `sudo apt install ./raptr-linux-x64.deb` (use the file name you downloaded). It pulls in
  the libraries it needs.
- **Anything else:** use the `.AppImage`. Make it executable (`chmod +x raptr-linux-x64.AppImage`)
  and run it. It needs `libfuse2`; without it, run it with `--appimage-extract-and-run`.

Steam games need 32-bit libraries for SteamCMD: on Debian or Ubuntu,
`sudo apt install lib32gcc-s1`.

## On a server, with no screen

To run Raptr on a Linux machine (or a Mac) you reach over SSH, install just the `raptr`
command:

```sh
curl -fsSL https://raptr.dev/install.sh | sh
```

It installs `raptr` and starts `raptr serve` as a service that comes back with the
machine, so there's nothing else to run. Signed in as root on Linux, add `--user raptr`
(`curl -fsSL https://raptr.dev/install.sh | sh -s -- --user raptr`) to set it up for a
user of its own. See [Running headless](/docs/headless/).

Or let the app do it: [add the machine](/docs/other-machines/) in **Settings → Machines**
and Raptr offers to install itself there.

## Removing Raptr

See [Uninstall Raptr](/docs/uninstall/).

## Next

[Make your first server](/docs/getting-started/first-server/).
