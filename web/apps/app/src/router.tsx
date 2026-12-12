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
  // `?settings=<section>` opens the settings popup over any screen (lib/settings-modal.ts).
  validateSearch: (search: Record<string, unknown>): { settings?: string } =>
    typeof search.settings === "string" && search.settings ? { settings: search.settings } : {},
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

// Files: `?file=` opens a file in the editor, `?dir=` a folder (from the Config tab).
const serverTab = createRoute({
  getParentRoute: () => server,
  path: "$tab",
  component: ServerTab,
  validateSearch: (search: Record<string, unknown>): { file?: string; dir?: string } => ({
    ...(typeof search.file === "string" && search.file ? { file: search.file } : {}),
    ...(typeof search.dir === "string" && search.dir ? { dir: search.dir } : {}),
  }),
});

// One add-on's page, from the Add-ons tab. `?kind=` says which kind when a server takes several.
const addonPage = createRoute({
  getParentRoute: () => server,
  path: "addons/$project",
  component: lazyRouteComponent(() => import("@/routes/server/addons/page"), "AddonPage"),
  validateSearch: (search: Record<string, unknown>): { kind?: "plugin" | "mod" | "datapack" } =>
    search.kind === "plugin" || search.kind === "mod" || search.kind === "datapack"
      ? { kind: search.kind }
      : {},
});

// The database hosts, one host's page, and one database's (its browser).
const databases = createRoute({
  getParentRoute: () => root,
  path: "/databases",
  component: lazyRouteComponent(() => import("@/routes/databases"), "DatabasesPage"),
});

const databaseHost = createRoute({
  getParentRoute: () => root,
  path: "/databases/$host",
  component: lazyRouteComponent(() => import("@/routes/databases/host"), "HostPage"),
});

const databasePage = createRoute({
  getParentRoute: () => root,
  path: "/databases/$host/$database",
  component: lazyRouteComponent(() => import("@/routes/databases/database"), "DatabasePage"),
});

// The settings used to be a screen; their old addresses open the popup over Home.
const settings = createRoute({
  getParentRoute: () => root,
  path: "/settings",
  beforeLoad: () => {
    throw redirect({ to: "/", search: { settings: "general" }, replace: true });
  },
});

const settingsSection = createRoute({
  getParentRoute: () => root,
  path: "/settings/$section",
  beforeLoad: ({ params }) => {
    throw redirect({ to: "/", search: { settings: params.section }, replace: true });
  },
});

const tree = root.addChildren([
  home,
  newServer,
  server.addChildren([serverIndex, addonPage, serverTab]),
  databases,
  databaseHost,
  databasePage,
  settings,
  settingsSection,
]);

export const router = createRouter({
  routeTree: tree,
  history: createHashHistory(),
  defaultPreload: "intent",
  // A screen that breaks shows its error in place; the sidebar and header stay usable.
  defaultErrorComponent: Crashed,
  scrollRestoration: false,
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
