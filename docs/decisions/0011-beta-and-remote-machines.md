# 0011: Raptr 0.1, a beta with your servers on any machine and teams

Status: accepted (2026-12-12); steps 1, 2 and 3 built. What changed since is in the note at the end (2026-12-17).

## Context
The roadmap shipped the desktop app as 1.0, remote servers as release 2 and our own relay
as release 3. Two things changed:

- The first public release should be a **beta**, not 1.0. Raptr is big (352 eggs,
  databases, blueprints, five container engines) and has only run on a Mac. A beta says
  "expect rough edges" and leaves room to fix them before promises are made.
- Running servers on **another machine** (a spare PC, a rented box), the web and phone
  app, and teams should all be in the first release, not wait for a "version 2". They're
  what many people want once one server works.

Most of the groundwork exists: one engine owns each machine ([0001](0001-control-protocol.md)),
every client speaks the same typed protocol, `raptr serve` runs headless with an install
script and a systemd service, and the app talks to the engine only through a transport
(`tauri` today, `fake` in tests).

## Decision

### Versions
- The first release is **`0.1.0`**: a plain version, no prerelease tag, called a beta in
  words. Each big release after it moves the minor version (`0.2.0`, `0.3.0`, …), with
  patch releases (`0.1.1`) for fixes. 1.0 comes when Raptr has run on real Windows and
  Linux machines and the formats are ready to freeze.
- 0.x releases are ordinary GitHub releases on the Stable update channel. The Beta channel
  stays for prereleases (`0.2.0-rc.1`), if they're ever wanted.
- **What freezes when.** The egg format and the protocol still change freely until 1.0.
  The **data folder** doesn't: from 0.1, people have real servers in it, so every change
  to it comes with a migration and a test.

### What 0.1 holds, built in three steps
All three ship together in 0.1.0. They're built in this order because each one rests on
the one before, and each is tested and merged on its own along the way.

**Step 1: machines you reach over SSH.** Nothing hosted is needed.
- **`raptr proxy`** connects stdin and stdout to the machine's control socket. So
  `ssh box raptr proxy` is a full protocol connection, using the SSH keys, agent and
  `~/.ssh/config` people already have. No new open ports, and no passwords in Raptr.
- **Add a machine** in the app: an SSH address (or a `Host` from `~/.ssh/config`). Raptr
  checks that `raptr` is there and the engine is running, and offers to install it
  (`install.sh --service`) when it isn't. Machines appear as groups in the sidebar, each
  with its state ("connected", "reconnecting", "engine 0.1.0, update available").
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

**Step 1 as built** (engine and CLI). Choices made while building it:
- **The system `ssh`, no SSH library.** Options: `-T`, `BatchMode=yes` (keys and agent
  only, never a prompt), `ConnectTimeout=10`, `ServerAliveInterval=15`, and
  `StrictHostKeyChecking=accept-new`: a new machine's host key is accepted the first
  time (what everyone answers "yes" to anyway), a changed one never is. Hosts, users and
  key paths that could read as an option (a leading `-`) or hold spaces are refused.
  `RAPTR_SSH` names another ssh program (a wrapper) for power users and tests.
- **Windows is a client only.** The app on Windows reaches machines with `ssh.exe`; a
  Windows machine can't be reached in 0.1. `raptr proxy` still says the token `hello` on
  Windows, and the engine lets a connection that's already signed in say `hello` again
  without the token, so the proxy stays byte for byte.
- **The protocol version stays 1.** `hello.machine`, the new methods and the method
  table's `permission` and `local_only` are additions an older client ignores. Version
  skew is decided by Raptr's own version instead: `protocol::compatible` (same major
  version, at most one minor version apart, the side behind updates; mirrored in
  `@raptr/protocol` and tested against the examples published in protocol.json).
