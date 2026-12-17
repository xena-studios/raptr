---
title: Game mods and Steam Workshop
description: Add mods to Valheim from Thunderstore and plugins to Rust from uMod, and Steam Workshop items to the games that load them.
---

Minecraft's plugins and mods come from Modrinth, in the [Add-ons](/docs/running/addons/)
tab. Other games get a **Mods** tab when Raptr knows where their mods come from.

## Valheim and Rust

| Game | Mods from | Mod loader |
|---|---|---|
| Valheim | [Thunderstore](https://thunderstore.io) | BepInEx or Valheim Plus |
| Rust | [uMod](https://umod.org) | Oxide or Carbon |

1. Turn on a mod loader first: in the server's **Settings** tab, set **Mod loader**
   (Valheim) or **Mod framework** (Rust). Until then the **Mods** tab says what's
   missing, with a button to **Settings**.
2. Open the **Mods** tab and search under **Find mods on Thunderstore** (or uMod). With
   no search, it lists the most downloaded.
3. Click **Install**. For Thunderstore, Raptr brings the mods a package needs along with
   it.
4. Restart the server. **Installed mods** load the next time it starts.

Remove a mod from the **Installed mods** list. Players of a modded Valheim server usually
need the same mods in their own game; the mod's page says.

## Steam Workshop

Some Steam games load items from the Steam Workshop: maps, mods and collections. Their
**Mods** tab has a **Steam Workshop** section:

| Game | What it takes |
|---|---|
| ARK: Survival Evolved | Workshop items, used at the next start |
| Conan Exiles | Workshop items, downloaded when you reinstall |
| Squad | Workshop items, downloaded when you reinstall |
| Counter-Strike 2 | One Workshop collection, used at the next start |
| Garry's Mod | One Workshop collection, used at the next start |

Paste an item's (or collection's) link from the Steam Workshop, like
`https://steamcommunity.com/sharedfiles/filedetails/?id=…`, or just its number, and
click **Add** (**Replace** for a collection). The list shows each item's name, with a
link to its Steam page and a button to remove it. The section says when a change is used:
at the next start, or when you **Reinstall** the server (in its **Settings** tab, under
**Danger zone**; worlds and settings stay).

## Other games

Every game's files are in the [Files](/docs/running/files/) tab, so you can add mods by
hand: drop them in the folder the mod's instructions name. Raptr can't update the ones
it didn't install.

## From AI tools

The game mod and Workshop tools are in the **Worlds and game mods** group: turn it on in
**Settings → AI tools**. See [AI tools](/docs/ai-tools/).
