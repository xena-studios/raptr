---
title: Add-ons and modpacks
description: Install Minecraft plugins, mods and datapacks from Modrinth, keep them updated, or start a server from a Modrinth modpack.
---

Raptr installs Minecraft add-ons from [Modrinth](https://modrinth.com), with the right
version for your server picked for you. For other games' mods and Steam Workshop items,
see [Game mods and Steam Workshop](/docs/running/game-mods/).

## Which kind your server takes

| Server type | Add-ons |
|---|---|
| Paper, Purpur, Folia | Plugins, datapacks |
| Fabric, Forge, NeoForge | Mods, datapacks |
| Velocity | Plugins (proxy plugins) |
| Vanilla | Datapacks |

## Installing

1. Open the server's **Add-ons** tab, and pick **Plugins**, **Mods** or **Datapacks** at
   the top.
2. Under **Find plugins** (or mods), search, or sort and filter by category. Only ones
   that fit your server's Minecraft version and loader are shown.
3. Click **Install** on a result. Raptr downloads the version that matches your server,
   along with anything it needs.
4. Changes load the next time the server starts, so restart it.

Click a result's name for its page: description, gallery, versions and links.

## Updating, turning off, removing

The installed list at the top shows what you have. **Check for updates** asks Modrinth
for newer versions; then **Update to …** updates one, or **Update all** does them all.
The switch next to each turns it off without deleting it, and **Remove** (in its **⋯**
menu) moves it to the server's trash, where you can get it back for 7 days.

Add-ons you dropped in yourself (through [Files](/docs/running/files/)) still work; Raptr
just can't update the ones it didn't install.

## Modpacks

A modpack is a whole set of mods and settings in one. Raptr makes a server from a
Modrinth modpack: it installs the right loader (Fabric, Forge or NeoForge) and every
server-side mod in the pack. (Quilt packs aren't supported yet.) From a terminal:

```sh
raptr modpack search "cobblemon"
raptr modpack create mypack <version> --accept-eula
```

Your players need the same modpack installed in their game (the Modrinth app or another
launcher does that).

## Changing version

To move a server to a newer Minecraft version, use **Version** in the server's
**Settings** with the server stopped: **Move to …** for the newest, or **Another
version** and **Change**. Changing it backs the server up first. Check your add-ons
support the new version, and remember players need the same version.
