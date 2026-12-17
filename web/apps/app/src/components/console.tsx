// A server's console: xterm.js draws the output (so it's never HTML), WebGL when the
// web view has it, the DOM renderer when not. History comes from `console_tail`; new
// lines from the live event stream, deduplicated by their sequence number.
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import { ArrowDownToLine, Copy, Eraser, Maximize2, Minimize2, Play, Share2 } from "lucide-react";
import type React from "react";
import { type FormEvent, type KeyboardEvent, useEffect, useRef, useState } from "react";
import { Tip } from "@/components/tip";
import { Button } from "@/components/ui/button";
import { usePower } from "@/lib/actions";
import { usePerm } from "@/lib/caller";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { terminalText } from "@/lib/format";
import { copyText } from "@/lib/hooks";
import { useMachine } from "@/lib/machine";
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

/** Whether WebGL here runs on a GPU rather than in software (SwiftShader, llvmpipe and
 *  the like, or a context the browser itself calls slow). Asked once. WebKit never names
 *  the real renderer (it always says "Apple GPU"), which is only sure to be true on Apple's
 *  own systems: WebKitGTK on Linux (the desktop app there) may well be drawing in
 *  software, so it gets the DOM renderer. */
let gpu: boolean | undefined;
function hardwareWebgl(): boolean {
  if (gpu !== undefined) return gpu;
  gpu = false;
  try {
    const gl = document
      .createElement("canvas")
      .getContext("webgl2", { failIfMajorPerformanceCaveat: true });
    if (gl) {
      const info = gl.getExtension("WEBGL_debug_renderer_info");
      const renderer = String(
        info ? gl.getParameter(info.UNMASKED_RENDERER_WEBGL) : gl.getParameter(gl.RENDERER),
      );
      const apple = /Mac|iPhone|iPad/.test(navigator.platform);
      gpu =
        !/swiftshader|llvmpipe|softpipe|software|basic render/i.test(renderer) &&
        (renderer !== "Apple GPU" || apple);
      gl.getExtension("WEBGL_lose_context")?.loseContext();
    }
  } catch {
    // No WebGL: the DOM renderer.
  }
  return gpu;
}

/** Lines Raptr itself wrote (installs, starts, stops) are dimmed, the game's are plain. */
function render(line: ConsoleLine): string {
  const text = line.text.replace(/\r?\n/g, "\r\n");
  return line.source === "raptr" ? `\x1b[90m${text}\x1b[0m` : text;
}

