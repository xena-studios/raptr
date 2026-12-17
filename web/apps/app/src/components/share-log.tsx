// "Share log": the end of a server's log on mclo.gs, for someone helping. It shows
// exactly what would be sent (with passwords, tokens and addresses hidden) and sends
// nothing until asked; then the link, to copy.
import { useQuery } from "@tanstack/react-query";
import { Copy, ExternalLink, Share2 } from "lucide-react";
import { useState } from "react";
import { Failed } from "@/components/empty";
import { Field, Select } from "@/components/form";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { copyText } from "@/lib/hooks";
import { useMachine } from "@/lib/machine";
import { useAction } from "@/lib/use-action";

const LENGTHS = [200, 1000, 5000] as const;

export function ShareLogDialog({
  id,
  open,
  onClose,
}: {
  id: string;
  open: boolean;
  onClose: () => void;
}) {
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-2xl">
        {open && <ShareLog id={id} onClose={onClose} />}
      </DialogContent>
    </Dialog>
  );
}

function ShareLog({ id, onClose }: { id: string; onClose: () => void }) {
  const { raptr } = useMachine();
  const [lines, setLines] = useState<number>(1000);
  const preview = useQuery({
    queryKey: ["share-log", id, lines],
    queryFn: () => raptr.call("share_log_preview", { id, lines }),
    staleTime: 0,
    gcTime: 0,
  });
  const share = useAction({
    run: () => raptr.call("share_log", { id, preview: preview.data?.preview ?? "" }),
    failed: "Couldn't share the log",
  });
  const url = share.data?.url;

  if (url)
    return (
      <>
        <DialogHeader>
          <DialogTitle>The log is on mclo.gs</DialogTitle>
          <DialogDescription>
            Paste the link where someone's helping. Anyone with it can read the log.
          </DialogDescription>
        </DialogHeader>
        <div className="flex gap-2">
          <Input
            readOnly
            value={url}
            aria-label="Link to the log"
            className="font-mono text-xs"
            onFocus={(e) => e.currentTarget.select()}
          />
          <Button variant="outline" onClick={() => void copyText(url, "Link copied")}>
            <Copy data-icon="inline-start" /> Copy
          </Button>
        </div>
        <DialogFooter>
          <a
            href={url}
            target="_blank"
            rel="noreferrer"
            className="inline-flex items-center gap-1 self-center text-sm text-brand underline-offset-4 hover:underline"
          >
            Open it <ExternalLink className="size-3.5" />
          </a>
          <Button onClick={onClose}>Done</Button>
        </DialogFooter>
      </>
    );

  const p = preview.data;
  return (
    <>
      <DialogHeader>
        <DialogTitle>Share the log</DialogTitle>
        <DialogDescription>
          Uploads the end of the server's log to mclo.gs, a log-sharing site, and gives you a link
          to paste where someone's helping. Anyone with the link can read it. Nothing is sent until
          you upload it.
        </DialogDescription>
      </DialogHeader>
      <Field label="How much" htmlFor="share-lines" className="max-w-56">
        <Select
          id="share-lines"
          value={lines}
          onChange={(e) => setLines(Number(e.target.value))}
          disabled={share.isPending}
        >
          {LENGTHS.map((n) => (
            <option key={n} value={n}>
              The last {n.toLocaleString()} lines
            </option>
          ))}
        </Select>
      </Field>
      <div className="flex min-w-0 flex-col gap-1.5">
        <p className="mono-label">
          {p
            ? `What's sent: ${p.lines.toLocaleString()} lines from ${p.source === "console" ? "the console" : p.source}`
            : "What's sent"}
        </p>
        {preview.isError ? (
          <Failed error={preview.error} retry={() => void preview.refetch()} />
        ) : (
          <section
            aria-label="The log as it would be shared"
            aria-busy={preview.isPending}
            className="h-72 overflow-auto rounded-md bg-terminal p-3 text-terminal-text"
            // biome-ignore lint/a11y/noNoninteractiveTabindex: it scrolls, by keyboard too
            tabIndex={0}
          >
            <pre className="font-mono text-xs whitespace-pre-wrap selectable">
              {p?.text ?? "Reading the log…"}
            </pre>
          </section>
        )}
        <p className="text-xs text-pretty text-muted-foreground">
          Passwords, tokens, IP addresses and your home folder are hidden.
          {p?.cut ? " Earlier lines are left out." : ""}
        </p>
      </div>
      <DialogFooter>
        <Button variant="outline" onClick={onClose}>
          Cancel
        </Button>
        <Button disabled={!p || share.isPending} onClick={() => share.mutate()}>
          <Share2 data-icon="inline-start" />
          {share.isPending ? "Uploading…" : "Upload to mclo.gs"}
        </Button>
      </DialogFooter>
    </>
  );
}
