// Moving files to and from another machine's engine in pieces (file_upload_* and
// file_download), since it can't read a path on this computer. Each piece is at most the
// engine's chunk size; a dropped connection mid-upload carries on where it stopped.
import type { RaptrClient } from "@raptr/protocol";
import { Sha256 } from "./sha256";

/** Bytes as base64, in slices (String.fromCharCode takes only so many arguments). */
export function toBase64(bytes: Uint8Array): string {
  let text = "";
  for (let i = 0; i < bytes.length; i += 0x8000)
    text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(text);
}

export function fromBase64(data: string): Uint8Array {
  const text = atob(data);
  const bytes = new Uint8Array(text.length);
  for (let i = 0; i < text.length; i++) bytes[i] = text.charCodeAt(i);
  return bytes;
}

/** How many bytes a base64 text holds. */
export function base64Length(data: string): number {
  const pad = data.endsWith("==") ? 2 : data.endsWith("=") ? 1 : 0;
  return (data.length / 4) * 3 - pad;
}

export type Progress = (done: number, total: number) => void;

/** The most a piece carries: 512 KiB is about 683 KiB as base64, so a piece fits a Raptr
 *  Cloud message (768 KiB of plaintext; docs/link-protocol.md) as well as an SSH line. */
export const PIECE = 512 * 1024;

/** A started upload, from file_upload_begin or staging_upload_begin. */
interface Started {
  upload: string;
  chunk_size: number;
}

/** Sends `file` to an upload that `begin` starts; resolves with where it ended up. */
export async function upload(
  raptr: RaptrClient,
  file: Blob,
  begin: () => Promise<Started>,
  onProgress: Progress = () => {},
  signal?: AbortSignal,
): Promise<string> {
  const { upload: id, chunk_size } = await begin();
  const size = Math.max(1, Math.min(chunk_size, PIECE));
  const hash = new Sha256();
  let offset = 0;
  try {
    while (offset < file.size) {
      if (signal?.aborted) throw new DOMException("Stopped", "AbortError");
      const bytes = new Uint8Array(await file.slice(offset, offset + size).arrayBuffer());
      const data = toBase64(bytes);
      let received: number;
      try {
        ({ received } = await raptr.call("file_upload_chunk", { upload: id, offset, data }));
      } catch {
        // The connection may have dropped: ask how much arrived, and carry on from there
        // (the piece made it, or it's sent again).
        ({ received } = await raptr.call("file_upload_chunk", { upload: id, offset: 0, data: "" }));
        if (received === offset)
          ({ received } = await raptr.call("file_upload_chunk", { upload: id, offset, data }));
        else if (received !== offset + bytes.length)
          throw new Error("The upload lost its place; try again.");
      }
      hash.update(bytes);
      offset += bytes.length;
      if (received !== offset) throw new Error("The machine didn't get every part; try again.");
      onProgress(offset, file.size);
    }
    const done = await raptr.call("file_upload_end", { upload: id, sha256: hash.hex() });
    onProgress(file.size, file.size);
    return done.path;
  } catch (e) {
    void raptr.call("file_upload_abort", { upload: id }).catch(() => {});
    throw e;
  }
}

/** Reads a file of a server's in pieces; calls `write` with each (base64), in order. */
export async function download(
  raptr: RaptrClient,
  id: string,
  path: string,
  write: (data: string, offset: number) => Promise<void>,
  onProgress: Progress = () => {},
  signal?: AbortSignal,
): Promise<number> {
  let offset = 0;
  for (;;) {
    if (signal?.aborted) throw new DOMException("Stopped", "AbortError");
    const chunk = await raptr.call("file_download", { id, path, offset, length: PIECE });
    const length = base64Length(chunk.data);
    await write(chunk.data, offset);
    offset += length;
    onProgress(offset, chunk.size);
    if (chunk.eof || length === 0) return offset;
  }
}
