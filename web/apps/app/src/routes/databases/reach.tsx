// A database host's "Access from other computers": off unless opened, then only for the
// addresses listed and with TLS; how a client on another computer connects; and who
// was refused lately.
import type { DbHostReachResult } from "@raptr/protocol";
import { queryOptions, useQuery } from "@tanstack/react-query";
import { Copy, Download, Globe, House, Plus, ShieldAlert, X } from "lucide-react";
import { type FormEvent, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Failed, Loading } from "@/components/empty";
import { Field, Rows, Select, SwitchRow } from "@/components/form";
import { Section } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import { message } from "@/lib/errors";
import { ago, dateTime } from "@/lib/format";
import { copyText } from "@/lib/hooks";
import { type Machine, useMachine } from "@/lib/machine";
import { canPick, pickPath } from "@/lib/pick";
import { saveText } from "@/lib/save";
import { useAction } from "@/lib/use-action";
import type { DbHost } from "./shared";

type Reach = DbHostReachResult;
type Mode = Reach["mode"];
type Entry = Reach["allow"][number];

/** Under ["db-hosts"], so databases_changed refreshes it; and now and then for the count
 *  of refused connections. */
const reachQuery = (machine: Machine, host: string) =>
  queryOptions({
    queryKey: ["db-hosts", host, "reach"],
    queryFn: () => machine.raptr.call("db_host_reach", { id: host }),
    refetchInterval: 15_000,
  });

const MODES: Record<Mode, string> = {
  off: "Only this computer",
  lan: "Computers on the local network",
  internet: "Computers on the internet",
};

/** Addresses an entry lets in from the internet (none for a local network), counted
 *  as Raptr does: 2^(32 - prefix) for IPv4, 2^(128 - prefix) for IPv6. */
function publicSize(address: string): { v4: number; v6: number } {
  const [addr = "", prefixText] = address.trim().split("/");
  const none = { v4: 0, v6: 0 };
  const v4 = addr.match(/^(\d{1,3})\.(\d{1,3})\.\d{1,3}\.\d{1,3}$/);
  if (v4) {
    const prefix = prefixText === undefined ? 32 : Number(prefixText);
    if (!Number.isInteger(prefix) || prefix < 0 || prefix > 32) return none;
    const a = Number(v4[1]);
    const b = Number(v4[2]);
    const local =
      (a === 10 && prefix >= 8) ||
      (a === 172 && b >= 16 && b < 32 && prefix >= 12) ||
      (a === 192 && b === 168 && prefix >= 16) ||
      (a === 100 && b >= 64 && b < 128 && prefix >= 10) ||
      (a === 169 && b === 254 && prefix >= 16) ||
      (a === 127 && prefix >= 8);
    return local ? none : { v4: 2 ** (32 - prefix), v6: 0 };
  }
  if (addr.includes(":")) {
    const prefix = prefixText === undefined ? 128 : Number(prefixText);
    if (!Number.isInteger(prefix) || prefix < 0 || prefix > 128) return none;
    const lower = addr.toLowerCase().replace(/^\[|\]$/g, "");
    const local =
      (/^f[cd]/.test(lower) && prefix >= 7) ||
      (/^fe[89ab]/.test(lower) && prefix >= 10) ||
      (lower === "::1" && prefix === 128);
    return local ? none : { v4: 0, v6: 2 ** (128 - prefix) };
  }
  return none;
}

/** Whether the list lets in a large part of the internet: public networks adding up to
 *  a /8 of IPv4 or a /32 of IPv6 (everyone, 0.0.0.0/0 or ::/0, included). Raptr asks
 *  to confirm these. */
const everyone = (list: Entry[]) => {
  let v4 = 0;
  let v6 = 0;
  for (const e of list) {
    const size = publicSize(e.address);
    v4 += size.v4;
    v6 += size.v6;
  }
  return v4 >= 2 ** 24 || v6 >= 2 ** 96;
};

interface Draft {
  mode: Mode;
  allow: Entry[];
  port: string;
  requireTls: boolean;
  upnp: boolean;
  names: string;
}

