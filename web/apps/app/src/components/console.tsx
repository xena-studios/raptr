// A server's console: xterm.js draws the output (so it's never HTML), WebGL when the
// web view has it, the DOM renderer when not. History comes from `console_tail`; new
// lines from the live event stream, deduplicated by their sequence number.
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import { ArrowDownToLine, Maximize2, Minimize2 } from "lucide-react";
import { type FormEvent, type KeyboardEvent, useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { onConsole, onLagged } from "@/lib/live";
import { raptr } from "@/lib/raptr";
import type { ConsoleLine } from "@/lib/types";

const HISTORY_LINES = 1000;

// The terminal's colours are the same in both themes (tokens' terminal-*).
function terminalTheme() {
  const css = getComputedStyle(document.documentElement);
  const v = (name: string, fallback: string) => css.getPropertyValue(name).trim() || fallback;
  return {
    background: v("--raptr-terminal", "#0a0c11"),
    foreground: v("--raptr-terminal-text", "#e3dedd"),
    cursor: v("--raptr-terminal", "#0a0c11"),
    selectionBackground: "#f0565355",
    brightBlack: v("--raptr-terminal-dim", "#8c8584"),
  };
}

/** Lines Raptr itself wrote (installs, starts, stops) are dimmed, the game's are plain. */
function render(line: ConsoleLine): string {
  const text = line.text.replace(/\r?\n/g, "\r\n");
  return line.source === "raptr" ? `\x1b[90m${text}\x1b[0m` : text;
}

export default function Console({
  id,
  canSend,
  className,
}: {
  id: string;
  canSend: boolean;
  className?: string;
}) {
  const box = useRef<HTMLDivElement>(null);
  const term = useRef<Terminal | null>(null);
  const [problem, setProblem] = useState("");
  const [full, setFull] = useState(false);
  const [atBottom, setAtBottom] = useState(true);

  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const t = new Terminal({
      convertEol: true,
      disableStdin: true,
      scrollback: 10_000,
      fontSize: 12.5,
      lineHeight: 1.25,
      fontFamily: getComputedStyle(document.documentElement).getPropertyValue("--raptr-font-mono"),
      theme: terminalTheme(),
      allowProposedApi: false,
    });
    term.current = t;
    const fit = new FitAddon();
    t.loadAddon(fit);
    t.open(el);
    let gone = false;
    // WebGL draws far faster on busy consoles; without it (or if the context is lost)
    // xterm keeps its DOM renderer.
    void import("@xterm/addon-webgl")
      .then(({ WebglAddon }) => {
        if (gone) return;
        const gl = new WebglAddon();
        gl.onContextLoss(() => gl.dispose());
        t.loadAddon(gl);
      })
      .catch(() => {});
    const refit = () => {
      try {
        fit.fit();
      } catch {
        // Not laid out yet.
      }
    };
    refit();
    void document.fonts.ready.then(() => !gone && refit());
    const resize = new ResizeObserver(refit);
    resize.observe(el);
    t.onScroll(() => {
      const b = t.buffer.active;
      setAtBottom(b.viewportY >= b.baseY);
    });

    // Lines that arrive while the history loads wait, then only newer ones are written.
    let last = -1;
    let pending: ConsoleLine[] | null = [];
    const write = (line: ConsoleLine) => {
      if (line.seq <= last) return;
      last = line.seq;
      t.writeln(render(line));
    };
    const stop = onConsole(id, (line) => (pending ? pending.push(line) : write(line)));
    raptr
      .call("console_tail", { id, lines: HISTORY_LINES })
      .then((tail) => {
        if (gone) return;
        if (tail.missed) t.writeln(`\x1b[90m… ${tail.missed} earlier lines aren't kept\x1b[0m`);
        for (const line of tail.lines) write(line);
        for (const line of pending ?? []) write(line);
        pending = null;
        setProblem("");
      })
      .catch((e) => {
        pending = null;
        setProblem(message(e));
      });

    // Events were dropped: fetch what this console missed.
    const stopLag = onLagged(() => {
      if (pending || last < 0) return;
      void raptr
        .call("console_tail", { id, since: last, lines: HISTORY_LINES })
        .then((tail) => {
          if (gone) return;
          if (tail.missed) t.writeln(`\x1b[90m… ${tail.missed} lines were skipped\x1b[0m`);
          for (const line of tail.lines) write(line);
        })
        .catch(() => {});
    });

    return () => {
      gone = true;
      stopLag();
      stop();
      resize.disconnect();
      t.dispose();
      term.current = null;
    };
  }, [id]);

  useEffect(() => {
    if (!full) return;
    const onKey = (e: globalThis.KeyboardEvent) => e.key === "Escape" && setFull(false);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [full]);

  return (
    <div
      className={cn(
        "flex min-h-0 flex-col gap-2",
        full && "fixed inset-0 z-40 bg-background p-4",
        className,
      )}
    >
      <div className="relative min-h-0 flex-1 overflow-hidden rounded-lg border border-terminal-rule bg-terminal p-2 pr-0">
        <div ref={box} className="h-full selectable" />
        <div className="absolute top-2 right-3 z-10 flex gap-1">
          <Button
            size="icon-sm"
            variant="ghost"
            className="text-terminal-dim hover:bg-white/10 hover:text-terminal-text"
            aria-label={full ? "Leave full screen" : "Full screen"}
            title={full ? "Leave full screen (Esc)" : "Full screen"}
            onClick={() => setFull(!full)}
          >
            {full ? <Minimize2 /> : <Maximize2 />}
          </Button>
        </div>
        {!atBottom && (
          <Button
            size="sm"
            variant="secondary"
            className="absolute right-4 bottom-3 z-10"
            onClick={() => term.current?.scrollToBottom()}
          >
            <ArrowDownToLine /> Latest
          </Button>
        )}
        {problem && (
          <div className="absolute inset-x-0 top-0 border-b border-terminal-rule bg-terminal/95 px-3 py-1.5 font-mono text-xs text-terminal-dim">
            {problem}
          </div>
        )}
      </div>
      <CommandLine id={id} enabled={canSend} />
    </div>
  );
}

