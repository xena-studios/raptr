// Doing things to servers: each action toasts its failure, and a destructive one asks
// first (the engine refuses it without `confirm: true`).
import { RpcError } from "@raptr/protocol";
import { useMutation } from "@tanstack/react-query";
import { useConfirmIfAny } from "@/components/confirm";
import { toast } from "@/components/ui/toast";
import { useMachine } from "@/lib/machine";
import { message } from "./errors";

export type Power = "start" | "stop" | "restart" | "kill";

export function usePower(id: string) {
  const { raptr, queryClient } = useMachine();
  const asker = useConfirmIfAny();
  return useMutation({
    mutationFn: async (action: Power) => {
      try {
        return await raptr.call(action, { id });
      } catch (e) {
        // A server that came from a file asks once before it first starts.
        if (action !== "start" || !needsConfirm(e) || !asker) throw e;
        const yes = await asker.confirm({
          title: "Start this server?",
          description: `${askText(e)} Only start it if you trust where it came from.`,
          confirm: "Start it",
        });
        if (!yes) return null;
        return raptr.call("start", { id, confirm: true });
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

/** What the engine asks to confirm, without its note for AI tools. */
export function askText(e: unknown): string {
  return message(e).replace(/\s*Ask the user, then call again[\s\S]*$/, "");
}

/** Whether an error is the engine asking for confirmation. */
export function needsConfirm(e: unknown): boolean {
  return e instanceof RpcError && e.needsConfirm;
}
