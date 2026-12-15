// Loading states shaped like what's coming: rows, cards, the console, the files, the
// editor, the settings. Each takes the same room as the real thing, so nothing moves when
// it arrives, and shows only after a moment (components/empty.tsx's `Loading` too), so a
// quick load never flashes one. Screen readers hear "Loading"; the shapes are hidden
// from them.
import type { CSSProperties, ReactNode } from "react";
import { cn } from "@/lib/cn";
import { inDesktop } from "@/lib/raptr";

/** One placeholder shape, with the sheen. */
export function Bone({
  className,
  style,
  terminal,
}: {
  className?: string;
  style?: CSSProperties;
  /** On the console's dark surface. */
  terminal?: boolean;
}) {
  return (
    <span
      aria-hidden="true"
      style={style}
      className={cn("skeleton block rounded-[0.3rem]", terminal && "skeleton-terminal", className)}
    />
  );
}

/**
 * A loading region: busy, announced as "Loading" (or `label`) to screen readers, and
 * faded in only after a moment unless `delay` is off.
 */
export function Busy({
  label = "Loading",
  delay = true,
  bare,
  className,
  children,
}: {
  label?: string;
  delay?: boolean;
  /** Inside another loading region: only the shapes. */
  bare?: boolean;
  className?: string;
  children: ReactNode;
}) {
  if (bare) return <div className={className}>{children}</div>;
  return (
    <div aria-busy="true" data-loading={label} className={cn(delay && "loading-reveal", className)}>
      <span role="status" className="sr-only">
        {label}
      </span>
      {children}
    </div>
  );
}

// Widths that look like text without looking random: the same on every render.
const WIDE = ["62%", "48%", "71%", "55%", "66%", "44%", "58%", "69%"];
const NARROW = ["38%", "29%", "44%", "33%", "41%", "27%", "36%", "31%"];

/** A few lines of text: the default when nothing better is known. */
export function LinesSkeleton({ label, className }: { label?: string; className?: string }) {
  return (
    <Busy label={label} className={cn("flex w-full max-w-md flex-col gap-3 py-4", className)}>
      <Bone className="h-3.5" style={{ width: "40%" }} />
      <Bone className="h-3" style={{ width: "86%" }} />
      <Bone className="h-3" style={{ width: "64%" }} />
    </Busy>
  );
}

/** Rows in a bordered list (backups, schedules, add-ons, players…): a title and a line
 *  under it, and an action on the right. */
export function ListSkeleton({
  rows = 4,
  label,
  className,
  action = "button",
  bare,
}: {
  rows?: number;
  label?: string;
  className?: string;
  /** What's on each row's right: a button, a switch (settings), or nothing. */
  action?: "button" | "switch" | false;
  bare?: boolean;
}) {
  return (
    <Busy
      label={label}
      bare={bare}
      className={cn("divide-y overflow-hidden rounded-xl border bg-card", className)}
    >
      {Array.from({ length: rows }, (_, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholder rows
        <div key={i} className="flex h-[3.9375rem] items-center gap-4 px-4">
          <div className="flex min-w-0 flex-1 flex-col gap-2.5">
            <Bone className="h-3" style={{ width: NARROW[i % NARROW.length] }} />
            <Bone className="h-2.5" style={{ width: WIDE[i % WIDE.length] }} />
          </div>
          {action === "button" && <Bone className="h-7 w-16 rounded-md" />}
          {action === "switch" && <Bone className="h-5 w-8 rounded-full" />}
        </div>
      ))}
    </Busy>
  );
}

