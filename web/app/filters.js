// Pemilih kolom dan penyunting saringan, dipakai di pertanyaan maupun dashboard.
import { html, useState, useEffect, useMemo, cls } from "./kit.js";
import { isNum, isTime, num, show, prefs, readNum, DAYS, MONTHS } from "./format.js";
import { get } from "./api.js";
import { Btn, Icon, Seg, Select, SearchList, Check, Spin, Input } from "./ui.js";
import { typeIcon, relText } from "./model.js";

/** Daftar kolom yang bisa dicari. `only` menyaring jenis kolom. */
export function ColumnPicker({ groups, onPick, only, foot, placeholder = "Search columns" }) {
  const list = useMemo(() => groups.filter((g) => !g.dup).map((g, k) => ({ title: g.title, sub: g.sub, items: g.items.filter((i) => !only || only(i)).map((i) => ({ key: k + JSON.stringify(i.ref), label: i.label, icon: typeIcon(i), find: i.field?.name, item: i, group: g })) })).filter((g) => g.items.length), [groups, only]);
  return html`<${SearchList} groups=${list} placeholder=${placeholder} empty="No matching columns." onPick=${(x) => onPick({ ...x.item, group: x.group })} foot=${foot} />`;
}

const QUICK = [
  { dir: "this", unit: "day" }, { dir: "past", n: 1, unit: "day" }, { dir: "past", n: 7, unit: "day" }, { dir: "past", n: 30, unit: "day" }, "-",
  { dir: "this", unit: "week" }, { dir: "past", n: 1, unit: "week" }, { dir: "this", unit: "month" }, { dir: "past", n: 1, unit: "month" }, { dir: "past", n: 3, unit: "month" }, { dir: "past", n: 12, unit: "month" }, "-",
  { dir: "this", unit: "year" }, { dir: "past", n: 1, unit: "year" },
];
const cap = (s) => s[0].toUpperCase() + s.slice(1);
const eq = (a, b) => a && b && a.dir === b.dir && a.unit === b.unit && (a.dir === "this" || (a.n || 1) === (b.n || 1)) && !!a.current === !!b.current;
const PARTS = [["day_of_week", "Day of week"], ["month_of_year", "Month of year"], ["hour_of_day", "Hour of day"], ["quarter_of_year", "Quarter"]];
const partItems = (p) => p === "day_of_week" ? DAYS.map((l, i) => [i + 1, l]) : p === "month_of_year" ? MONTHS.map((l, i) => [i + 1, l]) : p === "quarter_of_year" ? [1, 2, 3, 4].map((i) => [i, "Q" + i]) : Array.from({ length: 24 }, (_, i) => [i, String(i).padStart(2, "0") + ":00"]);

