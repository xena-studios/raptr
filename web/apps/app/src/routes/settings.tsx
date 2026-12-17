// Settings, in groups with a page each (`?settings=<id>`): the app (how Raptr starts and
// behaves, the look, alerts, backups, machines), your tools (editors, AI tools,
// containers), the Raptr Cloud account (profile, sign-in and security, devices), teams
// (overview, members, invites, roles and access, API tokens, the audit log), and help.
import type { AiToolsListResult, SettingsSetParams } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import {
  Archive,
  Bell,
  Bot,
  Box,
  Check,
  CircleUser,
  Cloud,
  CloudCog,
  Contact,
  Copy,
  HardDrive,
  Info,
  KeyRound,
  Lock,
  Mail,
  Monitor,
  MonitorSmartphone,
  Palette,
  ScrollText,
  Search,
  Server,
  ShieldCheck,
  Sparkles,
  Stethoscope,
  Users,
  Wrench,
  X,
} from "lucide-react";
import { type ComponentType, useRef, useState } from "react";
import {
  CloudSignedOut,
  DevicesSettings,
  ProfileSettings,
  SecuritySettings,
} from "@/components/account";
import { useInstallUpdate } from "@/components/app-update";
import { CloudUrl, PreferSetting } from "@/components/cloud";
import { useConfirm } from "@/components/confirm";
import { type Destination, DestinationDialog } from "@/components/destination-dialog";
import { Empty, Failed, Loading } from "@/components/empty";
import { Field, Rows, Select, SwitchRow } from "@/components/form";
import { LinkThisComputer } from "@/components/link-computer";
import { Logo } from "@/components/logo";
import { MachinesSettings } from "@/components/machines";
import {
  TeamAccess,
  TeamAudit,
  TeamInvites,
  TeamMembers,
  TeamOverview,
  TeamTokens,
} from "@/components/orgs";
import { Section } from "@/components/page";
import { RemoveRaptr } from "@/components/remove-raptr";
import { StorageSettings } from "@/components/storage-settings";
import { Tip } from "@/components/tip";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import { cloudQ, useCloudMe } from "@/lib/cloud";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { copyText } from "@/lib/hooks";
import { q, queryClient } from "@/lib/queries";
import { inDesktop, raptr, usingFake, webBuild } from "@/lib/raptr";
import { openSettings } from "@/lib/settings-modal";
import { runs, teamQ, useCurrentOrg, usesTeams } from "@/lib/teams";
import { applyTheme, type ThemeChoice, type ThemeStyle } from "@/lib/theme";
import { appUpdateQuery } from "@/lib/updates";
import { useAction } from "@/lib/use-action";

type AppSettings = Record<string, unknown>;

interface SectionInfo {
  id: string;
  label: string;
  icon: ComponentType<{ className?: string }>;
  group: string;
  /** Other words it's found by in the search. */
  also?: string;
}

const APP: SectionInfo[] = [
  { id: "general", label: "General", icon: Monitor, group: "App", also: "updates startup" },
  { id: "appearance", label: "Appearance", icon: Palette, group: "App", also: "theme text size" },
  { id: "alerts", label: "Alerts", icon: Bell, group: "App", also: "notifications" },
  { id: "backups", label: "Backups", icon: Archive, group: "App", also: "destinations" },
  {
    id: "storage",
    label: "Storage",
    icon: HardDrive,
    group: "App",
    also: "data folder external drive disk servers folder",
  },
  {
    id: "machines",
    label: "Machines",
    icon: Server,
    group: "App",
    also: "ssh link this computer cloud",
  },
  { id: "tools", label: "Editors & terminals", icon: Wrench, group: "Your tools" },
  { id: "ai", label: "AI tools", icon: Sparkles, group: "Your tools", also: "mcp" },
  { id: "containers", label: "Containers", icon: Box, group: "Your tools", also: "docker" },
];
const SIGNED_OUT: SectionInfo[] = [
  { id: "cloud", label: "Raptr Cloud", icon: CloudCog, group: "Account", also: "sign in" },
];
const ACCOUNT: SectionInfo[] = [
  { id: "profile", label: "Profile", icon: CircleUser, group: "Account", also: "name picture" },
  {
    id: "security",
    label: "Sign-in & security",
    icon: ShieldCheck,
    group: "Account",
    also: "email passkey github google discord two-factor 2fa recovery",
  },
  { id: "devices", label: "Devices", icon: MonitorSmartphone, group: "Account" },
];
const TEAM_ALL: (SectionInfo & { admin?: boolean })[] = [
  { id: "team", label: "Overview", icon: Users, group: "Teams", also: "organisation" },
  { id: "members", label: "Members", icon: Contact, group: "Teams", also: "people roles" },
  { id: "invites", label: "Invites", icon: Mail, group: "Teams", admin: true },
  { id: "access", label: "Roles & access", icon: KeyRound, group: "Teams", also: "grants" },
  {
    id: "tokens",
    label: "API tokens",
    icon: Bot,
    group: "Teams",
    admin: true,
    also: "service accounts",
  },
  { id: "audit", label: "Audit log", icon: ScrollText, group: "Teams", admin: true },
];
const HELP: SectionInfo[] = [
  { id: "checks", label: "Checks", icon: Stethoscope, group: "Help" },
  { id: "about", label: "About", icon: Info, group: "Help" },
];
const ACCOUNT_IDS = new Set(["cloud", ...ACCOUNT.map((x) => x.id), ...TEAM_ALL.map((x) => x.id)]);

