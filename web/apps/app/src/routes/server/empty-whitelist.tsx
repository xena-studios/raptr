// The whitelist is on with nobody on it (a "Survival with friends" server made without
// names, say): nobody can join, the owner included. Said where people look when they
// can't get in, the Players tab and the Network tab's join card, with a way to fix it.
import type { PlayersListResult } from "@raptr/protocol";
import { ShieldAlert } from "lucide-react";
import type { ReactNode } from "react";
import { cn } from "@/lib/cn";

/** Whether nobody can join: the whitelist is on, and nobody is on it or an operator. */
export function lockedOut(p: PlayersListResult | undefined): boolean {
  return !!p && p.whitelist_on && p.whitelist.length === 0 && p.ops.length === 0;
}

export function EmptyWhitelist({
  bedrock,
  action,
  className,
}: {
  bedrock: boolean;
  /** The "Add players" button or link (left out when the person can't add them). */
  action?: ReactNode;
  className?: string;
}) {
  const list = bedrock ? "allowlist" : "whitelist";
  return (
    <div
      role="alert"
      className={cn(
        "flex flex-wrap items-center gap-x-3 gap-y-2 rounded-md border border-warn/40 bg-warn-wash px-4 py-3 text-sm",
        className,
      )}
    >
      <ShieldAlert className="size-4 shrink-0 text-warn" aria-hidden="true" />
      <span className="min-w-0 flex-[1_1_16rem] text-pretty">
        <span className="font-medium">Nobody can join yet.</span> The {list} is on and nobody is on
        it. Add the players who should get in, you included.
      </span>
      {action}
    </div>
  );
}
