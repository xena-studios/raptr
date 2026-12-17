// The app's screens. The web app (cloud.raptr.dev) has real addresses (`/servers/x`,
// `/signin`, `/invite/<token>`), served by the host's single-page fallback. The desktop app
// keeps hash history: it loads index.html from disk, and the tray opens a server by
// setting `#/servers/<id>`; links from outside are moved into its hash at startup
// (main.tsx).
import {
  createBrowserHistory,
  createHashHistory,
  createRootRoute,
  createRoute,
  createRouter,
  redirect,
} from "@tanstack/react-router";
import { AppShell } from "@/components/app-shell";
import { ScreenSkeleton } from "@/components/skeleton";
import { AddonPage, DatabasePage, DatabasesPage, HostPage, NewServerPage } from "@/lib/chunks";
import { webBuild } from "@/lib/raptr";
import {
  DevicePage,
  EmailLinkPage,
  InvitePage,
  PairPage,
  SignInPage,
  WebHome,
} from "@/routes/cloud-pages";
import { Home } from "@/routes/home";
import { MachineLayout } from "@/routes/machine";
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

const home = createRoute({
  getParentRoute: () => root,
  path: "/",
  // The web app has no servers of its own: its home is the account's machines.
  component: webBuild ? WebHome : Home,
  staticData: { signedOut: true },
});

// Raptr Cloud's pages: signing in, a machine's pairing code, a desktop's sign-in code.
const codeSearch = (search: Record<string, unknown>): { code?: string } =>
  typeof search.code === "string" && search.code ? { code: search.code.slice(0, 16) } : {};
// Back from GitHub, Google or Discord (`?done=1`, `?mfa=`, `?linked=`, `?error=`), and
// an emailed link (`/signin/email`; main.tsx takes its token out of the address).
export interface SignInSearch {
  done?: boolean;
  mfa?: string;
  linked?: string;
  error?: string;
}
const short = (v: unknown) =>
  (typeof v === "string" || typeof v === "number") && String(v)
    ? String(v).slice(0, 64)
    : undefined;
const signIn = createRoute({
  getParentRoute: () => root,
  path: "/signin",
  component: SignInPage,
  staticData: { signedOut: true },
  validateSearch: (search: Record<string, unknown>): SignInSearch => {
    const out: SignInSearch = {};
    if (search.done !== undefined) out.done = true;
    for (const k of ["mfa", "linked", "error"] as const) {
      const v = short(search[k]);
      if (v) out[k] = v;
    }
    return out;
  },
});
const emailLink = createRoute({
  getParentRoute: () => root,
  path: "/signin/email",
  component: EmailLinkPage,
  staticData: { signedOut: true },
});
const pair = createRoute({
  getParentRoute: () => root,
  path: "/pair",
  component: PairPage,
  staticData: { signedOut: true },
  validateSearch: codeSearch,
});
const device = createRoute({
  getParentRoute: () => root,
  path: "/device",
  component: DevicePage,
  staticData: { signedOut: true },
  validateSearch: codeSearch,
});

// An invite link into someone's organisation: `/invite#token=<token>` (main.tsx keeps the
// token), or from before tokens left the path, `/invite/<token>`.
const invite = createRoute({
  getParentRoute: () => root,
  path: "/invite",
  component: InvitePage,
  staticData: { signedOut: true },
});
const inviteByPath = createRoute({
  getParentRoute: () => root,
  path: "/invite/$token",
  component: InvitePage,
  staticData: { signedOut: true },
});

/** The web app has no engine of its own: this computer's screens (its servers and
 *  database hosts) go to its home, the account's machines. */
const desktopOnly = () => {
  if (webBuild) throw redirect({ to: "/", replace: true });
};

const newServer = createRoute({
  getParentRoute: () => root,
  path: "/new",
  component: NewServerPage,
  // `?machine=` makes it on another machine.
  validateSearch: (
    search: Record<string, unknown>,
  ): { mode?: "import" | "egg" | "modpack"; machine?: string } => ({
    ...(search.mode === "import" || search.mode === "egg" || search.mode === "modpack"
      ? { mode: search.mode }
      : {}),
    ...(typeof search.machine === "string" && search.machine && search.machine !== "local"
      ? { machine: search.machine }
      : {}),
  }),
});

