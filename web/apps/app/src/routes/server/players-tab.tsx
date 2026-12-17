// A Minecraft server's people: who's on now, everyone the server knows (whitelist,
// operators, bans) in one list with what each of them can do, and how people join.
import type { PlayerActionParams } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import {
  ArrowUpRight,
  Ban,
  Copy,
  Crown,
  Gamepad2,
  MoreHorizontal,
  Search,
  ShieldCheck,
  ShieldOff,
  UserMinus,
  UserPlus,
  Users,
} from "lucide-react";
import { type FormEvent, useMemo, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Failed } from "@/components/empty";
import { CheckRow, Rows, SwitchRow } from "@/components/form";
import { Section } from "@/components/page";
import { TabSkeleton } from "@/components/skeleton";
import { Stat } from "@/components/stat";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { toast } from "@/components/ui/toast";
import { usePerm } from "@/lib/caller";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { Link } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { settingFor } from "./config/catalog";
import { PropertyRow, SaveBar, useDraft } from "./config/properties-form";
import { useServerProperties } from "./config/use-config";
import { EmptyWhitelist, lockedOut } from "./empty-whitelist";

type Action = PlayerActionParams["action"];
type Filter = "all" | "online" | "listed" | "ops" | "banned";

interface Person {
  name: string;
  online: boolean;
  listed: boolean;
  op: number | null;
  banned: string | null;
}

/** A one-line note where people would be: as tall as a row of them. */
const QUIET =
  "flex min-h-[3.875rem] items-center justify-center gap-2 rounded-lg border border-dashed px-4 py-3 text-center text-sm text-pretty text-muted-foreground";

export default function PlayersTab({ server }: { server: ServerDetails }) {
  const { raptr, q } = useMachine();
  const id = server.id;
  const players = useQuery({
    ...q.players(id),
    refetchInterval: server.state === "running" ? 10_000 : false,
  });
  const { prompt } = useConfirm();
  const may = usePerm()("console.send", id);
  const [adding, setAdding] = useState(false);
  const act = useAction({
    run: (p: { action: Action; player?: string; reason?: string }) =>
      raptr.call("player_action", { id, ...p }),
    done: (r) => (r.outcome === "failed" ? undefined : r.message || "Done"),
    onDone: (r) => r.outcome === "failed" && toast.error("That didn't work", r.message),
    refresh: [
      ["players", id],
      ["config", id],
    ],
  });

  const people = useMemo(() => {
    const p = players.data;
    if (!p) return [];
    const all = new Map<string, Person>();
    const get = (name: string) => {
      const key = name.toLowerCase();
      let person = all.get(key);
      if (!person) {
        person = { name, online: false, listed: false, op: null, banned: null };
        all.set(key, person);
      }
      return person;
    };
    for (const n of p.online) get(n).online = true;
    for (const w of p.whitelist) get(w.name).listed = true;
    for (const o of p.ops) get(o.name).op = o.level ?? 4;
    for (const b of p.banned) get(b.name).banned = b.reason ?? "";
    return [...all.values()].sort(
      (a, b) => Number(b.online) - Number(a.online) || a.name.localeCompare(b.name),
    );
  }, [players.data]);

  if (players.isPending) return <TabSkeleton tab="players" />;
  if (players.isError)
    return (
      <div className="p-6">
        <Failed error={players.error} retry={() => void players.refetch()} />
      </div>
    );
  const p = players.data;
  const bedrock = p.edition === "bedrock";
  const list = bedrock ? "allowlist" : "whitelist";

  async function ban(name: string) {
    const reason = await prompt({
      title: `Ban ${name}?`,
      description: "They're kicked if they're on, and can't join again until they're unbanned.",
      label: "Reason (shown to them)",
      initial: "Banned",
      confirm: "Ban",
      destructive: true,
    });
    if (reason !== null) act.mutate({ action: "ban", player: name, reason });
  }

  async function gamemode(name: string, mode: string) {
    try {
      await raptr.call("send_command", { id, command: `gamemode ${mode} ${name}` });
      toast.success(`${name} is in ${mode}`);
    } catch (e) {
      toast.error("That didn't work", message(e));
    }
  }

  const tools: PersonTools = {
    may,
    bedrock,
    list,
    running: p.running,
    act: (action, player) => act.mutate({ action, player }),
    ban: (name) => void ban(name),
    gamemode: (name, mode) => void gamemode(name, mode),
  };
  const online = people.filter((x) => x.online);

  return (
    <div className="page-body">
      {lockedOut(p) && (
        <EmptyWhitelist
          bedrock={bedrock}
          action={
            may && (
              <Button size="sm" onClick={() => setAdding(true)}>
                <UserPlus data-icon="inline-start" /> Add players
              </Button>
            )
          }
        />
      )}
      <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
        <Stat
          icon={Users}
          label="Online"
          value={p.running ? `${p.online_count} / ${p.max}` : "Stopped"}
        />
        <Stat
          icon={p.whitelist_on ? ShieldCheck : ShieldOff}
          label={bedrock ? "Allowlist" : "Whitelist"}
          value={p.whitelist_on ? `On · ${p.whitelist.length}` : "Off"}
        />
        {!bedrock && <Stat icon={Crown} label="Operators" value={String(p.ops.length)} />}
        {!bedrock && <Stat icon={Ban} label="Banned" value={String(p.banned.length)} />}
      </div>

      <Section title="Online now">
        {!p.running ? (
          <p className={QUIET}>The server isn't running. Start it to see who's on.</p>
        ) : online.length === 0 ? (
          // The same height as a row of people, so nothing below moves as they come and go.
          <p className={QUIET}>
            <Users className="size-4 shrink-0" aria-hidden="true" />
            <span>
              <span className="font-medium text-foreground">
                {p.online_count ? `${p.online_count} on.` : "Nobody's on."}
              </span>{" "}
              {p.online_count
                ? "The server doesn't share their names."
                : "Share the address in the header to invite people."}
            </span>
          </p>
        ) : (
          <ul className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
            {online.map((person) => (
              <li
                key={person.name}
                className="flex items-center gap-3 rounded-lg border bg-card p-3"
              >
                <Head name={person.name} bedrock={bedrock} size="lg" />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-sm font-medium">{person.name}</span>
                  <span className="flex items-center gap-1.5 text-xs text-muted-foreground">
                    <span className="size-1.5 rounded-full bg-ok" /> Playing
                    {person.op != null && " · operator"}
                  </span>
                </span>
                <PersonMenu person={person} tools={tools} />
              </li>
            ))}
          </ul>
        )}
      </Section>

      <Roster people={people} tools={tools} onAdd={() => setAdding(true)} />

      <Joining
        server={server}
        whitelistOn={p.whitelist_on}
        list={list}
        onWhitelist={(on) => act.mutate({ action: on ? "whitelist_on" : "whitelist_off" })}
      />

      <AddDialog
        open={adding}
        bedrock={bedrock}
        list={list}
        onClose={() => setAdding(false)}
        onAdd={async (name, listed, op) => {
          if (listed)
            await act.mutateAsync({ action: "whitelist_add", player: name }).catch(() => {});
          if (op) await act.mutateAsync({ action: "op", player: name }).catch(() => {});
        }}
      />
    </div>
  );
}

