import type { APIRoute } from "astro";
import { getCollection } from "astro:content";

const escape = (s: string) =>
  s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

export const GET: APIRoute = async ({ site }) => {
  const base = site ?? new URL("https://raptr.dev");
  const posts = (await getCollection("blog")).sort((a, b) => b.data.date.valueOf() - a.data.date.valueOf());
  const items = posts
    .map((p) => {
      const link = new URL(`/blog/${p.id}/`, base).href;
      return `    <item>
      <title>${escape(p.data.title)}</title>
      <link>${link}</link>
      <guid>${link}</guid>
      <description>${escape(p.data.description)}</description>
      <pubDate>${p.data.date.toUTCString()}</pubDate>
    </item>`;
    })
    .join("\n");
  const xml = `<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Raptr blog</title>
    <link>${new URL("/blog/", base).href}</link>
    <description>News from the Raptr team.</description>
    <language>en</language>
${items}
  </channel>
</rss>
`;
  return new Response(xml, { headers: { "Content-Type": "application/rss+xml; charset=utf-8" } });
};
