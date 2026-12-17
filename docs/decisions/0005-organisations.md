# 0005: Organisations, roles and permissions (Raptr Cloud)

Status: accepted (2026-12-07); built for 0.1 (step 3 of [0011](0011-beta-and-remote-machines.md)), with the differences in the note at the end

## Context
A production server on a remote machine needs several people (and bots) with different
levels of access, and an audit trail.

## Decision
- **Organisations own machines** (and so their servers). A machine belongs to a person or
  an org and can be transferred. Personal use is an org of one, so nothing changes later.
- **Roles:** Owner (everything, billing, transfer), Admin (members, machines, all server
  actions), Operator (power, console, files, add-ons, backups; no delete, no people),
  Viewer (read-only: status, console, players, logs).
- **Per-server grants** (like Pterodactyl subusers), with fine permissions:
  `status`, `console.read`, `console.send`, `power`, `kill`, `files.read`, `files.write`,
  `backups`, `backups.restore`, `addons`, `settings`, `delete`. Servers can be grouped
  (e.g. "prod") and access granted per group.
- **Invites** by email or link, accepted with a passkey; removal takes effect within minutes.
- **Enforcement on the machine:** Link issues short-lived signed tokens (minutes) naming
  user, org, device and permissions; the engine pins Link's public key at pairing,
  verifies every request and enforces permissions locally. A compromised relay can't
  grant access; revocation = tokens stop being renewed.
- **Prod safety:** protected servers (kill/delete/restore/version change for Admins only,
  a reason note on power actions); audit log of who/what/when/device/path (app, web, CLI,
  AI), viewable and exportable; optional maintenance windows; approvals later.
- **Share a server in a container.** A server that runs on the computer itself runs as
  the computer's user, so whoever changes its files, add-ons or what it runs could run
  programs as them. Through Raptr Cloud, only people with `admin` on the whole machine
  may do those things on such a server; on a server in a container the usual
  permissions apply. (As built in step 3 of [0011](0011-beta-and-remote-machines.md).)
- **Service accounts and API tokens** for AI agents and CI, with the same scoped
  permissions; MCP works against remote org machines with exactly those rights.
- **E2E with teams:** per-device keys signed when a member joins; the engine encrypts each
  session to the device's key; removing a member revokes their keys.

## Order (release 2)
Permission checks in the engine first (also used by SSH access), then Link accounts,
orgs, invites and the audit log, then the web and phone clients.

## As built (note, 2026-12-17)
The wire is [the Link protocol](../link-protocol.md), "Teams". Where it differs from the
above:
- **Roles** are Owner, Admin, Operator and Viewer as written, plus **Guest**: no access of
  its own, only what per-server grants give (a Pterodactyl subuser). A personal org can
  have members but only its own owner.
- **Invites** are single-use links (`/invite#token=…`), optionally sent by email, accepted
  by a signed-in account with any sign-in method, not only a passkey. They last 7 days.
- **E2E with teams.** Keys aren't signed once when a member joins. Each device registers
  its own key, and every link token (10 minutes at most) names that device's key, so the
  engine encrypts each session to it. Removing a member, or changing their role or
  grants, closes their sessions through the relay at once, and the engine refuses their
  older tokens; there's nothing left to wait out.
- **API tokens** record who made them, and are revoked (and every machine of the org
  told) when that person leaves the org, drops below admin there, or deletes their
  account, as of #139. New tokens expire after 90 days unless set otherwise.
- **Not built in 0.1:** maintenance windows, approvals, billing, and the `databases` and
  `databases.secrets` grants from [0010](0010-databases.md) (database methods need
  `admin`). Protected servers, the reason note on power actions, groups in grants, the
  audit log and its CSV export, machine transfers, service accounts and the engine-side
  checks are built.
