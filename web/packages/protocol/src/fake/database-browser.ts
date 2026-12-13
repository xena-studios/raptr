// The fake engine's database browser: a few tables of made-up rows for MariaDB, MySQL
// and PostgreSQL databases (LuckPerms' for smp_luckperms), a tiny SQL reader for the editor
// (SELECT * FROM a table, and changes refused unless allowed, like the engine), running
// queries, Valkey keys of each type, MongoDB documents (in ./documents) and read-only
// users. All in memory.

import type { MethodName, Methods } from "../gen/protocol";
import { ErrorCode, RpcError } from "../transport";
import { FakeDocuments } from "./documents";

type Result<M extends MethodName> = Methods[M]["result"];
type Params<M extends MethodName> = Methods[M]["params"];
type Structure = Result<"database_table">;
type KeyType = Result<"database_keys">["keys"][number]["type"];
type Engine = Result<"db_hosts_list">[number]["engine"];

/** What the browser needs to know of a database, from the fake databases. */
export interface BrowserWorld {
  info(id: string): { engine: Engine; name: string; user: string; port: number };
}

interface FakeTable {
  structure: Structure;
  rows: (string | null)[][];
}

interface FakeKey {
  type: KeyType;
  ttl_ms: number | null;
  /** A string's text, or the items of the others. */
  text?: string;
  items?: { field: string | null; value: string; score: string | null }[];
}

function failed(text: string): RpcError {
  return new RpcError(ErrorCode.Failed, text);
}

function column(name: string, data_type: string, nullable = true, auto = false) {
  return { name, data_type, nullable, default: null, auto, binary: false };
}

/** Rows to start with: LuckPerms' tables, and a log without a primary key. */
function sampleTables(engine: Engine): Map<string, FakeTable> {
  const text = engine === "postgres" ? "character varying(36)" : "varchar(36)";
  const players: FakeTable = {
    structure: {
      name: "luckperms_players",
      schema: null,
      kind: "table",
      columns: [
        column("uuid", text, false),
        column("username", engine === "postgres" ? "character varying(16)" : "varchar(16)"),
        column("primary_group", engine === "postgres" ? "character varying(36)" : "varchar(36)"),
      ],
      primary_key: ["uuid"],
      indexes: [
        {
          name: engine === "postgres" ? "luckperms_players_pkey" : "PRIMARY",
          columns: ["uuid"],
          unique: true,
          primary: true,
        },
        {
          name: "luckperms_players_username",
          columns: ["username"],
          unique: false,
          primary: false,
        },
      ],
    },
    rows: [
      ["069a79f4-44e9-4726-a5be-fca90e38aaf5", "Notch", "default"],
      ["853c80ef-3c37-49fd-aa49-938b674adae6", "jeb_", "admin"],
      ["61699b2e-d327-4a01-9f1e-0ea8c3f06bc6", "Dinnerbone", null],
      ["c06f8906-4c8a-4911-9c29-ea1dbd1aab82", "NULL", "default"],
    ],
  };
  const perms: FakeTable = {
    structure: {
      name: "luckperms_user_permissions",
      schema: null,
      kind: "table",
      columns: [
        column("id", engine === "postgres" ? "integer" : "int(11)", false, true),
        column("uuid", text, false),
        column(
          "permission",
          engine === "postgres" ? "character varying(200)" : "varchar(200)",
          false,
        ),
        column("value", engine === "postgres" ? "boolean" : "tinyint(1)", false),
      ],
      primary_key: ["id"],
      indexes: [{ name: "PRIMARY", columns: ["id"], unique: true, primary: true }],
    },
    rows: [
      ["1", "853c80ef-3c37-49fd-aa49-938b674adae6", "luckperms.*", "1"],
      ["2", "069a79f4-44e9-4726-a5be-fca90e38aaf5", "essentials.fly", "0"],
    ],
  };
  const log: FakeTable = {
    structure: {
      name: "luckperms_actions",
      schema: null,
      kind: "table",
      columns: [column("time", "bigint", false), column("action", "text")],
      primary_key: [],
      indexes: [],
    },
    // Long enough to page through.
    rows: [
      ["1765540000", "jeb_ promoted Notch\tto default"],
      ...Array.from({ length: 1233 }, (_, i) => [
        String(1765540060 + i * 60),
        `Notch set luckperms.test.${i + 1} for Dinnerbone`,
      ]),
    ],
  };
  return new Map([
    [players.structure.name, players],
    [perms.structure.name, perms],
    [log.structure.name, log],
  ]);
}

