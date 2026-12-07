---
title: Add-ons and modpacks
description: Install Minecraft plugins, mods and datapacks from Modrinth in a click, keep them updated, or start a server from a Modrinth modpack.
---

Raptr installs Minecraft add-ons from [Modrinth](https://modrinth.com), with the right
version for your server picked for you.

## Which kind your server takes

| Server type | Add-ons |
|---|---|
| Paper, Purpur, Folia | Plugins, datapacks |
| Fabric, Forge, NeoForge | Mods, datapacks |
| Velocity | Plugins (proxy plugins) |
| Vanilla | Datapacks |

## Installing

1. Open the server's **Add-ons** tab.
2. **Search Modrinth** for what you want, for example "EssentialsX" or "Sodium".
3. Click **INSTALL** on a result. Raptr downloads the version that matches your server's
   Minecraft version and loader, along with anything it depends on.
4. Restart the server to load it.

## Updating, turning off, removing

The **INSTALLED** list shows what you have. Raptr checks Modrinth for newer versions
(**Check for updates**) and updates each with one click. You can also turn an add-on off
without deleting it, or remove it.

Add-ons you dropped in yourself (through [Files](/docs/running/files/)) still work; Raptr
just can't update the ones it didn't install.

## Modpacks

A modpack is a whole set of mods and settings in one. To start a server from one:

1. **New server** → **Modrinth modpack**.
2. Search for the pack and pick a version.
3. Raptr installs the right loader (Fabric, Forge or NeoForge) and every server-side
   mod in the pack, then makes the server. (Quilt packs aren't supported yet.)

Your players need the same modpack installed in their game (the Modrinth app or another
launcher does that).

## Changing version

To move a server to a newer Minecraft version, use **Version** in the server's
**Settings** with the server stopped. **BACK UP FIRST** is on by default: worlds and
settings are kept. Check your add-ons support the new version first.
