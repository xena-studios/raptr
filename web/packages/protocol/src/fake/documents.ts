// The fake engine's MongoDB documents: collections of made-up documents per database,
// kept in relaxed extended JSON, shown as relaxed (to read) and canonical (to edit)
// extended JSON, found with a small filter reader (equality, $gt/$gte/$lt/$lte/$ne/$in/
// $exists), sorted, projected, and a pipeline of $match, $sort, $skip, $limit, $project
// and $count. Finds are read-only, like the engine's: $out and $merge are refused.

import type { MethodName, Methods } from "../gen/protocol";
import { ErrorCode, RpcError } from "../transport";

type Result<M extends MethodName> = Methods[M]["result"];
type Doc = { [field: string]: Json };
type Json = null | boolean | number | string | Json[] | Doc;
type Shown = Result<"database_documents">["documents"][number];

interface FakeCollection {
  docs: Doc[];
  /** A view: its documents are another collection's that match, and can't be changed. */
  view?: { on: string; filter: Doc };
}

/** The most of a document that's shown whole (the engine's is 256 KB). */
const DOCUMENT_MAX = 16 * 1024;

function failed(text: string): RpcError {
  return new RpcError(ErrorCode.Failed, text);
}

let counter = 0x1a2b3c;
/** A new ObjectId, later ones sorting after earlier ones (like the real ones). */
function objectId(): Doc {
  const time = Math.floor(Date.now() / 1000)
    .toString(16)
    .padStart(8, "0");
  counter += 1;
  return { $oid: `${time}a1b2c3d4e5${counter.toString(16).padStart(6, "0")}`.slice(0, 24) };
}

const oid = (n: number): Doc => ({
  $oid: `6758f0a0c0ffee00000000${n.toString(16).padStart(2, "0")}`,
});
const date = (iso: string): Doc => ({ $date: iso });

/** Documents to start with: players and their settings, a view of the rich ones, and
 *  an event too big to show whole. */
function sample(): Map<string, FakeCollection> {
  return new Map<string, FakeCollection>([
    [
      "players",
      {
        docs: [
          {
            _id: oid(1),
            name: "Notch",
            uuid: "069a79f4-44e9-4726-a5be-fca90e38aaf5",
            coins: 120,
            rank: "default",
            joined: date("2026-03-01T12:00:00.000Z"),
          },
          {
            _id: oid(2),
            name: "jeb_",
            uuid: "853c80ef-3c37-49fd-aa49-938b674adae6",
            coins: 5400,
            rank: "admin",
            joined: date("2026-02-11T09:30:00.000Z"),
            homes: [{ name: "base", x: 120, y: 64, z: -40 }],
          },
          {
            _id: oid(3),
            name: "Dinnerbone",
            uuid: "61699b2e-d327-4a01-9f1e-0ea8c3f06bc6",
            coins: 870.5,
            rank: "default",
            joined: date("2026-04-20T18:45:00.000Z"),
          },
        ],
      },
    ],
    [
      "settings",
      {
        docs: [
          { _id: "spawn", world: "world", x: 0, y: 70, z: 0 },
          { _id: "motd", text: "Welcome to Survival SMP!" },
        ],
      },
    ],
    ["rich_players", { docs: [], view: { on: "players", filter: { coins: { $gt: 1000 } } } }],
    [
      "events",
      {
        docs: [
          {
            _id: oid(9),
            kind: "crash",
            log: "java.lang.IllegalStateException: something broke\n".repeat(600),
          },
        ],
      },
    ],
  ]);
}

/** What the person typed as `what`: a JSON object (or a pipeline's array), or why not. */
function parseJson(text: string, what: string, array = false): Json {
  let value: Json;
  try {
    value = JSON.parse(text) as Json;
  } catch (e) {
    const why = e instanceof Error ? e.message : String(e);
    throw failed(
      `The ${what} isn't JSON (${why}). Write it as extended JSON: names and text in double quotes, like ${array ? '[{"$match": {"name": "Steve"}}]' : '{"name": "Steve"}'}.`,
    );
  }
  const fits = array ? Array.isArray(value) : isDoc(value);
  if (!fits)
    throw failed(
      `The ${what} must be ${array ? "a JSON array of stages: [ … ]" : "a JSON object: { … }"}.`,
    );
  return value;
}

