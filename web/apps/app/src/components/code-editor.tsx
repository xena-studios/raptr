// A text editor for server files: CodeMirror with the language picked from the file's
// name (properties, YAML, JSON, TOML, shell…), on the tokens' colours.
import { json } from "@codemirror/lang-json";
import { yaml } from "@codemirror/lang-yaml";
import { StreamLanguage } from "@codemirror/language";
import { properties } from "@codemirror/legacy-modes/mode/properties";
import { shell } from "@codemirror/legacy-modes/mode/shell";
import { toml } from "@codemirror/legacy-modes/mode/toml";
import { EditorState, type Extension } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { basicSetup } from "codemirror";
import { useEffect, useRef } from "react";

function language(path: string): Extension[] {
  const name = path.toLowerCase();
  if (name.endsWith(".json") || name.endsWith(".mcmeta")) return [json()];
  if (name.endsWith(".yml") || name.endsWith(".yaml")) return [yaml()];
  if (name.endsWith(".toml")) return [StreamLanguage.define(toml)];
  if (
    name.endsWith(".properties") ||
    name.endsWith(".cfg") ||
    name.endsWith(".ini") ||
    name.endsWith(".conf")
  )
    return [StreamLanguage.define(properties)];
  if (name.endsWith(".sh")) return [StreamLanguage.define(shell)];
  return [];
}

const theme = EditorView.theme({
  "&": {
    height: "100%",
    fontSize: "12.5px",
    backgroundColor: "var(--raptr-sunken)",
    color: "var(--raptr-text)",
  },
  ".cm-scroller": { fontFamily: "var(--raptr-font-mono)", lineHeight: "1.55" },
  ".cm-gutters": {
    backgroundColor: "var(--raptr-sunken)",
    color: "var(--raptr-text-muted)",
    border: "none",
    borderRight: "1px solid var(--raptr-rule)",
  },
  ".cm-activeLine, .cm-activeLineGutter": {
    backgroundColor: "color-mix(in oklab, var(--raptr-muted) 60%, transparent)",
  },
  "&.cm-focused": { outline: "none" },
  ".cm-cursor": { borderLeftColor: "var(--raptr-accent)" },
  "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection": {
    backgroundColor: "color-mix(in oklab, var(--raptr-accent) 30%, transparent) !important",
  },
  ".cm-panels": { backgroundColor: "var(--raptr-raised)", color: "var(--raptr-text)" },
});

export default function CodeEditor({
  path,
  value,
  onChange,
  onSave,
  readOnly,
}: {
  path: string;
  value: string;
  onChange: (text: string) => void;
  onSave: () => void;
  readOnly?: boolean;
}) {
  const box = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const handlers = useRef({ onChange, onSave });
  handlers.current = { onChange, onSave };

  // biome-ignore lint/correctness/useExhaustiveDependencies: the editor is made once per file; later values come from typing
  useEffect(() => {
    if (!box.current) return;
    const v = new EditorView({
      parent: box.current,
      state: EditorState.create({
        doc: value,
        extensions: [
          basicSetup,
          theme,
          ...language(path),
          EditorState.readOnly.of(Boolean(readOnly)),
          keymap.of([
            {
              key: "Mod-s",
              preventDefault: true,
              run: () => {
                handlers.current.onSave();
                return true;
              },
            },
          ]),
          EditorView.updateListener.of((u) => {
            if (u.docChanged) handlers.current.onChange(u.state.doc.toString());
          }),
        ],
      }),
    });
    view.current = v;
    return () => v.destroy();
  }, [path, readOnly]);

  return <div ref={box} className="h-full min-h-0 overflow-hidden selectable" />;
}
