// The web app's build (`build:web`, dist-web) ships without the made-up engine and Cloud:
// they're for dev mode, the desktop app's `?fake` and the e2e build (`--mode e2e`), which
// keep them. Fails if a fake chunk, or text only the fakes have, is in dist-web.
//
//   node scripts/check-web-build.mjs [dist]
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const app = fileURLToPath(new URL("..", import.meta.url));
const dist = process.argv[2] ?? join(app, "dist-web");
const fakes = fileURLToPath(new URL("../../../packages/protocol/src/fake/", import.meta.url));

// Text from the fake engine (its sample backup) and the fake Cloud (a sample machine id):
// strings survive minifying, names don't.
const markers = [
  ["index.ts", "Before the dragon fight"],
  ["cloud.ts", "mch_fakefriendsbox"],
];

const problems = [];
// A marker the fakes no longer have would check nothing.
for (const [file, text] of markers)
  if (!readFileSync(join(fakes, file), "utf8").includes(text))
    problems.push(
      `packages/protocol/src/fake/${file} no longer has "${text}": pick another marker`,
    );

const files = readdirSync(dist, { recursive: true, withFileTypes: true })
  .filter((e) => e.isFile())
  .map((e) => join(e.parentPath, e.name));
if (!files.some((f) => f.endsWith(".js"))) problems.push(`${dist} has no scripts: build it first`);
for (const file of files) {
  const name = relative(dist, file);
  if (/(^|\/)fake[-.]/i.test(name)) problems.push(`${name}: a fake chunk`);
  if (!/\.(js|html|css|json|webmanifest)$/.test(file)) continue;
  const text = readFileSync(file, "utf8");
  for (const [, marker] of markers)
    if (text.includes(marker)) problems.push(`${name}: has "${marker}" from the fakes`);
}

if (problems.length) {
  console.error(
    `The web app's build has the fake engine or Cloud in it:\n  ${problems.join("\n  ")}`,
  );
  process.exit(1);
}
console.log(`${relative(app, dist)}: no fake engine or Cloud (${files.length} files)`);
