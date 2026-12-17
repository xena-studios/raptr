# web/

The web side of Raptr: a pnpm workspace (Node 24, pnpm from `packageManager`).

| Path | What |
|---|---|
| [`apps/app`](apps/app) | The Raptr app: React 19 + Vite + Tailwind v4, the desktop UI (inside Tauri) now, web and phone later |
| [`apps/site`](apps/site) | [raptr.dev](https://raptr.dev): Astro (static) + Starlight docs at `/docs` + Tailwind v4 |
| [`apps/cloud`](apps/cloud) | Raptr Cloud (`cloud.raptr.dev`): Cloudflare Workers + Hono, D1 and a Durable Object per machine ([protocol](../docs/link-protocol.md)) |
| [`packages/protocol`](packages/protocol) | The control protocol for TypeScript: generated types, the typed client, transports |
| [`packages/tokens`](packages/tokens) | The design tokens: one `tokens.json` → CSS variables and a Tailwind theme |

```sh
pnpm --dir web install
pnpm --dir web desktop   # the desktop app (Tauri) with the React app hot-reloading
pnpm --dir web app       # the React app alone at http://localhost:5173
pnpm --dir web site      # the site at http://localhost:4321
pnpm --dir web build     # tokens, the app (apps/app/dist) and the site (apps/site/dist)
pnpm --dir web check     # Biome, tokens, TypeScript, astro check
pnpm --dir web format    # Biome fixes and formatting
pnpm --dir web tauri …   # the Tauri CLI, run against crates/raptr-desktop
```

## The site (`apps/site`)
- **Pages:** `src/pages` (landing, features, download, pricing, blog, privacy, legal, 404),
  laid out by `src/layouts/Base.astro`. Docs are Markdown in `src/content/docs/docs/`, blog
  posts in `src/content/blog/`.
- **No client JS** except OS detection on the download buttons (`OsDetect.astro`) and copy
  buttons (`CopyCommand.astro`); Starlight adds its own for search and the theme picker.
  Fonts are self-hosted WOFF2 (Latin and Latin Extended).
- **The product picture** on the home page is `AppMock.astro`, drawn in HTML/CSS. When real
  screenshots exist, pass them to `<Screenshot dark={…} light={…}>` in `src/pages/index.astro`
  (see `Screenshot.astro`).
- **Generated, committed files:** `src/data/library.json` and `src/assets/games/` (run
  `pnpm --filter @raptr/site library [path/to/library]` after a library sync), and
  `public/og.png` + `public/apple-touch-icon.png` (`pnpm --filter @raptr/site og`).
- **`public/install.sh`** is served as `https://raptr.dev/install.sh`. Keep it
  shellcheck-clean (`shellcheck -s sh`).

## Release assets the site expects
The download page and `install.sh` link to `releases/latest/download/<name>`, so the release
workflow must attach exactly these names (also in `src/data/release.ts`):

| Asset | What |
|---|---|
| `raptr-macos-arm64.dmg`, `raptr-macos-x64.dmg` | macOS app |
| `raptr-windows-x64-setup.exe` | Windows installer (NSIS) |
| `raptr-linux-x64.deb`, `raptr-linux-x64.AppImage` | Linux app |
| `raptr-cli-{linux,macos}-{x64,arm64}.tar.gz` | The `raptr` binary alone, at the archive's top level |
| `SHA256SUMS` | `sha256sum` output for all of the above |

Until a published release has every desktop asset (or while the repo is private), the build
shows a "coming soon" state. It checks GitHub once per build; `RAPTR_RELEASE=none` skips that,
and `RAPTR_RELEASE=required` fails the build instead of showing "coming soon" (the deploy
that runs when a release is published sets it).

## Deploying
The site is static files served by a Cloudflare Worker with static assets only
(`apps/site/wrangler.jsonc`, Worker `raptr-site`, custom 404, headers from
`public/_headers`). `.github/workflows/site.yml` checks, builds and deploys it, using the
`production` environment's Cloudflare token: from `.github/workflows/web.yml` once every
check has passed for a push to `main` that touches the site, its tokens or the lockfile;
when a release is published (so the download page shows it); or by hand with "Run
workflow". The `raptr.dev` custom domain is attached to the Worker in the dashboard.

Raptr Cloud (`cloud.raptr.dev`: the web app and the API, one Worker) deploys from
`.github/workflows/cloud.yml` with the `production` environment's credentials, the same
way: from `web.yml` once its checks pass, or by hand. Its domain is attached by hand too
([Deploying](../docs/link-protocol.md#deploying)).

The web app deploys from `main`, ahead of engine releases, so Cloud fixes don't wait for
one. The rule that keeps that safe: **the web app must work with the oldest engine it
supports** (the last release, and engines up to `COMPAT_MINOR_SKEW` minor versions
behind: `packages/protocol/src/compat.ts`). A feature that needs a newer engine checks the
engine's version and says so, rather than failing. `web.yml`'s "Released engine" job runs
the protocol contract test against the newest released `raptr` before every Cloud deploy.
