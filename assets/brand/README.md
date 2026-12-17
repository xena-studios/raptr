# Raptr brand files

The one home of Raptr's logos. The rules for using them (names, clear space, colours,
type, voice, and who may use the marks) are in [docs/BRAND.md](../../docs/BRAND.md).

| Folder | What | Edit? |
|---|---|---|
| [`source/`](source/) | The masters: `raptor.svg` (the mark), `wordmark.svg` (RAPTR), `claw-r.svg` (the app icon's R) and `cloud.svg` (the Cloud logo's label), as plain outlines | Yes, carefully: everything else is drawn from these |
| [`press/`](press/) | The press kit: every logo, mark, icon and avatar as SVG and PNG, in each colour way, plus screenshots | No: generated |
| `generated.json` | Which SVG each PNG was drawn from, for `--check` | No: generated |

Colours come from [`web/packages/tokens/tokens.json`](../../web/packages/tokens/tokens.json),
never from the masters (they carry no colour).

```sh
node scripts/brand.mjs          # regenerate press/, docs/brand/ and the copies the site and app read
node scripts/brand.mjs --check  # what CI runs (inside `pnpm -C web check`)
```

The platform icons the desktop build reads are in [`assets/icons/`](../icons/): `app/`
(made by `scripts/make-mac-icons.mjs` and `scripts/make-windows-icon.py` from
`source/claw-r.svg`) and `tray/`.
