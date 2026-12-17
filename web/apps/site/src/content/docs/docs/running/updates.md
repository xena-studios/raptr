---
title: Server updates
description: Update a server to the newest build of its version safely. Raptr backs it up, updates it, and rolls back by itself if it doesn't run.
---

Server software gets fixes all the time: Paper ships new builds, Fabric a new loader, a
Steam game a new version. Raptr checks every few hours whether a newer build of your
server's version is out: Paper, Purpur, Folia, Velocity, Fabric, Forge, NeoForge,
Bedrock, and games installed through Steam.

## Updating

When there is one, **Update ready** shows in the server's top bar. Click it, check the
build, and press **Update now**. Raptr:

1. stops the server if it's running (asking first if people are playing),
2. makes a backup (for a Steam game, of its saves),
3. installs the new build,
4. starts the server and waits for it to be ready (and stops it again if it wasn't
   running before),
5. if it doesn't come up, puts the old build back by itself and says so.

Your world and add-ons stay as they are. The server's **Settings** tab has the same,
under **Version**.

## Update automatically

Turn on **Install updates by itself** in the server's **Settings** tab (under
**Automation**), and Raptr does all of that overnight, at 5:00 AM, with a backup first. It
adds an **Automatic update** schedule you can see and change in
[Schedules](/docs/running/schedules/).

## New game versions

Only newer builds of the **same** game version are installed this way. A new Minecraft
version is only mentioned ("1.21.5 is out"): worlds and add-ons may not survive the
move, so that stays your choice: **Move to …**, or **Another version** and **Change**, in
the server's **Settings** under **Version** (Raptr backs up first then too).

## From AI tools

`update_check` says whether a newer build is out, and `update_server` does the safe
update above. See [AI tools](/docs/ai-tools/).

This page is about your servers. For Raptr's own updates, see
[Updates and crash reports](/docs/updates/). For Raptr on your other machines, see
[Your servers on another machine](/docs/other-machines/#updates).
