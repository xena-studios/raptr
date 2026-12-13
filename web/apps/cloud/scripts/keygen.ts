// Prints a new LINK_SIGNING_KEY (an Ed25519 PKCS#8 PEM) and its public key. Usage:
//   pnpm --filter @raptr/cloud keygen | pnpm --filter @raptr/cloud exec wrangler secret put LINK_SIGNING_KEY
// Keep the key secret and backed up: every linked engine pins its public key, so a new key
// means re-linking every machine.
import { pemFromPkcs8, pkcs8FromSeed } from "../src/link/ed25519.ts";

const seed = crypto.getRandomValues(new Uint8Array(32));
process.stdout.write(pemFromPkcs8(pkcs8FromSeed(seed)));
const key = await crypto.subtle.importKey("pkcs8", pkcs8FromSeed(seed), { name: "Ed25519" }, true, [
  "sign",
]);
const jwk = (await crypto.subtle.exportKey("jwk", key)) as JsonWebKey;
process.stderr.write(`public key (x): ${jwk.x}\n`);