const server = createRoute({
  getParentRoute: () => root,
  path: "/servers/$id",
  beforeLoad: desktopOnly,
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
const tabSearch = (search: Record<string, unknown>): { file?: string; dir?: string } => ({
  ...(typeof search.file === "string" && search.file ? { file: search.file } : {}),
  ...(typeof search.dir === "string" && search.dir ? { dir: search.dir } : {}),
});

const serverTab = createRoute({
  getParentRoute: () => server,
  path: "$tab",
  component: ServerTab,
  validateSearch: tabSearch,
});

// One add-on's page, from the Add-ons tab. `?kind=` says which kind when a server takes several.
const addonSearch = (search: Record<string, unknown>): { kind?: "plugin" | "mod" | "datapack" } =>
  search.kind === "plugin" || search.kind === "mod" || search.kind === "datapack"
    ? { kind: search.kind }
    : {};

const addonPage = createRoute({
  getParentRoute: () => server,
  path: "addons/$project",
  component: AddonPage,
  validateSearch: addonSearch,
});

// Another machine's servers: the same screens, inside that machine's client and cache
// (lib/link.tsx keeps their links on it).
const machine = createRoute({
  getParentRoute: () => root,
  path: "/m/$machine",
  component: MachineLayout,
});

const machineIndex = createRoute({
  getParentRoute: () => machine,
  path: "/",
  beforeLoad: () => {
    throw redirect({ to: "/", replace: true });
  },
});

const machineServer = createRoute({
  getParentRoute: () => machine,
  path: "servers/$id",
  component: ServerLayout,
});

const machineServerIndex = createRoute({
  getParentRoute: () => machineServer,
  path: "/",
  beforeLoad: ({ params }) => {
    throw redirect({
      to: "/m/$machine/servers/$id/$tab",
      params: { machine: params.machine, id: params.id, tab: "console" },
      replace: true,
    });
  },
});

const machineServerTab = createRoute({
  getParentRoute: () => machineServer,
  path: "$tab",
  component: ServerTab,
  validateSearch: tabSearch,
});

const machineDatabases = createRoute({
  getParentRoute: () => machine,
  path: "databases",
  component: DatabasesPage,
});

const machineDatabaseHost = createRoute({
  getParentRoute: () => machine,
  path: "databases/$host",
  component: HostPage,
});

const machineDatabasePage = createRoute({
  getParentRoute: () => machine,
  path: "databases/$host/$database",
  component: DatabasePage,
});

const machineAddonPage = createRoute({
  getParentRoute: () => machineServer,
  path: "addons/$project",
  component: AddonPage,
  validateSearch: addonSearch,
});

// The database hosts, one host's page, and one database's (its browser).
const databases = createRoute({
  getParentRoute: () => root,
  path: "/databases",
  beforeLoad: desktopOnly,
  component: DatabasesPage,
});

const databaseHost = createRoute({
  getParentRoute: () => root,
  path: "/databases/$host",
  beforeLoad: desktopOnly,
  component: HostPage,
});

const databasePage = createRoute({
  getParentRoute: () => root,
  path: "/databases/$host/$database",
  beforeLoad: desktopOnly,
  component: DatabasePage,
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
  signIn,
  emailLink,
  pair,
  device,
  invite,
  inviteByPath,
  newServer,
  server.addChildren([serverIndex, addonPage, serverTab]),
  machine.addChildren([
    machineIndex,
    machineServer.addChildren([machineServerIndex, machineAddonPage, machineServerTab]),
    machineDatabases,
    machineDatabaseHost,
    machineDatabasePage,
  ]),
  databases,
  databaseHost,
  databasePage,
  settings,
  settingsSection,
]);

export const router = createRouter({
  routeTree: tree,
  history: webBuild ? createBrowserHistory() : createHashHistory(),
  // Hovering or focusing a link fetches its screen's code ahead (lib/chunks.ts fetches the
  // rest on idle). The screen you're on stays until the next is ready; only if that takes
  // a while does a placeholder stand in.
  defaultPreload: "intent",
  defaultPendingComponent: ScreenSkeleton,
  defaultPendingMs: 300,
  defaultPendingMinMs: 300,
  // A screen that breaks shows its error in place; the sidebar and header stay usable.
  defaultErrorComponent: Crashed,
  scrollRestoration: false,
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
  interface StaticDataRouteOption {
    /** The web app shows it signed out (it asks to sign in itself, if it needs to). Any
     *  other screen is the sign-in screen until someone is (components/app-shell.tsx). */
    signedOut?: boolean;
  }
}
