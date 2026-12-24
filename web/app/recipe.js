// Panel "resep data": menyusun pertanyaan langkah demi langkah tanpa SQL.
import { html, useState, useEffect, useMemo, clone, cls } from "./kit.js";
import { isNum, isTime, num, count } from "./format.js";
import { sources, schema, library, post, get } from "./api.js";
import { Btn, Icon, Drop, Select, SearchList, MenuList, Input, Field, Switch, Loading } from "./ui.js";
import { ColumnPicker, FilterEditor } from "./filters.js";
import { FormulaEditor } from "./formula.js";
import { columnsOf, findCol, refLabel, filterText, aggLabel, groupLabel, groupFor, repair, sourceName, sameRef, grouped, condText, compares, firstCompare, sortedLabel, BUCKETS, EXTRACTS, FN } from "./model.js";
import { shapeIcon } from "./viz.js";

/** Pilih tabel atau pertanyaan tersimpan sebagai sumber data. */
export function SourcePicker({ onPick, db, except }) {
  const list = sources.use(), lib = library.use();
  const [all, setAll] = useState(null);
  useEffect(() => {
    const ready = (list || []).filter((s) => !db || s.id === db);
    Promise.all(ready.map((s) => schema(s.id).catch(() => null))).then((r) => setAll(r.filter(Boolean)));
  }, [list, db]);
  if (!all) return html`<${Loading} />`;
  const many = all.length > 1;
  const groups = [
    ...all.map((s) => ({ title: many || !db ? s.source.name : "Table", items: s.tables.filter((t) => !t.hidden).map((t) => ({ key: "t" + t.id, label: t.label, sub: s.copies.some((c) => c.table === t.id) ? "Copy of a question" : t.schema && t.schema !== "public" ? t.schema : null, find: t.name, icon: "table", hint: t.row_count !== null ? num(t.row_count) : "", value: { db: s.source.id, source: { table: t.id } } })) })),
    { title: "Saved questions", items: (lib || []).filter((x) => x.kind === "card" && !x.trashed_at && x.id !== except && (!db || x.source_id === db)).map((c) => ({ key: "c" + c.id, label: c.name, icon: shapeIcon(c.shape), value: { db: c.source_id, source: { card: c.id } } })) },
  ];
  return html`<${SearchList} groups=${groups} placeholder="Search tables or questions" empty="No matching tables." onPick=${(x) => onPick(x.value)} />`;
}

const Step = ({ icon, title, action, children, hint }) => html`<section class="step"><header><${Icon} n=${icon} size=${15} /><h3>${title}</h3>${action}</header>${children}${hint && html`<p class="step-hint">${hint}</p>`}</section>`;

/** Satu isi langkah: diklik untuk mengubah, silang untuk menghapus. */
function Chip({ label, panel, onDrop, tone, width = 320, icon }) {
  return html`<span class=${cls("chip", tone)}><${Drop} class="chip-b" width=${width} panel=${panel} title=${label}>${icon && html`<${Icon} n=${icon} size=${13} />`}<span>${label}</span><//><button type="button" class="chip-x" aria-label=${`Remove ${label}`} onClick=${onDrop}><${Icon} n="x" size=${12} /></button></span>`;
}
const Add = ({ label, panel, width = 320 }) => html`<${Drop} class="add" width=${width} panel=${panel}><${Icon} n="plus" size=${14} /><span>${label}</span><//>`;

/** Pilih kolom dulu, lalu isi syaratnya di panel yang sama. */
export function NewFilter({ groups, onSave, onFormula, close }) {
  const [item, set] = useState(null);
  const [fx, setFx] = useState(false);
  if (fx) return html`<${FormulaEditor} mode="filter" groups=${groups} probe=${onFormula} onSave=${({ expr }) => { onSave({ expr }); close(); }} />`;
  if (!item) return html`<${ColumnPicker} groups=${groups} onPick=${set} foot=${onFormula && html`<div class="slist-foot"><button type="button" class="menu-item" onClick=${() => setFx(true)}><${Icon} n="formula" /><span>Write a condition with a formula</span></button></div>`} />`;
  return html`<div class="pop-head"><button type="button" class="link" onClick=${() => set(null)}><${Icon} n="chevLeft" size=${14} />Other columns</button><b>${item.label}</b></div><${FilterEditor} item=${item} onSave=${(f) => { onSave({ col: item.ref, ...f }); close(); }} />`;
}

