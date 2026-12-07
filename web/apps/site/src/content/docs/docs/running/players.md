---
title: Players and worlds
description: See who's on, manage the whitelist, operators and bans, and download, upload, switch and reset your Minecraft worlds.
---

Raptr shows how many players are online, and who, where the game tells it:

- **Minecraft Java** servers are asked directly, so you see the count and names.
- **Steam games** that answer Steam's server query (many do, when the server is public)
  show the count.
- Other games show what their console reports, or nothing.

The count is in the line under the server's name (**PLAYERS 3/20**).

## The Players tab (Minecraft)

Minecraft servers get a **Players** tab with everything about who can play:

- **ONLINE:** who's on now, with **KICK**, **BAN** (with an optional reason) and **OP**
  next to each name.
- **Whitelist** (the **Allowlist** on Bedrock): turn it on or off, and type a name to
  **ADD TO WHITELIST**. When it's on, only players on it can join. It's the simplest way
  to keep a shared server to your friends.
- **OPERATORS:** players who can use every command, like `/gamemode` and `/ban`.
- **BANNED:** who's banned, to unban them.

While the server runs, Raptr types the game's own commands for you, so changes apply at
once. While it's stopped, Raptr edits the server's files and the changes apply at the
next start.

From a terminal: `raptr players smp`, `raptr players smp ban Steve griefing`,
`raptr players smp whitelist add Alex`.

## Worlds

The same tab lists the server's **WORLDS**: their size, when they were last played, and
which one the server plays. Stop the server first to change them.

| Button | What it does |
|---|---|
| **DOWNLOAD** | Saves the world as a `.zip` |
| **UPLOAD** | Adds a world from a `.zip` or a folder (a single-player save works) |
| **PLAY** | Makes it the server's world from its next start |
| **RESET** | Backs the server up, then deletes the world so a new one is made at the next start |
| **DELETE** | Moves a world the server doesn't play to the trash |

**Seed for new worlds** sets the seed a reset (or a new world) uses; worlds that exist
don't change. Leave it empty for a random one.

From a terminal: `raptr worlds smp`, `raptr worlds smp switch creative`,
`raptr worlds smp reset --seed 12345 --yes`.

## How many players?

The maximum is the game's own setting. For Minecraft it's `max-players` in
`server.properties`, which you can change from the [Files](/docs/running/files/) tab
(stop the server first; it reads the file when it starts).

More players need more memory. If your server struggles, give it more in **Settings**:
the memory guide there suggests an amount, and keeps enough free for your computer.