function isDoc(v: Json | undefined): v is Doc {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

/** Canonical extended JSON (or relaxed) back to relaxed: numbers as numbers, dates as
 *  ISO text. */
function relax(v: Json): Json {
  if (Array.isArray(v)) return v.map(relax);
  if (!isDoc(v)) return v;
  const keys = Object.keys(v);
  if (keys.length === 1) {
    const [k] = keys;
    const x = v[k as string];
    if (
      (k === "$numberInt" || k === "$numberLong" || k === "$numberDouble") &&
      typeof x === "string"
    )
      return Number(x);
    if (k === "$date" && isDoc(x) && typeof x.$numberLong === "string")
      return { $date: new Date(Number(x.$numberLong)).toISOString() };
  }
  return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, relax(x)]));
}

/** Relaxed to canonical extended JSON: every number's type kept. */
function canonical(v: Json): Json {
  if (typeof v === "number")
    return Number.isInteger(v)
      ? Math.abs(v) < 2 ** 31
        ? { $numberInt: String(v) }
        : { $numberLong: String(v) }
      : { $numberDouble: String(v) };
  if (Array.isArray(v)) return v.map(canonical);
  if (!isDoc(v)) return v;
  if (typeof v.$oid === "string") return v;
  if (typeof v.$date === "string") return { $date: { $numberLong: String(Date.parse(v.$date)) } };
  return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, canonical(x)]));
}

const same = (a: Json | undefined, b: Json | undefined) =>
  JSON.stringify(relax(a ?? null)) === JSON.stringify(relax(b ?? null));

/** A value as something to compare and sort by. */
function sortable(v: Json | undefined): number | string {
  if (v === undefined || v === null) return -Infinity;
  if (typeof v === "number") return v;
  if (typeof v === "boolean") return v ? 1 : 0;
  if (typeof v === "string") return v;
  if (isDoc(v) && typeof v.$oid === "string") return v.$oid;
  if (isDoc(v) && typeof v.$date === "string") return Date.parse(v.$date);
  return JSON.stringify(v);
}

function compare(a: Json | undefined, b: Json | undefined): number {
  const x = sortable(a);
  const y = sortable(b);
  if (typeof x === typeof y) return x < y ? -1 : x > y ? 1 : 0;
  // Numbers before text, as MongoDB orders types.
  return typeof x === "number" ? -1 : 1;
}

/** A field by its dotted path ("homes.name" looks in each of an array's documents). */
function field(doc: Doc, path: string): Json | undefined {
  let at: Json | undefined = doc;
  for (const part of path.split(".")) {
    if (Array.isArray(at)) at = at.map((x) => (isDoc(x) ? (x[part] ?? null) : null));
    else if (isDoc(at)) at = at[part];
    else return undefined;
  }
  return at;
}

function matches(doc: Doc, filter: Doc): boolean {
  return Object.entries(filter).every(([k, want]) => {
    if (k === "$and" && Array.isArray(want)) return want.every((f) => isDoc(f) && matches(doc, f));
    if (k === "$or" && Array.isArray(want)) return want.some((f) => isDoc(f) && matches(doc, f));
    if (k.startsWith("$")) throw failed(`unknown top level operator: ${k}`);
    const have = field(doc, k);
    const ops = isDoc(want) && Object.keys(want).some((o) => o.startsWith("$")) ? want : null;
    const equal = (w: Json) =>
      Array.isArray(have) && !Array.isArray(w) ? have.some((h) => same(h, w)) : same(have, w);
    if (!ops || "$oid" in ops || "$date" in ops || "$numberInt" in ops || "$numberLong" in ops)
      return equal(want);
    return Object.entries(ops).every(([op, w]) => {
      const c = have === undefined ? null : compare(have, relax(w));
      switch (op) {
        case "$eq":
          return equal(w);
        case "$ne":
          return !equal(w);
        case "$gt":
          return c !== null && c > 0;
        case "$gte":
          return c !== null && c >= 0;
        case "$lt":
          return c !== null && c < 0;
        case "$lte":
          return c !== null && c <= 0;
        case "$in":
          return Array.isArray(w) && w.some(equal);
        case "$nin":
          return Array.isArray(w) && !w.some(equal);
        case "$exists":
          return (have !== undefined) === Boolean(w);
        default:
          throw failed(`unknown operator: ${op}`);
      }
    });
  });
}

