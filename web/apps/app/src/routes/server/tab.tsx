import { useQuery } from "@tanstack/react-query";
import { useParams } from "@tanstack/react-router";
import { Suspense } from "react";
import { Loading } from "@/components/empty";
import { usePerm } from "@/lib/caller";
import { Navigate } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import { tabsFor } from "./tabs";

export function ServerTab() {
  const { q } = useMachine();
  const { id, tab } = useParams({ strict: false }) as { id: string; tab: string };
  const server = useQuery(q.server(id)).data;
  const can = usePerm();
  if (!server) return null;
  const found = tabsFor(server, can).find((t) => t.id === tab);
  if (!found) return <Navigate to="/servers/$id/$tab" params={{ id, tab: "console" }} replace />;
  const Component = found.component;
  return (
    <Suspense
      fallback={
        <div className="p-6">
          <Loading />
        </div>
      }
    >
      <Component server={server} />
    </Suspense>
  );
}