function sampleKeys(): Map<string, FakeKey> {
  return new Map<string, FakeKey>([
    ["player:Notch", { type: "string", ttl_ms: null, text: '{"coins":120,"rank":"default"}' }],
    ["player:jeb_", { type: "string", ttl_ms: null, text: '{"coins":5400,"rank":"admin"}' }],
    [
      "session:4f2a",
      {
        type: "hash",
        ttl_ms: 1_740_000,
        items: [
          { field: "player", value: "Notch", score: null },
          { field: "server", value: "survival", score: null },
        ],
      },
    ],
    [
      "online",
      {
        type: "set",
        ttl_ms: null,
        items: [
          { field: null, value: "Notch", score: null },
          { field: null, value: "jeb_", score: null },
        ],
      },
    ],
    [
      "leaderboard",
      {
        type: "zset",
        ttl_ms: null,
        items: [
          { field: null, value: "jeb_", score: "5400" },
          { field: null, value: "Notch", score: "120" },
        ],
      },
    ],
    [
      "chat",
      {
        type: "stream",
        ttl_ms: null,
        items: [{ field: "1765540000000-0", value: "player=Notch\ntext=hi", score: null }],
      },
    ],
    [
      "queue:lobby",
      {
        type: "list",
        ttl_ms: null,
        items: [{ field: null, value: "Dinnerbone", score: null }],
      },
    ],
  ]);
}

/** `*` and `?` of a Valkey pattern, as a regular expression. */
function globToRegex(pattern: string): RegExp {
  const escaped = pattern.replace(/[.+^${}()|[\]\\]/g, "\\$&");
  return new RegExp(`^${escaped.replaceAll("*", ".*").replaceAll("?", ".")}$`);
}

const WRITES = /^(insert|update|delete|create|drop|alter|truncate|replace|grant|revoke|rename)\b/i;

export class FakeBrowser {
  private readonly tables = new Map<string, Map<string, FakeTable>>();
  private readonly keys = new Map<string, Map<string, FakeKey>>();
  private readonly readers = new Map<string, { user: string; password: string; created: string }>();
  private readonly running = new Map<string, Result<"database_queries">>();
  private readonly mongo = new Map<string, FakeDocuments>();

  constructor(private readonly world: BrowserWorld) {}

  private sql(id: string) {
    const info = this.world.info(id);
    if (info.engine === "valkey")
      throw failed("Valkey has keys, not tables: browse its keys instead.");
    if (info.engine === "mongodb")
      throw failed(
        "MongoDB has collections of documents, not tables: browse its documents instead.",
      );
    let tables = this.tables.get(id);
    if (!tables) {
      tables = info.name === "smp_luckperms" ? sampleTables(info.engine) : new Map();
      this.tables.set(id, tables);
    }
    return { info, tables };
  }

  private valkey(id: string) {
    const info = this.world.info(id);
    if (info.engine !== "valkey")
      throw failed("Only Valkey databases have keys: browse its tables instead.");
    let keys = this.keys.get(id);
    if (!keys) {
      keys = sampleKeys();
      this.keys.set(id, keys);
    }
    return keys;
  }

