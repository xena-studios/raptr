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

For a machine you can't reach over SSH, or to use Raptr from a browser or your phone, see
[Raptr Cloud](/docs/raptr-cloud/).

## What you need

- **The other machine** runs Linux or macOS, and you can sign in to it with SSH **without
  a password prompt** (an SSH key, or your SSH agent). If `ssh box` works in a terminal and
  doesn't ask for a password, Raptr can reach it. (Windows as the *other* machine isn't
  supported yet.)
- **Your computer** has the `ssh` command. macOS and Linux have it; on Windows 10 and 11
  it's built in (Settings → Optional features → OpenSSH Client if it's missing).

Raptr doesn't need to be on the other machine yet: it offers to install it for you.

## Add a machine

1. Open **Settings → Machines** and click **Add a machine**. (The sidebar's **+** menu
   has **Add a machine…** too.)
2. Type its **SSH host**: a name or address (`192.168.1.20`, `me@box.example.com`), or a
   `Host` from your `~/.ssh/config`, which Raptr offers to pick from. A name for it is
   optional.
3. Click **Add machine**. Raptr signs in and checks for Raptr there:
   - **Raptr is there and running:** its servers show in the sidebar.
   - **Raptr isn't on it yet:** click **Install Raptr there**. Raptr runs the
     [install script](/docs/headless/) on that machine, which sets Raptr up as a service
     so it starts with the machine, and you see what it's doing as it goes.
   - **Raptr isn't running there:** click **Start it**.

Whether Raptr keeps running there with nobody signed in depends on the machine:

- **Linux:** the service is a systemd user service, and the script turns on *lingering*
  for that user so it runs from boot and after you sign out. That can need an
  administrator; if it couldn't, Raptr says so, and `sudo loginctl enable-linger <user>`
  on the machine fixes it.
- **macOS:** it's a launch agent, which runs while you're logged in to the Mac (it starts
  when you log in). For a Mac that serves with nobody logged in, turn on automatic login;
  see [running headless](/docs/headless/).

### If you sign in as root

Raptr runs game servers as a normal user, never as root. If your SSH host signs in as
`root` (common on a fresh rented server), Raptr asks **Make a user for Raptr on <host>?**
and, with **Make the user and install**, it:

- makes a user called `raptr` there,
- lets the SSH keys that sign in as root sign in as `raptr` too,
- turns on lingering for it, so its services keep running when nobody is logged in,
- installs Raptr for `raptr`, and signs in as `raptr` from then on.

### The machine's SSH key

The first time Raptr connects to a machine your computer hasn't signed in to before, it
trusts the machine's SSH host key, as answering "yes" to `ssh`'s question would, and
remembers it in `~/.ssh/known_hosts`. From then on a different key is refused, so an
impostor can't take its place later. To be sure the first one was right, compare the
fingerprint `ssh-keygen -lF <host>` shows on your computer with
`ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` on the machine itself. If the machine
was reinstalled and its key really changed, remove the old one with
`ssh-keygen -R <host>`.

If it can't sign in, Raptr says why in plain words (the name doesn't resolve, the machine
doesn't answer, SSH asked for a password). Fix that with `ssh` in a terminal, then try
again.

## Using it

With a machine added, the sidebar groups your servers by machine: your computer first,
then each machine with a dot for its connection. Click a server to open it; everything
works as it does for servers on your computer.

Right-click a machine for **Reconnect**, **Rename…**, **Remove…** and, if you've picked a
terminal in **Settings → Editors & terminals**, **Open a terminal there** (`ssh` to it).
Removing a machine only makes Raptr forget it: its servers keep running there.

To make a new server on a machine, open **New server** and pick the machine next to
**On** at the top.

### What's different on another machine

Some things open apps or pick files *on the computer you're sitting at*, so they don't
make sense for a machine elsewhere. Raptr hides them there, and offers the version that
works instead:

| On your computer | On another machine |
|---|---|
| Open in your editor, Show in Finder, Open a terminal here | Open the file in Raptr's own editor |
| **Add files from this computer…** | **Upload files…**, with progress |
| **Save a copy…** | **Download**, with progress |
| Import a server folder or archive | **Upload a server (.zip)**: Raptr uploads it and sets it up there |
| **Ask AI** on a crash | Not available yet |

Uploads go in pieces and check the file when it's done, so a large world or modpack
arrives whole. A dropped connection carries on where it stopped.

### When a machine can't be reached

If the machine goes to sleep or its network drops, Raptr keeps showing its servers as it
last saw them, greyed out, with a note that it can't be reached right now. It reconnects
by itself, waiting longer each time (up to a minute), so a machine that's off isn't asked
to sign you in over and over. **Reconnect now** tries straight away. The servers
themselves keep running on that machine the whole time; only the app's view of them
pauses.

## Updates

Raptr on another machine updates separately from the app on your computer.

- **From the app:** when a machine's Raptr is too old for your app, its page says
  "*box* runs Raptr *version*; update it to use everything", with an **Update** button.
  It runs `raptr update` there over SSH and shows what it's doing.
- **On the machine:** `raptr update` downloads the newest release, checks it, replaces
  the `raptr` command and restarts the service. Restarting stops the servers it runs
  (they save first); servers set to **Start when Raptr opens** start again with it.
  `raptr update --check` only says whether there's a newer one.
- **A machine that also has the Raptr app on it** updates through the app instead; its
  `raptr` command comes with the app.

The app and a machine work together when their versions are at most one minor version
apart (an app on 0.2 with a machine on 0.1, say). Further apart than that, the app asks
you to update whichever is older: the machine, as above, or the app itself when the
machine is newer.

Raptr doesn't update machines by itself: you choose when, since updating restarts the
servers there.

## From the command line and AI tools

The `raptr` command and `raptr mcp` reach a machine with `--machine <name>`, through the
same SSH connection. See the [command line](/docs/cli/) and [AI tools](/docs/ai-tools/)
pages.
