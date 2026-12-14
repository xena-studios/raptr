// Draws the social card (public/og.png, 1200×630) and the Apple touch icon
// (public/apple-touch-icon.png) from the brand marks and the site's own fonts,
// with no system fonts, so the result is the same on every machine.
//
//   pnpm --filter @raptr/site og
//
// Both PNGs are committed; re-run this when the marks, colours or line change.
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { inflateSync } from "node:zlib";
import { Resvg } from "@resvg/resvg-js";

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

const og = `<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}">
  <rect width="${W}" height="${H}" fill="${c.bg}"/>
  <rect y="${H - 8}" width="${W}" height="8" fill="${c.accent}"/>
  <g transform="translate(${pad} ${pad - 6}) scale(1.6)">
    <path transform="translate(0 -3)" fill-rule="evenodd" fill="${c.accent}" d="${parts.mark}"/>
    <path transform="translate(113.05 34.11) scale(0.03235)" fill="${c.text}" d="${parts.word}"/>
  </g>
  <text x="${W - pad}" y="${pad + 44}" text-anchor="end" ${mono} font-size="22" letter-spacing="0.9" fill="${c.ok}">[ RUNNING ]</text>
  <text x="${pad}" y="330" ${mono} font-size="22" letter-spacing="1.8" fill="${c["text-muted"]}"><tspan fill="${c.accent}">//</tspan> RAPTR.DEV</text>
  <text x="${pad}" y="412" ${sans} font-weight="700" font-size="76" letter-spacing="-1.1" fill="${c.text}">Your own game server,</text>
  <text x="${pad}" y="498" ${sans} font-weight="700" font-size="76" letter-spacing="-1.1" fill="${c.accent}">in a couple of clicks.</text>
  <text x="${pad}" y="${H - 64}" ${sans} font-size="26" fill="${c["text-muted"]}">Minecraft and ${count}+ games  ·  macOS, Windows, Linux  ·  Free and open source</text>
</svg>`;
writeFileSync(join(site, "public/og.png"), new Resvg(og, { font }).render().asPng());

// Apple touch icon: the claw R on the red tile, square (iOS rounds it).
const icon = readFileSync(join(site, "src/assets/brand/icon.svg"), "utf8").replace(/rx="96"/, 'rx="0"');
writeFileSync(
  join(site, "public/apple-touch-icon.png"),
  new Resvg(icon, { fitTo: { mode: "width", value: 180 } }).render().asPng(),
);

rmSync(fontDir, { recursive: true, force: true });
console.log("og: wrote public/og.png and public/apple-touch-icon.png");
