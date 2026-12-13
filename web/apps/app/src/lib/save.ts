// Saving a file on this computer that came from an engine (a download from another
// machine, a CA certificate): the desktop app asks where and writes it; a browser
// downloads it.
import { inDesktop } from "./raptr";

/** Where to save `name`, then a writer for its pieces (base64) and a finish; null if
 *  the person cancelled. */
export async function saveAs(name: string): Promise<{
  write: (data: string, offset: number) => Promise<void>;
  finish: () => string | null;
} | null> {
  if (inDesktop) {
    const { invoke } = await import("@tauri-apps/api/core");
    const to = await invoke<string | null>("download_pick", { name });
    if (!to) return null;
    return {
      write: (data, offset) => invoke("download_write", { path: to, offset, data }),
      finish: () => to,
    };
  }
  const parts: string[] = [];
  return {
    write: async (data) => {
      parts.push(data);
    },
    finish: () => {
      const bytes = parts.map((p) => Uint8Array.from(atob(p), (c) => c.charCodeAt(0)));
      const url = URL.createObjectURL(new Blob(bytes as BlobPart[]));
      const a = document.createElement("a");
      a.href = url;
      a.download = name;
      a.click();
      setTimeout(() => URL.revokeObjectURL(url), 10_000);
      return null;
    },
  };
}

/** Saves a text file on this computer; resolves with where (null in a browser or when
 *  cancelled). */
export async function saveText(name: string, text: string): Promise<string | null | false> {
  const save = await saveAs(name);
  if (!save) return false;
  const bytes = new TextEncoder().encode(text);
  let binary = "";
  for (const b of bytes) binary += String.fromCharCode(b);
  await save.write(btoa(binary), 0);
  return save.finish();
}
