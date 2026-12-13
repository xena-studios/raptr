/** The Cloud signing key's seed in tests (bytes 1..32); never used outside tests. */
export const TEST_SIGNING_SEED = Uint8Array.from({ length: 32 }, (_, i) => i + 1);
