// Generates src/gen/protocol.ts from src/protocol.json (which the engine writes:
// RAPTR_WRITE_PROTOCOL=1 cargo test -p raptr-core protocol). `--check` fails if the
// committed file is out of date instead of writing it.
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { compile } from "json-schema-to-typescript";

const here = dirname(fileURLToPath(import.meta.url));
const source = join(here, "../src/protocol.json");
const target = join(here, "../src/gen/protocol.ts");
const protocol = JSON.parse(readFileSync(source, "utf8"));

const pascal = (name) =>
  name
    .split("_")
    .map((w) => w[0].toUpperCase() + w.slice(1))
    .join("");

const options = {
  bannerComment: "",
  additionalProperties: false,
  format: true,
  strictIndexSignatures: true,
};

const blocks = [];
const entries = [];
for (const [name, method] of Object.entries(protocol.methods)) {
  const type = pascal(name);
  const params = await compile(
    { ...method.params, title: `${type}Params` },
    `${type}Params`,
    options,
  );
  const result = await compile(
    { ...method.result, title: `${type}Result` },
    `${type}Result`,
    options,
  );
  const doc = `/** ${method.description.replaceAll("*/", "*\\/")} */\n`;
  blocks.push(doc + params.trim(), result.trim());
  entries.push(
    `  ${name}: { params: ${type}Params; result: ${type}Result; readOnly: ${method.readOnly}; destructive: ${method.destructive} };`,
  );
}
const event = await compile({ ...protocol.event, title: "Event" }, "Event", options);

const text = `// Generated from protocol.json by scripts/gen.mjs: don't edit by hand.
/* eslint-disable */

/** The protocol version this client speaks (\`hello\`'s \`protocol\`). */
export const PROTOCOL_VERSION = ${protocol.version};

${blocks.join("\n\n")}

/** Something that happened in the engine, pushed to subscribers. */
${event.trim()}

/** Every method: its parameters and result. */
export interface Methods {
${entries.join("\n")}
}

export type MethodName = keyof Methods;

export const METHOD_NAMES = ${JSON.stringify(Object.keys(protocol.methods))} as const satisfies readonly MethodName[];
`;

if (process.argv.includes("--check")) {
  const saved = readFileSync(target, "utf8");
  if (saved !== text) {
    console.error("src/gen/protocol.ts is out of date: run pnpm --filter @raptr/protocol gen");
    process.exit(1);
  }
} else {
  writeFileSync(target, text);
  console.log(`protocol.ts: ${entries.length} methods`);
}
