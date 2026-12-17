---
title: Your first server
description: Make a Minecraft (or any other) server in Raptr, start it, and watch it come up.
---

This walks through a Minecraft Java server, the most common first server. Every other
game works the same way.

## Make it

1. Click **New server** in the sidebar.
2. Pick what to run. The list is grouped (**Minecraft**, **Games**, **Voice**, **Apps**
   and more), and the search finds anything in the [server library](/docs/library/). For
   Minecraft, **Paper** is a good start: it runs vanilla worlds faster and takes plugins.
   Pick **Fabric**, **Forge** or **NeoForge** if you want mods.
3. Give the server a **Name**, for example "My server". You can change it later.
4. Pick a **Version**. The newest release is selected for you. Your players' game version
   must match it.
5. Tick **I agree to the Minecraft End User License Agreement**. Mojang requires it.
6. Click **Make the server**.

Raptr downloads the server and the Java it needs in the background. You'll see
`[ INSTALLING ]` next to the name, then `[ STOPPED ]` when it's ready.

### Start from a preset

Under **Ready-made** at the top of the list, presets set a server up for a common use:

- **Survival with friends:** Paper with a whitelist, normal difficulty and a daily
  backup. It asks for your Minecraft name and your friends' names, and puts them on the
  whitelist.
- **Modded: Fabric + performance:** Fabric with Fabric API, Lithium, FerriteCore, Krypton
  and C2ME.
- **Creative build server:** Paper in creative mode, peaceful, with WorldEdit.
- **Valheim with friends**, **Palworld with friends** and **Terraria large world** do the
  same for those games.

Pick one, give it a name, and Raptr sets up the rest, add-ons and schedules included.

### Advanced

**Advanced** shows the **Memory**, the **Port**, and **Run in**: **Automatic**, **This
computer** or **A container**. The defaults are fine for a first server, and you can change
them later in the server's **Settings**. There, Raptr suggests a memory size for this game
on your computer ("Raptr suggests 4 GB. This computer has 16 GB.") and warns you when your
running servers would take more than your computer has.

### Already have a server?

**Import** at the top of **New server** brings in a server folder or archive from another
host or computer. See [Import a server](/docs/getting-started/import/).

## Start it

Click **Start**. The console fills with the server's output, and the state changes to
`[ STARTING ]`, then `[ RUNNING ]` when the server is ready for players. The first start
of a Minecraft server takes a little longer while it makes the world.

Under the server's name you'll see its type and version and its join address (click it to
copy). Beside the console are live CPU and memory, and who's online.

## Stop it

Click **Stop**. Raptr asks the server to save and shut down, the way the game expects.
Use **Force stop** (the arrow next to **Stop**) only if a server won't stop: it ends the
server at once, and anything it hadn't saved is lost.

## Next

[Get your friends in](/docs/getting-started/join/).