  private documentsOf(id: string): FakeDocuments {
    const info = this.world.info(id);
    if (info.engine !== "mongodb")
      throw failed("Only MongoDB databases have documents: browse its tables instead.");
    let docs = this.mongo.get(id);
    if (!docs) {
      docs = new FakeDocuments(info.name);
      this.mongo.set(id, docs);
    }
    return docs;
  }

  /** Finds run as a read-only user: the one added, or one made for them (not shown). */
  private readOnlyUser(id: string): string {
    return this.readers.get(id)?.user ?? `${this.world.info(id).user.slice(0, 29)}_ro`;
  }

  private table(id: string, name: string): FakeTable {
    const t = this.sql(id).tables.get(name);
    if (!t) throw failed(`There's no table ${name} in ${this.world.info(id).name}.`);
    return t;
  }

  private reader(id: string, asReader: boolean | undefined): void {
    if (asReader && !this.readers.has(id))
      throw failed(`${this.world.info(id).name} has no read-only user. Add one first.`);
  }

  private needsConfirm(confirm: boolean | undefined, what: string): void {
    if (!confirm) throw new RpcError(ErrorCode.NeedsConfirm, what);
  }

  tablesList({ id, as_reader }: Params<"database_tables">): Result<"database_tables"> {
    this.reader(id, as_reader);
    if (this.world.info(id).engine === "mongodb") return this.documentsOf(id).tables();
    return [...this.sql(id).tables.values()]
      .map((t) => ({
        name: t.structure.name,
        schema: null,
        kind: t.structure.kind,
        rows_estimate: t.rows.length,
        size_bytes: 16_384 + t.rows.length * 120,
      }))
      .sort((a, b) => a.name.localeCompare(b.name));
  }

  structure({ id, table, as_reader }: Params<"database_table">): Result<"database_table"> {
    this.reader(id, as_reader);
    return this.table(id, table).structure;
  }

  rows(p: Params<"database_rows">): Result<"database_rows"> {
    this.reader(p.id, p.as_reader);
    const t = this.table(p.id, p.table);
    const names = t.structure.columns.map((c) => c.name);
    const at = (c: string) => {
      const i = names.indexOf(c);
      if (i < 0) throw failed(`${p.table} has no column ${c}.`);
      return i;
    };
    let rows = [...t.rows];
    const f = p.filter;
    if (f) {
      const i = at(f.column);
      const v = f.value ?? "";
      rows = rows.filter((r) => {
        const x = r[i] ?? null;
        switch (f.op) {
          case "is_null":
            return x === null;
          case "not_null":
            return x !== null;
          case "equals":
            return x === v;
          case "not_equals":
            return x !== null && x !== v;
          case "contains":
            return x?.toLowerCase().includes(v.toLowerCase()) ?? false;
          case "starts_with":
            return x?.toLowerCase().startsWith(v.toLowerCase()) ?? false;
          case "greater":
            return x !== null && x > v;
          case "less":
            return x !== null && x < v;
        }
        return true;
      });
    }
    const sortBy = p.sort
      ? at(p.sort)
      : t.structure.primary_key[0]
        ? at(t.structure.primary_key[0])
        : -1;
    if (sortBy >= 0)
      rows.sort((a, b) => {
        const order = String(a[sortBy] ?? "").localeCompare(String(b[sortBy] ?? ""), undefined, {
          numeric: true,
        });
        return p.descending ? -order : order;
      });
    const offset = p.offset ?? 0;
    const limit = Math.min(p.limit ?? 100, 500);
    return {
      columns: names,
      rows: rows.slice(offset, offset + limit),
      cells: [],
      primary_key: t.structure.primary_key,
      offset,
      more: rows.length > offset + limit,
    };
  }

