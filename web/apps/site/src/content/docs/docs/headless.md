---
title: Running headless
description: Run Raptr on a Linux server with no screen using raptr serve, install it with one command, and keep it running with systemd.
---

`raptr serve` runs Raptr's engine without a window: your servers, their schedules and
Share online, on a machine you reach over SSH, like a spare PC or a rented Linux box.

## Install

```sh
curl -fsSL https://raptr.dev/install.sh | sh
```

The script works out your OS and processor, downloads the `raptr` command from the latest
release, checks its SHA-256 checksum against the release's checksums file, and installs
it to `~/.local/bin` (or `/usr/local/bin` when run as root). It changes nothing else.

Options go after `sh -s --`:

| Option | What it does |
|---|---|
| `--service` | Also set up a systemd user service so `raptr serve` starts on its own (below) |
| `--dir <path>` | Install `raptr` into this folder instead |

```sh
curl -fsSL https://raptr.dev/install.sh | sh -s -- --service
```

Prefer to read a script before running it? Download it first:
`curl -fsSLO https://raptr.dev/install.sh`, read it, then `sh install.sh`.

## Run it

```sh
raptr serve
```

Leave it running (in `tmux`, `screen`, or as a service). In another terminal, on the same
machine, use the usual [commands](/docs/cli/):

```sh
raptr create smp --recipe minecraft-paper --accept-eula
raptr start smp
raptr console smp --follow
```

Docker games need Docker Engine (or Podman) on the machine; Minecraft, Terraria and the
built-in Steam games don't.

## Keep it running with systemd

`--service` writes a systemd **user** service, so Raptr runs as you (not root) and your
server files stay yours. To do it by hand, save this as
`~/.config/systemd/user/raptr.service`:

```ini
[Unit]
Description=Raptr (raptr serve)
After=network-online.target

[Service]
ExecStart=%h/.local/bin/raptr serve
Restart=on-failure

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

Without `enable-linger`, systemd stops user services when you log out.

## One owner per data folder

Only one program runs a data folder's servers at a time. On a desktop computer, that's
the Raptr app while it's open; `raptr serve` won't take over from it. On a server,
`raptr serve` is the owner, and every `raptr` command on that machine talks to it.

## Controlling it from elsewhere

For now, control a headless Raptr from the machine itself (over SSH). Controlling your
servers on other machines from the desktop app, the web and your phone arrives in a
later release with Raptr Cloud.
