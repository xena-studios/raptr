// Draws the social card (public/og.png, 1200×630), the Apple touch icon
// (public/apple-touch-icon.png), favicon.ico (for browsers and tools that ask for it
// whatever the page says) and the images Raptr Cloud's emails load
// (public/email/: the RAPTR | CLOUD lockup and the XENA mark) from the brand
// marks and the site's own fonts, with no system fonts, so the result is the
// same on every machine.
//
//   pnpm --filter @raptr/site og
//
// The PNGs are committed; re-run this when the marks, colours or a campaign's
// headline (src/data/messaging.ts) change. Each campaign gets its own card:
// public/og.png for the home page, public/og-<id>.png for the others.
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { inflateSync } from "node:zlib";
import { Resvg } from "@resvg/resvg-js";
import { CAMPAIGNS, HOME } from "../src/data/messaging.ts";

const site = join(dirname(fileURLToPath(import.meta.url)), "..");
const require = createRequire(import.meta.url);
const tokens = JSON.parse(readFileSync(require.resolve("@raptr/tokens/tokens.json"), "utf8"));
const c = tokens.color.console;
const parts = JSON.parse(readFileSync(join(site, "src/assets/brand/parts.json"), "utf8"));
const library = JSON.parse(readFileSync(join(site, "src/data/library.json"), "utf8"));

// resvg reads TrueType/OpenType, and @fontsource ships WOFF: unwrap WOFF 1.0
// (zlib-compressed sfnt tables) back into a plain font file.
function woffToSfnt(woff) {
  const numTables = woff.readUInt16BE(12);
  const tables = [];
  for (let i = 0; i < numTables; i++) {
    const at = 44 + i * 20;
    const offset = woff.readUInt32BE(at + 4);
    const compLength = woff.readUInt32BE(at + 8);
    const origLength = woff.readUInt32BE(at + 12);
    const raw = woff.subarray(offset, offset + compLength);
    tables.push({
      tag: woff.subarray(at, at + 4),
      checksum: woff.readUInt32BE(at + 16),
      data: compLength < origLength ? inflateSync(raw) : raw,
    });
  }
  const pow = 2 ** Math.floor(Math.log2(numTables));
  const header = Buffer.alloc(12 + numTables * 16);
  woff.copy(header, 0, 4, 8); // flavor
  header.writeUInt16BE(numTables, 4);
  header.writeUInt16BE(pow * 16, 6);
  header.writeUInt16BE(Math.log2(pow), 8);
  header.writeUInt16BE(numTables * 16 - pow * 16, 10);
  const chunks = [header];
  let offset = header.length;
  tables.forEach((t, i) => {
    const at = 12 + i * 16;
    t.tag.copy(header, at);
    header.writeUInt32BE(t.checksum, at + 4);
    header.writeUInt32BE(offset, at + 8);
    header.writeUInt32BE(t.data.length, at + 12);
    const padded = Buffer.alloc(Math.ceil(t.data.length / 4) * 4);
    t.data.copy(padded);
    chunks.push(padded);
    offset += padded.length;
  });
  return Buffer.concat(chunks);
}

const fontDir = mkdtempSync(join(tmpdir(), "raptr-og-"));
const fontFiles = [
  ["hanken-grotesk", "hanken-grotesk-latin-400-normal.woff"],
  ["hanken-grotesk", "hanken-grotesk-latin-700-normal.woff"],
  ["jetbrains-mono", "jetbrains-mono-latin-500-normal.woff"],
].map(([pkg, file]) => {
  const path = join(fontDir, file.replace(".woff", ".ttf"));
  writeFileSync(path, woffToSfnt(readFileSync(require.resolve(`@fontsource/${pkg}/files/${file}`))));
  return path;
});
const font = { loadSystemFonts: false, fontFiles, defaultFontFamily: "Hanken Grotesk" };

const W = 1200;
const H = 630;
const pad = 80;
const count = Math.floor(library.count / 50) * 50;
const sans = `font-family="Hanken Grotesk"`;
// The 500 file names its family "JetBrains Mono Medium".
const mono = `font-family="JetBrains Mono Medium"`;

const esc = (t) => t.replaceAll("&", "&amp;").replaceAll("<", "&lt;");
const card = (headline) => `<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}">
  <rect width="${W}" height="${H}" fill="${c.bg}"/>
  <rect y="${H - 8}" width="${W}" height="8" fill="${c.accent}"/>
  <g transform="translate(${pad} ${pad - 6}) scale(1.6)">
    <path transform="translate(0 -3)" fill-rule="evenodd" fill="${c.accent}" d="${parts.mark}"/>
    <path transform="translate(113.05 34.11) scale(0.03235)" fill="${c.text}" d="${parts.word}"/>
  </g>
  <text x="${W - pad}" y="${pad + 44}" text-anchor="end" ${mono} font-size="22" letter-spacing="0.9" fill="${c.ok}">[ RUNNING ]</text>
  <text x="${pad}" y="330" ${mono} font-size="22" letter-spacing="1.8" fill="${c["text-muted"]}"><tspan fill="${c.accent}">//</tspan> RAPTR.DEV</text>
  <text x="${pad}" y="412" ${sans} font-weight="700" font-size="76" letter-spacing="-1.1" fill="${c.text}">${esc(headline[0])}</text>
  <text x="${pad}" y="498" ${sans} font-weight="700" font-size="76" letter-spacing="-1.1" fill="${c.accent}">${esc(headline[1])}</text>
  <text x="${pad}" y="${H - 64}" ${sans} font-size="26" fill="${c["text-muted"]}">${count}+ games and apps  ·  macOS, Windows, Linux  ·  Free and open source</text>
</svg>`;
for (const campaign of CAMPAIGNS) {
  const file = campaign === HOME ? "og.png" : `og-${campaign.id}.png`;
  writeFileSync(join(site, "public", file), new Resvg(card(campaign.headline), { font }).render().asPng());
}