/** The sections there are right now: the account's once signed in, and the team pages
 *  once there's a team (the ones for owners and admins only to them). The web app has no
 *  engine of its own: only its look, the account and teams. */
function useSections(): { list: SectionInfo[]; known: boolean } {
  const me = useQuery(cloudQ.me(), queryClient);
  const orgs = useQuery({ ...teamQ.orgs(), enabled: Boolean(me.data) }, queryClient).data;
  const org = useCurrentOrg(orgs);
  const team = !me.data
    ? []
    : !usesTeams(orgs)
      ? [{ ...(TEAM_ALL[0] as SectionInfo), label: "Teams" }]
      : TEAM_ALL.filter((x) => !x.admin || runs(org?.role));
  const app = webBuild ? APP.filter((x) => x.id === "appearance") : APP;
  return {
    list: [...app, ...(me.data ? ACCOUNT : SIGNED_OUT), ...team, ...(webBuild ? [] : HELP)],
    known: !me.isPending,
  };
}

/** The settings popup's insides (components/settings-modal.tsx draws the frame): the
 *  sections on the left (a picker at the top on a phone), the chosen one on the right. */
export function SettingsPanel({ section, onClose }: { section: string; onClose: () => void }) {
  const settings = useQuery(q.settings());
  const [find, setFind] = useState("");
  const { list: sections, known } = useSections();
  const signedIn = !sections.some((x) => x.id === "cloud");
  // Old and signed-out addresses land on what's there: `cloud` is the profile once signed
  // in, and the account's pages are signing in while signed out.
  const wanted =
    section === "cloud" && signedIn
      ? "profile"
      : !signedIn && ACCOUNT_IDS.has(section)
        ? "cloud"
        : section;
  const current =
    sections.find((s) => s.id === wanted) ??
    (!known && ACCOUNT_IDS.has(wanted)
      ? undefined
      : webBuild
        ? sections.find((s) => ACCOUNT_IDS.has(s.id))
        : sections[0]);
  const needle = find.trim().toLowerCase();
  const shown = sections.filter(
    (s) =>
      !needle ||
      s.label.toLowerCase().includes(needle) ||
      s.group.toLowerCase().includes(needle) ||
      Boolean(s.also?.includes(needle)),
  );
  const groups = [...new Set(shown.map((s) => s.group))];
  return (
    <div className="flex h-full min-h-0">
      <nav
        aria-label="Settings"
        className="flex w-56 shrink-0 flex-col gap-3 overflow-y-auto border-r border-sidebar-border bg-sidebar p-2 pt-3 text-sidebar-foreground max-md:hidden"
      >
        <label className="flex h-8 shrink-0 items-center gap-2 rounded-sm px-2 text-sm text-sidebar-muted focus-within:bg-sidebar-row-hover focus-within:ring-1 focus-within:ring-ring/60 focus-within:ring-inset hover:bg-sidebar-row-hover">
          <Search className="size-4 shrink-0" />
          <input
            value={find}
            onChange={(e) => setFind(e.target.value)}
            placeholder="Search settings"
            aria-label="Search settings"
            className="min-w-0 flex-1 bg-transparent text-sidebar-foreground outline-none placeholder:text-sidebar-muted"
          />
        </label>
        {groups.map((g) => (
          <div key={g} className="flex flex-col gap-px">
            <p aria-hidden="true" className="kicker px-2.5 pb-1">
              {g}
            </p>
            {shown
              .filter((s) => s.group === g)
              .map((s) => (
                <button
                  key={s.id}
                  type="button"
                  onClick={() => openSettings(s.id)}
                  aria-current={s.id === current?.id ? "page" : undefined}
                  className={cn(
                    "flex h-8 items-center gap-2.5 rounded-sm px-2.5 text-left text-sm text-sidebar-muted transition-colors duration-150 hover:bg-sidebar-row-hover hover:text-sidebar-foreground",
                    s.id === current?.id && "bg-brand-wash! font-medium text-sidebar-foreground",
                  )}
                >
                  <s.icon className="size-4 shrink-0" />
                  <span className="truncate">{s.label}</span>
                </button>
              ))}
          </div>
        ))}
        {shown.length === 0 && (
          <p className="px-2 text-xs text-sidebar-muted">Nothing matches “{find.trim()}”.</p>
        )}
      </nav>
      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex h-12 shrink-0 items-center gap-3 border-b ps-5 pe-2 max-md:ps-3">
          <h1 className="min-w-0 flex-1 truncate text-sm max-md:sr-only">
            <span className="text-muted-foreground">Settings</span>
            <span className="px-1.5 text-muted-foreground/60">/</span>
            <span className="font-medium">{current?.label}</span>
          </h1>
          <div className="min-w-0 flex-1 md:hidden">
            <Select
              aria-label="Settings section"
              value={current?.id ?? ""}
              onChange={(e) => openSettings(e.target.value)}
              className="h-8 w-full max-w-72 font-medium"
            >
              {[...new Set(sections.map((s) => s.group))].map((g) => (
                <optgroup key={g} label={g}>
                  {sections
                    .filter((s) => s.group === g)
                    .map((s) => (
                      <option key={s.id} value={s.id}>
                        {s.label}
                      </option>
                    ))}
                </optgroup>
              ))}
            </Select>
          </div>
          <Tip label="Close (Esc)">
            <Button variant="ghost" size="icon-sm" aria-label="Close settings" onClick={onClose}>
              <X />
            </Button>
          </Tip>
        </header>
        <div className="min-h-0 flex-1 overflow-y-auto">
          <div className="flex max-w-3xl flex-col gap-8 px-6 pt-6 pb-12 max-md:px-4">
            {settings.isPending && <Loading />}
            {settings.isError && (
              <Failed error={settings.error} retry={() => void settings.refetch()} />
            )}
            {settings.data && !current && <Loading />}
            {settings.data && current && (
              <Body
                key={current.id}
                section={current.id}
                s={settings.data.settings}
                dataDir={settings.data.data_dir}
              />
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

function useSet() {
  return useAction({
    run: (change: SettingsSetParams) => raptr.call("settings_set", change),
    failed: "Couldn't change it",
    onDone: (r) => queryClient.setQueryData(q.settings().queryKey, r),
  });
}

function Body({ section, s, dataDir }: { section: string; s: AppSettings; dataDir: string }) {
  switch (section) {
    case "appearance":
      return <Appearance s={s} />;
    case "containers":
      return <Containers s={s} />;
    case "tools":
      return <Tools s={s} />;
    case "ai":
      return <AiTools s={s} />;
    case "alerts":
      return <Alerts s={s} />;
    case "backups":
      return <Backups />;
    case "storage":
      return <StorageSettings />;
    case "machines":
      return <MachinesPage />;
    case "cloud":
      return <CloudSignedOut />;
    case "profile":
      return <ProfileSettings />;
    case "security":
      return <SecuritySettings />;
    case "devices":
      return <DevicesSettings />;
    case "team":
      return <TeamOverview />;
    case "members":
      return <TeamMembers />;
    case "invites":
      return <TeamInvites />;
    case "access":
      return <TeamAccess />;
    case "tokens":
      return <TeamTokens />;
    case "audit":
      return <TeamAudit />;
    case "checks":
      return <Checks />;
    case "about":
      return <About dataDir={dataDir} />;
    default:
      return <General s={s} />;
  }
}

/** Machines: other machines over SSH, and (signed in to Raptr Cloud) linking this one. */
function MachinesPage() {
  const me = useCloudMe();
  return (
    <>
      <MachinesSettings />
      {me && <LinkThisComputer />}
      {me && <PreferSetting />}
      <CloudUrl />
    </>
  );
}

function General({ s }: { s: AppSettings }) {
  const set = useSet();
  return (
    <>
      <Section title="Starting and closing">
        <Rows>
          <SwitchRow
            label="Open Raptr when you log in"
            help="It opens in the menu bar, and starts the servers set to start with it."
            checked={Boolean(s.open_at_login)}
            onChange={(on) => set.mutate({ open_at_login: on })}
          />
          <SwitchRow
            label="Keep running when the window closes"
            help="Servers keep going, and Raptr waits in the menu bar (the notification area on Windows). Off, closing the window quits."
            checked={Boolean(s.keep_running_in_menu_bar)}
            onChange={(on) => set.mutate({ keep_running_in_menu_bar: on })}
          />
          <SwitchRow
            label="Keep the computer awake while a server runs"
            help="So players aren't dropped when the computer would sleep. The screen can still turn off."
            checked={Boolean(s.keep_awake)}
            onChange={(on) => set.mutate({ keep_awake: on })}
          />
          <SwitchRow
            label="Notifications"
            help="When a server crashes or fails to install, and when one is ready while Raptr is in the background."
            checked={Boolean(s.notifications)}
            onChange={(on) => set.mutate({ notifications: on })}
          />
        </Rows>
      </Section>
      <Section title="Updates">
        <Rows>
          <SwitchRow
            label="Check for new versions of Raptr"
            help="One request to GitHub at start and twice a day. Nothing about you is sent."
            checked={Boolean(s.check_for_updates)}
            onChange={(on) => set.mutate({ check_for_updates: on })}
          />
          <UpdateNow />
          <div className="flex items-center justify-between gap-4 py-3">
            <span>
              <span className="block text-sm font-medium">Channel</span>
              <span className="block text-xs text-muted-foreground">
                Betas get new things first, and sometimes new bugs.
              </span>
            </span>
            <Select
              className="w-36"
              aria-label="Update channel"
              value={String(s.update_channel ?? "stable")}
              onChange={(e) =>
                set.mutate(
                  { update_channel: e.target.value },
                  // Another channel offers other versions: ask again.
                  {
                    onSuccess: () =>
                      void queryClient.invalidateQueries({ queryKey: appUpdateQuery.queryKey }),
                  },
                )
              }
            >
              <option value="stable">Stable</option>
              <option value="beta">Beta</option>
            </Select>
          </div>
        </Rows>
      </Section>
      <Section title="Internet address">
        <Rows>
          <SwitchRow
            label="Look up this network's internet address"
            help="For databases open to the internet, to show the address other computers use. Raptr asks api.ipify.org, icanhazip.com, ifconfig.me and Cloudflare in turn, until two agree. Nothing about you is sent."
            checked={s.look_up_internet_address !== false}
            onChange={(on) => set.mutate({ look_up_internet_address: on })}
          />
        </Rows>
      </Section>
    </>
  );
}

function UpdateNow() {
  const update = useQuery({ ...appUpdateQuery, enabled: false });
  const { install, busy, status } = useInstallUpdate();
  if (!inDesktop) {
    return <p className="py-3 text-sm text-muted-foreground">Updates are for the desktop app.</p>;
  }
  return (
    <div className="flex items-center gap-4 py-3">
      <span className="flex-1 text-sm">
        {update.isFetching ? (
          "Checking…"
        ) : update.isError ? (
          <span className="text-danger">{message(update.error)}</span>
        ) : update.data ? (
          `Raptr ${update.data.version} is out (you have ${update.data.current}).`
        ) : update.isFetched ? (
          "Raptr is up to date."
        ) : null}
      </span>
      {update.data ? (
        <Button size="sm" onClick={() => update.data && void install(update.data)} disabled={busy}>
          {busy ? status : "Update and restart"}
        </Button>
      ) : (
        <Button
          size="sm"
          variant="outline"
          onClick={() => void update.refetch()}
          disabled={update.isFetching}
        >
          Check now
        </Button>
      )}
    </div>
  );
}

function Choice<T extends string>({
  value,
  options,
  onChange,
  label,
}: {
  value: T;
  options: { id: T; label: string; hint?: string }[];
  onChange: (v: T) => void;
  label: string;
}) {
  return (
    <fieldset aria-label={label} className="m-0 grid grid-cols-3 gap-2 border-0 p-0">
      {options.map((o) => (
        <button
          key={o.id}
          type="button"
          aria-pressed={value === o.id}
          onClick={() => onChange(o.id)}
          className={cn(
            "flex flex-col items-start gap-0.5 rounded-lg border p-3 text-left transition-colors",
            value === o.id ? "border-brand/70 bg-brand-wash" : "bg-card hover:border-foreground/30",
          )}
        >
          <span className="text-sm font-medium">{o.label}</span>
          {o.hint && <span className="text-xs text-muted-foreground">{o.hint}</span>}
        </button>
      ))}
    </fieldset>
  );
}

function Appearance({ s }: { s: AppSettings }) {
  const set = useSet();
  const theme = String(s.theme ?? "system") as ThemeChoice;
  const style = String(s.theme_style ?? "standard") as ThemeStyle;
  const size = Number(s.text_size ?? 16);
  const sizeTimer = useRef<number | undefined>(undefined);
  const [draftSize, setDraftSize] = useState<number | null>(null);
  const shownSize = draftSize ?? size;
  // Show the change at once; the save follows (the slider's once it rests).
  const change = (c: { theme?: ThemeChoice; theme_style?: ThemeStyle; text_size?: number }) => {
    applyTheme(c.theme ?? theme, c.theme_style ?? style, c.text_size ?? shownSize);
    if (c.text_size === undefined) {
      set.mutate(c);
      return;
    }
    setDraftSize(c.text_size);
    window.clearTimeout(sizeTimer.current);
    sizeTimer.current = window.setTimeout(() => {
      set.mutate({ text_size: c.text_size }, { onSettled: () => setDraftSize(null) });
    }, 300);
  };
  return (
    <>
      <Section title="Theme">
        <Choice
          label="Theme"
          value={theme}
          onChange={(v) => change({ theme: v })}
          options={[
            { id: "system", label: "System", hint: "Follows your computer" },
            { id: "light", label: "Daylight", hint: "Light" },
            { id: "dark", label: "Console", hint: "Dark" },
          ]}
        />
      </Section>
      <Section title="Style">
        <Choice
          label="Style"
          value={style}
          onChange={(v) => change({ theme_style: v })}
          options={[
            { id: "standard", label: "Standard" },
            { id: "high-contrast", label: "High contrast", hint: "Stronger text and lines" },
            { id: "calm", label: "Calm", hint: "Greys, quieter red" },
          ]}
        />
      </Section>
      <Section title="Text size">
        <div className="flex items-center gap-4 rounded-lg border bg-card p-4">
          <span className="text-xs">A</span>
          <input
            type="range"
            min={12}
            max={24}
            step={1}
            value={shownSize}
            onChange={(e) => change({ text_size: Number(e.target.value) })}
            className="flex-1 accent-[var(--raptr-accent)]"
            aria-label="Text size"
          />
          <span className="text-lg">A</span>
          <span className="w-12 text-right font-mono text-xs text-muted-foreground">
            {shownSize}pt
          </span>
        </div>
      </Section>
    </>
  );
}

/** Where backups can be copied, for every server: add, change and remove destinations. */
function Backups() {
  const list = useQuery(q.destinations());
  const servers = useQuery(q.servers());
  const { confirm } = useConfirm();
  const [editing, setEditing] = useState<Destination | null>(null);
  const [adding, setAdding] = useState(false);
  const remove = useAction({
    run: (v: { id: string; delete_backups: boolean }) =>
      raptr.call("backup_destination_delete", { ...v, confirm: true }),
    done: (r) => r.message,
    failed: "Couldn't remove it",
    onDone: () => {
      void queryClient.invalidateQueries({ queryKey: ["destinations"] });
      void queryClient.invalidateQueries({ queryKey: ["backups"] });
    },
  });
  const nameOf = (id: string) => servers.data?.find((x) => x.id === id)?.name ?? id;
  return (
    <>
      <Section
        title="Destinations"
        description="Places backups are copied to, away from this computer: an external drive, a NAS, or S3 storage such as Backblaze B2 or Cloudflare R2. Each server chooses which to use in its Backups tab."
        actions={
          <Button size="sm" onClick={() => setAdding(true)}>
            Add a destination
          </Button>
        }
      >
        {list.isPending && <Loading />}
        {list.isError && <Failed error={list.error} retry={() => void list.refetch()} />}
        {list.data?.length === 0 && (
          <Empty icon={Cloud} title="No destinations yet">
            Backups stay on this computer. Add a destination so a copy survives this computer
            failing or being lost.
          </Empty>
        )}
        {!!list.data?.length && (
          <ul className="divide-y rounded-lg border bg-card">
            {list.data.map((d) => (
              <li key={d.id} className="flex items-center gap-3 px-4 py-3">
                {d.kind === "folder" ? (
                  <HardDrive className="size-4 shrink-0 text-muted-foreground" />
                ) : (
                  <Cloud className="size-4 shrink-0 text-muted-foreground" />
                )}
                <span className="min-w-0 flex-1">
                  <span className="flex items-center gap-1.5 text-sm font-medium">
                    {d.name}
                    {d.encrypted && (
                      <Lock className="size-3 text-muted-foreground" aria-label="Encrypted" />
                    )}
                  </span>
                  <span className="block truncate font-mono text-xs text-muted-foreground">
                    {d.kind === "folder"
                      ? d.folder
                      : `${d.s3?.bucket}/${d.s3?.prefix} · ${d.s3?.endpoint.replace(/^https?:\/\//, "")}`}
                  </span>
                  <span className="block text-xs text-muted-foreground">
                    {d.servers.length
                      ? `Used by ${d.servers.map(nameOf).join(", ")}`
                      : "No server copies here yet"}
                  </span>
                </span>
                <Button variant="ghost" size="sm" onClick={() => setEditing(d)}>
                  Change
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  className="text-danger-text hover:text-danger-text"
                  onClick={async () => {
                    const keep = await confirm({
                      title: `Remove ${d.name}?`,
                      description:
                        "Servers stop copying their backups there. The backups already there stay, so you can add it again later.",
                      confirm: "Remove",
                      destructive: true,
                    });
                    if (keep) remove.mutate({ id: d.id, delete_backups: false });
                  }}
                >
                  Remove
                </Button>
              </li>
            ))}
          </ul>
        )}
      </Section>
      <DestinationDialog
        open={adding || editing !== null}
        editing={editing}
        onClose={() => {
          setAdding(false);
          setEditing(null);
        }}
      />
    </>
  );
}

function Containers({ s }: { s: AppSettings }) {
  const set = useSet();
  const engines = useQuery(q.engines());
  return (
    <>
      <Section
        title="Where servers run"
        description="Most servers run on this computer directly. Some run in a container: an isolated box with everything they need."
      >
        <Rows>
          <SwitchRow
            label="Prefer containers"
            help="For servers that can run either way, Automatic picks a container. You can still choose for each new server, under Advanced when you make it."
            checked={Boolean(s.prefer_containers)}
            onChange={(on) => set.mutate({ prefer_containers: on })}
          />
        </Rows>
      </Section>
      <Section
        title="Container engine"
        description="Raptr works with Docker Desktop, Docker Engine, OrbStack, Colima, Rancher Desktop and Podman."
        actions={
          <Button variant="ghost" size="sm" onClick={() => void engines.refetch()}>
            Look again
          </Button>
        }
      >
        {engines.isPending && <Loading label="Looking" />}
        {engines.data && engines.data.engines.length === 0 && (
          <Empty icon={Box} title="No container engine answers">
            {engines.data.problem ??
              "Install one (OrbStack or Docker Desktop on a Mac, Docker or Podman on Linux) to run container servers."}
          </Empty>
        )}
        {!!engines.data?.engines.length && (
          <ul className="divide-y rounded-lg border bg-card">
            {engines.data.engines.map((e) => (
              <li key={e.id} className="flex items-center gap-3 px-4 py-3">
                <Box className="size-4 text-muted-foreground" />
                <span className="flex-1 text-sm">
                  {e.name}{" "}
                  <span className="font-mono text-xs text-muted-foreground">{e.version}</span>
                </span>
                {e.in_use ? (
                  <Badge variant="ok">
                    <Check /> in use
                  </Badge>
                ) : (
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() =>
                      set.mutate(
                        { container_engine: e.id },
                        { onSuccess: () => void engines.refetch() },
                      )
                    }
                  >
                    Use this one
                  </Button>
                )}
              </li>
            ))}
          </ul>
        )}
        {Boolean(s.container_engine) && (
          <Button
            variant="ghost"
            size="sm"
            className="self-start"
            onClick={() =>
              set.mutate({ container_engine: "" }, { onSuccess: () => void engines.refetch() })
            }
          >
            Use whichever answers first
          </Button>
        )}
      </Section>
    </>
  );
}

function ToolSelect({
  label,
  help,
  value,
  options,
  onChange,
}: {
  label: string;
  help: string;
  value: string;
  options: { id: string; name: string; installed: boolean }[];
  onChange: (id: string) => void;
}) {
  const installed = options.filter((o) => o.installed);
  return (
    <Field label={label} help={help}>
      <Select value={value} onChange={(e) => onChange(e.target.value)} aria-label={label}>
        <option value="">Automatic{installed[0] ? ` (${installed[0].name})` : ""}</option>
        {installed.map((o) => (
          <option key={o.id} value={o.id}>
            {o.name}
          </option>
        ))}
        {options.length > installed.length && (
          <optgroup label="Not installed">
            {options
              .filter((o) => !o.installed)
              .map((o) => (
                <option key={o.id} value={o.id} disabled>
                  {o.name}
                </option>
              ))}
          </optgroup>
        )}
      </Select>
    </Field>
  );
}

function Tools({ s }: { s: AppSettings }) {
  const set = useSet();
  const tools = useQuery(q.tools());
  if (tools.isPending) return <Loading label="Looking for tools" />;
  if (tools.isError) return <Failed error={tools.error} retry={() => void tools.refetch()} />;
  const t = tools.data;
  return (
    <div className="flex flex-col gap-5 rounded-lg border bg-card p-4">
      <ToolSelect
        label="Code editor"
        help="What “Open in your editor” uses for server files and folders."
        value={String(s.preferred_editor ?? "")}
        options={t.editors}
        onChange={(id) => set.mutate({ preferred_editor: id })}
      />
      <ToolSelect
        label="Terminal"
        help="What “Open a terminal here” and Ask AI open."
        value={String(s.preferred_terminal ?? "")}
        options={t.terminals}
        onChange={(id) => set.mutate({ preferred_terminal: id })}
      />
      <ToolSelect
        label="AI assistant"
        help="What Ask AI opens, in the server's folder with its log: Claude Code, Codex, Gemini CLI or another installed one."
        value={String(s.preferred_assistant ?? "")}
        options={t.assistants}
        onChange={(id) => set.mutate({ preferred_assistant: id })}
      />
    </div>
  );
}

/** The MCP tool groups AI tools can get besides core (`raptr mcp --tools`). */
const MCP_GROUPS = [
  [
    "games",
    "Worlds and game mods",
    "Minecraft worlds, and other games' worlds, mods and Steam Workshop items.",
  ],
  ["databases", "Databases", "Database hosts and databases: tables, queries, users and backups."],
  ["blueprints", "Blueprints", "Servers described in Git."],
  ["network", "Network and sharing", "Addresses, reachability checks, UPnP and playit.gg sharing."],
  [
    "advanced",
    "Everything else",
    "More file and backup tools, backup destinations, imports, game versions and activity.",
  ],
] as const;

function AiTools({ s }: { s: AppSettings }) {
  const tools = useQuery(q.aiTools());
  const set = useSet();
  const groups = Array.isArray(s.mcp_tools) ? (s.mcp_tools as string[]) : [];
  const turn = (group: string, on: boolean) =>
    set.mutate(
      { mcp_tools: on ? [...groups, group] : groups.filter((g) => g !== group) },
      { onSuccess: () => void queryClient.invalidateQueries({ queryKey: ["ai-tools"] }) },
    );
  const setup = useAction({
    run: (tool: string) => raptr.call("ai_tool_setup", { tool }),
    done: (r) => r.message,
    failed: "Couldn't set it up",
    refresh: [["ai-tools"]],
  });
  return (
    <Section
      title="Connect AI tools"
      description="AI tools on this computer can see and run your servers: ask Claude Code, Codex, Gemini CLI, Cursor or others to start a server, read a crash or install a plugin. They connect through MCP, a standard way for AI tools to use apps. Destructive actions always ask you first. Nothing leaves your computer."
    >
      {tools.isPending && <Loading label="Looking for AI tools" />}
      {tools.isError && <Failed error={tools.error} retry={() => void tools.refetch()} />}
      <ul className="flex flex-col gap-2">
        {tools.data?.map((t) => (
          <AiToolRow
            key={t.id}
            t={t}
            busy={setup.isPending && setup.variables === t.id}
            onSetUp={() => setup.mutate(t.id)}
          />
        ))}
      </ul>
      <div className="mt-6 flex flex-col gap-2">
        <h3 className="text-sm font-medium">What they can use</h3>
        <p className="text-xs text-pretty text-muted-foreground">
          The core tools are always on: servers, the console, files, players, add-ons, backups,
          schedules and crash help. Some AI tools only take so many tools, so turn on the groups you
          use. Then update the AI tools you set up before.
        </p>
        <Rows>
          {MCP_GROUPS.map(([id, label, help]) => (
            <SwitchRow
              key={id}
              label={label}
              help={help}
              checked={groups.includes(id)}
              disabled={set.isPending}
              onChange={(on) => turn(id, on)}
            />
          ))}
        </Rows>
      </div>
    </Section>
  );
}

function AiToolRow({
  t,
  busy,
  onSetUp,
}: {
  t: AiToolsListResult[number];
  busy: boolean;
  onSetUp: () => void;
}) {
  const [show, setShow] = useState(false);
  return (
    <li className="rounded-lg border bg-card p-3">
      <div className="flex items-center gap-3">
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-2 text-sm font-medium">
            {t.name}
            {t.registered && t.outdated ? (
              <Badge variant="secondary">needs an update</Badge>
            ) : t.registered ? (
              <Badge variant="ok">
                <Check /> connected
              </Badge>
            ) : t.installed ? (
              <Badge variant="secondary">not set up</Badge>
            ) : (
              <Badge variant="outline">not installed</Badge>
            )}
          </span>
          {t.note && <span className="block text-xs text-muted-foreground">{t.note}</span>}
        </span>
        <Button variant="ghost" size="sm" onClick={() => setShow(!show)}>
          {show ? "Hide setup steps" : "Show setup steps"}
        </Button>
        {(!t.registered || t.outdated) && t.can_set_up && (
          <Button size="sm" onClick={onSetUp} disabled={busy}>
            {busy ? "Setting up…" : t.registered ? "Update" : "Set up"}
          </Button>
        )}
      </div>
      {show && (
        <div className="mt-3 flex flex-col gap-2">
          {t.config && (
            <p className="font-mono text-xs text-muted-foreground selectable">{t.config}</p>
          )}
          <div className="relative">
            <pre className="overflow-x-auto rounded-md bg-terminal p-3 pr-10 font-mono text-xs text-terminal-text selectable">
              {t.snippet}
            </pre>
            <Button
              variant="ghost"
              size="icon-xs"
              className="absolute top-2 right-2 text-terminal-dim hover:bg-white/10"
              aria-label="Copy"
              onClick={() => void copyText(t.snippet)}
            >
              <Copy />
            </Button>
          </div>
        </div>
      )}
    </li>
  );
}

/** The database hosts' alerts, each with its own switch (all on unless turned off). */
const DB_ALERTS = [
  ["webhook_db_down", "When one stops by itself"],
  ["webhook_db_disk", "When the disk its data is on is nearly full"],
  ["webhook_db_connections", "When its connections stay near the most it takes"],
  ["webhook_db_backups", "When a scheduled backup fails"],
] as const;

function Alerts({ s }: { s: AppSettings }) {
  const set = useSet();
  const has = s.webhook_url != null;
  const [url, setUrl] = useState("");
  return (
    <Section
      title="Discord or Slack"
      description="Raptr posts to a webhook when a server crashes or a database host needs a look, so you hear about it away from the computer."
    >
      <div className="flex flex-col gap-4 rounded-lg border bg-card p-4">
        <Field
          label="Webhook address"
          htmlFor="webhook"
          help={
            has
              ? "A webhook is set. Enter a new one to replace it."
              : "In Discord: Server Settings → Integrations → Webhooks → Copy Webhook URL."
          }
        >
          <form
            className="flex gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              set.mutate(
                { webhook_url: url.trim() },
                {
                  onSuccess: () => {
                    setUrl("");
                    toast.success("Saved the webhook");
                  },
                },
              );
            }}
          >
            <Input
              id="webhook"
              type="url"
              placeholder={has ? "•••••••• (set)" : "https://discord.com/api/webhooks/…"}
              value={url}
              onChange={(e) => setUrl(e.target.value)}
              className="font-mono text-xs"
            />
            <Button type="submit" variant="outline" disabled={!url.trim().startsWith("https://")}>
              Save
            </Button>
            {has && (
              <Button type="button" variant="ghost" onClick={() => set.mutate({ webhook_url: "" })}>
                Remove
              </Button>
            )}
          </form>
        </Field>
        <SwitchRow
          label="Also when servers start and stop"
          checked={Boolean(s.webhook_power_events)}
          disabled={!has}
          onChange={(on) => set.mutate({ webhook_power_events: on })}
        />
        <p className="pt-2 text-sm font-medium">Database hosts</p>
        {DB_ALERTS.map(([key, label]) => (
          <SwitchRow
            key={key}
            label={label}
            checked={s[key] !== false}
            disabled={!has}
            onChange={(on) => set.mutate({ [key]: on })}
          />
        ))}
      </div>
    </Section>
  );
}

