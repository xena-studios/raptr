// Writes THIRD-PARTY-NOTICES.txt: the licences of the Rust crates (from cargo-about) and
// the npm packages (from `pnpm licenses list --json`) that ship inside Raptr.
// usage: node third-party-notices.mjs <cargo-about output> <pnpm licenses json> <out file>
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [rustFile, npmFile, out] = process.argv.slice(2);
if (!rustFile || !npmFile || !out) {
  throw new Error("usage: third-party-notices.mjs <cargo-about output> <pnpm json> <out>");
}

const rule = "=".repeat(80);
const thin = "-".repeat(80);

/** The package's own licence file(s), which carry its copyright lines. */
function licenceText(dir) {
  let names = [];
  try {
    names = readdirSync(dir).filter((f) => /^(licen[cs]e|copying|notice)/i.test(f));
  } catch {
    return "";
  }
  return names
    .sort()
    .map((f) => readFileSync(join(dir, f), "utf8").trim())
    .join("\n\n");
}

const npm = JSON.parse(readFileSync(npmFile, "utf8"));
const packages = Object.values(npm)
  .flat()
  .filter((p) => !p.name.startsWith("@raptr/"))
  .sort((a, b) => a.name.localeCompare(b.name));

let text = `Third-party notices for Raptr

Raptr is AGPL-3.0 (see LICENSE). It includes the open-source software below, each under
its own licence.

${rule}
PART 1: JavaScript packages (the app's window)
${rule}
`;
for (const p of packages) {
  const body = p.paths.map(licenceText).find((t) => t) ?? "";
  text += `\n${thin}\n${p.name} ${p.versions.join(", ")}: ${p.license}${p.homepage ? `\n${p.homepage}` : ""}\n${thin}\n`;
  text += body ? `${body}\n` : `Licensed under ${p.license}; the package has no licence file.\n`;
}
text += `\n${rule}\nPART 2: Rust crates (the engine and the raptr command)\n${rule}\n`;
text += readFileSync(rustFile, "utf8");

writeFileSync(out, text);
console.log(`${out}: ${packages.length} npm packages and the Rust crates' licences`);
