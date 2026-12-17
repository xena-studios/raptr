# 0004: Website (Astro) and web app: side by side, not embedded

Status: accepted (2026-12-07), amended 2026-12-15 (the web app and Raptr Cloud share one
origin); the web app's stack is in [0007](0007-stack.md). The `raptr://` link and the
live demo are deferred (note at the end).

## Decision
- `raptr.dev`: an **Astro** site (landing, features, download, pricing, blog), with
  **Starlight** docs at `/docs` (user guide, AI tools, self-hosting). Static, fast, SEO.
- `cloud.raptr.dev`: **Raptr Cloud**, the web app (the React app of
  [0007](0007-stack.md), its own build) and the control API ([0002](0002-link-and-tunnel.md))
  from one Worker and one origin. The app is static assets with a single-page fallback;
  `/v1/*` reaches the API. Its own strict CSP and first-party sign-in cookie, no CORS, one
  name for people to remember and one deploy.
- `raptr.games` (tunnel addresses) per [0002](0002-link-and-tunnel.md).
- One shared brand package (colours, fonts, type scale as CSS variables) used by the site
  and the app. "Open app" on the site leads to the app; the download page picks the
  visitor's OS and offers a `raptr://` link to open an installed desktop app.
- Hosted on Cloudflare Workers.

## Why not embed the app in Astro pages
Different jobs (static marketing vs a stateful, signed-in app with live WebSockets),
security isolation (marketing scripts never share the app's origin), independent deploys,
and the app is a complete single-page build that doesn't fit an Astro island.

## When
The site ships with release 1 (download + docs); the web app with release 2.

## Why not one TanStack Start codebase for both
The site and the app as one TanStack Start project, with the marketing pages turned off
in the desktop build, was considered and rejected:
- The desktop app has no server (static files in Tauri), and the web app at
  `cloud.raptr.dev` is a signed-in app that search engines never see, so Start's server rendering and server
  functions do nothing for either. Turning them off for one build and on for another is
  two build modes forever.
- Astro is better at the site's job: almost no JavaScript per page, Starlight docs and
  search, Markdown blog and changelog.
- Separate origins keep sign-in cookies and the app's strict CSP away from marketing
  pages; separate deploys keep a typo fix from rebuilding the app.

How they still feel like one product: `@raptr/tokens` (one look), a `packages/ui` once
the site needs a real app component (Astro renders React islands), and a live demo on the
landing page built from the app's fake engine (a real console or server card, no
backend). Using TanStack Router in the app keeps a later move to Start small, if public
pages ever need to live inside the app (status pages and directories would be Astro pages
or a small Worker first).

## Deferred (note, 2026-12-17)
Two things above weren't built for 0.1 and are deferred to a later release:
- **The `raptr://` link** from the download page to an installed desktop app. The
  desktop app registers no URL scheme yet, so the download page offers the downloads only.
- **The live demo** on the landing page from the app's fake engine. The site shows
  screenshots and an animated sequence instead.

The site, the docs, the blog and the changelog are built as decided; `/pricing` says
Raptr Cloud is free in 0.1.