/** A screen's top (components/page.tsx's ScreenHeader): its title, a line, its actions. */
function ScreenHeaderBones({ actions = 0 }: { actions?: number }) {
  return (
    <div className={cn("shrink-0 border-b px-6 pb-4 max-md:px-4", inDesktop ? "pt-3" : "pt-5")}>
      <div className="flex items-start justify-between gap-4">
        <div className="min-w-0 flex-1">
          <div className="flex h-7 items-center">
            <Bone className="h-5 w-28" />
          </div>
          <div className="mt-0.5 flex h-5 items-center">
            <Bone className="h-3 w-48 max-w-full" />
          </div>
        </div>
        {actions > 0 && (
          <div className="flex shrink-0 items-center gap-1.5">
            {Array.from({ length: actions }, (_, i) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholder buttons
              <Bone key={i} className={cn("h-8 rounded-md", i ? "w-28" : "w-20")} />
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

/** Home (routes/home.tsx): the header, the three figures, and the server cards. */
export function HomeSkeleton() {
  return (
    <Busy label="Loading your servers" className="flex h-full flex-col">
      <ScreenHeaderBones actions={2} />
      <div className="min-h-0 flex-1 overflow-hidden">
        <div className="mx-auto flex max-w-6xl flex-col gap-8 px-6 pt-6 pb-12">
          <div className="grid grid-cols-3 gap-3">
            {[0, 1, 2].map((i) => (
              <div
                key={i}
                className="flex h-[4.625rem] flex-col justify-center gap-3 rounded-lg border bg-card px-4"
              >
                <Bone className="h-2.5 w-16 max-w-full" />
                <Bone className="h-4 w-10" />
              </div>
            ))}
          </div>
          <div className="flex flex-col gap-3">
            <div className="flex h-6 items-center">
              <Bone className="h-3.5 w-28" />
            </div>
            <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
              {[0, 1, 2].map((i) => (
                <div
                  key={i}
                  className="flex h-[6.75rem] flex-col gap-4 rounded-lg border bg-card p-4"
                >
                  <div className="flex items-start justify-between gap-3">
                    <div className="flex min-w-0 flex-1 flex-col gap-2.5 pt-1">
                      <Bone className="h-3.5" style={{ width: NARROW[i] }} />
                      <Bone className="h-3" style={{ width: WIDE[i] }} />
                    </div>
                    <Bone className="size-8 rounded-md" />
                  </div>
                  <div className="mt-auto flex items-center justify-between">
                    <Bone className="h-2.5 w-16" />
                    <Bone className="h-2.5 w-12" />
                  </div>
                </div>
              ))}
            </div>
          </div>
        </div>
      </div>
    </Busy>
  );
}

/** Any other screen (the router's stand-in while a screen's code is slow to arrive). */
export function ScreenSkeleton({ label }: { label?: string }) {
  return (
    <Busy label={label} className="flex h-full flex-col">
      <ScreenHeaderBones />
      <div className="mx-auto w-full max-w-5xl p-6 max-md:p-4">
        <ListSkeleton bare />
      </div>
    </Busy>
  );
}

/** The console tab (routes/server/console-tab.tsx): the console, and its figures beside it
 *  when there's room. */
export function ConsoleSkeleton({
  label = "Loading the console",
  bare,
}: {
  label?: string;
  bare?: boolean;
}) {
  const lines = [64, 81, 47, 73, 58, 88, 39, 69, 52, 77, 61, 44];
  return (
    <Busy label={label} bare={bare} className="@container flex h-full gap-4 p-4">
      <div className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-xl border border-terminal-rule bg-terminal">
        <div className="flex h-10 shrink-0 items-center gap-3 border-b border-terminal-rule pr-1.5 pl-3.5">
          <Bone terminal className="h-2.5 w-20" />
        </div>
        {/* xterm's lines: 12.5 px text, 1.25 line height. */}
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden py-2 pl-3.5">
          {lines.map((w, i) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholder lines
            <div key={i} className="flex h-[1.3125rem] shrink-0 items-center">
              <Bone terminal className="h-2" style={{ width: `${w * 0.6}%` }} />
            </div>
          ))}
        </div>
        <div className="flex h-11 shrink-0 items-center gap-2.5 border-t border-terminal-rule px-3.5">
          <Bone terminal className="h-3 w-3" />
          <Bone terminal className="h-2.5 w-40" />
        </div>
      </div>
      <div className="hidden w-60 shrink-0 flex-col gap-3 @4xl:flex">
        {[0, 1].map((i) => (
          <div
            key={i}
            className="flex h-[4.6rem] flex-col gap-2.5 rounded-lg border bg-card px-4 py-3"
          >
            <Bone className="h-2.5 w-14" />
            <Bone className="h-4 w-16" />
          </div>
        ))}
        <div className="flex min-h-0 flex-1 flex-col gap-3 rounded-lg border bg-card px-4 pt-3.5">
          <Bone className="h-2.5 w-20" />
        </div>
      </div>
    </Busy>
  );
}

/** Rows of a folder's list (routes/server/files/list.tsx): its 33 px header, then 37 px
 *  rows with a checkbox, an icon, a name and a size. */
export function FileRowsSkeleton({ rows = 9 }: { rows?: number }) {
  return (
    <div className="flex flex-col">
      <div className="flex h-[2.0625rem] shrink-0 items-center gap-3 border-b pr-4 pl-3">
        <Bone className="size-3.5" />
        <Bone className="h-2 w-12" />
        <span className="flex-1" />
        <Bone className="h-2 w-8" />
      </div>
      {Array.from({ length: rows }, (_, i) => (
        <div
          // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholder rows
          key={i}
          className="flex h-[2.3125rem] shrink-0 items-center gap-3 border-b pr-4 pl-3"
        >
          <Bone className="size-3.5 opacity-50" />
          <span className="w-0.5" />
          <Bone className="size-4 rounded-[0.25rem]" />
          <Bone className="h-3" style={{ width: `${18 + ((i * 7) % 5) * 5}%` }} />
          <span className="flex-1" />
          <Bone className="h-2.5 w-10" />
        </div>
      ))}
    </div>
  );
}

/** A folder's contents while they load. */
export function FolderSkeleton() {
  return (
    <Busy label="Loading the folder" className="min-h-0 flex-1 overflow-hidden">
      <FileRowsSkeleton />
    </Busy>
  );
}

/** The files tab (routes/server/files): the toolbar, the folders, and the folder's list. */
export function FilesSkeleton({
  label = "Loading the files",
  bare,
}: {
  label?: string;
  bare?: boolean;
}) {
  return (
    <Busy label={label} bare={bare} className="flex h-full flex-col p-4">
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-xl border bg-card">
        <div className="flex h-11 shrink-0 items-center gap-2 border-b px-3">
          <Bone className="h-3 w-10" />
          <span className="flex-1" />
          <Bone className="hidden h-7 w-44 rounded-md sm:block" />
          <Bone className="h-7 w-16 rounded-md" />
          <Bone className="size-7 rounded-md" />
        </div>
        <div className="flex min-h-0 flex-1">
          <div className="flex w-60 shrink-0 flex-col border-r bg-sunken/40 max-md:hidden">
            <div className="flex h-9 shrink-0 items-center border-b pl-3">
              <Bone className="h-2 w-14" />
            </div>
            <div className="flex flex-col gap-0.5 p-1.5">
              {[34, 52, 41, 47, 30, 56].map((w, i) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholder rows
                <div key={i} className="flex h-7 items-center gap-2 px-2">
                  <Bone className="size-3.5 rounded-[0.25rem]" />
                  <Bone className="h-2.5" style={{ width: `${w}%` }} />
                </div>
              ))}
            </div>
          </div>
          <div className="min-w-0 flex-1 overflow-hidden">
            <FileRowsSkeleton />
          </div>
        </div>
      </div>
    </Busy>
  );
}

/** Monaco's area (components/monaco.tsx), drawn as it draws: the editor's background,
 *  line numbers in the gutter, 20 px lines from 8 px down. */
export function EditorSkeleton({
  label = "Opening the editor",
  bare,
}: {
  label?: string;
  bare?: boolean;
}) {
  const widths = [46, 0, 62, 38, 71, 55, 0, 49, 66, 33, 58, 0, 44, 69, 51, 37, 60, 42];
  return (
    <Busy label={label} bare={bare} className="h-full w-full overflow-hidden bg-raised pt-2">
      {widths.map((w, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholder lines
        <div key={i} className="flex h-5 items-center">
          <span className="flex w-[3.25rem] shrink-0 justify-end pr-[1.4rem]">
            <Bone className="h-2 w-3 opacity-60" />
          </span>
          {w > 0 && <Bone className="h-2.5" style={{ width: `${w}%`, maxWidth: "36rem" }} />}
        </div>
      ))}
    </Busy>
  );
}

/** The editor pane (routes/server/files/editor-pane.tsx): its header, the editor and the
 *  status line under it. */
export function EditorPaneSkeleton({ name }: { name?: string }) {
  return (
    <Busy label="Opening the file" className="flex min-h-0 flex-1 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-2 border-b px-3">
        <Bone className="size-4 rounded-[0.25rem]" />
        {name ? (
          <span className="truncate text-sm font-medium">{name}</span>
        ) : (
          <Bone className="h-3 w-32" />
        )}
        <span className="flex-1" />
        <Bone className="h-7 w-16 rounded-md" />
      </div>
      <div className="min-h-0 flex-1">
        <EditorSkeleton bare />
      </div>
      <div className="flex h-7 shrink-0 items-center gap-4 border-t px-3">
        <Bone className="h-2 w-16" />
        <Bone className="h-2 w-14" />
      </div>
    </Busy>
  );
}

/** The settings popup (routes/settings.tsx): its sections on the left, the section on
 *  the right. */
export function SettingsSkeleton() {
  return (
    <Busy label="Loading the settings" className="flex h-full min-h-0">
      <div className="flex w-56 shrink-0 flex-col gap-3 border-r border-sidebar-border bg-sidebar p-2 pt-3 max-md:hidden">
        <div className="flex h-8 shrink-0 items-center gap-2 px-2">
          <Bone className="size-4 rounded-[0.25rem]" />
          <Bone className="h-3 w-24" />
        </div>
        {[4, 3, 4].map((n, g) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholder groups
          <div key={g} className="flex flex-col gap-px">
            <div className="flex h-5 items-center px-2.5 pb-1">
              <Bone className="h-2 w-12" />
            </div>
            {Array.from({ length: n }, (_, i) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholder rows
              <div key={i} className="flex h-8 items-center gap-2.5 px-2.5">
                <Bone className="size-4 rounded-[0.25rem]" />
                <Bone className="h-2.5" style={{ width: `${38 + ((i + g) % 3) * 12}%` }} />
              </div>
            ))}
          </div>
        ))}
      </div>
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex h-12 shrink-0 items-center gap-3 border-b ps-5 pe-2 max-md:ps-3">
          <Bone className="h-3 w-36" />
        </div>
        <div className="min-h-0 flex-1 overflow-hidden">
          <SectionSkeleton bare />
        </div>
      </div>
    </Busy>
  );
}

/** One settings section's body, inside the popup's column. */
export function SectionSkeleton({ bare }: { bare?: boolean }) {
  return (
    <Busy bare={bare} className="mx-auto flex max-w-3xl flex-col gap-8 px-6 pt-6 pb-12 max-md:px-4">
      {[4, 3].map((rows, s) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholder sections
        <div key={s} className="flex flex-col gap-3">
          <div className="flex h-6 items-center">
            <Bone className="h-3.5" style={{ width: s ? "4.5rem" : "9rem" }} />
          </div>
          <ListSkeleton rows={rows} action="switch" bare />
        </div>
      ))}
    </Busy>
  );
}

/** A server's page while it loads (routes/server/layout.tsx): its header and tabs, and
 *  the tab that's opening. */
export function ServerSkeleton({ tab }: { tab?: string }) {
  return (
    <Busy label="Loading the server" className="flex h-full flex-col">
      <div className={cn("shrink-0 border-b px-6 max-md:px-4", inDesktop ? "pt-3" : "pt-5")}>
        <div className="title-row flex flex-wrap items-start justify-between gap-4">
          <div className="min-w-0 flex-1">
            <div className="flex h-7 min-w-0 items-center gap-3">
              <Bone className="h-5 w-44 max-w-full" />
              <Bone className="h-2.5 w-14 shrink-0" />
            </div>
            <div className="mt-0.5 flex h-5 items-center">
              <Bone className="h-3 w-56 max-w-full" />
            </div>
          </div>
          <div className="flex items-center gap-1.5">
            <Bone className="size-8 rounded-md" />
            <Bone className="h-8 w-24 rounded-md" />
            <Bone className="h-8 w-24 rounded-md" />
          </div>
        </div>
        <div className="mt-3 flex gap-1 overflow-hidden">
          {[52, 38, 50, 46, 56, 48].map((w, i) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholder tabs
            <div key={i} className="flex h-6 items-start px-2.5 pt-1">
              <Bone className="h-2" style={{ width: w }} />
            </div>
          ))}
        </div>
      </div>
      <div className="min-h-0 flex-1">
        <TabBody tab={tab} />
      </div>
    </Busy>
  );
}

