// Short names for the protocol's shapes the screens pass around.
import type { Event, ListServersResult, ServerStatusResult } from "@raptr/protocol";

export type ServerSummary = ListServersResult[number];
export type ServerDetails = ServerStatusResult;
export type ServerState = ServerSummary["state"];
export type Players = NonNullable<ServerSummary["players"]>;
export type Diagnosis = NonNullable<ServerDetails["diagnosis"]>;
export type Fix = NonNullable<Diagnosis["fix"]>;
export type ConsoleLine = Extract<Event, { type: "console" }>["line"];
export type AddonKind = ServerDetails["addon_kinds"][number];
