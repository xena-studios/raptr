---
title: Your servers on another machine
description: Run servers on a spare PC or a rented Linux box and manage them from the Raptr app on your computer, over SSH, with nothing to open on your router.
---

Raptr can run servers on another computer, like a spare PC in the cupboard or a rented
Linux box, and show them in the app on your own computer, next to the ones that run there.
You start, stop, configure and back them up the same way.

Raptr reaches the other machine over **SSH**, with the keys and settings you already use
for `ssh` in a terminal. There's nothing to open on your router, no account, and Raptr
never asks for or keeps a password.

## What you need

- **The other machine** runs Linux or macOS, and you can sign in to it with SSH **without
  a password prompt** (an SSH key, or your SSH agent). If `ssh box` works in a terminal and
  doesn't ask for a password, Raptr can reach it. (Windows as the *other* machine isn't
  supported yet.)
- **Your computer** has the `ssh` command. macOS and Linux have it; on Windows 10 and 11
  it's built in (Settings → Optional features → OpenSSH Client if it's missing).

Raptr doesn't need to be on the other machine yet: it offers to install it for you.

## Add a machine

1. Open **Settings → Machines** and click **Add a machine**. (Once you have one, the
   sidebar's **+** menu has *Add a machine…* too.)
2. Type its **SSH host**: a name or address (`192.168.1.20`, `me@box.example.com`), or a
   `Host` from your `~/.ssh/config`, which Raptr offers to pick from. A name for it is
   optional.
3. Click **Add machine**. Raptr signs in and checks for Raptr there:
   - **Ready**: its servers show in the sidebar.
   - **Raptr isn't on it yet**: click **Install Raptr there**. Raptr runs the
     [install script](/docs/headless/) on that machine with `--service`, so it starts with
     the machine and keeps running when you're signed out. You see what it's doing as it
     goes.
   - **Raptr isn't running there**: click **Start it**.

If it can't sign in, Raptr says why in plain words (the name doesn't resolve, the machine
doesn't answer, SSH asked for a password). Fix that with `ssh` in a terminal, then try
again.

## Using it

With a machine added, the sidebar groups your servers by machine: your computer first,
then each machine with a dot for its connection and its Raptr version. Click a server to
open it; everything works as it does for servers on your computer.

Right-click a machine for **Reconnect**, **Rename**, **Remove** and, if you've picked a
terminal in Settings → Editors & terminals, **Open a terminal there** (`ssh` to it).
Removing a machine only makes Raptr forget it: its servers keep running there.

To make a new server on a machine, use **New server** and pick the machine at the top.

### What's different on another machine

Some things open apps or pick files *on the computer you're sitting at*, so they don't
make sense for a machine elsewhere. Raptr hides them there, and offers the version that
works instead:

| On your computer | On another machine |
|---|---|
| Open in your editor, Show in Finder, Open a terminal here | Open the file in Raptr's own editor |
| Add files from this computer (a path) | **Upload files…**, with progress |
| Save a copy… | **Download**, with progress |
| Import a server folder | **Upload a server (.zip)**: Raptr uploads it and sets it up there |
| Ask AI | Not available yet |

Uploads go in pieces and check the file when it's done, so a large world or modpack
arrives whole. A dropped connection carries on where it stopped.

### When a machine can't be reached

If the machine goes to sleep or its network drops, Raptr keeps showing its servers as it
last saw them, greyed out, and reconnects by itself, waiting a little longer each time.
**Reconnect now** tries straight away. The servers themselves keep running on that machine
the whole time; only the app's view of them pauses.

### Updates

The app works with a machine whose Raptr is one minor version older or newer (an app on
0.2 with a machine on 0.1, say). When a machine's Raptr is older than that, its page says
so, with an **Update** button that runs `raptr update` there. When it's newer than the
app, update the app.

## From the command line and AI tools

The `raptr` command and `raptr mcp` reach a machine with `--machine <name>`, through the
same SSH connection. See the [command line](/docs/cli/) and [AI tools](/docs/ai-tools/)
pages.
