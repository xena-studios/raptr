// The web app's service worker (cloud.raptr.dev): it caches the app's shell, so Raptr opens
// from the home screen and offline shows the app rather than the browser's error page.
// The app and Raptr Cloud's API share this origin, so it leaves the API alone (`/v1/`,
// `/health`: never cached, never answered from here, OAuth callbacks included) and only
// touches GET requests for the page and its built files.
//
// The build (vite.config.ts) fills in its id and the files the first screen needs: the
// entry script and stylesheet, and the fonts. They're fetched at install, so even the
// first launch offline has them.
const BUILD = "__BUILD__";
const PRECACHE = ["__PRECACHE__"];
const PREFIX = "raptr-shell-";
const CACHE = PREFIX + BUILD;
// When each earlier version's cache was replaced: a tab still open on an old version
// keeps loading its files from there for a while (the server only has the new ones).
const RETIRED = "raptr-retired";
const KEEP_OLD_MS = 7 * 24 * 60 * 60 * 1000;

self.addEventListener("install", (event) => {
  event.waitUntil(caches.open(CACHE).then((c) => c.addAll(["/", ...PRECACHE])));
  // No skipWaiting: open tabs keep the version they have until the app's "Reload"
  // (lib/pwa.ts) asks this one to take over. The first install takes over at once.
});

self.addEventListener("message", (event) => {
  if (event.data && event.data.type === "skip-waiting") void self.skipWaiting();
});

self.addEventListener("activate", (event) => {
  event.waitUntil(retireOld().then(() => self.clients.claim()));
});

/** Marks the other versions' caches retired (now, the first time), and deletes those
 *  retired longer ago than KEEP_OLD_MS. */
async function retireOld() {
  const meta = await caches.open(RETIRED);
  const hit = await meta.match("/retired.json");
  const retired = hit ? await hit.json().catch(() => ({})) : {};
  const now = Date.now();
  const next = {};
  for (const key of await caches.keys()) {
    if (!key.startsWith(PREFIX) || key === CACHE) continue;
    const at = typeof retired[key] === "number" ? retired[key] : now;
    if (now - at > KEEP_OLD_MS) await caches.delete(key);
    else next[key] = at;
  }
  await meta.put(
    "/retired.json",
    new Response(JSON.stringify(next), { headers: { "Content-Type": "application/json" } }),
  );
}

self.addEventListener("fetch", (event) => {
  const request = event.request;
  const url = new URL(request.url);
  if (request.method !== "GET" || url.origin !== self.location.origin) return;
  if (url.pathname.startsWith("/v1/") || url.pathname === "/health") return;
  // The page: the network first (a new version), the cached shell when offline.
  if (request.mode === "navigate") {
    event.respondWith(
      fetch(request)
        .then((res) => {
          if (res.ok && url.pathname === "/") {
            const copy = res.clone();
            void caches.open(CACHE).then((c) => c.put("/", copy));
          }
          return res;
        })
        .catch(() =>
          caches
            .open(CACHE)
            .then((c) => c.match("/"))
            .then((hit) => hit ?? caches.match("/"))
            .then((hit) => hit ?? Response.error()),
        ),
    );
    return;
  }
  // Built files are named by their content: cached once, kept (any version's cache).
  if (url.pathname.startsWith("/assets/") || url.pathname.startsWith("/pwa/")) {
    event.respondWith(
      caches.match(request).then(
        (hit) =>
          hit ??
          fetch(request).then((res) => {
            if (res.ok) {
              const copy = res.clone();
              void caches.open(CACHE).then((c) => c.put(request, copy));
            }
            return res;
          }),
      ),
    );
  }
});