/** Saringan waktu. Nilainya {op, args}. */
export function DateFilter({ value, onSave, clock, blanks = true }) {
  const v = value || {};
  const kind = !v.op || (v.op === "rel" && QUICK.some((q) => q !== "-" && eq(q, v.args?.[0]))) ? "quick" : v.op === "rel" ? "rel" : v.op === "part" ? "part" : ["is_null", "not_null"].includes(v.op) ? "quick" : "cal";
  const [tab, setTab] = useState(kind);
  const [rel, setRel] = useState(v.op === "rel" ? { n: 1, ...v.args[0] } : { dir: "past", n: 14, unit: "day" });
  const today = (prefs.now || "").slice(0, 10);
  const [cal, setCal] = useState(() => {
    if (v.op === "bucket") return { op: "between", a: v.args[1].slice(0, 10), b: v.args[1].slice(0, 10) };
    return ["between", "on", "before", "after"].includes(v.op) ? { op: v.op, a: v.args[0] || "", b: v.args[1] || "" } : { op: "between", a: "", b: today };
  });
  const [withTime, setWithTime] = useState(String(cal.a).includes("T") || String(cal.b).includes("T"));
  const [part, setPart] = useState(v.op === "part" ? { p: v.args[0], set: v.args[1] } : { p: "day_of_week", set: [] });
  const fit = (s) => (!s ? s : withTime ? (s.includes("T") ? s : s + "T00:00") : s.slice(0, 10));
  const okCal = cal.a && (cal.op !== "between" || cal.b);
  const save = () => {
    if (tab === "rel") onSave({ op: "rel", args: [rel.dir === "this" ? { dir: "this", unit: rel.unit } : { dir: rel.dir, n: Math.max(1, rel.n || 1), unit: rel.unit, ...(rel.current ? { current: true } : {}) }] });
    else if (tab === "cal") onSave({ op: cal.op, args: cal.op === "between" ? [fit(cal.a), fit(cal.b)] : [fit(cal.a)] });
    else onSave({ op: "part", args: [part.p, part.set] });
  };
  const inp = (k, label) => html`<input class="input" type=${withTime ? "datetime-local" : "date"} aria-label=${label} value=${fit(cal[k])} onInput=${(e) => setCal({ ...cal, [k]: e.target.value })} />`;
  return html`<div class="datef">
    <${Seg} label="How to pick the time" value=${tab} options=${[{ value: "quick", label: "Quick" }, { value: "rel", label: "Relative" }, { value: "cal", label: "Calendar" }, { value: "part", label: "Recurring" }]} onChange=${setTab} />
    ${tab === "quick" && html`<div class="menu">${QUICK.map((q) => q === "-" ? html`<hr />` : html`<button type="button" class="menu-item" onClick=${() => onSave({ op: "rel", args: [q] })}><span class="grow">${cap(relText(q))}</span><span class="tick">${v.op === "rel" && eq(q, v.args[0]) && html`<${Icon} n="check" />`}</span></button>`)}
      ${blanks && html`<hr />${[["not_null", "Not empty"], ["is_null", "Empty"]].map(([op, l]) => html`<button type="button" class="menu-item" onClick=${() => onSave({ op, args: [] })}><span class="grow">${l}</span><span class="tick">${v.op === op && html`<${Icon} n="check" />`}</span></button>`)}`}</div>`}
    ${tab === "rel" && html`<div class="form"><div class="inline">
        <${Select} value=${rel.dir} aria-label="Direction" options=${[{ value: "past", label: "Previous" }, { value: "this", label: "Current" }, { value: "next", label: "Next" }]} onChange=${(dir) => setRel({ ...rel, dir })} />
        ${rel.dir !== "this" && html`<input class="input tiny" type="number" min="1" max="9999" aria-label="How many" value=${rel.n} onInput=${(e) => setRel({ ...rel, n: Number(e.target.value) })} />`}
        <${Select} value=${rel.unit} aria-label="Unit" options=${[...(clock === false ? [] : [{ value: "minute", label: "minutes" }, { value: "hour", label: "hours" }]), { value: "day", label: "days" }, { value: "week", label: "weeks" }, { value: "month", label: "months" }, { value: "quarter", label: "quarters" }, { value: "year", label: "years" }]} onChange=${(unit) => setRel({ ...rel, unit })} /></div>
      ${rel.dir !== "this" && html`<${Check} on=${!!rel.current} onChange=${(current) => setRel({ ...rel, current })}>Include ${rel.unit === "day" ? "today" : "this " + rel.unit}<//>`}</div>`}
    ${tab === "cal" && html`<div class="form"><${Seg} label="Time bounds" value=${cal.op} options=${[{ value: "between", label: "Range" }, { value: "on", label: "On" }, { value: "before", label: "Before" }, { value: "after", label: "After" }]} onChange=${(op) => setCal({ ...cal, op })} />
      ${cal.op === "between" ? html`<div class="stack">${inp("a", "From")}${inp("b", "To")}</div>` : inp("a", "Date")}
      ${clock !== false && html`<${Check} on=${withTime} onChange=${setWithTime}>Include time<//>`}</div>`}
    ${tab === "part" && html`<div class="form"><${Select} value=${part.p} aria-label="Part of time" options=${PARTS.filter(([k]) => clock !== false || k !== "hour_of_day").map(([value, label]) => ({ value, label }))} onChange=${(p) => setPart({ p, set: [] })} />
      <div class=${cls("chipset", part.p === "hour_of_day" && "hours")}>${partItems(part.p).map(([n, l]) => html`<button type="button" aria-pressed=${part.set.includes(n)} onClick=${() => setPart({ ...part, set: part.set.includes(n) ? part.set.filter((x) => x !== n) : [...part.set, n].sort((a, b) => a - b) })}>${l}</button>`)}</div></div>`}
    ${tab !== "quick" && html`<div class="pop-foot"><${Btn} kind="main" disabled=${(tab === "cal" && !okCal) || (tab === "part" && !part.set.length)} onClick=${save}>Apply<//></div>`}
  </div>`;
}

const seen = new Map();
/** Isi unik sebuah kolom, diambil dari database dan diingat sebentar. `within` membatasinya ke isi yang cocok dengan filter lain. */
export function loadValues(field, q = "", within) {
  const k = [field, q, JSON.stringify(within)].join("\u0000");
  if (!seen.has(k)) {
    if (seen.size > 200) seen.clear();
    const p = get(`/api/fields/${field}/values?${new URLSearchParams({ q, ...(within && { within: JSON.stringify(within) }) })}`);
    p.catch(() => seen.delete(k));
    seen.set(k, p);
    setTimeout(() => seen.delete(k), 120e3);
  }
  return seen.get(k);
}

/** Pilih satu atau banyak nilai dari isi kolom, atau ketik sendiri. within: {names, from}, filter lain yang menyempitkan pilihannya. */
export function ValueList({ field, col = {}, picked, onChange, single, within }) {
  const [q, setQ] = useState("");
  const [s, set] = useState({ list: [], more: false, busy: !!field });
  useEffect(() => {
    if (!field) return;
    let on = true;
    set((o) => ({ ...o, busy: true }));
    const t = setTimeout(() => loadValues(field, q, within?.from).then((r) => on && set({ list: r.values, more: r.more, busy: false }), (e) => on && set({ list: [], busy: false, bad: e.message })), q ? 180 : 0);
    return () => { on = false; clearTimeout(t); };
  }, [field, q, JSON.stringify(within?.from)]);
  const match = within && new Intl.ListFormat("en").format(within.names);
  const has = (v) => picked.some((p) => String(p) === String(v));
  const flip = (v) => onChange(single ? (has(v) ? [] : [v]) : has(v) ? picked.filter((p) => String(p) !== String(v)) : [...picked, v]);
  const typed = q.trim();
  const read = isNum(col.ty) ? readNum(typed) : typed, asValue = Number.isNaN(read) ? null : read;
  const fresh = typed && asValue !== null && !s.list.some((v) => String(v).toLowerCase() === typed.toLowerCase()) && !has(asValue);
  const rows = [...(q ? [] : picked.filter((p) => !s.list.some((v) => String(v) === String(p)))), ...s.list];
  return html`<div class="slist"><div class="slist-q"><${Icon} n="search" /><input autofocus value=${q} placeholder=${field ? "Search or type a value" : "Type a value, then Enter"} aria-label="Search values" spellcheck=${false} onInput=${(e) => setQ(e.target.value)} onKeyDown=${(e) => { if (e.key === "Enter" && typed) { e.preventDefault(); const hit = s.list.find((v) => String(v).toLowerCase() === typed.toLowerCase()); const v = hit ?? asValue; if (v !== null && v !== undefined) { flip(v); setQ(""); } } }} />${s.busy && html`<${Spin} size=${14} />`}</div>
    <div class="slist-in values">
      ${fresh && html`<button type="button" class="menu-item" onClick=${() => { flip(asValue); setQ(""); }}><${Icon} n="plus" /><span class="grow">Use "${typed}"</span></button>`}
      ${rows.map((v) => html`<label class="check" key=${String(v)}><input type="checkbox" checked=${has(v)} onChange=${() => flip(v)} /><span>${v === "" ? html`<i class="muted">(empty text)</i>` : show(v, col)}</span></label>`)}
      ${!s.busy && !rows.length && !fresh && html`<p class="slist-none">${s.bad || (match && !q ? `No values match ${match}.` : field ? "No matching values." : "No values yet.")}</p>`}
      ${s.more && html`<p class="slist-none">Only the first 200 values. Type to find others.</p>`}
    </div>${match && s.list.length > 0 && html`<p class="slist-foot slist-by">Only values that match ${match}.</p>`}</div>`;
}

const TEXT_OPS = [["=", "is"], ["!=", "is not"], ["contains", "contains"], ["not_contains", "doesn't contain"], ["starts", "starts with"], ["ends", "ends with"], ["is_empty", "is empty"], ["not_empty", "is not empty"]];
const NUM_OPS = [["=", "equal to"], ["!=", "not equal to"], ["between", "between"], [">", "greater than"], [">=", "at least"], ["<", "less than"], ["<=", "at most"], ["is_null", "is empty"], ["not_null", "is not empty"]];
const parse = readNum;
/** Kolom yang filternya dipilih dari daftar isi, bukan dari kalender atau batas angka. */
export const hasList = (c) => !isTime(c.ty) && c.ty !== "bool" && (!isNum(c.ty) || ["pk", "fk", "category"].includes(c.semantic));

/** Penyunting satu saringan untuk jenis kolom apa pun. */
export function FilterEditor({ item, value, onSave, onDrop, noValues }) {
  const v = value || {};
  const foot = (ok, save) => html`<div class="pop-foot">${onDrop && html`<${Btn} kind="bare" icon="trash" onClick=${onDrop}>Remove<//>`}<span class="grow"></span><${Btn} kind="main" disabled=${!ok} onClick=${save}>Apply<//></div>`;
  const ty = item.ty;
  if (isTime(ty)) return html`<${DateFilter} value=${v} onSave=${onSave} clock=${ty === "datetime"} />${onDrop && html`<div class="pop-foot"><${Btn} kind="bare" icon="trash" onClick=${onDrop}>Delete filter<//></div>`}`;
  if (ty === "bool") return html`<div class="menu">${[["Yes", { op: "=", args: [true] }], ["No", { op: "=", args: [false] }], ["Empty", { op: "is_null", args: [] }], ["Not empty", { op: "not_null", args: [] }]].map(([l, x]) => html`<button type="button" class="menu-item" onClick=${() => onSave(x)}><span class="grow">${l}</span></button>`)}${onDrop && html`<hr /><button type="button" class="menu-item danger" onClick=${onDrop}>Delete filter</button>`}</div>`;
  return !hasList(item) ? html`<${NumberFilter} item=${item} value=${v} foot=${foot} onSave=${onSave} noValues=${noValues} />` : html`<${TextFilter} item=${item} value=${v} foot=${foot} onSave=${onSave} noValues=${noValues} />`;
}