export default function Console({
  id,
  canSend,
  live,
  offline,
  idle,
  noCommands,
  toolbar,
  onShareLog,
  className,
}: {
  id: string;
  /** Commands can be sent (it's running or starting). */
  canSend: boolean;
  /** Output is flowing (it's running). */
  live: boolean;
  /** It can be started from the command line. */
  offline: boolean;
  /** Shown in place of the output while there's none (a stopped server's console). */
  idle?: string;
  /** Why the game's console takes no commands: shown in place of the command line's hint. */
  noCommands?: string;
  /** Extra things for the toolbar (the console tab's figures when the side panel is hidden). */
  toolbar?: React.ReactNode;
  /** Opens "Share log" (mclo.gs), when the person may. */
  onShareLog?: () => void;
  className?: string;
}) {
  const { raptr, live: events } = useMachine();
  const mayType = usePerm()("console.send", id);
  const box = useRef<HTMLDivElement>(null);
  const term = useRef<Terminal | null>(null);
  const [problem, setProblem] = useState("");
  const [full, setFull] = useState(false);
  const [atBottom, setAtBottom] = useState(true);
  const [empty, setEmpty] = useState(true);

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
    // WebGL draws far faster on busy consoles, on a GPU. Without one (WebGL in software:
    // a VM, a remote desktop, a headless browser) every frame is drawn on the CPU and then
    // read back for the page, which costs more the taller the console; xterm's DOM
    // renderer is the faster one there. It's also the fallback if the context is lost.
    if (hardwareWebgl())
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
    // Whether anything's been written (the stopped-server message hides then).
    let wrote = false;
    const write = (line: ConsoleLine) => {
      // The game's own log, shown before Raptr has printed anything, comes with seq 0.
      if (line.seq > 0 && line.seq <= last) return;
      if (line.seq > 0) last = line.seq;
      t.writeln(render(line));
      if (!wrote) {
        wrote = true;
        setEmpty(false);
      }
    };
    const stop = events.onConsole(id, (line) => (pending ? pending.push(line) : write(line)));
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
    const stopLag = events.onLagged(() => {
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
  }, [id, raptr, events]);

  useEffect(() => {
    if (!full) return;
    const onKey = (e: globalThis.KeyboardEvent) => e.key === "Escape" && setFull(false);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [full]);

  const tool =
    "grid size-7 place-items-center rounded-md text-terminal-dim transition-colors hover:bg-white/10 hover:text-terminal-text";

  return (
    <section
      aria-label="Console"
      className={cn(
        "flex min-h-0 flex-col overflow-hidden rounded-lg border border-terminal-rule bg-terminal text-terminal-text",
        full && "fixed inset-3 z-40 shadow-2xl",
        className,
      )}
    >
      <div className="flex h-10 shrink-0 items-center gap-3 border-b border-terminal-rule pr-1.5 pl-3.5">
        <span className="flex items-center gap-2 font-mono text-[0.6875rem] tracking-[0.08em] uppercase">
          <span
            aria-hidden="true"
            className={cn(
              "size-1.5 rounded-full",
              live ? "animate-pulse bg-ok" : "bg-terminal-dim",
            )}
          />
          <span className={live ? "text-terminal-text" : "text-terminal-dim"}>
            {live ? "Live" : "Console"}
          </span>
        </span>
        <div className="flex min-w-0 flex-1 items-center gap-3">{toolbar}</div>
        {onShareLog && (
          <Tip label="Share the log on mclo.gs…">
            <button type="button" className={tool} aria-label="Share log" onClick={onShareLog}>
              <Share2 className="size-3.5" />
            </button>
          </Tip>
        )}
        <Tip label="Copy everything shown">
          <button type="button" className={tool} aria-label="Copy the console" onClick={copyAll}>
            <Copy className="size-3.5" />
          </button>
        </Tip>
        <Tip label="Clear the view (the log is kept)">
          <button
            type="button"
            className={tool}
            aria-label="Clear the view"
            onClick={() => term.current?.clear()}
          >
            <Eraser className="size-3.5" />
          </button>
        </Tip>
        <Tip label={full ? "Leave full screen (Esc)" : "Full screen"}>
          <button
            type="button"
            className={tool}
            aria-label={full ? "Leave full screen" : "Full screen"}
            onClick={() => setFull(!full)}
          >
            {full ? <Minimize2 className="size-3.5" /> : <Maximize2 className="size-3.5" />}
          </button>
        </Tip>
      </div>

      <div className="relative min-h-0 flex-1 overflow-hidden">
        <div ref={box} className="absolute inset-0 py-2 pl-3.5 selectable" />
        {!atBottom && (
          <button
            type="button"
            onClick={() => term.current?.scrollToBottom()}
            className="absolute right-4 bottom-3 z-10 flex h-7 items-center gap-1.5 rounded-full border border-terminal-rule bg-terminal px-3 text-xs text-terminal-text shadow-lg hover:border-terminal-dim"
          >
            <ArrowDownToLine className="size-3.5" /> Latest
          </button>
        )}
        {empty && idle && !problem && (
          <p className="pointer-events-none absolute inset-0 grid place-items-center px-6 text-center text-sm text-terminal-dim">
            {idle}
          </p>
        )}
        {problem && (
          <div className="absolute inset-x-0 top-0 border-b border-terminal-rule bg-terminal/95 px-3.5 py-1.5 font-mono text-xs text-terminal-dim">
            {problem}
          </div>
        )}
      </div>

      {mayType ? (
        <CommandLine id={id} enabled={canSend} offline={offline} noCommands={noCommands} />
      ) : (
        <p className="flex h-11 shrink-0 items-center border-t border-terminal-rule px-3.5 font-mono text-[0.75rem] text-terminal-dim">
          You can watch this console. Your role can't send commands.
        </p>
      )}
    </section>
  );

  function copyAll() {
    const t = term.current;
    if (!t) return;
    const b = t.buffer.active;
    void copyText(
      terminalText(b.length, (i) => b.getLine(i)),
      "Console copied",
    );
  }
}

function CommandLine({
  id,
  enabled: running,
  offline,
  noCommands,
}: {
  id: string;
  enabled: boolean;
  offline: boolean;
  noCommands?: string;
}) {
  const { raptr } = useMachine();
  const enabled = running && !noCommands;
  const power = usePower(id);
  const mayStart = usePerm()("power", id);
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
    <form
      onSubmit={send}
      className="shrink-0 border-t border-terminal-rule pb-[env(safe-area-inset-bottom)]"
    >
      <div className="flex h-11 items-center gap-2.5 px-3.5">
        <span className="font-mono text-sm text-brand" aria-hidden="true">
          ›
        </span>
        <input
          aria-label="Command"
          placeholder={noCommands ?? (enabled ? "Send a command" : "The server isn't running")}
          disabled={!enabled || sending}
          autoComplete="off"
          spellCheck={false}
          maxLength={4096}
          value={command}
          onChange={(e) => setCommand(e.target.value)}
          onKeyDown={walk}
          className="h-full min-w-0 flex-1 bg-transparent font-mono text-[0.8rem] text-terminal-text outline-none placeholder:text-terminal-dim disabled:cursor-not-allowed"
        />
        {enabled ? (
          <span className="hidden items-center gap-1.5 font-mono text-[0.6875rem] text-terminal-dim sm:flex">
            <kbd className="rounded border border-terminal-rule px-1">↑↓</kbd> history
            <kbd className="rounded border border-terminal-rule px-1">↵</kbd> send
          </span>
        ) : (
          offline &&
          mayStart && (
            <Button size="sm" onClick={() => power.mutate("start")} disabled={power.isPending}>
              <Play data-icon="inline-start" /> Start
            </Button>
          )
        )}
      </div>
      {error && <p className="px-3.5 pb-2 text-xs text-danger-text">{error}</p>}
    </form>
  );
}
