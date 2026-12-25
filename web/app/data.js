// Halaman data: sambungan database, berkas unggahan, dan keterangan tabel.
import { html, useState, useEffect, useRef, useLoad, useLatest, cls } from "./kit.js";
import { get, post, put, del, sources, loadSources, dropSchema, schema } from "./api.js";
import { Btn, Icon, Menu, Dialog, Field, Input, Select, Seg, Switch, Drop, Empty, Problem, Gone, Loading, Spin, Note, toast, failed, confirm } from "./ui.js";
import { num, count, show, date, ago, isTime, isNum } from "./format.js";
import { ColumnPicker } from "./filters.js";
import { typeIcon, TYPE_NAME, SEMANTIC, askUrl, newQuery } from "./model.js";
import { go } from "./router.js";
import { dropCopy, keepCopy, renewing, useCopies, useRenewed } from "./copies.js";
import { Wait, canUpdate, loadOrigins, originNews, originText, stopFile, updateAll, updateFile, useOrigins } from "./files.js";

export const ENGINE = { sqlite: "SQLite", duckdb: "DuckDB", postgres: "PostgreSQL", mysql: "MySQL / MariaDB", oracle: "Oracle" };
/** Database yang berupa satu berkas di komputer ini. */
const FILE = { sqlite: { ext: ".db or .sqlite", name: "store.db" }, duckdb: { ext: ".duckdb or .db", name: "store.duckdb" } };
const kindName = (s) => (s.kind === "sample" ? "Sample data" : s.kind === "uploads" ? "Uploaded files" : ENGINE[s.engine]);
const srcIcon = (s) => (s.kind.endsWith("uploads") ? "sheet" : "database");
// Oracle juga menerima alamat lengkap `(DESCRIPTION=...)` di kolom host. Yang ditampilkan cukup nama komputernya.
const isFull = (h) => /^\s*\(/.test(h || "");
const where = (s) => (s.kind !== "user" ? null : s.spec.path || (isFull(s.spec.host) ? /HOST\s*=\s*([^()\s]+)/i.exec(s.spec.host)?.[1] || null : `${s.spec.host || "localhost"}/${s.spec.database || ""}`));
/** Isian contoh untuk tiap database yang berjalan di server. */
const SERVER = { postgres: { port: "5432", user: "postgres" }, mysql: { port: "3306", user: "root" }, oracle: { port: "1521", user: "system" } };
const browse = (t) => askUrl({ query: newQuery(t.db_id, { table: t.id }) }, {});

/** Sumber yang sedang dibaca dicek berkala sampai selesai. */
export function useSources() {
  const list = sources.use();
  const busy = !list || list.some((s) => s.status === "syncing");
  useEffect(() => { loadSources().catch(failed); }, []);
  useEffect(() => { if (!busy) return; const t = setInterval(() => loadSources().catch(() => {}), 1200); return () => clearInterval(t); }, [busy]);
  return list;
}

const State = ({ s }) => s.status === "syncing" ? html`<span class="state busy"><${Spin} size=${12} />Reading tables\u2026</span>` : s.status === "error" ? html`<span class="state bad" title=${s.error}><${Icon} n="alert" size=${13} />Problem</span>` : html`<span class="state">${count(s.tables, "table")}</span>`;

export function DataPage() {
  const list = useSources();
  const [form, setForm] = useState(null), [up, setUp] = useState(null);
  const over = useDropZone((f) => setUp({ file: f }));
  if (!list) return html`<main class="page"><${Loading} /></main>`;
  return html`<main class="page">
    <header class="page-head"><div class="grow"><h1>Data</h1><p class="muted">Databases and files you can ask questions about. Tilik only reads. Your databases are never changed.</p></div>
      <${Btn} icon="upload" onClick=${() => setUp({})}>Upload file<//><${Btn} kind="main" icon="plus" onClick=${() => setForm({})}>Connect database<//></header>
    <ul class="sources">${list.map((s) => html`<li key=${s.id}><a href=${`/data/${s.id}`}><span class="src-i"><${Icon} n=${srcIcon(s)} size=${20} /></span><span class="grow"><b>${s.name}</b><small>${kindName(s)}${where(s) ? ` \u00b7 ${where(s)}` : ""}</small></span><${State} s=${s} /></a></li>`)}</ul>
    ${!list.length && html`<${Empty} icon="database" title="No data yet">Connect a database or upload CSV and Excel files.<//>`}
    ${over && html`<div class="dropzone"><${Icon} n="upload" size=${28} /><b>Drop the file here</b></div>`}
    ${form && html`<${SourceForm} s=${form.id ? form : null} onClose=${() => setForm(null)} />`}
    ${up && html`<${Upload} file=${up.file} onClose=${() => setUp(null)} />`}
  </main>`;
}

function useDropZone(onFile) {
  const [over, set] = useState(false);
  const pick = useLatest(onFile);
  useEffect(() => {
    let deep = 0;
    const has = (e) => [...(e.dataTransfer?.types || [])].includes("Files") && !document.querySelector("dialog[open]");
    const on = { dragenter: (e) => { if (has(e)) { deep++; set(true); } }, dragleave: (e) => { if (has(e) && --deep <= 0) { deep = 0; set(false); } }, dragover: (e) => has(e) && e.preventDefault(), drop: (e) => { if (!has(e)) return; e.preventDefault(); deep = 0; set(false); if (e.dataTransfer.files[0]) pick(e.dataTransfer.files[0]); } };
    for (const [k, f] of Object.entries(on)) addEventListener(k, f);
    return () => { for (const [k, f] of Object.entries(on)) removeEventListener(k, f); };
  }, []);
  return over;
}

export function SourceForm({ s, onClose }) {
  const [engine, setEngine] = useState(s?.engine || "postgres");
  const [name, setName] = useState(s?.name || "");
  const [spec, setSpec] = useState(() => (s ? { ...s.spec, password: "" } : { host: "localhost", ssl: "auto" }));
  const [state, setState] = useState(null);
  const [busy, setBusy] = useState(null);
  const up = (k) => (v) => { setSpec({ ...spec, [k]: v }); setState(null); };
  const lite = FILE[engine], ora = engine === "oracle", full = ora && isFull(spec.host);
  // Oracle tidak bisa mencoba enkripsi lalu mundur sendiri, jadi pilihannya hanya dua.
  const ssl = ora ? (spec.ssl === "verify" ? "verify" : "off") : spec.ssl || "auto";
  const body = () => {
    const x = lite ? { path: (spec.path || "").trim() } : { host: (spec.host || "").trim(), port: spec.port ? Number(spec.port) : null, user: spec.user || "", password: spec.password || (s?.has_password ? undefined : ""), database: (spec.database || "").trim(), ssl, ca_path: spec.ca_path || null };
    if (full) { delete x.port; delete x.database; }
    for (const k of Object.keys(x)) if (x[k] === undefined || x[k] === null) delete x[k];
    const base = (lite ? x.path.split(/[\\/]/).pop().replace(/\.\w+$/, "") : x.database) || ENGINE[engine];
    return { name: name.trim() || base, engine, spec: x, id: s?.id };
  };
  const ready = lite ? spec.path?.trim() : spec.host?.trim() && (full || spec.database?.trim());
  const test = async () => {
    setBusy("test");
    try { setState({ ok: (await post("/api/sources/test", body())).version }); } catch (e) { setState({ bad: e }); }
    setBusy(null);
  };
  const save = async () => {
    setBusy("save");
    try {
      const r = s ? await put(`/api/sources/${s.id}`, body()) : await post("/api/sources", body());
      dropSchema(s?.id);
      await loadSources();
      onClose();
      go(`/data/${s?.id || r.id}`);
    } catch (e) { setState({ bad: e }); setBusy(null); }
  };
  return html`<${Dialog} title=${s ? "Edit connection" : "Connect database"} width=${540} onClose=${onClose} foot=${html`<${Btn} busy=${busy === "test"} disabled=${!ready || !!busy} onClick=${test}>Test connection<//><span class="grow"></span><${Btn} kind="bare" onClick=${onClose}>Cancel<//><${Btn} kind="main" busy=${busy === "save"} disabled=${!ready || !!busy} onClick=${save}>${s ? "Save" : "Connect"}<//>`}>
    <div class="form" onKeyDown=${(e) => e.key === "Enter" && e.target.tagName === "INPUT" && ready && !busy && save()}>
      ${!s && html`<${Seg} label="Database type" value=${engine} options=${Object.entries(ENGINE).map(([value, label]) => ({ value, label }))} onChange=${(e) => { setEngine(e); setState(null); }} />`}
      <${Field} label="Name" hint="How it appears in Tilik. Optional."><${Input} value=${name} onInput=${setName} placeholder=${lite ? "e.g. Store data" : "e.g. Production"} /><//>
      ${lite ? html`<${Field} label="File location" hint=${`Full path of a ${lite.ext} file on this computer.`}><${Input} class="input mono" autofocus value=${spec.path} onInput=${up("path")} placeholder=${(/Win/.test(navigator.platform) ? "C:\\data\\" : /Mac/.test(navigator.platform) ? "/Users/me/" : "/home/me/") + lite.name} /><//>`
        : html`<div class=${full ? "" : "two wide-l"}><${Field} label="Host" hint=${ora && "Or paste a full (DESCRIPTION=...) address."}><${Input} autofocus value=${spec.host} onInput=${up("host")} placeholder="localhost" /><//>${!full && html`<${Field} label="Port"><${Input} type="number" value=${spec.port} onInput=${up("port")} placeholder=${ora && ssl === "verify" ? "2484" : SERVER[engine].port} /><//>`}</div>
        ${!full && html`<${Field} label=${ora ? "Service name" : "Database name"} hint=${ora && "A SID works too."}><${Input} value=${spec.database} onInput=${up("database")} placeholder=${ora ? "ORCLPDB1" : ""} /><//>`}
        <div class="two"><${Field} label="User"><${Input} value=${spec.user} onInput=${up("user")} placeholder=${SERVER[engine].user} /><//><${Field} label="Password"><${Input} type="password" value=${spec.password} onInput=${up("password")} placeholder=${s?.has_password ? "Unchanged" : ""} autocomplete="new-password" /><//></div>
        ${!full && html`<${Field} label="Encryption (TLS)"><${Select} value=${ssl} options=${[!ora && { value: "auto", label: "Use if the server supports it" }, { value: "verify", label: "Require, and verify the certificate" }, { value: "off", label: "Don't use" }].filter(Boolean)} onChange=${up("ssl")} /><//>`}
        ${ora && (full || ssl === "verify") && html`<${Field} label="Wallet folder" hint="The folder that contains ewallet.pem. Leave empty if you don't need one."><${Input} class="input mono" value=${spec.ca_path} onInput=${up("ca_path")} placeholder="/path/to/wallet" /><//>`}
        ${!ora && ssl === "verify" && html`<${Field} label="CA certificate file" hint="Leave empty if the server has a publicly trusted certificate."><${Input} class="input mono" value=${spec.ca_path} onInput=${up("ca_path")} placeholder="/path/to/ca.pem" /><//>`}
        <${Note} icon="lock">The password stays on this computer. It's safest to use a database account that can only read.<//>`}
      ${state?.ok && html`<${Note} icon="ok" kind="good">Connected to ${state.ok}.<//>`}${state?.bad && html`<${Problem} error=${state.bad} />`}
    </div><//>`;
}

export function SourcePage({ id }) {
  const list = useSources(), copies = useCopies(), origins = useOrigins(), renew = renewing.use();
  const s = list?.find((x) => x.id === id);
  const [q, setQ] = useState(""), [form, setForm] = useState(false), [up, setUp] = useState(null), [hid, setHid] = useState(false);
  const { data: S, error, again } = useLoad(() => (s && s.status !== "syncing" ? schema(id) : null), [id, s?.status, s?.synced_at, s?.tables]);
  if (!list) return html`<main class="page"><${Loading} /></main>`;
  if (!s) return html`<main class="page"><${Empty} icon="database" title="This data source doesn't exist" action=${html`<a class="btn soft" href="/data">Back to Data</a>`} /></main>`;
  const sync = () => post(`/api/sources/${id}/sync`).then(() => { dropSchema(id); return loadSources(); }).catch(failed);
  const drop = async () => {
    const lib = await get("/api/library").catch(() => []);
    const n = lib.filter((x) => x.kind === "card" && x.source_id === id).length;
    if (!(await confirm({ title: `Remove "${s.name}"?`, text: `${n ? `${count(n, "question")} using this data will be deleted too. ` : ""}${s.kind.endsWith("uploads") ? `Uploaded tables ${copies.length ? "and copies of questions " : ""}will be removed from Tilik.` : "The original database is not touched."}`, yes: "Remove", danger: true }))) return;
    try { await del(`/api/sources/${id}`); dropSchema(id); await loadSources(); go("/data"); toast(`"${s.name}" removed.`); } catch (e) { failed(e); }
  };
  const w = q.trim().toLowerCase();
  const copyOf = (t) => s.kind === "uploads" && copies.find((c) => c.table === t.id);
  const originOf = (t) => s.kind === "uploads" && origins.find((o) => o.table === t.id);
  // Keterangan yang ditulis sendiri tetap tampil. Yang dibuat Tilik waktu mengunggah sudah tercakup oleh asalnya.
  const about = (t, o) => [/^(From the file|Combined from the folder) /.test(t.description || "") ? "" : t.description, originText(o)].filter(Boolean).join(" \u00b7 ") + (originNews(o) ? `. ${originNews(o)}` : "");
  const all = S?.tables || [], shown = all.filter((t) => (hid || !t.hidden) && (!w || `${t.label} ${t.name} ${t.schema || ""} ${t.description || ""}`.toLowerCase().includes(w)));
  const nHid = all.filter((t) => t.hidden).length;
  return html`<main class="page">
    <nav class="crumbs"><a href="/data">Data</a><${Icon} n="chevRight" size=${13} /></nav>
    <header class="page-head"><div class="grow"><h1>${s.name}</h1><p class="muted">${kindName(s)}${s.version ? ` \u00b7 ${s.version}` : ""}${where(s) ? ` \u00b7 ${where(s)}` : ""}${s.synced_at ? ` \u00b7 read ${ago(s.synced_at)}` : ""}</p></div>
      ${s.kind === "uploads" && html`<${Btn} icon="upload" onClick=${() => setUp({})}>Upload file<//>`}<${Btn} icon="sql" onClick=${() => go(`/sql?db=${id}`)}>Write SQL<//>${s.kind !== "uploads" ? html`<${Btn} icon="refresh" busy=${s.status === "syncing"} onClick=${sync}>Reread tables<//>` : canUpdate(origins, copies) && html`<${Btn} icon="refresh" busy=${renew} onClick=${() => updateAll(all)}>Update all<//>`}
      <${Menu} items=${[s.kind === "uploads" && { label: "Reread tables", icon: "refresh", disabled: s.status === "syncing", on: sync }, s.kind === "user" && { label: "Edit connection", icon: "pencil", on: () => setForm(true) }, { label: "Remove", icon: "trash", danger: true, on: drop }]} /></header>
    ${s.status === "error" && html`<${Problem} error=${{ message: "This database can't be read yet.", detail: s.error }} retry=${sync} />`}
    ${error ? html`<${Problem} error=${error} retry=${again} />` : !S ? html`<${Loading} text=${s.status === "syncing" ? "Reading tables and their contents\u2026" : ""} />` : html`
      ${all.length > 6 && html`<div class="searchbar"><${Icon} n="search" /><input value=${q} placeholder="Search tables" aria-label="Search tables" onInput=${(e) => setQ(e.target.value)} /></div>`}
      <ul class="tables">${shown.map((t) => html`<li key=${t.id} class=${t.hidden && "off"}><a class="grow" href=${browse(t)}><b>${t.label}</b>${t.schema && t.schema !== "public" && html`<small class="mono">${t.schema}</small>`}<span class="muted">${copyOf(t) ? `Copied from ${copyOf(t).source || "a question"} ${ago(copyOf(t).at)}${copyOf(t).busy ? ". Updating\u2026" : copyOf(t).error ? ". The last update failed." : ""}` : originOf(t) ? about(t, originOf(t)) : t.description || (t.kind === "view" ? "View" : "")}</span></a><span class="muted n">${t.row_count === null ? "" : count(t.row_count, "row")}</span>
        ${originOf(t)?.state === "changed" && !originOf(t).many && !renew && html`<${Btn} small icon="refresh" busy=${originOf(t).busy} onClick=${() => updateFile(t)}>Update<//>`}<${Btn} small icon="sparkles" title="Create an automatic summary dashboard" onClick=${() => go(`/summary/${t.id}`)}>Summarize<//><a class="btn bare small square" href=${`/table/${t.id}`} title="Edit columns and descriptions" aria-label=${`Edit ${t.label}`}><${Icon} n="sliders" size=${15} /></a></li>`)}</ul>
      ${!shown.length && html`<${Empty} icon="table" title=${all.length ? "No matching tables" : "No tables here yet"} />`}
      ${nHid > 0 && html`<button type="button" class="link" onClick=${() => setHid(!hid)}>${hid ? "Hide again" : `Show ${count(nHid, "hidden table")}`}</button>`}`}
    ${form && html`<${SourceForm} s=${s} onClose=${() => setForm(false)} />`}${up && html`<${Upload} onClose=${() => setUp(null)} />`}
  </main>`;
}

export function TablePage({ id }) {
  const { data, error, again } = useLoad(() => get(`/api/tables/${id}`), [id]);
  const [t, setT] = useState(null), [S, setS] = useState(null), [open, setOpen] = useState(null);
  const src = useSources()?.find((s) => s.id === t?.db_id);
  const copies = useCopies(), copy = src?.kind === "uploads" && copies.find((c) => c.table === id);
  const from = useOrigins(src?.kind === "uploads").find((o) => o.table === id), what = from?.folder ? "folder" : "file";
  const file = src?.kind === "uploads" && !copy && !from?.many;
  useRenewed(copy ? [copy] : [{ file: true, table: id }], again);
  useEffect(() => { if (data) { setT(data.table); schema(data.table.db_id).then(setS, failed); } }, [data]);
  if (error?.status === 404) return html`<${Gone} what="Table" />`;
  if (error) return html`<main class="page"><${Problem} error=${error} retry=${again} /></main>`;
  if (!t) return html`<main class="page"><${Loading} /></main>`;
  const fresh = () => { dropSchema(t.db_id); schema(t.db_id).then(setS, () => {}); };
  const save = (patch) => put(`/api/tables/${id}`, patch).then(() => { setT((o) => ({ ...o, ...patch })); fresh(); }, failed);
  const field = (f, patch) => { setT((o) => ({ ...o, fields: o.fields.map((x) => (x.id === f.id ? { ...x, ...patch } : x)) })); return put(`/api/fields/${f.id}`, patch).then(fresh, (e) => { failed(e); again(); }); };
  const drop = async () => {
    if (copy) return (await dropCopy({ id: copy.card, name: copy.name })) && go(`/data/${t.db_id}`);
    if (!(await confirm({ title: `Delete table "${t.label}"?`, text: "This uploaded table and its contents will be deleted from this computer. Questions that use it will stop working.", yes: "Delete table", danger: true }))) return;
    try { await del(`/api/tables/${id}`); dropSchema(t.db_id); await loadSources(); go(`/data/${t.db_id}`); } catch (e) { failed(e); }
  };
  const targets = S ? S.tables.map((x) => ({ title: x.label, items: x.fields.filter((f) => f.semantic === "pk" || f.name.toLowerCase() === "id").map((f) => ({ ref: { field: f.id }, label: f.label, ty: f.ty, semantic: f.semantic, field: f })) })).filter((g) => g.items.length) : [];
  return html`<main class="page">
    <nav class="crumbs"><a href="/data">Data</a><${Icon} n="chevRight" size=${13} /><a href=${`/data/${t.db_id}`}>${src?.name || data.source.name}</a><${Icon} n="chevRight" size=${13} /></nav>
    <header class="page-head"><div class="grow"><h1>${t.label}</h1><p class="muted"><span class="mono">${t.schema && t.schema !== "public" ? t.schema + "." : ""}${t.name}</span>${t.row_count !== null ? ` \u00b7 ${count(t.row_count, "row")}` : ""} \u00b7 ${count(t.fields.length, "column")}</p>${copy && html`<p class="muted">Copy of <a class="link" href=${`/ask/${copy.card}`}>${copy.name}</a>${copy.source ? ` from ${copy.source}` : ""}, updated ${ago(copy.at)}</p>`}${from && html`<p class="muted" title=${from.path || ""}>${originText(from)}${originNews(from) && !from.busy ? `. ${originNews(from)}` : ""}</p>`}</div>
      ${copy && html`<${Btn} icon="refresh" busy=${copy.busy} onClick=${() => keepCopy({ id: copy.card, name: copy.name })}>Update copy<//>`}${file && html`<${Btn} icon="refresh" busy=${from?.busy} onClick=${() => updateFile(t)}>Update from ${what}<//>`}<${Btn} icon="sparkles" onClick=${() => go(`/summary/${t.id}`)}>Automatic summary<//><a class="btn main" href=${browse(t)}><${Icon} n="table" /><span>View contents</span></a>${src?.kind === "uploads" && html`<${Menu} items=${[file && from?.path && (from.busy ? { label: "Stop updating", icon: "x", on: () => stopFile(id) } : { label: `Choose another ${what}`, icon: what === "folder" ? "folder" : "sheet", on: () => updateFile(t, { pick: true }) }), { label: copy ? "Delete copy" : "Delete table", icon: "trash", danger: true, on: drop }]} />`}</header>
    <div class="meta"><${Late} label="Display name" value=${t.label} onSave=${(label) => save({ label })} /><${Late} label="Description" value=${t.description || ""} placeholder="Describe what's in this table" onSave=${(description) => save({ description })} /><${Switch} on=${t.hidden} onChange=${(hidden) => save({ hidden })} label="Hide from list" /></div>
    <h2 class="sec">Columns</h2>
    <ul class="fields">${t.fields.map((f) => { const on = open === f.id, to = f.fk_field && S?.fields.get(f.fk_field); return html`<li key=${f.id} class=${cls(f.hidden && "off", on && "open")}>
      <button type="button" class="field-row" aria-expanded=${on} onClick=${() => setOpen(on ? null : f.id)}><${Icon} n=${typeIcon(f)} size=${15} /><b>${f.label}</b><span class="mono muted">${f.name}</span><span class="grow muted">${f.description || ""}</span><span class="tagl">${to ? `to ${to.t.label}` : SEMANTIC.find((s) => s[0] === f.semantic)?.[1] || TYPE_NAME[f.ty]}</span><${Icon} n=${on ? "chevUp" : "chevDown"} size=${14} /></button>
      ${on && html`<div class="field-ed"><div class="two"><${Late} label="Display name" value=${f.label} onSave=${(label) => field(f, { label })} /><${Late} label="Description" value=${f.description || ""} onSave=${(description) => field(f, { description })} /></div>
        <div class="two"><${Field} label="Meaning"><${Select} value=${f.semantic || ""} options=${SEMANTIC.map(([value, label]) => ({ value, label }))} onChange=${(v) => field(f, { semantic: v || null, ...(v !== "fk" && f.fk_field ? { fk_field: null } : {}) })} /><//>
        ${f.semantic === "fk" ? html`<div class="field"><span class="field-label">References</span><${Drop} class="btn soft" width=${300} panel=${(close) => html`<${ColumnPicker} groups=${targets} placeholder="Search target tables" onPick=${(i) => { field(f, { fk_field: i.ref.field }); close(); }} />`}><span>${to ? `${to.t.label} \u2192 ${to.f.label}` : "Pick a column"}</span><${Icon} n="chevDown" size=${13} /><//></div>`
          : isNum(f.ty) && html`<${Field} label="Read as time" hint="For times stored as numbers."><${Select} value=${f.coerce || ""} options=${[{ value: "", label: "No" }, { value: "epoch_s", label: "Seconds since 1970 (Unix)" }, { value: "epoch_ms", label: "Milliseconds since 1970" }]} onChange=${(v) => field(f, { coerce: v || null })} /><//>`}</div>
        <div class="inline"><${Switch} on=${f.hidden} onChange=${(hidden) => field(f, { hidden })} label="Hide this column" /><span class="grow"></span><span class="muted mono">${f.db_type}</span></div>
        <${Stats} f=${f} /></div>`}</li>`; })}</ul>
    ${data.inbound.length > 0 && html`<h2 class="sec">Referenced by</h2><ul class="tables">${data.inbound.map((x) => html`<li key=${x.field.id}><a class="grow" href=${`/table/${x.table.id}`}><b>${x.table.label}</b><span class="muted">through ${x.field.label}</span></a></li>`)}</ul>`}
  </main>`;
}

/** Isian yang baru disimpan setelah selesai diketik. */
function Late({ label, value, onSave, placeholder }) {
  const [v, set] = useState(value);
  useEffect(() => set(value), [value]);
  return html`<${Field} label=${label}><${Input} value=${v} placeholder=${placeholder} onInput=${set} onBlur=${() => v.trim() !== value && onSave(v.trim())} onKeyDown=${(e) => e.key === "Enter" && e.target.blur()} /><//>`;
}

function Stats({ f }) {
  const s = f.stats;
  if (!s || !s.sampled) return null;
  const c = { ty: f.coerce ? "datetime" : f.ty, semantic: f.semantic };
  const bits = [["Distinct values", num(s.distinct)], s.nulls > 0 && ["Empty", `${num((s.nulls / s.sampled) * 100, { max: 1 })}%`], s.min !== null && s.min !== undefined && (isNum(c.ty) || isTime(c.ty)) && ["Minimum", isTime(c.ty) ? date(s.min) : show(s.min, c)], s.max !== null && s.max !== undefined && (isNum(c.ty) || isTime(c.ty)) && ["Maximum", isTime(c.ty) ? date(s.max) : show(s.max, c)], s.avg !== null && s.avg !== undefined && isNum(c.ty) && !["pk", "fk"].includes(f.semantic) && ["Average", show(s.avg, c)]].filter(Boolean);
  return html`<dl class="stats">${bits.map(([k, v]) => html`<div><dt>${k}</dt><dd>${v}</dd></div>`)}</dl>${s.sampled < 1e9 && html`<p class="muted small">Based on ${count(s.sampled, "row")}.</p>`}`;
}

const KIND = { number: "Number (1234.5)", number_dot: "Number (1.234,5)", number_comma: "Number (1,234.5)", number_each: "Number (as each file writes it)", date: "Date", date_dmy: "Date (31/12/26)", date_mdy: "Date (12/31/26)", bool: "Yes/no", text: "Text", skip: "Skip" };

/** Jendela sistem tidak bisa dibuka di komputer ini, jadi berkasnya dipilih lewat halaman. */
let noWindow = false;

/** Unggah dua langkah: baca berkas atau foldernya dulu, periksa kolomnya, baru simpan. `into` tabel yang isinya akan diganti. */
export function Upload({ file, into, onClose }) {
  const [plan, setPlan] = useState(null), [busy, setBusy] = useState(false), [bad, setBad] = useState(null), [at, setAt] = useState(0), [wait, setWait] = useState(null);
  const pick = useRef(null);
  const mine = sources.use()?.find((s) => s.kind === "uploads");
  const [old, setOld] = useState([]);
  useEffect(() => { if (mine) schema(mine.id).then((s) => setOld(s.tables.filter((t) => !s.copies.some((c) => c.table === t.id))), () => {}); }, [mine?.id]);
  // Isi berkas yang belum disimpan ditahan mesin Tilik di memori, jadi yang tidak jadi dipakai langsung dibuang.
  // `turn` naik tiap kali ada berkas baru atau dialognya ditutup, supaya jawaban yang terlambat tidak menimpa yang terakhir dipilih.
  const held = useRef(null), turn = useRef(0), stop = useRef(null);
  const release = (token) => { if (token) del(`/api/upload/${token}`).catch(() => {}); };
  const hold = (token) => {
    if (held.current !== token) release(held.current);
    held.current = token;
  };
  useEffect(() => () => { turn.current++; stop.current?.abort(); hold(null); }, []);
  /** Jalankan pembacaan, lalu tampilkan susunan kolomnya. */
  const read = async (work, what) => {
    const now = ++turn.current;
    stop.current?.abort();
    stop.current = new AbortController();
    setBusy(true); setBad(null); setWait(what || null);
    let p;
    try { p = await work(stop.current.signal); } catch (e) { if (now === turn.current) { setBad(e); setBusy(false); setWait(null); } return null; }
    if (now !== turn.current) { release(p.token); return null; }
    setBusy(false); setWait(null);
    if (!p.token) return p;
    hold(p.token); setAt(0);
    const first = p.sheets.findIndex((s) => s.rows > 0);
    setPlan({ ...p, sheets: p.sheets.map((s, i) => ({ ...s, on: into || p.folder ? i === Math.max(0, first) : s.rows > 0, mode: into ? "replace" : "new", table_id: into, want: s.name, cols: s.cols.map((c) => ({ ...c, src: c.name })) })) });
    return p;
  };
  const send = (f) => read((signal) => { const body = new FormData(); body.append("file", f, f.name); return post("/api/upload", body, signal); });
  const ask = async (what) => {
    if (what === "file" && noWindow) return pick.current.click();
    const p = await read((signal) => post("/api/pick", { what }, signal), what);
    if (!p?.unable) return;
    if (what === "folder") return setBad(new Error(`A window for choosing a folder can't be opened on this computer: ${p.unable}.`));
    noWindow = true;
    pick.current.click();
  };
  const deep = (on) => read((signal) => post(`/api/pick/${plan.token}`, { deep: on }, signal));
  useEffect(() => { if (file) send(file); }, []);
  const set = (i, patch) => setPlan((p) => ({ ...p, sheets: p.sheets.map((s, n) => (n === i ? { ...s, ...patch } : s)) }));
  const save = async () => {
    // Selama disimpan berkasnya tidak boleh dibuang, walau dialognya ditutup.
    const now = turn.current;
    held.current = null;
    setBusy(true); setBad(null);
    try {
      const sheets = plan.sheets.map((s, index) => ({ s, index })).filter((x) => x.s.on).map(({ s, index }) => ({ index, name: s.want, cols: s.cols.map((c) => ({ name: c.name, kind: c.kind })), mode: s.mode, ...(s.mode !== "new" ? { table_id: s.table_id } : {}) }));
      const r = await post(`/api/upload/${plan.token}`, { sheets });
      dropSchema(r.source);
      // Berkasnya sudah tersimpan, jadi daftar yang gagal dimuat ulang bukan gagal simpan.
      await Promise.all([loadSources(), loadOrigins()]).catch(() => {});
      onClose();
      const name = sheets[0].mode === "new" ? sheets[0].name : old.find((t) => t.id === sheets[0].table_id)?.label || sheets[0].name;
      toast(sheets.length > 1 ? `${sheets.length} tables saved.` : sheets[0].mode === "new" ? `"${name}" saved as a table.` : `"${name}" updated.`, { action: { label: "Automatic summary", on: () => go(`/summary/${r.tables[0]}`) } });
      go(sheets.length > 1 ? `/data/${r.source}` : browse({ db_id: r.source, id: r.tables[0] }));
    } catch (e) {
      if (now !== turn.current) return release(plan.token);
      hold(plan.token); setBad(e); setBusy(false);
    }
  };
  const drop = (e) => { e.preventDefault(); if (e.dataTransfer.files[0]) send(e.dataTransfer.files[0]); };
  const again = () => { turn.current++; stop.current?.abort(); hold(null); setPlan(null); setAt(0); setBusy(false); setBad(null); };
  const s = plan?.sheets[at], ok = plan?.sheets.some((x) => x.on) && plan.sheets.filter((x) => x.on).every((x) => (x.mode === "new" ? x.want.trim() : x.table_id) && x.cols.some((c) => c.kind !== "skip"));
  const out = [...(plan?.skipped || []), ...(plan?.aside || [])], lost = [plan?.skipped?.length && count(plan.skipped.length, "file"), plan?.aside?.length && count(plan.aside.length, "sheet")].filter(Boolean).join(" and ");
  return html`<${Dialog} title=${plan ? `Check ${plan.file}` : "Upload file"} width=${plan ? 860 : 520} onClose=${onClose} foot=${plan && html`<${Btn} kind="bare" disabled=${busy} onClick=${again}>Choose another ${plan.folder ? "folder" : "file"}<//><span class="grow"></span><${Btn} kind="main" busy=${busy} disabled=${!ok} onClick=${save}>Save as table<//>`}>
    ${bad && html`<${Problem} error=${bad} />`}
    ${!plan ? html`<div class="upbox" onDragOver=${(e) => e.preventDefault()} onDrop=${drop}>${wait ? html`<${Wait} what=${wait} other=${wait === "file" && (() => { turn.current++; stop.current?.abort(); setBusy(false); setWait(null); pick.current.click(); })} />` : busy ? html`<${Loading} text="Reading file\u2026" />` : html`<${Icon} n="sheet" size=${30} /><p>Drag a file here, or</p><div class="ups"><${Btn} kind="main" onClick=${() => ask("file")}>Choose file<//>${!into && html`<${Btn} icon="folder" onClick=${() => ask("folder")}>Import from folder<//>`}</div><p class="muted small">CSV, TSV, Excel (.xlsx, .xls), or ODS. Contents are stored only on this computer.${into ? "" : " A folder's files are combined into one table."}</p>`}
      <input ref=${pick} type="file" hidden accept=".csv,.tsv,.txt,.xlsx,.xls,.xlsm,.xlsb,.ods" onChange=${(e) => e.target.files[0] && send(e.target.files[0])} /></div>`
    : html`${plan.folder && html`<div class="from"><p>${!plan.files ? "No Excel or CSV files directly in this folder." : !s ? `${count(plan.files, "file")}, but none can be read.` : `${s.files === plan.files ? count(plan.files, "file") : `${s.files} of ${count(plan.files, "file")}`} combined into one table.`}${out.length ? html` ${lost} left out. <${Drop} class="link" width=${420} label="See why some were left out" panel=${() => html`<ul class="outs">${out.map((x) => html`<li key=${x.file}><b>${x.file}</b><span class="muted">${x.why}</span></li>`)}</ul>`}>See why<//>` : ""}</p>${(plan.below > 0 || plan.deep) && html`<label class="check"><input type="checkbox" checked=${plan.deep} disabled=${busy} onChange=${(e) => deep(e.target.checked)} /><span>Include subfolders${plan.below ? ` (${count(plan.below, "more file")})` : ""}</span></label>`}</div>`}
      ${plan.sheets.length > 1 && html`<div class="sheets">${plan.sheets.map((x, i) => html`<div key=${i} class=${cls("sheet-tab", i === at && "on", !x.on && "off")}><input type="checkbox" checked=${x.on} aria-label=${`Include ${x.name}`} onChange=${(e) => set(i, { on: e.target.checked })} /><button type="button" aria-pressed=${i === at} onClick=${() => setAt(i)}>${x.name}</button></div>`)}</div>`}
      ${s && html`<div class="form"><div class="two"><${Field} label="Save as"><${Select} value=${s.mode} options=${[{ value: "new", label: "New table" }, ...(old.length ? [!plan.folder && { value: "append", label: "Add to an existing table" }, { value: "replace", label: "Replace an existing table's contents" }].filter(Boolean) : [])]} onChange=${(mode) => set(at, { mode })} /><//>
        ${s.mode === "new" ? html`<${Field} label="Table name"><${Input} value=${s.want} onInput=${(want) => set(at, { want })} /><//>` : html`<${Field} label="Table"><${Select} value=${s.table_id ?? ""} options=${[{ value: "", label: "Pick a table" }, ...old.map((t) => ({ value: t.id, label: t.label }))]} onChange=${(table_id) => set(at, { table_id: table_id || undefined })} /><//>`}</div>
      ${s.mode === "append" && html`<${Note}>Column names must match the target table. Columns missing from the file will be empty. A table that combines several uploads can't be updated from a file later.<//>`}
      <p class="muted">${count(s.rows, "row")}, ${count(s.cols.length, "column")}. Check each column's type, especially numbers and dates.</p></div>
      <div class="upcols"><table><thead><tr>${s.cols.map((c, i) => html`<th key=${i} class=${c.kind === "skip" && "off"}><input class="input" value=${c.name} aria-label="Column name" onInput=${(e) => set(at, { cols: s.cols.map((x, n) => (n === i ? { ...x, name: e.target.value } : x)) })} /><${Select} value=${c.kind} aria-label="Column type" options=${c.options.map((k) => ({ value: k, label: KIND[k] || k }))} onChange=${(kind) => set(at, { cols: s.cols.map((x, n) => (n === i ? { ...x, kind } : x)) })} />${c.note && html`<small class="warnt">${c.note}</small>`}</th>`)}</tr></thead>
        <tbody>${Array.from({ length: Math.max(0, ...s.cols.map((c) => c.samples.length)) }, (_, r) => html`<tr key=${r}>${s.cols.map((c, i) => html`<td key=${i} class=${c.kind === "skip" && "off"}>${c.samples[r] ?? ""}</td>`)}</tr>`)}</tbody></table></div>`}`}
  <//>`;
}