interface PersonTools {
  /** The person may manage players (their role can send console commands). */
  may: boolean;
  bedrock: boolean;
  list: string;
  running: boolean;
  act: (action: Action, player: string) => void;
  ban: (name: string) => void;
  gamemode: (name: string, mode: string) => void;
}

/** A player's head (their skin, for Java), or their initials. */
function Head({
  name,
  bedrock,
  size = "sm",
}: {
  name: string;
  bedrock: boolean;
  size?: "sm" | "lg";
}) {
  const [failed, setFailed] = useState(false);
  const box = size === "lg" ? "size-9" : "size-7";
  if (!bedrock && !failed && /^\w{1,16}$/.test(name))
    return (
      <img
        src={`https://mc-heads.net/avatar/${encodeURIComponent(name)}/64`}
        alt=""
        className={cn(box, "shrink-0 rounded-md bg-muted [image-rendering:pixelated]")}
        loading="lazy"
        onError={() => setFailed(true)}
      />
    );
  return (
    <span
      className={cn(
        box,
        "grid shrink-0 place-items-center rounded-md bg-brand-wash font-mono text-[0.6875rem] font-semibold text-brand uppercase",
      )}
      aria-hidden="true"
    >
      {name.slice(0, 2)}
    </span>
  );
}

function PersonMenu({ person, tools }: { person: Person; tools: PersonTools }) {
  const { bedrock, list, act } = tools;
  if (!tools.may) return null;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={<Button variant="ghost" size="icon-sm" aria-label={`Manage ${person.name}`} />}
      >
        <MoreHorizontal />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="min-w-52">
        {person.online && (
          <>
            {!bedrock && (
              <DropdownMenuSub>
                <DropdownMenuSubTrigger>
                  <Gamepad2 /> Game mode
                </DropdownMenuSubTrigger>
                <DropdownMenuSubContent>
                  {["survival", "creative", "adventure", "spectator"].map((m) => (
                    <DropdownMenuItem key={m} onClick={() => tools.gamemode(person.name, m)}>
                      <span className="capitalize">{m}</span>
                    </DropdownMenuItem>
                  ))}
                </DropdownMenuSubContent>
              </DropdownMenuSub>
            )}
            <DropdownMenuItem onClick={() => act("kick", person.name)}>
              <UserMinus /> Kick
            </DropdownMenuItem>
            <DropdownMenuSeparator />
          </>
        )}
        {person.listed ? (
          <DropdownMenuItem onClick={() => act("whitelist_remove", person.name)}>
            <ShieldOff /> Take off the {list}
          </DropdownMenuItem>
        ) : (
          <DropdownMenuItem onClick={() => act("whitelist_add", person.name)}>
            <ShieldCheck /> Add to the {list}
          </DropdownMenuItem>
        )}
        {!bedrock &&
          (person.op != null ? (
            <DropdownMenuItem onClick={() => act("deop", person.name)}>
              <Crown /> Remove as operator
            </DropdownMenuItem>
          ) : (
            <DropdownMenuItem onClick={() => act("op", person.name)}>
              <Crown /> Make operator
            </DropdownMenuItem>
          ))}
        <DropdownMenuItem
          onClick={() =>
            void navigator.clipboard
              .writeText(person.name)
              .then(() => toast.success("Name copied", person.name))
          }
        >
          <Copy /> Copy name
        </DropdownMenuItem>
        {!bedrock && (
          <>
            <DropdownMenuSeparator />
            {person.banned != null ? (
              <DropdownMenuItem onClick={() => act("unban", person.name)}>
                <Ban /> Unban
              </DropdownMenuItem>
            ) : (
              <DropdownMenuItem variant="destructive" onClick={() => tools.ban(person.name)}>
                <Ban /> Ban…
              </DropdownMenuItem>
            )}
          </>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function Roster({
  people,
  tools,
  onAdd,
}: {
  people: Person[];
  tools: PersonTools;
  onAdd: () => void;
}) {
  const [filter, setFilter] = useState<Filter>("all");
  const [needle, setNeedle] = useState("");
  const known = people.filter((x) => x.listed || x.op != null || x.banned != null || x.online);
  const counts: Record<Filter, number> = {
    all: known.length,
    online: known.filter((x) => x.online).length,
    listed: known.filter((x) => x.listed).length,
    ops: known.filter((x) => x.op != null).length,
    banned: known.filter((x) => x.banned != null).length,
  };
  const filters: [Filter, string][] = [
    ["all", "Everyone"],
    ["online", "Online"],
    ["listed", tools.bedrock ? "Allowlist" : "Whitelist"],
    ...(tools.bedrock
      ? []
      : ([
          ["ops", "Operators"],
          ["banned", "Banned"],
        ] as [Filter, string][])),
  ];
  const n = needle.trim().toLowerCase();
  const shown = known.filter(
    (x) =>
      (filter === "all" ||
        (filter === "online" && x.online) ||
        (filter === "listed" && x.listed) ||
        (filter === "ops" && x.op != null) ||
        (filter === "banned" && x.banned != null)) &&
      (!n || x.name.toLowerCase().includes(n)),
  );

  return (
    <Section
      title="People"
      description={`Everyone on the ${tools.list}${tools.bedrock ? "" : ", the operators and the banned"}. Changes apply right away${tools.running ? "" : ", and are there when the server starts"}.`}
      actions={
        tools.may && (
          <Button size="sm" onClick={onAdd}>
            <UserPlus data-icon="inline-start" /> Add a player
          </Button>
        )
      }
    >
      <div className="flex flex-wrap items-center gap-2">
        <div role="tablist" aria-label="Show" className="flex flex-wrap gap-1">
          {filters.map(([f, label]) => (
            <button
              key={f}
              type="button"
              role="tab"
              aria-selected={filter === f}
              onClick={() => setFilter(f)}
              className={cn(
                "rounded-md border px-2.5 py-1 text-xs transition-colors",
                filter === f
                  ? "border-brand/50 bg-brand-wash text-foreground"
                  : "border-transparent text-muted-foreground hover:bg-muted hover:text-foreground",
              )}
            >
              {label} <span className="ml-0.5 tabular-nums opacity-60">{counts[f]}</span>
            </button>
          ))}
        </div>
        <div className="relative ml-auto w-full sm:w-56">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
          <Input
            value={needle}
            onChange={(e) => setNeedle(e.target.value)}
            placeholder="Find a player"
            aria-label="Find a player"
            className="h-8 pl-8"
          />
        </div>
      </div>
      {shown.length === 0 ? (
        <p className="rounded-lg border border-dashed px-4 py-8 text-center text-sm text-muted-foreground">
          {known.length === 0
            ? `Nobody yet. Add your friends to the ${tools.list} so they can join.`
            : "Nobody here."}
        </p>
      ) : (
        <ul className="divide-y rounded-lg border bg-card">
          {shown.map((person) => (
            <li key={person.name} className="flex items-center gap-3 px-3 py-2">
              <Head name={person.name} bedrock={tools.bedrock} />
              <span className="min-w-0 flex-1">
                <span className="flex items-center gap-2 text-sm">
                  <span className="truncate font-medium">{person.name}</span>
                  {person.online && (
                    <span className="size-1.5 shrink-0 rounded-full bg-ok" title="Online" />
                  )}
                </span>
                {person.banned ? (
                  <span className="block truncate text-xs text-muted-foreground">
                    Banned: {person.banned}
                  </span>
                ) : null}
              </span>
              <span className="hidden flex-wrap justify-end gap-1 sm:flex">
                {person.listed && (
                  <Badge variant="outline">{tools.bedrock ? "allowlist" : "whitelist"}</Badge>
                )}
                {person.op != null && (
                  <Badge
                    title={
                      person.op >= 4
                        ? "Operator, level 4: every command"
                        : `Operator, level ${person.op} of 4`
                    }
                  >
                    <Crown /> {person.op >= 4 ? "admin" : `admin · level ${person.op}`}
                  </Badge>
                )}
                {person.banned != null && <Badge variant="destructive">banned</Badge>}
              </span>
              <PersonMenu person={person} tools={tools} />
            </li>
          ))}
        </ul>
      )}
    </Section>
  );
}

const JOINING = [
  "max-players",
  "online-mode",
  "enforce-whitelist",
  "player-idle-timeout",
  "hide-online-players",
];

/** How people join: the whitelist switch, and the server.properties settings about it. */
function Joining({
  server,
  whitelistOn,
  list,
  onWhitelist,
}: {
  server: ServerDetails;
  whitelistOn: boolean;
  list: string;
  onWhitelist: (on: boolean) => void;
}) {
  const props = useServerProperties(server);
  const draft = useDraft(props.values);
  const keys = JOINING.filter((k) => props.values?.has(k));
  return (
    <Section
      title="Joining"
      actions={
        <Link
          to="/servers/$id/$tab"
          params={{ id: server.id, tab: "config" }}
          className="inline-flex items-center gap-0.5 text-xs text-muted-foreground hover:text-foreground"
        >
          Every setting <ArrowUpRight className="size-3" />
        </Link>
      }
    >
      <Rows>
        <SwitchRow
          label={`Only people on the ${list} can join`}
          help="Everyone else is turned away. Add your friends first."
          checked={whitelistOn}
          onChange={onWhitelist}
        />
        {keys.map((k) => (
          <PropertyRow
            key={k}
            server={server}
            setting={settingFor(k, props.values?.get(k) ?? "")}
            draft={draft}
          />
        ))}
      </Rows>
      <SaveBar
        draft={draft}
        saving={props.saving}
        onSave={async () => {
          if (await props.save(draft.changes, "Saved")) draft.reset();
        }}
      />
    </Section>
  );
}

function AddDialog({
  open,
  bedrock,
  list,
  onClose,
  onAdd,
}: {
  open: boolean;
  bedrock: boolean;
  list: string;
  onClose: () => void;
  onAdd: (name: string, listed: boolean, op: boolean) => Promise<void>;
}) {
  const [name, setName] = useState("");
  const [listed, setListed] = useState(true);
  const [op, setOp] = useState(false);
  const [busy, setBusy] = useState(false);
  async function submit(e: FormEvent) {
    e.preventDefault();
    const n = name.trim();
    if (!n || (!listed && !op)) return;
    setBusy(true);
    await onAdd(n, listed, op);
    setBusy(false);
    setName("");
    setOp(false);
    setListed(true);
    onClose();
  }
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <form onSubmit={submit} className="flex flex-col gap-4">
          <DialogHeader>
            <DialogTitle>Add a player</DialogTitle>
            <DialogDescription>
              {bedrock ? "Their Xbox gamertag." : "Their Minecraft name, as it shows in the game."}
            </DialogDescription>
          </DialogHeader>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="add-player">Name</Label>
            <Input
              id="add-player"
              autoFocus
              value={name}
              onChange={(e) => setName(e.target.value)}
              maxLength={32}
              autoComplete="off"
              spellCheck={false}
            />
          </div>
          <div className="flex flex-col gap-2">
            <CheckRow checked={listed} onChange={setListed}>
              Add to the {list}
            </CheckRow>
            {!bedrock && (
              <CheckRow checked={op} onChange={setOp}>
                Make them an operator{" "}
                <span className="text-muted-foreground">(every command, in game)</span>
              </CheckRow>
            )}
          </div>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" disabled={busy || !name.trim() || (!listed && !op)}>
              Add
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