  private rowIndex(t: FakeTable, key: Record<string, string | undefined>): number {
    const pk = t.structure.primary_key;
    if (!pk.length)
      throw failed(
        `${t.structure.name} has no primary key, so its rows can't be changed here. Use SQL instead.`,
      );
    const names = t.structure.columns.map((c) => c.name);
    const i = t.rows.findIndex((r) => pk.every((c) => r[names.indexOf(c)] === key[c]));
    if (i < 0)
      throw failed(
        "That row isn't there any more (it was changed or deleted). Load the rows again.",
      );
    return i;
  }

  rowSave(p: Params<"database_row_save">): Result<"database_row_save"> {
    const t = this.table(p.id, p.table);
    const names = t.structure.columns.map((c) => c.name);
    for (const c of Object.keys(p.values))
      if (!names.includes(c)) throw failed(`${p.table} has no column ${c}.`);
    if (p.key) {
      const row = t.rows[this.rowIndex(t, p.key)];
      if (row) for (const [c, v] of Object.entries(p.values)) row[names.indexOf(c)] = v ?? null;
      return { message: "Saved." };
    }
    if (!t.structure.primary_key.length)
      throw failed(`${p.table} has no primary key, so rows can't be added here. Use SQL instead.`);
    t.rows.push(names.map((c) => p.values[c] ?? null));
    return { message: "Added." };
  }

  rowDelete(p: Params<"database_row_delete">): Result<"database_row_delete"> {
    this.needsConfirm(p.confirm, `This deletes a row of ${p.table}.`);
    const t = this.table(p.id, p.table);
    t.rows.splice(this.rowIndex(t, p.key), 1);
    return { message: "Deleted." };
  }

