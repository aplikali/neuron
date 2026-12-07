/** A JavaScript editor (CodeMirror), in the colors of the app. */

import { useEffect, useRef } from "react";
import { closeBrackets, closeBracketsKeymap } from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { javascript } from "@codemirror/lang-javascript";
import { HighlightStyle, bracketMatching, indentOnInput, syntaxHighlighting } from "@codemirror/language";
import { EditorState } from "@codemirror/state";
import {
  EditorView,
  drawSelection,
  highlightActiveLine,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
} from "@codemirror/view";
import { tags as t } from "@lezer/highlight";

const theme = EditorView.theme(
  {
    "&": { height: "100%", color: "#dfe1e8", backgroundColor: "transparent", fontSize: "12.5px" },
    ".cm-scroller": { fontFamily: "var(--mono)", lineHeight: "1.6" },
    ".cm-content": { caretColor: "#fff", padding: "10px 0" },
    ".cm-cursor": { borderLeftColor: "#fff" },
    "&.cm-focused": { outline: "none" },
    "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection": {
      backgroundColor: "rgba(138, 155, 255, 0.28) !important",
    },
    ".cm-gutters": { backgroundColor: "transparent", color: "#4f5360", border: "none" },
    ".cm-lineNumbers .cm-gutterElement": { padding: "0 14px 0 12px" },
    ".cm-activeLine": { backgroundColor: "rgba(255, 255, 255, 0.03)" },
    ".cm-activeLineGutter": { backgroundColor: "transparent", color: "#9196a4" },
    ".cm-matchingBracket": { backgroundColor: "rgba(255, 255, 255, 0.1)", outline: "none" },
    ".cm-foldGutter": { display: "none" },
    ".cm-tooltip": { backgroundColor: "#1d1e22", border: "1px solid rgba(255, 255, 255, 0.11)" },
    ".cm-tooltip-autocomplete > ul > li[aria-selected]": { backgroundColor: "rgba(138, 155, 255, 0.3)" },
    ".cm-panels": { backgroundColor: "#18191c", color: "#dfe1e8" },
  },
  { dark: true },
);

const highlight = HighlightStyle.define([
  { tag: t.comment, color: "#6b7080", fontStyle: "italic" },
  { tag: [t.keyword, t.controlKeyword, t.moduleKeyword, t.definitionKeyword], color: "#c792ea" },
  { tag: [t.string, t.special(t.string)], color: "#a5d6a7" },
  { tag: [t.number, t.bool, t.null], color: "#f7a76c" },
  { tag: t.function(t.variableName), color: "#8ab4ff" },
  { tag: t.function(t.propertyName), color: "#8ab4ff" },
  { tag: t.definition(t.variableName), color: "#e6e8ee" },
  { tag: t.propertyName, color: "#b8c2ff" },
  { tag: t.operator, color: "#9196a4" },
]);

/** Edits `doc`; mount it again (with a `key`) to edit another one. Loaded on demand: CodeMirror
 * is most of the editor window's code. */
export default function CodeEditor({ doc, onChange }: { doc: string; onChange: (code: string) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const changed = useRef(onChange);
  changed.current = onChange;

  useEffect(() => {
    const view = new EditorView({
      parent: box.current!,
      state: EditorState.create({
        doc,
        extensions: [
          lineNumbers(),
          highlightActiveLineGutter(),
          highlightActiveLine(),
          drawSelection(),
          history(),
          indentOnInput(),
          bracketMatching(),
          closeBrackets(),
          keymap.of([...closeBracketsKeymap, ...defaultKeymap, ...historyKeymap, indentWithTab]),
          javascript(),
          theme,
          syntaxHighlighting(highlight),
          EditorView.updateListener.of((update) => {
            if (update.docChanged) changed.current(update.state.doc.toString());
          }),
        ],
      }),
    });
    return () => view.destroy();
    // The document only seeds the editor, which then owns the text.
  }, []);

  return <div className="code" ref={box} />;
}
