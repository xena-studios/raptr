// Doing things to servers: each action toasts its failure, and a destructive one asks
// first (the engine refuses it without `confirm: true`).
import { RpcError } from "@raptr/protocol";
import { useMutation } from "@tanstack/react-query";
import { toast } from "@/components/ui/toast";
import { message } from "./errors";
import { queryClient } from "./queries";
import { raptr } from "./raptr";

export type Power = "start" | "stop" | "restart" | "kill";

export function usePower(id: string) {
  return useMutation({
    mutationFn: (action: Power) => raptr.call(action, { id }),
    // Refetch rather than merge the reply: a state event can arrive before the reply,
    // and the reply's older state would win.
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["server", id] });
      void queryClient.invalidateQueries({ queryKey: ["servers"] });
    },
    onError: (e, action) => toast.error(`Couldn't ${action} the server`, message(e)),
  });
}

/** Whether an error is the engine asking for confirmation. */
export function needsConfirm(e: unknown): boolean {
  return e instanceof RpcError && e.needsConfirm;
}