const AGG_LIST = [
  ["count", "Number of rows", "number"], ["sum", "Sum of\u2026", "sigma"], ["avg", "Average of\u2026", "trend"], ["median", "Median of\u2026", "trend"], ["min", "Minimum of\u2026", "arrowDown"], ["max", "Maximum of\u2026", "arrowUp"], ["distinct", "Distinct values of\u2026", "layers"], ["stddev", "Standard deviation of\u2026", "area"],
];
const numeric = (i) => isNum(i.ty) && !["pk", "fk"].includes(i.semantic), anyNum = (i) => isNum(i.ty), sortable = (i) => isNum(i.ty) || isTime(i.ty) || i.ty === "text";
const needs = { sum: numeric, avg: numeric, median: numeric, stddev: numeric, min: sortable, max: sortable, cum_sum: numeric, distinct: undefined };

function AggPicker({ groups, engine, hasGroup, probe, onSave, close, value }) {
  const [fn, setFn] = useState(value?.fn === "expr" ? "expr" : null);
  const done = (a) => { onSave(a); close(); };
  if (fn === "expr") return html`<${FormulaEditor} mode="agg" groups=${groups} value=${value?.expr} name=${value?.name || ""} probe=${probe} onSave=${({ expr, name }) => done({ fn: "expr", expr, name })} />`;
  if (fn) return html`<div class="pop-head"><button type="button" class="link" onClick=${() => setFn(null)}><${Icon} n="chevLeft" size=${14} />Other calculations</button><b>${FN[fn]}</b></div><${ColumnPicker} groups=${groups} only=${needs[fn] || undefined} onPick=${(i) => done({ fn, col: i.ref })} />`;
  const items = [
    ...AGG_LIST.filter(([k]) => k !== "median" || engine !== "mysql").map(([k, label, icon]) => ({ label, icon, on: () => (k === "count" ? done({ fn: "count" }) : setFn(k)) })),
    ...(hasGroup ? ["-", { label: "Running total of\u2026", icon: "area", on: () => setFn("cum_sum") }, { label: "Running row count", icon: "area", on: () => done({ fn: "cum_count" }) }] : []),
    "-", { label: "Write your own formula", icon: "formula", on: () => setFn("expr") },
  ];
  return html`<${MenuList} items=${items} onClose=${() => {}} />`;
}

function AggEdit({ a, groups, engine, hasGroup, probe, onSave, close }) {
  const [name, setName] = useState(a.name || "");
  const [swap, setSwap] = useState(a.fn === "expr");
  if (swap) return html`<${AggPicker} value=${a} groups=${groups} engine=${engine} hasGroup=${hasGroup} probe=${probe} onSave=${onSave} close=${close} />`;
  const save = () => { const n = { ...a }; if (name.trim()) n.name = name.trim(); else delete n.name; onSave(n); close(); };
  return html`<div class="form"><${Field} label="Name in the result"><${Input} autofocus value=${name} placeholder=${aggLabel({ ...a, name: null }, groups)} onInput=${setName} onKeyDown=${(e) => e.key === "Enter" && save()} /><//>
    <div class="pop-foot"><${Btn} kind="bare" icon="refresh" onClick=${() => setSwap(true)}>Change calculation<//><span class="grow"></span><${Btn} kind="main" onClick=${save}>Save<//></div></div>`;
}

