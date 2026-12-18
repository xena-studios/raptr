# 0012: Guest engines: other apps hosting with Raptr's engine

Status: proposed (2026-12-17)

## Context
Amber, a Minecraft client from the same team, lets players host a server for their
friends from inside the game launcher, "powered by Raptr". It ships the `raptr` binary
and drives it through the control protocol ([0001](0001-control-protocol.md)), on the
same data folder as the Raptr app, so a server made in Amber is a Raptr server: the Raptr
app shows it, and its console, files, backups, schedules and machines are there for
whoever wants more.

One process owns a data folder ([0001](0001-control-protocol.md)). Until now there were
two owners, and they met like this:

- **The app is running, and a client comes along** (`raptr`, `raptr mcp`, Amber): the
  client connects to the app's socket. This already works.
- **`raptr serve` is running, and the app opens:** the app said "Raptr is already
  running" and quit. That's right for an engine the person set up themselves (the service
  `install.sh --service` makes): it's theirs, and the app shouldn't take it over. It's
  wrong for an engine Amber started on the side: someone who opens Raptr to look at the
  server their friends are on would be told to go and stop a process they never started.

Running servers can't move between processes: the owner holds each server's process and
its console. So a second owner can't simply attach; one of them has to step aside.

## Decision
- **A guest engine** is `raptr serve --guest <app>`: an engine another app starts for
  itself. It's an ordinary owner (socket, schedules, sharing, servers set to start), and
  `hello` says `"guest": "<app>"`.
- **The app takes over from a guest.** When the app opens and a guest owns the folder,
  it calls **`handoff`** (`Client::take_over_from_guest`): the guest stops its servers so
  they save, notes them in the same resume list an app update uses
  (`cache/resume.json`), answers, lets go of the socket and the folder lock, and exits.
  The app then starts as the owner, and `start_autostart_servers` starts the noted
  servers again. Players see a short restart (a server's stop and start), which is the
  price of one owner.
- **Nothing else steps aside.** `handoff` fails on the app and on a plain `raptr serve`,
  and only callers on this computer may ask (it's `admin`, `local_only`, and refused for
  Raptr Cloud callers).
- **When the app can't own the folder, it's a client of whoever does**
  (`control::claim`, the app's `owner` module). A guest's app may start a guest again in
  the moment between the old one letting go and the app owning the folder (Amber did in
  packaged QA, and the app sat on "Raptr is still starting"): that guest is asked to
  hand over too. After two handoffs, or when the owner isn't a guest (`raptr serve`, the
  service), the app connects to the owner's socket and its window works through that,
  as any client's would. When that owner goes away, the app claims the folder again,
  and owns it once nobody else does. While it claims, the window's calls wait (up to 30
  seconds); once there's an engine, the window reads everything again. An owner that
  holds the folder without answering is said in a dialog, and the app keeps trying.
- **Guests start only when nobody owns the folder.** Amber connects to whoever owns it
  (the app or any `raptr serve`) and starts `raptr serve --guest amber` only when
  nothing answers. When the owner goes away (the app quits, or a guest hands over),
  Amber's connection drops; it reconnects to the new owner, or starts a guest again.
- **Amber's side of the protocol** is the same as every client's: `create_server` (now
  also from a Modrinth modpack: `"modpack": "<version id>"`), `start`, `stop`,
  `server_status` (now with `modpack`, the pack it was made from, so Amber can build
  invite links: `amber://join/<address>?pack=modrinth:<version_id>`), sharing, and the
  event stream.

## Consequences
- The app and Amber can open in either order without anyone stopping a process by hand.
- A server's data never forks: one data folder, one owner, the same `raptr.toml`.
- Handing over restarts the servers that were running. Keeping them running across
  owners would need the engine to re-adopt server processes and their consoles, which
  it doesn't do today; it's not worth it for a moment's restart when the app opens.
- With an engine the person runs as a service, the app is its client: the window works,
  but the servers stay that engine's (the tray and notifications follow only servers
  the app's own engine runs). Stopping the service and opening the app again makes the
  app the owner.
