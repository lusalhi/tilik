// Kerangka aplikasi: bilah atas, pencarian, dan pilihan halaman.
import { html, render, useState, useEffect, useKey } from "./kit.js";
import { boot, loadBoot, offline, sources, loadSources, library, loadLibrary, schema, dropSchema, get } from "./api.js";
import { Icon, Menu, Confirms, Toasts, Dialog, SearchList, Problem, Loading, Empty } from "./ui.js";
import { useWhere, go } from "./router.js";
import { HomePage, FolderPage, TrashPage, itemUrl, itemIcon } from "./home.js";
import { DataPage, SourcePage, TablePage, Upload } from "./data.js";
import { AskPage } from "./ask.js";
import { BoardPage, NewBoard, InsightPage } from "./board.js";
import { SettingsPage } from "./settings.js";
import { askUrl, newQuery } from "./model.js";
import { FolderDialog } from "./dialogs.js";
import { inWindow, tooOld, openInBrowser } from "./window.js";

const Logo = () => html`<svg width="26" height="26" viewBox="0 0 32 32" aria-hidden="true"><rect width="32" height="32" rx="9" fill="var(--brand)" /><path d="M4.5 16C7.6 10.6 11.5 8 16 8s8.4 2.6 11.5 8c-3.1 5.4-7 8-11.5 8S7.6 21.4 4.5 16Z" fill="none" stroke="var(--on-brand)" stroke-width="2.2" stroke-linejoin="round" /><path d="M12.3 19.2v-3M16 19.2v-6.4" stroke="var(--on-brand)" stroke-width="2.4" stroke-linecap="round" /><path d="M19.7 19.2v-4.6" stroke="var(--accent)" stroke-width="2.4" stroke-linecap="round" /></svg>`;

const ROUTES = [
  [/^\/$/, () => html`<${HomePage} />`, "Home"],
  [/^\/data$/, () => html`<${DataPage} />`, "Data"], [/^\/data\/(\d+)$/, (m) => html`<${SourcePage} id=${+m[1]} />`, "Data"], [/^\/table\/(\d+)$/, (m) => html`<${TablePage} key=${m[1]} id=${+m[1]} />`, "Data"],
  [/^\/collection(?:\/(\d+))?$/, (m) => html`<${FolderPage} id=${m[1] ? +m[1] : null} />`, "Collection"], [/^\/trash$/, () => html`<${TrashPage} />`, "Collection"],
  [/^\/ask$/, () => html`<${AskPage} />`], [/^\/ask\/new$/, (m, w) => html`<${AskPage} key=${w.key} hash=${w.hash} />`], [/^\/ask\/(\d+)$/, (m, w) => html`<${AskPage} key=${w.key} id=${+m[1]} hash=${w.hash} />`],
  [/^\/sql$/, (m, w) => html`<${AskPage} key=${w.key} hash=${w.hash} db=${w.query.get("db")} sql />`],
  [/^\/dashboard\/new$/, (m, w) => html`<${NewBoard} key=${w.key} />`], [/^\/dashboard\/(\d+)$/, (m, w) => html`<${BoardPage} key=${w.key} id=${+m[1]} query=${w.query} />`], [/^\/summary\/(\d+)$/, (m, w) => html`<${InsightPage} key=${w.key} table=${+m[1]} query=${w.query} />`],
  [/^\/settings$/, () => html`<${SettingsPage} />`],
];
const TITLES = { "/": "Tilik", "/data": "Data", "/collection": "Collection", "/trash": "Trash", "/settings": "Settings" };

/** Pencarian cepat ke semua yang ada: tabel, pertanyaan, dashboard, dan halaman. */
function Finder({ onClose }) {
  const lib = library.use(), src = sources.use();
  const [tables, setTables] = useState([]);
  useEffect(() => { if (!lib) loadLibrary().catch(() => {}); (src ? Promise.resolve(src) : loadSources()).then((l) => Promise.all(l.map((s) => schema(s.id).then((S) => S.tables.filter((t) => !t.hidden).map((t) => ({ t, s })), () => [])))).then((r) => setTables(r.flat()), () => {}); }, []);
  const live = (lib || []).filter((x) => !x.trashed_at);
  const page = (label, url, icon) => ({ key: url, label, icon, url });
  const items = (kind) => live.filter((x) => x.kind === kind).sort((a, b) => ((a.seen_at || "") < (b.seen_at || "") ? 1 : -1)).map((x) => ({ key: kind + x.id, label: x.name, find: x.description, icon: itemIcon(x), url: itemUrl(x) }));
  const groups = [{ title: "Dashboards", items: items("board") }, { title: "Questions", items: items("card") }, { title: "Folders", items: items("folder") }, { title: "Tables", items: tables.map(({ t, s }) => ({ key: "t" + t.id, label: t.label, find: t.name, hint: s.name, icon: "table", url: askUrl({ query: newQuery(t.db_id, { table: t.id }) }) })) },
    { title: "Pages", items: [page("New question", "/ask", "plus"), page("New SQL", "/sql", "sql"), page("New dashboard", "/dashboard/new", "board"), page("Data", "/data", "database"), page("Collection", "/collection", "folder"), page("Trash", "/trash", "trash"), page("Settings", "/settings", "settings")] }];
  return html`<${Dialog} title="Search" class="finder" width=${600} onClose=${onClose}><${SearchList} groups=${groups} placeholder="Search tables, questions, or dashboards" onPick=${(x) => { onClose(); go(x.url); }} /><//>`;
}

