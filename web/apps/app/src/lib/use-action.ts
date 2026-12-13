// One way for screens to do things: call the engine, toast what happened, refresh what
// changed, and ask first when the engine says it needs a yes.
import { useMutation } from "@tanstack/react-query";
import { useConfirm } from "@/components/confirm";
import { toast } from "@/components/ui/toast";
import { useMachine } from "@/lib/machine";
import { message } from "./errors";

export interface ActionOptions<T, R> {
  run: (input: T) => Promise<R>;
  /** Toast on success: a title, or one made from the result. */
  done?: string | ((result: R, input: T) => string | undefined);
  /** Title of the error toast. */
  failed?: string;
  /** Query keys to refresh afterwards. */
  refresh?: readonly unknown[][];
  onDone?: (result: R, input: T) => void;
}

export function useAction<T = void, R = unknown>(o: ActionOptions<T, R>) {
  const { queryClient } = useMachine();
  return useMutation({
    mutationFn: o.run,
    onSuccess: (result, input) => {
      const title = typeof o.done === "function" ? o.done(result, input) : o.done;
      if (title) toast.success(title);
      for (const key of o.refresh ?? []) void queryClient.invalidateQueries({ queryKey: key });
      o.onDone?.(result, input);
    },
    onError: (e) => toast.error(o.failed ?? "That didn't work", message(e)),
  });
}

export { useConfirm };
