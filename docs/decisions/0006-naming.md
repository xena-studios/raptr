# 0006: Naming

Status: accepted (2026-12-07)

## The product
**One product name: Raptr.** Everything else is named by what it does or where it runs.

| Name | What |
|---|---|
| **Raptr** | The open-source app and engine (AGPL): desktop, headless servers, CLI, later web and phone |
| **Raptr Cloud** | Optional hosted services: accounts and organisations, remote access, public addresses (free tier + paid; self-hostable) |

Features use plain names: **Remote access**, **Share online**, **Organizations**. Surfaces:
Raptr for Mac / Windows / Linux, Raptr on the web, Raptr for iPhone / Android, and
`raptr serve` on a server. "Link" and "Relay" are internal names only (the control relay
and the game relay of [0002](0002-link-and-tunnel.md)).

## Parts, named like Pterodactyl's
Raptr runs eggs, so its parts follow the names people who know Pterodactyl already use:

| Pterodactyl | Raptr | What |
|---|---|---|
| Panel | the Raptr app (`raptr-desktop` + `web/apps/app`) | Where people make and manage servers |
| Wings | the engine (`raptr-core`, headless as `raptr serve`) | Runs servers on a machine: processes, containers, files, backups |
| Eggs (`egg-<name>.json`, `PTDL_v2`) | `eggs/<category>/<name>/egg.yaml` (`RPTR_v2`) and `install.sh` | What a server is and how to install and start it |
| — | the `raptr:` block in `egg.yaml` | Raptr's features: CPU types, players, add-ons, backup hooks, tests, credits |
| `pterodactyl/yolks:<lang>_<version>` | `ghcr.io/xena-studios/raptr-yolks:<lang>_<version>` | Images servers run in |
| `pterodactyl/installers:<distro>` | `ghcr.io/xena-studios/raptr-installers:debian` | Image install scripts run in |
| `…/steamcmd:<variant>` | `ghcr.io/xena-studios/raptr-steamcmd:debian` | Image SteamCMD games run in |

`RPTR_v2` is `PTDL_v2` written as YAML, with the install script in its own file and a
`raptr:` block; Raptr imports `PTDL_v1`, `PTDL_v2` and Pelican eggs and exports `PTDL_v2`
([0008](0008-eggs-and-runtimes.md)). Eggs that also run without a
container (Paper, Fabric, Terraria, …) say how in a `native:` block; the engine compiles
eggs into **recipes**, an internal word. In the app, people see "server", "game" and
"add-on", never "egg", "yolk" or "recipe".

## Code and files
- One binary, `raptr`: `raptr serve` (headless engine), `raptr mcp` (AI tools),
  `raptr start|stop|console|…`, later `raptr login` / `raptr link` (Raptr Cloud). Apps ship
  as `Raptr.app` / `Raptr.exe` with `raptr` inside; bundle id `dev.raptr.desktop`.
- Crates `raptr-core`, `raptr-cli`, `raptr-desktop`, `raptr-relay`; `web/` packages
  `@raptr/app`, `@raptr/site`, `@raptr/cloud`, `@raptr/protocol`, `@raptr/tokens`.
- `RAPTR_HOME` moves the data folder; each server's settings are `raptr.toml` in its
  folder, so a folder is the whole server (containers see it read-only); files Raptr leaves in a server's folder start with `.raptr-`.

## Domains (Cloudflare Registrar, Xena Studios)
| Address | What |
|---|---|
| `raptr.dev` | The Astro site; paths for public content: `/download`, `/install.sh`, `/docs`, `/blog`, `/status`, `/pricing` |
| `cloud.raptr.dev` | Raptr Cloud: the signed-in web app and its API (app, CLI, engine, AI tools) on one origin, apart from the site so its scripts never share it; passkeys under the RP ID `raptr.dev`; the API is never cached |
| `raptr.games` | Player addresses (`coolserver.raptr.games`, SRV records for Minecraft) and public status pages; no sign-in or cookies |
| `hello@` / `support@raptr.dev` | Email via Cloudflare Email Routing |

Fallbacks for player addresses if needed: `raptr.page`, `raptr.world`, `raptr.club`.

## Brand
The RAPTR wordmark and the Raptr mark; the look comes from `@raptr/tokens`. The guide,
the files and the trademark policy are in [docs/BRAND.md](../BRAND.md).

## Before launch
- Register `raptr.dev` and `raptr.games` (and consider `raptr.page` defensively).
- Trademark search for "Raptr" in the gaming/software classes (USPTO, EUIPO). A PC gaming
  app called Raptr shut down in 2017; confirm no live mark conflicts.
