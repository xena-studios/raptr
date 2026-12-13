// Writes test/vectors/e2e.json from the reference implementation. Usage:
//   pnpm --filter @raptr/cloud vectors
import { writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { generateVectors } from "../test/vectors/generate.ts";

const out = join(dirname(fileURLToPath(import.meta.url)), "..", "test", "vectors", "e2e.json");
writeFileSync(out, `${JSON.stringify(await generateVectors(), null, 2)}\n`);
console.log(`wrote ${out}`);
