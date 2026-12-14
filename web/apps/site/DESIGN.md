# Design: raptr.dev

The marketing pages (everything outside /docs) in Raptr's own design system. Product
truth lives in PRODUCT.md; the values live in @raptr/tokens (web/packages/tokens), which
this file never restates as hex. Shared pieces are in src/styles/site.css and
src/components.

## World
- **Themes:** "Console" (dark) and "Daylight" (light), chosen by the system. Every colour
  is a token: `bg`, `raised`, `sunken`, `rule`, `text`, `text-muted`, one `accent` (red),
  `ok`, `warn`, `danger`, and the `terminal` set, which stays dark in both themes.
- **Type:** Hanken Grotesk for words; JetBrains Mono for anything the machine says
  (addresses, commands, states, labels) and for buttons, as in the app.
- **Labels:** `// LABEL` (`.kicker`) marks labels in lists, mocks, metadata and the footer.
  It is never an eyebrow above a page or section heading.
- **States are spelled out:** `[ RUNNING ]` (`.chip`), never colour alone.
- **Product moments, not illustrations:** the real app screenshot, and mocks drawn in
  HTML/CSS from the app's own screens (AppMock, MachinesMock, PhoneMock, TeamMock).
  Mock data is plainly made up (names, machines). No stock icons, gradient blobs,
  testimonials or stats.
- **Icons:** authored SVG in one stroke (Check, Arrow), never Unicode glyphs.

## Layout grammar (pacing after t3.codes, nothing else from it)
- **Hero:** centered mark, `h-display` headline (second line in the accent), a centered
  `.lede`, one primary button with a quiet link beside it, a mono release line, then the
  framed app screenshot at full content width over a faint console grid (`.grid-field`).
- **Sections:** full width, split by hairlines (`.section`: a top rule and even
  `clamp(4.5rem, 9vw, 7rem)` padding), no alternating bands. Headings are `h-section`,
  left-aligned with a `.lede` under them.
- **Section forms, varied down the page:** split (mock beside text with a check list),
  wide content under a heading (library grid, the tools spec sheet), centered heading over
  two panels (terminal and card), a ruled strip of three cells, and a closing `h-display`
  call to action with two buttons.
- **Links that lead on:** `.link-quiet` (text colour, accent arrow); inline links in copy
  use `.link` (accent, underlined).
- **Other pages:** `h-page` title with a `.lede`, no eyebrow.

## Type scale
`h-display` clamp(2.5rem, 6.4vw, 4.75rem), tracking -0.035em · `h-page` clamp(2.25rem,
5vw, 3.5rem) · `h-section` clamp(2rem, 4.2vw, 3rem), tracking -0.03em · `.lede` 1.125rem,
max 40rem · body 1.0625rem · functional text never under 11px (0.6875rem).

## Motion
One authored moment: the hero screenshot rises in once (`.rise`, ease-out quint). Nothing
moves with reduced motion. Hovers change colour or nudge an arrow, nothing more.

## Floor
WCAG 2.1 AA in both themes (axe clean), headings in order, no horizontal scroll from
320 px, prose measure about 62ch, `text-wrap: pretty` on running text and `balance` on
headings, minimal client JS (OS detection, copy buttons).
