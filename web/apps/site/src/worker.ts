// raptr.dev's Worker. The site itself is static (dist/, served by Cloudflare's assets);
// this runs first only for pages and /get/ (wrangler.jsonc, run_worker_first) to:
//
// - show a campaign's hero on the home page for raptr.dev/?c=<id> (the prebuilt
//   /c/<id>/ page; src/data/messaging.ts);
// - count page views and downloads per campaign, in Workers Analytics Engine.
//
// What a count holds, and nothing else: what it was (a view or a download), the page
// or file, the campaign, the referring site's domain, and the visitor's country.
// No IP address, user agent, cookie or identifier is read into it, so no one can be
// followed from page to page. The privacy page says so; keep the two in step.
// scripts/stats.mjs reads the counts.

import { HOME_VARIANTS } from "./data/messaging";
import { CHECKSUMS, CLI_ASSETS, DOWNLOADS, latestAsset } from "./data/release";

/** The parts of Workers Analytics Engine this uses. */
export interface Counter {
  writeDataPoint(point: { indexes?: string[]; blobs?: string[]; doubles?: number[] }): void;
}

export interface Env {
  ASSETS: { fetch(request: Request): Promise<Response> };
  /** Missing in local runs without the binding: then nothing is counted. */
  COUNTS?: Counter;
}

export interface Count {
  kind: "view" | "download";
  /** The page's path, or the downloaded file's name. */
  what: string;
  campaign: string;
  /** The referring site's domain; "" for none or raptr.dev itself. */
  from: string;
  /** Two letters, or "" when unknown. */
  country: string;
}

/** The files /get/<file> hands out: the release's own names (src/data/release.ts). */
export const FILES = new Set([...DOWNLOADS.map((d) => d.file), ...CLI_ASSETS, CHECKSUMS]);

const CAMPAIGN = /^[a-z0-9-]{1,32}$/;
const BOTS = /bot|crawl|spider|slurp|preview|facebookexternalhit|embedly|headless|lighthouse|monitor|uptime|curl|wget|python|go-http/i;

/** A known campaign id from ?c=, or "". Anything else is ignored rather than counted. */
export function campaignOf(url: URL, known: readonly string[] = HOME_VARIANTS): string {
  const c = url.searchParams.get("c") ?? "";
  return CAMPAIGN.test(c) && known.includes(c) ? c : "";
}

/** Only the referring site's domain, and only when it's somewhere else. */
export function fromOf(referer: string | null, self: string): string {
  if (!referer) return "";
  try {
    const host = new URL(referer).hostname.toLowerCase();
    return host === self || host.endsWith(`.${self}`) ? "" : host.slice(0, 100);
  } catch {
    return "";
  }
}

export function isBot(request: Request): boolean {
  return BOTS.test(request.headers.get("user-agent") ?? "") || request.headers.get("sec-purpose")?.includes("prefetch") === true;
}

export function record(counter: Counter | undefined, c: Count): void {
  counter?.writeDataPoint({ indexes: [c.kind], blobs: [c.kind, c.what, c.campaign, c.from, c.country], doubles: [1] });
}

function countryOf(request: Request): string {
  const cf = (request as Request & { cf?: { country?: string } }).cf;
  const country = cf?.country ?? "";
  return /^[A-Z]{2}$/.test(country) ? country : "";
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    const self = url.hostname.replace(/^www\./, "");
    const campaign = campaignOf(url);
    const base = { campaign, from: fromOf(request.headers.get("referer"), self), country: countryOf(request) };
    const counting = request.method === "GET" && !isBot(request);

    // A download: count it, then send the visitor to the newest release's file.
    if (url.pathname.startsWith("/get/")) {
      const file = decodeURIComponent(url.pathname.slice("/get/".length));
      if (!FILES.has(file)) return env.ASSETS.fetch(request); // not a file: the 404 page
      if (counting) record(env.COUNTS, { kind: "download", what: file, ...base });
      return new Response(null, { status: 302, headers: { location: latestAsset(file), "cache-control": "no-store" } });
    }

    // The home page with a campaign's hero: its prebuilt copy, at the same address.
    const asked = url.pathname === "/" && campaign ? new Request(new URL(`/c/${campaign}/`, url), request) : request;
    const response = await env.ASSETS.fetch(asked);

    if (counting && response.status === 200 && response.headers.get("content-type")?.startsWith("text/html")) {
      record(env.COUNTS, { kind: "view", what: url.pathname.slice(0, 200), ...base });
    }
    return response;
  },
};
