// Beranda, koleksi, dan tempat sampah.
import { html, useState, useEffect, useMemo, cls } from "./kit.js";
import { boot, library, loadLibrary, tag, del, schema } from "./api.js";
import { Btn, Icon, Menu, Empty, Loading, Spin, toast, failed, confirm } from "./ui.js";
import { ago, count } from "./format.js";
import { shapeIcon } from "./viz.js";
import { MoveDialog, FolderDialog, trashItem } from "./dialogs.js";
import { useSources, Upload } from "./data.js";
import { go } from "./router.js";

export const itemUrl = (x) => (x.kind === "card" ? `/ask/${x.id}` : x.kind === "board" ? `/dashboard/${x.id}` : `/collection/${x.id}`);
export const itemIcon = (x) => (x.kind === "folder" ? "folder" : x.kind === "board" ? "board" : shapeIcon(x.shape));
const KIND = { card: "Question", board: "Dashboard", folder: "Folder" };

const Tile = ({ x, note }) => html`<a class=${cls("pick", x.kind)} href=${itemUrl(x)}><span class="pick-i"><${Icon} n=${itemIcon(x)} size=${18} /></span><span class="grow"><b>${x.name}</b><small>${note || KIND[x.kind]}</small></span></a>`;

export function HomePage() {
  const lib = library.use(), src = useSources(), making = boot.use()?.preparing;
  const [up, setUp] = useState(false);
  useEffect(() => { loadLibrary().catch(failed); }, []);
  const [ideas, setIdeas] = useState([]);
  const pick = (src || []).filter((s) => s.status === "ready" && s.suggested?.length);
  const key = pick.map((s) => s.id + ":" + s.synced_at).join();
  useEffect(() => {
    // Yang milik pengguna didahulukan daripada data contoh.
    const order = [...pick].sort((a, b) => (a.kind === "sample") - (b.kind === "sample"));
    Promise.all(order.filter((s) => s.kind !== "old_uploads").map((s) => schema(s.id).then((S) => s.suggested.slice(0, 4).map((id) => ({ t: S.byId.get(id), s })).filter((x) => x.t), () => []))).then((r) => setIdeas(r.flat().slice(0, 6)));
  }, [key]);
  if (!lib || !src) return html`<main class="page"><${Loading} /></main>`;
  const live = lib.filter((x) => !x.trashed_at);
  const stars = live.filter((x) => x.starred), seen = live.filter((x) => x.seen_at && x.kind !== "folder").sort((a, b) => (a.seen_at < b.seen_at ? 1 : -1)).slice(0, 8);
  const empty = !src.some((s) => s.status !== "error" && s.tables > 0);
  return html`<main class="page home">
    <section class="start"><h1>What do you want to look at?</h1>
      <div class="starts"><a href="/ask"><${Icon} n="search" size=${20} /><b>Ask a question</b><span>Pick a table, filter, summarize. No SQL needed.</span></a><a href="/sql"><${Icon} n="sql" size=${20} /><b>Write SQL</b><span>With variables you can change.</span></a><a href="/dashboard/new"><${Icon} n="board" size=${20} /><b>Build a dashboard</b><span>Bring several charts together.</span></a><button type="button" onClick=${() => setUp(true)}><${Icon} n="upload" size=${20} /><b>Upload file</b><span>Turn CSV or Excel into tables.</span></button></div></section>
    ${making && html`<p class="making" role="status"><${Spin} />Preparing the sample data. This takes a few seconds.</p>`}
    ${empty && !making && html`<${Empty} icon="database" title="No data yet" action=${html`<a class="btn main" href="/data">Connect database</a>`}>Connect PostgreSQL, MySQL, SQLite, or DuckDB, or upload CSV and Excel files.<//>`}
    ${stars.length > 0 && html`<section><h2 class="sec">Starred</h2><div class="picks">${stars.map((x) => html`<${Tile} key=${x.kind + x.id} x=${x} />`)}</div></section>`}
    ${ideas.length > 0 && html`<section><h2 class="sec">Automatic summaries</h2><p class="muted sec-p">One click makes a dashboard with an overview of the table.</p><div class="picks">${ideas.map(({ t, s }) => html`<a class="pick idea" key=${t.id} href=${`/summary/${t.id}`}><span class="pick-i"><${Icon} n="sparkles" size=${18} /></span><span class="grow"><b>${t.label}</b><small>${t.row_count !== null ? `${count(t.row_count, "row")} \u00b7 ` : ""}${s.name}</small></span></a>`)}</div></section>`}
    ${seen.length > 0 && html`<section><h2 class="sec">Recently opened</h2><div class="picks">${seen.map((x) => html`<${Tile} key=${x.kind + x.id} x=${x} note=${`${KIND[x.kind]} \u00b7 ${ago(x.seen_at)}`} />`)}</div></section>`}
    ${up && html`<${Upload} onClose=${() => setUp(false)} />`}
  </main>`;
}

function useItems() {
  const lib = library.use();
  useEffect(() => { loadLibrary().catch(failed); }, []);
  return lib;
}

export function FolderPage({ id }) {
  const lib = useItems();
  const [q, setQ] = useState(""), [dlg, setDlg] = useState(null);
  const path = useMemo(() => { const out = []; for (let f = lib?.find((x) => x.kind === "folder" && x.id === id), n = 0; f && n < 20; f = lib.find((x) => x.kind === "folder" && x.id === f.folder_id), n++) out.unshift(f); return out; }, [lib, id]);
  if (!lib) return html`<main class="page"><${Loading} /></main>`;
  const me = path[path.length - 1];
  if (id && (!me || me.trashed_at)) return html`<main class="page"><${Empty} icon="folder" title="This folder doesn't exist" action=${html`<a class="btn soft" href="/collection">Open Collection</a>`} /></main>`;
  const w = q.trim().toLowerCase();
  const items = lib.filter((x) => !x.trashed_at && (w ? `${x.name} ${x.description || ""}`.toLowerCase().includes(w) : (x.folder_id ?? null) === (id ?? null)))
    .sort((a, b) => ({ folder: 0, board: 1, card: 2 })[a.kind] - ({ folder: 0, board: 1, card: 2 })[b.kind] || a.name.localeCompare(b.name, "en", { numeric: true }));
  const inside = (f) => lib.filter((x) => !x.trashed_at && x.folder_id === f.id).length;
  const actions = (x) => [{ label: x.starred ? "Remove star" : "Star", icon: "star", on: () => tag(x.kind, x.id, { starred: !x.starred }).catch(failed) }, x.kind === "folder" && { label: "Rename", icon: "pencil", on: () => setDlg({ folder: x }) }, { label: "Move", icon: "folder", on: () => setDlg({ move: x }) }, "-", { label: "Move to trash", icon: "trash", danger: true, on: () => trashItem(x) }];
  return html`<main class="page">
    ${id && html`<nav class="crumbs"><a href="/collection">Collection</a>${path.slice(0, -1).map((f) => html`<${Icon} n="chevRight" size=${13} /><a href=${`/collection/${f.id}`}>${f.name}</a>`)}<${Icon} n="chevRight" size=${13} /></nav>`}
    <header class="page-head"><div class="grow"><h1>${me?.name || "Collection"}</h1>${!id && html`<p class="muted">All saved questions and dashboards.</p>`}</div>
      ${!id && html`<a class="btn bare" href="/trash"><${Icon} n="trash" /><span>Trash</span></a>`}<${Btn} icon="folderPlus" onClick=${() => setDlg({ folder: null, parent: id })}>New folder<//>${id && html`<${Menu} items=${actions(me).map((a) => (a.danger ? { ...a, on: () => trashItem(me, () => go(me.folder_id ? `/collection/${me.folder_id}` : "/collection")) } : a))} />`}</header>
    <div class="searchbar"><${Icon} n="search" /><input value=${q} placeholder="Search the whole collection" aria-label="Search the whole collection" onInput=${(e) => setQ(e.target.value)} /></div>
    ${!items.length ? html`<${Empty} icon=${w ? "search" : "folder"} title=${w ? "No matches" : "Nothing here yet"} action=${!w && html`<a class="btn main" href="/ask">Create a question</a>`}>${!w && "Questions and dashboards you save here will appear in this list."}<//>`
      : html`<ul class="items">${items.map((x) => html`<li key=${x.kind + x.id}><a class="grow" href=${itemUrl(x)}><span class=${cls("item-i", x.kind)}><${Icon} n=${itemIcon(x)} size=${17} /></span><span class="grow"><b>${x.name}</b>${x.description && html`<small>${x.description}</small>`}</span></a>${x.starred && html`<span class="starred" title="Starred"><${Icon} n="star" fill size=${14} /></span>`}<span class="muted n">${x.kind === "folder" ? count(inside(x), "item") : ago(x.updated_at)}</span><${Menu} items=${actions(x)} /></li>`)}</ul>`}
    ${dlg?.move && html`<${MoveDialog} item=${dlg.move} onClose=${() => setDlg(null)} />`}${dlg && "folder" in dlg && html`<${FolderDialog} folder=${dlg.folder} parent=${dlg.parent} onClose=${() => setDlg(null)} />`}
  </main>`;
}

export function TrashPage() {
  const lib = useItems();
  if (!lib) return html`<main class="page"><${Loading} /></main>`;
  const items = lib.filter((x) => x.trashed_at).sort((a, b) => (a.trashed_at < b.trashed_at ? 1 : -1));
  const purge = async (list) => {
    if (!(await confirm({ title: list.length > 1 ? "Empty the trash?" : `Delete "${list[0].name}" forever?`, text: "Deleted items can't be restored.", yes: "Delete forever", danger: true }))) return;
    try { for (const x of list) await del(`/api/library/${x.kind}/${x.id}`); } catch (e) { failed(e); }
    loadLibrary().catch(failed);
  };
  return html`<main class="page"><nav class="crumbs"><a href="/collection">Collection</a><${Icon} n="chevRight" size=${13} /></nav>
    <header class="page-head"><div class="grow"><h1>Trash</h1><p class="muted">You can restore items at any time until they are deleted forever.</p></div>${items.length > 0 && html`<${Btn} kind="danger" icon="trash" onClick=${() => purge(items)}>Empty trash<//>`}</header>
    ${!items.length ? html`<${Empty} icon="trash" title="The trash is empty" />` : html`<ul class="items">${items.map((x) => html`<li key=${x.kind + x.id}><span class=${cls("item-i", x.kind)}><${Icon} n=${itemIcon(x)} size=${17} /></span><span class="grow"><b>${x.name}</b><small>${KIND[x.kind]}, trashed ${ago(x.trashed_at)}</small></span><${Btn} small icon="restore" onClick=${() => tag(x.kind, x.id, { trashed: false }).then(() => toast(`"${x.name}" restored.`), failed)}>Restore<//><${Btn} small kind="bare" icon="trash" aria-label="Delete forever" title="Delete forever" onClick=${() => purge([x])} /></li>`)}</ul>`}
  </main>`;
}
