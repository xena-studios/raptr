# 0005: Organisations, roles and permissions (Raptr Cloud)

Status: accepted (2026-12-07); built in release 2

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
