#!/usr/bin/env node
// The two-week rule (CONTRIBUTING.md): every dependency version a change adds to a
// lockfile must have been published at least 14 days ago. Compares the lockfiles at
// <base> with the working tree and looks up each added or bumped version on crates.io
// or npm. Fails when one is too new.
//
//   node scripts/check-lock-age.mjs <base commit>
//
// LOCK_AGE_OVERRIDE=1 (CI sets it from the `security-fix` label) reports the new
// versions without failing, for a security fix that can't wait. LOCK_AGE_DAYS changes
// the 14 days.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";

const base = process.argv[2];
if (!base) {
  console.error("usage: node scripts/check-lock-age.mjs <base commit>");
  process.exit(2);
}
const days = Number(process.env.LOCK_AGE_DAYS ?? 14);
const override = process.env.LOCK_AGE_OVERRIDE === "1";
const now = Date.now();
const ua = "raptr-lock-age-check (+https://raptr.dev)";

// Paths are the repository's, wherever this runs from.
process.chdir(execFileSync("git", ["rev-parse", "--show-toplevel"], { encoding: "utf8" }).trim());

const CARGO_LOCKS = ["Cargo.lock", "fuzz/Cargo.lock"];
const PNPM_LOCKS = ["web/pnpm-lock.yaml"];

function atBase(path) {
  try {
    return execFileSync("git", ["show", `${base}:${path}`], {
      encoding: "utf8",
      maxBuffer: 1 << 28,
      stdio: ["ignore", "pipe", "ignore"],
    });
  } catch {
    return ""; // the file is new
  }
}
const nowText = (path) => (existsSync(path) ? readFileSync(path, "utf8") : "");

/** crates.io packages in a Cargo.lock, as "name@version". */
function cargoEntries(text) {
  const out = new Set();
  for (const block of text.split("[[package]]").slice(1)) {
    const name = block.match(/^name = "([^"]+)"/m)?.[1];
    const version = block.match(/^version = "([^"]+)"/m)?.[1];
    const source = block.match(/^source = "([^"]+)"/m)?.[1] ?? "";
    if (
      name &&
      version &&
      source.startsWith("registry+https://github.com/rust-lang/crates.io-index")
    ) {
      out.add(`${name}@${version}`);
    }
  }
  return out;
}

/** Registry packages in a pnpm-lock.yaml's `packages:` section, as "name@version". */
function pnpmEntries(text) {
  const out = new Set();
  let inPackages = false;
  for (const line of text.split("\n")) {
    if (/^\S/.test(line)) inPackages = line.startsWith("packages:");
    if (!inPackages) continue;
    const m = line.match(/^ {2}(['"]?)((?:@[^/@\s]+\/)?[^@\s'"]+)@([^'"\s]+)\1:\s*$/);
    // Registry versions only: not link:, file:, git or tarball URLs.
    if (m && /^\d+\.\d+\.\d+([-+][0-9A-Za-z.+-]*)?$/.test(m[3])) out.add(`${m[2]}@${m[3]}`);
  }
  return out;
}

/** Versions in any of the lockfiles now that none of them had at <base>. */
function added(paths, parse) {
  const before = new Set(paths.flatMap((path) => [...parse(atBase(path))]));
  const after = new Set(paths.flatMap((path) => [...parse(nowText(path))]));
  return [...after].filter((entry) => !before.has(entry)).sort();
}

const split = (entry) => {
  const at = entry.lastIndexOf("@");
  return [entry.slice(0, at), entry.slice(at + 1)];
};

async function get(url) {
  for (let attempt = 1; ; attempt++) {
    const res = await fetch(url, { headers: { "user-agent": ua, accept: "application/json" } });
    if (res.ok) return res.json();
    if (attempt >= 3 || (res.status < 500 && res.status !== 429)) {
      throw new Error(`${url}: ${res.status} ${res.statusText}`);
    }
    await new Promise((r) => setTimeout(r, attempt * 2000));
  }
}

async function crateDate(entry) {
  const [name, version] = split(entry);
  const json = await get(
    `https://crates.io/api/v1/crates/${encodeURIComponent(name)}/${encodeURIComponent(version)}`,
  );
  return json.version.created_at;
}

const npmDocs = new Map();
async function npmDate(entry) {
  const [name, version] = split(entry);
  if (!npmDocs.has(name))
    npmDocs.set(name, get(`https://registry.npmjs.org/${name.replace("/", "%2f")}`));
  const time = (await npmDocs.get(name)).time?.[version];
  if (!time) throw new Error(`npm has no publish time for ${entry}`);
  return time;
}

/** Runs `fn` over `items`, a few at a time (crates.io asks for one request a second per
 * crawler; a lockfile change is a handful of versions). */
async function each(items, limit, fn) {
  const results = new Array(items.length);
  let next = 0;
  await Promise.all(
    Array.from({ length: Math.min(limit, items.length) }, async () => {
      while (next < items.length) {
        const i = next++;
        results[i] = await fn(items[i]);
      }
    }),
  );
  return results;
}

const checks = [
  ...added(CARGO_LOCKS, cargoEntries).map((entry) => ({
    entry,
    where: "crates.io",
    date: crateDate,
  })),
  ...added(PNPM_LOCKS, pnpmEntries).map((entry) => ({ entry, where: "npm", date: npmDate })),
];
if (checks.length === 0) {
  console.log("lock age: no dependency versions added or bumped");
  process.exit(0);
}

const tooNew = [];
const failed = [];
await each(checks, 4, async ({ entry, where, date }) => {
  try {
    const published = new Date(await date(entry));
    const age = (now - published.getTime()) / 86_400_000;
    const line = `${entry} (${where}), published ${published.toISOString().slice(0, 10)}, ${age.toFixed(1)} days ago`;
    if (age < days) tooNew.push(line);
    else console.log(`ok   ${line}`);
  } catch (e) {
    failed.push(`${entry} (${where}): ${e instanceof Error ? e.message : e}`);
  }
});

for (const line of failed) console.log(`::error::Couldn't check ${line}`);
for (const line of tooNew) {
  console.log(`${override ? "::warning::" : "::error::"}Under ${days} days old: ${line}`);
}
if (tooNew.length && override) console.log("The security-fix label allows these.");
if (tooNew.length && !override) {
  console.log(
    `\n${tooNew.length} version(s) are under ${days} days old. Hold the previous release until they are ` +
      "(pnpm overrides or `cargo update -p <crate> --precise <version>`), or, for a security fix, " +
      "add the security-fix label.",
  );
}
process.exit(failed.length || (tooNew.length && !override) ? 1 : 0);
