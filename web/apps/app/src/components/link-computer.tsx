// "Link this computer": puts this computer's engine on the signed-in Raptr Cloud account,
// so its servers can be reached from the web app and phones. The engine asks Cloud for a
// pairing code (link_start), the app claims it for the account straight away, and the
// engine, polling, learns who claimed it and waits for a yes on this computer (state
// "confirm"). The app says yes by itself only when its own claim went through and the
// claimant is the account signed in here; anything else (someone else typed the code
// first, or `raptr link` was started elsewhere) asks. link_changed events (lib/live.ts)
// keep link_status fresh.

import type { LinkStatusResult } from "@raptr/protocol";

type LinkAccount = NonNullable<LinkStatusResult["account"]>;

import { queryOptions, useQuery } from "@tanstack/react-query";
import { Link2, Unlink } from "lucide-react";
import { useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Section } from "@/components/page";
import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import { claimCode, cloudQ, refreshCloud } from "@/lib/cloud";
import { message } from "@/lib/errors";
import { q, queryClient } from "@/lib/queries";
import { raptr } from "@/lib/raptr";

/** link_status, as this computer's engine answers it. */
export const linkStatusQuery = () =>
  queryOptions({ queryKey: ["link-status"], queryFn: () => raptr.call("link_status") });

/** Whether this computer's engine can link itself (an engine with the link methods). */
export function useCanLink(): boolean {
  const methods = useQuery(q.hello(), queryClient).data?.methods;
  return Boolean(methods?.includes("link_start"));
}

/** link_status once someone has claimed the code (or linking stopped), within 20 s. */
async function waitForClaim(): Promise<LinkStatusResult | null> {
  const until = Date.now() + 20_000;
  while (Date.now() < until) {
    const s = await raptr.call("link_status");
    if (s.state !== "pairing") return s;
    await new Promise((r) => setTimeout(r, 500));
  }
  return null;
}

/** "Ada (ada@example.com)". */
export function accountText(a: LinkAccount): string {
  return a.email ? `${a.name} (${a.email})` : a.name;
}

export function LinkThisComputer() {
  const can = useCanLink();
  const status = useQuery({ ...linkStatusQuery(), enabled: can }, queryClient);
  const url = useQuery(cloudQ.url(), queryClient).data;
  const { confirm } = useConfirm();
  const [busy, setBusy] = useState(false);
  if (!can) return null;
  const s = status.data;

  const answer = async (accept: boolean) => {
    setBusy(true);
    try {
      const r = await raptr.call("link_confirm", { accept });
      queryClient.setQueryData(linkStatusQuery().queryKey, r);
      void refreshCloud();
      if (accept) toast.success("Linked this computer");
    } catch (e) {
      toast.error("Couldn't answer", message(e));
    } finally {
      setBusy(false);
    }
  };

  const link = async () => {
    setBusy(true);
    try {
      const started = await raptr.call("link_start", { cloud_url: url ?? null, name: null });
      if (!started.code) throw new Error(started.error ?? "Raptr Cloud didn't give a code.");
      await claimCode(started.code);
      // The engine hears who claimed it at its next poll.
      const claimed = await waitForClaim();
      const me = await queryClient.fetchQuery(cloudQ.me());
      if (claimed?.account && me && claimed.account.id === me.user.id) {
        // Our own claim, for the account signed in here: yes, without asking.
        const r = await raptr.call("link_confirm", { accept: true });
        queryClient.setQueryData(linkStatusQuery().queryKey, r);
        toast.success("Linked this computer", "Its servers are on your Raptr Cloud account now.");
      } else {
        // Someone else's claim got there first: the card below asks.
        void queryClient.invalidateQueries({ queryKey: ["link-status"] });
      }
      void refreshCloud();
    } catch (e) {
      void raptr.call("link_cancel").catch(() => {});
      toast.error("Couldn't link this computer", message(e));
    } finally {
      setBusy(false);
    }
  };

  const unlink = async () => {
    const ok = await confirm({
      title: "Unlink this computer?",
      description:
        "It leaves your Raptr Cloud account: the web app and your phone can't reach its servers any more. Its servers keep running here.",
      confirm: "Unlink",
    });
    if (!ok) return;
    setBusy(true);
    try {
      await raptr.call("unlink");
      void queryClient.invalidateQueries({ queryKey: ["link-status"] });
      void refreshCloud();
    } catch (e) {
      toast.error("Couldn't unlink it", message(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Section
      title="This computer"
      description="Link it to reach its servers from the web app and your phone. It connects out to Raptr Cloud; nothing opens on your router."
    >
      <div className="flex items-center gap-3 rounded-lg border bg-card p-4">
        <div className="min-w-0 flex-1 text-sm">
          {!s ? (
            <span className="text-muted-foreground">Checking…</span>
          ) : s.state === "confirm" && s.account ? (
            <div className="flex flex-col gap-2">
              <p className="font-medium">Link to {accountText(s.account)}'s Raptr Cloud account?</p>
              <p className="text-xs text-muted-foreground">
                Someone entered this computer's code. Only say yes if that's you: the account gets
                full control of its servers.
              </p>
              <div className="flex gap-2">
                <Button size="sm" onClick={() => void answer(true)} disabled={busy}>
                  Link
                </Button>
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => void answer(false)}
                  disabled={busy}
                >
                  It's not me
                </Button>
              </div>
            </div>
          ) : s.state === "linked" ? (
            <>
              <p className="font-medium">
                {s.account ? `Linked to ${accountText(s.account)}` : "Linked"}
              </p>
              <p className="text-xs text-muted-foreground">
                {s.connection === "connected"
                  ? "Connected to Raptr Cloud"
                  : s.connection === "off"
                    ? "Raptr Cloud is turned off for this computer"
                    : s.connection === "offline"
                      ? `Can't reach Raptr Cloud right now${s.error ? ` (${s.error})` : ""}`
                      : "Connecting to Raptr Cloud…"}
              </p>
            </>
          ) : s.state === "pairing" ? (
            <p className="text-muted-foreground">
              Waiting for the code <span className="font-mono">{s.code}</span> to be claimed…
            </p>
          ) : (
            <p className="text-muted-foreground">Not linked.</p>
          )}
        </div>
        {s?.state === "confirm" ? null : s?.state === "linked" ? (
          <Button variant="outline" size="sm" onClick={() => void unlink()} disabled={busy}>
            <Unlink data-icon="inline-start" /> Unlink
          </Button>
        ) : (
          <Button size="sm" onClick={() => void link()} disabled={busy || !s}>
            <Link2 data-icon="inline-start" /> {busy ? "Linking…" : "Link this computer"}
          </Button>
        )}
      </div>
    </Section>
  );
}
