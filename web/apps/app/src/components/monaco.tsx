// Monaco, the editor from VS Code, for server files: its language picked from the file's
// name (server.properties and TOML as INI, YAML, JSON and .mcmeta, scripts…), its
// colours from Raptr's tokens (light or dark, following the theme), ⌘S to save.
// Its own chunk, with its workers, all bundled with the app (no CDN); fetched ahead of the
// first file (lib/chunks.ts) and made once, then reused by every editor.
// Only what Raptr's files need: the editor, the everyday editing features, the languages
// in lib/languages.ts (colours only) and JSON's checking. Not the TypeScript, CSS and HTML
// language services (about 9 MB), which server files don't need.
import * as monaco from "monaco-editor/editor/editor.api.js";
import "monaco-editor/editor/browser/coreCommands.js";
import "monaco-editor/editor/contrib/bracketMatching/browser/bracketMatching.js";
import "monaco-editor/editor/contrib/caretOperations/browser/caretOperations.js";
import "monaco-editor/editor/contrib/caretOperations/browser/transpose.js";
import "monaco-editor/editor/contrib/clipboard/browser/clipboard.js";
import "monaco-editor/editor/contrib/comment/browser/comment.js";
import "monaco-editor/editor/contrib/contextmenu/browser/contextmenu.js";
import "monaco-editor/editor/contrib/cursorUndo/browser/cursorUndo.js";
import "monaco-editor/editor/contrib/dnd/browser/dnd.js";
import "monaco-editor/features/find/register.js";
import "monaco-editor/editor/contrib/folding/browser/folding.js";
import "monaco-editor/editor/contrib/fontZoom/browser/fontZoom.js";
import "monaco-editor/editor/contrib/format/browser/formatActions.js";
import "monaco-editor/editor/contrib/hover/browser/hoverContribution.js";
import "monaco-editor/editor/contrib/indentation/browser/indentation.js";
import "monaco-editor/editor/contrib/lineSelection/browser/lineSelection.js";
import "monaco-editor/editor/contrib/linesOperations/browser/linesOperations.js";
import "monaco-editor/editor/contrib/links/browser/links.js";
import "monaco-editor/editor/contrib/multicursor/browser/multicursor.js";
import "monaco-editor/editor/contrib/readOnlyMessage/browser/contribution.js";
import "monaco-editor/editor/contrib/smartSelect/browser/smartSelect.js";
import "monaco-editor/editor/contrib/snippet/browser/snippetController2.js";
import "monaco-editor/editor/contrib/stickyScroll/browser/stickyScrollContribution.js";
import "monaco-editor/editor/contrib/suggest/browser/suggestController.js";
import "monaco-editor/editor/contrib/tokenization/browser/tokenization.js";
import "monaco-editor/editor/contrib/wordHighlighter/browser/wordHighlighter.js";
import "monaco-editor/editor/contrib/wordOperations/browser/wordOperations.js";
import "monaco-editor/editor/contrib/wordPartOperations/browser/wordPartOperations.js";
import "monaco-editor/editor/standalone/browser/quickAccess/standaloneCommandsQuickAccess.js";
import "monaco-editor/editor/standalone/browser/quickAccess/standaloneGotoLineQuickAccess.js";
import "monaco-editor/languages/features/json/register.js";
import "monaco-editor/languages/definitions/ini/register.js";
import "monaco-editor/languages/definitions/yaml/register.js";
import "monaco-editor/languages/definitions/shell/register.js";
import "monaco-editor/languages/definitions/bat/register.js";
import "monaco-editor/languages/definitions/powershell/register.js";
import "monaco-editor/languages/definitions/javascript/register.js";
import "monaco-editor/languages/definitions/typescript/register.js";
import "monaco-editor/languages/definitions/python/register.js";
import "monaco-editor/languages/definitions/lua/register.js";
import "monaco-editor/languages/definitions/java/register.js";
import "monaco-editor/languages/definitions/kotlin/register.js";
import "monaco-editor/languages/definitions/xml/register.js";
import "monaco-editor/languages/definitions/markdown/register.js";
import "monaco-editor/languages/definitions/html/register.js";
import "monaco-editor/languages/definitions/css/register.js";
import "monaco-editor/languages/definitions/sql/register.js";
import "monaco-editor/languages/definitions/dockerfile/register.js";
import EditorWorker from "monaco-editor/editor/editor.worker.js?worker";
import JsonWorker from "monaco-editor/languages/features/json/json.worker.js?worker";
import { type Ref, useEffect, useImperativeHandle, useRef } from "react";
import { languageOf } from "@/lib/languages";

