// The first screen: every server at a glance, or, with none yet, the welcome.
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Plus } from "lucide-react";
import { Failed, Loading } from "@/components/empty";
import { PageHeader } from "@/components/page";
import { StateLabel } from "@/components/state";
import { buttonVariants } from "@/components/ui/button";
import { gameLine } from "@/lib/format";
import { q } from "@/lib/queries";
import { Welcome } from "./welcome";

export function Home() {
  const servers = useQuery(q.servers());
  if (servers.isPending)
    return (
      <div className="p-8">
        <Loading />
      </div>
    );
  if (servers.isError)
    return (
      <div className="p-8">
        <Failed error={servers.error} retry={() => void servers.refetch()} />
      </div>
    );
  if (servers.data.length === 0) return <Welcome />;
  return (
    <div className="h-full overflow-y-auto">
      <div data-tauri-drag-region="deep" className="h-6" />
      <div className="mx-auto flex max-w-5xl flex-col gap-6 px-8 pb-10">
        <PageHeader
          eyebrow="This computer"
          title="Your servers"
          actions={
            <Link to="/new" className={buttonVariants()}>
              <Plus data-icon="inline-start" /> New server
            </Link>
          }
        />
        <ul className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
          {servers.data.map((s) => (
            <li key={s.id}>
              <Link
                to="/servers/$id"
                params={{ id: s.id }}
                className="flex h-full flex-col gap-3 rounded-lg border bg-card p-4 transition-colors hover:border-brand/50"
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <p className="truncate font-medium">{s.name}</p>
                    <p className="truncate text-sm text-muted-foreground">
                      {gameLine(s) || s.recipe}
                    </p>
                  </div>
                  <StateLabel state={s.state} />
                </div>
                <div className="mt-auto flex items-center justify-between font-mono text-xs text-muted-foreground">
                  <span>{s.port ? `port ${s.port}` : ""}</span>
                  {s.players && s.state === "running" && (
                    <span className="tabular-nums">
                      {s.players.online}/{s.players.max} playing
                    </span>
                  )}
                </div>
              </Link>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}
