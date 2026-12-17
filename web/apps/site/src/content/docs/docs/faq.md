---
title: FAQ
description: Common questions about Raptr, on price, open source, privacy, what your computer needs, mods, Bedrock, your phone and Raptr Cloud.
---

## Is Raptr free?

Yes. Raptr is free to download and use, with no limits on servers or players.
[Raptr Cloud](/docs/raptr-cloud/), for your servers in a browser or on your phone and for
teams, is optional and free in 0.1, with no paid plans. If paid plans come later, they'll
be for hosted extras; the app stays free, and you can always run your own Cloud.

## Is it open source?

Yes, under the [GNU AGPL-3.0](https://github.com/xena-studios/raptr/blob/main/LICENSE). You
can read the code, change it and share it. If you share a modified version, or run one as
a service for others, you publish its source under the same licence.

The Raptr name and logos aren't covered by the licence: forks are welcome, with their own
name and icon.

## Does Raptr collect data about me?

No. Raptr has no telemetry and no analytics. Your servers, worlds and backups stay on your
computer, unless you add a backup destination of your own. Raptr goes online to download
what you ask for (servers, Java, add-ons), to look up versions, add-ons and player heads,
to check GitHub for a new version of Raptr (you can turn that off in
**Settings → General**), and to talk to the services you choose to use: playit.gg for
Share online, your backup storage, and Raptr Cloud if you sign in. Crash reports stay on
your computer unless you copy one. The [Privacy Policy](/legal/privacy/) has the full
list.

## Do I need an account?

No. Raptr works fully without one. Share online needs a free playit.gg account, and
[Raptr Cloud](/docs/raptr-cloud/) (optional) needs a Raptr Cloud account, made with your
email.

## Does my computer need to stay on?

While people are playing, yes: the server runs on your computer. On macOS and Windows,
closing the window keeps servers running with Raptr in the menu bar (or notification
area). Raptr keeps your computer awake while a server runs, and a server can stop
itself when nobody's playing: see [Keep awake and auto-stop](/docs/running/power/).

For a server that's always up, run [Raptr headless](/docs/headless/) on a machine that
stays on, and add it to the app as [another machine](/docs/other-machines/).

## How much memory does a server need?

For a few friends on Minecraft, 2 to 4 GB is plenty; modpacks want more (6 to 8 GB).
Leave enough for your computer and the game itself if you play on the same machine. You
set a server's memory when you make it (under **Advanced**) and in its **Settings**,
where Raptr suggests an amount for your computer.

## Can I use mods and plugins?

Yes. Make a Paper or Purpur server for plugins, Fabric, Forge or NeoForge for mods, and
install them from Modrinth in the [Add-ons](/docs/running/addons/) tab, or start from a
Modrinth modpack. You can also drop files in yourself through **Files**. Other games get
[mods and Steam Workshop items](/docs/running/game-mods/) where they take them.

## Can Bedrock players join?

Make a **Minecraft Bedrock** server, or add Geyser to a Paper server so Bedrock players
can join a Java server.

## Which games can I host?

Minecraft, Terraria, Valheim, Palworld, Satisfactory, Project Zomboid, Rust and many
more: the [server library](/docs/library/) has 350+ games and apps.

## Can I move a server to another computer?

Yes: export it to a `.zip` and import that on the other computer, or restore it from a
backup destination both can reach. See [Move a server](/docs/running/move/). Servers from
other apps and Pterodactyl backups import the same way: see
[Import a server](/docs/getting-started/import/).

## Can I manage my servers from my phone?

Yes, with [Raptr Cloud](/docs/raptr-cloud/): link your computer once, then open
[cloud.raptr.dev](https://cloud.raptr.dev) on your phone and add it to your home screen.
It's free and optional.

## What's Raptr Cloud?

Optional services: your servers from any browser or your phone, with no ports to open,
and [teams](/docs/teams/) with roles. It's free in 0.1 and open source, so you can
[run your own](/docs/self-hosting-cloud/). Addresses of our own for sharing online
(`yourserver.raptr.games`) are planned for later. The app keeps working without it.

## Where do I report a bug?

On [GitHub](https://github.com/xena-studios/raptr/issues). Include what you did, what
happened, and the output of `raptr doctor`.
