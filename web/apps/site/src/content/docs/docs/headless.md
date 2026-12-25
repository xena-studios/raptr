---
title: Running headless
description: Run Raptr on a Linux or Mac machine with no screen. Install raptr serve with one command, keep it running as a service, and update it.
---

`raptr serve` runs Raptr's engine without a window: your servers, their schedules and
Share online, on a machine you reach over SSH, like a spare PC or a rented Linux box.

## Install

```sh
curl -fsSL https://raptr.dev/install.sh | sh
```

The script works out your OS and processor, downloads the `raptr` command from the latest
release, checks its SHA-256 checksum against the release's checksums file, installs it to
`~/.local/bin`, and starts `raptr serve` as a service that comes back with the machine:
systemd on Linux, launchd on macOS (below). It changes nothing else.

Run it as the user who should own your servers, not root. On a rented server where you
sign in as root, let it make a user for Raptr:

```sh
curl -fsSL https://raptr.dev/install.sh | sh -s -- --user raptr
```

That makes the user `raptr` (if it doesn't exist), lets the SSH keys that sign in as root
sign in as `raptr` too, keeps its services running when nobody is logged in, and installs
Raptr and its service for it. From then on, sign in as `raptr` (`ssh raptr@your-server`).
The Raptr app offers the same when you add a machine reached as root. Without `--user`,
as root it only installs the command to `/usr/local/bin` and says this.

Use `ssh` (or `machinectl shell raptr@`) to work as that user, not `su`: a `su` session
has no systemd user session, so `systemctl --user` doesn't work there.

If the Raptr desktop app is installed on the same computer, the installer leaves the
service out: the app runs the engine itself while it's open, and the two can't run at
once. Add `--service` to set it up anyway (quit the app first). On a machine without
systemd it installs the command and you run `raptr serve` yourself.

The installer runs the downloaded `raptr --version` before installing it, so a build this
system can't run stops there. Run again over an existing install, it updates it; if
servers are running, it asks before restarting the service (or, with no terminal to ask
in, leaves the old version running and says how to switch).

Options go after `sh -s --`:

| Option | What it does |
|---|---|
| `--no-service` | Just install the command; run `raptr serve` yourself |
| `--service` | Require the service: fail instead of skipping it |
| `--user <name>` | As root on Linux: make this user and set Raptr up for it |
| `--restart` | Restart a running service on a re-run, even with servers running |
| `--dir <path>` | Install `raptr` into this folder instead |
| `--version <v>` | Install this release instead of the latest |

```sh
curl -fsSL https://raptr.dev/install.sh | sh -s -- --no-service
```

Prefer to read a script before running it? Download it first:
`curl -fsSLO https://raptr.dev/install.sh`, read it, then `sh install.sh`. To remove
Raptr again, see [Uninstall Raptr](/docs/uninstall/).

## Run it

```sh
raptr serve
```

The installer already does this as a service. If you used `--no-service`, leave it running
in `tmux` or `screen`. In another terminal, on the same machine, use the usual
[commands](/docs/cli/):

```sh
raptr create smp --egg minecraft/paper --accept-eula
raptr start smp
raptr console smp --follow
```

Servers that run in a container need Docker Engine (or Podman) on the machine;
Minecraft, Terraria and the popular Steam games run without one.

## Keep it running with systemd

The installer writes a systemd **user** service, so Raptr runs as you (not root) and your
server files stay yours. To do it by hand, save this as
`~/.config/systemd/user/raptr.service`:

```ini
[Unit]
Description=Raptr (raptr serve)

[Service]
ExecStart=%h/.local/bin/raptr serve
Restart=on-failure
# Stop raptr first so it stops the game servers and they save; anything left after
# 150 seconds is killed.
KillMode=mixed
TimeoutStopSec=150

[Install]
WantedBy=default.target
```

Then:

```sh
systemctl --user daemon-reload
systemctl --user enable --now raptr
loginctl enable-linger "$USER"     # keep it running after you log out
journalctl --user -u raptr -f      # its log
```

Without `enable-linger`, systemd stops user services when you log out. The installer
tries to turn it on for you; if that needs an administrator, it prints the `sudo`
command to run. The app checks this too after installing on a machine, and shows the
command when it's still off.

## Keep it running on a Mac (launchd)

On macOS, the installer writes a launchd agent,
`~/Library/LaunchAgents/dev.raptr.serve.plist`, and starts it (`launchctl bootstrap
gui/$UID`). It starts again when you log in and if it stops unexpectedly; its log is
`~/Library/Logs/raptr.log`.

```sh
launchctl print gui/$(id -u)/dev.raptr.serve       # is it up?
launchctl kickstart -k gui/$(id -u)/dev.raptr.serve  # restart it
```

An agent runs while you're logged in. To keep a Mac serving with nobody logged in,
turn on automatic login for that user (System Settings → Users & Groups).

## Update it

```sh
raptr update --check   # is there a newer version?
raptr update           # download it, check it, swap it in and restart the service
```

`raptr update` downloads the newest release's `raptr` for this machine, checks it
against the release's SHA-256 checksums, replaces the binary in one step, and restarts
the systemd or launchd service if it's running. `raptr serve` mentions it in its log
once a day when a newer version is out (turn that off with
`check_for_updates = false` in the data folder's `settings.toml`). The desktop app updates
itself; this is for machines with only the `raptr` command.

## One owner per data folder

Only one program runs a data folder's servers at a time. On a desktop computer, that's
the Raptr app while it's open; `raptr serve` won't take over from it. On a server,
`raptr serve` is the owner, and every `raptr` command on that machine talks to it.

## Controlling it from elsewhere

Add the machine to the Raptr app on your computer, and its servers show up beside your
own: Raptr reaches it over SSH, with your usual keys, and nothing else needs opening.
From a terminal, the same works with `--machine`:

```sh
raptr machines add box               # an SSH host, or a Host from ~/.ssh/config
raptr list --machine box
raptr console smp --follow --machine box
raptr mcp --machine box              # AI tools, on that machine's servers
```

Under the hood, Raptr runs `ssh box raptr proxy`, which connects that SSH session to the
engine there. `raptr proxy --start` starts the engine first if it isn't running (the
service if there is one, else `raptr serve` in the background). The machine must be
Linux or macOS; a Windows machine can't be reached this way yet. See
[the command line](/docs/cli/#other-machines), and for the app,
[your servers on another machine](/docs/other-machines/).

For blueprints in private repos, sign the machine in to GitHub: `raptr github login`
there, or `raptr github login --machine box` from here. A token set in your shell isn't
seen by the service. See [private repos](/docs/blueprints/#private-repos).

## Through Raptr Cloud

For a machine you can't reach over SSH (behind a router you don't control, or from a
browser or phone), link it to your Raptr Cloud account. Nothing needs opening: the
machine dials out.

```sh
raptr link             # shows a code: enter it in the Raptr app (Add a machine, With a code)
raptr link status      # linked? connected? how many sessions?
raptr unlink           # forget the link (Raptr Cloud is told if it's connected)
```

`raptr serve` must be running: it keeps the connection, and reconnects by itself after a
network drop or a restart. The link lives in the data folder's `link.toml` (readable by
you only), with the machine's own key and the Raptr Cloud key it trusts.

Every session is end-to-end encrypted between your device and this machine, so Raptr
Cloud relays only sealed messages. The machine checks every request itself: a signed
token from Raptr Cloud says who's asking and what they may do. Things that only make
sense at the computer itself (opening an editor, reading a local path, linking and
unlinking) never work through Raptr Cloud.

Two settings in `settings.toml` (changeable only on the machine itself):
`cloud_link = false` keeps the link but stays offline, and
`cloud_allow_unencrypted = true` accepts sessions without end-to-end encryption, for
debugging a self-hosted Raptr Cloud only. Link to a self-hosted one with
`raptr link --cloud https://cloud.example.com` (or `RAPTR_CLOUD_URL`).
