#!/usr/bin/env node
// Builds every brand file from the four masters in assets/brand/source/ and the colours in
// web/packages/tokens/tokens.json (docs/BRAND.md has the rules; assets/brand/README.md the map):
//
// - assets/brand/press/svg/*.svg and press/png/*.png: the press kit (logos, Cloud logos,
//   marks, wordmarks, app icons, avatar) in each colour way.
// - docs/brand/*.svg: the examples in docs/BRAND.md.
// - The copies the builds read: the site's src/assets/brand/ (Starlight's logos, icon.svg
//   and parts.json for its og script) and both apps' favicon.svg.
//
// It also checks the outlines written into code (Logo.astro, the app's logo.tsx, the macOS
// Icon Composer layer) still match the masters.
//
//   node scripts/brand.mjs          # write everything (PNGs need `pnpm install` in web/)
//   node scripts/brand.mjs --check  # fail if anything is stale; no dependencies, CI runs it
//
// PNGs are checked by the SVG they were drawn from (assets/brand/generated.json), so the
// check doesn't depend on a rasteriser giving the same bytes on every machine.

import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const check = process.argv.includes("--check");
const read = (p) => readFileSync(join(root, p), "utf8");
const pathOf = (p) => read(p).match(/ d="([^"]+)"/)[1];

const raptor = pathOf("assets/brand/source/raptor.svg");
const word = pathOf("assets/brand/source/wordmark.svg");
const claw = pathOf("assets/brand/source/claw-r.svg");
const cloud = pathOf("assets/brand/source/cloud.svg");

const tokens = JSON.parse(read("web/packages/tokens/tokens.json")).color;
const dark = tokens.console;
const light = tokens.daylight;
// One-colour versions: Daylight's text (near black) and plain white.
const INK = light.text;
const WHITE = "#FFFFFF";
// The tile of the macOS app icon's dark look (scripts/make-mac-icons.mjs); not a UI colour.
const ICON_DARK = "#2A1413";

// Geometry, in the 257 × 46 box of the logo (the raptor beside RAPTR).
const RAPTOR_T = `translate(0 -3)`;
const WORD_T = `translate(113.05 34.11) scale(0.03235)`;
// The Cloud logo, as the app draws "RAPTR | CLOUD" (Wordmark with a label) and the emails'
// images: a 1-unit rule, then CLOUD in JetBrains Mono Medium. Scaled from the 32px email
// lockup (web/apps/site/scripts/og.mjs) to the 46-unit box.
const k = 46 / 32;
const RULE_X = 257 + 12 * k;
const CLOUD_X = RULE_X + 13 * k;
const CLOUD_T = `translate(${r2(CLOUD_X)} ${r2(20.4 * k)}) scale(${r2((12 * k) / 1000, 5)})`;
const CLOUD_W = Math.ceil(CLOUD_X + (3244 * 12 * k) / 1000);

function r2(n, d = 2) {
  return Number(n.toFixed(d));
}

const svg = (vb, title, body) =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${vb}">\n  <title>${title}</title>\n${body}</svg>\n`;
const p = (attrs, d) => `  <path ${attrs} d="${d}"/>\n`;

const logo = (mark, text, title = "Raptr") =>
  svg(
    "0 0 257 46",
    title,
    p(`transform="${RAPTOR_T}" fill-rule="evenodd" fill="${mark}"`, raptor) +
      p(`transform="${WORD_T}" fill="${text}"`, word),
  );
const cloudLogo = (mark, text, rule, label) =>
  svg(
    `0 0 ${CLOUD_W} 46`,
    "Raptr Cloud",
    p(`transform="${RAPTOR_T}" fill-rule="evenodd" fill="${mark}"`, raptor) +
      p(`transform="${WORD_T}" fill="${text}"`, word) +
      `  <rect x="${r2(RULE_X)}" y="${r2(7 * k)}" width="${r2(k)}" height="${r2(18 * k)}" fill="${rule}"/>\n` +
      p(`transform="${CLOUD_T}" fill="${label}"`, cloud),
  );