function Bar({ at, find, open }) {
  return html`<header class="bar">
    ${inWindow && html`<span class="turns"><button type="button" class="btn bare small square" aria-label="Back" title="Back" onClick=${() => history.back()}><${Icon} n="chevLeft" /></button><button type="button" class="btn bare small square" aria-label="Forward" title="Forward" onClick=${() => history.forward()}><${Icon} n="chevRight" /></button></span>`}
    <a class="brand" href="/" aria-label="Tilik, go to home"><${Logo} /><b>Tilik</b></a>
    <nav aria-label="Main menu">${[["Home", "/", "home"], ["Data", "/data", "database"], ["Collection", "/collection", "folder"]].map(([l, u, i]) => html`<a key=${u} href=${u} aria-label=${l} class=${at === l && "on"} aria-current=${at === l ? "page" : undefined}><${Icon} n=${i} /><span>${l}</span></a>`)}</nav>
    <button type="button" class="finder-b" aria-label="Search" onClick=${find}><${Icon} n="search" /><span>Search</span><kbd>${/Mac/.test(navigator.platform) ? "\u2318K" : "Ctrl K"}</kbd></button>
    <span class="grow"></span>
    <${Menu} class="btn main" items=${[{ label: "Question", icon: "search", on: () => go("/ask") }, { label: "SQL", icon: "sql", on: () => go("/sql") }, { label: "Dashboard", icon: "board", on: () => go("/dashboard/new") }, "-", { label: "Folder", icon: "folderPlus", on: () => open("folder") }, { label: "Upload file", icon: "upload", on: () => open("upload") }]}><${Icon} n="plus" /><span>New</span><//>
    <a class="btn bare square" href="/settings" aria-label="Settings" title="Settings"><${Icon} n="settings" /></a>
  </header>`;
}

/** Muncul kalau mesin Tilik berhenti, lalu hilang sendiri begitu jalan lagi. */
function Offline() {
  const off = offline.use();
  useEffect(() => { if (!off || off === "quit") return; const t = setInterval(() => get("/api/boot").then(() => offline.set(false), () => {}), 2500); return () => clearInterval(t); }, [off]);
  return off && html`<div class="offline"><div><span class="empty-i"><${Icon} n="power" size=${22} /></span><h2>${off === "quit" ? "Tilik is closed" : "Tilik stopped"}</h2><p>${off === "quit" ? "You can close this tab. Double-click Tilik to open it again." : "Open Tilik again and this page will reconnect by itself. Your unsaved work is still here."}</p></div></div>`;
}

/** Mesin web di sistem ini terlalu tua untuk menampilkan Tilik dengan benar. */
const TooOld = () => html`<main class="page"><h1>This computer's web engine is too old</h1>
  <p>Tilik draws its window with the web engine that comes with your system. Install the latest system updates${/Mac/.test(navigator.platform) ? " (Safari 16.2 or newer)" : ""}, or use Tilik in your browser.</p>
  ${inWindow && html`<p><button type="button" class="btn main" onClick=${openInBrowser}>Open in browser</button></p>`}</main>`;

function App() {
  const b = boot.use(), w = useWhere();
  const [bad, setBad] = useState(null), [find, setFind] = useState(false), [dlg, setDlg] = useState(null);
  useEffect(() => { loadBoot().catch(setBad); loadLibrary().catch(() => {}); }, []);
  useKey((e) => (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k", () => setFind(true));
  // Pembukaan pertama: tunggu data contoh selesai dibuat, lalu segarkan daftarnya.
  useEffect(() => {
    if (!b?.preparing) return;
    const t = setInterval(async () => {
      const v = await get("/api/boot").catch(() => null);
      if (!v || v.preparing) return;
      clearInterval(t);
      dropSchema();
      await Promise.all([loadSources(), loadLibrary()]).catch(() => {});
      loadBoot(v);
    }, 400);
    return () => clearInterval(t);
  }, [b?.preparing]);
  const hit = ROUTES.map(([re, f, tab]) => { const m = re.exec(w.path); return m && { m, f, tab }; }).find(Boolean);
  useEffect(() => { const t = TITLES[w.path]; if (t) document.title = t === "Tilik" ? t : `${t} \u00b7 Tilik`; }, [w.path]);
  if (bad && !b) return html`<main class="page"><${Problem} error=${bad} retry=${() => location.reload()} /></main><${Offline} />`;
  if (!b) return html`<main class="page"><${Loading} /></main>`;
  return html`<${Bar} at=${hit?.tab} find=${() => setFind(true)} open=${setDlg} />
    ${hit ? hit.f(hit.m, w) : html`<main class="page"><${Empty} icon="search" title="This page doesn't exist" action=${html`<a class="btn main" href="/">Go to home</a>`} /></main>`}
    ${find && html`<${Finder} onClose=${() => setFind(false)} />`}${dlg === "folder" && html`<${FolderDialog} onClose=${() => setDlg(null)} />`}${dlg === "upload" && html`<${Upload} onClose=${() => setDlg(null)} />`}
    <${Confirms} /><${Toasts} /><${Offline} />`;
}

// Tunggu huruf termuat dulu, karena lebar kolom dan label grafik dihitung dari ukuran hurufnya.
const fonts = document.fonts ? Promise.all(["450 13px", "650 13px"].map((f) => document.fonts.load(`${f} "Plus Jakarta Sans"`))).catch(() => {}) : null;
Promise.race([fonts, new Promise((r) => setTimeout(r, 1200))]).then(() => render(html`<${tooOld ? TooOld : App} />`, document.getElementById("app")));

