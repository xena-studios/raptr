// Machines in the app: each engine the app talks to gets its own client, query cache and
// event stream (a `Live`), handed to the screens by <MachineProvider>. Outside one,
// everything is this computer's engine, exactly as before there were machines.
import {
  type ConnectionState,
  changesWhatRuns,
  isCloudMachine,
  isUsable,
  LOCAL,
  LOCAL_ONLY,
  type Machines,
  type MethodName,
  PERMISSIONS,
  type RaptrClient,
} from "@raptr/protocol";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createContext,
  type ReactNode,
  useContext,
  useEffect,
  useState,
  useSyncExternalStore,
} from "react";
import { useNativeLocked, usePerm } from "./caller";
import { type DbSample, Live, localLive, type Sample } from "./live";
import {
  q as localQ,
  queryClient as localQueryClient,
  type Queries,
  queriesFor,
  refreshServer,
} from "./queries";
import { clientFor, forgetClient, raptr as localRaptr, machines } from "./raptr";
import { noteHello } from "./twins";

export { LOCAL };

/** One engine, as the screens use it. */
export interface Machine {
  /** "local" for this computer's engine, otherwise its id in the machines list. */
  id: string;
  /** Another computer, reached over SSH or through Raptr Cloud. */
  remote: boolean;
  raptr: RaptrClient;
  q: Queries;
  queryClient: QueryClient;
  live: Live;
  /** Everything about one server, after it changed a lot (a restore, a switch of world). */
  refreshServer: (id: string) => void;
}

// This computer's hello says whether it's linked to Raptr Cloud (so its Cloud twin hides).
localQueryClient.getQueryCache().subscribe((e) => {
  if (e.query.queryKey[0] === "hello" && e.type === "updated") noteHello(LOCAL, e.query.state.data);
});

let local: Machine | undefined;
const remotes = new Map<string, Machine & { unwatch: () => void }>();

function localMachine(): Machine {
  local ??= {
    id: LOCAL,
    remote: false,
    raptr: localRaptr,
    q: localQ,
    queryClient: localQueryClient,
    live: localLive,
    refreshServer: (id) => refreshServer(id, localQueryClient),
  };
  return local;
}

/** A machine's client, cache and events (made the first time it's asked for). */
export function machineFor(id: string): Machine {
  if (id === LOCAL) return localMachine();
  const known = remotes.get(id);
  if (known) return known;
  const raptr = clientFor(id);
  const queryClient = new QueryClient({
    defaultOptions: {
      queries: {
        staleTime: Number.POSITIVE_INFINITY,
        retry: 1,
        refetchOnWindowFocus: false,
        // Kept while the connection drops: the screens show what they last knew.
        gcTime: 30 * 60_000,
      },
    },
  });
  const live = new Live(raptr, queryClient, `${id}: `);
  live.start();
  // An SSH machine's hello says whether it's also one of the account's Cloud machines.
  const stopTwins = isCloudMachine(id)
    ? () => {}
    : queryClient.getQueryCache().subscribe((e) => {
        if (e.query.queryKey[0] === "hello" && e.type === "updated")
          noteHello(id, e.query.state.data);
      });
  // Coming back after a drop: what changed meanwhile is fetched again.
  let usable = false;
  let unwatch = () => {};
  let gone = false;
  void machines.then((m) => {
    if (gone) return;
    usable = isUsable(m.state(id));
    unwatch = m.onState(id, (state) => {
      const now = isUsable(state);
      if (now && !usable) void queryClient.invalidateQueries();
      usable = now;
    });
  });
  const machine = {
    id,
    remote: true,
    raptr,
    q: queriesFor(raptr),
    queryClient,
    live,
    refreshServer: (server: string) => refreshServer(server, queryClient),
    unwatch: () => {
      gone = true;
      unwatch();
      stopTwins();
    },
  };
  remotes.set(id, machine);
  return machine;
}

/** Drops a removed machine's connection, cache and events. */
export function forgetMachine(id: string): void {
  const machine = remotes.get(id);
  if (!machine) return;
  remotes.delete(id);
  machine.unwatch();
  machine.live.close();
  machine.queryClient.clear();
  forgetClient(id);
}

const MachineContext = createContext<Machine | null>(null);

/** Gives the screens inside it one machine's client, cache and events. */
export function MachineProvider({ id, children }: { id: string; children: ReactNode }) {
  const machine = machineFor(id);
  return (
    <MachineContext.Provider value={machine}>
      <QueryClientProvider client={machine.queryClient}>{children}</QueryClientProvider>
    </MachineContext.Provider>
  );
}

/** The machine the screen is about (this computer's outside a provider). */
export function useMachine(): Machine {
  return useContext(MachineContext) ?? localMachine();
}

/** Whether the screen's machine can do a method: methods that need this computer (open
 *  in your editor, a local file picker) are only for this computer's engine, and through
 *  Raptr Cloud only what the person's role and grants allow (on `server`, when given). */
export function useCan(): (method: MethodName, server?: string) => boolean {
  const { remote } = useMachine();
  const can = usePerm();
  const locked = useNativeLocked();
  return (method, server) =>
    (!remote || !LOCAL_ONLY.has(method)) &&
    can(PERMISSIONS[method], server) &&
    !(server && locked(server) && changesWhatRuns(method, {}));
}

/** A server's recent stats; re-renders on each new sample. */
export function useStats(id: string): Sample[] {
  const { live } = useMachine();
  return useSyncExternalStore(live.subscribeStats, () => live.statsOf(id));
}

/** A database host's recent numbers (while its page is open); re-renders on each. */
export function useDbStats(id: string): DbSample[] {
  const { live } = useMachine();
  return useSyncExternalStore(live.subscribeStats, () => live.dbStatsOf(id));
}

const connected: ConnectionState = { state: "connected" };

/** How the connection to a machine is doing (this computer's is always connected). */
export function useConnection(id: string): ConnectionState {
  const [state, setState] = useState<ConnectionState>(
    id === LOCAL ? connected : { state: "connecting" },
  );
  useEffect(() => {
    if (id === LOCAL) {
      setState(connected);
      return;
    }
    let stop: (() => void) | undefined;
    let done = false;
    void machines.then((m: Machines) => {
      if (done) return;
      setState(m.state(id));
      stop = m.onState(id, setState);
    });
    return () => {
      done = true;
      stop?.();
    };
  }, [id]);
  return state;
}

/** Connects to a machine again now. */
export async function reconnect(id: string): Promise<void> {
  await (await machines).reconnect(id);
}