function sorted(docs: Doc[], sort: Doc | null): Doc[] {
  const by = Object.entries(sort ?? { _id: 1 });
  return [...docs].sort((a, b) => {
    for (const [k, dir] of by) {
      const c = compare(field(a, k), field(b, k));
      if (c) return relax(dir) === -1 ? -c : c;
    }
    return 0;
  });
}

function project(doc: Doc, projection: Doc | null): Doc {
  if (!projection || !Object.keys(projection).length) return doc;
  const on = (v: Json) => v !== 0 && v !== false;
  const including = Object.entries(projection).some(([k, v]) => k !== "_id" && on(relax(v)));
  const idOut = "_id" in projection && !on(relax(projection._id ?? 1));
  const out: Doc = {};
  if (including) {
    if (!idOut && doc._id !== undefined) out._id = doc._id;
    for (const [k, v] of Object.entries(projection))
      if (k !== "_id" && on(relax(v)) && doc[k] !== undefined) out[k] = doc[k] as Json;
    return out;
  }
  for (const [k, v] of Object.entries(doc))
    if (!(k in projection) || on(relax(projection[k] ?? 1))) out[k] = v;
  if (idOut) delete out._id;
  return out;
}

/** A document as the browser shows it. */
function show(doc: Doc): Shown {
  const text = JSON.stringify(canonical(doc));
  const cut = text.length > DOCUMENT_MAX;
  const json = JSON.stringify(doc, null, 2);
  return {
    id: doc._id === undefined ? null : JSON.stringify(canonical(doc._id)),
    json: cut ? json.slice(0, DOCUMENT_MAX) : json,
    canonical: cut ? null : JSON.stringify(canonical(doc), null, 2),
    cut,
  };
}

function checkedCollection(name: string): string {
  const n = name.trim();
  const bad = (why: string) => failed(`"${n}" won't do as a collection: ${why}.`);
  if (!n) throw bad("give it a name");
  if (n.includes("$")) throw bad("it can't hold $ or a NUL character");
  if (n.startsWith("system.")) throw bad("system. collections are MongoDB's own");
  return n;
}

/** One MongoDB database's collections. */
export class FakeDocuments {
  private readonly collections = sample();

  constructor(private readonly name: string) {}

  private docsOf(name: string): Doc[] {
    const c = this.collections.get(name);
    if (!c) throw failed(`There's no collection ${name} in ${this.name}.`);
    if (c.view) return this.docsOf(c.view.on).filter((d) => matches(d, c.view?.filter ?? {}));
    return c.docs;
  }

  tables(): Result<"database_tables"> {
    return [...this.collections]
      .map(([name, c]) => {
        const docs = this.docsOf(name);
        return {
          name,
          schema: null,
          kind: c.view ? ("view" as const) : ("table" as const),
          rows_estimate: docs.length,
          size_bytes: c.view ? null : 4096 + docs.reduce((n, d) => n + JSON.stringify(d).length, 0),
        };
      })
      .sort((a, b) => a.name.localeCompare(b.name));
  }

  documents(p: {
    collection: string;
    filter?: string | null;
    sort?: string | null;
    offset?: number | null;
    limit?: number | null;
  }): Result<"database_documents"> {
    const filter = p.filter?.trim() ? (parseJson(p.filter, "filter") as Doc) : {};
    const sort = p.sort?.trim() ? (parseJson(p.sort, "sort") as Doc) : null;
    const offset = Math.max(0, p.offset ?? 0);
    const limit = Math.min(Math.max(1, p.limit ?? 50), 500);
    const all = sorted(
      this.docsOf(checkedCollection(p.collection)).filter((d) => matches(d, filter)),
      sort,
    );
    return {
      documents: all.slice(offset, offset + limit).map(show),
      offset,
      more: all.length > offset + limit,
    };
  }

  private writable(name: string): FakeCollection | undefined {
    const c = this.collections.get(name);
    if (c?.view) throw failed(`${name} is a view: its documents can't be changed.`);
    return c;
  }

