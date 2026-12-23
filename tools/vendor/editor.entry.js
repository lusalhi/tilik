import { EditorState, Compartment, Prec, Annotation } from "@codemirror/state";
import { EditorView, keymap, lineNumbers, highlightActiveLine, highlightActiveLineGutter, drawSelection, placeholder, Decoration, ViewPlugin, MatchDecorator } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { autocompletion, completionKeymap, closeBrackets, closeBracketsKeymap } from "@codemirror/autocomplete";
import { syntaxHighlighting, HighlightStyle, bracketMatching, indentOnInput } from "@codemirror/language";
import { sql, SQLDialect, PostgreSQL, MySQL, SQLite, PLSQL } from "@codemirror/lang-sql";
import { tags as t } from "@lezer/highlight";

// Tanda kutip ganda di Oracle menandai nama kolom, bukan teks.
const Oracle = SQLDialect.define({ ...PLSQL.spec, doubleQuotedStrings: false });
const DIALECT = { sqlite: SQLite, postgres: PostgreSQL, mysql: MySQL, oracle: Oracle };

// Warna diambil dari variabel CSS supaya ikut tema terang dan gelap.
const colors = HighlightStyle.define([
  { tag: [t.keyword, t.operatorKeyword, t.modifier], color: "var(--code-key)", fontWeight: "600" },
  { tag: [t.string, t.special(t.string)], color: "var(--code-str)" },
  { tag: [t.number, t.bool, t.null], color: "var(--code-num)" },
  { tag: [t.lineComment, t.blockComment], color: "var(--ink-3)", fontStyle: "italic" },
  { tag: [t.typeName, t.standard(t.name)], color: "var(--code-fn)" },
  { tag: [t.operator, t.punctuation], color: "var(--ink-2)" },
]);

const vars = new MatchDecorator({ regexp: /\{\{[^{}\n]*\}\}/g, decoration: Decoration.mark({ class: "cm-var" }) });
const marks = ViewPlugin.fromClass(
  class {
    constructor(v) { this.decorations = vars.createDeco(v); }
    update(u) { this.decorations = vars.updateDeco(u, this.decorations); }
  },
  { decorations: (v) => v.decorations },
);

// Penanda perubahan yang datang dari halaman, bukan dari ketikan.
const fromPage = Annotation.define();

/** Editor SQL. Mengembalikan pegangan kecil: set, insert, lang, focus, destroy. */
export function sqlEditor(parent, { doc = "", dialect = "sqlite", schema = {}, readOnly = false, onChange, onRun, hint = "" }) {
  const lang = new Compartment();
  const mk = (d, s) => sql({ dialect: DIALECT[d] || SQLite, schema: s, upperCaseKeywords: true });
  const view = new EditorView({
    parent,
    state: EditorState.create({
      doc,
      extensions: [
        Prec.highest(keymap.of([
          { key: "Mod-Enter", run: () => (onRun && onRun(), true) },
        ])),
        lineNumbers(), highlightActiveLineGutter(), highlightActiveLine(), history(), drawSelection(), indentOnInput(), bracketMatching(), closeBrackets(),
        autocompletion({ icons: false }),
        keymap.of([...closeBracketsKeymap, ...defaultKeymap, ...historyKeymap, ...completionKeymap, indentWithTab]),
        syntaxHighlighting(colors), marks, lang.of(mk(dialect, schema)), placeholder(hint), EditorView.lineWrapping,
        EditorState.readOnly.of(readOnly),
        EditorView.contentAttributes.of({ "aria-label": "Editor SQL" }),
        EditorView.updateListener.of((u) => { if (u.docChanged && onChange && !u.transactions.some((t) => t.annotation(fromPage))) onChange(u.state.doc.toString()); }),
      ],
    }),
  });
  return {
    get: () => view.state.doc.toString(),
    set: (s) => { if (s !== view.state.doc.toString()) view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: s }, annotations: fromPage.of(true) }); },
    insert: (s) => { view.dispatch(view.state.replaceSelection(s)); view.focus(); },
    lang: (d, s) => view.dispatch({ effects: lang.reconfigure(mk(d, s)) }),
    focus: () => view.focus(),
    destroy: () => view.destroy(),
  };
}
