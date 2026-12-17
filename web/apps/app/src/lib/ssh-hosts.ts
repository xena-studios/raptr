// The `Host` entries in ~/.ssh/config, to pick a machine from (the desktop app reads the
// file; the fake engine has made-up ones).
import { useQuery } from "@tanstack/react-query";
import { inDesktop, usingFake } from "./raptr";

// Spelled out (not imported) so the web app's bundler drops the fake engine (lib/raptr.ts).
const fakeShips = !(import.meta.env.VITE_RAPTR_WEB === "1" && import.meta.env.PROD);

async function load(): Promise<string[]> {
  if (fakeShips && usingFake) {
    const { FAKE_SSH_HOSTS } = await import("@raptr/protocol/fake");
    return [...FAKE_SSH_HOSTS];
  }
  if (!inDesktop) return [];
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<string[]>("ssh_hosts");
}

export function useSshHosts(): string[] {
  return (
    useQuery({ queryKey: ["ssh-hosts"], queryFn: load, staleTime: 60_000, retry: false }).data ?? []
  );
}
