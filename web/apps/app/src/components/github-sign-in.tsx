// The machine's GitHub sign-in, where blueprints are linked: whether it can read private
// repos, connecting it with a pasted token, and forgetting it. It's for the machine on
// screen, which may not be this computer. Only its admins see it.
import { useQuery } from "@tanstack/react-query";
import { KeyRound } from "lucide-react";
import { useId, useState } from "react";
import { Field } from "@/components/form";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useCan, useMachine } from "@/lib/machine";
import { useAction } from "@/lib/use-action";

const NEW_TOKEN = "https://github.com/settings/personal-access-tokens/new";
const SOON = 14 * 24 * 60 * 60_000;

export function GitHubSignIn({ onConnected }: { onConnected?: () => void }) {
  const { raptr, q, queryClient } = useMachine();
  const can = useCan();
  const tokenId = useId();
  const status = useQuery({ ...q.github(), enabled: can("github_status") });
  const [open, setOpen] = useState(false);
  const [token, setToken] = useState("");
  const connect = useAction({
    run: () => raptr.call("github_connect", { access_token: token.trim() }),
    done: (r) => `Connected GitHub as ${r.login}`,
    failed: "Couldn't connect GitHub",
    onDone: (r) => {
      queryClient.setQueryData(q.github().queryKey, r);
      setOpen(false);
      setToken("");
      onConnected?.();
    },
  });
  const disconnect = useAction({
    run: () => raptr.call("github_disconnect"),
    done: "Disconnected GitHub",
    failed: "Couldn't disconnect GitHub",
    onDone: (r) => queryClient.setQueryData(q.github().queryKey, r),
  });
  const s = status.data;
  if (!s) return null;

  const ends = s.expires ? new Date(s.expires) : null;
  const day = ends?.toLocaleDateString(undefined, { dateStyle: "medium" });
  const soon = !!ends && ends.getTime() - Date.now() < SOON;
  const submit = () => {
    if (token.trim() && !connect.isPending) connect.mutate();
  };

  return (
    <section
      aria-label="GitHub"
      className="flex flex-col gap-3 rounded-lg border bg-card px-4 py-3 text-xs"
    >
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <KeyRound className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
        <p className="min-w-40 flex-1 text-pretty text-muted-foreground">
          {s.connected ? (
            <>
              {s.machine} is signed in to GitHub as{" "}
              <span className="font-medium text-foreground">{s.login}</span>.{" "}
              {s.expired ? (
                <span className="text-danger-text">Its token has expired: connect it again.</span>
              ) : (
                day && <span className={soon ? "text-warn-text" : undefined}>Until {day}.</span>
              )}
            </>
          ) : s.other_token ? (
            `${s.machine} uses the GitHub token it already has (from its environment or the gh command).`
          ) : (
            `Private repo? Connect GitHub so ${s.machine} can read it.`
          )}
        </p>
        <div className="flex gap-1">
          {s.connected && (
            <Button
              variant="ghost"
              size="sm"
              disabled={disconnect.isPending}
              onClick={() => disconnect.mutate()}
            >
              Disconnect
            </Button>
          )}
          {!open && (
            <Button variant="outline" size="sm" onClick={() => setOpen(true)}>
              {s.connected ? "New token" : "Connect GitHub"}
            </Button>
          )}
        </div>
      </div>
      {s.can_write && (
        <p className="text-pretty text-warn-text">
          This token can also change your repos. One that can only read is safer.
        </p>
      )}
      {open && (
        <>
          <p className="text-pretty text-muted-foreground">
            <a
              className="text-brand underline-offset-4 hover:underline"
              href={NEW_TOKEN}
              target="_blank"
              rel="noreferrer"
            >
              Make a token on GitHub
            </a>{" "}
            for only the repos it needs, with read-only access to Contents and Actions. Then paste
            it here.
          </p>
          <Field label="GitHub token" htmlFor={tokenId} help={`It's kept on ${s.machine} only.`}>
            <Input
              id={tokenId}
              type="password"
              autoFocus
              autoComplete="off"
              spellCheck={false}
              value={token}
              onChange={(e) => setToken(e.target.value)}
              onKeyDown={(e) => {
                if (e.key !== "Enter") return;
                e.preventDefault();
                submit();
              }}
            />
          </Field>
          <div className="flex justify-end gap-2">
            <Button
              variant="ghost"
              size="sm"
              onClick={() => {
                setOpen(false);
                setToken("");
              }}
            >
              Not now
            </Button>
            <Button size="sm" disabled={!token.trim() || connect.isPending} onClick={submit}>
              {connect.isPending ? "Checking…" : "Connect"}
            </Button>
          </div>
        </>
      )}
    </section>
  );
}
