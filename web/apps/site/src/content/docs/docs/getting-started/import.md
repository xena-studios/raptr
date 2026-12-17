---
title: Import a server
description: Bring an existing server into Raptr from a folder, a .zip or .tar.gz, or a Pterodactyl backup.
---

Already have a server, from another app, a hosting company or a Pterodactyl panel? Raptr
can take it over.

1. Click **New server**, then **Import** at the top.
2. Under **A server**, pick the **Folder or archive**: a server folder, or a `.zip` or
   `.tar.gz` (a Pterodactyl backup is one).
3. Raptr works out what it is: Paper, Purpur, Folia, Spigot, Fabric, Forge, NeoForge,
   Vanilla, Velocity, Bedrock, Steam games, Terraria, Factorio and more. A Minecraft
   server it can't place, with a server jar, becomes a custom Java server.
4. Give it a **Name** (empty uses the folder's name), tick **If it's Minecraft, I agree
   to the Minecraft EULA** for a Minecraft server, and click **Import**.

Raptr copies the files in (worlds, plugins, mods and settings) and leaves the original
alone. Start it like any other server.

From a terminal:

```sh
raptr import ~/old-server --name smp --accept-eula
raptr import backup.tar.gz
```

AI tools can do it too, with the `import_server` tool (in the **Everything else** tool
group: see [AI tools](/docs/ai-tools/)).

The same page imports a Pterodactyl or Pelican server definition under **An egg**: see
[Pterodactyl eggs](/docs/eggs/).

To move a Raptr server to another computer, see
[Move a server to another computer](/docs/running/move/).
