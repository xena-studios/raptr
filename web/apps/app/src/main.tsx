import { QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { ConfirmProvider } from "@/components/confirm";
import { ToastProvider } from "@/components/ui/toast";
import { TooltipProvider } from "@/components/ui/tooltip";
import { trackHistory } from "@/lib/chrome";
import { watchDesktopCloud } from "@/lib/cloud";
import { report } from "@/lib/errors";
import { startLive } from "@/lib/live";
import { queryClient } from "@/lib/queries";
import { webBuild } from "@/lib/raptr";
import { applySavedTheme } from "@/lib/theme";
import { router } from "@/router";
import "./styles.css";

// The web app's links from outside (`app.raptr.dev/pair?code=…`, `/device?code=…`,
// `/signin`, `/invite/<token>`) go into the hash, where the router reads its address.
if (
  !location.hash &&
  /^\/(pair|device|signin|invite\/[A-Za-z0-9_-]+)\/?$/.test(location.pathname)
) {
  const page = location.pathname.replace(/\/$/, "");
  history.replaceState(null, "", `/#${page}${location.search}`);
}

applySavedTheme();
startLive();
watchDesktopCloud();
// The web app installs on phones and opens offline (public/sw.js caches the shell only).
if (webBuild && import.meta.env.PROD && "serviceWorker" in navigator)
  void navigator.serviceWorker.register("/sw.js").catch(() => {});
trackHistory(router.history);
window.addEventListener("error", (e) => report(e.error ?? e.message));
window.addEventListener("unhandledrejection", (e) => report(e.reason));

const root = document.getElementById("root");
if (!root) throw new Error("index.html has no #root");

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
