// What raptr.dev's counts say (src/worker.ts writes them): views by page, where
// visitors came from, and downloads by file.
//
//   CLOUDFLARE_ACCOUNT_ID=… CLOUDFLARE_API_TOKEN=… pnpm --filter @raptr/site stats [days]
//
// The token needs "Account Analytics: Read". The default is the last 7 days.

const account = process.env.CLOUDFLARE_ACCOUNT_ID;
const token = process.env.CLOUDFLARE_API_TOKEN;
const days = Number(process.argv[2] ?? 7);
if (!account || !token || !Number.isInteger(days) || days < 1 || days > 90) {
  console.error("usage: CLOUDFLARE_ACCOUNT_ID=… CLOUDFLARE_API_TOKEN=… node scripts/stats.mjs [days, 1–90]");
  process.exit(2);
}

// blob1 kind, blob2 page or file, blob3 referring domain, blob4 country.
// Analytics Engine samples at high volume: _sample_interval turns rows back into counts.
async function query(sql) {
  const res = await fetch(`https://api.cloudflare.com/client/v4/accounts/${account}/analytics_engine/sql`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}` },
    body: sql,
  });
  if (!res.ok) throw new Error(`Cloudflare answered ${res.status}: ${await res.text()}`);
  return (await res.json()).data;
}

const since = `timestamp > NOW() - INTERVAL '${days}' DAY`;
const table = (title, rows, cols) => {
  console.log(`\n${title}`);
  if (!rows.length) return console.log("  (none yet)");
  for (const r of rows) console.log(`  ${String(r.n).padStart(7)}  ${cols.map((c) => r[c] || "(none)").join("  ·  ")}`);
};

const [pages, from, downloads, countries] = await Promise.all([
  query(`SELECT blob2 AS page, SUM(_sample_interval) AS n FROM raptr_site
         WHERE blob1 = 'view' AND ${since} GROUP BY page ORDER BY n DESC LIMIT 30`),
  query(`SELECT blob3 AS site, SUM(_sample_interval) AS n FROM raptr_site
         WHERE blob1 = 'view' AND blob3 != '' AND ${since} GROUP BY site ORDER BY n DESC LIMIT 20`),
  query(`SELECT blob2 AS file, SUM(_sample_interval) AS n FROM raptr_site
         WHERE blob1 = 'download' AND ${since} GROUP BY file ORDER BY n DESC LIMIT 30`),
  query(`SELECT blob4 AS country, SUM(_sample_interval) AS n FROM raptr_site
         WHERE blob1 = 'view' AND ${since} GROUP BY country ORDER BY n DESC LIMIT 10`),
]);

console.log(`raptr.dev, the last ${days} day${days === 1 ? "" : "s"}`);
table("Views by page", pages, ["page"]);
table("Where visitors came from", from, ["site"]);
table("Downloads by file", downloads, ["file"]);
table("Top countries", countries, ["country"]);