- **Permissions.** Reads that reveal nothing private (lists, status, the catalog,
  network checks) need `status`; database methods and app-level settings, eggs, imports
  and machines need `admin`; per-server changes use 0005's names. `local_only` is a hint
  to clients (the engine doesn't refuse these calls): `raptr mcp --machine` leaves those
  tools out, and the app hides them. *(Note, 2026-12-17: the engine now refuses
  `local_only` methods from any caller that isn't local, such as a Raptr Cloud session.)*
- **Chunked files.** 1 MiB chunks (base64 in the line), at most 16 uploads at once,
  dropped after 10 idle minutes. A chunk may repeat bytes already received, so a retry
  is harmless and an empty chunk at offset 0 says where to resume. The SHA-256 is checked
  at the end, then the file is renamed into place (after checking again that it's
  inside the server's folder). Importing on another machine reuses the same methods:
  `staging_upload_begin` uploads into the engine's `tmp/staged-<id>/` and returns the
  path to pass to `import_server` or `egg_import`; staged files go after a day or at the
  next start.
- **Machines live in `<data>/machines.toml`**, read fresh on every call (no cache to go
  stale between the app and the CLI). `machine_add` saves a machine once SSH works, even
  when Raptr isn't installed or running there, and says which, so the app can offer to
  install or start it. Installing, starting and updating run over SSH from this
  computer (`machine_install`, `machine_start`, `machine_update`), so they work even
  when the engine there is too old to understand the protocol.
- **`raptr proxy --start`** starts the service when there is one (systemd, or launchd's
  `dev.raptr.serve`), else `raptr serve` detached, logging to `<data>/logs/serve.log`.
- **`raptr update`** takes GitHub's `releases/latest` (stable releases only), checks the
  archive against the release's `SHA256SUMS`, renames the new binary over the old one,
  and restarts the service if it runs. It refuses inside the desktop app, which updates
  itself.

**Step 2: Raptr Cloud, with the web and phone app.** For machines you can't SSH to, and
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
- **The web app at `cloud.raptr.dev`**: the same React app with a `websocket` transport and
  the local-only features hidden, served by Raptr Cloud's Worker, apart from the site
  ([0004](0004-website-and-web-app.md)). The phone app is the same app, installable from
  the browser (PWA); a store app only when push notifications need one.
- **The desktop app** can use Link for a machine as well as SSH.
- **End-to-end encryption** (Link forwards only sealed messages) is on by default for
  personal use. Teams' per-device keys come in step 3.

**Step 2 as built: the engine** (`integrations::link`, `raptr link`). The wire contract
is [the Link protocol](../link-protocol.md); choices made while building the engine's side:
- **Pairing goes through the running engine.** `link_start`, `link_status`,
  `link_cancel` and `unlink` are `admin` and `local_only`; `raptr link` calls them and
  waits for the code to be claimed. The engine makes the Ed25519 machine key, polls with
  signed requests, and only then writes `<data>/link.toml` (0600): machine id, org, the
  Cloud URL it dials, the issuer tokens name, the pinned Cloud key and its own key. A
  damaged link.toml is an error, never silently "not linked". Without a running engine,
  `raptr link status` and `raptr unlink` work on the file itself.
- **Only the owner connects.** `control::Server::start` starts the Link client next to
  the owner's other jobs; settings changes start or stop it. One outbound WebSocket
  (tokio-tungstenite with rustls and ring, Mozilla roots, the two crates new to the
  workspace), signed auth over Cloud's nonce, a 30 s ping, reconnecting after 75 s of
  silence, with jittered backoff from 1 s to 60 s (reset after a connection that
  lasted a minute).
- **A Cloud session is a control connection.** Each one becomes a
  `control::RemoteSession`: the same request handling, subscriptions and event filter as
  the socket, with `Caller::Link { user, org, device, perms }` and the actor
  `Actor::Cloud("<name> via Raptr Cloud (<device>)")`. The activity log keeps the actor
  word `cloud` and the credit in a new `by` field. `["*"]` maps to every permission;
  unknown names are dropped; a token with none is refused. Link callers never see this
  computer's own events (SSH machines, its Cloud link).
- **Cloud can't change how it's reached.** `cloud_link` (on) and
  `cloud_allow_unencrypted` (off) are app settings that a Link caller's `settings_set`
  can't touch.
- **E2E in Rust with the crates already locked** (`p256`, `hkdf`, `sha2`, `aes-gcm`,
  `ed25519-dalek`), no `ring` for it. The client half (`ClientHandshake`) lives beside
  the engine's, for Rust clients and the tests. Both pass the shared vectors.
- **Limits at the engine, where backpressure can be seen.** 64 sessions; per session
  a bounded output queue (console lines and stats dropped first, as for `subscribe`),
  closed if the socket has no room for 30 s, and up to 64 queued requests. A reply over
  768 KiB becomes an error reply (big files go through `file_download`), and an event
  that big is dropped. Sessions close after 10 idle minutes without a subscription, or
  60 s after their token expires without a renewal. A revoked device's new sessions are
  refused for 10 minutes.
- **An engine can unlink itself.** `raptr unlink` sends `{"t":"unlink"}` on the socket,
  so Cloud drops the machine too (a protocol addition, in the doc and the Worker).
- **Tests.** Unit tests against the shared vectors (tokens, handshake, messages,
  rejects, signatures); an in-process fake Cloud that pairs a real control server and
  relays an E2E session (`tests/link.rs`); and, with `RAPTR_CLOUD_TESTS=1`, the real
  Worker under `wrangler dev` with a real `raptr serve` linked by `raptr link`
  (`pnpm --filter @raptr/cloud e2e:engine`).

**Step 2 as built: the clients** (`@raptr/protocol`, the app, the desktop). Choices made
while building it; the wire is [the Link protocol](../link-protocol.md):
- **The `websocket` transport** is `CloudSession`: a single-use ticket in the URL (never
  the long-lived token), the `open` frame with a link token, then the end-to-end
  handshake, then JSON-RPC lines sealed one per message with LineTransport's semantics.
  The client checks the engine's hello against the machine's Ed25519 key, **pinned on
  first sight** per machine; a different key later stops the session until the machine is
  removed and added again. It renews the token inside the session at 80% of its life,
  pings every 30 s (a socket quiet for 75 s is dropped), and reconnects with a jittered
  backoff (1 s up to 60 s). Signed out, revoked, unlinked, a changed key or a refused
  hello stop it for good; "the engine isn't connected" shows as offline at once while it
  keeps trying. The Link crypto lives in `@raptr/protocol/link`, shared with the Worker,
  and is checked against the shared vectors.
- **The desktop runs Cloud sessions in Rust** (`crates/raptr-desktop/src/cloud.rs`),
  beside the SSH ones and through the same bookkeeping (`remote.rs`), reusing raptr-core's
  Link code (`ClientHandshake`, `Channel`, its TLS config). The device token and the P-256
  device key are in `<data>/cloud.toml` (0600) and never reach the web view, which calls
  Cloud's HTTP API through one command that adds the token. It signs in with the device
  authorization flow: Rust asks for a code, opens the system browser at
  `cloud.raptr.dev/device?code=…`, and polls.
- **The web app keeps its key non-extractable** in IndexedDB (WebCrypto), registered at
  every sign-in; signing out revokes the device and forgets the key. Passkeys via
  `@simplewebauthn/browser` 14.0.0 (the two-week rule).
- **Cloud and SSH machines share routes.** Cloud ids have an underscore (`mch_…`) and SSH
  ids never do, so `/m/<id>/…` and one `Machines` serve both. The engine's `hello` gained
  `link_machine_id`, so a machine reachable both ways shows once: by SSH while it works
  (configurable in Settings → Raptr Cloud), else through Cloud. This computer's own Cloud
  entry never shows.
- **"Link this computer" is one click**: the app calls the engine's `link_start` and
  claims the code for the signed-in account straight away. Other machines link with
  `raptr link` and "Add a machine → With a code from Raptr Cloud" (or `/pair?code=`).
- **The web app is the same React app** built with `build:web` into `dist-web/`: no engine
  of its own (a small stand-in answers the look and text size from the browser's
  storage), no made-up servers, only Cloud machines. Its CSP allows connections to the
  Cloud origin only (set at build time with `VITE_RAPTR_CLOUD_URL`, so a self-hoster
  builds their own), as a `<meta>` and in `_headers` for the static host, with copies of
  `index.html` at `/pair`, `/device` and `/signin` so links work on any static host.
- **PWA, minimal**: a manifest, icons from the app icon, and a service worker that caches
  the shell (the page and its hashed files) and never Cloud's answers. On phones the
  sidebar is a drawer; e2e checks the main screens at 390 px for anything wider than the
  screen.
- **File pieces are 512 KiB** for every machine (was 1 MiB), so a piece fits a Cloud
  message (768 KiB of plaintext) as base64.
- **After the security review:** the machine's owner confirms the account that claimed
  its code before anything links (`pair/confirm`, `link_confirm`, `raptr link`'s y/N; the
  app says yes by itself only for its own claim by the signed-in account); `/device`
  makes you type the code and shows what's asking (`device/lookup`) before Approve, and a
  code is answered once; passkeys need user verification; the cookie is
  `__Host-raptr_session`; rate limits count IPv6 by /64, per account, and failed claims
  globally; the relay evicts the oldest unauthenticated engine socket instead of the
  newcomer and never routes to a replaced one; unencrypted sessions only through a Cloud
  on the same computer; the desktop's Cloud URL is https (http only for loopback) and a
  sign-in keeps the Cloud it started with. The shared vectors gained the failure cases.
- **Accounts are email-based, with optional 2FA** (decided after the first build): an
  account is its email, required and verified. An emailed link makes it and signs in to
  it; GitHub, Google and Discord (optional, each on when set up) need a verified email
  from the provider and join the account with that address. Passkeys and an
  authenticator app (TOTP, secrets sealed with a key derived from the signing key) are
  second factors: with either, every email-link or provider sign-in finishes with one
  (or a recovery code, made with the first factor). A passkey still signs in on its own.
  Turning 2FA off and changing the email need a fresh check
  ([the Link protocol](../link-protocol.md), "Accounts and sign-in").

**Step 3: teams.** [0005](0005-organisations.md) as written:
- organisations that own machines;
- roles (Owner, Admin, Operator, Viewer) and per-server grants;
- invites with passkeys;
- protected servers;
- the audit log (who, what, when, from which device and tool);
- service accounts and API tokens for AI agents and CI, scoped like people.

**Step 3 as built** (Cloud, engine, app). Choices made while building it; the wire is
[the Link protocol](../link-protocol.md), and people's guide is the site's "Teams" page:
- **Five roles, not four.** Owner, Admin, Operator and Viewer as in 0005, plus **Guest**:
  no access of its own, only what grants give (Pterodactyl's subusers). Roles are
  org-wide; grants add permissions on top, per machine, per server (`server:<id>`), per
  sidebar group (`group:<name>`) or for the whole machine. Grants never give `admin`.
  Owners and admins differ only in Cloud: only owners delete the org, move machines to
  another org, and make, demote or remove owners. An org always keeps an owner.
- **The engine knows nothing about orgs.** Cloud turns role plus grants into the token's
  `perms` object (`machine`, `servers`, `groups`, `protected`) when it mints it. Group
  grants go into the token as they are and the engine decides which servers are in a
  group, since only it knows (no group sync to Cloud). The array form (`["*"]`) is still
  read.
- **How the engine checks.** `admin` methods need `admin` machine-wide. Every other
  method with a server `id` is checked against that server (machine, the server, or its
  group); the few without one (lists, the catalog, `subscribe`) need the permission
  somewhere. A test checks that every method is one or the other, so a new method can't
  slip past. Lists and events show only servers the caller has `status` on.
  `create_server` stays `admin`: choosing an egg, ports and disk is running code on the
  machine, so operators don't add servers. Moving a server to another sidebar group needs
  `admin` too, since group grants follow the group.
- **Protected servers.** A server setting, off by default, that only `admin` changes. On
  one, kill, delete, restoring a backup, changing the version, updating and reinstalling
  (and more since the review, below) need `protected` in the token (owners and admins have it; the machine's own user
  always does), and a Cloud caller's power actions need a short reason (error -32005
  until one is given), which the activity log keeps. The app asks for it.
- **Changes apply at once, not just within 10 minutes.** Removing a member, changing a
  role or grants, and moving a machine close the person's live sessions through the relay
  (close code 4014) and send the engine `{"t":"revoke","user"}`, which also refuses that
  user's tokens minted before it (`access_changed`). Unlike a revoked device (4003), the
  app and the desktop reconnect with a fresh token and the new rights; a removed member
  stops at Cloud's 404. Revoking an API token is a device revoke.
- **Service accounts and API tokens** (`rat_<id>.<secret>.<key>`, shown once): the
  third part is the token's P-256 key, made by Cloud at creation and never stored there
  (only its public half, as the token's device key), so API-token sessions are end-to-end
  encrypted like a person's. Clients send only the first two parts. An API token can list
  its org's machines and open sessions, nothing else.
- **`raptr mcp --cloud <machine> --token-file <path>`** (or `RAPTR_CLOUD_TOKEN`) speaks
  MCP over a Cloud session with the Rust Link client in raptr-core, and offers only the
  tools the token's perms allow. It takes the machine's key from Cloud's machine list
  each time (it keeps no pins between runs).
- **Two logs.** Cloud's audit log (sign-ins, invites, members and roles, grants,
  pairings, transfers, tokens, session opens; who, device, machine, when, an IP prefix)
  keeps 90 days and exports as JSON or CSV. The engine's activity log says what was done
  on the machine, credits "Bea (operator) via Raptr Cloud (Bea's phone)", and exports
  with `activity_export`.
- **Personal orgs stay simple.** Friends can be invited into one, but it has exactly one
  owner and can't be deleted. Sign-ins are recorded but never shown in an org's audit log,
  so a member's addresses don't reach every org they join. Audit and activity CSVs escape
  cells that a spreadsheet would run as a formula.
- **No team UI for a personal user.** Settings shows a single "Working with others?"
  line until they create an org or invite someone. Invites work into the personal org
  too, so sharing an SMP with friends needs no second org.

- **Run a server you share in a container** (from the step 3 security review). A server
  that runs on the computer itself runs as the computer's user, so changing its files,
  add-ons or what it runs is running programs as them, and they could reach the control
  socket. For Raptr Cloud callers without `admin` on the whole machine, such a server
  (`ServerSummary.native`) refuses (FORBIDDEN, "This server runs on the computer itself.
  Team members who can change its files could run programs as you. Run it in a container
  to share it safely."): every `files.write` method (deleting and renaming too: a rename
  can make a plugin), every `addons` method, `server_settings_set` with `values` or
  `java`, `change_version`, `update_server`, `reinstall`, `blueprint_link`,
  `blueprint_sync`, a network sync, `apply_fix` (it can change Java or add an add-on) and
  a schedule's update step. Power, the console, reading files, backups and switching
  worlds stay as they are: a console command runs in the game, not on the computer. In a
  container the usual permissions decide. The app shows the same words in place of the
  hidden controls.
- **Protected servers keep more.** Added to kill, delete, restores, version changes,
  updates and reinstalls: a world reset, deleting a world (`game_world_delete`) and
  deleting a backup (they can't be undone), `server_settings_set` with `values`, `java`
  or `auto_update` (a version or build change by another name), and `blueprint_link`,
  `blueprint_sync`, `blueprint_pin`, `blueprint_promote` and `blueprint_settings` (each
  changes which commit gets synced, and a link or "sync before start" would sync at the
  next start). Deleting files, emptying or purging the trash keep `files.write`: deleted
  files sit in the trash for 7 days, and the trash itself is ordinary files.
- **Schedules check every step.** A schedule runs later as the server's own job, so
  saving it, running it now, or turning it on needs each step's own permission:
  `console.send` for commands, messages and warnings, `power` for start, stop and
  restart, `backups`, and `settings` for an update. On a protected server, scheduled
  power and update steps need `protected` (owners and admins): a schedule has nobody to
  give a reason when it runs, so it's the admin who saved it that answers for it. A
  schedule saved by someone with the rights keeps running as a schedule after they leave
  or lose them; turning it off needs only `settings`. Applying a diagnosis' fix that
  restores a backup needs what `backup_restore` needs.
- **Blueprints through Raptr Cloud come from Git.** `blueprint_servers`,
  `blueprint_link` and `blueprint_create` refuse anything but a Git address (`https://`,
  `ssh://`, `git://`, `user@host:path`, `owner/repo`) for Cloud callers, admins too: a
  folder or a `file://` address would read the computer's files. `blueprint_link` turns
  `trusted` off for callers without machine-wide `admin` (`blueprint_trust` stays
  `admin`). Blueprint and lock parse errors say "line 3, column 7: what's wrong" and never
  quote the line.
- **What's about the whole computer stays with admins.** `doctor`, `router_info` and
  `upnp_mappings` need `admin`; `hello.data_dir` is empty for Cloud callers;
  `server_deleted` reaches only callers with `status` machine-wide or on that server by
  its id (a deleted server's group is unknown). SFTP imports (`sftp_host_key`,
  `files_sftp_import`) from Cloud callers reach only public addresses, with the address
  checked and then connected to, as `files_pull` does.
- **Revocations carry Cloud's time.** The relay's `revoke` frames have `at` (Cloud's
  unix seconds); the engine refuses that device's or user's tokens with `iat <= at`
  (Cloud's clock against Cloud's clock) and closes live sessions whose token is that old,
  remembering each for 11 minutes by its own clock only to forget it. Without `at` (an
  older relay) it uses its own time. The relay replays recent revocations after the
  engine reconnects; replays change nothing, and an older `at` never moves one back.
  Renewing a session's token checks the device too.

**Left out of 0.1** (later releases, when someone needs them):
- maintenance windows (0005's "optional maintenance windows");
- approvals (one person asks, another approves a protected action);
- ~~email invites: links work now; email waits for the owner's email sender;~~ built:
  invites can be sent by email (note, 2026-12-17);
- billing, and so the owner-only billing rights;
- pinning machine keys in `raptr mcp --cloud` between runs.

Then 0.2 and on as the next big releases, and **1.0** once real Windows and Linux runs
are behind it and the formats freeze. Our own relay and `name.raptr.games` come after
0.1, as one of those releases. playit.gg keeps working throughout.

### Why this order
- **SSH first** because it needs nothing hosted, costs nothing to run, works for the
  people most likely to have a second machine (they already SSH into it), and forces
  the hard parts every later step needs: many engines in one app, permissions in the
  engine, chunked files, version skew.
- **Cloud second** because it needs the owner's Cloudflare account, domains, passkey
  setup and running costs, and its security model (pinned keys, short-lived tokens)
  sits on the engine's permission checks from step 1.
- **Teams last** because they're only safe once both of those are solid.

## Work, as pull requests

**First**
1. **Version to `0.1.0`** (PR #100): release notes, changelog, site and roadmap; the
   data-folder migration rule.
2. **The audit's fixes** (the project-wide audit run alongside this plan).

**Step 1 (SSH machines)**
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

**Follow-ups from step 1's review**
- **Signed CLI archives.** `raptr update` and `install.sh` check the archive against the
  release's `SHA256SUMS`, which proves it arrived whole, not that we made it: both come
  from the same release. Sign `raptr-cli-*.tar.gz` (and `SHA256SUMS`) with the updater
  key (minisign, as the app's updates are) in release.yml, and check the signature in
  `raptr update` and `install.sh`. Not done in step 1: the workflow signs only the app
  today, and checking needs the public key built into `raptr`.

**Step 2 (Raptr Cloud)**
9. Cloud: accounts and passkeys, D1 schema, deploy setup (the owner's account).
10. Pairing, the per-machine Durable Object, the engine's Link client, token signing
    and checking.
11. The `websocket` transport, the web app build and deploy, PWA install.
12. End-to-end encryption, device revocation, the security review of Link.

**Step 3 (teams)**
13. Organisations, roles and grants (Cloud and engine).
14. Invites, protected servers, the audit log and its export.
15. Service accounts and API tokens; MCP with scoped rights.

## What the owner needs to do
- **For step 1:** nothing new.
- **For step 2:** a Cloudflare account for Raptr Cloud, `cloud.raptr.dev` on it, and a budget for Workers, Durable Objects and D1 (small at
  first: billed per request and per connected machine).
- **For step 3:** an email sender for invites, and a short privacy policy and terms
  for accounts.
- **To ship 0.1.0:** the roadmap's checklist (Actions billing, signing secrets, the
  updater key, yolks published), then tag `v0.1.0`.

## Consequences
- The roadmap's "Release 1 / 2" become one release, 0.1. Later big releases are 0.2,
  0.3, …, then 1.0.
- 0.1 ships later than the desktop app alone would have: it waits for all three steps.
  In exchange, the first thing people see already covers more than one computer.
- From 0.1 the data folder needs migrations, which costs a little on every change to
  stored state.
- Every new protocol method needs a permission and a `local_only` answer. A test keeps
  that true.
- People can run Raptr on a headless box and drive it from their Mac with no account and
  nothing hosted (SSH), or sign in to Raptr Cloud for the web, phone and teams.

## Since then (note, 2026-12-17)
- **Device tokens were replaced.** The engine-side device tokens planned in PR 3
  (`raptr devices add/list/revoke`) were never built. Callers are the owner (the local
  socket, or SSH as the machine's user) or a Raptr Cloud session holding a short-lived
  link token signed by Cloud; desktops and browsers are Cloud devices, and revoking one
  closes its sessions ([the Link protocol](../link-protocol.md)). Desktop sign-ins don't
  expire yet; approving a new one needs the account's second factor when 2FA is on, and
  sends a security notice.
- **`local_only` is enforced.** `control::authorize` refuses a `local_only` method from a
  caller that isn't local, as well as hiding it in the app and in `raptr mcp --machine`.
- **Services:** `install.sh` sets up systemd (Linux) and launchd (macOS), skips the
  service when the desktop app is installed, and as root on Linux makes a `raptr` user
  with lingering on (`--user raptr`). **The Windows service and `install.ps1` are
  deferred**: a Windows computer runs the desktop app and reaches other machines, but
  can't yet be reached as a headless machine.
- **Email invites** are built, within Cloud's daily email budget.
- **Signed CLI archives** (the follow-up above) are still open: `install.sh` and
  `raptr update` check `SHA256SUMS`, which proves an archive arrived whole, not who made it.
