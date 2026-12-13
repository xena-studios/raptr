import { NATIVE_LOCKED } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { useParams } from "@tanstack/react-router";
import { Suspense } from "react";
import { Loading } from "@/components/empty";
import { NativeNotice } from "@/components/native-notice";
import { useNativeLocked, usePerm } from "@/lib/caller";
import { Navigate } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import { tabsFor } from "./tabs";

export function ServerTab() {
  const { q } = useMachine();
  const { id, tab } = useParams({ strict: false }) as { id: string; tab: string };
  const server = useQuery(q.server(id)).data;
  // Tabs someone may use but not here (add-ons on a server on the computer itself) show
  // why instead of disappearing.
  const can = usePerm({ held: true });
  const locked = useNativeLocked()(id);
  if (!server) return null;
  const found = tabsFor(server, can).find((t) => t.id === tab);
  if (!found) return <Navigate to="/servers/$id/$tab" params={{ id, tab: "console" }} replace />;
  if (locked && found.perm && NATIVE_LOCKED.has(found.perm))
    return (
      <div className="mx-auto max-w-3xl p-6">
        <NativeNotice />
      </div>
    );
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
