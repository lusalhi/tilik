// Dialog yang dipakai di beberapa halaman: simpan, pindah, tambah ke dashboard, dan rincian baris.
import { html, useState, useEffect, useMemo, useLoad } from "./kit.js";
import { get, post, put, library, loadLibrary, tag } from "./api.js";
import { download, copy } from "./window.js";
import { Btn, Icon, Dialog, Field, Input, Area, Select, Check, toast, failed, Loading, Problem, SearchList, Menu, Spin } from "./ui.js";
import { show, num, when, ago } from "./format.js";
import { askUrl, typeIcon } from "./model.js";
import { go } from "./router.js";
import { split, join } from "./layout.js";
import { WHY } from "./copies.js";

/** Folder sebagai pilihan bertingkat. */
export function folderOptions(lib, skip) {
  const f = (lib || []).filter((x) => x.kind === "folder" && !x.trashed_at);
  const out = [{ value: "", label: "Collection (top level)" }];
  const walk = (parent, depth) => { for (const x of f.filter((y) => (y.folder_id ?? null) === parent && y.id !== skip)) { out.push({ value: x.id, label: "\u2003".repeat(depth) + x.name }); if (depth < 12) walk(x.id, depth + 1); } };
  walk(null, 1);
  return out;
}
const lastFolder = { v: "" };

/** `keep`: pilihan menyimpan salinannya di komputer ini. Tidak ditampilkan kalau tidak diisi, dan `onSave` hanya
    menerimanya kalau diganti di sini. */
export function SaveDialog({ title = "Save question", name: n0, description: d0, folder: f0, keep: k0, onSave, onClose, what = "question" }) {
  const lib = library.use();
  const [name, setName] = useState(n0 || ""), [about, setAbout] = useState(d0 || ""), [folder, setFolder] = useState(f0 ?? lastFolder.v), [keep, setKeep] = useState(!!k0), [start] = useState(!!k0);
  const [busy, setBusy] = useState(false);
  useEffect(() => { if (!lib) loadLibrary().catch(failed); }, []);
  const save = async () => {
    if (!name.trim()) return;
    setBusy(true);
    try { lastFolder.v = folder; await onSave({ name: name.trim(), description: about.trim() || null, folder_id: folder === "" ? null : folder }, keep === start ? undefined : keep); } catch (e) { failed(e); setBusy(false); }
  };
  return html`<${Dialog} title=${title} onClose=${onClose} foot=${html`<${Btn} kind="bare" onClick=${onClose}>Cancel<//><${Btn} kind="main" busy=${busy} disabled=${!name.trim()} onClick=${save}>Save<//>`}>
    <div class="form" onKeyDown=${(e) => e.key === "Enter" && e.target.tagName === "INPUT" && save()}>
      <${Field} label="Name"><${Input} autofocus value=${name} onInput=${setName} /><//>
      <${Field} label="Description"><${Area} value=${about} onInput=${setAbout} placeholder=${`Optional. Describe this ${what} for later.`} /><//>
      <${Field} label="Folder"><${Select} value=${folder} options=${folderOptions(lib)} onChange=${setFolder} /><//>
      ${k0 !== undefined && html`<div class="keep"><${Check} on=${keep} onChange=${setKeep} aria-describedby="keep-why">Keep a copy on this computer<//><p id="keep-why" class="field-hint">${WHY}</p></div>`}
    </div>
  <//>`;
}

export function MoveDialog({ item, onClose }) {
  const lib = library.use();
  const [to, set] = useState(item.folder_id ?? "");
  return html`<${Dialog} title=${`Move "${item.name}"`} width=${400} onClose=${onClose} foot=${html`<${Btn} kind="bare" onClick=${onClose}>Cancel<//><${Btn} kind="main" onClick=${() => tag(item.kind, item.id, { folder_id: to === "" ? null : to }).then(() => { toast("Moved."); onClose(); }, failed)}>Move<//>`}>
    <${Field} label="In folder"><${Select} value=${to} options=${folderOptions(lib, item.kind === "folder" ? item.id : null)} onChange=${set} /><//>
  <//>`;
}

