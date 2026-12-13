// Uploading files from this computer to another machine's server, and downloading them
// back, in pieces (lib/transfer.ts), with their progress above the file list. They carry
// on while you look at other tabs.
import { RpcError } from "@raptr/protocol";
import { Download, Upload, X } from "lucide-react";
import { useRef, useSyncExternalStore } from "react";
import { useConfirm } from "@/components/confirm";
import { toast } from "@/components/ui/toast";
import { message } from "@/lib/errors";
import { bytes } from "@/lib/format";
import type { Machine } from "@/lib/machine";
import { inDesktop } from "@/lib/raptr";
import { download, fromBase64, upload } from "@/lib/transfer";
import { refreshFiles } from "./model";

export interface Transfer {
  key: number;
  kind: "upload" | "download";
  name: string;
  done: number;
  total: number;
  abort: AbortController;
}

let next = 1;
const transfers = new Map<string, Transfer[]>();
const listeners = new Set<() => void>();
const none: Transfer[] = [];

function changed(where: string, list: Transfer[]) {
  if (list.length) transfers.set(where, list);
  else transfers.delete(where);
  for (const l of listeners) l();
}

function track(where: string, t: Transfer): (done: number, total: number) => void {
  changed(where, [...(transfers.get(where) ?? []), t]);
  return (done, total) =>
    changed(
      where,
      (transfers.get(where) ?? []).map((x) => (x.key === t.key ? { ...x, done, total } : x)),
    );
}

function untrack(where: string, key: number) {
  changed(
    where,
    (transfers.get(where) ?? []).filter((x) => x.key !== key),
  );
}

const whereOf = (machine: Machine, id: string) => `${machine.id}/${id}`;

/** A server's uploads and downloads under way. */
export function useTransfers(machine: Machine, id: string): Transfer[] {
  const where = whereOf(machine, id);
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => transfers.get(where) ?? none,
  );
}

const joinPath = (dir: string, name: string) => (dir ? `${dir}/${name}` : name);
const stopped = (e: unknown) => e instanceof DOMException && e.name === "AbortError";

/** Uploads files into `dir` of a server, one after another; asks before replacing. */
export async function uploadFiles(
  machine: Machine,
  id: string,
  dir: string,
  files: File[],
  confirmReplace: (name: string) => Promise<boolean>,
): Promise<void> {
  const where = whereOf(machine, id);
  let done = 0;
  for (const file of files) {
    const t: Transfer = {
      key: next++,
      kind: "upload",
      name: file.name,
      done: 0,
      total: file.size,
      abort: new AbortController(),
    };
    const progress = track(where, t);
    const begin = (overwrite: boolean) => () =>
      machine.raptr.call("file_upload_begin", {
        id,
        path: joinPath(dir, file.name),
        size: file.size,
        overwrite,
      });
    try {
      try {
        await upload(machine.raptr, file, begin(false), progress, t.abort.signal);
      } catch (e) {
        // There's one by that name already: replace it, if that's what's wanted.
        if (!(e instanceof RpcError) || !/exists|already/i.test(e.message)) throw e;
        if (!(await confirmReplace(file.name))) continue;
        await upload(machine.raptr, file, begin(true), progress, t.abort.signal);
      }
      done++;
    } catch (e) {
      if (!stopped(e)) toast.error(`Couldn't upload ${file.name}`, message(e));
    } finally {
      untrack(where, t.key);
    }
  }
  refreshFiles(machine, id);
  if (done) toast.success(done === 1 ? `Uploaded ${files[0]?.name}` : `Uploaded ${done} files`);
}