function GroupEdit({ g, item, onSave, close }) {
  const set = (patch) => { const n = { col: g.col, ...patch }; onSave(n); close(); };
  const [w, setW] = useState(g.bin?.width ?? "");
  if (item && isTime(item.ty)) {
    const whole = item.ty === "date";
    const row = ([k, l]) => ({ label: l, checked: g.bucket === k, on: () => set({ bucket: k }) });
    return html`<${MenuList} onClose=${close} items=${[{ title: "By time unit" }, ...BUCKETS.filter(([k]) => !whole || !["minute", "hour"].includes(k)).map(row), { title: "Recurring pattern" }, ...EXTRACTS.filter(([k]) => !whole || k !== "hour_of_day").map(row), "-", { label: "Every value as is", checked: !g.bucket, on: () => set({}) }]} />`;
  }
  if (item && isNum(item.ty)) return html`<${MenuList} onClose=${close} items=${[{ title: "Split into ranges" }, ...[8, 20, 50, 100].map((n) => ({ label: `About ${n} ranges`, checked: g.bin?.count === n, on: () => set({ bin: { count: n } }) })), { label: "Every value as is", checked: !g.bin, on: () => set({}) }]} />
    <div class="form inline"><${Input} type="number" min="0" value=${w} onInput=${setW} placeholder="Range width" aria-label="Range width" onKeyDown=${(e) => e.key === "Enter" && Number(w) > 0 && set({ bin: { width: Number(w) } })} /><${Btn} disabled=${!(Number(w) > 0)} onClick=${() => set({ bin: { width: Number(w) } })}>Use<//></div>`;
  return html`<p class="muted pad">Each value of ${item?.label || "this column"} is its own group.</p>`;
}

/** Nama yang terlalu umum untuk dianggap berisi hal yang sama. */
const VAGUE = new Set(["id", "no", "number", "nomor", "name", "nama", "title", "judul", "status", "type", "tipe", "jenis", "note", "notes", "catatan", "description", "deskripsi", "keterangan"]);
/** Angka hanya dicocokkan kalau berupa kode atau waktu. Jumlah dan harga yang namanya sama bukan penghubung. */
const CODE = /(^|[^\p{L}])(id|code|kode|no|number|nomor|year|tahun|month|bulan|week|minggu|quarter|day)$|^kode |^nomor |^no /iu;
const APART = ["created_at", "updated_at", "long_text", "url", "image", "score", "quantity", "latitude", "longitude"];

/** Kolom yang bernama dan berjenis sama di kedua sisi. */
function sameNames(q, S, source) {
  const key = (i) => i.label.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
  const fits = (i) => !VAGUE.has(key(i)) && !APART.includes(i.semantic) && (["text", "date", "datetime"].includes(i.ty) || (i.ty === "int" && CODE.test(i.label.trim())));
  const right = (columnsOf({ db: q.db, source }, S)[0]?.items || []).filter(fits);
  const left = columnsOf(q, S).filter((g) => !g.linked && g.title !== "Formula column").flatMap((g) => g.items).filter(fits);
  const pairs = right.flatMap((r) => { const l = left.find((x) => key(x) === key(r) && x.ty === r.ty); return l ? [{ on: { left: l.ref, right: r.ref }, exact: r.ty === "datetime" }] : []; });
  // Tanggal beserta jamnya jarang persis sama, jadi baru dipakai kalau tidak ada pasangan lain.
  const best = pairs.filter((p) => !p.exact);
  return (best.length ? best : pairs).map((p) => p.on);
}

/** Tebak pasangan kolom penghubung: dari relasi yang dikenal, atau dari nama kolomnya. `named` menandai yang kedua. */
function guessOn(q, S, source) {
  const t = S.byId.get(source.table), base = q.source.table && S.byId.get(q.source.table);
  const from = !t ? [] : [base && { t: base }, ...(q.joins || []).map((j) => j.source.table && { t: S.byId.get(j.source.table), join: j.alias })].filter((x) => x?.t);
  for (const { t: b, join } of from) {
    const j = join ? { join } : {};
    for (const f of b.fields) if (f.fk_field && t.fields.some((x) => x.id === f.fk_field)) return { on: [{ left: { field: f.id, ...j }, right: { field: f.fk_field } }] };
    for (const f of t.fields) if (f.fk_field && b.fields.some((x) => x.id === f.fk_field)) return { on: [{ left: { field: f.fk_field, ...j }, right: { field: f.id } }] };
  }
  const same = sameNames(q, S, source);
  return same.length ? { on: same, named: true } : { on: [{}] };
}