  query(p: Params<"database_query">): Result<"database_query"> {
    this.reader(p.id, p.as_reader);
    const { info, tables } = this.sql(p.id);
    const statements = p.sql
      .split(";")
      .map((s) => s.trim())
      .filter(Boolean);
    if (!statements.length) throw failed("There's no SQL to run.");
    const page = p.page ?? null;
    if (page && p.write)
      throw failed("Only read-only SQL is shown a page at a time: it runs again for each page.");
    const results: Result<"database_query">["results"] = [];
    const done = { statement: 0, result: 1, offset: 0, more: false, total: null };
    statements.forEach((s, i) => {
      const n = i + 1;
      if (page && n > page.statement) return;
      if (/^(commit|rollback|begin|start|end|abort)\b/i.test(s) && !p.write)
        throw failed(
          `Statement ${n} is ${s.split(/\s/)[0]?.toUpperCase()}, and the query is read-only. Allow changes to run it.`,
        );
      if (WRITES.test(s)) {
        if (p.as_reader)
          throw failed(
            `Statement ${n}: ${s.split(/\s/)[0]?.toUpperCase()} command denied to user '${this.readers.get(p.id)?.user}'`,
          );
        if (!p.write)
          throw failed(
            info.engine === "postgres"
              ? `Statement ${n}: cannot execute ${s.split(/\s/)[0]?.toUpperCase()} in a read-only transaction. The query is read-only: allow changes to run it.`
              : `Statement ${n}: Cannot execute statement in a READ ONLY transaction (1792 (25006)). The query is read-only: allow changes to run it.`,
          );
        results.push({ ...done, statement: n, columns: [], rows: [], cells: [], affected: 1 });
        return;
      }
      const from = /^select\s+\*\s+from\s+[`"]?(\w+)[`"]?/i.exec(s);
      if (from?.[1]) {
        const t = tables.get(from[1]);
        if (!t)
          throw failed(
            info.engine === "postgres"
              ? `Statement ${n}: relation "${from[1]}" does not exist`
              : `Statement ${n}: Table '${info.name}.${from[1]}' doesn't exist (1146 (42S02))`,
          );
        const max = Math.min(p.max_rows ?? 500, 5000);
        const offset = page?.statement === n ? page.offset : 0;
        results.push({
          statement: n,
          result: 1,
          columns: t.structure.columns.map((c) => c.name),
          rows: t.rows.slice(offset, offset + max),
          cells: [],
          affected: null,
          more: t.rows.length > offset + max,
          offset,
          total: t.rows.length,
        });
        return;
      }
      const select = /^select\s+(.+)$/is.exec(s);
      if (select?.[1]) {
        results.push({
          ...done,
          statement: n,
          columns: [select[1].trim()],
          rows: [[select[1].trim().replace(/^'(.*)'$/, "$1")]],
          cells: [],
          affected: null,
          total: 1,
        });
        return;
      }
      results.push({ ...done, statement: n, columns: [], rows: [], cells: [], affected: 0 });
    });
    if (page) {
      const one = results.find((r) => r.statement === page.statement && r.result === page.result);
      if (!one?.columns.length)
        throw failed(
          `Statement ${page.statement} has no result ${page.result} any more (its rows may have changed). Run it again.`,
        );
      return {
        results: [one],
        statements: statements.length,
        user: p.as_reader ? (this.readers.get(p.id)?.user ?? info.user) : info.user,
        read_only: true,
        elapsed_ms: 9,
      };
    }
    return {
      results,
      statements: statements.length,
      user: p.as_reader ? (this.readers.get(p.id)?.user ?? info.user) : info.user,
      read_only: !p.write,
      elapsed_ms: 12,
    };
  }

  queries({ id }: Params<"database_queries">): Result<"database_queries"> {
    const mongo = this.world.info(id).engine === "mongodb";
    const info = mongo ? this.world.info(id) : this.sql(id).info;
    let list = this.running.get(id);
    if (!list && mongo) {
      list = this.documentsOf(id).operations(info.user);
      this.running.set(id, list);
    }
    if (!list) {
      list = [
        {
          process: "41",
          user: info.user,
          state: info.engine === "postgres" ? "active" : "Query",
          seconds: 12,
          query: "SELECT * FROM luckperms_players WHERE username LIKE '%a%'",
        },
        {
          process: "42",
          user: info.user,
          state: info.engine === "postgres" ? "idle" : "Sleep",
          seconds: 3,
          query: null,
        },
      ];
      this.running.set(id, list);
    }
    return list;
  }

  kill({ id, process }: Params<"database_query_kill">): Result<"database_query_kill"> {
    const list = this.queries({ id });
    const i = list.findIndex((q) => q.process === process);
    if (i < 0) throw failed("That query isn't running any more.");
    list.splice(i, 1);
    return { message: "Stopped." };
  }

  keysList(p: Params<"database_keys">): Result<"database_keys"> {
    this.reader(p.id, p.as_reader);
    const re = globToRegex(p.pattern || "*");
    const all = [...this.valkey(p.id)]
      .filter(([k]) => re.test(k))
      .sort(([a], [b]) => a.localeCompare(b));
    const start = Number(p.cursor || "0");
    const count = Math.min(p.count ?? 100, 1000);
    const page = all.slice(start, start + count);
    const done = start + count >= all.length;
    return {
      keys: page.map(([key, v]) => ({ key, type: v.type, ttl_ms: v.ttl_ms, binary: false })),
      cursor: done ? "0" : String(start + count),
      done,
    };
  }

  key(p: Params<"database_key">): Result<"database_key"> {
    this.reader(p.id, p.as_reader);
    const k = this.valkey(p.id).get(p.key);
    if (!k) throw failed(`There's no key ${p.key} (any more).`);
    const items = k.items ?? [];
    return {
      key: p.key,
      type: k.type,
      ttl_ms: k.ttl_ms,
      length: k.type === "string" ? (k.text ?? "").length : items.length,
      text: k.type === "string" ? (k.text ?? "") : null,
      items,
      next: null,
      cut: false,
      binary: false,
    };
  }

  keySet(p: Params<"database_key_set">): Result<"database_key_set"> {
    const keys = this.valkey(p.id);
    const k = keys.get(p.key);
    if (k && k.type !== "string")
      throw failed(`${p.key} holds a ${k.type}: only strings can be set here.`);
    keys.set(p.key, {
      type: "string",
      ttl_ms: p.ttl_secs ? p.ttl_secs * 1000 : null,
      text: p.value,
    });
    return { message: "Saved." };
  }

  keyDelete(p: Params<"database_key_delete">): Result<"database_key_delete"> {
    this.needsConfirm(p.confirm, `This deletes the key ${p.key}.`);
    if (!this.valkey(p.id).delete(p.key)) throw failed(`There's no key ${p.key} (any more).`);
    return { message: "Deleted." };
  }

  documents(p: Params<"database_documents">): Result<"database_documents"> {
    this.reader(p.id, p.as_reader);
    return this.documentsOf(p.id).documents(p);
  }

  documentSave(p: Params<"database_document_save">): Result<"database_document_save"> {
    return this.documentsOf(p.id).save(p);
  }

  documentDelete(p: Params<"database_document_delete">): Result<"database_document_delete"> {
    this.needsConfirm(p.confirm, `This deletes a document of ${p.collection}.`);
    this.documentsOf(p.id).delete(p);
    return { message: "Deleted." };
  }

  find(p: Params<"database_find">): Result<"database_find"> {
    this.reader(p.id, p.as_reader);
    const found = this.documentsOf(p.id).find(p);
    return { ...found, user: this.readOnlyUser(p.id), elapsed_ms: 8 };
  }

  readerView({ id }: Params<"database_reader">): Result<"database_reader"> {
    const r = this.readers.get(id);
    if (!r) return null;
    const info = this.world.info(id);
    const scheme = {
      mariadb: "mysql",
      mysql: "mysql",
      postgres: "postgres",
      valkey: "redis",
      mongodb: "mongodb",
    }[info.engine];
    const url =
      info.engine === "valkey"
        ? `redis://${r.user}@127.0.0.1:${info.port}`
        : info.engine === "mongodb"
          ? `mongodb://${r.user}@127.0.0.1:${info.port}/${info.name}?authSource=${info.name}`
          : `${scheme}://${r.user}@127.0.0.1:${info.port}/${info.name}`;
    return {
      user: r.user,
      host: "127.0.0.1",
      port: info.port,
      database: info.name,
      url,
      created: r.created,
    };
  }

  readerAdd({ id }: Params<"database_reader_add">): Result<"database_reader_add"> {
    const info = this.world.info(id);
    if (this.readers.has(id)) throw failed(`${info.name} already has a read-only user.`);
    this.readers.set(id, {
      user: `${info.user.slice(0, 29)}_ro`,
      password: password(),
      created: new Date().toISOString(),
    });
    const view = this.readerView({ id });
    if (!view) throw failed("It wasn't added.");
    return view;
  }

  readerPassword({
    id,
    confirm,
  }: Params<"database_reader_password">): Result<"database_reader_password"> {
    void confirm;
    const r = this.readers.get(id);
    if (!r) throw failed(`${this.world.info(id).name} has no read-only user.`);
    return { password: r.password };
  }

  readerRotate({ id }: Params<"database_reader_rotate">): Result<"database_reader_rotate"> {
    const r = this.readers.get(id);
    if (!r) throw failed(`${this.world.info(id).name} has no read-only user.`);
    r.password = password();
    return { message: "New password set for the read-only user." };
  }

  readerRemove({
    id,
    confirm,
  }: Params<"database_reader_remove">): Result<"database_reader_remove"> {
    this.needsConfirm(confirm, "This removes the read-only user.");
    if (!this.readers.delete(id))
      throw failed(`${this.world.info(id).name} has no read-only user.`);
    return { message: "Removed." };
  }
}

function password(): string {
  const chars = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789";
  let out = "";
  for (let i = 0; i < 32; i++) out += chars[Math.floor(Math.random() * chars.length)];
  return out;
}