// One editor worker started ahead (lib/chunks.ts's preloadEditor), handed to the first
// editor that asks; later ones start their own as Monaco needs them.
let spare: Worker | undefined;

/** Starts the editor's worker before the first file opens. */
export function warmUp(): void {
  spare ??= new EditorWorker();
}

self.MonacoEnvironment = {
  getWorker(_id: string, label: string) {
    if (label === "json") return new JsonWorker();
    const worker = spare ?? new EditorWorker();
    spare = undefined;
    return worker;
  },
};

/** Raptr's colours, read from the page, as a Monaco theme. */
function defineTheme(): string {
  const css = getComputedStyle(document.documentElement);
  const v = (name: string) => css.getPropertyValue(name).trim();
  const dark = document.documentElement.dataset.theme !== "light";
  const hex = (c: string, alpha = "") => (/^#[0-9a-f]{6}$/i.test(c) ? `${c}${alpha}` : c);
  const accent = v("--raptr-accent");
  monaco.editor.defineTheme("raptr", {
    base: dark ? "vs-dark" : "vs",
    inherit: true,
    rules: [
      { token: "comment", foreground: v("--raptr-text-muted").slice(1), fontStyle: "italic" },
      { token: "key", foreground: accent.slice(1) },
      { token: "type", foreground: accent.slice(1) },
      { token: "string", foreground: v("--raptr-ok").slice(1) },
      { token: "number", foreground: v("--raptr-warn").slice(1) },
      { token: "keyword", foreground: accent.slice(1) },
    ],
    colors: {
      "editor.background": hex(v("--raptr-raised")),
      "editor.foreground": hex(v("--raptr-text")),
      "editorLineNumber.foreground": hex(v("--raptr-text-muted"), "99"),
      "editorLineNumber.activeForeground": hex(v("--raptr-text")),
      "editor.lineHighlightBackground": hex(v("--raptr-muted"), "80"),
      "editor.lineHighlightBorder": "#00000000",
      "editorCursor.foreground": hex(accent),
      "editor.selectionBackground": hex(accent, "40"),
      "editor.inactiveSelectionBackground": hex(accent, "26"),
      "editor.findMatchBackground": hex(v("--raptr-warn"), "55"),
      "editor.findMatchHighlightBackground": hex(v("--raptr-warn"), "30"),
      "editorIndentGuide.background1": hex(v("--raptr-rule")),
      "editorIndentGuide.activeBackground1": hex(v("--raptr-text-muted"), "80"),
      "editorWidget.background": hex(v("--raptr-raised")),
      "editorWidget.border": hex(v("--raptr-rule")),
      "editorSuggestWidget.background": hex(v("--raptr-raised")),
      "editorSuggestWidget.selectedBackground": hex(v("--raptr-muted")),
      "editorHoverWidget.background": hex(v("--raptr-raised")),
      "input.background": hex(v("--raptr-bg")),
      "input.border": hex(v("--raptr-rule")),
      focusBorder: hex(accent, "99"),
      "scrollbarSlider.background": hex(v("--raptr-text-muted"), "33"),
      "scrollbarSlider.hoverBackground": hex(v("--raptr-text-muted"), "55"),
      "minimap.background": hex(v("--raptr-raised")),
      "widget.shadow": dark ? "#00000080" : "#00000026",
      "widget.border": hex(v("--raptr-rule")),
      "editorWidget.foreground": hex(v("--raptr-text")),
      "input.foreground": hex(v("--raptr-text")),
      "input.placeholderForeground": hex(v("--raptr-text-muted")),
      "inputOption.activeBorder": hex(accent),
      "inputOption.activeBackground": hex(accent, "33"),
      // The right-click menu.
      "menu.background": hex(v("--raptr-raised")),
      "menu.foreground": hex(v("--raptr-text")),
      "menu.border": hex(v("--raptr-rule")),
      "menu.selectionBackground": hex(v("--raptr-muted")),
      "menu.selectionForeground": hex(v("--raptr-text")),
      "menu.separatorBackground": hex(v("--raptr-rule")),
      // F1's command palette, and lists in widgets (suggestions, peek).
      "quickInput.background": hex(v("--raptr-raised")),
      "quickInput.foreground": hex(v("--raptr-text")),
      "quickInputTitle.background": hex(v("--raptr-raised")),
      "quickInputList.focusBackground": hex(v("--raptr-muted")),
      "quickInputList.focusForeground": hex(v("--raptr-text")),
      "quickInputList.focusIconForeground": hex(v("--raptr-text")),
      "pickerGroup.foreground": hex(accent),
      "pickerGroup.border": hex(v("--raptr-rule")),
      "list.activeSelectionBackground": hex(v("--raptr-muted")),
      "list.activeSelectionForeground": hex(v("--raptr-text")),
      "list.inactiveSelectionBackground": hex(v("--raptr-muted"), "99"),
      "list.focusBackground": hex(v("--raptr-muted")),
      "list.focusForeground": hex(v("--raptr-text")),
      "list.focusOutline": "#00000000",
      "list.hoverBackground": hex(v("--raptr-muted"), "99"),
      "list.highlightForeground": hex(accent),
      "list.focusHighlightForeground": hex(accent),
      descriptionForeground: hex(v("--raptr-text-muted")),
      "keybindingLabel.background": hex(v("--raptr-muted")),
      "keybindingLabel.foreground": hex(v("--raptr-text")),
      "keybindingLabel.border": hex(v("--raptr-rule")),
      "keybindingLabel.bottomBorder": hex(v("--raptr-rule")),
      "editorSuggestWidget.foreground": hex(v("--raptr-text")),
      "editorSuggestWidget.border": hex(v("--raptr-rule")),
      "editorSuggestWidget.highlightForeground": hex(accent),
      "editorSuggestWidget.selectedForeground": hex(v("--raptr-text")),
      "editorHoverWidget.border": hex(v("--raptr-rule")),
      "editorHoverWidget.foreground": hex(v("--raptr-text")),
      "editorStickyScroll.background": hex(v("--raptr-raised")),
      "editorStickyScrollHover.background": hex(v("--raptr-muted")),
      "editorBracketMatch.background": hex(accent, "26"),
      "editorBracketMatch.border": hex(accent, "80"),
    },
  });
  return "raptr";
}

/** What the pane can do to an open editor. */
export interface EditorHandle {
  /** Replaces the text (loading another version of the file). */
  setValue: (text: string) => void;
}

export interface Cursor {
  line: number;
  column: number;
}

export default function MonacoEditor({
  path,
  value,
  onChange,
  onSave,
  onCursor,
  readOnly,
  wordWrap,
  handle,
}: {
  handle?: Ref<EditorHandle>;
  path: string;
  value: string;
  onChange?: (value: string) => void;
  onSave?: () => void;
  onCursor?: (c: Cursor) => void;
  readOnly?: boolean;
  wordWrap?: boolean;
}) {
  const box = useRef<HTMLDivElement>(null);
  const editor = useRef<monaco.editor.IStandaloneCodeEditor | null>(null);
  // The latest handlers, without remaking the editor when they change.
  const handlers = useRef({ onChange, onSave, onCursor });
  handlers.current = { onChange, onSave, onCursor };
  // Only where the editor starts: it's made once per file (the pane is keyed by path).
  const initial = useRef(value);

  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const font = getComputedStyle(document.documentElement).getPropertyValue("--raptr-font-mono");
    const model = monaco.editor.createModel(initial.current, languageOf(path).id);
    const e = monaco.editor.create(el, {
      model,
      theme: defineTheme(),
      automaticLayout: true,
      fontFamily: font,
      fontSize: 13,
      lineHeight: 20,
      tabSize: 2,
      minimap: { enabled: false },
      scrollBeyondLastLine: false,
      renderLineHighlight: "all",
      smoothScrolling: true,
      padding: { top: 8, bottom: 8 },
      stickyScroll: { enabled: true },
      fixedOverflowWidgets: true,
    });
    editor.current = e;
    e.onDidChangeModelContent(() => handlers.current.onChange?.(e.getValue()));
    e.onDidChangeCursorPosition((c) =>
      handlers.current.onCursor?.({ line: c.position.lineNumber, column: c.position.column }),
    );
    e.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS, () => handlers.current.onSave?.());
    e.focus();
    // Follow the app's light or dark theme.
    const watch = new MutationObserver(() => monaco.editor.setTheme(defineTheme()));
    watch.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme", "data-style"],
    });
    return () => {
      watch.disconnect();
      e.dispose();
      model.dispose();
      editor.current = null;
    };
  }, [path]);

  useImperativeHandle(handle, () => ({
    setValue: (text) => {
      const model = editor.current?.getModel();
      if (model && model.getValue() !== text) model.setValue(text);
    },
  }));

  useEffect(() => {
    editor.current?.updateOptions({
      readOnly: Boolean(readOnly),
      wordWrap: wordWrap ? "on" : "off",
    });
  }, [readOnly, wordWrap]);

  // `monaco-component` carries the theme's colours, which Monaco's own popups (the
  // right-click menu, in a shadow root beside the editor) inherit from here.
  return <div ref={box} className="monaco-component h-full w-full" />;
}
