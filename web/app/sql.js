// Mode SQL: editor, daftar tabel, dan pengaturan variabel.
import { html, useState, useEffect, useRef, useMemo, useLatest } from "./kit.js";
import { post, sources } from "./api.js";
import { Btn, Icon, Select, Input, Field, Drop } from "./ui.js";
import { typeIcon, columnsOf } from "./model.js";
import { ColumnPicker } from "./filters.js";
import { num } from "./format.js";

let lib;
const load = () => (lib ||= import("/vendor/editor.js"));

export function Editor({ value, dialect, schema, onChange, onRun, handle, readOnly, hint }) {
  const box = useRef(null), ed = useRef(null);
  // Isi yang sudah dikirim ke halaman tapi belum balik lagi lewat `value`. Tanpa ini, ketikan cepat
  // ditimpa isi yang sudah usang lalu keduanya saling mengejar tanpa henti.
  const sent = useRef(new Set());
  const change = useLatest((s) => { sent.current.add(s); onChange?.(s); }), run = useLatest(() => onRun?.());
  useEffect(() => {
    let live = true;
    load().then((m) => {
      if (!live) return;
      ed.current = m.sqlEditor(box.current, { doc: value, dialect, schema, readOnly, onChange: change, onRun: run, hint });
      if (handle) handle.current = ed.current;
      if (!readOnly && !value) ed.current.focus();
    });
    return () => { live = false; ed.current?.destroy(); ed.current = null; };
  }, []);
  useEffect(() => {
    if (!sent.current.has(value)) { sent.current.clear(); ed.current?.set(value); return; }
    for (const s of sent.current) { sent.current.delete(s); if (s === value) break; }
  }, [value]);
  useEffect(() => { ed.current?.lang(dialect, schema); }, [dialect, schema]);
  return html`<div class="editor" ref=${box}></div>`;
}