function CommandLine({ id, enabled }: { id: string; enabled: boolean }) {
  const [command, setCommand] = useState("");
  const [error, setError] = useState("");
  const [sending, setSending] = useState(false);
  const history = useRef<string[]>([]);
  const back = useRef(-1);

  async function send(e: FormEvent) {
    e.preventDefault();
    const c = command.trim();
    if (!c) return;
    setSending(true);
    setError("");
    try {
      await raptr.call("send_command", { id, command: c });
      history.current = [c, ...history.current.filter((h) => h !== c)].slice(0, 100);
      back.current = -1;
      setCommand("");
    } catch (err) {
      setError(message(err));
    } finally {
      setSending(false);
    }
  }

  // Up and down walk through what was sent.
  function walk(e: KeyboardEvent<HTMLInputElement>) {
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
    e.preventDefault();
    const i = Math.max(
      -1,
      Math.min(history.current.length - 1, back.current + (e.key === "ArrowUp" ? 1 : -1)),
    );
    back.current = i;
    setCommand(i < 0 ? "" : (history.current[i] ?? ""));
  }

  return (
    <form onSubmit={send} className="flex flex-col gap-1">
      <div className="flex items-center gap-2 rounded-lg border bg-sunken px-3 focus-within:border-brand/60">
        <span className="font-mono text-sm text-brand" aria-hidden="true">
          &gt;
        </span>
        <Input
          aria-label="Command"
          placeholder={
            enabled ? "Type a command and press Enter" : "Start the server to send commands"
          }
          disabled={!enabled || sending}
          autoComplete="off"
          spellCheck={false}
          maxLength={4096}
          value={command}
          onChange={(e) => setCommand(e.target.value)}
          onKeyDown={walk}
          className="h-9 border-0 bg-transparent px-0 font-mono text-sm shadow-none focus-visible:ring-0 dark:bg-transparent"
        />
      </div>
      {error && <p className="text-xs text-danger">{error}</p>}
    </form>
  );
}