function TabBody({ tab }: { tab?: string }) {
  if (tab === "console" || tab === undefined) return <ConsoleSkeleton bare />;
  if (tab === "files") return <FilesSkeleton bare />;
  if (tab === "backups") return <BackupsSkeleton bare />;
  return <SectionTabSkeleton bare />;
}

/** The backups tab (routes/server/backups): the last backup and its actions, then where
 *  copies are kept. */
export function BackupsSkeleton({ bare }: { bare?: boolean }) {
  return (
    <Busy
      label="Loading the backups"
      bare={bare}
      className="mx-auto flex max-w-5xl flex-col gap-8 p-6"
    >
      <div className="overflow-hidden rounded-xl border bg-card">
        <div className="flex flex-wrap items-center gap-5 p-5">
          <Bone className="size-12 rounded-lg" />
          <div className="flex min-h-[5.5rem] min-w-0 flex-1 flex-col justify-center gap-2.5">
            <Bone className="h-2.5 w-24" />
            <Bone className="h-5 w-32" />
            <Bone className="h-3 w-80 max-w-full" />
          </div>
          <div className="flex shrink-0 items-center gap-1.5">
            <Bone className="h-7 w-24 rounded-md" />
            <Bone className="h-7 w-32 rounded-md" />
          </div>
        </div>
        <div className="flex h-[3.8125rem] items-center gap-4 border-t px-5">
          <Bone className="size-4 rounded-[0.25rem]" />
          <div className="flex min-w-0 flex-1 flex-col gap-2">
            <Bone className="h-3 w-36" />
            <Bone className="h-2.5 w-72 max-w-full" />
          </div>
          <Bone className="h-[1.125rem] w-8 rounded-full" />
        </div>
      </div>
      <div className="flex flex-col gap-3">
        <div className="flex h-[2.875rem] flex-col justify-center gap-2.5">
          <Bone className="h-3.5 w-48" />
          <Bone className="h-3 w-72 max-w-full" />
        </div>
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
          {[0, 1, 2].map((i) => (
            <div
              key={i}
              className="flex h-[9.625rem] flex-col gap-3 rounded-lg border bg-card p-4 lg:h-[10.625rem]"
            >
              <Bone className="h-3 w-28" />
              <Bone className="h-3 w-20" />
              <Bone className="h-2.5" style={{ width: WIDE[i] }} />
              <Bone className="h-2.5" style={{ width: NARROW[i + 2] }} />
            </div>
          ))}
        </div>
      </div>
    </Busy>
  );
}

/** A server tab's code or data on its way: the shape of that tab. */
export function TabSkeleton({ tab }: { tab: string }) {
  if (tab === "console") return <ConsoleSkeleton />;
  if (tab === "files") return <FilesSkeleton />;
  if (tab === "backups") return <BackupsSkeleton />;
  return <SectionTabSkeleton label={`Loading ${tab}`} />;
}

/** Most tabs: a heading with what the tab is for and its action, then a list. */
function SectionTabSkeleton({ label, bare }: { label?: string; bare?: boolean }) {
  return (
    <Busy label={label} bare={bare} className="mx-auto flex max-w-5xl flex-col gap-3 p-6">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div className="flex min-w-0 flex-1 flex-col gap-2.5 pb-0.5">
          <Bone className="h-3.5 w-28" />
          <Bone className="h-3 w-96 max-w-full" />
        </div>
        <Bone className="h-8 w-32 rounded-md" />
      </div>
      <ListSkeleton bare />
    </Busy>
  );
}
