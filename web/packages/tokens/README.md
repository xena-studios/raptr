# @raptr/tokens

Raptr's design tokens: **one file, [`tokens.json`](tokens.json)**, for colours (the dark
"Console" and the light "Daylight"), fonts, radii and spacing. Everything that draws Raptr
reads from it.

```sh
pnpm --filter @raptr/tokens build   # regenerate css/ from tokens.json
pnpm --filter @raptr/tokens check   # fail if css/ is stale or a colour pair is below its contrast minimum
```

| Output | What |
|---|---|
| `css/tokens.css` | CSS variables (`--raptr-bg`, `--raptr-accent`, `--raptr-font-sans`, …). The Console by default; Daylight when the system is light (`prefers-color-scheme`) or a page sets `data-theme="light"`. |
| `css/tailwind.css` | A Tailwind v4 `@theme` mapping utilities (`bg-bg`, `text-accent`, `font-mono`, `rounded-md`, …) onto those variables. Tailwind's default palette is cleared, so only Raptr's colours exist. |

The generated CSS is committed, so apps work without building this package first; CI runs
`check` to keep it in step.

## Rules
- **One accent.** Signal Red (`accent`) means the action or what's live, never decoration.
- State is always spelled out (`[ RUNNING ]`), never carried by colour alone.
- Hanken Grotesk for sentences; JetBrains Mono for anything a machine says and every control.
- Every pair in `contrast.pairs` is checked against WCAG 2 in both themes on `check`.

## Who uses it
The site (`web/apps/site`) and the desktop app (`web/apps/app`) both import
`@raptr/tokens/tokens.css`, `@raptr/tokens/tailwind.css` and `@raptr/tokens/fonts.css`
(Hanken Grotesk and JetBrains Mono, Latin and Latin Extended only), so a change reaches
both. Run `pnpm --filter @raptr/tokens build` after editing `tokens.json`; CI runs `check`.
