---
title: Troubleshooting
description: Fixes for the common problems, from Java and ports to containers, Apple Silicon, firewalls and players who can't connect.
---

## Start with the checks

In the app, **Settings → Checks** looks at containers, Java, the router, ports and disk
space (and your database hosts, if you have any), and says how to fix anything that's
wrong. Nothing there changes anything. From a terminal:

```sh
raptr doctor
```

It checks your data folder, Java, Rosetta (on Apple Silicon Macs), containers, your
network and your router.

## Java

You don't need to install Java. Raptr downloads the right version (Eclipse Temurin, or Azul Zulu where
Temurin has no build for your computer, like Java 8 on Apple Silicon) for each
Minecraft server the first time it starts, and keeps it for next time.

If a server says it needs a different Java (for example after you changed its version,
or added a mod built for a newer one), Raptr offers **Use Java N**. You can also pick
the Java version in the server's **Settings**, under **Java and the server list**.

## "Port already in use"

Another program, or another server, is using the port. Raptr checks before starting and
tells you, with **Use a free port**. Or stop the other server, or give this one another
port: in the server's **Network** tab under **Ports**, or **Settings → Game settings →
Port** (stop the server first). For Minecraft, 25566 instead of 25565. Remember to tell
your friends the new address.

## No container engine is running

Servers that run in a container need a container engine. If Raptr says it can't find one:

- **macOS and Windows:** open OrbStack, Docker Desktop, Podman Desktop, Colima or Rancher
  Desktop and wait for it to finish starting, then try again.
- **Linux, Docker:** `sudo systemctl start docker`, and make sure your user can use it
  (`sudo usermod -aG docker $USER`, then log out and in).
- **Linux, Podman:** turn on its API socket: `systemctl --user enable --now podman.socket`.
- Using a different engine or socket? Set `DOCKER_HOST`, or switch Docker context.

**Settings → Containers** lists the engines Raptr can reach, with **Look again** and
**Use this one**. From a terminal, `raptr containers` does the same.

## Apple Silicon

- **"Needs Rosetta":** some servers (and Java 8, for old Minecraft versions) are made only
  for Intel. Run `softwareupdate --install-rosetta` once.
- **Steam games say "Not on Apple Silicon":** SteamCMD, which installs them, is a 32-bit
  Intel program that emulation on Apple chips can't run, so Raptr won't make them on an
  Apple Silicon Mac. Host them on an Intel/AMD or Linux machine, for example with
  [`raptr serve`](/docs/headless/). See [Apple Silicon](/docs/library/#apple-silicon).

## Windows firewall

The first time a server starts, Windows asks whether to allow it on the network. If you
said no (or nobody on your network can join), **Check the connection** in the server's
**Network** tab finds it and offers **Open Firewall settings**. There, under **Allow an
app through firewall**, allow Raptr and Java on **Private** networks.

## Linux

- **The AppImage won't start:** install `libfuse2` (`sudo apt install libfuse2`), or run
  it with `--appimage-extract-and-run`.
- **Steam games fail to install:** SteamCMD needs 32-bit libraries:
  `sudo apt install lib32gcc-s1`.
- **No window, or a blank one:** Raptr draws its window with WebKitGTK 4.1
  (`libwebkit2gtk-4.1-0` on Debian and Ubuntu). The `.deb` installs it; with the AppImage,
  install it yourself. On some NVIDIA drivers, starting Raptr with
  `WEBKIT_DISABLE_DMABUF_RENDERER=1` fixes a blank window.
- **No icon in the panel:** Raptr's tray icon needs a desktop with tray support (KDE,
  Cinnamon, XFCE; on GNOME, the AppIndicator extension). Without one, Raptr runs without
  a tray icon, and closing the window quits it (and stops your servers). To keep servers
  running with no window, use [`raptr serve`](/docs/headless/).

## Players can't connect

Start with **Check the connection** in the server's **Network** tab: it tests the
server, this computer's firewall, your router and the internet, in that order. Then:

1. **Is it running?** The state must be `[ RUNNING ]`, not `[ STARTING ]`.
2. **Same version?** Minecraft players need the same game version as the server (or a
   server with a plugin like ViaVersion). Modded servers need the same mods.
3. **Right address?** Copy it from the top of the server's page or its **Network** tab,
   including the port when there is one.
4. **On your network:** check the firewall (above) and that they're on the same network
   (not a guest Wi-Fi).
5. **From the internet:** use [playit.gg or your router](/docs/sharing-online/). If your
   provider uses CGNAT, port forwarding can't work; playit.gg can.
6. **Java vs Bedrock:** Bedrock players (phones, consoles) can't join a Java server
   without a bridge like Geyser.

## A server crashes

Raptr says why at the top of the server's page, with a one-press fix where there is one
(more memory, the right Java, a missing mod, a free port), and **Ask AI** hands the
crash to your AI assistant. See [When a server crashes](/docs/running/crashes/). **Share
log** gives you a link to send to whoever's helping.

## Where the logs are

- A server's own logs are in its folder (for Minecraft, `logs/latest.log`), in the
  **Files** tab.
- Raptr's own log is in the `logs` folder of its data folder, one file a day, the last 7
  kept. **Settings → About** shows where the data folder is; see
  [Where Raptr keeps things](/docs/data-folder/).

## Still stuck?

[Open an issue on GitHub](https://github.com/xena-studios/raptr/issues) with what you
did, what happened, and the output of `raptr doctor`.
