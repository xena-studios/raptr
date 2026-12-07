# 0001: One control protocol everywhere

Status: accepted (2026-12-07)

## Context
The desktop app, the CLI, Claude Code (MCP) and, later, web/phone clients and remote
machines all need to control servers. Two processes owning the same server would fight
over its files and process.

## Decision
- Exactly one process owns each machine's servers: the engine (inside the desktop app,
  or headless with `raptr serve`). It is the only authority.
- Everything else is a client speaking one protocol: JSON-RPC 2.0, one message per line
  (or per WebSocket frame).
- Transports: a local socket (owner-only permissions; localhost TCP + token on Windows),
  SSH stdio (`ssh host raptr proxy`), and WebSocket through Remote access (Link).
- Destructive methods require `"confirm": true`; file access stays inside the server's
  folder; every request is checked against the caller's role (owner/admin/viewer).
- Additions for remote use: a `subscribe` stream of events (console, state, players,
  stats), a versioned `hello`, per-device tokens, chunked file transfer.

## Consequences
A new client (MCP, CLI, web, phone, a community front end) needs no engine changes. The
UI toolkit can change without touching the engine.
