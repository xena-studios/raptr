---
title: The server library
description: Raptr can make 350+ kinds of server, Minecraft and Steam games, voice chat and apps. What runs on your computer, what runs in a container, and what runs on Apple Silicon.
---

**New server** opens Raptr's library: Minecraft first, then 350+ other games and apps.
Search for anything, pick a version, and Raptr downloads it and everything it needs.

## Two ways a server runs

Every game and app in the library is an **egg**, the server definitions Pterodactyl made
popular. Each one runs in a **container**, exactly the way a Pterodactyl panel would run
it, and the games people host most also run **on your computer**, as a normal program,
with nothing else to install.

### On your computer

Raptr downloads the server and, for Minecraft, the right Java (Eclipse Temurin) itself.

- **Minecraft Java:** Paper, Purpur, Folia, Fabric, Forge, NeoForge, Vanilla and the
  Velocity proxy, plus servers from [Modrinth modpacks](/docs/running/addons/#modpacks).
- **Minecraft Bedrock**
- **Terraria**
- **Steam games:** Valheim, Palworld, Satisfactory, Project Zomboid and Rust, downloaded
  through SteamCMD.

These are marked **Runs without Docker** in the library. When a game runs both ways,
**Run in** (under Advanced when you make the server) picks: **Automatic** (on your
computer), **On this computer** or **In a container**. Turn on **Prefer containers** in
Settings to make containers the automatic choice.

### In a container

Everything else runs in a container: 350+ entries across Minecraft (proxies, forks,
Bedrock servers), Steam games, other games, voice chat (TeamSpeak, Mumble), apps and
services (Uptime Kuma, ntfy and many more) and language runtimes (Node.js, Python, Go).

Each server gets its own container, so you need a container engine running:

- **macOS:** OrbStack, Docker Desktop, Podman Desktop, Colima or Rancher Desktop
- **Windows:** Docker Desktop, Podman Desktop or Rancher Desktop
- **Linux:** Podman, Docker Engine, Docker Desktop, Colima or Rancher Desktop

Raptr finds them itself (or uses `DOCKER_HOST` and your Docker context). If you have more
than one, pick which in **Settings → Containers** (or `raptr containers use podman`). If
none is installed, Raptr suggests one for your system.

Containers are locked down: they don't run as root and only see their own server's
folder.

### Your own eggs and recipes

- **Other ways to add…** → **Import an egg…** turns any Pterodactyl or Pelican egg
  (JSON or YAML) into a server type. It runs in Docker, unchanged. From a terminal:
  `raptr egg import egg-something.json`.
- Raptr's own eggs export back out as Pterodactyl JSON (`raptr egg export`), so they work
  on a Pterodactyl or Pelican panel too.

## What runs where

| | macOS | Windows | Linux (x64) |
|---|---|---|---|
| Minecraft Java (Paper, Fabric, Forge, …) | Yes | Yes | Yes |
| Minecraft Bedrock | Docker only | Yes | Yes |
| Terraria | Yes | Yes | Yes |
| Built-in Steam games | Docker, Intel Macs only | Yes | Yes |
| Eggs | Docker | Docker | Docker |

When a game has no build for your computer, Raptr offers to run it in Docker instead.

## Apple Silicon

Macs with Apple chips run most servers natively. A few things to know:

- **Rosetta.** Some servers are made only for Intel, and old Minecraft versions need
  Java 8, which has no Apple Silicon build. Both need Rosetta. Install it once with
  `softwareupdate --install-rosetta`; `raptr doctor` checks for it.
- **Intel-only eggs** (about 150 of them) run in Docker under emulation. They work, just
  slower than on an Intel or AMD machine.
- **Steam games don't run on Apple Silicon.** Nearly every Steam egg installs through
  SteamCMD, which is 32-bit and crashes under Docker's x86 emulation. This isn't
  something Raptr can fix from its side, so on an Apple Silicon Mac those entries are
  dimmed and marked **Not on Apple Silicon**, and Raptr explains why instead of starting
  an install that would fail. Host Steam games on an Intel/AMD or Linux machine, for
  example with [Raptr headless](/docs/headless/).
