---
title: Schedules
description: Restart, back up, stop or start your server on a schedule, with warnings to players and waits between steps.
---

A schedule runs a list of steps at set times. Open a server's **Schedules** tab and click
**NEW SCHEDULE**.

## Start from a template

**START FROM A TEMPLATE** gives you a ready-made schedule to adjust:

| Template | What it does |
|---|---|
| **Daily restart** | At 4:00 every day: warns players, waits, backs up, restarts |
| **Automatic backup** | Every 6 hours: backs up |
| **Nightly stop** | At 23:00: warns players, waits 5 minutes, stops |

The warnings use Minecraft's `say` command, so they're only added for Minecraft servers.

## Steps

A schedule is a list of steps, run in order:

| Step | What it does |
|---|---|
| **COMMAND** | Types a command into the console, like `say Restarting in 5 minutes` |
| **WAIT** | Waits a number of seconds before the next step |
| **BACKUP** | Makes a [backup](/docs/running/backups/) |
| **RESTART** | Stops the server gracefully and starts it again |
| **STOP** | Stops the server gracefully |
| **START** | Starts the server |

Use **Move up** / **Move down** to reorder steps.

## When it runs

- **Daily:** at a time, on the days you pick.
- **Every N minutes**, counted from midnight: every 360 runs at 0:00, 6:00, 12:00 and
  18:00.

**Only while the server is running** skips a run when the server is stopped. A schedule
with a **START** step always runs.

**RUN NOW** runs the steps straight away, whatever the time, to try a schedule out.

## Times and sleep

Schedules use your computer's clock and only run while Raptr is running. If your
computer is asleep at the time, that run is missed. Turn off sleep while you host, or run
Raptr [headless](/docs/headless/) on a machine that stays on.