function JoinEditor({ q, S, types, value, index, onSave, onDrop, close, engine }) {
  const [j, set] = useState(value ? clone(value) : null), [auto, setAuto] = useState(false);
  if (!j) return html`<div class="pop-head"><b>Join with</b></div><${SourcePicker} db=${q.db} onPick=${async ({ source }) => {
    if (source.card && !S.cards.has(source.card)) S.cards.set(source.card, await get(`/api/cards/${source.card}`));
    const base = sourceName(source, S), used = [sourceName(q.source, S), ...(q.joins || []).map((x) => x.alias)].map((s) => s.toLowerCase());
    let alias = base, n = 2;
    while (used.includes(alias.toLowerCase())) alias = `${base} ${n++}`;
    const { on, named } = guessOn(q, S, source);
    set({ alias, source, kind: "left", on, show: true });
    setAuto(!!named);
  }} />`;
  const before = { ...q, joins: (q.joins || []).slice(0, value ? index : undefined) };
  const L = columnsOf(before, S, types).filter((g) => !g.linked && g.title !== "Formula column"), R = columnsOf({ db: q.db, source: j.source }, S).slice(0, 1);
  const pickCol = (groups, ref, on, side) => html`<${Drop} class="btn soft small grow" width=${280} panel=${(shut) => html`<${ColumnPicker} groups=${groups} onPick=${(i) => { on(i.ref); shut(); }} />`}><span>${ref ? refLabel(ref, groups).split(" → ").pop() : side}</span><//>`;
  const ok = j.on.length && j.on.every((c) => c.left && c.right);
  const upd = (i, k, v) => set({ ...j, on: j.on.map((c, n) => (n === i ? { ...c, [k]: v } : c)) });
  const bare = (r) => { const { join, ...x } = r; return x; };
  return html`<div class="form"><b>${j.alias}</b>
    <${Field} label="Rows to keep"><${Select} value=${j.kind} onChange=${(kind) => set({ ...j, kind })} options=${[{ value: "left", label: `All from ${sourceName(q.source, S)}, plus matches from ${j.alias}` }, { value: "inner", label: "Only rows found in both tables" }, { value: "right", label: `All from ${j.alias}` }, ...(engine === "mysql" ? [] : [{ value: "full", label: "All from both tables" }])]} /><//>
    <div class="field"><span class="field-label">Matched on</span>${j.on.map((c, i) => html`<div class="inline" key=${i}>${pickCol(L, c.left, (r) => upd(i, "left", r), "Left column")}<span>=</span>${pickCol(R, c.right && bare(c.right), (r) => upd(i, "right", r), "Right column")}${j.on.length > 1 && html`<${Btn} kind="bare" small icon="x" aria-label="Delete condition" onClick=${() => set({ ...j, on: j.on.filter((_, n) => n !== i) })} />`}</div>`)}
      <button type="button" class="link" onClick=${() => set({ ...j, on: [...j.on, {}] })}><${Icon} n="plus" size=${13} />More conditions</button>${auto && html`<span class="field-hint">Matched by name. Check before you save.</span>`}</div>
    <${Switch} on=${j.show !== false} onChange=${(show) => set({ ...j, show })} label="Show its columns in the table" />
    <div class="pop-foot">${onDrop && html`<${Btn} kind="bare" icon="trash" onClick=${() => { onDrop(); close(); }}>Remove<//>`}<span class="grow"></span><${Btn} kind="main" disabled=${!ok} onClick=${() => { onSave(j); close(); }}>Save<//></div></div>`;
}

