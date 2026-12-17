// The app's lazily loaded code, in one place so it can be fetched ahead (lib/preload.ts):
// on idle after the app has started, and when the pointer or focus comes to the button or
// link that opens it.
import { lazyRouteComponent } from "@tanstack/react-router";
import { lazyPreload, preloadWhenIdle } from "./preload";
import { webBuild } from "./raptr";

// Screens the router opens.
export const NewServerPage = lazyRouteComponent(() => import("@/routes/new"), "NewServer");
export const AddonPage = lazyRouteComponent(
  () => import("@/routes/server/addons/page"),
  "AddonPage",
);
export const DatabasesPage = lazyRouteComponent(
  () => import("@/routes/databases"),
  "DatabasesPage",
);
export const HostPage = lazyRouteComponent(() => import("@/routes/databases/host"), "HostPage");
export const DatabasePage = lazyRouteComponent(
  () => import("@/routes/databases/database"),
  "DatabasePage",
);

/** The settings popup's contents. */
export const SettingsPanel = lazyPreload<{ section: string; onClose: () => void }>(() =>
  import("@/routes/settings").then((m) => ({ default: m.SettingsPanel })),
);

/** Moving a Cloud machine to another organisation (the teams code, ~1600 lines, comes
 *  with it; the entry doesn't need it). */
export const MoveMachineDialog = lazyPreload<{
  machine: string;
  name: string;
  from: string;
  onClose: () => void;
}>(() => import("@/components/orgs").then((m) => ({ default: m.MoveMachineDialog })));

/** The files tab's editor pane, and Monaco inside it. */
export const EditorPane = lazyPreload(() => import("@/routes/server/files/editor-pane"));
export const MonacoEditor = lazyPreload(() => import("@/components/monaco"));

let editor: Promise<unknown> | undefined;
/**
 * Monaco ahead of the first file: its code (bundled with the app, never from a CDN), the
 * editor pane's, and its worker started, so opening a file shows it at once. Once only.
 */
export function preloadEditor(): Promise<unknown> {
  editor ??= Promise.all([
    EditorPane.preload(),
    MonacoEditor.preload().then(() => import("@/components/monaco").then((m) => m.warmUp())),
  ]).catch(() => {
    editor = undefined;
  });
  return editor;
}

/** The console's faster (WebGL) drawing. */
export const preloadConsoleGl = () => import("@xterm/addon-webgl");

let started = false;
/**
 * After the app's first paint, one per idle moment: the screens a click away. The desktop
 * app has all its code on disk, so it takes Monaco and every server tab too; the web app
 * fetches those when a server's page opens (routes/server/layout.tsx).
 */
export function preloadAfterStart(): void {
  if (started) return;
  started = true;
  const tasks: (() => unknown)[] = [
    () => SettingsPanel.preload(),
    () => NewServerPage.preload?.(),
    () => DatabasesPage.preload?.(),
    () => AddonPage.preload?.(),
    preloadConsoleGl,
  ];
  if (!webBuild)
    tasks.push(
      () => import("@/routes/server/tabs").then((m) => m.preloadTabs()),
      preloadEditor,
      () => HostPage.preload?.(),
      () => DatabasePage.preload?.(),
    );
  preloadWhenIdle(tasks);
}
