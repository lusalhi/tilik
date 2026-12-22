// Penulisan rumus: saran kolom dan fungsi, dan pemeriksaan langsung oleh mesin.
import { html, useState, useEffect, useRef, useMemo, cls } from "./kit.js";
import { post } from "./api.js";
import { Btn, Icon, Input, Field, Spin } from "./ui.js";
import { TYPE_NAME, typeIcon } from "./model.js";

const ROWS = [
  ["if", "if(condition, result, otherwise)", "Pick a value based on a condition", 'if([Total] > 100000, "large", "small")'], ["coalesce", "coalesce(a, b)", "First value that isn't empty"], ["isnull", "isnull(x)", "True if empty"], ["notnull", "notnull(x)", "True if filled"],
  ["between", "between(x, a, b)", "True if between a and b"], ["in", "in(x, a, b, ...)", "True if it matches one of them"],
  ["round", "round(x, decimals)", "Round"], ["floor", "floor(x)", "Round down"], ["ceil", "ceil(x)", "Round up"], ["abs", "abs(x)", "Absolute value"], ["sqrt", "sqrt(x)", "Square root"], ["power", "power(x, n)", "Power"], ["ln", "ln(x)", "Natural logarithm"], ["log", "log(x)", "Base 10 logarithm"], ["exp", "exp(x)", "e to the power of x"], ["min", "min(a, b)", "Smallest of several columns"], ["max", "max(a, b)", "Largest of several columns"],
  ["concat", "concat(a, b, ...)", "Join text"], ["upper", "upper(x)", "Uppercase"], ["lower", "lower(x)", "Lowercase"], ["trim", "trim(x)", "Remove spaces at both ends"], ["length", "length(x)", "Number of characters"], ["left", "left(x, n)", "First n characters"], ["right", "right(x, n)", "Last n characters"], ["substring", "substring(x, start, n)", "Part of the text"], ["replace", "replace(x, find, replacement)", "Replace text"],
  ["contains", "contains(x, text)", "True if it contains the text"], ["startswith", "startswith(x, text)", "True if it starts with the text"], ["endswith", "endswith(x, text)", "True if it ends with the text"],
  ["today", "today()", "Today's date"], ["now", "now()", "Current time"], ["datediff", 'datediff(start, end, "day")', "Difference between times"], ["dateadd", 'dateadd(x, n, "month")', "Shift a time"], ["datetrunc", 'datetrunc(x, "month")', "Start of the time unit"], ["year", "year(x)", "Year"], ["quarter", "quarter(x)", "Quarter"], ["month", "month(x)", "Month"], ["day", "day(x)", "Day of the month"], ["weekday", "weekday(x)", "Day, 1 = Monday"], ["hour", "hour(x)", "Hour"], ["minute", "minute(x)", "Minute"],
];
const AGGS = [
  ["count", "count()", "Number of rows"], ["countif", "countif(condition)", "Number of rows that meet the condition", "countif([Rating] >= 4)"], ["sum", "sum(x)", "Sum"], ["sumif", "sumif(x, condition)", "Sum of rows that meet the condition"], ["avg", "avg(x)", "Average"], ["min", "min(x)", "Minimum"], ["max", "max(x)", "Maximum"], ["distinct", "distinct(x)", "Number of distinct values"], ["median", "median(x)", "Median"], ["stddev", "stddev(x)", "Standard deviation"], ["share", "share(condition)", "Share of rows that meet the condition, 0 to 1"],
];

/**
 * mode: "row" (kolom), "agg" (hitungan), "filter" (syarat).
 * probe(expr, name) menghasilkan pertanyaan kecil untuk diperiksa mesin.
 */