function ColumnSet({ q, groups, onSave, close }) {
  const own = groups.filter((g) => !g.linked), all = own.flatMap((g) => g.items);
  const extra = (q.columns || []).filter((r) => r.via).map((r) => findCol(groups, r)).filter(Boolean);
  const [pick, set] = useState(q.columns || all.map((i) => i.ref));
  const [more, setMore] = useState(false);
  const has = (r) => pick.some((p) => sameRef(p, r));
  const flip = (r) => set(has(r) ? pick.filter((p) => !sameRef(p, r)) : [...pick, r]);
  const save = () => { const full = pick.length === all.length && all.every((i) => has(i.ref)); onSave(full ? undefined : pick); close(); };
  if (more) return html`<div class="pop-head"><button type="button" class="link" onClick=${() => setMore(false)}><${Icon} n="chevLeft" size=${14} />Back</button><b>Columns from related tables</b></div><${ColumnPicker} groups=${groups.filter((g) => g.linked)} onPick=${(i) => { if (!has(i.ref)) set([...pick, i.ref]); setMore(false); }} />`;
  const row = (i, title) => html`<label class="check" key=${JSON.stringify(i.ref)}><input type="checkbox" checked=${has(i.ref)} onChange=${() => flip(i.ref)} /><span>${title ? `${title} → ` : ""}${i.label}</span></label>`;
  const rest = pick.filter((r) => r.via && !extra.some((e) => sameRef(e.ref, r))).map((r) => findCol(groups, r)).filter(Boolean);
  return html`<div class="colpick"><div class="pop-head"><button type="button" class="link" onClick=${() => set(all.map((i) => i.ref))}>Select all</button><button type="button" class="link" onClick=${() => set([])}>Clear</button></div>
    <div class="slist-in values">${own.map((g) => html`${own.length > 1 && html`<div class="menu-title">${g.title}</div>`}${g.items.map((i) => row(i))}`)}${[...extra, ...rest].map((i) => row(i, i.group.title))}</div>
    ${groups.some((g) => g.linked) && html`<div class="slist-foot"><button type="button" class="menu-item" onClick=${() => setMore(true)}><${Icon} n="plus" /><span>Add columns from related tables</span></button></div>`}
    <div class="pop-foot"><span class="grow"></span><${Btn} kind="main" disabled=${!pick.length} onClick=${save}>Apply<//></div></div>`;
}

/** Jenis hasil kolom rumus, ditanyakan ke mesin karena bergantung pada isinya. */
export function useTypes(q) {
  const [types, set] = useState({});
  const key = q?.custom?.length ? JSON.stringify([q.source, q.joins, q.custom]) : "";
  useEffect(() => {
    if (!key) return set({});
    const stop = new AbortController();
    post("/api/check", { ask: { query: { db: q.db, source: q.source, joins: q.joins, custom: q.custom, columns: q.custom.map((c) => ({ custom: c.name })) } } }, stop.signal)
      .then((r) => set(Object.fromEntries(q.custom.map((c, i) => [c.name, r.cols[i]?.ty]))), () => {});
    return () => stop.abort();
  }, [key]);
  return types;
}

