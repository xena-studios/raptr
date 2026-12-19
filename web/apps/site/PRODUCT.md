# Product

<!-- impeccable:product-schema 1 -->

Product truth for raptr.dev (this site). Facts come from the repository (README.md,
docs/ROADMAP.md, docs/decisions/0011-beta-and-remote-machines.md and the docs pages);
lines marked *(inferred)* were taken from the owner's brief, not asked.

## Platform

web

## Users
- **Someone hosting a game for friends** (most visitors): wants a Minecraft SMP or another
  game running on the computer in front of them tonight, without learning server admin.
- **People running bigger setups** *(inferred)*: networks across several machines (a spare
  PC, a home lab, a VPS), often with staff, who need remote access, roles and an audit trail.

## Product Purpose
Raptr is a free, open-source app (macOS, Windows, Linux) that makes and runs game servers:
pick a game, press Start. The site's job is to get the first visitor to download it, and to
show the second kind of visitor that the same app scales to their setup.

## Positioning
One app from a single server on your own computer to many machines and a team: SSH machines
need no account, Raptr Cloud (optional, self-hostable, end-to-end encrypted) adds the web
and phone app and teams. Simple path first, every tool there when needed.

## Capabilities and Constraints
- 0.1.0 is the first release (a beta). Until a release exists the site shows "coming soon"
  (`latestRelease()` in src/data/release.ts).
- In 0.1: the desktop app, `raptr serve`, machines over SSH, Raptr Cloud (live: the web
  app and its API at cloud.raptr.dev, installable on phones; the site's /cloud/ page), teams (owner, admin, operator,
  viewer, guest; grants; invites by link; protected servers; API tokens; audit log), AI
  tools through `raptr mcp`.
- Cloud accounts: a verified email; sign in with an email link, GitHub, Google or Discord;
  add a passkey or 2FA.
- Not in 0.1, never claim: our own public addresses (raptr.games), paid plans or billing,
  email invites, maintenance windows, approvals.
- Static Astro + Tailwind v4, no JS framework, minimal client JS.

## Brand Commitments
- Name: Raptr. Tokens from @raptr/tokens: "Console" (dark) and "Daylight" (light, following
  the system), one red accent, Hanken Grotesk and JetBrains Mono, the `// LABEL` style.
- AI tools are named alike (Claude Code, Codex, Gemini CLI, Cursor, VS Code, Zed, …); never
  single one out.
- Tone: plain words, short sentences, built by people who run servers.
- Layout reference *(owner's brief)*: t3.codes for structure and pacing only; never its
  copy, colours, fonts or assets.

## Evidence on Hand
- Real app screenshots: src/assets/screens/server-dark.png and server-light.png.
- Game icons for the library: src/assets/games/.
- No testimonials, user counts, stars or benchmarks: don't invent any.

## Product Principles
- The simple path comes first and stays obvious.
- Show the product working (drawn from the real app), don't describe it abstractly.
- Every claim is true for the release the page talks about.
- Light and fast: no framework, little JS, accessible in both themes down to 320 px.

## Accessibility & Inclusion
WCAG 2.1 AA: axe clean in both themes, headings in order, landmarks, reduced motion
respected, no horizontal scroll from 320 px.

## Marketing
- **The words:** the home page hero, the page titles and the social cards come from
  `src/data/messaging.ts`. Change the marketing there.
- **Campaigns:**
  - Each campaign has its own social card (`pnpm --filter @raptr/site og`).
  - A campaign can stand in for the home page's hero at `raptr.dev/?c=<id>`.
  - `t3` (for developers) has its own page, /for/developers/.
- **Counts:**
  - `src/worker.ts` counts views and downloads per campaign, with no personal data (see the privacy page).
  - `pnpm --filter @raptr/site stats [days]` prints them. It needs CLOUDFLARE_ACCOUNT_ID, and a CLOUDFLARE_API_TOKEN with "Account Analytics: Read".
