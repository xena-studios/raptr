// The file manager's own settings, kept on this computer.
import { useSyncExternalStore } from "react";

export interface FileSettings {
  /** One click opens a file or folder (else two). */
  singleClick: boolean;
  wordWrap: boolean;
  /** Saves a moment after typing stops. */
  autoSave: boolean;
  /** Names starting with a dot. */
  showHidden: boolean;
  treeOpen: boolean;
  /** The last archive format picked when compressing. */
  archive: "zip" | "tar_gz";
}

const KEY = "raptr.files";
const DEFAULTS: FileSettings = {
  singleClick: true,
  wordWrap: false,
  autoSave: false,
  showHidden: true,
  treeOpen: true,
  archive: "zip",
};

let current: FileSettings = (() => {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return DEFAULTS;
  }
})();
const listeners = new Set<() => void>();

export function setFileSettings(change: Partial<FileSettings>) {
  current = { ...current, ...change };
  try {
    localStorage.setItem(KEY, JSON.stringify(current));
  } catch {
    // Not remembered.
  }
  for (const l of listeners) l();
}

export function useFileSettings(): FileSettings {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => current,
  );
}
