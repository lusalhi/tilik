// Mode SQL: editor, daftar tabel, dan pengaturan variabel.
import { html, useState, useEffect, useRef, useMemo, useLatest } from "./kit.js";
import { post, sources, library } from "./api.js";
import { Btn, Icon, Select, Input, Field, Drop } from "./ui.js";
import { typeIcon, columnsOf } from "./model.js";
import { ColumnPicker } from "./filters.js";
import { num, ago } from "./format.js";
import { files } from "./copies.js";

let lib;
const load = () => (lib ||= import("/vendor/editor.js"));

export function Editor({ value, dialect, schema, onChange, onRun, handle, readOnly, hint, saved }) {
  const box = useRef(null), ed = useRef(null);
  // Isi yang sudah dikirim ke halaman tapi belum balik lagi lewat `value`. Tanpa ini, ketikan cepat
  // ditimpa isi yang sudah usang lalu keduanya saling mengejar tanpa henti.
  const sent = useRef(new Set());
  const change = useLatest((s) => { sent.current.add(s); onChange?.(s); }), run = useLatest(() => onRun?.()), list = useLatest(() => saved || []);
  useEffect(() => {
    let live = true;
    load().then((m) => {
      if (!live) return;
      ed.current = m.sqlEditor(box.current, { doc: value, dialect, schema, readOnly, onChange: change, onRun: run, hint, saved: saved && list });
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

// Pertanyaan tersimpan di dalam SQL: `{{#12-omzet-per-cabang}}`. Hanya nomornya yang dibaca, sisanya keterangan untuk pembaca.

const words = (s, sep) => s.normalize("NFKD").toLowerCase().replace(/\p{M}/gu, "").split(/[^\p{L}\p{N}]+/u).filter(Boolean).join(sep);
const short = (s, max, sep) => (s.length <= max ? s : s.slice(0, max + 1).replace(new RegExp(`${sep}[^${sep}]*$`), "").slice(0, max));
const mark = (c) => { const s = short(words(c.name, "-"), 48, "-"); return `{{#${c.id}${s && "-" + s}}}`; };
/** Nama pendek untuk ditulis setelah rujukannya. MySQL dan PostgreSQL lama mewajibkannya. */
function nick(c, engine, sql) {
  let s = short(words(c.name, "_"), 28, "_");
  if (!/^[a-z][a-z0-9_]*$/.test(s) || TAKEN.has(s) || /^(current|session|system|local|utc)_/.test(s) || (!s.includes("_") && /^(end|except|full|groups?|inner|join|lateral|left|limit|natural|offset|on|outer|qualify|returning|right|using|window)$/.test(s))) s = `q${c.id}`;
  const used = new RegExp(`\\b${s}(_\\d+)?\\b`, "gi"), taken = (sql.match(used) || []).map((x) => x.toLowerCase());
  let out = s;
  for (let i = 2; taken.includes(out); i++) out = `${s}_${i}`;
  return (engine === "oracle" ? " " : " AS ") + out;
}
/** Teks yang disisipkan untuk satu pertanyaan, tergantung apa yang sudah tertulis di depan kursor. */
const useCard = (c, engine, sql, before) => (!sql.trim() ? `SELECT *\nFROM ${mark(c)}${nick(c, engine, "")}` : mark(c) + (/\b(in|as|exists|any|all)\s*\(?\s*$/i.test(before) ? "" : nick(c, engine, sql.replace(/\{\{[^{}\n]*\}\}/g, ""))));
/** Pertanyaan yang bisa dipakai di database ini. Di "My files", pertanyaan dari database lain dibaca lewat salinannya. */
const usable = (lib, db, except) => (lib || []).filter((x) => x.kind === "card" && !x.trashed_at && x.id !== except && (x.source_id === db || (x.copied_at && db === files())));

/** Nama yang diberikan ke tiap rujukan di dalam SQL beserta kolomnya, supaya kolomnya ikut ditawarkan saat mengetik. */
function aliases(sql, used, engine) {
  const out = {}, put = (name, id) => {
    const c = used.find((x) => x.id === Number(id));
    if (c?.cols && !TAKEN.has(name.toLowerCase())) out[name] = c.cols.map((k) => ({ label: k.name, detail: k.ty, type: "property", apply: quote(engine, k.name) }));
  };
  for (const m of sql.matchAll(/\{\{\s*#(\d+)[^{}\n]*\}\}\s+(?:as\s+)?([a-z_]\w*)/gi)) put(m[2], m[1]);
  for (const m of sql.matchAll(/([a-z_]\w*)\s+as\s+(?:not\s+)?(?:materialized\s+)?\{\{\s*#(\d+)/gi)) put(m[1], m[2]);
  return out;
}

/** Daftar pertanyaan tersimpan yang bisa disisipkan ke SQL. Yang sedang dipakai ada di atas. */
export function CardTree({ S, n, used, except, editor }) {
  const [q, setQ] = useState("");
  const [open, setOpen] = useState(null);
  const [seen, setSeen] = useState({});
  const lib = library.use(), e = S.source.engine, w = q.trim().toLowerCase();
  const all = usable(lib, n.db, except), ids = new Set(used.map((c) => c.id));
  const hit = (c) => !w || c.name?.toLowerCase().includes(w);
  const rest = all.filter((c) => !ids.has(c.id) && hit(c)).sort((a, b) => a.name.localeCompare(b.name));
  const insert = (c) => { const ed = editor.current; ed?.insert(useCard(c, e, ed.get(), ed.before())); };
  const toggle = (c) => {
    setOpen(open === c.id ? null : c.id);
    if (open !== c.id && !c.cols) post("/api/check", { ask: { native: { db: n.db, sql: `{{#${c.id}}}` } } }).then((r) => setSeen((o) => ({ ...o, [c.id]: r.cards[0] })), (x) => setSeen((o) => ({ ...o, [c.id]: { error: x.message } })));
  };
  const row = (c) => {
    if (c.gone) return html`<li key=${c.id}><p class="tree-bad"><${Icon} n="alert" size=${13} /><span>Question #${c.id} no longer exists.</span></p></li>`;
    const on = open === c.id, d = c.cols || c.error ? c : seen[c.id];
    return html`<li key=${c.id}><div class="tree-t"><button type="button" class="menu-item" aria-expanded=${on} onClick=${() => toggle(c)}><${Icon} n=${on ? "chevDown" : "chevRight"} size=${13} /><span class="grow">${c.name}${c.copied_at && html`<small>Copied ${ago(c.copied_at)}</small>`}</span><span class="hint">#${c.id}</span></button><button type="button" class="chip-x" title="Insert into the SQL" aria-label=${`Insert ${c.name}`} onClick=${() => insert(c)}><${Icon} n="plus" size=${13} /></button></div>
      ${on && html`<ul>${d?.error && html`<li><p class="tree-bad"><${Icon} n="alert" size=${13} /><span>${d.error}</span></p></li>`}${(d?.cols || []).map((k) => html`<li key=${k.name}><button type="button" class="menu-item" title=${k.label === k.name ? "Click to insert" : `${k.label}. Click to insert`} onClick=${() => editor.current?.insert(quote(e, k.name))}><${Icon} n=${typeIcon(k)} size=${13} /><span class="grow mono">${k.name}</span></button></li>`)}
        <li><a class="menu-item" href=${`/ask/${c.id}`} target="_blank"><${Icon} n="external" size=${13} /><span class="grow">Open this question</span></a></li></ul>`}</li>`;
  };
  // Pertanyaan lain yang belum punya salinan tidak tampil di sini, jadi caranya diberitahukan.
  const more = n.db === files() && (lib || []).some((x) => x.kind === "card" && !x.trashed_at && x.source_id !== n.db && !x.copied_at) && html`<p>To use a question from another database here, open it and choose <b>Keep a copy on this computer</b> from its menu.</p>`;
  if (!all.length && !used.length) return html`<div class="tree-help"><p>No saved questions on this database yet.</p><p>Save a question first. Its result can then be used here like a table.</p>${more}</div>`;
  const top = used.filter((c) => c.gone ? !w : hit(c));
  return html`<div class="tree"><div class="slist-q"><${Icon} n="search" /><input value=${q} placeholder="Search saved questions" aria-label="Search saved questions" onInput=${(x) => setQ(x.target.value)} /></div>
    ${top.length > 0 && html`<h4 class="tree-h">Used in this SQL</h4><ul>${top.map(row)}</ul>${rest.length > 0 && html`<h4 class="tree-h">Other questions</h4>`}`}
    <ul>${rest.slice(0, 300).map(row)}</ul>${more && html`<div class="tree-help">${more}</div>`}</div>`;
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
export function SqlPane({ n, S, setN, onRun, onStop, busy, handle, used, setUsed, except }) {
  const list = sources.use() || [], lib = library.use(), turn = useRef(0);
  const find = useLatest(async (sql) => {
    const now = ++turn.current, { vars, cards } = await post("/api/check", { ask: { native: { db: n.db, sql } } });
    // Jawaban untuk SQL yang sudah diubah lagi tidak dipakai.
    if (now !== turn.current) return;
    setUsed(cards);
    const old = n.vars || {};
    if (vars.length === Object.keys(old).length && vars.every((v) => old[v])) return;
    setN((c) => ({ ...c, vars: Object.fromEntries(vars.map((v) => [v, c.vars?.[v] || { type: "text" }])) }));
  });
  useEffect(() => { const t = setTimeout(() => find(n.sql).catch(() => {}), 300); return () => clearTimeout(t); }, [n.sql, n.db]);
  const engine = S.source.engine, named = aliases(n.sql, used, engine);
  const dict = useMemo(() => ({ ...dialectSchema(S), ...named }), [S, JSON.stringify(named)]);
  const saved = useMemo(() => usable(lib, n.db, except).map((c) => ({ id: c.id, name: c.name, text: (before) => useCard(c, engine, handle.current.get(), before).replace(/^SELECT \*\nFROM /, "") })), [lib, n.db, except, engine]);
  return html`<div class="sqlpane">
    <div class="sqlbar"><${Select} value=${n.db} aria-label="Database" options=${list.map((s) => ({ value: s.id, label: s.name }))} onChange=${(db) => setN((c) => ({ ...c, db }))} /><span class="grow"></span>
      ${busy ? html`<${Btn} icon="x" onClick=${onStop}>Stop<//>` : html`<${Btn} kind="main" icon="play" onClick=${onRun} title="Ctrl+Enter">Run<//>`}</div>
    <${Editor} value=${n.sql} dialect=${engine === "duckdb" ? "postgres" : engine} schema=${dict} saved=${saved} handle=${handle} onRun=${onRun} hint="SELECT ..." onChange=${(sql) => setN((c) => ({ ...c, sql }))} />
  </div>`;
}

