---
title: The server library
description: Raptr's library has 350+ games and apps. What runs on your computer, what runs in a container, and what runs on Apple Silicon.
---

**New server** opens Raptr's library: 350+ games and apps, Minecraft first, sorted into
Minecraft, Games, Voice, Apps and Other, with ready-made presets at the top. Search for
anything, pick a version, and Raptr downloads it and everything it needs.

## Two ways a server runs

Every game and app in the library can run in a **container**, the way a Pterodactyl
panel would run it (the library uses Pterodactyl's format, so it's compatible both ways).
The games people host most also run **on your computer**, as a normal program, with
nothing else to install.

### On your computer

Raptr downloads the server and, for Minecraft, the right Java (Eclipse Temurin, or Azul Zulu where
Temurin has no build for your computer) itself.

- **Minecraft Java:** Paper, Purpur, Folia, Fabric, Forge, NeoForge, Vanilla and the
  Velocity proxy, plus servers from [Modrinth modpacks](/docs/running/addons/#modpacks).
- **Minecraft Bedrock**
- **Terraria**
- **Steam games:** Valheim, Palworld, Satisfactory, Project Zomboid and Rust, downloaded
  through SteamCMD.

Everything else is marked **Container** in the library. When a game runs both ways,
**Run in** (under **Advanced** when you make the server) picks: **Automatic** (on your
computer), **This computer** or **A container**. Turn on **Prefer containers** in
**Settings → Containers** to make containers the automatic choice.

### In a container

Everything else runs in a container: Minecraft proxies, forks and Bedrock servers,
Steam games, other games, voice chat (TeamSpeak, Mumble), apps and services (Uptime Kuma,
ntfy and many more) and language runtimes (Node.js, Python, Go).

Each server gets its own container, so you need a container engine running:

- **macOS:** OrbStack, Docker Desktop, Podman Desktop, Colima or Rancher Desktop
- **Windows:** Docker Desktop, Podman Desktop or Rancher Desktop
- **Linux:** Podman, Docker Engine, Docker Desktop, Colima or Rancher Desktop

Raptr finds them itself (or uses `DOCKER_HOST` and your Docker context). If you have more
than one, pick which in **Settings → Containers** (or `raptr containers use podman`). If
none is installed, Raptr suggests one for your system.

Containers are locked down: they don't run as root and only see their own server's
folder.

### Bring your own

- **New server** → **Import** → **An egg** turns any Pterodactyl or Pelican egg (JSON or
  YAML) into a server type. It runs in a container, unchanged. From a terminal:
  `raptr egg import egg-something.json`.
- Anything in the library exports back out as Pterodactyl JSON (`raptr egg export`), so it
  works on a Pterodactyl or Pelican panel too. See
  [Pterodactyl eggs](/docs/eggs/).

## What runs where

| | macOS | Windows | Linux (x64) |
|---|---|---|---|
| Minecraft Java (Paper, Fabric, Forge, …) | Yes | Yes | Yes |
| Minecraft Bedrock | Docker only | Yes | Yes |
| Terraria | Yes | Yes | Yes |
| Built-in Steam games | Docker, Intel Macs only | Yes | Yes |
| Everything else | Container | Container | Container |

When a game has no build for your computer, Raptr offers to run it in a container instead.

## Apple Silicon

Macs with Apple chips run most servers natively. A few things to know:

- **Rosetta.** Some servers are made only for Intel, and old Minecraft versions need
  Java 8, which has no Apple Silicon build. Both need Rosetta. Install it once with
  `softwareupdate --install-rosetta`; `raptr doctor` checks for it.
- **Intel-only servers** (about 150 of them) run in a container under emulation, marked
  "Runs under emulation (slower)". They work, just slower than on an Intel or AMD machine.
- **Steam games in a container don't run on Apple Silicon.** Nearly every one installs through
  SteamCMD, which is 32-bit and crashes under Docker's x86 emulation. This isn't
  something Raptr can fix from its side, so on an Apple Silicon Mac those entries are
  dimmed and marked **Not on Apple Silicon**, and Raptr explains why instead of starting
  an install that would fail. Host Steam games on an Intel/AMD or Linux machine, for
  example with [Raptr headless](/docs/headless/).
