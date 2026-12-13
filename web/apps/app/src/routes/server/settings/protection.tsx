// Protecting a server (decision 0005's prod safety): force stop, delete, restore and
// version changes need an owner or admin, and power actions through Raptr Cloud need a
// short reason, kept in its activity log. Only an owner or admin sees the switch.
import { ShieldCheck } from "lucide-react";
import { Switch } from "@/components/ui/switch";
import type { ServerDetails } from "@/lib/types";
import { Part, Row, type Settings, useChange } from "./shared";

export function Protection({ server, s }: { server: ServerDetails; s: Settings }) {
  const change = useChange(server.id);
  return (
    <Part id="protection" title="Protection" description="For a server people rely on.">
      <div className="rounded-lg border bg-card">
        <Row
          icon={<ShieldCheck className="size-4" />}
          label="Protected"
          help="Only owners and admins can force stop, delete, restore or change its version, and anyone starting or stopping it through Raptr Cloud says why."
        >
          <Switch
            checked={s.protected}
            onCheckedChange={(v) => change.mutate({ protected: v })}
            aria-label="Protected"
          />
        </Row>
      </div>
    </Part>
  );
}
