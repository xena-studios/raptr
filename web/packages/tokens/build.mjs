// Turns tokens.json into CSS: css/tokens.css (the variables, dark "Console" by
// default and light "Daylight" when the system or a data-theme asks for it) and
// css/tailwind.css (a Tailwind v4 @theme that points at those variables).
// `--check` fails if the committed CSS is out of date or a colour pair is too
// low in contrast. No dependencies: run it with plain Node.
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const tokens = JSON.parse(readFileSync(join(here, "tokens.json"), "utf8"));
const check = process.argv.includes("--check");

const entries = (obj) => Object.entries(obj).filter(([k]) => !k.startsWith("$"));
const header = "/* Generated from tokens.json by build.mjs: don't edit by hand. */\n";

const colourVars = (theme) =>
  entries(tokens.color[theme])
    .map(([name, hex]) => `  --raptr-${name}: ${hex};`)
    .join("\n");

const shared = [
  ...entries(tokens.font).map(([k, v]) => `  --raptr-font-${k}: ${v};`),
  ...entries(tokens.radius).map(([k, v]) => `  --raptr-radius-${k}: ${v};`),
  ...entries(tokens.space).map(([k, v]) => `  --raptr-space-${k}: ${v};`),
].join("\n");

const tokensCss = `${header}
:root {
${shared}
}

/* The Console (dark) is the default. */
:root {
  color-scheme: dark;
${colourVars("console")}
}

/* Daylight when the system is light, unless a page pinned dark... */
@media (prefers-color-scheme: light) {
  :root:not([data-theme="dark"]) {
    color-scheme: light;
${colourVars("daylight").replaceAll("\n  ", "\n    ").replace(/^ {2}/, "    ")}
  }
}

/* ...and whenever a page pins light (Starlight's theme picker sets data-theme). */
:root[data-theme="light"] {
  color-scheme: light;
${colourVars("daylight")}
}
`;

const tailwindCss = `${header}
@theme inline {
  --color-*: initial;
  --color-transparent: transparent;
  --color-current: currentColor;
${entries(tokens.color.console)
  .map(([name]) => `  --color-${name}: var(--raptr-${name});`)
  .join("\n")}

  --font-sans: var(--raptr-font-sans);
  --font-mono: var(--raptr-font-mono);

${entries(tokens.radius)
  .map(([k]) => `  --radius-${k}: var(--raptr-radius-${k});`)
  .join("\n")}
}
`;

// WCAG 2 relative luminance and contrast ratio.
const luminance = (hex) => {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const ratio = (a, b) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};

let failed = false;
for (const theme of ["console", "daylight"]) {
  const colours = tokens.color[theme];
  for (const [fg, bg, min] of tokens.contrast.pairs) {
    const r = ratio(colours[fg], colours[bg]);
    if (r < min) {
      console.error(`${theme}: ${fg} on ${bg} is ${r.toFixed(2)}:1, needs ${min}:1`);
      failed = true;
    }
  }
}

const outputs = { "css/tokens.css": tokensCss, "css/tailwind.css": tailwindCss };
for (const [file, text] of Object.entries(outputs)) {
  const path = join(here, file);
  if (check) {
    let current = "";
    try {
      current = readFileSync(path, "utf8");
    } catch {}
    if (current !== text) {
      console.error(`${file} is out of date: run \`pnpm --filter @raptr/tokens build\``);
      failed = true;
    }
  } else {
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, text);
  }
}
if (failed) process.exit(1);
console.log(check ? "tokens: up to date, contrast ok" : "tokens: wrote css/tokens.css and css/tailwind.css");
