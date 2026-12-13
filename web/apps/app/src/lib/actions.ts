// Doing things to servers: each action toasts its failure, and a destructive one asks
// first (the engine refuses it without `confirm: true`). On a protected server reached
// through Raptr Cloud, power actions ask why first, and the reason goes in its activity.
import { RpcError } from "@raptr/protocol";
import { useMutation } from "@tanstack/react-query";
import { type ConfirmOptions, type PromptOptions, useConfirmIfAny } from "@/components/confirm";
import { toast } from "@/components/ui/toast";
import { useNeedsReason } from "@/lib/caller";
import { useMachine } from "@/lib/machine";
import { message } from "./errors";
import type { ServerSummary } from "./types";

export type Power = "start" | "stop" | "restart" | "kill";

const VERB: Record<Power, string> = {
  start: "starting",
  stop: "stopping",
  restart: "restarting",
  kill: "force stopping",
};

const BUTTON: Record<Power, string> = {
  start: "Start",
  stop: "Stop",
  restart: "Restart",
  kill: "Force stop",
};

/** The small "why?" question for a protected server's power action. */
export function reasonPrompt(action: Power, name?: string): PromptOptions {
  return {
    title: `Why are you ${VERB[action]} it?`,
    description: `${name ?? "This server"} is protected, so a short note goes in its activity log.`,
    label: "Reason",
    confirm: BUTTON[action],
    maxLength: 200,
  };
}

export function usePower(id: string) {
  const { raptr, queryClient, q } = useMachine();
  const asker = useConfirmIfAny();
  const needsReason = useNeedsReason();
  return useMutation({
    mutationFn: async (action: Power) => {
      const server =
        queryClient.getQueryData<ServerSummary>(q.server(id).queryKey) ??
        queryClient.getQueryData<ServerSummary[]>(q.servers().queryKey)?.find((s) => s.id === id);
      const params: { id: string; reason?: string; confirm?: true } = { id };
      const ask = () => asker?.prompt(reasonPrompt(action, server?.name)) ?? Promise.resolve(null);
      if (needsReason(server)) {
        const reason = await ask();
        if (!reason) return null;
        params.reason = reason;
      }
      for (;;) {
        try {
          return await raptr.call(action, params);
        } catch (e) {
          // Protected, as it turns out (it changed since the list was read): ask why.
          if (needsReasonError(e) && !params.reason && asker) {
            const reason = await ask();
            if (!reason) return null;
            params.reason = reason;
            continue;
          }
          // A server that came from a file asks once before it first starts.
          if (action !== "start" || !needsConfirm(e) || !asker || params.confirm) throw e;
          const yes = await asker.confirm(startConfirm(e));
          if (!yes) return null;
          params.confirm = true;
        }
      }
    },
    // Refetch rather than merge the reply: a state event can arrive before the reply,
    // and the reply's older state would win.
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["server", id] });
      void queryClient.invalidateQueries({ queryKey: ["servers"] });
    },
    onError: (e, action) => toast.error(`Couldn't ${action} the server`, message(e)),
  });
}

function startConfirm(e: unknown): ConfirmOptions {
  return {
    title: "Start this server?",
    description: `${askText(e)} Only start it if you trust where it came from.`,
    confirm: "Start it",
  };
}

/** What the engine asks to confirm, without its note for AI tools. */
export function askText(e: unknown): string {
  return message(e).replace(/\s*Ask the user, then call again[\s\S]*$/, "");
}

/** Whether an error is the engine asking for confirmation. */
export function needsConfirm(e: unknown): boolean {
  return e instanceof RpcError && e.needsConfirm;
}

/** Whether an error is a protected server asking why (-32005). */
export function needsReasonError(e: unknown): boolean {
  return e instanceof RpcError && e.needsReason;
}
