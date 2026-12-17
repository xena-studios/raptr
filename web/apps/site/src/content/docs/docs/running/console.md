---
title: The console
description: Watch your server's output live, type commands into it, start and stop it, and share a log when you need help.
---

Every server opens on its **Console** tab: the server's output as it happens, and a line
to type commands into.

## Power controls

The top bar holds the server's name and state, and the buttons you need most:

- **Start** / **Stop**: one button that does whichever makes sense. Stop asks the server
  to save and shut down properly.
- **Restart**: stops the server gracefully and starts it again.
- The arrow next to **Stop** has **Force stop**, which ends the server at once and loses
  anything unsaved. Use it only when Stop doesn't work.
- **Update ready** shows when a newer build is out: see
  [Server updates](/docs/running/updates/).
- **⋯** opens the server's folder in your editor, a terminal or your file manager, and
  has **Ask AI about this server**.

The server's menu in the sidebar (its **⋯**, or right-click it) has the rest: start and
stop, **Force stop**, rename, group, and delete. Exporting a server to move it is
covered in [Move a server to another computer](/docs/running/move/).

The state is always spelled out: `[ INSTALLING ]`, `[ STOPPED ]`, `[ STARTING ]`,
`[ RUNNING ]`, `[ STOPPING ]` or `[ CRASHED ]`. A server is `[ RUNNING ]` only once it's
actually ready for players, not just when its program has started.

Beside the console are live CPU and memory, and who's online.

## Typing commands

Click **Send a command** at the bottom and type a command the way you would in the
server's own console, without a leading slash. ↑ and ↓ go through the ones you sent
before. For Minecraft:

```
say Restarting in 5 minutes
op YourName
whitelist add FriendName
```

Lines from Raptr itself (like `[raptr] state: running`) are marked so you can tell them
apart from the server's own output.

The console follows the newest output. Scroll up to read back; **Latest** jumps back to
the end. The buttons at the top copy everything shown, clear the view (the log is kept)
and go full screen.

## When a server crashes

If a server stops without being asked, its state becomes `[ CRASHED ]` and the console
keeps the last lines. Raptr reads them and says what went wrong at the top of the page,
with a fix where there is one: see [When a server crashes](/docs/running/crashes/). Turn
on **Restart after a crash** in the server's **Settings** to have Raptr start it again
on its own.

## Sharing a log

When you ask for help online, people will want to see the log. **Share log** uploads the
server's latest log to [mclo.gs](https://mclo.gs) and gives you a link to paste.

## Activity

The **Activity** tab is the server's history: starts, stops, crashes, backups, schedule
runs, players coming and going, setting and file changes (and who made them, an AI tool
included). Filter it by kind, **Copy as text**, or **Export** it.