const PARTS = { name: "name", description: "description", data: "data", formulas: "formulas", filters: "filters", summary: "summary", sorting: "sorting", sql: "SQL", variables: "variables", display: "display", clicks: "click actions", titles: "card titles", tabs: "tabs", layout: "layout", text: "text" };
const listed = (l) => (l.length > 1 ? `${l.slice(0, -1).join(", ")} and ${l[l.length - 1]}` : l[0]);
const named = (l) => (l.length > 3 ? `${l.length} cards` : listed(l.map((n) => `"${n}"`)));
/** Satu kalimat tentang apa yang berubah di sebuah versi dibanding versi sebelumnya. */
function told({ changes, added, removed }) {
  if (!changes) return "Oldest version";
  const parts = changes.filter((c) => PARTS[c]).map((c) => PARTS[c]);
  const all = [added.length && `added ${named(added)}`, removed.length && `removed ${named(removed)}`, parts.length && `changed ${listed(parts)}`].filter(Boolean).join("; ");
  return all ? all[0].toUpperCase() + all.slice(1) : "Small changes";
}

/** Daftar versi sebuah pertanyaan atau dashboard. Versi yang dipilih dibuka dulu, belum langsung dikembalikan. */
export function HistoryDialog({ kind, id, onOpen, onClose }) {
  const { data, error, again } = useLoad(() => get(`/api/versions/${kind}/${id}`), [kind, id]);
  const [busy, setBusy] = useState(null);
  const open = async (v) => {
    if (busy !== null) return;
    setBusy(v.id);
    try { await onOpen({ ...(await get(`/api/versions/${kind}/${id}/${v.id}`)), id: v.id }); } catch (e) { failed(e); }
    setBusy(null);
  };
  return html`<${Dialog} title="Version history" sub="Open a version to look at it. Nothing changes until you restore it." width=${520} onClose=${onClose}>
    ${error ? html`<${Problem} error=${error} retry=${again} />` : !data ? html`<${Loading} />` : html`<ol class="versions">${data.map((v, i) => html`<li key=${v.id ?? "now"}>${v.id === null
      ? html`<div class="menu-item"><${Icon} n="check" /><span class="grow">${when(v.at)}<small>${data.length > 1 ? told(v) : "Saved"}</small></span><span class="tag">Current</span></div>`
      : html`<button type="button" class="menu-item" aria-disabled=${busy !== null} onClick=${() => open(v)}><${Icon} n="history" /><span class="grow">${when(v.at)}<small>${v.name !== data[i - 1].name ? `"${v.name}". ` : ""}${told(v)}</small></span>${busy === v.id ? html`<${Spin} size=${14} />` : html`<span class="hint">${ago(v.at)}</span>`}</button>`}</li>`)}</ol>
    ${data.length === 1 && html`<p class="muted">No earlier versions yet. Tilik keeps one each time you save a change, up to 50.</p>`}`}
  <//>`;
}

/** Bilah di atas halaman yang sedang menampilkan versi lama. */
export const OldVersion = ({ at, lost = [], onBack }) => html`<div class="old-v" role="status"><${Icon} n="history" /><span class="grow">Version from <b>${when(at)}</b>.${lost.length > 0 ? ` ${named(lost)} ${lost.length > 1 ? "were" : "was"} deleted, so ${lost.length > 1 ? "they" : "it"} can't come back.` : ""}</span><${Btn} small onClick=${onBack}>Back to current<//></div>`;

