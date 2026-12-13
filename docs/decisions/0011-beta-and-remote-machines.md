# 0011: A beta first, with your servers on any machine

Status: proposed (2026-12-12)

## Context
The roadmap shipped the desktop app as 1.0, remote servers as release 2 and our own relay
as release 3. Two things changed:

- The first public release should be a **beta**, not 1.0. Raptr is big (352 eggs,
  databases, blueprints, five container engines) and has only run on a Mac. A beta says
  "expect rough edges" and leaves room to fix them before promises are made.
- Running servers on **another machine** (a spare PC, a rented box) should be in the beta
  too, not wait for a "version 2". It's what many people want once one server works.

Most of the groundwork exists: one engine owns each machine ([0001](0001-control-protocol.md)),
every client speaks the same typed protocol, `raptr serve` runs headless with an install
script and a systemd service, and the app talks to the engine only through a transport
(`tauri` today, `fake` in tests).

## Decision

### Versions
- The first public release is **`0.1.0-beta.1`**. Later betas count up
  (`0.1.0-beta.2`, …), and a beta that adds a big feature moves the minor version
  (`0.2.0-beta.1`). 1.0 comes when the beta has run on real Windows and Linux machines,
  remote machines work, and the formats are ready to freeze.
- A prerelease version already means a beta build: the Beta update channel, the BETA
  badge and the developer tools. Every beta is a GitHub prerelease, so stable-channel
  users never get one.
- **What freezes when.** The egg format and the protocol still change freely until 1.0.
  The **data folder** doesn't: from the first beta, people have real servers in it, so
  every change to it comes with a migration and a test.

### Remote machines in the beta, in three steps
Each step is its own beta, and each is useful on its own.

**Beta 1: the desktop app, plus machines you reach over SSH.** Nothing hosted is needed.
- **`raptr proxy`** connects stdin and stdout to the machine's control socket. So
  `ssh box raptr proxy` is a full protocol connection, using the SSH keys, agent and
  `~/.ssh/config` people already have. No new open ports, and no passwords in Raptr.
- **Add a machine** in the app: an SSH address (or a `Host` from `~/.ssh/config`). Raptr
  checks that `raptr` is there and the engine is running, and offers to install it
  (`install.sh --service`) when it isn't. Machines appear as groups in the sidebar, each
  with its state ("connected", "reconnecting", "engine 0.1.0-beta.1, update available").
- **One app, many engines.** Each machine gets its own protocol client, query cache and
  event stream. Server ids are scoped by machine (`box/smp`), and routes carry the
  machine (`/m/box/server/smp`). The local engine is the machine "This Mac" or "This PC".
- **Local-only features hide on remote machines.** "Open in editor" or "Open in
  terminal" over SSH, revealing files in Finder, and importing a local folder become
  "Copy files to the machine". Raptr uploads the files with new chunked file methods
  (`file_upload_begin/chunk/end`, `file_download`), not by sending a local path. Each
  method declares `local_only`, so the app knows from the protocol what to hide.
- **The engine checks who's calling.** A caller is the owner (the local socket, or SSH
  as the machine's user, both trusted as they are today) or holds a device token (below).
  Every method declares the permission it needs (the permission names in
  [0005](0005-organisations.md)), and the engine checks it before running. This is
  0005's "permission checks in the engine first", and later steps build on it.
- **Version handshake.** `hello` returns the engine's version and protocol version. The
  app works with engines one minor version apart (older or newer) and says clearly when
  one needs updating. Headless engines update with `raptr update`, through the same
  signed releases and channels as the app.
- **Services everywhere.** `install.sh --service` sets up systemd (exists), launchd on
  macOS, and a Windows service (or a per-user scheduled task when not admin), so
  `raptr serve` survives reboots.
- **AI tools reach remote machines.** `raptr mcp --machine box` works over the same SSH
  proxy.

**Beta 2: Raptr Cloud, with the web and phone app.** For machines you can't SSH to, and
for using Raptr from a browser or phone. This is [0002](0002-link-and-tunnel.md)'s
Remote access (Link).
- **Raptr Cloud** (Cloudflare Workers, Durable Objects, D1, Hono; `web/apps/cloud`):
  - accounts with passkeys;
  - pairing a machine by code or QR, from the machine (`raptr link`) or from the app;
  - one Durable Object per machine, holding the engine's outbound WebSocket;
  - the device list and revoking a device.