function NumberFilter({ item, value, foot, onSave }) {
  const [op, setOp] = useState(value.op && value.op !== "bin" ? value.op : value.op === "bin" ? "between" : "between");
  const txt = (n) => (n === null || n === undefined ? "" : num(n, { max: 8 }).replace("\u2212", "-"));
  const first = value.op === "bin" ? [value.args[0], value.args[0] + value.args[1]] : value.args || [];
  const [a, setA] = useState(value.op === "=" || value.op === "!=" ? first.map(txt).join("; ") : txt(first[0]));
  const [b, setB] = useState(txt(first[1]));
  const st = item.field?.stats;
  const list = a.split(";").map(parse).filter((n) => n !== null);
  const none = op === "is_null" || op === "not_null", multi = op === "=" || op === "!=";
  const pa = parse(a), pb = parse(b);
  const ok = none || (multi ? list.length && !list.some(Number.isNaN) : op === "between" ? (pa !== null || pb !== null) && !Number.isNaN(pa) && !Number.isNaN(pb) : pa !== null && !Number.isNaN(pa));
  const save = () => onSave({ op, args: none ? [] : multi ? list : op === "between" ? (pa !== null && pb !== null && pa > pb ? [pb, pa] : [pa, pb]) : [pa] });
  const enter = (e) => e.key === "Enter" && ok && save();
  return html`<div class="form" onKeyDown=${enter}><${Select} value=${op} aria-label="Condition" options=${NUM_OPS.map(([value, label]) => ({ value, label }))} onChange=${setOp} />
    ${!none && (op === "between" ? html`<div class="inline"><${Input} autofocus value=${a} onInput=${setA} placeholder=${st?.min !== undefined && st.min !== null ? num(st.min) : "From"} aria-label="From" inputmode="decimal" /><span>to</span><${Input} value=${b} onInput=${setB} placeholder=${st?.max !== undefined && st.max !== null ? num(st.max) : "To"} aria-label="To" inputmode="decimal" /></div>`
      : html`<${Input} autofocus value=${a} onInput=${setA} placeholder=${multi ? "Separate with semicolons" : "Number"} aria-label="Value" inputmode="decimal" />`)}
    ${foot(ok, save)}</div>`;
}