export function FolderDialog({ folder, parent, onClose }) {
  const [name, set] = useState(folder?.name || "");
  const save = () => name.trim() && (folder ? put(`/api/folders/${folder.id}`, { name: name.trim(), parent_id: folder.folder_id }) : post("/api/folders", { name: name.trim(), parent_id: parent ?? null })).then(loadLibrary).then(onClose, failed);
  return html`<${Dialog} title=${folder ? "Rename folder" : "New folder"} width=${400} onClose=${onClose} foot=${html`<${Btn} kind="bare" onClick=${onClose}>Cancel<//><${Btn} kind="main" disabled=${!name.trim()} onClick=${save}>Save<//>`}>
    <${Field} label="Name"><${Input} autofocus value=${name} onInput=${set} onKeyDown=${(e) => e.key === "Enter" && save()} /><//><//>`;
}

export async function trashItem(item, after) {
  try {
    await tag(item.kind, item.id, { trashed: true });
    toast(`"${item.name}" moved to trash.`, { action: { label: "Undo", on: () => tag(item.kind, item.id, { trashed: false }).catch(failed) } });
    after?.();
  } catch (e) { failed(e); }
}

/** Tempelkan pertanyaan tersimpan ke dashboard yang ada atau yang baru. */
export function AddToBoard({ card, onClose }) {
  const lib = library.use();
  const boards = (lib || []).filter((x) => x.kind === "board" && !x.trashed_at);
  const [found, setFound] = useState(null);
  const pick = async (id) => {
    try {
      const b = id ? await get(`/api/boards/${id}`) : { name: card.name, description: null, folder_id: card.folder_id ?? null, params: [], tiles: [] };
      const d = { ...b, ...split(b.tiles.map((t, k) => ({ ...t, k }))) };
      if (d.tabs.length) setFound(d); else await add(d);
    } catch (e) { failed(e); }
  };
  const add = async (b, tab) => {
    try {
      const y = b.tiles.filter((t) => t.tab === tab).reduce((m, t) => Math.max(m, t.y + t.h), 0), small = ["number", "trend", "gauge"].includes(card.viz?.type);
      const body = { ...b, tiles: join({ ...b, tiles: [...b.tiles, { tab, kind: "card", card_id: card.id, x: 0, y, w: small ? 6 : 12, h: small ? 4 : 8, opts: {} }] }).map(({ card, k, ...t }) => t) };
      const r = b.id ? await put(`/api/boards/${b.id}`, body) : await post("/api/boards", body);
      loadLibrary().catch(() => {});
      onClose();
      toast(`Already in "${b.name}".`, { action: { label: "Open", on: () => go(`/dashboard/${r.id}${tab ? `?_tab=${encodeURIComponent(tab)}` : ""}`) } });
    } catch (e) { failed(e); }
  };
  if (found) return html`<${Dialog} key="tab" title="Add to which tab?" sub=${found.name} width=${420} class="flush" onClose=${onClose}><${SearchList} groups=${[{ items: found.tabs.map((x) => ({ key: x.id, label: x.text, icon: "tabs" })) }]} placeholder="Search tabs" onPick=${(x) => add(found, x.key)} /><//>`;
  return html`<${Dialog} title="Add to dashboard" width=${420} class="flush" onClose=${onClose}><${SearchList} groups=${[{ items: [{ key: "new", label: "New dashboard", icon: "plus" }] }, { title: "Dashboard", items: boards.map((b) => ({ key: b.id, label: b.name, icon: "board" })) }]} placeholder="Search dashboards" onPick=${(x) => pick(x.key === "new" ? null : x.key)} /><//>`;
}

/** Menu unduh hasil lengkap, bukan hanya yang tampil di layar. */
export function ExportMenu({ body, name, children, class: c }) {
  const [busy, set] = useState(false);
  const run = (format) => async () => {
    set(true);
    try { await download({ ...body(), format, name }); } catch (e) { failed(e); }
    set(false);
  };
  if (busy) return html`<span class="btn bare small"><${Spin} size=${14} /><span>Preparing file</span></span>`;
  return html`<${Menu} class=${c} label="Download" icon="download" items=${[{ title: "Download all rows" }, { label: "Excel (.xlsx)", icon: "sheet", on: run("xlsx") }, { label: "CSV", icon: "text", on: run("csv") }, { label: "JSON", icon: "json", on: run("json") }]}>${children}<//>`;
}