export function Access({ host: h }: { host: DbHost }) {
  const machine = useMachine();
  const reach = useQuery(reachQuery(machine, h.id));
  const [draft, setDraft] = useState<Draft | null>(null);
  return (
    <Section
      title="Access from other computers"
      description="Off unless you open it. Servers on this computer and the ones using its databases never need this: it's for an app or a server on another computer."
    >
      {reach.isPending ? (
        <Loading />
      ) : reach.isError ? (
        <Failed error={reach.error} retry={() => void reach.refetch()} />
      ) : draft ? (
        <Edit host={h} reach={reach.data} draft={draft} setDraft={setDraft} />
      ) : (
        <Status
          host={h}
          reach={reach.data}
          edit={(mode) =>
            setDraft({
              mode,
              allow:
                reach.data.allow.length || mode !== "lan" || !reach.data.suggested
                  ? reach.data.allow
                  : [{ address: reach.data.suggested, note: "This network" }],
              port: reach.data.port ? String(reach.data.port) : "",
              requireTls: mode === "internet" ? true : reach.data.require_tls,
              upnp: reach.data.upnp,
              names: reach.data.names.join(", "),
            })
          }
        />
      )}
    </Section>
  );
}

function Status({
  host: h,
  reach: r,
  edit,
}: {
  host: DbHost;
  reach: Reach;
  edit: (mode: Mode) => void;
}) {
  const { raptr } = useMachine();
  const close = useAction({
    run: () => raptr.call("db_host_reach_set", { id: h.id, mode: "off" }),
    done: (res) => res.message,
    failed: "Couldn't close it",
    refresh: [["db-hosts"]],
  });
  if (r.mode === "off")
    return (
      <div className="flex flex-col gap-3 rounded-lg border bg-card p-4">
        <p className="text-sm">
          Only this computer and the servers using its databases can connect. {h.name} listens on
          127.0.0.1 alone.
        </p>
        <div className="flex flex-wrap gap-2">
          <Button variant="outline" size="sm" onClick={() => edit("lan")}>
            <House data-icon="inline-start" /> Open to the local network…
          </Button>
          <Button variant="ghost" size="sm" onClick={() => edit("internet")}>
            <Globe data-icon="inline-start" /> Open to the internet…
          </Button>
        </div>
      </div>
    );
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-3 rounded-lg border bg-card p-4">
        <div className="flex flex-wrap items-center gap-2 text-sm">
          {r.listening ? <Badge>Open</Badge> : <Badge variant="secondary">Not listening</Badge>}
          <span className="font-medium">{MODES[r.mode]}</span>
          <span className="text-muted-foreground">
            · port {r.port} · {r.require_tls ? "TLS required" : "without TLS"}
            {r.refused > 0 && ` · ${r.refused} refused`}
          </span>
        </div>
        {r.problem && (
          <p role="alert" className="text-sm text-warn-text">
            {r.problem}
          </p>
        )}
        {r.router && <p className="text-sm text-muted-foreground">{r.router}</p>}
        <div>
          <p className="text-xs text-muted-foreground">Who may connect</p>
          <ul className="mt-1 flex flex-wrap gap-1.5" aria-label="Who may connect">
            {r.allow.map((e) => (
              <li
                key={e.address}
                className="rounded-md border bg-muted/40 px-1.5 py-0.5 font-mono text-xs"
              >
                {e.address}
                {e.note && <span className="ml-1 font-sans text-muted-foreground">{e.note}</span>}
              </li>
            ))}
          </ul>
        </div>
        <div className="flex flex-wrap gap-2">
          <Button variant="outline" size="sm" onClick={() => edit(r.mode)}>
            Change…
          </Button>
          <Button
            variant="ghost"
            size="sm"
            disabled={close.isPending}
            onClick={() => close.mutate()}
          >
            <X data-icon="inline-start" /> Close to other computers
          </Button>
        </div>
      </div>
      <Connect host={h} reach={r} />
      <Recent reach={r} />
    </div>
  );
}

