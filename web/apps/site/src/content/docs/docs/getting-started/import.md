---
title: Import a server
description: Bring an existing Minecraft server into Raptr from a folder, a .zip or .tar.gz, or a Pterodactyl backup.
---

Already have a server, from another app, a hosting company or a Pterodactyl panel? Raptr
can take it over.

1. Click **New server**, then **Other ways to add…**
2. Choose **Import an existing server folder…** or **Import a server archive (.zip,
   .tar.gz)…** (a Pterodactyl backup is one).
3. Raptr looks at the files and says what it found: Paper, Purpur, Folia, Spigot,
   Fabric, Forge, NeoForge, Vanilla, Velocity or Bedrock, and the version. Anything else
   with a server jar becomes a **Custom Java server**.
4. Check the name and version, then **IMPORT SERVER**.

Raptr copies the files in (worlds, plugins, mods and settings) and leaves the original
alone. Start it like any other server.

From a terminal:

```sh
raptr import ~/old-server --name smp --accept-eula
raptr import backup.tar.gz
```

AI tools can do it too, with the `import_server` tool.

To move a Raptr server to another computer, use **Export server** (in the server's **⋯**
menu or its **Settings**) to save it as a `.zip`, then import that on the other one.
