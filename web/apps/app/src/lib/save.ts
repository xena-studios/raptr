// Saving a file on this computer that came from an engine (a download from another
// machine, a CA certificate): the desktop app asks where and writes it; a browser
// downloads it.
import { inDesktop } from "./raptr";
import { fromBase64 } from "./transfer";

/** Where to save `name` on this computer, from the desktop app's save dialog: the path,
 *  or null if the person cancelled (or there's no desktop app). For an engine on this
 *  computer, which can write there itself. */
export async function pickSavePath(name: string): Promise<string | null> {
  if (!inDesktop) return null;
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<string | null>("download_pick", { name });
}

/** Where to save `name`, then a writer for its pieces (base64) and a finish; null if
 *  the person cancelled. In a browser the pieces are kept as bytes (not text) until
 *  they're whole, then handed to the browser's own download. */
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
  const parts: Uint8Array[] = [];
  return {
    write: async (data) => {
      parts.push(fromBase64(data));
    },
    finish: () => {
      const url = URL.createObjectURL(new Blob(parts as BlobPart[]));
      parts.length = 0;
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
