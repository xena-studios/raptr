import { describe, expect, it } from "vitest";
import worker, { type Count, type Env, FILES, campaignOf, fromOf, isBot } from "../src/worker";

/** A fake Env: assets answer with a page (or 404), and counts are kept to look at. */
function env(pages: Record<string, string> = { "/": "home", "/c/t3/": "t3 home", "/download/": "download" }) {
  const points: { indexes?: string[]; blobs?: string[]; doubles?: number[] }[] = [];
  const served: string[] = [];
  const e: Env = {
    ASSETS: {
      async fetch(request: Request) {
        const path = new URL(request.url).pathname;
        served.push(path);
        const body = pages[path];
        return body === undefined
          ? new Response("not found", { status: 404, headers: { "content-type": "text/html" } })
          : new Response(body, { headers: { "content-type": "text/html; charset=utf-8" } });
      },
    },
    COUNTS: { writeDataPoint: (p) => points.push(p) },
  };
  return { e, points, served };
}

const get = (path: string, headers: Record<string, string> = {}) =>
  new Request(`https://raptr.dev${path}`, { headers: { "user-agent": "Mozilla/5.0 Firefox/140.0", ...headers } });

const blobs = (c: Count) => [c.kind, c.what, c.campaign, c.from, c.country];

describe("campaigns", () => {
  it("serves a campaign's copy of the home page at the same address", async () => {
    const { e, served } = env();
    const res = await worker.fetch(get("/?c=t3"), e);
    expect(await res.text()).toBe("t3 home");
    expect(served).toEqual(["/c/t3/"]);
  });

  it("ignores unknown or odd campaigns", async () => {
    for (const c of ["nope", "T3", "../etc", "a".repeat(40), ""]) {
      const { e, served } = env();
      const res = await worker.fetch(get(`/?c=${encodeURIComponent(c)}`), e);
      expect(await res.text()).toBe("home");
      expect(served).toEqual(["/"]);
    }
    expect(campaignOf(new URL("https://raptr.dev/?c=t3"))).toBe("t3");
    expect(campaignOf(new URL("https://raptr.dev/?c=home"))).toBe("");
  });
});

describe("downloads", () => {
  it("counts a download and sends it to the newest release's file", async () => {
    const { e, points } = env();
    const res = await worker.fetch(get("/get/raptr-macos-arm64.dmg?c=t3", { referer: "https://x.com/someone/status/1" }), e);
    expect(res.status).toBe(302);
    expect(res.headers.get("location")).toBe("https://github.com/xena-studios/raptr/releases/latest/download/raptr-macos-arm64.dmg");
    expect(points).toHaveLength(1);
    expect(points[0].blobs).toEqual(blobs({ kind: "download", what: "raptr-macos-arm64.dmg", campaign: "t3", from: "x.com", country: "" }));
  });

  it("only hands out the release's own files", async () => {
    const { e, points } = env();
    const res = await worker.fetch(get("/get/..%2F..%2Fetc%2Fpasswd"), e);
    expect(res.status).toBe(404);
    expect(points).toHaveLength(0);
    expect(FILES.has("raptr-windows-x64-setup.exe")).toBe(true);
  });
});

describe("counting", () => {
  it("counts a page view with only the page, campaign, referring domain and country", async () => {
    const { e, points } = env();
    const req = get("/download/?c=t3", {
      referer: "https://news.ycombinator.com/item?id=123",
      "cf-connecting-ip": "203.0.113.9",
    });
    Object.defineProperty(req, "cf", { value: { country: "DE", city: "Berlin", asn: 3320 } });
    await worker.fetch(req, e);
    expect(points).toEqual([
      { indexes: ["view"], blobs: ["view", "/download/", "t3", "news.ycombinator.com", "DE"], doubles: [1] },
    ]);
    // Nothing that could identify a visitor gets in.
    const all = JSON.stringify(points);
    for (const s of ["203.0.113.9", "Berlin", "3320", "Firefox", "item?id"]) expect(all).not.toContain(s);
  });

  it("skips bots, prefetches, missing pages and our own links as referrers", async () => {
    const { e, points } = env();
    await worker.fetch(get("/", { "user-agent": "Googlebot/2.1" }), e);
    await worker.fetch(get("/", { "sec-purpose": "prefetch" }), e);
    await worker.fetch(get("/nope/"), e);
    expect(points).toHaveLength(0);
    await worker.fetch(get("/", { referer: "https://raptr.dev/download/" }), e);
    expect(points[0].blobs?.[3]).toBe("");
    expect(fromOf("https://docs.raptr.dev/x", "raptr.dev")).toBe("");
    expect(fromOf("not a url", "raptr.dev")).toBe("");
    expect(isBot(get("/", { "user-agent": "curl/8.7.1" }))).toBe(true);
  });

  it("still serves pages without the counter bound (local runs)", async () => {
    const { e } = env();
    delete e.COUNTS;
    const res = await worker.fetch(get("/"), e);
    expect(res.status).toBe(200);
  });
});