  save(p: {
    collection: string;
    document_id?: string | null;
    document: string;
  }): Result<"database_document_save"> {
    const name = checkedCollection(p.collection);
    const doc = relax(parseJson(p.document, "document")) as Doc;
    const c = this.writable(name);
    if (p.document_id) {
      let id: Json;
      try {
        id = JSON.parse(p.document_id) as Json;
      } catch {
        throw failed("That document's _id isn't extended JSON.");
      }
      if (doc._id !== undefined && !same(doc._id, id))
        throw failed("A document's _id can't be changed: add it as a new document instead.");
      const i = c?.docs.findIndex((d) => same(d._id, id)) ?? -1;
      if (!c || i < 0) throw failed("That document isn't there any more.");
      c.docs[i] = { _id: relax(id), ...doc };
      return { message: "Saved.", document_id: JSON.stringify(canonical(relax(id))) };
    }
    const target = c ?? { docs: [] };
    if (!c) this.collections.set(name, target);
    const id = doc._id ?? objectId();
    if (target.docs.some((d) => same(d._id, id)))
      throw failed(
        `E11000 duplicate key error collection: ${this.name}.${name} index: _id_ dup key: { _id: ${JSON.stringify(id)} }`,
      );
    target.docs.push({ _id: id, ...doc });
    return { message: "Added.", document_id: JSON.stringify(canonical(id)) };
  }

  delete(p: { collection: string; document_id: string }): void {
    const c = this.writable(checkedCollection(p.collection));
    let id: Json;
    try {
      id = JSON.parse(p.document_id) as Json;
    } catch {
      throw failed("That document's _id isn't extended JSON.");
    }
    const i = c?.docs.findIndex((d) => same(d._id, id)) ?? -1;
    if (!c || i < 0) throw failed("That document isn't there any more.");
    c.docs.splice(i, 1);
  }

  find(p: {
    collection: string;
    filter?: string | null;
    projection?: string | null;
    sort?: string | null;
    pipeline?: string | null;
    limit?: number | null;
    offset?: number | null;
  }): { documents: Shown[]; more: boolean; offset: number } {
    const name = checkedCollection(p.collection);
    const limit = Math.min(Math.max(1, p.limit ?? 500), 5000);
    const offset = Math.max(0, Math.floor(p.offset ?? 0));
    const has = (t?: string | null) => Boolean(t?.trim());
    let docs: Doc[];
    if (has(p.pipeline)) {
      const stages = parseJson(p.pipeline as string, "pipeline", true) as Json[];
      if (stages.some((s) => isDoc(s) && ("$out" in s || "$merge" in s)))
        throw failed(
          "Finds are read-only: $out and $merge would write. Change documents one at a time instead.",
        );
      if (has(p.filter) || has(p.projection) || has(p.sort))
        throw failed("Give a pipeline, or a filter, projection and sort: not both.");
      docs = this.docsOf(name);
      for (const s of stages) {
        if (!isDoc(s) || Object.keys(s).length !== 1)
          throw failed('A pipeline stage must be an object with one field, like {"$match": {}}.');
        const [op, arg] = Object.entries(s)[0] as [string, Json];
        if (op === "$match" && isDoc(arg)) docs = docs.filter((d) => matches(d, arg));
        else if (op === "$sort" && isDoc(arg)) docs = sorted(docs, arg);
        else if (op === "$skip") docs = docs.slice(Number(relax(arg)));
        else if (op === "$limit") docs = docs.slice(0, Number(relax(arg)));
        else if (op === "$project" && isDoc(arg)) docs = docs.map((d) => project(d, arg));
        else if (op === "$count" && typeof arg === "string") docs = [{ [arg]: docs.length }];
        else throw failed(`Unrecognized pipeline stage name: '${op}'`);
      }
    } else {
      const filter = has(p.filter) ? (parseJson(p.filter as string, "filter") as Doc) : {};
      const projection = has(p.projection)
        ? (parseJson(p.projection as string, "projection") as Doc)
        : null;
      const sort = has(p.sort) ? (parseJson(p.sort as string, "sort") as Doc) : null;
      docs = sorted(
        this.docsOf(name).filter((d) => matches(d, filter)),
        sort,
      ).map((d) => project(d, projection));
    }
    // Skip what came before, then one past the limit tells whether there are more.
    const page = docs.slice(offset, offset + limit + 1);
    return {
      documents: page.slice(0, limit).map(show),
      more: page.length > limit,
      offset,
    };
  }

  /** What its users are doing now, like the engine's $currentOp. */
  operations(user: string): Result<"database_queries"> {
    return [
      {
        process: "1207",
        user,
        state: "query",
        seconds: 4,
        query: '{"find":"players","filter":{"coins":{"$gt":100}}}',
      },
      { process: "1208", user, state: "idle", seconds: 0, query: null },
    ];
  }
}