function Checks() {
  const doctor = useQuery({ ...q.doctor(), staleTime: 0 });
  const tone = { ok: "text-ok", warn: "text-warn", fail: "text-danger" } as Record<string, string>;
  return (
    <Section
      title="What could get in the way"
      description="Raptr checks containers, Java, the router, ports and disk space. Nothing here changes anything."
      actions={
        <Button
          variant="outline"
          size="sm"
          onClick={() => void doctor.refetch()}
          disabled={doctor.isFetching}
        >
          {doctor.isFetching ? "Checking…" : "Check again"}
        </Button>
      }
    >
      {doctor.isPending && <Loading label="Checking" />}
      {doctor.isError && <Failed error={doctor.error} retry={() => void doctor.refetch()} />}
      <ul className="divide-y rounded-lg border bg-card">
        {doctor.data?.map((c) => (
          <li key={c.title} className="flex gap-3 px-4 py-3">
            <span
              className={cn(
                "w-10 shrink-0 font-mono text-[0.6875rem] tracking-wider uppercase",
                tone[c.status],
              )}
            >
              {c.status}
            </span>
            <span className="min-w-0 flex-1">
              <span className="block text-sm font-medium">{c.title}</span>
              <span className="block text-sm text-muted-foreground selectable">{c.detail}</span>
              {c.fix && <span className="mt-1 block text-sm">{c.fix}</span>}
            </span>
          </li>
        ))}
      </ul>
    </Section>
  );
}