/** How a client on another computer connects: the address, the CA certificate and, per
 *  database, a URL and the engine's own client. */
function Connect({ host: h, reach: r }: { host: DbHost; reach: Reach }) {
  const { raptr, remote } = useMachine();
  const ca = useAction({
    run: async () => {
      // On another machine, save_to would be a path there: fetch it and save it here.
      if (canPick && !remote) {
        const [folder] = await pickPath({ folder: true, title: "Save the CA certificate in…" });
        if (!folder) return null;
        const sep = folder.includes("\\") && !folder.includes("/") ? "\\" : "/";
        return raptr.call("db_host_ca", {
          id: h.id,
          save_to: `${folder.replace(/[\\/]$/, "")}${sep}${r.ca_file}`,
        });
      }
      const got = await raptr.call("db_host_ca", { id: h.id });
      const where = await saveText(got.file_name, got.pem);
      if (where === false) return null;
      if (where) return { ...got, saved_to: where };
      return got;
    },
    done: (got) => (got?.saved_to ? `Saved ${got.saved_to}` : got ? "Downloaded" : undefined),
    failed: "Couldn't save the CA certificate",
    refresh: [["db-hosts"]],
  });
  const copyCa = async () => {
    try {
      const got = await raptr.call("db_host_ca", { id: h.id });
      await copyText(got.pem, "Copied the CA certificate");
    } catch (e) {
      toast.error("Couldn't copy the CA certificate", message(e));
    }
  };
  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-end justify-between gap-2">
        <div>
          <h3 className="text-sm font-medium">Connect from another computer</h3>
          <p className="text-xs text-pretty text-muted-foreground">
            At {r.addresses.join(", ") || `this computer's address, port ${r.port}`}.{" "}
            {r.require_tls
              ? "Give the client the CA certificate, so it checks it's really this host."
              : "Without TLS, passwords cross the network in plain."}
          </p>
        </div>
        {r.require_tls && (
          <div className="flex gap-2">
            <Button size="sm" variant="outline" disabled={ca.isPending} onClick={() => ca.mutate()}>
              <Download data-icon="inline-start" /> Download CA certificate
            </Button>
            <Button size="sm" variant="ghost" onClick={() => void copyCa()}>
              <Copy data-icon="inline-start" /> Copy
            </Button>
          </div>
        )}
      </div>
      {r.connections.length > 0 && (
        <ul className="flex flex-col divide-y rounded-lg border bg-card">
          {r.connections.map((c) => (
            <li key={`${c.database}/${c.user}`} className="flex flex-col gap-2 px-4 py-3">
              <p className="font-mono text-sm font-medium">
                {c.database}
                <span className="font-normal text-muted-foreground"> as {c.user}</span>
              </p>
              <CopyLine label="URL" value={c.url} />
              <CopyLine label="Command" value={c.command} />
            </li>
          ))}
        </ul>
      )}
      <p className="text-xs text-muted-foreground">
        Each user signs in with its own password: the database's is above, a read-only user's is on
        its database's page. Keep the CA certificate next to the client: {r.ca_file}.
      </p>
    </div>
  );
}

function CopyLine({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex min-w-0 items-center gap-2">
      <span className="w-16 shrink-0 font-mono text-[0.6875rem] tracking-[0.08em] text-muted-foreground uppercase">
        {label}
      </span>
      <code className="min-w-0 flex-1 truncate font-mono text-xs selectable" title={value}>
        {value}
      </code>
      <Button
        variant="ghost"
        size="icon-xs"
        aria-label={`Copy the ${label.toLowerCase()}`}
        onClick={() => void copyText(value, `Copied the ${label.toLowerCase()}`)}
      >
        <Copy />
      </Button>
    </div>
  );
}

