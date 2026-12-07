import { useQuery } from "@tanstack/react-query";
import { Navigate, useParams } from "@tanstack/react-router";
import { Suspense } from "react";
import { Loading } from "@/components/empty";
import { q } from "@/lib/queries";
import { tabsFor } from "./tabs";

export function ServerTab() {
  const { id, tab } = useParams({ from: "/servers/$id/$tab" });
  const server = useQuery(q.server(id)).data;
  if (!server) return null;
  const found = tabsFor(server).find((t) => t.id === tab);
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