const mark = (fill) => svg("0 3 96 46", "Raptr", p(`fill-rule="evenodd" fill="${fill}"`, raptor));
const wordmark = (fill) => svg("81.8 -687.4 4331.4 687.4", "Raptr", p(`fill="${fill}"`, word));
const CLAW_IN_TILE = "translate(28.16 409.6) scale(0.448)";
const icon = (tile, glyph) =>
  svg(
    "0 0 512 512",
    "Raptr",
    `  <rect width="512" height="512" rx="96" fill="${tile}"/>\n` +
      p(`transform="${CLAW_IN_TILE}" fill-rule="evenodd" fill="${glyph}"`, claw),
  );
// Square and full-bleed for profile pictures; the claw R is smaller so a circle crop keeps it.
const avatar = svg(
  "0 0 512 512",
  "Raptr",
  `  <rect width="512" height="512" fill="${dark.accent}"/>\n` +
    p(`transform="translate(77.2 369.8) scale(0.3516)" fill-rule="evenodd" fill="${dark["on-accent"]}"`, claw),
);

// name → [svg, png widths]
const press = {
  "raptr-logo-on-dark": [logo(dark.accent, dark.text), [2048]],
  "raptr-logo-on-light": [logo(light.accent, light.text), [2048]],
  "raptr-logo-black": [logo(INK, INK), [2048]],
  "raptr-logo-white": [logo(WHITE, WHITE), [2048]],
  "raptr-cloud-logo-on-dark": [cloudLogo(dark.accent, dark.text, dark.rule, dark["text-muted"]), [2048]],
  "raptr-cloud-logo-on-light": [cloudLogo(light.accent, light.text, light.rule, light["text-muted"]), [2048]],
  "raptr-cloud-logo-black": [cloudLogo(INK, INK, INK, INK), [2048]],
  "raptr-cloud-logo-white": [cloudLogo(WHITE, WHITE, WHITE, WHITE), [2048]],
  "raptr-mark-on-dark": [mark(dark.accent), [1024]],
  "raptr-mark-on-light": [mark(light.accent), [1024]],
  "raptr-mark-black": [mark(INK), [1024]],
  "raptr-mark-white": [mark(WHITE), [1024]],
  "raptr-wordmark-on-dark": [wordmark(dark.text), [2048]],
  "raptr-wordmark-on-light": [wordmark(light.text), [2048]],
  "raptr-icon": [icon(dark.accent, dark["on-accent"]), [512, 1024]],
  "raptr-icon-dark": [icon(ICON_DARK, dark.accent), [512, 1024]],
  "raptr-avatar": [avatar, [1024]],
};

// The examples in docs/BRAND.md: one tile each, the logo centred on its background.
const tile = (bg, inner, { w = 320, h = 160, border = null } = {}) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">\n` +
  `  <rect width="${w}" height="${h}" rx="6" fill="${bg}"${border ? ` stroke="${border}"` : ""}/>\n${inner}</svg>\n`;
// The logo's paths at a scale, top-left at (x, y).
const logoAt = (x, y, s, markFill, textFill, extra = "") =>
  `  <g transform="translate(${x} ${y}) scale(${s})"${extra}>\n  ` +
  p(`transform="${RAPTOR_T}" fill-rule="evenodd" fill="${markFill}"`, raptor) +
  "  " +
  p(`transform="${WORD_T}" fill="${textFill}"`, word) +
  "  </g>\n";
