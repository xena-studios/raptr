import { QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { ConfirmProvider } from "@/components/confirm";
import { ToastProvider } from "@/components/ui/toast";
import { TooltipProvider } from "@/components/ui/tooltip";
import { trackHistory } from "@/lib/chrome";
import { holdEmailLink, watchDesktopCloud } from "@/lib/cloud";
import { report } from "@/lib/errors";
import { startLive } from "@/lib/live";
import { registerServiceWorker, watchMissingCode } from "@/lib/pwa";
import { queryClient } from "@/lib/queries";
import { webBuild } from "@/lib/raptr";
import { holdInvite } from "@/lib/teams";
import { applySavedTheme } from "@/lib/theme";
import { router } from "@/router";
import "./styles.css";

// An emailed link (`/signin/email#token=…` or `#confirm=…`) carries its token in the
// fragment: it's kept in memory and taken out of the address and the history. The web
// app has real addresses; elsewhere (hash history) links from outside (`/pair?code=…`,
// `/device?code=…`, `/signin`, `/invite/<token>`) move into the hash, where the router
// reads its address.
const emailed = /^#(token|confirm)=([A-Za-z0-9_-]{1,100})$/.exec(location.hash);
// An invite link (`/invite#token=…`) does the same with its token.
const invited = /^#token=([A-Za-z0-9_-]{1,200})$/.exec(location.hash);
if (/^\/invite\/?$/.test(location.pathname)) {
  if (invited) holdInvite(invited[1] as string);
  history.replaceState(null, "", `${webBuild ? "" : "/#"}/invite${location.search}`);
} else if (/^\/signin\/email\/?$/.test(location.pathname)) {
  if (emailed)
    holdEmailLink({ kind: emailed[1] as "token" | "confirm", token: emailed[2] as string });
  history.replaceState(null, "", `${webBuild ? "" : "/#"}/signin/email${location.search}`);
} else if (
  !webBuild &&
  !location.hash &&
  /^\/(pair|device|signin|invite\/[A-Za-z0-9_-]+)\/?$/.test(location.pathname)
) {
  const page = location.pathname.replace(/\/$/, "");
  history.replaceState(null, "", `/#${page}${location.search}`);
}

applySavedTheme();
startLive();
watchDesktopCloud();
// The web app installs on phones and opens offline (src/sw.js caches the shell).
if (webBuild && import.meta.env.PROD) registerServiceWorker();
// A deploy replaced code this page hasn't loaded yet: reload once for the new version.
watchMissingCode();
trackHistory(router.history);
window.addEventListener("error", (e) => report(e.error ?? e.message));
window.addEventListener("unhandledrejection", (e) => report(e.reason));

const root = document.getElementById("root");
if (!root) throw new Error("index.html has no #root");

const draw = () =>
  createRoot(root).render(
    <StrictMode>
      <QueryClientProvider client={queryClient}>
        <TooltipProvider>
          <ToastProvider>
            <ConfirmProvider>
              <RouterProvider router={router} />
            </ConfirmProvider>
          </ToastProvider>
        </TooltipProvider>
      </QueryClientProvider>
    </StrictMode>,
  );
// The dev server adds the stylesheet from script, just before this. WebKit resolves
// colours given through var() wrongly (black, transparent) until it has drawn a frame with
// it, and elements styled in that window keep their black text; so in dev mode the app
// waits a frame. Built apps link the stylesheet in the page and draw at once.
if (import.meta.env.DEV) requestAnimationFrame(() => requestAnimationFrame(draw));
else draw();