/** Downloads one of a server's files to this computer. */
export async function downloadFile(machine: Machine, id: string, path: string): Promise<void> {
  const name = path.split("/").pop() || "download";
  const where = whereOf(machine, id);
  let save: { write: (data: string, offset: number) => Promise<void>; finish: () => void };
  if (inDesktop) {
    // Where to put it, then each piece straight to that file (crates/raptr-desktop).
    const { invoke } = await import("@tauri-apps/api/core");
    const to = await invoke<string | null>("download_pick", { name });
    if (!to) return;
    save = {
      write: (data, offset) => invoke("download_write", { path: to, offset, data }),
      finish: () => toast.success(`Downloaded ${name}`, to),
    };
  } else {
    const parts: Uint8Array[] = [];
    save = {
      write: async (data) => {
        parts.push(fromBase64(data));
      },
      finish: () => {
        const url = URL.createObjectURL(new Blob(parts as BlobPart[]));
        const a = document.createElement("a");
        a.href = url;
        a.download = name;
        a.click();
        setTimeout(() => URL.revokeObjectURL(url), 10_000);
        toast.success(`Downloaded ${name}`);
      },
    };
  }
  const t: Transfer = {
    key: next++,
    kind: "download",
    name,
    done: 0,
    total: 0,
    abort: new AbortController(),
  };
  const progress = track(where, t);
  try {
    await download(machine.raptr, id, path, save.write, progress, t.abort.signal);
    save.finish();
  } catch (e) {
    if (!stopped(e)) toast.error(`Couldn't download ${name}`, message(e));
  } finally {
    untrack(where, t.key);
  }
}

/** Uploads and downloads under way, above the list. */
export function UploadsStrip({ machine, id }: { machine: Machine; id: string }) {
  const list = useTransfers(machine, id);
  if (!list.length) return null;
  return (
    <ul aria-label="Transfers" className="flex flex-col gap-1 border-b px-4 py-2 text-xs">
      {list.map((t) => {
        const pct = t.total ? Math.round((t.done / t.total) * 100) : 0;
        return (
          <li key={t.key} className="flex items-center gap-2">
            {t.kind === "upload" ? (
              <Upload className="size-3.5 shrink-0 text-muted-foreground" />
            ) : (
              <Download className="size-3.5 shrink-0 text-muted-foreground" />
            )}
            <span className="min-w-0 flex-1 truncate">
              {t.kind === "upload" ? "Uploading" : "Downloading"} {t.name}
            </span>
            <span className="tabular-nums text-muted-foreground">
              {bytes(t.done)}
              {t.total ? ` of ${bytes(t.total)}` : ""}
            </span>
            <span
              role="progressbar"
              aria-label={`${t.name}: ${pct}%`}
              aria-valuenow={pct}
              aria-valuemin={0}
              aria-valuemax={100}
              className="h-1 w-24 overflow-hidden rounded-full bg-muted"
            >
              <span className="block h-full bg-brand" style={{ width: `${pct}%` }} />
            </span>
            <button
              type="button"
              aria-label={`Stop ${t.name}`}
              onClick={() => t.abort.abort()}
              className="grid size-5 place-items-center rounded text-muted-foreground hover:text-foreground"
            >
              <X className="size-3" />
            </button>
          </li>
        );
      })}
    </ul>
  );
}

/** A hidden file picker, and a function that opens it and uploads what's picked. */
export function useUploadPicker(machine: Machine, id: string) {
  const input = useRef<HTMLInputElement>(null);
  const target = useRef("");
  const { confirm } = useConfirm();
  const replace = (name: string) =>
    confirm({
      title: `Replace ${name}?`,
      description: "There's a file with that name in this folder already.",
      confirm: "Replace it",
      destructive: true,
    });
  const element = (
    <input
      ref={input}
      type="file"
      multiple
      hidden
      aria-hidden="true"
      tabIndex={-1}
      onChange={(e) => {
        const files = [...(e.target.files ?? [])];
        e.target.value = "";
        if (files.length) void uploadFiles(machine, id, target.current, files, replace);
      }}
    />
  );
  return {
    element,
    pick: (dir: string) => {
      target.current = dir;
      input.current?.click();
    },
  };
}
