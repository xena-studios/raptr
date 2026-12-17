---
title: Schedules
description: Restart, back up, update, stop or start your server on a timetable or when something happens, with warnings to players.
---

A schedule runs a list of steps at set times, or when something happens. Open a server's
**Schedules** tab: **The week ahead** shows what's coming, and each schedule shows when it
runs next and how its last run went.

## Start from a ready-made one

Click **New schedule**. **Start from one of these and change what you like:**

| Schedule | What it does |
|---|---|
| **Restart every night** | At 4:00 AM: warns players 5 minutes ahead, backs up and restarts |
| **Back up every 6 hours** | At midnight, 6:00, noon and 6:00 PM, while the server runs |
| **Update overnight** | At 5:00 AM: installs the newest build of its version, safely |
| **Back up when everyone leaves** | Once nobody's been on for 10 minutes |
| **Stop at night** | At 11:00 PM: warns players, then stops |
| **Start in the morning** | At 8:00 AM, if it isn't running |
| **Restart when it's quiet** | At 4:00 AM, only if nobody's online |
| **Announce every 30 minutes** | Sends a message to everyone |

Warnings and messages are only offered for games that can send them to players (like
Minecraft), and the ones about who's online only for games whose players Raptr can
count. **Start from scratch** gives you an empty one.

## 1. When

- **At set times:** one or more times a day, on the days you pick (**Every day**,
  **Weekdays**, **Weekends**, or your own).
- **Every so often:** every N minutes or hours, all day or **Between** two times.
- **Monthly**, **Once** (a date and time), or **Cron** for a cron expression.
- **When something happens:** **It starts**, **It crashes**, or **Everyone leaves** (after
  so many minutes with nobody on).

## 2. Do this

A schedule is a list of steps, run in order:

| Step | What it does |
|---|---|
| **Warn players** | Counts down in chat, then goes on |
| **Say something** | A message in the game's chat |
| **Run a command** | Typed into the console, like `save-all` |
| **Wait** | Pauses before the next step |
| **Wait until nobody's on** | Up to a limit, then goes on |
| **Back up** | Makes a [backup](/docs/running/backups/) |
| **Restart** | Stops safely and starts again |
| **Stop** | Saves and shuts down |
| **Start** | Starts it if it's off |
| **Update** | The newest build of its version, rolled back if it fails |

## 3. Only if

- **Players:** **Whoever's on**, **Nobody's on** or **Someone's on**: the run is skipped
  unless it's true when it's due.
- **The server is running:** skip it while the server is off, unless a step starts it.

**Run now** runs a schedule straight away, whatever the time, to try it out. Automatic
backups have their own setting on the **Backups** tab (**Schedule**).

## Times and sleep

Schedules use your computer's clock and only run while Raptr is running (the menu bar is
enough). If your computer is asleep at the time, that run is missed. Keep it awake while
you host (see [Keep awake and auto-stop](/docs/running/power/)), or run Raptr
[headless](/docs/headless/) on a machine that stays on.
