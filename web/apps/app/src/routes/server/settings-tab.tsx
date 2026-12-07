// A server's settings: its name and egg settings, how it behaves, backups, Java and
// MOTD, its version, and the dangerous things (reinstall, delete).
import type { ServerSettingsResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { ChevronDown, Trash2, Wrench } from "lucide-react";
import { type FormEvent, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Failed, Loading } from "@/components/empty";
import { Field, Rows, Select, SwitchRow } from "@/components/form";
import { Section } from "@/components/page";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { bytes } from "@/lib/format";
import { q, queryClient } from "@/lib/queries";
import { raptr } from "@/lib/raptr";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";

type Settings = ServerSettingsResult;
type Change = Omit<Parameters<typeof raptr.call<"server_settings_set">>[1], "id">;

export default function SettingsTab({ server }: { server: ServerDetails }) {
  const settings = useQuery(q.serverSettings(server.id));
  if (settings.isPending)
    return (
      <div className="p-6">
        <Loading />
      </div>
    );
  if (settings.isError)
    return (
      <div className="p-6">
        <Failed error={settings.error} retry={() => void settings.refetch()} />
      </div>
    );
  return <Form server={server} s={settings.data} />;
}

function useChange(id: string) {
  return useAction({
    run: (change: Change) => raptr.call("server_settings_set", { id, ...change }),
    failed: "Couldn't change it",
    onDone: (r) => {
      queryClient.setQueryData(q.serverSettings(id).queryKey, r);
      void queryClient.invalidateQueries({ queryKey: ["server", id] });
      void queryClient.invalidateQueries({ queryKey: ["servers"] });
    },
  });
}

function Form({ server, s }: { server: ServerDetails; s: Settings }) {
  const id = server.id;
  const change = useChange(id);
  const stopped =
    server.state === "stopped" || server.state === "crashed" || server.state === "install_failed";
  return (
    <div className="mx-auto flex max-w-3xl flex-col gap-10 p-6">
      <General server={server} s={s} stopped={stopped} />

      <Section title="Behaviour">
        <Rows>
          <SwitchRow
            label="Start when Raptr opens"
            checked={s.autostart}
            onChange={(on) => change.mutate({ autostart: on })}
          />
          <SwitchRow
            label="Restart after a crash"
            help="Up to 3 times in 10 minutes, then it waits for you."
            checked={s.auto_restart}
            onChange={(on) => change.mutate({ auto_restart: on })}
          />
          <SwitchRow
            label="Stop when nobody's playing"
            help={
              s.counts_players
                ? "Saves power and memory. It stops after the time below with nobody on."
                : "Raptr can't count this server's players."
            }
            checked={s.stop_when_empty_minutes != null}
            disabled={!s.counts_players}
            onChange={(on) => change.mutate({ stop_when_empty_minutes: on ? 30 : 0 })}
          />
          {s.stop_when_empty_minutes != null && (
            <div className="flex items-center justify-between gap-4 py-3">
              <span className="text-sm">After</span>
              <Select
                className="w-40"
                aria-label="Minutes with nobody on"
                value={s.stop_when_empty_minutes}
                onChange={(e) => change.mutate({ stop_when_empty_minutes: Number(e.target.value) })}
              >
                {[5, 10, 15, 30, 60, 120].map((m) => (
                  <option key={m} value={m}>
                    {m < 60 ? `${m} minutes` : `${m / 60} hour${m === 60 ? "" : "s"}`}
                  </option>
                ))}
              </Select>
            </div>
          )}
          <SwitchRow
            label="Install updates by itself"
            help="Every night, new builds of this version: backed up first, and rolled back if it doesn't run."
            checked={s.auto_update}
            onChange={(on) => change.mutate({ auto_update: on })}
          />
        </Rows>
      </Section>

      <Section title="Backups">
        <Rows>
          <SwitchRow
            label="Back up automatically"
            checked={s.backup_every_hours != null}
            onChange={(on) => change.mutate({ backup_every_hours: on ? 6 : 0 })}
          />
          {s.backup_every_hours != null && (
            <div className="grid gap-4 py-3 sm:grid-cols-2">
              <Field label="Every" htmlFor="every">
                <Select
                  id="every"
                  value={s.backup_every_hours}
                  onChange={(e) => change.mutate({ backup_every_hours: Number(e.target.value) })}
                >
                  {[1, 2, 3, 6, 12, 24, 48, 168].map((h) => (
                    <option key={h} value={h}>
                      {h === 1 ? "hour" : h === 24 ? "day" : h === 168 ? "week" : `${h} hours`}
                    </option>
                  ))}
                </Select>
              </Field>
              <Field label="Keep" htmlFor="keep" help="Older automatic backups are deleted.">
                <Select
                  id="keep"
                  value={s.backups_keep}
                  onChange={(e) => change.mutate({ backups_keep: Number(e.target.value) })}
                >
                  {[3, 5, 10, 20, 50].map((n) => (
                    <option key={n} value={n}>
                      the newest {n}
                    </option>
                  ))}
                </Select>
              </Field>
            </div>
          )}
        </Rows>
      </Section>

      {(s.java_choices?.length || s.motd != null) && (
        <Section title={s.motd != null ? "Minecraft" : "Java"}>
          <div className="grid gap-4 rounded-lg border bg-card p-4 sm:grid-cols-2">
            {!!s.java_choices?.length && (
              <Field
                label="Java"
                htmlFor="java"
                help="Raptr downloads it if needed. Newer Minecraft needs newer Java."
              >
                <Select
                  id="java"
                  value={s.java ?? ""}
                  onChange={(e) => change.mutate({ java: Number(e.target.value) })}
                >
                  {s.java == null && <option value="">Automatic</option>}
                  {s.java_choices.map((j) => (
                    <option key={j} value={j}>
                      Java {j}
                    </option>
                  ))}
                </Select>
              </Field>
            )}
            {s.motd != null && <Motd motd={s.motd} onSave={(motd) => change.mutate({ motd })} />}
          </div>
        </Section>
      )}

      <VersionAndDanger server={server} s={s} stopped={stopped} />
    </div>
  );
}

function General({ server, s, stopped }: { server: ServerDetails; s: Settings; stopped: boolean }) {
  const change = useChange(server.id);
  const [name, setName] = useState(s.name);
  // Renamed elsewhere (an AI tool, the CLI) while the field is untouched: follow it.
  const [shownName, setShownName] = useState(s.name);
  if (s.name !== shownName) {
    setShownName(s.name);
    if (name === shownName) setName(s.name);
  }
  const [values, setValues] = useState<Record<string, string>>({});
  const [advanced, setAdvanced] = useState(false);
  const changed = name.trim() !== s.name || Object.keys(values).length > 0;
  const basic = s.values.filter((v) => !v.advanced);
  const extra = s.values.filter((v) => v.advanced);

  function submit(e: FormEvent) {
    e.preventDefault();
    change.mutate(
      { name: name.trim(), ...(Object.keys(values).length ? { values } : {}) },
      { onSuccess: () => setValues({}) },
    );
  }

  const field = (v: Settings["values"][number]) => (
    <Field key={v.key} label={v.label} htmlFor={`sv-${v.key}`} help={v.help}>
      {v.options?.length ? (
        <Select
          id={`sv-${v.key}`}
          disabled={!stopped}
          value={values[v.key] ?? v.value}
          onChange={(e) => setValues({ ...values, [v.key]: e.target.value })}
        >
          {v.options.map((o) => (
            <option key={o}>{o}</option>
          ))}
        </Select>
      ) : (
        <Input
          id={`sv-${v.key}`}
          disabled={!stopped}
          type={v.kind === "text" ? "text" : "number"}
          min={v.min ?? (v.kind === "port" ? 1 : undefined)}
          max={v.max ?? (v.kind === "port" ? 65535 : undefined)}
          placeholder={v.default}
          value={values[v.key] ?? v.value}
          onChange={(e) => setValues({ ...values, [v.key]: e.target.value })}
        />
      )}
    </Field>
  );

  return (
    <Section
      title="General"
      description={
        stopped
          ? "Changes apply the next time it starts."
          : "Stop the server to change its game settings."
      }
    >
      <form onSubmit={submit} className="flex flex-col gap-4 rounded-lg border bg-card p-4">
        <Field label="Name" htmlFor="sv-name">
          <Input
            id="sv-name"
            value={name}
            onChange={(e) => setName(e.target.value)}
            maxLength={60}
          />
        </Field>
        <div className="grid gap-4 sm:grid-cols-2">{basic.map(field)}</div>
        {extra.length > 0 && (
          <div>
            <button
              type="button"
              className="flex items-center gap-1 font-mono text-[0.7rem] tracking-wider text-muted-foreground uppercase hover:text-foreground"
              onClick={() => setAdvanced(!advanced)}
              aria-expanded={advanced}
            >
              <ChevronDown className={advanced ? "size-3 rotate-180" : "size-3"} /> Advanced
            </button>
            {advanced && <div className="mt-3 grid gap-4 sm:grid-cols-2">{extra.map(field)}</div>}
          </div>
        )}
        <div className="flex items-center gap-2">
          <Button type="submit" disabled={!changed || change.isPending}>
            Save
          </Button>
          {changed && (
            <Button
              type="button"
              variant="ghost"
              onClick={() => {
                setName(s.name);
                setValues({});
              }}
            >
              Undo
            </Button>
          )}
        </div>
      </form>
    </Section>
  );
}

function Motd({ motd, onSave }: { motd: string; onSave: (motd: string) => void }) {
  const [text, setText] = useState(motd);
  return (
    <Field label="Message in the server list (MOTD)" htmlFor="motd">
      <form
        className="flex gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          onSave(text);
        }}
      >
        <Input id="motd" value={text} onChange={(e) => setText(e.target.value)} maxLength={120} />
        <Button type="submit" variant="outline" disabled={text === motd}>
          Save
        </Button>
      </form>
    </Field>
  );
}

