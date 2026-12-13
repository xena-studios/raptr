---
title: FAQ
description: Common questions about Raptr, on price, open source, privacy, what your computer needs, mods, Bedrock and what's coming.
---

## Is Raptr free?

Yes. Raptr is free to download and use, with no limits on servers or players. Raptr Cloud,
coming later, will add optional paid extras like remote access and teams; the app stays
free.

## Is it open source?

Yes, under the [GNU AGPL-3.0](https://github.com/xena-studios/raptr/blob/main/LICENSE). You
can read the code, change it and share it. If you share a modified version, or run one as
a service for others, you publish its source under the same licence.

The Raptr name and logos aren't covered by the licence: forks are welcome, with their own
name and icon.

## Does Raptr collect data about me?

No. Raptr has no telemetry and no analytics. Your servers, worlds and backups stay on your
computer. Raptr only goes online to download what you ask for (servers, Java, add-ons),
to look up versions and add-ons, to check GitHub for a new version of Raptr (you can turn
that off in **Settings → General**), and to talk to playit.gg if you use Share online.
Crash reports stay on your computer unless you copy one.

## Do I need an account?

No. Share online needs a free playit.gg account, and that's all.

## Does my computer need to stay on?

While people are playing, yes: the server runs on your computer. On macOS and Windows,
closing the window keeps servers running with Raptr in the menu bar (or notification
area). Raptr keeps your computer awake while a server runs, and a server can stop
itself when nobody's playing: see [Keep awake and auto-stop](/docs/running/power/).

For a server that's always up, run [Raptr headless](/docs/headless/) on a machine that
stays on.

## How much memory does a server need?

For a few friends on Minecraft, 2 to 4 GB is plenty; modpacks want more (6 to 8 GB).
Leave enough for your computer and the game itself if you play on the same machine. You
set a server's memory when you make it and in its **Settings**; Raptr suggests an amount
for your computer and warns you before your servers would take too much.

## Can I use mods and plugins?

Yes. Make a Paper or Purpur server for plugins, Fabric, Forge or NeoForge for mods, and
install them from Modrinth in the [Add-ons](/docs/running/addons/) tab, or start from a
Modrinth modpack. You can also drop files in yourself through **Files**.

## Can Bedrock players join?

Make a **Minecraft Bedrock** server, or add Geyser to a Paper server so Bedrock players
can join a Java server.

## Which games can I host?

Minecraft, Terraria, Valheim, Palworld, Satisfactory, Project Zomboid, Rust, and 350+ more
games and apps from the [server library](/docs/library/).

## Can I move a server to another computer?

Use **Export server** (in the **⋯** menu) to save it as a `.zip`, then **New server** →
**Other ways to add…** → **Import a server archive** on the other computer. Servers from
other apps and Pterodactyl backups import the same way: see
[Import a server](/docs/getting-started/import/).

## Can I manage my servers from my phone?

Not yet. Raptr 0.1 brings servers on your other machines (over SSH), the web and phone
app with Raptr Cloud, and teams.

## What's Raptr Cloud?

Optional hosted services: remote access to your servers from anywhere and teams (in 0.1),
and later public addresses of our own (`yourserver.raptr.games`). The app keeps working
without it.

## Where do I report a bug?

On [GitHub](https://github.com/xena-studios/raptr/issues). Include what you did, what
happened, and the output of `raptr doctor`.
