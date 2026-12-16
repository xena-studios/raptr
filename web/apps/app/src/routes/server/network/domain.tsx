// Your own domain ("play.example.com"): the DNS records it needs, ready to copy, and a
// check of which are there.
import type { DomainCheckResult, NetworkInfoResult } from "@raptr/protocol";
import { useMutation } from "@tanstack/react-query";
import { AtSign, Search } from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";
import { Section } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { Address, copy, StatusIcon } from "./shared";

export function DomainSection({ server, net }: { server: ServerDetails; net: NetworkInfoResult }) {
  const { raptr, queryClient } = useMachine();
  const id = server.id;
  const [domain, setDomain] = useState(net.domain ?? "");
  const [result, setResult] = useState<DomainCheckResult | null>(null);
  useEffect(() => setDomain(net.domain ?? ""), [net.domain]);

  const check = useMutation({
    mutationFn: (d: string) => raptr.call("domain_check", { id, domain: d }),
    onSuccess: setResult,
    onError: (e) => toast.error("Couldn't check it", message(e)),
  });
  const save = useMutation({
    mutationFn: (d: string) => raptr.call("server_settings_set", { id, domain: d }),
    onSuccess: (_, d) => {
      void queryClient.invalidateQueries({ queryKey: ["network", id] });
      if (d) toast.success("Saved", "It's the address shown at the top now.");
      else {
        toast.success("Domain removed");
        setResult(null);
      }
    },
    onError: (e) => toast.error("Couldn't save it", message(e)),
  });

  const clean = domain.trim().toLowerCase();
  const changed = clean !== (net.domain ?? "");
  function submit(e: FormEvent) {
    e.preventDefault();
    if (!clean) return;
    check.mutate(clean);
    if (changed) save.mutate(clean);
  }

  return (
    <Section
      title="Your own domain"
      description="A name like play.yourname.com instead of numbers. Buy one from any domain company, then add the records below there."
    >
      <div id="domain" className="scroll-mt-6 overflow-hidden rounded-lg border bg-card">
        <form onSubmit={submit} className="flex flex-wrap items-center gap-2 p-4">
          <div className="relative min-w-56 flex-1">
            <AtSign className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
            <Input
              value={domain}
              onChange={(e) => setDomain(e.target.value)}
              placeholder="play.example.com"
              className="pl-8 font-mono"
              aria-label="Domain"
              spellCheck={false}
              autoCapitalize="off"
              autoComplete="off"
            />
          </div>
          {net.domain && !changed && (
            <Button
              type="button"
              size="sm"
              variant="ghost"
              onClick={() => {
                setDomain("");
                save.mutate("");
              }}
            >
              Remove
            </Button>
          )}
          <Button type="submit" size="sm" disabled={!clean || check.isPending}>
            <Search data-icon="inline-start" />
            {check.isPending ? "Checking…" : changed ? "Save and check" : "Check it"}
          </Button>
        </form>
        {result && (
          <div className="border-t">
            <div
              className={cn(
                "flex flex-wrap items-center gap-3 px-4 py-2.5 text-sm",
                result.works ? "bg-ok-wash" : "bg-warn-wash",
              )}
            >
              <StatusIcon status={result.works ? "ok" : "warn"} />
              <span className="flex-1">
                {result.works
                  ? "The domain leads to the server."
                  : "Add the missing records where you bought the domain. Changes can take up to an hour to show."}
              </span>
              <span className="text-xs text-muted-foreground">People type</span>
              <Address value={result.join_with} size="sm" />
            </div>
            <ul className="divide-y">
              {result.records.map((r) => (
                <li
                  key={`${r.type}-${r.name}`}
                  className="flex flex-wrap items-start gap-3 px-4 py-3"
                >
                  <StatusIcon
                    status={
                      r.status === "ok"
                        ? "ok"
                        : r.optional
                          ? "skipped"
                          : r.status === "wrong"
                            ? "fail"
                            : "warn"
                    }
                    className="mt-0.5"
                  />
                  <Badge variant="outline" className="mt-px font-mono">
                    {r.type}
                  </Badge>
                  <div className="grid min-w-0 flex-1 gap-1 text-xs sm:grid-cols-2">
                    <Field label="Name" value={r.name} />
                    <Field label="Value" value={r.value} />
                    {r.status === "wrong" && r.found && (
                      <p className="text-danger-text sm:col-span-2">
                        It holds <span className="font-mono">{r.found}</span> now. Change it to the
                        value above.
                      </p>
                    )}
                    {r.optional && r.status !== "ok" && (
                      <p className="text-muted-foreground sm:col-span-2">
                        Not needed: the game tries port 25565 by itself.
                      </p>
                    )}
                    {r.type === "SRV" && !r.optional && r.status !== "ok" && (
                      <p className="text-muted-foreground sm:col-span-2">
                        Needed because the port isn't the usual 25565. Some providers ask for its
                        parts separately: priority 0, weight 5, port {r.value.split(" ")[2]}, target{" "}
                        {r.value.split(" ")[3]}.
                      </p>
                    )}
                  </div>
                  <span
                    className={cn(
                      "w-14 shrink-0 text-right font-mono text-[0.6875rem] tracking-[0.08em] uppercase",
                      r.status === "ok" ? "text-ok-text" : "text-muted-foreground",
                    )}
                  >
                    {r.status === "ok"
                      ? "Found"
                      : r.status === "wrong"
                        ? "Wrong"
                        : r.optional
                          ? "Optional"
                          : "Missing"}
                  </span>
                </li>
              ))}
            </ul>
          </div>
        )}
      </div>
    </Section>
  );
}

function Field({ label, value }: { label: string; value: string }) {
  return (
    <button
      type="button"
      onClick={() => copy(value)}
      className="flex min-w-0 flex-col items-start rounded-md border bg-sunken px-2 py-1 text-left hover:border-brand/50"
      title="Copy"
    >
      <span className="font-mono text-[0.6875rem] tracking-[0.08em] text-muted-foreground uppercase">
        {label}
      </span>
      <span className="w-full truncate font-mono text-xs">{value}</span>
    </button>
  );
}
