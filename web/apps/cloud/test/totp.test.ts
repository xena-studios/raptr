// The authenticator-code pieces on their own: RFC 6238's vectors, the ±1 step window, each
// code once, base32, recovery codes, and sealing secrets.
import { env } from "cloudflare:workers";
import { utf8 } from "@raptr/protocol/link";
import { describe, expect, it } from "vitest";
import { signInMethods } from "../src/accounts.ts";
import type { Env } from "../src/env.ts";
import {
  base32,
  fromBase32,
  hotp,
  matchTotp,
  newRecoveryCodes,
  normalizeRecoveryCode,
  openSecret,
  sameText,
  sealSecret,
  stepAt,
} from "../src/totp.ts";

// RFC 6238, appendix B: the SHA-1 seed, 8 digits.
const SEED = utf8("12345678901234567890");
const VECTORS: [number, string][] = [
  [59, "94287082"],
  [1111111109, "07081804"],
  [1111111111, "14050471"],
  [1234567890, "89005924"],
  [2000000000, "69279037"],
  [20000000000, "65353130"],
];

describe("TOTP", () => {
  it("matches RFC 6238's SHA-1 vectors (8 digits, and the 6 Raptr uses)", async () => {
    for (const [t, code] of VECTORS) {
      expect(await hotp(SEED, stepAt(t), 8)).toBe(code);
      expect(await hotp(SEED, stepAt(t))).toBe(code.slice(2));
    }
  });

  it("accepts one step either side, not two", async () => {
    const t = 1234567890;
    const s = stepAt(t);
    for (const d of [-1, 0, 1])
      expect(await matchTotp(SEED, await hotp(SEED, s + d), t)).toBe(s + d);
    for (const d of [-2, 2]) expect(await matchTotp(SEED, await hotp(SEED, s + d), t)).toBeNull();
    expect(await matchTotp(SEED, "000000", t)).toBeNull();
  });

  it("never accepts a step at or before the last one used", async () => {
    const t = 1234567890;
    const s = stepAt(t);
    const code = await hotp(SEED, s);
    expect(await matchTotp(SEED, code, t, s - 1)).toBe(s);
    expect(await matchTotp(SEED, code, t, s)).toBeNull();
    expect(await matchTotp(SEED, await hotp(SEED, s - 1), t, s)).toBeNull();
    expect(await matchTotp(SEED, await hotp(SEED, s + 1), t, s)).toBe(s + 1);
  });

  it("base32 round-trips, as authenticator apps write it", () => {
    expect(base32(utf8("12345678901234567890"))).toBe("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
    expect(fromBase32("gezd gnbv gy3t qojq gezd gnbv gy3t qojq")).toEqual(SEED);
    expect(base32(new Uint8Array([0xff]))).toBe("74");
  });

  it("compares codes without short-cuts", () => {
    expect(sameText("123456", "123456")).toBe(true);
    expect(sameText("123456", "123457")).toBe(false);
    expect(sameText("12345", "123456")).toBe(false);
  });
});

describe("recovery codes", () => {
  it("are ten distinct xxxx-xxxx-xxxx codes, typed in any case or spacing", () => {
    const codes = newRecoveryCodes();
    expect(codes).toHaveLength(10);
    expect(new Set(codes).size).toBe(10);
    for (const c of codes) expect(c).toMatch(/^[a-z2-9]{4}-[a-z2-9]{4}-[a-z2-9]{4}$/);
    const c = codes[0] as string;
    expect(normalizeRecoveryCode(` ${c.toUpperCase().replace(/-/g, " ")} `)).toBe(c);
    expect(normalizeRecoveryCode("abcd-efgh")).toBeNull();
    expect(normalizeRecoveryCode("abcd-efgh-ijk0")).toBeNull();
  });
});

describe("sealed secrets", () => {
  it("open only for the same account", async () => {
    const sealed = await sealSecret(env, "usr_a", SEED);
    expect(sealed).not.toContain(base32(SEED));
    expect(await openSecret(env, "usr_a", sealed)).toEqual(SEED);
    await expect(openSecret(env, "usr_b", sealed)).rejects.toThrow();
  });
});

describe("sign-in methods", () => {
  it("are email and passkeys with no provider set up; email needs a sender in production", () => {
    const bare = {
      ...env,
      CLOUD_URL: "https://api.example.com",
      EMAIL_DEV_LOG: undefined,
      RESEND_API_KEY: undefined,
      GITHUB_CLIENT_ID: undefined,
      GOOGLE_CLIENT_SECRET: undefined,
      DISCORD_CLIENT_ID: "",
    } as Env;
    expect(signInMethods(bare)).toEqual({
      passkey: true,
      github: false,
      google: false,
      discord: false,
      email: false,
    });
    // `wrangler dev` (a loopback Cloud URL) logs emails instead.
    expect(signInMethods({ ...bare, CLOUD_URL: "http://localhost:8787" }).email).toBe(true);
    expect(signInMethods({ ...bare, RESEND_API_KEY: "re_x", EMAIL_FROM: "a@b.c" }).email).toBe(
      true,
    );
  });
});
