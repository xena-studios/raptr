// A Minecraft server's people: who's on, the whitelist, operators and bans.
import type { PlayerActionParams } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { Ban, Crown, ShieldCheck, UserMinus, UserPlus, Users } from "lucide-react";
import { type FormEvent, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Empty, Failed, Loading } from "@/components/empty";
import { Rows, SwitchRow } from "@/components/form";
import { Section } from "@/components/page";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import { q } from "@/lib/queries";
import { raptr } from "@/lib/raptr";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";

type Action = PlayerActionParams["action"];

export default function PlayersTab({ server }: { server: ServerDetails }) {
  const id = server.id;
  const players = useQuery(q.players(id));
  const { prompt } = useConfirm();
  const act = useAction({
    run: (p: { action: Action; player?: string; reason?: string }) =>
      raptr.call("player_action", { id, ...p }),
    done: (r) => (r.outcome === "failed" ? undefined : r.message || "Done"),
    onDone: (r) => r.outcome === "failed" && toast.error("That didn't work", r.message),
    refresh: [["players", id]],
  });

  if (players.isPending)
    return (
      <div className="p-6">
        <Loading />
      </div>
    );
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
      label: "Reason (shown to them)",
      initial: "Banned",
      confirm: "Ban",
      destructive: true,
    });
    if (reason !== null) act.mutate({ action: "ban", player: name, reason });
  }

  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-8 p-6">
      <Section title={`Online · ${p.online_count}/${p.max}`}>
        {!p.running && <p className="text-sm text-muted-foreground">The server isn't running.</p>}
        {p.running && p.online.length === 0 && (
          <Empty icon={Users} title="Nobody's on">
            Share the address in the header to invite people.
          </Empty>
        )}
        {p.online.length > 0 && (
          <ul className="divide-y rounded-lg border bg-card">
            {p.online.map((name) => (
              <li key={name} className="flex items-center gap-3 px-4 py-2">
                <Avatar name={name} />
                <span className="flex-1 text-sm">{name}</span>
                <DropdownMenu>
                  <DropdownMenuTrigger render={<Button variant="outline" size="sm" />}>
                    Manage
                  </DropdownMenuTrigger>
                  <DropdownMenuContent align="end">
                    <DropdownMenuItem onClick={() => act.mutate({ action: "kick", player: name })}>
                      <UserMinus /> Kick
                    </DropdownMenuItem>
                    {!bedrock && (
                      <>
                        <DropdownMenuItem
                          onClick={() => act.mutate({ action: "op", player: name })}
                        >
                          <Crown /> Make operator
                        </DropdownMenuItem>
                        <DropdownMenuItem variant="destructive" onClick={() => void ban(name)}>
                          <Ban /> Ban
                        </DropdownMenuItem>
                      </>
                    )}
                  </DropdownMenuContent>
                </DropdownMenu>
              </li>
            ))}
          </ul>
        )}
      </Section>

      <Section title={bedrock ? "Allowlist" : "Whitelist"}>
        <Rows>
          <SwitchRow
            label={`Only people on the ${list} can join`}
            help={`Everyone else is turned away. Add your friends first.`}
            checked={p.whitelist_on}
            onChange={(on) => act.mutate({ action: on ? "whitelist_on" : "whitelist_off" })}
          />
        </Rows>
        <AddPlayer
          label={`Add to the ${list}`}
          onAdd={(name) => act.mutate({ action: "whitelist_add", player: name })}
        />
        <NameList
          names={p.whitelist.map((w) => w.name)}
          empty={`Nobody on the ${list} yet.`}
          action="Remove"
          onAction={(name) => act.mutate({ action: "whitelist_remove", player: name })}
        />
      </Section>

      {!bedrock && (
        <>
          <Section title="Operators" description="Operators can use every command in the game.">
            <AddPlayer
              label="Make someone an operator"
              onAdd={(name) => act.mutate({ action: "op", player: name })}
            />
            <NameList
              names={p.ops.map((o) => o.name)}
              empty="No operators."
              action="Remove"
              icon={ShieldCheck}
              onAction={(name) => act.mutate({ action: "deop", player: name })}
            />
          </Section>
          <Section title="Banned">
            <AddPlayer label="Ban someone" onAdd={(name) => void ban(name)} />
            <NameList
              names={p.banned.map((b) => b.name)}
              empty="Nobody's banned."
              action="Unban"
              icon={Ban}
              onAction={(name) => act.mutate({ action: "unban", player: name })}
            />
          </Section>
        </>
      )}
    </div>
  );
}

function Avatar({ name }: { name: string }) {
  return (
    <span className="grid size-6 place-items-center rounded bg-brand-wash font-mono text-[0.65rem] font-semibold text-brand uppercase">
      {name.slice(0, 2)}
    </span>
  );
}

function AddPlayer({ label, onAdd }: { label: string; onAdd: (name: string) => void }) {
  const [name, setName] = useState("");
  function submit(e: FormEvent) {
    e.preventDefault();
    const n = name.trim();
    if (!n) return;
    onAdd(n);
    setName("");
  }
  return (
    <form onSubmit={submit} className="flex gap-2">
      <Input
        placeholder="Player name"
        value={name}
        onChange={(e) => setName(e.target.value)}
        aria-label={label}
        maxLength={32}
      />
      <Button type="submit" variant="outline" disabled={!name.trim()}>
        <UserPlus data-icon="inline-start" /> Add
      </Button>
    </form>
  );
}

function NameList({
  names,
  empty,
  action,
  icon: Icon,
  onAction,
}: {
  names: string[];
  empty: string;
  action: string;
  icon?: typeof Ban;
  onAction: (name: string) => void;
}) {
  if (names.length === 0) return <p className="text-sm text-muted-foreground">{empty}</p>;
  return (
    <ul className="flex flex-wrap gap-2">
      {names.map((n) => (
        <li
          key={n}
          className="flex items-center gap-2 rounded-md border bg-card py-1 pr-1 pl-2 text-sm"
        >
          {Icon ? <Icon className="size-3.5 text-muted-foreground" /> : <Avatar name={n} />}
          {n}
          <Button variant="ghost" size="xs" onClick={() => onAction(n)}>
            {action}
          </Button>
        </li>
      ))}
    </ul>
  );
}