function Recent({ reach: r }: { reach: Reach }) {
  if (r.recent.length === 0) return null;
  return (
    <div>
      <h3 className="text-sm font-medium">Lately</h3>
      <ul className="mt-1 flex flex-col gap-1 text-xs text-muted-foreground" aria-label="Lately">
        {r.recent.slice(0, 6).map((n) => (
          <li key={`${n.time}-${n.text}`}>
            <span title={dateTime(n.time)}>{ago(n.time)}</span> · {n.text}
            {n.detail && ` (${n.detail})`}
          </li>
        ))}
      </ul>
    </div>
  );
}

function Edit({
  host: h,
  reach: r,
  draft: d,
  setDraft,
}: {
  host: DbHost;
  reach: Reach;
  draft: Draft;
  setDraft: (d: Draft | null) => void;
}) {
  const { raptr } = useMachine();
  const { confirm } = useConfirm();
  const [address, setAddress] = useState("");
  const [note, setNote] = useState("");
  const set = (change: Partial<Draft>) => setDraft({ ...d, ...change });
  const save = useAction({
    run: (opts: { everyone: boolean }) =>
      raptr.call("db_host_reach_set", {
        id: h.id,
        mode: d.mode,
        allow: d.allow,
        port: d.port.trim() ? Number(d.port) : null,
        require_tls: d.mode === "internet" ? true : d.requireTls,
        upnp: d.mode === "internet" ? d.upnp : null,
        names: d.names
          .split(/[\s,]+/)
          .map((n) => n.trim())
          .filter(Boolean),
        everyone: opts.everyone,
        confirm: true,
      }),
    done: (res) => res.message,
    failed: "Couldn't save it",
    refresh: [["db-hosts"]],
    onDone: () => setDraft(null),
  });
  function add(e?: FormEvent) {
    e?.preventDefault();
    const a = address.trim();
    if (!a || d.allow.some((x) => x.address === a)) return;
    set({ allow: [...d.allow, { address: a, note: note.trim() }] });
    setAddress("");
    setNote("");
  }
  async function submit() {
    if (d.mode === "off") {
      save.mutate({ everyone: false });
      return;
    }
    const all = d.mode === "internet" && everyone(d.allow);
    const who = d.allow.map((e) => e.address).join(", ");
    const ok = await confirm(
      all
        ? {
            title: `Let anyone on the internet try to sign in to ${h.name}?`,
            description:
              "Every address (or a large part of the internet) can connect, and only each database's password stands in the way. Databases open to everyone are what attackers scan for. Allow just the addresses that need it instead, if you can.",
            confirm: "Open to everyone",
            destructive: true,
            typeToConfirm: "everyone",
          }
        : {
            title: `Let other computers connect to ${h.name}?`,
            description: `${MODES[d.mode]} at ${who} can connect${d.mode === "internet" || d.requireTls ? ", with TLS" : ", without TLS"}, and sign in with a database's password.`,
            confirm: "Open it",
          },
    );
    if (ok) save.mutate({ everyone: all });
  }
  return (
    <div className="flex flex-col gap-4">
      <Rows>
        <div className="py-3">
          <Field label="Who can connect" htmlFor="reach-mode">
            <Select
              id="reach-mode"
              className="max-w-72"
              value={d.mode}
              onChange={(e) => {
                const mode = e.target.value as Mode;
                set({ mode, requireTls: mode === "internet" ? true : d.requireTls });
              }}
            >
              {(Object.keys(MODES) as Mode[]).map((m) => (
                <option key={m} value={m}>
                  {MODES[m]}
                </option>
              ))}
            </Select>
          </Field>
        </div>
        {d.mode !== "off" && (
          <div className="flex flex-col gap-2 py-3">
            <p className="text-sm font-medium">Allowed addresses</p>
            <p className="text-xs text-pretty text-muted-foreground">
              Only these can connect: an address (192.168.1.20) or a network (192.168.1.0/24).
              {d.mode === "lan" && " On the local network, only local addresses."}
            </p>
            {d.allow.length > 0 && (
              <ul className="flex flex-col gap-1" aria-label="Allowed addresses">
                {d.allow.map((e) => (
                  <li key={e.address} className="flex items-center gap-2 text-sm">
                    <span className="font-mono">{e.address}</span>
                    {e.note && <span className="text-muted-foreground">{e.note}</span>}
                    <Button
                      variant="ghost"
                      size="icon-xs"
                      aria-label={`Remove ${e.address}`}
                      onClick={() => set({ allow: d.allow.filter((x) => x !== e) })}
                    >
                      <X />
                    </Button>
                  </li>
                ))}
              </ul>
            )}
            <form onSubmit={add} className="flex flex-wrap gap-2">
              <Input
                aria-label="Address or network"
                placeholder="192.168.1.20 or 192.168.1.0/24"
                value={address}
                onChange={(e) => setAddress(e.target.value)}
                className="max-w-60 font-mono"
              />
              <Input
                aria-label="What it is"
                placeholder="What it is (optional)"
                value={note}
                maxLength={100}
                onChange={(e) => setNote(e.target.value)}
                className="max-w-52"
              />
              <Button type="submit" variant="outline" size="sm" disabled={!address.trim()}>
                <Plus data-icon="inline-start" /> Add
              </Button>
              {r.suggested && !d.allow.some((x) => x.address === r.suggested) && (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  onClick={() =>
                    set({
                      allow: [...d.allow, { address: r.suggested ?? "", note: "This network" }],
                    })
                  }
                >
                  Add this network ({r.suggested})
                </Button>
              )}
            </form>
          </div>
        )}
        {d.mode !== "off" && (
          <div className="py-3">
            <Field
              label="Port"
              htmlFor="reach-port"
              help="Where other computers connect. Empty: Raptr picks a free one."
            >
              <Input
                id="reach-port"
                inputMode="numeric"
                placeholder="Automatic"
                value={d.port}
                onChange={(e) => set({ port: e.target.value.replace(/\D/g, "").slice(0, 5) })}
                className="max-w-32 font-mono"
              />
            </Field>
          </div>
        )}
        {d.mode !== "off" && (
          <SwitchRow
            label="Require TLS"
            help={
              d.mode === "internet"
                ? "Always over the internet."
                : "Off sends passwords in plain across your network: only for an old client on a network you trust."
            }
            checked={d.mode === "internet" || d.requireTls}
            disabled={d.mode === "internet"}
            onChange={(on) => set({ requireTls: on })}
          />
        )}
        {d.mode === "internet" && (
          <SwitchRow
            label="Forward the port on the router (UPnP)"
            help="While the host runs. Without it, forward the port on your router yourself."
            checked={d.upnp}
            onChange={(on) => set({ upnp: on })}
          />
        )}
        {d.mode !== "off" && (
          <div className="py-3">
            <Field
              label="Names for this computer"
              htmlFor="reach-names"
              help="Optional: a DNS name pointing at this computer (db.example.com), so clients can check the certificate by it."
            >
              <Input
                id="reach-names"
                placeholder="db.example.com"
                value={d.names}
                onChange={(e) => set({ names: e.target.value })}
                className="max-w-80 font-mono"
              />
            </Field>
          </div>
        )}
      </Rows>
      {d.mode === "internet" && (
        <div
          role="alert"
          className="flex items-start gap-3 rounded-lg border border-danger/40 bg-danger-wash p-4 text-sm"
        >
          <ShieldAlert className="mt-0.5 size-4 shrink-0 text-danger" aria-hidden="true" />
          <p className="text-pretty">
            A database on the internet is what attackers scan for. Only the addresses listed can
            connect, always with TLS, but a VPN (Tailscale, WireGuard) is safer: open it to the
            local network for the VPN's addresses instead.
            {everyone(d.allow) &&
              " Every address, or a large part of the internet, is on the list: anyone can try passwords until one works."}
          </p>
        </div>
      )}
      <div className="flex gap-2">
        <Button disabled={save.isPending} onClick={() => void submit()}>
          {d.mode === "off" ? "Close to other computers" : "Save"}
        </Button>
        <Button variant="ghost" onClick={() => setDraft(null)}>
          Cancel
        </Button>
      </div>
    </div>
  );
}