function About({ dataDir }: { dataDir: string }) {
  const hello = useQuery(q.hello()).data;
  return (
    <div className="flex flex-col gap-6">
      <div className="flex items-center gap-4 rounded-lg border bg-card p-5">
        <Logo className="size-12 text-brand" />
        <div>
          <p className="text-lg font-semibold">Raptr {hello?.version}</p>
          <p className="text-sm text-muted-foreground">Game servers on your own computer.</p>
          <p className="mt-1 font-mono text-xs text-muted-foreground">
            protocol {hello?.protocol} · {inDesktop ? "desktop" : "browser (fake engine)"}
          </p>
        </div>
      </div>
      <Field label="Data folder" help="Servers, backups, settings and logs.">
        <p className="rounded-md border bg-sunken px-3 py-2 font-mono text-xs selectable">
          {dataDir}
        </p>
      </Field>
      <CopyCrashReport />
      <p className="text-sm text-muted-foreground">
        Open source under the AGPL-3.0.{" "}
        <a
          className="text-brand underline-offset-4 hover:underline"
          href="https://github.com/xena-studios/raptr"
          target="_blank"
          rel="noreferrer"
        >
          Source code
        </a>{" "}
        ·{" "}
        <a
          className="text-brand underline-offset-4 hover:underline"
          href="https://github.com/xena-studios/raptr/issues"
          target="_blank"
          rel="noreferrer"
        >
          Report a problem
        </a>{" "}
        ·{" "}
        <a
          className="text-brand underline-offset-4 hover:underline"
          href={`https://github.com/xena-studios/raptr/releases/download/v${hello?.version ?? ""}/THIRD-PARTY-NOTICES.txt`}
          target="_blank"
          rel="noreferrer"
          title="Also in THIRD-PARTY-NOTICES.txt in the app's folder"
        >
          Third-party licences
        </a>
      </p>
      {(inDesktop || usingFake) && <RemoveRaptr />}
    </div>
  );
}

function CopyCrashReport() {
  const report = useQuery({
    queryKey: ["crash-report"],
    queryFn: () => raptr.call("crash_report"),
  }).data;
  if (!report) return null;
  return (
    <Button
      variant="outline"
      className="self-start"
      onClick={() => void copyText(report.text, "Report copied", "Paste it into a GitHub issue.")}
    >
      <Copy data-icon="inline-start" /> Copy the last crash report
    </Button>
  );
}