export function Recipe({ q, S, types, setQ, cardId }) {
  const [more, setMore] = useState({});
  const groups = useMemo(() => columnsOf(q, S, types), [q, S, types]);
  const agg = grouped(q), engine = S.source.engine;
  const put = (k, v) => setQ(repair({ ...clone(q), [k]: v }, S));
  const list = (k) => q[k] || [];
  const edit = (k, i, v) => put(k, list(k).map((x, n) => (n === i ? v : x)));
  const drop = (k, i) => {
    const n = clone(q);
    n[k].splice(i, 1);
    // Nomor hitungan dan kelompok bergeser, jadi rujukannya ikut disesuaikan.
    const slide = (list, key) => (list || []).filter((s) => s[key] !== i).map((s) => (s[key] > i ? { ...s, [key]: s[key] - 1 } : s));
    if (k === "aggs") { n.having = slide(n.having, "agg"); n.sort = slide(n.sort, "agg"); }
    if (k === "groups") n.sort = slide(n.sort, "group");
    if (k === "custom") {
      const name = q.custom[i].name;
      const uses = (r) => r?.custom === name;
      n.filters = (n.filters || []).filter((f) => !uses(f.col)); n.aggs = (n.aggs || []).filter((a) => !uses(a.col)); n.groups = (n.groups || []).filter((g) => !uses(g.col));
      if (n.columns) n.columns = n.columns.filter((c) => !uses(c));
    }
    setQ(repair(n, S));
  };
  const bare = { db: q.db, source: q.source, joins: q.joins, custom: q.custom };
  const probe = {
    row: (except) => (expr, name) => ({ ...bare, custom: [...list("custom").filter((c) => c.name !== except), { name, expr }], columns: [{ custom: name }] }),
    agg: (expr, name) => ({ ...bare, aggs: [{ fn: "expr", expr, name }], groups: q.groups }),
    filter: (expr) => ({ ...bare, filters: [{ expr }] }),
  };
  const rowCols = groups.filter((g) => !g.linked).reduce((a, g) => a + g.items.length, 0);
  const sortLabel = (s) => (s.agg !== undefined ? sortedLabel(s, q, groups) : s.group !== undefined ? groupLabel(q.groups[s.group], groups) : refLabel(s.col, groups));
  const sortItems = agg ? [...list("aggs").map((a, i) => ({ key: { agg: i }, label: aggLabel(a, groups) })), ...(q.compare ? list("aggs").flatMap((a, i) => ["change", "before"].map((part) => ({ key: { agg: i, part }, label: sortedLabel({ agg: i, part }, q, groups) }))) : []), ...list("groups").map((g, i) => ({ key: { group: i }, label: groupLabel(g, groups) }))] : null;
  const addSort = (k, item) => put("sort", [...list("sort"), { ...k, desc: k.agg !== undefined || (item && (isNum(item.ty) || isTime(item.ty))) || false }]);
  const show = (k) => list(k).length || more[k];
  const ways = compares(q, groups), way = q.compare && (ways.find(([k]) => k === q.compare) || ways[0]);
  const metricItem = (h) => ({ label: aggLabel(q.aggs[h.agg], groups), ty: "float", ref: {} });

  return html`<div class="recipe">
    <${Step} icon="table" title="Data" action=${null}>
      <div class="chips"><${Drop} class="source" width=${340} panel=${(close) => html`<${SourcePicker} except=${cardId} onPick=${(v) => { close(); setQ({ db: v.db, source: v.source }, true); }} />`}><span>${sourceName(q.source, S)}</span><${Icon} n="chevDown" size=${14} /><//>
        ${!agg && html`<${Drop} class="btn bare small" width=${300} panel=${(close) => html`<${ColumnSet} q=${q} groups=${groups} onSave=${(c) => put("columns", c)} close=${close} />`}><${Icon} n="columns" size=${14} /><span>${q.columns ? count(q.columns.length, "column") : `All ${count(rowCols, "column")}`}</span><//>`}</div>
    <//>
    ${show("joins") ? html`<${Step} icon="join" title="Join"><div class="chips">${list("joins").map((j, i) => html`<${Chip} key=${j.alias} tone="join" width=${360} label=${`${j.alias}, on ${j.on.map((c) => refLabel(c.left, groups).split(" → ").pop()).join(" and ")}`} onDrop=${() => drop("joins", i)} panel=${(close) => html`<${JoinEditor} q=${q} S=${S} types=${types} value=${j} index=${i} engine=${engine} onSave=${(v) => edit("joins", i, v)} onDrop=${() => drop("joins", i)} close=${close} />`} />`)}
      <${Add} label="Other table" width=${360} panel=${(close) => html`<${JoinEditor} q=${q} S=${S} types=${types} engine=${engine} onSave=${(v) => put("joins", [...list("joins"), v])} close=${close} />`} /></div><//>` : null}
    ${show("custom") ? html`<${Step} icon="formula" title="Formula column"><div class="chips">${list("custom").map((c, i) => html`<${Chip} key=${c.name} tone="custom" width=${420} label=${c.name} onDrop=${() => drop("custom", i)} panel=${(close) => html`<${FormulaEditor} groups=${groups.filter((g) => g.title !== "Formula column" || list("custom").length > 1)} value=${c.expr} name=${c.name} probe=${probe.row(c.name)} taken=${list("custom").map((x) => x.name)} onSave=${(v) => {
        const n = clone(q);
        n.custom[i] = v;
        // Ganti nama kolom rumus ikut mengubah semua yang memakainya.
        const ren = (r) => { if (r?.custom === c.name) r.custom = v.name; };
        for (const f of n.filters || []) ren(f.col); for (const a of n.aggs || []) ren(a.col); for (const g of n.groups || []) ren(g.col); for (const s of n.sort || []) ren(s.col); (n.columns || []).forEach(ren);
        setQ(repair(n, S)); close();
      }} onDrop=${() => { drop("custom", i); close(); }} />`} />`)}
      <${Add} label="Formula column" width=${420} panel=${(close) => html`<${FormulaEditor} groups=${groups} probe=${probe.row()} taken=${list("custom").map((x) => x.name)} onSave=${(v) => { const n = clone(q); n.custom = [...list("custom"), v]; if (n.columns) n.columns.push({ custom: v.name }); setQ(repair(n, S)); close(); }} />`} /></div><//>` : null}
    <${Step} icon="filter" title="Filter"><div class="chips">${list("filters").map((f, i) => { const item = f.col && findCol(groups, f.col); return html`<${Chip} key=${i + JSON.stringify(f)} tone="filter" label=${filterText(f, groups)} onDrop=${() => drop("filters", i)} panel=${(close) => (f.expr ? html`<${FormulaEditor} mode="filter" groups=${groups} value=${f.expr} probe=${probe.filter} onSave=${({ expr }) => { edit("filters", i, { expr }); close(); }} />` : html`<div class="pop-head"><b>${refLabel(f.col, groups)}</b></div><${FilterEditor} item=${item || { ty: "text", ref: f.col }} value=${f} onSave=${(v) => { edit("filters", i, { col: f.col, ...v }); close(); }} onDrop=${() => { drop("filters", i); close(); }} />`)} />`; })}
      <${Add} label="Filter" panel=${(close) => html`<${NewFilter} groups=${groups} onFormula=${probe.filter} close=${close} onSave=${(f) => put("filters", [...list("filters"), f])} />`} /></div><//>
    <${Step} icon="sigma" title="Summarize"><div class="chips">${list("aggs").map((a, i) => html`<${Chip} key=${i + JSON.stringify(a)} tone="agg" width=${a.fn === "expr" ? 420 : 320} label=${aggLabel(a, groups)} onDrop=${() => drop("aggs", i)} panel=${(close) => html`<${AggEdit} a=${a} groups=${groups} engine=${engine} hasGroup=${list("groups").length > 0} probe=${probe.agg} onSave=${(v) => edit("aggs", i, v)} close=${close} />`} />`)}
      <${Add} label="Calculation" width=${330} panel=${(close) => html`<${AggPicker} groups=${groups} engine=${engine} hasGroup=${list("groups").length > 0} probe=${probe.agg} close=${close} onSave=${(a) => put("aggs", [...list("aggs"), a])} />`} /></div><//>
    <${Step} icon="group" title="Group"><div class="chips">${list("groups").map((g, i) => html`<${Chip} key=${i + JSON.stringify(g)} tone="group" width=${260} label=${groupLabel(g, groups)} onDrop=${() => drop("groups", i)} panel=${(close) => html`<${GroupEdit} g=${g} item=${findCol(groups, g.col)} onSave=${(v) => edit("groups", i, v)} close=${close} />`} />`)}
      <${Add} label="Group" panel=${(close) => html`<${ColumnPicker} groups=${groups} onPick=${(item) => { const n = clone(q); n.groups = [...list("groups"), groupFor(item)]; if (!list("aggs").length) n.aggs = [{ fn: "count" }]; setQ(repair(n, S)); close(); }} />`} /></div><//>
    ${way && html`<${Step} icon="compare" title="Compare" hint=${way[2]}><div class="chips"><${Chip} tone="compare" width=${240} label=${way[1]} onDrop=${() => put("compare", undefined)} panel=${(close) => html`<${MenuList} onClose=${close} items=${ways.map(([k, label]) => ({ label, checked: k === way[0], on: () => put("compare", k) }))} />`} /></div><//>`}
    ${agg && show("having") ? html`<${Step} icon="filter" title="Filter calculated results"><div class="chips">${list("having").map((h, i) => html`<${Chip} key=${i + JSON.stringify(h)} tone="agg" label=${`${aggLabel(q.aggs[h.agg], groups)}: ${condText(h.op, h.args, { ty: "float" })}`} onDrop=${() => drop("having", i)} panel=${(close) => html`<${FilterEditor} item=${metricItem(h)} value=${h} onSave=${(v) => { edit("having", i, { agg: h.agg, ...v }); close(); }} />`} />`)}
      <${Add} label="Result condition" panel=${(close) => html`<${NewHaving} q=${q} groups=${groups} onSave=${(h) => { put("having", [...list("having"), h]); close(); }} />`} /></div><//>` : null}
    ${show("sort") ? html`<${Step} icon="sort" title="Sort"><div class="chips">${list("sort").map((s, i) => html`<span class="chip sort" key=${i + sortLabel(s)}><button type="button" class="chip-b" title="Click to reverse the order" onClick=${() => edit("sort", i, { ...s, desc: !s.desc })}><${Icon} n=${s.desc ? "arrowDown" : "arrowUp"} size=${13} /><span>${sortLabel(s)}</span></button><button type="button" class="chip-x" aria-label="Remove sort" onClick=${() => drop("sort", i)}><${Icon} n="x" size=${12} /></button></span>`)}
      <${Add} label="Sort" panel=${(close) => (agg ? html`<${MenuList} onClose=${close} items=${sortItems.map((x) => ({ label: x.label, on: () => addSort(x.key) }))} />` : html`<${ColumnPicker} groups=${groups} onPick=${(i) => { addSort({ col: i.ref }, i); close(); }} />`)} /></div><//>` : null}
    ${q.limit || more.limit ? html`<${Step} icon="limit" title="Limit"><div class="inline"><${Input} type="number" min="1" value=${q.limit || ""} placeholder="Number of rows" aria-label="Number of rows" onInput=${(v) => { const n = Math.floor(Number(v)); setQ({ ...clone(q), limit: n > 0 ? n : undefined }); }} /><span class="muted">first rows</span><${Btn} kind="bare" small icon="x" aria-label="Remove limit" onClick=${() => { setMore({ ...more, limit: false }); setQ({ ...clone(q), limit: undefined }); }} /></div><//>` : null}
    <div class="more">
      ${!show("joins") && html`<${Btn} small kind="bare" icon="join" onClick=${() => setMore({ ...more, joins: true })}>Join tables<//>`}
      ${!show("custom") && html`<${Btn} small kind="bare" icon="formula" onClick=${() => setMore({ ...more, custom: true })}>Formula column<//>`}
      ${list("aggs").length > 0 && !q.compare && html`<${Btn} small kind="bare" icon="compare" onClick=${() => put("compare", firstCompare(q, groups))}>Compare<//>`}
      ${agg && list("aggs").length > 0 && !show("having") && html`<${Btn} small kind="bare" icon="filter" onClick=${() => setMore({ ...more, having: true })}>Filter results<//>`}
      ${!show("sort") && html`<${Btn} small kind="bare" icon="sort" onClick=${() => setMore({ ...more, sort: true })}>Sort<//>`}
      ${!q.limit && !more.limit && html`<${Btn} small kind="bare" icon="limit" onClick=${() => setMore({ ...more, limit: true })}>Limit<//>`}
    </div>
  </div>`;
}

function NewHaving({ q, groups, onSave }) {
  const [i, set] = useState(q.aggs.length === 1 ? 0 : null);
  if (i === null) return html`<${MenuList} onClose=${() => {}} items=${q.aggs.map((a, n) => ({ label: aggLabel(a, groups), disabled: a.fn.startsWith("cum_"), on: () => set(n) }))} />`;
  return html`<div class="pop-head"><b>${aggLabel(q.aggs[i], groups)}</b></div><${FilterEditor} item=${{ label: aggLabel(q.aggs[i], groups), ty: "float", ref: {} }} onSave=${(v) => onSave({ agg: i, ...v })} />`;
}