- **Link tokens.** At pairing, the engine pins Link's public key. Every request through
  Link carries a short-lived token (minutes) naming the user, device and permissions,
  which the engine checks itself. A compromised Link can't grant access it didn't sign.
- **The web app at `app.raptr.dev`**: the same React app with a `websocket` transport and
  the local-only features hidden, deployed separately from the site
  ([0004](0004-website-and-web-app.md)). The phone app is the same app, installable from
  the browser (PWA); a store app only when push notifications need one.
- **The desktop app** can use Link for a machine as well as SSH.
- **End-to-end encryption** (Link forwards only sealed messages) is on by default for
  personal use. Teams' per-device keys come in beta 3.

**Beta 3: teams.** [0005](0005-organisations.md) as written:
- organisations that own machines;
- roles (Owner, Admin, Operator, Viewer) and per-server grants;
- invites with passkeys;
- protected servers;
- the audit log (who, what, when, from which device and tool);
- service accounts and API tokens for AI agents and CI, scoped like people.

Then **1.0**: the beta's fixes, real Windows and Linux runs, frozen formats with
migrations. **Release 3** (our own relay and `name.raptr.games`) stays after 1.0.
playit.gg keeps working throughout.

### Why this order
- **SSH first** because it needs nothing hosted, costs nothing to run, works for the
  people most likely to have a second machine (they already SSH into it), and forces
  the hard parts every later step needs: many engines in one app, permissions in the
  engine, chunked files, version skew.
- **Cloud second** because it needs the owner's Cloudflare account, domains, passkey
  setup and running costs, and its security model (pinned keys, short-lived tokens)
  sits on the engine's permission checks from beta 1.
- **Teams last** because they're only safe once both of those are solid.

## Work, as pull requests

**Before the first beta**
1. **Version to `0.1.0-beta.1`**: release notes, changelog, site and roadmap say beta;
   the data-folder migration rule; a check that the beta is a prerelease.
2. **The audit's fixes** (the project-wide audit run alongside this plan).

**Beta 1 (SSH machines)**
3. **Engine: callers and permissions.** A `Caller` on every request, a permission on
   every method (checked by a test: no method without one), and device tokens
   (`raptr devices add/list/revoke`, stored hashed).
4. **Engine: chunked files and `local_only`.** Upload and download methods with resume
   and limits; `local_only` on methods that need this computer; protocol tests.
5. **`raptr proxy`** and the SSH transport in `@raptr/protocol`. Desktop side: Rust
   spawns the system `ssh` and pipes frames, so the web view never runs `ssh` itself.
   A contract test runs against an engine in a container reached over SSH.
6. **The app: machines.** Clients per machine, machine-scoped routes and ids, sidebar
   groups, connection states, Add a machine (check and install), local-only features
   hidden, uploads instead of paths.
7. **Services and updates.** launchd and Windows service in `install.sh` / `install.ps1`,
   `raptr update`, and the version handshake with the "update this machine" banner.
8. **MCP remote** (`--machine`), plus docs: "Your servers on another machine".

**Beta 2 (Raptr Cloud)**
9. Cloud: accounts and passkeys, D1 schema, deploy setup (the owner's account).
10. Pairing, the per-machine Durable Object, the engine's Link client, token signing
    and checking.
11. The `websocket` transport, the web app build and deploy, PWA install.
12. End-to-end encryption, device revocation, the security review of Link.

**Beta 3 (teams)**
13. Organisations, roles and grants (Cloud and engine).
14. Invites, protected servers, the audit log and its export.
15. Service accounts and API tokens; MCP with scoped rights.

## What the owner needs to do
- **Before beta 1:** the existing checklist in the roadmap (Actions billing, signing
  secrets, the updater key, yolks published), tagged as `v0.1.0-beta.1`.
- **Before beta 2:** a Cloudflare account for Raptr Cloud, `api.raptr.dev` and
  `app.raptr.dev` on it, and a budget for Workers, Durable Objects and D1 (small at
  first: billed per request and per connected machine).
- **Before beta 3:** an email sender for invites, and a short privacy policy and terms
  for accounts.

## Consequences
- The roadmap's "Release 1 / 2" become "the beta" (three steps) and 1.0. Release 3 is
  unchanged.
- From the first beta, the data folder needs migrations, which costs a little on every
  change to stored state.
- Every new protocol method needs a permission and a `local_only` answer. A test keeps
  that true.
- People can run Raptr on a headless box and drive it from their Mac in beta 1, with no
  account and nothing hosted.
