// Writes THIRD-PARTY-NOTICES.txt: the licences of the Rust crates (from cargo-about), the
// npm packages (from `pnpm licenses list --json`) that ship inside Raptr, and the server
// library's (eggs/NOTICE: the Pterodactyl and Pelican eggs, MIT).
// usage: node third-party-notices.mjs <cargo-about output> <pnpm licenses json> <out file>
//
// The pnpm list given is the app's (`--filter @raptr/app`). The app's own workspace
// packages (@raptr/tokens and its fonts, …) are listed here too, by running pnpm for each.
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const [rustFile, npmFile, out] = process.argv.slice(2);
if (!rustFile || !npmFile || !out) {
  throw new Error("usage: third-party-notices.mjs <cargo-about output> <pnpm json> <out>");
}

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const web = join(repo, "web");
const rule = "=".repeat(80);
const thin = "-".repeat(80);

/** The package's own licence file(s), which carry its copyright lines. */
function licenceText(dir) {
  let names = [];
  try {
    // ThirdPartyNotices.txt: what a package bundles from others (Monaco's, for one).
    names = readdirSync(dir).filter((f) =>
      /^(licen[cs]e|copying|notice|thirdpartynotices)/i.test(f),
    );
  } catch {
    return "";
  }
  return names
    .sort()
    .map((f) => readFileSync(join(dir, f), "utf8").trim())
    .join("\n\n");
}

/** The @raptr/* workspace packages the app's build pulls in, directly or through another. */
function workspaceDeps(dir, seen = new Set()) {
  const pkg = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
  for (const [name, spec] of Object.entries(pkg.dependencies ?? {})) {
    if (!spec.startsWith("workspace:") || seen.has(name)) continue;
    const found = ["apps", "packages"]
      .flatMap((group) => readdirSync(join(web, group)).map((d) => join(web, group, d)))
      .find(
        (d) =>
          existsSync(join(d, "package.json")) &&
          JSON.parse(readFileSync(join(d, "package.json"), "utf8")).name === name,
      );
    if (!found) throw new Error(`workspace package ${name} not found under web/`);
    seen.add(name);
    workspaceDeps(found, seen);
  }
  return seen;
}

const lists = [JSON.parse(readFileSync(npmFile, "utf8"))];
for (const name of workspaceDeps(join(web, "apps/app"))) {
  const json = execFileSync("pnpm", ["--filter", name, "licenses", "list", "--prod", "--json"], {
    cwd: web,
    encoding: "utf8",
    maxBuffer: 1 << 26,
  });
  // pnpm prints nothing (or "No licenses in packages found") for a package without dependencies.
  if (json.trim().startsWith("{")) lists.push(JSON.parse(json));
}
const byName = new Map();
for (const p of lists.flatMap((list) => Object.values(list).flat())) {
  if (p.name.startsWith("@raptr/")) continue;
  const known = byName.get(p.name);
  if (known) {
    known.versions = [...new Set([...known.versions, ...p.versions])];
    known.paths = [...new Set([...known.paths, ...p.paths])];
  } else {
    byName.set(p.name, { ...p });
  }
}
const packages = [...byName.values()].sort((a, b) => a.name.localeCompare(b.name));

const eggsNotice = join(repo, "eggs/NOTICE");
if (!existsSync(eggsNotice))
  throw new Error("eggs/NOTICE is missing: the server library's notices must ship");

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
text += `\n${rule}\nPART 3: The server library (eggs/)\n${rule}\n\n`;
text += `${readFileSync(eggsNotice, "utf8").trim()}\n`;

writeFileSync(out, text);
console.log(`${out}: ${packages.length} npm packages, the Rust crates' licences and eggs/NOTICE`);
