---
title: When a server crashes
description: Raptr's crash explainer says why a server crashed in plain words, offers a one-press fix, and can hand the crash to your AI assistant (Claude Code, Codex or Gemini CLI).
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
| Its port is taken | **Use a free port** |
| The EULA isn't accepted | **Accept the EULA** |
| The world looks damaged | **Restore the latest backup** |
| Docker isn't running, or couldn't download its image | |
| Built for a different CPU | |
| It isn't allowed to use its files | |

After a fix, press **START**. **SHOW DETAILS** shows the log lines behind the
explanation. For anything Raptr doesn't recognise, it shows the lines that look most
like the cause.

## Ask AI

**ASK AI** opens your [AI assistant](/docs/ai-tools/) (Claude Code, Codex or Gemini CLI,
whichever you picked or have installed) in a terminal in the server's folder, with the
crash and the end of the log in its prompt, so it can read the server's files and fix
what's wrong. If none is installed, Raptr copies the prompt instead, to paste into
whichever AI tool you use.

## From a terminal and AI tools

`raptr status smp` shows the explanation under the server's state, and so does the
`server_status` tool for AI tools.

## Other help

- Turn on **Restart after a crash** in the server's **Settings** to have Raptr start it
  again on its own.
- **SHARE LOG** on the console uploads the latest log to [mclo.gs](https://mclo.gs) and
  gives you a link to send to whoever's helping.
- See [Troubleshooting](/docs/troubleshooting/) for problems before a server starts.
