---
title: Your first server
description: Make a Minecraft (or any other) server in Raptr in a couple of clicks, start it, and watch it come up.
---

This walks through a Minecraft Java server, the most common first server. Every other
game works the same way.

## Make it

1. Click **New server** in the sidebar.
2. Pick a game. The list starts with Minecraft; search to find anything else in the
   [server library](/docs/library/).
3. Pick a **Server type** for Minecraft. If you're not sure, choose **Paper**: it runs
   vanilla worlds faster and takes plugins. Pick **Fabric**, **Forge** or **NeoForge** if
   you want mods.
4. Pick a version. The newest release is selected for you. Your players' game version
   must match it.
5. Give the server a name, for example "My server".
6. For Minecraft, tick **I accept the Minecraft EULA**. Mojang requires it.
7. Click **CREATE SERVER**.

Raptr downloads the server and the Java it needs. You'll see `[ INSTALLING ]` next to the
name, then `[ STOPPED ]` when it's ready.

### Start from a preset

At the top of **New server**, **Start from a preset** has ready-made Minecraft setups:

- **Survival with friends:** Paper with a whitelist, normal difficulty and a daily backup.
- **Modded: Fabric + performance:** Fabric with Fabric API, Lithium, FerriteCore, Krypton
  and C2ME.
- **Creative build server:** Paper in creative mode, peaceful, with WorldEdit.

Pick one, give it a name, and Raptr sets up the rest, add-ons included.

### How much memory?

Under the memory setting, Raptr suggests an amount for this game on your computer
("Recommended: 4 GB · This computer has 16 GB") and warns you before your running
servers would take more than your computer can spare.

### Already have a server?

[Import it](/docs/getting-started/import/) from its folder, a `.zip` or a Pterodactyl
backup.

**ADVANCED** shows the port, how the server runs (**On this computer** or **In Docker**)
and other settings most people don't need. The defaults are fine
for a first server, and you can change them later in the server's **Settings**.

## Start it

Click **START**. The console fills with the server's output, and the state changes to
`[ STARTING ]`, then `[ RUNNING ]` when the server is ready for players. The first start
of a Minecraft server takes a little longer while it makes the world.

The line under the server's name shows its join address (click it to copy), the players
online, the version, and live CPU and memory use.

## Stop it

Click **STOP**. Raptr asks the server to save and shut down, the way the game expects.
Use **KILL** (in the **⋯** menu) only if a server won't stop: it ends the server at once,
and anything it hadn't saved is lost.

## Next

[Get your friends in](/docs/getting-started/join/).
