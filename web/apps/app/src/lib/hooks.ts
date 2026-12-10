// Small helpers the screens share.
import { useEffect, useState } from "react";
import { toast } from "@/components/ui/toast";

/** `value`, once it has stopped changing for `ms`: for searching or checking as you type. */
export function useDebounced<T>(value: T, ms: number): T {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const t = setTimeout(() => setSettled(value), ms);
    return () => clearTimeout(t);
  }, [value, ms]);
  return settled;
}

/** Copies text and says so (or says it couldn't). Resolves to whether it worked. */
export async function copyText(text: string, title = "Copied", detail?: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    toast.success(title, detail);
    return true;
  } catch {
    toast.error("Couldn't copy it", "The clipboard isn't available right now.");
    return false;
  }
}
