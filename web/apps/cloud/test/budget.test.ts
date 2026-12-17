// The whole Cloud's email budget (CL-1): sign-in links and invites stop below the day's cap,
// security notices still go, and running out is logged loudly. Plus the per-network limit
// on asking for sign-in links, and Gmail's dots (CL-12).
import { env } from "cloudflare:workers";
import { afterEach, describe, expect, it, vi } from "vitest";
import { signInEmail } from "../src/email.ts";
import { dailyEmailLimit, emailCap, send, spendEmail } from "../src/outbox.ts";
import { mailboxKey, netBucket } from "../src/util.ts";
import { Api, proof, signUp } from "./helpers/api.ts";
import { sent } from "./helpers/mailbox.ts";

const day = () => Math.floor(Date.now() / 1000 / 86400) * 86400;

/** Sets how many emails went out today. */
const usedToday = (n: number) =>
  env.DB.prepare(
    `INSERT INTO rate_limits (key, window, count) VALUES ('email-global:all', ?1, ?2)
     ON CONFLICT (key, window) DO UPDATE SET count = ?2`,
  )
    .bind(day(), n)
    .run();

afterEach(async () => {
  await env.DB.prepare("DELETE FROM rate_limits WHERE key = 'email-global:all'").run();
});

describe("the daily email budget", () => {
  it("is EMAIL_DAILY_LIMIT, 90 by default, with a fifth held for security notices", () => {
    expect(dailyEmailLimit({} as never)).toBe(90);
    expect(dailyEmailLimit({ EMAIL_DAILY_LIMIT: "nonsense" } as never)).toBe(90);
    expect(dailyEmailLimit({ EMAIL_DAILY_LIMIT: "0" } as never)).toBe(90);
    expect(dailyEmailLimit({ EMAIL_DAILY_LIMIT: "3000" } as never)).toBe(3000);
    expect(emailCap({} as never, "sign_in")).toBe(72);
    expect(emailCap({} as never, "invite")).toBe(72);
    expect(emailCap({} as never, "security_notice")).toBe(90);
    expect(emailCap({} as never, "account_deleted")).toBe(90);
    expect(emailCap({ EMAIL_DAILY_LIMIT: "1" } as never, "sign_in")).toBe(1);
  });

  it("holds back sign-in links once spent, logs it, and still sends security notices", async () => {
    // Ada signs up first, while there's budget.
    const ada = await signUp("Ada");
    const cap = emailCap(env, "sign_in");
    await usedToday(cap - 1);
    const errors = vi.spyOn(console, "error");
    const api = new Api();
    // The last one for today goes.
    expect((await api.post("/v1/auth/email/start", { email: "last@example.com" })).status).toBe(
      200,
    );
    const from = sent.length;
    const held = await new Api().post("/v1/auth/email/start", { email: "held@example.com" });
    expect(held.status).toBe(503);
    expect(held.body.error).toBe("email_unavailable");
    expect(sent.slice(from).some((m) => m.to === "held@example.com")).toBe(false);
    expect(errors.mock.calls.some((c) => String(c[0]).startsWith("email budget exhausted"))).toBe(
      true,
    );
    // An invite by email is held back too, but the invite itself stands.
    const org = (await ada.api.post("/v1/orgs", { name: "Team" })).body.id;
    const inv = await ada.api.post(`/v1/orgs/${org}/invites`, {
      role: "viewer",
      email: "friend@example.com",
    });
    expect(inv.status).toBe(200);
    expect(inv.body.emailed).toBe(false);
    // A change to how Ada signs in is still emailed, from the reserved share.
    const codes = await ada.api.post("/v1/auth/recovery-codes", await proof(ada));
    expect(codes.status).toBe(200);
    await vi.waitFor(() =>
      expect(sent.slice(from).some((m) => m.to === ada.email && m.type === "security_notice")).toBe(
        true,
      ),
    );
    errors.mockRestore();
  });

  it("holds back security notices too once the whole day is spent", async () => {
    await usedToday(dailyEmailLimit(env));
    expect(await spendEmail(env, "security_notice")).toBe(false);
    await usedToday(dailyEmailLimit(env) - 1);
    expect(await spendEmail(env, "security_notice")).toBe(true);
    expect(await spendEmail(env, "security_notice")).toBe(false);
  });

  it("can't be overshot by sends racing each other", async () => {
    const cap = emailCap(env, "sign_in");
    await usedToday(cap - 3);
    const got = await Promise.all(Array.from({ length: 8 }, () => spendEmail(env, "sign_in")));
    expect(got.filter(Boolean)).toHaveLength(3);
    const row = await env.DB.prepare(
      "SELECT count FROM rate_limits WHERE key = 'email-global:all' AND window = ?",
    )
      .bind(day())
      .first<{ count: number }>();
    expect(row?.count).toBe(cap);
  });
});