const S = 0.8; // 257 × 46 → 205.6 × 36.8, centred in 320 × 160
const X = 57.2;
const Y = 61.6;
// Clear space: the height of RAPTR's letters (22.24 units) on every side.
const cap = 687.4 * 0.03235;
const clear = (() => {
  const s = 0.8;
  const pad = cap * s;
  const x = (360 - 257 * s) / 2;
  const y = (180 - 46 * s) / 2;
  const dash = `fill="none" stroke="${dark["text-muted"]}" stroke-width="1" stroke-dasharray="4 3"`;
  return tile(
    dark.bg,
    `  <rect x="${r2(x - pad)}" y="${r2(y - pad)}" width="${r2(257 * s + 2 * pad)}" height="${r2(46 * s + 2 * pad)}" ${dash}/>\n` +
      `  <rect x="${r2(x)}" y="${r2(y)}" width="${r2(257 * s)}" height="${r2(46 * s)}" fill="none" stroke="${dark.rule}"/>\n` +
      // One R-height block on the left to show the unit.
      `  <rect x="${r2(x - pad)}" y="${r2(y + (46 * s - pad) / 2)}" width="${r2(pad)}" height="${r2(pad)}" fill="${dark["accent-wash"]}"/>\n` +
      logoAt(r2(x), r2(y), s, dark.accent, dark.text),
    { w: 360, h: 180 },
  );
})();
const examples = {
  "clear-space": clear,
  "do-on-dark": tile(dark.bg, logoAt(X, Y, S, dark.accent, dark.text)),
  "do-on-light": tile(light.bg, logoAt(X, Y, S, light.accent, light.text), { border: light.rule }),
  "do-one-colour": tile(dark.accent, logoAt(X, Y, S, WHITE, WHITE)),
  "do-cloud": tile(
    dark.bg,
    `  <g transform="translate(${r2((320 - CLOUD_W * 0.62) / 2)} ${r2((160 - 46 * 0.62) / 2)}) scale(0.62)">\n` +
      cloudLogo(dark.accent, dark.text, dark.rule, dark["text-muted"])
        .split("\n")
        .filter((l) => l.startsWith("  <path") || l.startsWith("  <rect"))
        .map((l) => `  ${l}\n`)
        .join("") +
      "  </g>\n",
  ),
  "dont-stretch": tile(
    dark.bg,
    logoAt(20, 65, S, dark.accent, dark.text).replace(`scale(${S})`, `scale(${r2(S * 1.35)} ${r2(S * 0.8)})`),
  ),
  "dont-rotate": tile(
    dark.bg,
    `  <g transform="rotate(-12 160 80)">\n${logoAt(X, Y, S, dark.accent, dark.text)}  </g>\n`,
  ),
  "dont-recolour": tile(dark.bg, logoAt(X, Y, S, dark.ok, dark.warn)),
  "dont-rearrange": tile(
    dark.bg,
    // RAPTR first, the raptor after it.
    `  <g transform="translate(${X} ${Y}) scale(${S})">\n` +
      `    <path transform="translate(-113.05 0) ${WORD_T}" fill="${dark.text}" d="${word}"/>\n` +
      `    <path transform="translate(161 -3)" fill-rule="evenodd" fill="${dark.accent}" d="${raptor}"/>\n` +
      "  </g>\n",
  ),
  "dont-effects": tile(
    dark.bg,
    `  <defs><filter id="glow" x="-20%" y="-50%" width="140%" height="200%"><feDropShadow dx="0" dy="4" stdDeviation="4" flood-color="${dark.accent}" flood-opacity="0.9"/></filter></defs>\n` +
      logoAt(X, Y, S, dark.accent, dark.text, ` filter="url(#glow)" stroke="${dark.warn}" stroke-width="1.2"`),
  ),
  "dont-low-contrast": tile(light.accent, logoAt(X, Y, S, dark.accent, light.bg)),
};

