#!/usr/bin/env node
// Builds Raptr's macOS app icons from the claw R (assets/brand/source/claw-r.svg):
//
// - assets/icons/app/{32x32,128x128,256x256,512x512,1024x1024}.png and raptr.icns: the
//   red tile on Apple's icon grid (an 824px rounded square with its shadow, centred in a
//   1024px canvas), for macOS before 26, the Dock in dev builds, and Linux.
// - assets/icons/app/Raptr.icon: the Icon Composer icon for macOS 26 and later, which the
//   bundler compiles to Assets.car, with its own dark, tinted and clear looks.
//
// raptr.ico (Windows) stays full-bleed: scripts/make-windows-icon.py.
// Run from the repo root after `pnpm install` in web/: node scripts/make-mac-icons.mjs

import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const app = join(root, "assets/icons/app");
const { chromium } = createRequire(join(root, "web/apps/app/package.json"))("@playwright/test");

const RED = "#F05653";
const INK = "#1B0A09";
// The claw R, placed in a 512 box (as the app's Logo draws it).
const claw = readFileSync(join(root, "assets/brand/source/claw-r.svg"), "utf8").match(/ d="([^"]+)"/)[1];
const glyph = (fill) =>
  `<path fill="${fill}" fill-rule="evenodd" transform="translate(-14.4 452.8) scale(0.536)" d="${claw}"/>`;

// The classic icon: Apple's grid puts the tile at 100..924, corner radius 185.4.
const classic = `<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <defs>
    <filter id="shadow" x="-20%" y="-20%" width="140%" height="140%">
      <feDropShadow dx="0" dy="10" stdDeviation="12" flood-color="#000" flood-opacity="0.3"/>
    </filter>
    <linearGradient id="sheen" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#fff" stop-opacity="0.14"/>
      <stop offset="1" stop-color="#000" stop-opacity="0.06"/>
    </linearGradient>
  </defs>
  <rect x="100" y="100" width="824" height="824" rx="185.4" fill="${RED}" filter="url(#shadow)"/>
  <rect x="100" y="100" width="824" height="824" rx="185.4" fill="url(#sheen)"/>
  <g transform="translate(196 176) scale(1.225)">${glyph(INK)}</g>
</svg>`;

// The Icon Composer layer: the claw R alone on the 1024 canvas, which macOS masks to its
// own shape and lights as glass. The R takes about two thirds of the width, centred
// between its bowl and the claw below the baseline, in both.
const layer = `<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <g transform="translate(117 93) scale(1.53)">${glyph(INK)}</g>
</svg>`;

const srgb = (hex, a = 1) => {
  const [r, g, b] = [1, 3, 5].map((i) => Number.parseInt(hex.slice(i, i + 2), 16) / 255);
  return `srgb:${[r, g, b, a].map((v) => v.toFixed(5)).join(",")}`;
};
const iconJson = {
  fill: { "automatic-gradient": srgb(RED) },
  "fill-specializations": [
    { value: { "automatic-gradient": srgb(RED) } },
    { appearance: "dark", value: { "automatic-gradient": srgb("#2A1413") } },
  ],
  groups: [
    {
      layers: [
        {
          "fill-specializations": [
            { value: { solid: srgb(INK) } },
            { appearance: "dark", value: { solid: srgb(RED) } },
          ],
          glass: true,
          "image-name": "claw.svg",
          name: "claw",
        },
      ],
      shadow: { kind: "neutral", opacity: 0.5 },
      specular: true,
      translucency: { enabled: true, value: 0.4 },
    },
  ],
  "supported-platforms": { squares: ["macOS"] },
};

const icon = join(app, "Raptr.icon");
rmSync(icon, { recursive: true, force: true });
mkdirSync(join(icon, "Assets"), { recursive: true });
writeFileSync(join(icon, "Assets/claw.svg"), `${layer}\n`);
writeFileSync(join(icon, "icon.json"), `${JSON.stringify(iconJson, null, 2)}\n`);

const browser = await chromium.launch();
const page = await browser.newPage();
const render = async (px, out) => {
  await page.setViewportSize({ width: px, height: px });
  await page.setContent(
    `<style>html,body{margin:0;background:transparent}svg{display:block;width:${px}px;height:${px}px}</style>${classic}`,
  );
  await page.screenshot({ path: out, omitBackground: true });
};
for (const px of [32, 128, 256, 512, 1024]) await render(px, join(app, `${px}x${px}.png`));

const work = mkdtempSync(join(tmpdir(), "raptr-icon-"));
const set = join(work, "raptr.iconset");
mkdirSync(set);
for (const pt of [16, 32, 128, 256, 512]) {
  await render(pt, join(set, `icon_${pt}x${pt}.png`));
  await render(pt * 2, join(set, `icon_${pt}x${pt}@2x.png`));
}
await browser.close();
execFileSync("iconutil", ["-c", "icns", set, "-o", join(app, "raptr.icns")]);
rmSync(work, { recursive: true, force: true });
console.log(`wrote the PNGs, raptr.icns and Raptr.icon in ${app}`);
