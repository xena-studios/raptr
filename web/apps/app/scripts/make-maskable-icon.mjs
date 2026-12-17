#!/usr/bin/env node
// Builds the web app's maskable icon (public/pwa/maskable-512.png) from the claw R
// (assets/icons/mark.svg): the red tile edge to edge, the R inside the safe zone (the
// middle 80%), so Android's round, squircle or teardrop masks never cut into it.
// Run from web/apps/app after `pnpm install` in web/: node scripts/make-maskable-icon.mjs

import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { chromium } from "@playwright/test";

const app = resolve(import.meta.dirname, "..");
const root = resolve(app, "../../..");
const out = join(app, "public/pwa/maskable-512.png");

// The same red, ink and sheen as the app icon (scripts/make-mac-icons.mjs).
const RED = "#F05653";
const INK = "#1B0A09";
const claw = readFileSync(join(root, "assets/icons/mark.svg"), "utf8").match(/ d="([^"]+)"/)[1];

// On the app icon the R sits at translate(196 176) scale(1.225) in a 1024 box; here it
// takes 80% of that around the middle, well inside the safe circle.
const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <defs>
    <linearGradient id="sheen" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#fff" stop-opacity="0.14"/>
      <stop offset="1" stop-color="#000" stop-opacity="0.06"/>
    </linearGradient>
  </defs>
  <rect width="1024" height="1024" fill="${RED}"/>
  <rect width="1024" height="1024" fill="url(#sheen)"/>
  <g transform="translate(102.4 102.4) scale(0.8)">
    <g transform="translate(196 176) scale(1.225)">
      <path fill="${INK}" fill-rule="evenodd" transform="translate(-14.4 452.8) scale(0.536)" d="${claw}"/>
    </g>
  </g>
</svg>`;

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 512, height: 512 } });
await page.setContent(
  `<style>html,body{margin:0}svg{display:block;width:512px;height:512px}</style>${svg}`,
);
await page.screenshot({ path: out });
await browser.close();
console.log(`wrote ${out}`);