// The copies the builds read, byte for byte as the site and app expect them.
const copies = {
  "web/apps/site/src/assets/brand/parts.json": JSON.stringify({ width: 257, mark: raptor, word }),
  "web/apps/site/src/assets/brand/logo-dark.svg": `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 257 46"><title>Raptr</title><path transform="${RAPTOR_T}" fill-rule="evenodd" fill="${dark.accent}" d="${raptor}"/><path transform="${WORD_T}" fill="${dark.text}" d="${word}"/></svg>\n`,
  "web/apps/site/src/assets/brand/logo-light.svg": `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 257 46"><title>Raptr</title><path transform="${RAPTOR_T}" fill-rule="evenodd" fill="${light.accent}" d="${raptor}"/><path transform="${WORD_T}" fill="${light.text}" d="${word}"/></svg>\n`,
  "web/apps/site/src/assets/brand/icon.svg": `<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512"><rect width="512" height="512" rx="96" fill="${dark.accent}"/><path d="${claw}" transform="${CLAW_IN_TILE}" fill-rule="evenodd" fill="${dark["on-accent"]}"/></svg>`,
  "web/apps/site/public/favicon.svg": `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><title>Raptr</title><rect width="32" height="32" rx="6" fill="${dark.accent}"/><path d="${claw}" transform="translate(1.76 25.6) scale(0.028)" fill-rule="evenodd" fill="${dark["on-accent"]}"/></svg>\n`,
  "web/apps/app/public/favicon.svg": `<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512"><title>Raptr</title><rect width="512" height="512" rx="96" fill="${dark.accent}"/><path d="${claw}" transform="${CLAW_IN_TILE}" fill-rule="evenodd" fill="${dark["on-accent"]}"/></svg>`,
};

// Outlines written into code: each file must still contain these paths.
const srgb = (hex) =>
  `srgb:${[1, 3, 5].map((i) => (Number.parseInt(hex.slice(i, i + 2), 16) / 255).toFixed(5)).join(",")},1.00000`;
const inline = {
  "web/apps/site/src/components/Logo.astro": [raptor, word],
  "web/apps/app/src/components/logo.tsx": [claw, raptor],
  "assets/icons/app/Raptr.icon/Assets/claw.svg": [claw],
  "assets/icons/app/Raptr.icon/icon.json": [srgb(dark.accent), srgb(dark["on-accent"]), srgb(ICON_DARK)],
};
// Known difference, left on purpose: the app's WORDMARK (logo.tsx) is the earlier RAPTR,
// its last R 24 units (under a pixel at the app's sizes) closer to the T. Moving it to the
// master changes the app's drawing, so it waits for an app change of its own.

