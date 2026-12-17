---
title: When a server crashes
description: Raptr says why a server crashed in plain words, offers a one-press fix, and can hand the crash to your AI assistant.
---

When a server crashes, or fails to install, Raptr reads what it left behind (the
console, its log and any crash report) and says what happened at the top of the server's
page, in plain words.

## What it recognises

| Raptr says | One-press fix |
|---|---|
| It ran out of memory | **Give it N GB more** |
| Its memory setting doesn't work (Java couldn't start with it) | **Use N GB** |
| It needs Java N | **Use Java N** |
| *A mod or plugin* needs *another one* | **Install** *it* from Modrinth |
| The mod *…* doesn't work here | **Turn off** *its file* |
| Its port is taken | **Use a free port**, or **Change the port** |
| The EULA isn't accepted | **Accept the EULA** |
| The world looks damaged | **Restore the latest backup** |
| Docker isn't running, or couldn't download its image | |
| Built for a different CPU | |
| It isn't allowed to use its files | |
| SteamCMD failed to install it | (reinstall from **Settings → Danger zone**) |

After a fix, press **Start**. **The lines that show it** opens the log lines behind the
explanation. For anything Raptr doesn't recognise, it shows the lines that look most
like the cause.

## Ask AI

**Ask AI** opens your [AI assistant](/docs/ai-tools/) (Claude Code, Codex, Gemini CLI or
another, whichever you picked in **Settings → Editors & terminals** or have installed) in
a terminal in the server's folder, with the crash and the end of the log in its prompt,
so it can read the server's files and fix what's wrong. If none is installed, Raptr says
so. Ask AI works for servers on this computer.

## From a terminal and AI tools

`raptr status smp` shows the explanation under the server's state, and so does the
`server_status` tool for AI tools. `apply_fix` applies the fix.

## Other help

- Turn on **Restart after a crash** in the server's **Settings** to have Raptr start it
  again on its own (up to 3 times in 10 minutes, then it waits for you).
- **Share log** on the console uploads the latest log to [mclo.gs](https://mclo.gs) and
  gives you a link to send to whoever's helping.
- See [Troubleshooting](/docs/troubleshooting/) for problems before a server starts.