export function FormulaEditor({ mode = "row", groups, value = "", name = "", probe, onSave, onDrop, taken = [] }) {
  const [expr, setExpr] = useState(value);
  const [title, setTitle] = useState(name);
  const [state, setState] = useState({ busy: false });
  const [sug, setSug] = useState(null);
  const [cur, setCur] = useState(0);
  const [help, setHelp] = useState(!value);
  const ref = useRef(null);
  const fns = mode === "agg" ? [...AGGS, ...ROWS.filter((r) => !["min", "max"].includes(r[0]))] : ROWS;
  const cols = useMemo(() => groups.filter((g) => !g.dup).flatMap((g, i) => g.items.map((c) => ({ text: `[${i === 0 || g.title === "Formula column" ? c.label : `${g.title} → ${c.label}`}]`, label: c.label, hint: i ? g.title : "", icon: typeIcon(c) }))), [groups]);
  const clash = title.trim() && taken.some((t) => t.toLowerCase() === title.trim().toLowerCase() && t !== name);

  useEffect(() => {
    if (!expr.trim()) return setState({ busy: false });
    const stop = new AbortController();
    setState((s) => ({ ...s, busy: true }));
    const t = setTimeout(async () => {
      try {
        const r = await post("/api/check", { ask: { query: probe(expr, title.trim() || "Formula") } }, stop.signal);
        setState({ busy: false, ok: true, ty: mode === "filter" ? "bool" : r.cols?.[r.cols.length - 1]?.ty });
      } catch (e) { if (e.name !== "AbortError") setState({ busy: false, bad: e.message.replace(/^Custom column "[^"]*": /, "") }); }
    }, 260);
    return () => { stop.abort(); clearTimeout(t); };
  }, [expr]);

  const suggest = () => {
    const el = ref.current, left = el.value.slice(0, el.selectionStart);
    const open = left.lastIndexOf("["), close = left.lastIndexOf("]");
    let from, word, list;
    if (open > close) {
      [from, word] = [open, left.slice(open + 1).toLowerCase()];
      list = cols.filter((c) => c.text.toLowerCase().includes(word));
    } else {
      const m = /[\p{L}_]\w*$/u.exec(left);
      if (!m) return setSug(null);
      [from, word] = [m.index, m[0].toLowerCase()];
      list = [...fns.filter((f) => f[0].startsWith(word)).map((f) => ({ text: f[0] + (f[1].endsWith("()") ? "()" : "("), label: f[1], hint: f[2], icon: "formula" })), ...cols.filter((c) => c.label.toLowerCase().includes(word))];
    }
    setCur(0);
    setSug(list.length ? { from, list: list.slice(0, 40) } : null);
  };
  // Isi kotak diganti saat itu juga, supaya huruf yang diketik cepat setelahnya tidak hilang.
  const put = (text, at) => { const el = ref.current; el.value = text; el.focus(); el.setSelectionRange(at, at); setExpr(text); };
  const take = (s) => {
    const el = ref.current, rest = el.value.slice(el.selectionStart).replace(/^[^\[\]]*\]/, (x) => (s.text.startsWith("[") && el.value.slice(0, el.selectionStart).lastIndexOf("[") > el.value.slice(0, el.selectionStart).lastIndexOf("]") ? "" : x));
    const head = el.value.slice(0, sug.from) + s.text;
    put(head + rest, head.length);
    setSug(null);
  };
  const ok = state.ok && !state.busy && (mode === "filter" || (title.trim() && !clash));
  const save = () => ok && onSave({ expr: expr.trim(), name: title.trim() });
  const insert = (t) => { const el = ref.current, a = el.selectionStart; put(el.value.slice(0, a) + t + el.value.slice(el.selectionEnd), a + t.length); };
  return html`<div class="formula form">
    ${mode !== "filter" && html`<${Field} label="Name" error=${clash && "This name is already in use."}><${Input} value=${title} onInput=${setTitle} placeholder=${mode === "agg" ? "e.g. Average spend" : "e.g. Margin"} autofocus=${!name} /><//>`}
    <div class="field"><span class="field-label">Formula ${state.busy && html`<${Spin} size=${12} />`}</span>
      <div class="fx"><textarea ref=${ref} class="input mono" rows="3" value=${expr} spellcheck=${false} autofocus=${!!name || mode === "filter"} aria-label="Formula" placeholder=${mode === "agg" ? "sum([Total]) / count()" : mode === "filter" ? "[Total] > 100000 and [Rating] >= 4" : "[Price] - [Cost]"}
        onInput=${(e) => { setExpr(e.target.value); suggest(); }} onClick=${suggest} onBlur=${() => setTimeout(() => setSug(null), 150)}
        onKeyDown=${(e) => {
          if (sug) {
            if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); setCur((cur + (e.key === "ArrowDown" ? 1 : -1) + sug.list.length) % sug.list.length); return; }
            if (e.key === "Enter" || e.key === "Tab") { e.preventDefault(); take(sug.list[cur]); return; }
            if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); setSug(null); return; }
          }
          if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); save(); }
        }}></textarea>
        ${sug && html`<div class="fx-sug">${sug.list.map((s, i) => html`<button type="button" class=${cls("menu-item", i === cur && "at")} ref=${(el) => i === cur && el?.scrollIntoView({ block: "nearest" })} onPointerDown=${(e) => { e.preventDefault(); take(s); }}><${Icon} n=${s.icon} size=${14} /><span class="grow">${s.label}</span><span class="hint">${s.hint}</span></button>`)}</div>`}
      </div>
      ${state.bad ? html`<span class="field-error">${state.bad}</span>` : state.ok ? html`<span class="field-hint good"><${Icon} n="check" size=${13} /> ${mode === "filter" ? "The condition is valid" : `Result type: ${(TYPE_NAME[state.ty] || "value").toLowerCase()}`}</span>` : html`<span class="field-hint">Type [ to pick a column. You can use + - * / as well as and, or, not.</span>`}
    </div>
    <button type="button" class="link" aria-expanded=${help} onClick=${() => setHelp(!help)}><${Icon} n=${help ? "chevDown" : "chevRight"} size=${14} />Function list</button>
    ${help && html`<div class="fx-help">${fns.map((f) => html`<button type="button" onClick=${() => insert(f[3] || f[1])}><code>${f[1]}</code><span>${f[2]}</span></button>`)}</div>`}
    <div class="pop-foot">${onDrop && html`<${Btn} kind="bare" icon="trash" onClick=${onDrop}>Remove<//>`}<span class="grow"></span><${Btn} kind="main" disabled=${!ok} onClick=${save}>Save<//></div>
  </div>`;
}
