---
title: Teams
description: Share machines with friends or staff through Raptr Cloud, with roles, per-server access, protected servers, API tokens and an audit log.
---

Running an SMP with friends, or a network with staff? Raptr Cloud lets you share your
machines without sharing a password. Everyone signs in with their own
[account](/docs/raptr-cloud/#signing-in), and their **role** says what they can do. Each
machine checks every request itself, so a role is enforced on the machine, not just hidden
in the app.

If you use Raptr on your own, none of this gets in the way: signed in, **Settings →
Teams** is one page with **Invite someone** and **Create an organisation**. Once you've
done either, the **Teams** group in Settings has **Overview**, **Members**, **Invites**,
**Roles & access**, **API tokens** and **Audit log** (owners and admins see them all).

## Organisations

Every account has a **personal organisation** holding its machines. To work with others:

- **Invite someone** into your personal organisation, for a few friends, or
- **Create an organisation** ("SMP staff", your network's name) and move machines into
  it: right-click a machine in the sidebar → **Move to organisation…**. Only someone who
  owns both organisations can move a machine, and people in the old one lose access.

## Roles

| Role | What they can do on every machine in the organisation |
|---|---|
| **Owner** | Everything, including moving machines and deleting the organisation |
| **Admin** | Everything on every machine, and the people. Not the organisation itself |
| **Operator** | Start and stop, the console, files, add-ons and backups. No deleting, no people |
| **Viewer** | Sees status, the console, players and logs. Changes nothing |
| **Guest** | Nothing until you grant it, per machine, server or group |

An organisation always has at least one owner. Admins manage everyone but owners. Adding a
server to a machine is an owner's or admin's job: it picks what runs there.

The app only offers what your role can do: a viewer sees a server's status and console but
no power buttons, files, backups or settings.

## Extra access

On top of a role, give someone access to one **server**, one sidebar **group** (say
"prod"), or a whole **machine**, with the permissions you pick: see it, read the console,
send commands, start, stop and restart, force stop, read files, change files, back up,
restore backups, add-ons, settings, delete, and machine settings and new servers. It's
how Pterodactyl's subusers work.

Open **Settings → Roles & access**. Under **Extra access**, pick the person (or service
account) and the machine, and **Add access**. A guest with access to one server sees only
that server.

## Invites

**Invite someone** makes a link with a role, and optionally extra access on one server.
Type their email and Raptr Cloud emails them the link, or leave it empty and send the
link yourself. Each link works once, for 7 days. Opening it shows who invited them, to
which organisation and as what; they sign in or make an account with their email and
join. Links nobody has used yet are listed under **Settings → Invites**, where you can
revoke them.

## Removing someone

Removing a member, or changing their role or access, takes effect at once: their open
sessions close, and their next connection carries the new permissions. The API tokens
they made in that organisation stop working with them.

## Protected servers

For a server people rely on, turn on **Protected** in the server's **Settings** tab, under
**Protection** (owners and admins see it). Then:

- only owners and admins can force stop, delete, restore a backup, reset or delete a
  world, delete a backup, reinstall, update, change its version or settings values, or
  link and sync a blueprint;
- schedules that start, stop, restart or update it are set up by owners and admins;
- anyone starting, stopping or restarting it through Raptr Cloud says why in a few words,
  and the reason goes in its activity log.

On the machine itself (or over SSH) you're its owner and nothing is asked.

## Run a server you share in a container

A server can run **on the computer itself** or **in a container**, which you pick under
**Advanced** when you make it. On the computer itself it runs as you, so anyone who can
change its files or add-ons could run programs as you. So on those servers, only owners
and admins of the whole machine can change files, install add-ons, change settings or
Java, change the version, update, reinstall or sync a blueprint. Everyone else sees why,
and is asked to have the server set up again in a container.

They can still start and stop it, use the console, read files and make backups, as their
role allows. **To share a server with someone who edits its files, run it in a
container.** In a container, roles and access work as described above.

## Schedules

A schedule does its steps later, so whoever saves or runs one needs the permission for
each step: sending commands, starting and stopping, backups, updating. A schedule set up
by someone keeps running after they leave; turn it off or delete it if you don't want it.

## Service accounts and API tokens

For scripts, CI and AI tools: **Settings → API tokens → New service account**, give it
the smallest role that does the job, then **New token**. The token (`rat_…`) is shown
once: copy it then, and keep it like a password.

- A token expires after **90 days** unless whoever makes it picks otherwise; the list
  shows when.
- Each token records who made it. When that person leaves the organisation, or drops
  below admin, their tokens stop working.
- Revoke a token, or delete the service account, whenever you like; whatever uses it
  stops at once.

With an AI tool (Claude Code, Codex, Gemini CLI and others), save the token in a file only
you can read and add Raptr as an MCP server:

```sh
raptr mcp --cloud <machine> --token-file <path>
```

or set `RAPTR_CLOUD_TOKEN` instead of `--token-file`. The AI only gets the tools the
token's role and access allow: a viewer token can read status and consoles, and can't
start, stop or change anything. See [AI tools](/docs/ai-tools/).

## The audit log

**Settings → Audit log** shows who did what in Raptr Cloud: invites, joins, role and
access changes, machines moved, service accounts and tokens, sessions opened, with the
device and a shortened address. It's kept for 90 days, and downloads as **JSON** or
**CSV**.

What happened on a machine (starts and stops, files, backups, with who did it and from
which device) is in each server's **Activity** tab, which has an **Export** button too.

## Not yet

**Maintenance windows** (times when changes are allowed) and **approvals** (a second
person says yes) are planned after 0.1.