// The colour table in docs/BRAND.md (between the tokens markers) and its palette picture.
const roles = {
  bg: "Page background",
  raised: "Cards, panels, the sidebar",
  sunken: "Wells and inputs set into a panel",
  muted: "Hover and quiet fills",
  rule: "Hairlines and borders",
  text: "Body text and headings",
  "text-muted": "Secondary text, mono labels",
  accent: "Signal Red: the main action and what's live",
  "accent-strong": "Accent text on the accent wash; hover",
  "accent-wash": "The selected row, notices",
  "on-accent": "Text and the claw R on Signal Red",
  ok: "`[ RUNNING ]`, success",
  warn: "Warnings",
  danger: "`[ CRASHED ]`, destructive actions",
  terminal: "The console (dark in both themes)",
  "terminal-text": "Console text",
  "terminal-dim": "Console's own lines, dimmed",
  "terminal-rule": "Console borders",
};
const lum = (hex) => {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = Number.parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const ratio = (a, b) => {
  const [x, y] = [lum(a), lum(b)].sort((m, n) => n - m);
  return (x + 0.05) / (y + 0.05);
};
const names = Object.keys(dark).filter((n) => !n.startsWith("$"));
const against = (t, n) => {
  if (["bg", "raised", "sunken", "muted", "rule", "accent-wash", "terminal", "terminal-rule"].includes(n)) return "";
  const base = n === "on-accent" ? t.accent : n.startsWith("terminal") ? t.terminal : t.bg;
  return ` (${ratio(t[n], base).toFixed(1)}:1)`;
};
const table = [
  "| Token | Role | Console (dark) | Daylight (light) |",
  "|---|---|---|---|",
  ...names.map(
    (n) =>
      `| \`${n}\` | ${roles[n] ?? ""} | \`${dark[n]}\`${against(dark, n)} | \`${light[n]}\`${against(light, n)} |`,
  ),
].join("\n");
const tokensBlock = `<!-- tokens:start (written by scripts/brand.mjs from tokens.json; don't edit) -->\n${table}\n<!-- tokens:end -->`;
const brandDoc = (() => {
  const doc = read("docs/BRAND.md");
  return doc.replace(/<!-- tokens:start[\s\S]*?<!-- tokens:end -->/, tokensBlock);
})();
examples.palette = (() => {
  const sw = 64;
  const gap = 8;
  const shown = names.filter((n) => !n.startsWith("terminal-"));
  const w = shown.length * (sw + gap) + gap;
  const row = (t, y) =>
    `  <rect y="${y}" width="${w}" height="${sw + 2 * gap}" fill="${t.bg}"/>\n` +
    shown
      .map(
        (n, i) =>
          `  <rect x="${gap + i * (sw + gap)}" y="${y + gap}" width="${sw}" height="${sw}" rx="4" fill="${t[n]}" stroke="${t.rule}"/>`,
      )
      .join("\n") +
    "\n";
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${2 * (sw + 2 * gap)}" viewBox="0 0 ${w} ${2 * (sw + 2 * gap)}">\n  <title>Console (top) and Daylight (bottom): ${shown.join(", ")}</title>\n${row(dark, 0)}${row(light, sw + 2 * gap)}</svg>\n`;
})();

// Text outputs.
const text = { ...copies, "docs/BRAND.md": brandDoc };
for (const [name, [s]] of Object.entries(press)) text[`assets/brand/press/svg/${name}.svg`] = s;
for (const [name, s] of Object.entries(examples)) text[`docs/brand/${name}.svg`] = s;

// PNG outputs, keyed by the hash of the SVG each is drawn from.
const hash = (s) => createHash("sha256").update(s).digest("hex").slice(0, 16);
const pngs = {};
for (const [name, [s, widths]] of Object.entries(press))
  for (const w of widths) pngs[`assets/brand/press/png/${name}-${w}.png`] = { svg: s, w };
const manifestPath = "assets/brand/generated.json";
const manifest = Object.fromEntries(
  Object.entries(pngs).map(([f, { svg: s, w }]) => [f, `${hash(s)} ${w}w`]),
);
const manifestText = `${JSON.stringify(
  {
    $description:
      "Written by scripts/brand.mjs: each PNG and the hash of the SVG it was drawn from, so `--check` can tell a stale PNG without rasterising.",
    png: manifest,
  },
  null,
  2,
)}\n`;

if (check) {
  const stale = [];
  for (const [f, want] of Object.entries(text))
    if (!existsSync(join(root, f)) || read(f) !== want) stale.push(f);
  if (!existsSync(join(root, manifestPath)) || read(manifestPath) !== manifestText) stale.push(manifestPath);
  for (const f of Object.keys(pngs)) if (!existsSync(join(root, f))) stale.push(f);
  for (const [f, needles] of Object.entries(inline))
    if (needles.some((n) => !read(f).includes(n))) stale.push(`${f} (its outlines or colours differ from the masters)`);
  if (stale.length) {
    console.error(`brand: stale; run \`node scripts/brand.mjs\`:\n  ${stale.join("\n  ")}`);
    process.exit(1);
  }
  console.log(`brand: ${Object.keys(text).length + Object.keys(pngs).length} files up to date`);
} else {
  for (const [f, s] of Object.entries(text)) {
    mkdirSync(dirname(join(root, f)), { recursive: true });
    writeFileSync(join(root, f), s);
  }
  const { Resvg } = createRequire(join(root, "web/apps/site/package.json"))("@resvg/resvg-js");
  for (const [f, { svg: s, w }] of Object.entries(pngs)) {
    mkdirSync(dirname(join(root, f)), { recursive: true });
    writeFileSync(join(root, f), new Resvg(s, { fitTo: { mode: "width", value: w } }).render().asPng());
  }
  writeFileSync(join(root, manifestPath), manifestText);
  for (const [f, needles] of Object.entries(inline))
    if (needles.some((n) => !read(f).includes(n))) console.warn(`brand: ${f} no longer matches the masters; update it`);
  console.log(`brand: wrote ${Object.keys(text).length} SVG/JSON files and ${Object.keys(pngs).length} PNGs`);
}
