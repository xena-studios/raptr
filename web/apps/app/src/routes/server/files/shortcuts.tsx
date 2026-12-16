// The editor's keyboard shortcuts, in this computer's keys.
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { isMac } from "@/lib/chrome";

const MOD = isMac ? "⌘" : "Ctrl";
const ALT = isMac ? "⌥" : "Alt";
const SHIFT = isMac ? "⇧" : "Shift";
const CTRL = isMac ? "⌃" : "Ctrl";

const k = (...keys: string[]) => keys.join(isMac ? "" : "+");

/** Each shortcut: what it does, and its key combinations (one or two ways). */
const GROUPS: { title: string; keys: [string, string[]][] }[] = [
  {
    title: "File",
    keys: [
      ["Save", [k(MOD, "S")]],
      ["All commands", ["F1"]],
    ],
  },
  {
    title: "Editing",
    keys: [
      ["Undo / redo", [k(MOD, "Z"), k(MOD, SHIFT, "Z")]],
      ["Delete the line", [k(MOD, SHIFT, "K")]],
      ["Move the line up or down", [k(ALT, "↑↓")]],
      ["Copy the line up or down", [k(SHIFT, ALT, "↑↓")]],
      ["Indent / outdent", [k(MOD, "]"), k(MOD, "[")]],
      ["Comment the line", [k(MOD, "/")]],
      ["Format", [k(SHIFT, ALT, "F")]],
    ],
  },
  {
    title: "Selecting",
    keys: [
      ["Select the next match too", [k(MOD, "D")]],
      ["Select every match", [k(MOD, SHIFT, "L")]],
      ["Add a cursor above or below", [k(MOD, ALT, "↑↓")]],
      ["Add a cursor where you click", [k(ALT, "Click")]],
    ],
  },
  {
    title: "Finding",
    keys: [
      ["Find", [k(MOD, "F")]],
      ["Replace", [k(MOD, ALT, "F")]],
      ["Next / previous match", [k(MOD, "G"), k(MOD, SHIFT, "G")]],
      ["Go to a line", [k(CTRL, "G")]],
    ],
  },
];

export function ShortcutsDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>Editor shortcuts</DialogTitle>
          <DialogDescription>F1 lists every command, with its keys.</DialogDescription>
        </DialogHeader>
        <div className="grid max-h-[60vh] gap-5 overflow-y-auto sm:grid-cols-2">
          {GROUPS.map((g) => (
            <section key={g.title}>
              <h3 className="mb-1.5 font-mono text-[0.6875rem] tracking-[0.08em] text-muted-foreground uppercase">
                {g.title}
              </h3>
              <ul className="flex flex-col gap-1">
                {g.keys.map(([what, keys]) => (
                  <li key={what} className="flex items-center justify-between gap-3 text-sm">
                    <span>{what}</span>
                    <span className="flex shrink-0 items-center gap-1">
                      {keys.map((combo) => (
                        <kbd
                          key={combo}
                          className="rounded border bg-muted px-1.5 font-mono text-[0.6875rem]"
                        >
                          {combo}
                        </kbd>
                      ))}
                    </span>
                  </li>
                ))}
              </ul>
            </section>
          ))}
        </div>
      </DialogContent>
    </Dialog>
  );
}