function TextFilter({ item, value, foot, onSave, noValues }) {
  const [op, setOp] = useState(value.op && TEXT_OPS.some((o) => o[0] === value.op) ? value.op : value.op === "is_null" ? "is_empty" : value.op === "not_null" ? "not_empty" : ["long_text"].includes(item.semantic) || (item.field?.stats?.distinct ?? 0) > 2000 && item.ty === "text" && !item.within ? "contains" : "=");
  const [vals, setVals] = useState((value.args || []).filter((x) => x !== null));
  const [text, setText] = useState(["=", "!="].includes(value.op) ? "" : (value.args || []).join("; "));
  const none = op === "is_empty" || op === "not_empty", list = op === "=" || op === "!=";
  const words = text.split(";").map((s) => s.trim()).filter(Boolean);
  const ok = none || (list ? vals.length : words.length);
  const save = () => onSave({ op, args: none ? [] : list ? vals : words });
  return html`<div class="form"><${Select} value=${op} aria-label="Condition" options=${TEXT_OPS.map(([value, label]) => ({ value, label }))} onChange=${setOp} />
    ${list && html`<${ValueList} field=${noValues ? null : item.field?.id} col=${{ ty: item.ty, semantic: item.semantic }} within=${item.within} picked=${vals} onChange=${setVals} />`}
    ${!list && !none && html`<${Input} autofocus value=${text} onInput=${setText} placeholder="Text to find" aria-label="Text to find" onKeyDown=${(e) => e.key === "Enter" && ok && save()} />`}
    ${foot(ok, save)}</div>`;
}


