---
title: Server updates
description: Update a server to the newest build of its version safely. Raptr backs it up, updates it, and rolls back by itself if it doesn't run.
---

Server software gets fixes all the time: Paper ships new builds, Fabric a new loader.
Raptr checks every few hours whether a newer build of your server's version is out, for
Paper, Purpur, Folia, Velocity, Fabric, Forge, NeoForge and Bedrock.

## Updating

When there is one, the server's page says **Update available** (for example "build 123
→ 130"). Press **UPDATE**, and Raptr:

1. stops the server if it's running,
2. makes a backup,
3. installs the new build,
4. starts the server and waits for it to be ready (and stops it again if it wasn't
   running before),
5. if it doesn't come up, puts the old build back by itself and says so.

Your world and add-ons stay as they are. The server's **Settings** tab has the same,
under **Updates**: **CHECK** looks now.

## Update automatically

Turn on **Install updates by itself** in the server's **Settings** tab and Raptr does all of that
every night at 5:00 AM, with a backup first.

## New game versions

Only newer builds of the **same** game version are installed this way. A new Minecraft
version is only mentioned: worlds and add-ons may not survive the move, so that stays a
**Change version** you make yourself in **Settings** (Raptr backs up first then too).

## From AI tools

`update_check` says whether a newer build is out, and `update_server` does the safe
update above. See [AI tools](/docs/ai-tools/).

This page is about your servers. For Raptr's own updates, see
[Updates and crash reports](/docs/updates/).
