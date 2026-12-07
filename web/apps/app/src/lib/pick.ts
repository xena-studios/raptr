// The system's file picker in the desktop app. In a browser there's none that gives a
// path, so callers fall back to typing one.
import { inDesktop } from "./raptr";

export const canPick = inDesktop;

export async function pickPath(options: {
  folder?: boolean;
  multiple?: boolean;
  title?: string;
  filters?: { name: string; extensions: string[] }[];
}): Promise<string[]> {
  if (!inDesktop) return [];
  const { open } = await import("@tauri-apps/plugin-dialog");
  const picked = await open({
    directory: options.folder ?? false,
    multiple: options.multiple ?? false,
    title: options.title,
    filters: options.filters,
  });
  if (!picked) return [];
  return Array.isArray(picked) ? picked : [picked];
}
