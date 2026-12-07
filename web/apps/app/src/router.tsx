// The app's screens. Hash history: the desktop app loads index.html from disk, and the
// tray opens a server by setting `#/servers/<id>`.
import {
  createHashHistory,
  createRootRoute,
  createRoute,
  createRouter,
  lazyRouteComponent,
  redirect,
} from "@tanstack/react-router";
import { AppShell } from "@/components/app-shell";
import { Home } from "@/routes/home";
import { Crashed, NotFound } from "@/routes/not-found";
import { ServerLayout } from "@/routes/server/layout";
import { ServerTab } from "@/routes/server/tab";

const root = createRootRoute({
  component: AppShell,
  notFoundComponent: NotFound,
  errorComponent: Crashed,
});

const home = createRoute({ getParentRoute: () => root, path: "/", component: Home });

const newServer = createRoute({
  getParentRoute: () => root,
  path: "/new",
  component: lazyRouteComponent(() => import("@/routes/new"), "NewServer"),
  validateSearch: (search: Record<string, unknown>): { mode?: "import" | "egg" } =>
    search.mode === "import" || search.mode === "egg" ? { mode: search.mode } : {},
});

const server = createRoute({
  getParentRoute: () => root,
  path: "/servers/$id",
  component: ServerLayout,
});

const serverIndex = createRoute({
  getParentRoute: () => server,
  path: "/",
  beforeLoad: ({ params }) => {
    throw redirect({
      to: "/servers/$id/$tab",
      params: { id: params.id, tab: "console" },
      replace: true,
    });
  },
});

const serverTab = createRoute({ getParentRoute: () => server, path: "$tab", component: ServerTab });

const settings = createRoute({
  getParentRoute: () => root,
  path: "/settings",
  beforeLoad: ({ location }) => {
    if (location.pathname === "/settings" || location.pathname === "/settings/") {
      throw redirect({ to: "/settings/$section", params: { section: "general" }, replace: true });
    }
  },
});

const settingsSection = createRoute({
  getParentRoute: () => settings,
  path: "$section",
  component: lazyRouteComponent(() => import("@/routes/settings"), "Settings"),
});

const tree = root.addChildren([
  home,
  newServer,
  server.addChildren([serverIndex, serverTab]),
  settings.addChildren([settingsSection]),
]);

export const router = createRouter({
  routeTree: tree,
  history: createHashHistory(),
  defaultPreload: "intent",
  scrollRestoration: false,
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
