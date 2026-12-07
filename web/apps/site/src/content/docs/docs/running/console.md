---
title: The console
description: Watch your server's output live, type commands into it, start and stop it, and share a log when you need help.
---

Every server opens on its **Console** tab: the server's output as it happens, and a box
to type commands into.

## Power controls

The top bar holds the server's name and state, and the buttons you need most:

- **START** / **STOP**: one button that does whichever makes sense. STOP asks the server
  to save and shut down properly.
- **RESTART**: stops the server gracefully and starts it again.
- **⋯** menu: **KILL** (ends the server at once, losing anything unsaved; use it only when
  STOP doesn't work), **Export server** and **Delete server**.

The state is always spelled out in a chip: `[ INSTALLING ]`, `[ STOPPED ]`,
`[ STARTING ]`, `[ RUNNING ]`, `[ STOPPING ]` or `[ CRASHED ]`. A server is `[ RUNNING ]`
only once it's actually ready for players, not just when its program has started.

Under the top bar, one line shows the join address (click to copy), players online, the
version, and live CPU and memory.

## Typing commands

Click the box at the bottom (**Type a command and press Enter**) and type a command the
way you would in the server's own console, without a leading slash. For Minecraft:

```
say Restarting in 5 minutes
op YourName
whitelist add FriendName
```

Lines from Raptr itself (like "Downloading Java 21…" or "Server stopped") are marked so
you can tell them apart from the server's own output.

**FOLLOW** keeps the newest output in view. Scroll up to read back and following pauses;
click **FOLLOW** again to jump back to the end.

## When a server crashes

If a server stops without being asked, its state becomes `[ CRASHED ]` and the console
keeps the last lines. Raptr reads them and says what went wrong at the top of the page,
with a fix where there is one: see [When a server crashes](/docs/running/crashes/). Turn
on **Restart after a crash** in the server's **Settings** to have Raptr start it again
on its own.

## Sharing a log

When you ask for help online, people will want to see the log. **SHARE LOG** uploads the
server's latest log to [mclo.gs](https://mclo.gs) and gives you a link to paste.

## Activity

The **Activity** tab is a searchable history of what happened to the server: starts,
stops, crashes, backups, schedule runs, setting changes and add-on installs.
