// Monaco, the editor from VS Code, for server files: its language picked from the file's
// name (server.properties and TOML as INI, YAML, JSON and .mcmeta, scripts…), its
// colours from Raptr's tokens (light or dark, following the theme), ⌘S to save.
// Loaded only when a file is opened (its own chunk, with its workers).
import "monaco-editor/editor/editor.main.js";
import * as monaco from "monaco-editor";
import EditorWorker from "monaco-editor/editor/editor.worker.js?worker";
import CssWorker from "monaco-editor/languages/features/css/css.worker.js?worker";
import HtmlWorker from "monaco-editor/languages/features/html/html.worker.js?worker";
import JsonWorker from "monaco-editor/languages/features/json/json.worker.js?worker";
import TsWorker from "monaco-editor/languages/features/typescript/ts.worker.js?worker";
import { useEffect, useRef } from "react";

self.MonacoEnvironment = {
  getWorker(_id: string, label: string) {
    if (label === "json") return new JsonWorker();
    if (label === "css" || label === "scss" || label === "less") return new CssWorker();
    if (label === "html" || label === "handlebars" || label === "razor") return new HtmlWorker();
    if (label === "typescript" || label === "javascript") return new TsWorker();
    return new EditorWorker();
  },
};

const BY_EXTENSION: Record<string, string> = {
  properties: "ini",
  cfg: "ini",
  conf: "ini",
  ini: "ini",
  lang: "ini",
  toml: "ini",
  yml: "yaml",
  yaml: "yaml",
  json: "json",
  json5: "json",
  mcmeta: "json",
  sh: "shell",
  bash: "shell",
  bat: "bat",
  cmd: "bat",
  ps1: "powershell",
  js: "javascript",
  mjs: "javascript",
  cjs: "javascript",
  ts: "typescript",
  py: "python",
  lua: "lua",
  java: "java",
  kt: "kotlin",
  kts: "kotlin",
  xml: "xml",
  md: "markdown",
  html: "html",
  css: "css",
  sql: "sql",
  dockerfile: "dockerfile",
};

/** Monaco's language for a file, and the name people know it by. */
export function languageOf(path: string): { id: string; label: string } {
  const name = path.toLowerCase().split("/").at(-1) ?? "";
  const ext = name === "dockerfile" ? "dockerfile" : (name.split(".").at(-1) ?? "");
  const id = BY_EXTENSION[ext] ?? "plaintext";
  const label =
    id === "plaintext"
      ? "Plain text"
      : (monaco.languages.getLanguages().find((l) => l.id === id)?.aliases?.[0] ?? id);
  return { id, label };
}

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
}: {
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

/** Puts new text in an open editor (loading the file's latest version). */
export function replaceText(next: string) {
  const e = monaco.editor.getEditors()[0];
  e?.getModel()?.setValue(next);
}