// Apple touch icon: the claw R on the red tile, square (iOS rounds it).
const icon = readFileSync(join(site, "src/assets/brand/icon.svg"), "utf8").replace(/rx="96"/, 'rx="0"');
writeFileSync(
  join(site, "public/apple-touch-icon.png"),
  new Resvg(icon, { fitTo: { mode: "width", value: 180 } }).render().asPng(),
);

// favicon.ico: the tile, rounded as in favicon.svg, at 16, 32 and 48 px, each a PNG inside the ICO (fine for every
// browser since Windows Vista).
const icoSizes = [16, 32, 48];
const tile = readFileSync(join(site, "src/assets/brand/icon.svg"), "utf8");
const icoImages = icoSizes.map((size) => new Resvg(tile, { fitTo: { mode: "width", value: size } }).render().asPng());
const icoHeader = Buffer.alloc(6 + 16 * icoSizes.length);
icoHeader.writeUInt16LE(0, 0);
icoHeader.writeUInt16LE(1, 2);
icoHeader.writeUInt16LE(icoSizes.length, 4);
let icoOffset = icoHeader.length;
icoSizes.forEach((size, i) => {
  const at = 6 + 16 * i;
  icoHeader.writeUInt8(size, at);
  icoHeader.writeUInt8(size, at + 1);
  icoHeader.writeUInt16LE(1, at + 4);
  icoHeader.writeUInt16LE(32, at + 6);
  icoHeader.writeUInt32LE(icoImages[i].length, at + 8);
  icoHeader.writeUInt32LE(icoOffset, at + 12);
  icoOffset += icoImages[i].length;
});
writeFileSync(join(site, "public/favicon.ico"), Buffer.concat([icoHeader, ...icoImages]));

// The emails' images (web/apps/cloud/src/email.ts), at 2x: SVG doesn't show in Gmail or
// Outlook. The lockup is the app's "RAPTR | CLOUD" (Wordmark with a label), 32px tall,
// in each theme. The Daylight one has a hairline halo in the page colour: invisible on
// the page, it keeps the dark letters readable where a client forces its own dark mode
// (the Gmail apps, Outlook on Windows) and shows this image on a dark page.
const day = tokens.color.daylight;
const markSvg = (t, halo) => {
  const h = 32;
  const s = h / 46;
  const stroke = halo
    ? `stroke="${halo}" stroke-width="2.5" stroke-linejoin="round" paint-order="stroke"`
    : "";
  const ruleX = 257 * s + 12;
  const body = `<g transform="scale(${s})">
    <path transform="translate(0 -3)" fill-rule="evenodd" fill="${t.accent}" d="${parts.mark}"/>
    <path transform="translate(113.05 34.11) scale(0.03235)" fill="${t.text}" ${halo ? `stroke="${halo}" stroke-width="${2.5 / s / 0.03235}" stroke-linejoin="round" paint-order="stroke"` : ""} d="${parts.word}"/>
  </g>
  <rect x="${ruleX}" y="7" width="1" height="18" fill="${t.rule}"/>
  <text x="${ruleX + 13}" y="20.4" ${mono} font-size="12" letter-spacing="0.96" fill="${t["text-muted"]}" ${stroke}>CLOUD</text>`;
  // Measure, then draw it tight with room for the halo, at whole pixels.
  // (Without the halo, so both themes' images are the same size.)
  const bare = body.replace(/ stroke="[^"]*"| stroke-[a-z]+="[^"]*"| paint-order="stroke"/g, "");
  const probe = new Resvg(`<svg xmlns="http://www.w3.org/2000/svg" width="400" height="${h}">${bare}</svg>`, { font });
  const box = probe.getBBox();
  const pad = 2;
  const w = Math.ceil(box.x + box.width + pad);
  return {
    w,
    h: h + 2 * pad,
    svg: `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h + 2 * pad}" viewBox="0 ${-pad} ${w} ${h + 2 * pad}">${body}</svg>`,
  };
};
const emailDir = join(site, "public/email");
const sizes = {};
for (const [name, t, halo] of [
  ["raptr-cloud-light", day, day.bg],
  ["raptr-cloud-dark", c, null],
]) {
  const m = markSvg(t, halo);
  sizes[name] = `${m.w}x${m.h}`;
  writeFileSync(
    join(emailDir, `${name}.png`),
    new Resvg(m.svg, { font, fitTo: { mode: "zoom", value: 2 } }).render().asPng(),
  );
}
// The XENA mark from the footer row every Xena site ends with (src/components/XenaMark.astro),
// 12px tall, in one grey that reads on both themes' pages, forced dark modes included.
const xena = readFileSync(join(site, "src/components/XenaMark.astro"), "utf8").match(/ d="([^"]+)"/)[1];
const xw = Math.round((606.73 / 100) * 12);
writeFileSync(
  join(emailDir, "xena-mark.png"),
  new Resvg(
    `<svg xmlns="http://www.w3.org/2000/svg" width="${xw}" height="12" viewBox="50 50 606.73 100" preserveAspectRatio="none"><path fill="${day["terminal-dim"]}" d="${xena}"/></svg>`,
    { fitTo: { mode: "zoom", value: 2 } },
  )
    .render()
    .asPng(),
);
sizes["xena-mark"] = `${xw}x12`;

rmSync(fontDir, { recursive: true, force: true });
console.log("og: wrote public/og.png, public/apple-touch-icon.png, public/favicon.ico and public/email/*.png", sizes);