// Kata yang tidak boleh dipakai sebagai nama di Oracle kecuali di dalam tanda kutip.
const TAKEN = new Set("access add all alter and any as asc audit between by char check cluster column comment compress connect create current date decimal default delete desc distinct drop else exclusive exists file float for from grant group having identified immediate in increment index initial insert integer intersect into is level like lock long maxextents minus mlslabel mode modify noaudit nocompress not nowait null number of offline on online option or order pctfree prior public raw rename resource revoke row rowid rownum rows select session set share size smallint start successful synonym sysdate table then to trigger uid union unique update user validate values varchar varchar2 view whenever where with".split(" "));
// Oracle membaca nama tanpa tanda kutip sebagai huruf besar, jadi `ORDERS` bisa ditulis `orders`.
const plain = (engine, n) => (engine === "oracle" ? /^[A-Z][A-Z0-9_$#]*$/.test(n) && !TAKEN.has(n.toLowerCase()) : /^[a-z_][a-z0-9_]*$/.test(n) || (engine !== "postgres" && /^\w+$/.test(n)));
const quote = (engine, n) => (plain(engine, n) ? (engine === "oracle" ? n.toLowerCase() : n) : engine === "mysql" ? "`" + n.replace(/`/g, "``") + "`" : '"' + n.replace(/"/g, '""') + '"');
export const dialectSchema = (S) => {
  const out = {}, e = S?.source.engine, key = (n) => (e === "oracle" && plain(e, n) ? n.toLowerCase() : n);
  for (const t of S?.tables || []) (t.schema && t.schema !== "public" ? (out[key(t.schema)] ||= {}) : out)[key(t.name)] = t.fields.map((f) => ({ label: key(f.name), detail: f.db_type.toLowerCase(), type: "property", apply: quote(e, f.name) }));
  return out;
};

/** Daftar tabel dan kolom yang bisa diklik untuk disisipkan. */
export function SchemaTree({ S, insert }) {
  const [q, setQ] = useState("");
  const [open, setOpen] = useState(null);
  const e = S.source.engine, w = q.trim().toLowerCase();
  const list = S.tables.filter((t) => !w || t.name.toLowerCase().includes(w) || t.label.toLowerCase().includes(w) || t.fields.some((f) => f.name.toLowerCase().includes(w)));
  return html`<div class="tree"><div class="slist-q"><${Icon} n="search" /><input value=${q} placeholder="Search tables or columns" aria-label="Search tables or columns" onInput=${(x) => setQ(x.target.value)} /></div>
    <ul>${list.slice(0, 300).map((t) => { const on = open === t.id || (w && !t.name.toLowerCase().includes(w) && list.length < 20); const full = (t.schema && t.schema !== "public" ? quote(e, t.schema) + "." : "") + quote(e, t.name); return html`<li key=${t.id}><div class="tree-t"><button type="button" class="menu-item" aria-expanded=${!!on} onClick=${() => setOpen(on ? null : t.id)}><${Icon} n=${on ? "chevDown" : "chevRight"} size=${13} /><span class="grow mono">${t.name}</span><span class="hint">${t.row_count !== null ? num(t.row_count) : ""}</span></button><button type="button" class="chip-x" title="Insert table name" aria-label=${`Insert ${t.name}`} onClick=${() => insert(full)}><${Icon} n="plus" size=${13} /></button></div>
      ${on && html`<ul>${t.fields.map((f) => html`<li key=${f.id}><button type="button" class="menu-item" title="Click to insert" onClick=${() => insert(quote(e, f.name))}><${Icon} n=${typeIcon(f)} size=${13} /><span class="grow mono">${f.name}</span><span class="hint">${f.db_type.toLowerCase()}</span></button></li>`)}</ul>`}</li>`; })}</ul></div>`;
}

const KINDS = [["text", "Text"], ["number", "Number"], ["date", "Date"], ["field", "Column filter"]];

/** Pengaturan tiap variabel {{nama}} yang muncul di SQL. */
export function VarPanel({ n, S, onChange }) {
  const names = Object.keys(n.vars || {});
  const groups = useMemo(() => S.tables.map((t) => columnsOf({ source: { table: t.id } }, S)[0]).filter(Boolean), [S]);
  if (!names.length) return html`<div class="tree-help"><p>Write <code>{{name}}</code> in the SQL to create an input you can change.</p><p>The part inside <code>[[ ... ]]</code> is only used when its input is filled in. Example:</p><pre>SELECT * FROM orders
WHERE 1 = 1
[[AND channel = {{channel}}]]</pre></div>`;
  return html`<div class="vars">${names.map((k) => {
    const v = n.vars[k], up = (p) => onChange({ ...n.vars, [k]: { ...v, ...p } });
    const hit = v.field && S.fields.get(v.field);
    return html`<section key=${k}><h4 class="mono">${`{{${k}}}`}</h4>
      <div class="two"><${Field} label="Type"><${Select} value=${v.type || "text"} options=${KINDS.map(([value, label]) => ({ value, label }))} onChange=${(type) => up({ type, default: undefined })} /><//><${Field} label="Label"><${Input} value=${v.label} placeholder=${k} onInput=${(label) => up({ label })} /><//></div>
      ${v.type === "field" ? html`<div class="field"><span class="field-label">Column</span><${Drop} class="btn soft" width=${320} panel=${(close) => html`<${ColumnPicker} groups=${groups} onPick=${(i) => { up({ field: i.ref.field }); close(); }} />`}><span>${hit ? `${hit.t.label} → ${hit.f.label}` : "Pick a column"}</span><${Icon} n="chevDown" size=${13} /><//></div>
          <${Field} label="Table alias" hint=${`Fill this in if the table has an alias, such as "t". Write {{${k}}} on its own, without a column name or equals sign.`}><${Input} value=${v.alias} onInput=${(alias) => up({ alias: alias || undefined })} /><//>`
        : html`<${Field} label="Default value"><${Input} type=${v.type === "number" ? "number" : v.type === "date" ? "date" : "text"} value=${v.default} onInput=${(d) => up({ default: d === "" ? undefined : v.type === "number" ? Number(d) : d })} /><//>`}
    </section>`;
  })}</div>`;
}

/** Bagian atas halaman SQL: pilihan database, editor, dan tombol jalankan. */
export function SqlPane({ n, S, setN, onRun, onStop, busy, handle }) {
  const list = sources.use() || [];
  const find = useLatest(async (sql) => {
    const { vars } = await post("/api/check", { ask: { native: { db: n.db, sql } } });
    const old = n.vars || {};
    if (vars.length === Object.keys(old).length && vars.every((v) => old[v])) return;
    setN((c) => ({ ...c, vars: Object.fromEntries(vars.map((v) => [v, c.vars?.[v] || { type: "text" }])) }));
  });
  useEffect(() => { const t = setTimeout(() => find(n.sql).catch(() => {}), 300); return () => clearTimeout(t); }, [n.sql]);
  const dict = useMemo(() => dialectSchema(S), [S]);
  return html`<div class="sqlpane">
    <div class="sqlbar"><${Select} value=${n.db} aria-label="Database" options=${list.map((s) => ({ value: s.id, label: s.name }))} onChange=${(db) => setN((c) => ({ ...c, db }))} /><span class="grow"></span>
      ${busy ? html`<${Btn} icon="x" onClick=${onStop}>Stop<//>` : html`<${Btn} kind="main" icon="play" onClick=${onRun} title="Ctrl+Enter">Run<//>`}</div>
    <${Editor} value=${n.sql} dialect=${S.source.engine === "duckdb" ? "postgres" : S.source.engine} schema=${dict} handle=${handle} onRun=${onRun} hint="SELECT ..." onChange=${(sql) => setN((c) => ({ ...c, sql }))} />
  </div>`;
}

