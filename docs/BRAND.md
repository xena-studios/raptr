# Raptr brand

How Raptr looks, sounds and is named, and how others may use the name and logo. The
files are in [`assets/brand/`](../assets/brand/); the colours and type live in
[`@raptr/tokens`](../web/packages/tokens/). For how the site and the app put these to
work, see [the site's DESIGN.md](../web/apps/site/DESIGN.md) and
[the app's DESIGN.md](../web/apps/app/DESIGN.md).

- [Name](#name)
- [Logos](#logos)
- [Colour](#colour)
- [Type](#type)
- [UI language and voice](#ui-language-and-voice)
- [Imagery](#imagery)
- [Files and how they're made](#files-and-how-theyre-made)
- [Xena Studios](#xena-studios)
- [Using the Raptr name and logo](#using-the-raptr-name-and-logo)
- [Press kit](#press-kit)

## Name

| Write | For |
|---|---|
| **Raptr** | The product: the app, the engine and the command. Capital R, the rest lower case, in every sentence. |
| **Raptr Cloud** | The optional hosted service (accounts, teams, remote access). Two words, both capitalised. |
| **raptr.dev** | The website, always lower case. Raptr Cloud is at cloud.raptr.dev. |
| `raptr` | The command (`raptr serve`, `raptr mcp`). Lower case, in code formatting. |
| **RAPTR** | Only as the drawn wordmark. Don't type it in capitals in running text. |

- Say "Raptr for Mac / Windows / Linux", "Raptr on the web" and "`raptr serve` on a
  server". Features have plain names: Remote access, Share online, Organizations.
- **Never** "Raptor", "RaptR", "Raptr.dev" as a product name, or any earlier working name.
- **Never "egg" to people.** In the app, on the site and in emails people see "server",
  "game" and "add-on". Egg, yolk, recipe, Panel and Wings are words for contributors only.
- **Xena Studios** makes Raptr. Write it in full, as two words; "the studio" after that.
  It is the publisher, not part of the product name: "Raptr, by Xena Studios", never
  "Xena Raptr".

The full naming decision, including the Pterodactyl-style names for the parts
(Panel → the app, Wings → the engine, eggs and yolks), is
[decision 0006](decisions/0006-naming.md).

## Logos

Raptr has two drawn symbols and one wordmark. They are fixed outlines: never retype,
redraw or trace them; use the files.

| | Name | What it is | Use it for |
|---|---|---|---|
| ![](../assets/brand/press/svg/raptr-logo-on-dark.svg) | **The logo** | The raptor beside RAPTR | The default. Site header, docs, press, anywhere Raptr is introduced |
| ![](../assets/brand/press/svg/raptr-cloud-logo-on-dark.svg) | **The Cloud logo** | The logo, a rule, then CLOUD in JetBrains Mono | Raptr Cloud only: its sign-in screens and emails |
| <img src="../assets/brand/press/svg/raptr-mark-on-dark.svg" width="64" alt=""> | **The mark** | The running raptor alone | Beside the word "Raptr" in the app's own sidebar, and wherever the full logo has already been shown. It's wide, so small square spaces take the app icon instead |
| <img src="../assets/brand/press/svg/raptr-wordmark-on-dark.svg" width="120" alt=""> | **The wordmark** | RAPTR, outlined | Rarely alone: where the raptor is already on screen |
| <img src="../assets/brand/press/svg/raptr-icon.svg" width="48" alt=""> | **The app icon** | The claw R (an R whose leg ends in a claw) on a Signal Red tile | The app's icon, favicons, PWA icons, profile pictures (`raptr-avatar`) |
| <img src="../assets/icons/tray/tray@2x.png" width="18" alt=""> | **The tray icon** | The claw R reversed out of a rounded tile, one colour | The macOS menu bar and system tray only; the OS tints it |

The raptor and RAPTR always keep the spacing and size they have in the logo files. The
claw R belongs on the tile; on its own it's the app's in-product glyph (the welcome
screen, About), not a logo for others to use.

### Clear space and size

![The logo with its clear space: the height of RAPTR's letters on every side](brand/clear-space.svg)

- **Clear space:** keep the height of RAPTR's letters (the shaded square) free on every
  side of the logo and the Cloud logo. For the mark alone, half its height. Nothing else
  (text, edges, other logos) goes inside it.
- **Minimum size:**

| | On screen | In print |
|---|---|---|
| Logo | 120 px wide | 30 mm wide |
| Cloud logo | 200 px wide (CLOUD stays readable) | 45 mm wide |
| Mark | 28 px wide | 8 mm wide |
| App icon | 16 px | 5 mm |

### Colour ways

Each logo comes in four versions. Pick by the background, not by taste.

| Version | Raptor | RAPTR | Use on |
|---|---|---|---|
| `on-dark` | Signal Red (Console `accent`) | Console `text` | Console `bg` and other dark, calm backgrounds |
| `on-light` | Daylight `accent` | Daylight `text` | Daylight `bg`, white and other light, calm backgrounds |
| `black` | Ink (Daylight `text`) | Ink | One-colour print, engraving, light photos with a quiet area |
| `white` | White | White | Signal Red, dark photos with a quiet area, one-colour on dark |

### Do

| | | |
|---|---|---|
| ![On dark](brand/do-on-dark.svg) | ![On light](brand/do-on-light.svg) | ![White on Signal Red](brand/do-one-colour.svg) |
| `on-dark` on the Console background | `on-light` on the Daylight background | `white` on Signal Red |
| ![Cloud logo](brand/do-cloud.svg) | | |
| The Cloud logo, for Raptr Cloud only | | |

### Don't

| | | |
|---|---|---|
| ![Stretched](brand/dont-stretch.svg) | ![Rotated](brand/dont-rotate.svg) | ![Recoloured](brand/dont-recolour.svg) |
| Stretch, squash or skew it | Rotate or tilt it | Recolour it, even with other Raptr colours |
| ![Rearranged](brand/dont-rearrange.svg) | ![Effects](brand/dont-effects.svg) | ![Low contrast](brand/dont-low-contrast.svg) |
| Move, resize or swap its parts | Add shadows, glows, outlines or gradients | Put it where it doesn't stand out, such as red on red |

Also don't: retype RAPTR in a font, add words to the logo (other than the Cloud logo's
CLOUD), put it in a shape or badge, animate it, or use the raptor as a mascot doing
things.

## Colour

Raptr has two themes from one system: **Console** (dark, the default) and **Daylight**
(light, warm paper). The site and the app follow the system's setting; the app can also
be set by hand. Every colour is a token in
[`tokens.json`](../web/packages/tokens/tokens.json); nothing draws Raptr with a colour
that isn't one.

![The palette: Console on top, Daylight below](brand/palette.svg)

<!-- tokens:start (written by scripts/brand.mjs from tokens.json; don't edit) -->
| Token | Role | Console (dark) | Daylight (light) |
|---|---|---|---|
| `bg` | Page background | `#0F0808` | `#F9F6F5` |
| `raised` | Cards, panels, the sidebar | `#181110` | `#F4EFEE` |
| `sunken` | Wells and inputs set into a panel | `#0A0505` | `#EFE9E8` |
| `muted` | Hover and quiet fills | `#221918` | `#E9E2E1` |
| `rule` | Hairlines and borders | `#342C2B` | `#DED5D4` |
| `text` | Body text and headings | `#F5F0F0` (17.6:1) | `#190F0E` (17.5:1) |
| `text-muted` | Secondary text, mono labels | `#A39A99` (7.2:1) | `#5F5554` (6.7:1) |
| `accent` | Signal Red: the main action and what's live | `#F05653` (5.8:1) | `#D01025` (5.2:1) |
| `accent-strong` | Accent text on the accent wash; hover | `#F47C79` (7.6:1) | `#A50A1C` (7.3:1) |
| `accent-wash` | The selected row, notices | `#3A1716` | `#FBE3E2` |
| `on-accent` | Text and the claw R on Signal Red | `#1B0A09` (5.6:1) | `#FFFFFF` (5.6:1) |
| `ok` | `[ RUNNING ]`, success | `#66DA85` (11.3:1) | `#1D7A3F` (5.0:1) |
| `warn` | Warnings | `#F7B83D` (11.2:1) | `#8A5A00` (5.5:1) |
| `danger` | `[ CRASHED ]`, destructive actions | `#FB718C` (7.4:1) | `#B4123A` (6.3:1) |
| `terminal` | The console (dark in both themes) | `#0A0C11` | `#0A0C11` |
| `terminal-text` | Console text | `#E3DEDD` (14.7:1) | `#E3DEDD` (14.7:1) |
| `terminal-dim` | Console's own lines, dimmed | `#8C8584` (5.4:1) | `#8C8584` (5.4:1) |
| `terminal-rule` | Console borders | `#1F2127` | `#1F2127` |
<!-- tokens:end -->

Contrast is against the theme's `bg` (`on-accent` against `accent`, the terminal colours
against `terminal`).

- **One accent.** Signal Red means "the main action" or "this is live". It is never
  decoration: not for headings, illustrations or backgrounds. One solid red button per
  view.
- **Daylight deepens the red** (`#D01025`) so it stays readable on paper; never use the
  Console red on a light background, or the reverse.
- **State is spelled out**, never carried by colour alone: `[ RUNNING ]` in `ok`,
  `[ CRASHED ]` in `danger`.
- **The console stays dark** in both themes (`terminal` colours).
- **Contrast:** body text at least 7:1, everything else that must be read at least 4.5:1
  (WCAG 2 AA). `pnpm --filter @raptr/tokens check` checks every pair in `contrast.pairs`
  in both themes, and fails the build if one drops below.

## Type

| Face | Used for | Licence | Fallbacks |
|---|---|---|---|
| **Hanken Grotesk** | Words: headings, sentences, server names | SIL Open Font License 1.1 | system-ui, -apple-system, "Segoe UI", sans-serif |
| **JetBrains Mono** | What the machine says (addresses, commands, states, console) and every control: buttons, tabs, `// LABELS` | SIL Open Font License 1.1 | ui-monospace, "SF Mono", Menlo, Consolas, monospace |

Both ship with Raptr (variable fonts from
[`@raptr/tokens/fonts.css`](../web/packages/tokens/fonts.css), Latin and Latin Extended),
so nothing loads from a third party. Controls and labels are mono, upper case, with
0.08em tracking. Functional text is never smaller than 11 px. The wordmark is outlined
and needs no font.

## UI language and voice

**How Raptr talks.** Plain words, short sentences, calm. Written by people who run
servers, for people who want to play on one.

- Say what happens: "Updating backs it up first and rolls back if it doesn't start."
  Not "Seamless, worry-free updates!"
- No hype, no exclamation marks, no "simply", "just", "blazing", "magic" or "revolutionary".
- Headings are short statements, often two, each with a full stop: "Starts on your
  computer. Grows when you do." "Ask for a server. Get a running one."
- Every claim must be true for the release it talks about. No invented numbers, users,
  testimonials or benchmarks.
- **AI tools are named alike.** List them together (Claude Code, Codex, Gemini CLI,
  Cursor, VS Code, Zed, …) and never single one vendor's tool out. Generic actions say
  "Ask AI", not a product name.

**The visual language**, shared by the app and the site:

- `// LABEL`: mono, upper case, the `//` in the accent. Marks labels on lists, groups and
  metadata. Never an eyebrow above a heading.
- `[ STATE ]` chips: the state in words, in brackets, in its colour: `[ RUNNING ]`,
  `[ STOPPED ]`, `[ CRASHED ]`.
- Buttons and tabs in upper case mono: `NEW SERVER`, `RESTART`, `CONSOLE`.
- Icons are one-stroke line icons (Lucide in the app, authored SVG on the site), never
  emoji or Unicode symbols.
- Radii are small (4 px controls, 6 px panels, 10 px dialogs); hairline rules, no heavy
  shadows.

The details (layout, motion, type scale, density) are in
[the site's DESIGN.md](../web/apps/site/DESIGN.md) and
[the app's DESIGN.md](../web/apps/app/DESIGN.md).

## Imagery

- **Show the real product.** Screenshots of the actual app, or mocks drawn in HTML and
  CSS from its real screens. Sample data is plainly made up (Survival SMP, Steve, Alex).
- **No stock photos**, stock illustrations, 3D renders, gradient blobs or AI-generated
  art.
- **No invented claims** in images either: no fake reviews, user counts, star ratings or
  benchmarks.
- Game art belongs to its owners and appears only to say which games Raptr hosts.

## Files and how they're made

Everything is drawn from four masters and `tokens.json`. Edit a master or a token, then
run the command beside the outputs; `pnpm -C web check` (and so CI) fails when a
generated file is out of date.

| Files | Kind | Made by |
|---|---|---|
| `assets/brand/source/raptor.svg`, `wordmark.svg`, `claw-r.svg`, `cloud.svg` | **Masters** (outlines only) | Hand-kept. `cloud.svg` is CLOUD outlined from JetBrains Mono Medium with 0.08em tracking. |
| `web/packages/tokens/tokens.json` | **Master** (colour, type, radii, spacing) | Hand-kept |
| `web/packages/tokens/css/*` | Generated | `pnpm --filter @raptr/tokens build` |
| `assets/brand/press/svg/*`, `assets/brand/press/png/*`, `assets/brand/generated.json` | Generated (press kit) | `node scripts/brand.mjs` |
| `docs/brand/*.svg` and the colour table above | Generated | `node scripts/brand.mjs` |
| `web/apps/site/src/assets/brand/*` (Starlight's logos, `icon.svg`, `parts.json`), `web/apps/site/public/favicon.svg`, `web/apps/app/public/favicon.svg` | Generated copies the builds read | `node scripts/brand.mjs` |
| `web/apps/site/src/components/Logo.astro`, `web/apps/app/src/components/logo.tsx` | Outlines inlined in code | By hand; `node scripts/brand.mjs --check` fails if they stop matching the masters |
| `web/apps/site/public/og.png`, `public/apple-touch-icon.png`, `public/email/*.png` (the emails' Cloud logo and XENA mark) | Generated | `pnpm --filter @raptr/site og` (reads the site's `parts.json` and `icon.svg`) |
| `assets/icons/app/*.png`, `raptr.icns`, `Raptr.icon/` (macOS app icon, light and dark) | Generated | `node scripts/make-mac-icons.mjs` (needs macOS for `iconutil`) |
| `assets/icons/app/raptr.ico` (Windows) | Generated | `python3 scripts/make-windows-icon.py` (from the 1024 px PNG) |
| `assets/icons/tray/tray.png`, `tray@2x.png` | Hand-made | Drawn from the claw R; no script yet |
| `web/apps/app/public/pwa/*.png` (web app icons) | Hand-made | No script yet |
| `assets/brand/press/screenshots/*.png` | Captured | The app's web build against its fake engine (`?fake`), 1440 × 900 at 2x |

`node scripts/brand.mjs` needs `pnpm install` in `web/` (for the PNGs); `--check` needs
nothing. PNGs are checked against the SVG they were drawn from, so the check passes on
any machine.

## Xena Studios

Raptr is made by Xena Studios. Its places are:

- **The footer row.** Every Xena Studios site ends with one row: the XENA mark (linking
  to [xenastudios.co](https://xenastudios.co)) and `© <year> Xena Studios` in mono upper
  case. Raptr's site has it
  ([`Footer.astro`](../web/apps/site/src/components/Footer.astro)), and so do Raptr
  Cloud's emails.
- **The XENA mark is the studio's, not Raptr's.** Copy it from the footer of
  xenastudios.co, as
  [`XenaMark.astro`](../web/apps/site/src/components/XenaMark.astro) does, and don't
  edit, recolour beyond the footer's text colour, or redraw it here.
- There is **no "Not an official Minecraft product" line**: Raptr runs far more than
  Minecraft, and the legal page already says which marks belong to whom.
- The studio's own brand is kept outside this repository.

## Using the Raptr name and logo

Raptr's code is free under the [GNU AGPL-3.0](../LICENSE). The licence covers the code,
not the brand: "Raptr", the RAPTR wordmark, the raptor, the claw R and the Raptr Cloud
logo are marks of Xena Studios. This policy says how you may use them; it's meant to be
fair to everyone who builds on Raptr.

**You may, without asking:**

- Say what your thing works with or is about: "works with Raptr", "a Raptr plugin", "how
  to host Valheim with Raptr".
- Use the name and the unmodified logos in articles, videos, reviews, tutorials, talks,
  listings and links that refer to Raptr.
- Ship unmodified Raptr builds (from this repository or raptr.dev) under the Raptr name.
- Run your own Raptr for yourself, your friends or your community and say that's what it
  is.

**You may not:**

- Call a fork, a modified build or a hosted service "Raptr", or a name easily mistaken
  for it ("Raptr Pro", "RaptrHost"). **Forks and modified redistributions must use their
  own name and icon**, and remove Raptr's logos from the build. Saying "based on Raptr"
  is fine.
- Imply that Xena Studios made, endorses, sponsors or supports your product or service.
- Change the logos, or use them as part of your own logo, product name or domain.
- Use the marks on merchandise you sell.

Not sure, or want to do something else? Ask at
[support@raptr.dev](mailto:support@raptr.dev). The same terms are summarised on
[raptr.dev/legal](https://raptr.dev/legal/#marks) and in the
[README](../README.md#licence).

## Press kit

Everything in [`assets/brand/press/`](../assets/brand/press/): download the folder, or
the whole repository as a zip from GitHub.

| | SVG | PNG |
|---|---|---|
| Logo (`on-dark`, `on-light`, `black`, `white`) | `svg/raptr-logo-*.svg` | `png/raptr-logo-*-2048.png` |
| Cloud logo (same four) | `svg/raptr-cloud-logo-*.svg` | `png/raptr-cloud-logo-*-2048.png` |
| Mark (same four) | `svg/raptr-mark-*.svg` | `png/raptr-mark-*-1024.png` |
| Wordmark (`on-dark`, `on-light`) | `svg/raptr-wordmark-*.svg` | `png/raptr-wordmark-*-2048.png` |
| App icon (light and dark) | `svg/raptr-icon.svg`, `svg/raptr-icon-dark.svg` | `png/raptr-icon*-512.png`, `-1024.png` |
| Profile picture (square, safe for a circle crop) | `svg/raptr-avatar.svg` | `png/raptr-avatar-1024.png` |
| Screenshots (dark and light) | | `screenshots/server-dark.png`, `server-light.png` |

The short description, to copy:

> Raptr is a free, open-source app for hosting game servers on your own computer:
> Minecraft and hundreds of other games, with mods, backups and sharing online built in.
> It's made by Xena Studios and available for macOS, Windows and Linux at raptr.dev.

Press questions: [support@raptr.dev](mailto:support@raptr.dev).