describe("sign-in links per network", () => {
  it("count an IPv6 /48 as one sender, however many /64s it uses", async () => {
    let last = 0;
    for (let i = 0; i < 31; i++) {
      const api = new Api();
      // A new /64 (and a new address) every time, all in 2001:db8:42::/48.
      api.ip = `2001:db8:42:${i.toString(16)}::${i + 1}`;
      last = (await api.post("/v1/auth/email/start", { email: `net${i}@example.com` })).status;
    }
    expect(last).toBe(429);
    const other = new Api();
    other.ip = "2001:db8:43::1";
    expect((await other.post("/v1/auth/email/start", { email: "o@example.com" })).status).toBe(200);
  });

  it("count an IPv4 /24 as one sender", async () => {
    let last = 0;
    for (let i = 0; i < 31; i++) {
      const api = new Api();
      api.ip = `192.0.2.${i + 1}`;
      last = (await api.post("/v1/auth/email/start", { email: `v4n${i}@example.com` })).status;
    }
    expect(last).toBe(429);
  });

  it("is IPv4 /24 and IPv6 /48", () => {
    expect(netBucket("198.51.100.7")).toBe("198.51.100.0/24");
    expect(netBucket("2001:db8:1:2::1")).toBe("2001:db8:1::/48");
    expect(netBucket("2001:0DB8:0001:ffff:1::")).toBe("2001:db8:1::/48");
    expect(netBucket("::1")).toBe("0:0:0::/48");
    expect(netBucket("unknown")).toBe("unknown");
  });
});

describe("Gmail's dots (CL-12)", () => {
  it("count as the one mailbox", async () => {
    expect(mailboxKey("a.d.a+x@gmail.com")).toBe("ada@gmail.com");
    expect(mailboxKey("ada@googlemail.com")).toBe("ada@gmail.com");
    // Elsewhere dots matter.
    expect(mailboxKey("a.da@example.com")).toBe("a.da@example.com");
    let last = 0;
    for (const email of [
      "dots@gmail.com",
      "d.ots@gmail.com",
      "do.ts@gmail.com",
      "dot.s@gmail.com",
      "d.o.ts@googlemail.com",
      "d.o.t.s@gmail.com",
    ])
      last = (await new Api().post("/v1/auth/email/start", { email })).status;
    expect(last).toBe(429);
  });
});

describe("sending through Resend", () => {
  it("gives up after a timeout, and logs a refusal as `resend: 429` for alerts", async () => {
    const calls: RequestInit[] = [];
    vi.stubGlobal("fetch", async (_url: string, init: RequestInit) => {
      calls.push(init);
      return new Response(JSON.stringify({ name: "daily_quota_exceeded", message: "x" }), {
        status: 429,
      });
    });
    const errors = vi.spyOn(console, "error").mockImplementation(() => {});
    try {
      const live = {
        ...env,
        EMAIL_DEV_LOG: undefined,
        RESEND_API_KEY: "re_test",
        EMAIL_FROM: "Raptr Cloud <n@cloud.raptr.dev>",
      };
      await expect(
        send(live, signInEmail({ to: "a@example.com", key: "k", url: "https://x/y" })),
      ).rejects.toMatchObject({ code: "email_unavailable" });
      expect(calls).toHaveLength(1);
      expect(calls[0]?.signal).toBeInstanceOf(AbortSignal);
      expect(errors.mock.calls.map((c) => String(c[0]))).toContain(
        "resend: 429 daily_quota_exceeded (sign_in)",
      );
    } finally {
      vi.unstubAllGlobals();
      errors.mockRestore();
    }
  });
});
