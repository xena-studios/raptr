---
title: Players and worlds
description: See who's on, manage the whitelist, operators and bans, and switch, copy and reset your Minecraft worlds.
---

Raptr shows how many players are online, and who, where the game tells it:

- **Minecraft Java** servers are asked directly, so you see the count and names.
- **Steam games** that answer Steam's server query (many do, when the server is public)
  show the count.
- Other games show what their console reports, or nothing.

The count is beside the console, and in the sidebar next to the server.

## The Players tab (Minecraft)

Minecraft servers get a **Players** tab with everything about who can play. At the top,
the counts: online, the whitelist, operators and banned.

- **Online now:** who's on.
- **People:** everyone on the whitelist (the **Allowlist** on Bedrock), the operators
  and the banned, in one list. Filter it with **Everyone**, **Online**, **Whitelist**,
  **Operators** or **Banned**, and use **Add a player** to add someone by name.
- Each person's **⋯** menu: **Game mode** and **Kick** (while they're on), **Add to the
  whitelist** or **Take off the whitelist**, **Make operator** or **Remove as
  operator**, **Copy name**, and **Ban…** (with a reason shown to them) or **Unban**.
- **Joining:** **Only people on the whitelist can join** turns the whitelist on. It's the
  simplest way to keep a shared server to your friends. Below it are the most players at
  once, checking accounts with Mojang, and kicking idle players.

While the server runs, Raptr types the game's own commands for you, so changes apply at
once. While it's stopped, Raptr edits the server's files and the changes apply at the
next start.

From a terminal: `raptr players smp`, `raptr players smp ban Steve griefing`,
`raptr players smp whitelist add Alex`.

## Worlds

The **Worlds** tab shows the world the server plays (**Playing now**), with its size and
when it was last saved:

| Button | What it does |
|---|---|
| **Files** | Opens the world's folder in the **Files** tab |
| **Save a copy** | Copies the world to a folder you pick (best with the server stopped) |
| **Reset** | Backs the server up, then deletes the world so a new one is made at the next start |
| **Play this one** | Under **Other worlds**: makes it the server's world from its next start |

Stop the server first to reset or switch worlds.

**Play style** sets the game mode, difficulty, hardcore and PvP together, and **World
settings** fine-tunes them, along with the world type and **Seed for new worlds** (worlds
already made don't change; leave it empty for a random one).

To add a world, such as a single-player save, put its folder in the server's folder
through [Files](/docs/running/files/); it then shows under **Other worlds**. From a
terminal: `raptr worlds smp`, `raptr worlds smp switch creative`,
`raptr worlds smp reset --seed 12345 --yes`. With the app closed,
`raptr worlds smp upload ./my-save` adds a world from a folder or `.zip`, and
`raptr worlds smp download world ./world.zip` saves one.

Other games with worlds (Valheim, Terraria and more) have a **Worlds** tab too; see
[Game mods and Steam Workshop](/docs/running/game-mods/).

## All the game's settings

The **Config** tab has every setting in `server.properties`, in plain words, and **Tune
it** suggests changes to make the server run smoother: you see every change, and why,
before anything is saved. **Open the file** edits it directly.

More players need more memory. If your server struggles, give it more in **Settings**:
Raptr suggests an amount, and warns you when your running servers would take more than
your computer has.
