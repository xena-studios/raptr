# 0005: Website (Astro) and web client: side by side, not embedded

Status: accepted (2026-12-07); the web client's toolkit is set by [0008](0008-full-stack.md) (React)

## Decision
- `raptr.dev`: an **Astro** site (landing, features, download, pricing, blog), with
  **Starlight** docs at `/docs` (user guide, Claude Code, self-hosting). Static, fast, SEO.
- `app.raptr.dev`: the **web client** as its own build (the React app of ADR 0008), talking to Remote access (Link). Its own strict CSP and sign-in cookies (passkeys).
- `api.raptr.dev` (control API) and `raptr.games` (tunnel addresses) per ADR 0002.
- One shared brand package (colours, fonts, type scale as CSS variables) used by the site
  and the app. "Open app" on the site leads to the app; the download page picks the
  visitor's OS and offers a `raptor://` link to open an installed desktop app.
- Hosted on Cloudflare (Pages/Workers), like Link. If one origin is ever wanted
  (`raptr.dev/app`), a small Worker routes `/app/*` to the app build.

## Why not embed the app in Astro pages
Different jobs (static marketing vs a stateful, signed-in app with live WebSockets),
security isolation (marketing scripts never share the app's origin), independent deploys,
and the app is a complete single-page build that doesn't fit an Astro island.

## When
The site ships with release 1 (download + docs); the web client with release 2.