export function SqlDialog({ sql, onClose, onConvert }) {
  return html`<${Dialog} title="SQL that runs" width=${720} onClose=${onClose} foot=${html`<${Btn} icon="copy" onClick=${() => copy(sql).then((ok) => (ok ? toast("SQL copied.") : toast("Copying was not allowed.", { bad: true })))}>Copy<//>${onConvert && html`<${Btn} kind="main" icon="sql" onClick=${onConvert}>Convert to SQL<//>`}`}><pre class="code">${sql}</pre><//>`;
}

/** Semua isi satu baris, lengkap dengan data lain yang merujuk kepadanya. */
export function RecordDialog({ S, table, pk, row, cols, onClose }) {
  const [at, setAt] = useState({ table, pk, row, cols });
  const t = S.byId.get(at.table), key = t?.fields.find((f) => f.semantic === "pk");
  const { data, error } = useLoad(async (signal) => {
    if (!t || !key || at.pk === undefined || at.pk === null) return { cols: at.cols, row: at.row };
    const r = await post("/api/run", { ask: { query: { db: t.db_id, source: { table: t.id }, filters: [{ col: { field: key.id }, op: "=", args: [at.pk] }], limit: 1 } } }, signal);
    if (!r.rows.length) throw new Error("This row can't be found anymore.");
    return { cols: r.cols, row: r.rows[0] };
  }, [at]);
  const inbound = useMemo(() => (key && at.pk !== undefined ? S.tables.flatMap((o) => o.fields.filter((f) => f.fk_field === key.id).map((f) => ({ o, f }))).slice(0, 12) : []), [at]);
  const filterTo = (x) => ({ query: { db: t.db_id, source: { table: x.o.id }, filters: [{ col: { field: x.f.id }, op: "=", args: [at.pk] }] } });
  const { data: counts } = useLoad((signal) => Promise.all(inbound.map((x) => { const a = filterTo(x); a.query.aggs = [{ fn: "count" }]; return post("/api/run", { ask: a }, signal).then((r) => r.rows[0][0], () => null); })), [at]);
  const nameCol = data?.cols.findIndex((c) => c.semantic === "name") ?? -1;
  return html`<${Dialog} title=${nameCol >= 0 && data.row[nameCol] ? String(data.row[nameCol]) : `${t?.label || "Row"}${at.pk !== undefined && at.pk !== null ? ` #${at.pk}` : ""}`} sub=${t?.label} width=${620} onClose=${onClose}>
    ${error ? html`<${Problem} error=${error} />` : !data ? html`<${Loading} />` : html`<dl class="record">${data.cols.map((c, i) => {
      const f = c.field_id && S.fields.get(c.field_id)?.f, to = f?.fk_field && S.fields.get(f.fk_field), v = data.row[i];
      return html`<div key=${c.name}><dt><${Icon} n=${typeIcon(c)} size=${13} />${c.label}</dt><dd>${v === null ? html`<span class="nil">empty</span>` : to && to.f.semantic === "pk" ? html`<button type="button" class="link" onClick=${() => setAt({ table: to.t.id, pk: v })}>${show(v, c)} <span class="muted">in ${to.t.label}</span></button>` : show(v, c)}</dd></div>`;
    })}</dl>
    ${inbound.length > 0 && html`<h4 class="rel-h">Related data</h4><div class="rels">${inbound.map((x, i) => html`<button type="button" class="menu-item" disabled=${counts?.[i] === 0} onClick=${() => { onClose(); go(askUrl(filterTo(x), { type: "table" })); }}><${Icon} n="table" /><span class="grow">${x.o.label}${x.f.label !== `${t.label} ID` ? html`<small>through ${x.f.label}</small>` : ""}</span><b>${counts ? (counts[i] === null ? "?" : num(counts[i])) : "\u2026"}</b></button>`)}</div>`}`}
  <//>`;
}

