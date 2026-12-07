# 0007: Naming: Raptr

Status: accepted (2026-12-07)

## Context
"Raptor" is crowded (cars, sports teams, hardware, software), hard to search for and to
trademark, and every good `raptor.*` domain is taken. The rebuild is the moment to fix it.

## Decision
**One product name: Raptr.** Everything else is named by what it does or where it runs.

| Name | What |
|---|---|
| **Raptr** | The open-source app and engine (AGPL): desktop, headless servers, CLI, later web and phone |
| **Raptr Cloud** | Optional hosted services: accounts and organisations, remote access, public addresses (free tier + paid; self-hostable) |

Features use plain names: **Remote access**, **Share online**, **Organizations**. Surfaces:
Raptr for Mac / Windows / Linux, Raptr on the web, Raptr for iPhone / Android, and
`raptr serve` on a server. "Link" and "Relay" are internal component names only (the
control relay and the game-traffic relay of [ADR 0002](0002-link-and-tunnel.md)).

**Command:** one binary, `raptr`: `raptr serve` (headless engine), `raptr mcp` (AI tools),
`raptr start|stop|console|…` (local or remote control), `raptr login` / `raptr link`
(Raptr Cloud). Apps ship as `Raptr.app` / `Raptr.exe` with `raptr` inside.

**Code:** crates `raptr-core` (engine), `raptr-desktop` (desktop shell), `raptr-cli` (the `raptr` binary),
`raptr-link` (shared protocol/tokens), `raptr-relay` (tunnel relay); `web/` (pnpm: apps/app React, apps/site Astro, apps/cloud
Workers; packages) and `mobile/` (Capacitor); see [0008](0008-full-stack.md). Env var `RAPTR_HOME`; data folder "Raptr".
The first run imports a Raptor Desktop data folder if one exists.

**Domains** (Cloudflare Registrar, Xena Studios account):
| Address | What |
|---|---|
| `raptr.dev` | The Astro site; paths for public content: `/download`, `/install.sh`, `/docs` (Starlight), `/blog`, `/status`, `/pricing` |
| `app.raptr.dev` | The signed-in web app (passkey RP ID); its own origin so site scripts never share it |
| `api.raptr.dev` | Raptr Cloud API (app, CLI, engine, AI tools); never cached |
| `raptr.games` | Player addresses (`coolserver.raptr.games`, SRV records for Minecraft) and public status pages; no sign-in or cookies, so abuse can't touch `raptr.dev` |
| `hello@` / `support@raptr.dev` | Email via Cloudflare Email Routing |

`raptorpanel.net` redirects to `raptr.dev`. Fallbacks for player addresses if needed:
`raptr.page`, `raptr.world`, `raptr.club`.

**Brand:** the raptor mark and "The Console" design system stay; the wordmark becomes RAPTR.

## Before launch
- Register `raptr.dev` and `raptr.games` (and consider `raptr.page` defensively).
- Trademark search for "Raptr" in the gaming/software classes (USPTO, EUIPO). A PC gaming
  app called Raptr shut down in 2017; confirm no live mark conflicts.
