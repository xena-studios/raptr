# Design: the Raptr app

The desktop app's UI and the web and phone app at cloud.raptr.dev, in the same system as
raptr.dev (web/apps/site/DESIGN.md), at app density. The values live in @raptr/tokens
(web/packages/tokens) and src/styles.css, which this file never restates as hex. Product
truth is in web/apps/site/PRODUCT.md.

## World

- **Themes:** "Console" (dark) and "Daylight" (light), following the system unless chosen
  in Settings → Appearance, plus the High contrast and Calm styles. Every colour is a token.
  The console and other terminal surfaces stay dark in both themes.
- **Type:** Hanken Grotesk for words; JetBrains Mono for what the machine says (addresses,
  states, labels, tabs) and for buttons. Functional text never under 11px (0.6875rem).
- **Labels:** `mono-label` (mono, 0.6875rem, 0.08em tracking, upper case, muted) for column
  heads and metadata; `kicker` adds the accent `// ` for labels on lists and groups (the
  sidebar's sections, Home's groups, the settings' groups). Never an eyebrow above a page or
  section heading: write it into the heading instead ("Last backup 2 hours ago").
- **States are spelled out:** `[ RUNNING ]` (`chip`, components/state.tsx), in the state's
  text colour; a state on its way (starting, stopping) carries its pulsing dot. The
  sidebar's rows lead with the dot and say the state in words beside it.
- **Icons:** Lucide, one stroke; no Unicode glyphs (a `<details>` marker is a chevron).

## Layout

- **Shell:** the sidebar (servers by machine and group, Settings, Databases and Docs at the
  bottom) and the screen beside it. The open server's row is lit with the accent wash. On a
  phone the sidebar is a drawer that slides in from the left and back.
- **Screen header:** title, a line about it, actions on the right, over a rule
  (`ScreenHeader`). A server's header adds its state, its facts line (loader and version,
  the address to copy) and the tabs. The title keeps a basis of its own: when the actions
  don't fit beside it they wrap under it, never squeeze it away.
- **Home** is titled for the computer ("This Mac", "This PC"); its servers are labelled as
  in the sidebar (SERVERS for the ones not in a group, only when there are groups, then
  each group), never "Other" with nothing above to contrast with.
- **Body:** `page-body`: left-aligned under the title (same edge as the header), at most
  64rem, 1.5rem gutter (1rem on phones), 2rem between sections. Tools that want the room
  (console, files, editor) run the full width.
- **Nothing arrives above what you're looking at.** Something that turns up after the page
  (an update being ready) goes where it takes no height: the header's action row.
  Skeletons (components/skeleton.tsx) take the exact room of what they stand for; change
  them with the screen.
- **Radii:** 4px controls (buttons, inputs, selects, menu items), 6px panels and cards,
  10px dialogs and the settings window.
- **One primary per view:** a solid accent button is the view's main act; Stop, Restart and
  the rest are outline.

## Touch

On a coarse pointer (phones, tablets) controls grow to a finger: buttons 40px (36px small),
inputs 40px, icon buttons 40px, menu items and sidebar rows taller (`coarse:` variant).
Desktop density is unchanged. Hover styles only apply where there is hover (Tailwind 4's
`hover:`), so a tap never leaves one stuck.

## Motion

Curves are tokens: `--ease-out` cubic-bezier(0.23, 1, 0.32, 1) for anything entering,
leaving or answering a press; `--ease-in-out` for movement on screen; `--ease-drawer` for
the phone's sidebar.

- **Press:** buttons sink to 0.97 (75ms in, 150ms back); cards to 0.985.
- **Popups:** menus, popovers and tooltips scale from 0.96 and fade from their trigger
  (`--transform-origin`), 150ms in, 100ms out; tooltips after the first open instantly.
  Dialogs and the settings window scale from 0.96/0.985 and fade, 200ms in, 150ms out, over
  a scrim that dims the page. All are CSS transitions on Base UI's starting and ending
  styles, so closing one halfway turns it around from where it is.
- **Drawer:** 300ms on transform, mounted throughout and inert while shut.
- **Progress:** bars grow by `scaleX`, never by width.
- **Never:** motion on keyboard actions (⌘B folds the sidebar with no slide), scroll
  reveals, loops other than a spinner and the skeletons' sheen.
- **Reduced motion:** nothing moves, slides or scales; colour and opacity still ease, so a
  change still reads as one.

## Console

xterm draws with WebGL on a GPU. Where WebGL runs in software (SwiftShader, llvmpipe: VMs,
remote desktops, headless browsers) it uses the DOM renderer instead: software WebGL is
read back for every frame, at a cost that grows with the console's height.

## Floor

WCAG 2.1 AA in both themes (axe clean in the e2e suite), no horizontal scroll from 320px,
tabular numbers for anything that ticks, focus rings in the accent, CLS about 0 (the
loading work in #130: preload queue, skeletons, a delayed Loading, keep-previous data).