function VersionAndDanger({
  server,
  s,
  stopped,
}: {
  server: ServerDetails;
  s: Settings;
  stopped: boolean;
}) {
  const id = server.id;
  const navigate = useNavigate();
  const { confirm } = useConfirm();
  const [version, setVersion] = useState("");
  const versions = useQuery({
    ...q.versions(server.recipe, false),
    enabled: s.has_versions && s.runtime === "native",
  });
  const disk = useQuery(q.diskUsage(id));
  const move = useAction({
    run: (v: string) => raptr.call("change_version", { id, version: v }),
    done: (r) => r.message,
    failed: "Couldn't change the version",
  });
  const reinstall = useAction({
    run: () => raptr.call("reinstall", { id }),
    done: (r) => r.message,
    failed: "Couldn't reinstall it",
  });
  const remove = useAction({
    run: () => raptr.call("delete_server", { id, confirm: true }),
    done: `Deleted ${server.name}`,
    failed: "Couldn't delete it",
    refresh: [["servers"]],
    onDone: () => void navigate({ to: "/" }),
  });

  return (
    <>
      {s.has_versions && s.runtime === "native" && (
        <Section
          title="Version"
          description={`It runs ${s.version}. Changing it backs the server up first.`}
        >
          <div className="flex gap-2 rounded-lg border bg-card p-4">
            <Select
              aria-label="Version"
              value={version || s.version}
              onChange={(e) => setVersion(e.target.value)}
              disabled={!stopped}
            >
              {!versions.data?.some((v) => v.id === s.version) && (
                <option value={s.version}>{s.version}</option>
              )}
              {versions.data?.map((v) => (
                <option key={v.id} value={v.id}>
                  {v.id}
                </option>
              ))}
            </Select>
            <Button
              variant="outline"
              disabled={!stopped || !version || version === s.version || move.isPending}
              onClick={async () => {
                const ok = await confirm({
                  title: `Move to ${version}?`,
                  description:
                    "Raptr backs the server up, then installs the new version. Going back to an older version can break worlds; the backup is there if it does.",
                  confirm: "Change version",
                });
                if (ok) move.mutate(version);
              }}
            >
              Change
            </Button>
          </div>
        </Section>
      )}

      <Section title="Storage">
        <p className="text-sm text-muted-foreground">
          {disk.data
            ? `${bytes(disk.data.used)} used · ${bytes(disk.data.free)} free on this disk`
            : "Measuring…"}
          {" · "}
          <span className="font-mono text-xs selectable">{server.folder}</span>
        </p>
      </Section>

      <Section title="Danger zone">
        <div className="divide-y rounded-lg border border-danger/30">
          <div className="flex items-center gap-4 p-4">
            <span className="flex-1">
              <span className="block text-sm font-medium">Reinstall</span>
              <span className="block text-xs text-muted-foreground">
                Downloads its files again. Worlds and settings stay.
              </span>
            </span>
            <Button
              variant="outline"
              disabled={!stopped || reinstall.isPending}
              onClick={async () => {
                const ok = await confirm({
                  title: `Reinstall ${server.name}?`,
                  confirm: "Reinstall",
                });
                if (ok) reinstall.mutate();
              }}
            >
              <Wrench data-icon="inline-start" /> Reinstall
            </Button>
          </div>
          <div className="flex items-center gap-4 p-4">
            <span className="flex-1">
              <span className="block text-sm font-medium">Delete this server</span>
              <span className="block text-xs text-muted-foreground">
                Its folder and worlds are deleted. Backups are kept.
              </span>
            </span>
            <Button
              variant="destructive"
              disabled={!stopped || remove.isPending}
              title={stopped ? undefined : "Stop it first"}
              onClick={async () => {
                const ok = await confirm({
                  title: `Delete ${server.name}?`,
                  description:
                    "The server's folder, worlds included, is deleted. Its backups stay in Raptr's backups folder.",
                  confirm: "Delete it",
                  destructive: true,
                  typeToConfirm: server.name,
                });
                if (ok) remove.mutate();
              }}
            >
              <Trash2 data-icon="inline-start" /> Delete
            </Button>
          </div>
        </div>
      </Section>
    </>
  );
}
