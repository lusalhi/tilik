// Halaman pertanyaan: susun di kiri, hasilnya langsung terlihat di kanan.
import { html, useState, useEffect, useRef, useLoad, useLatest, useKey, clone, same, cls } from "./kit.js";
import { get, post, put, schema, withCards, sources, loadSources, loadLibrary, tag, library } from "./api.js";
import { Btn, Icon, Spin, Menu, MenuList, Pop, Seg, Rename, Problem, Gone, Loading, Empty, toast, failed, confirm } from "./ui.js";
import { num, count, show, isNum, isTime } from "./format.js";
import { copy } from "./window.js";
import { copyImage, picked } from "./picture.js";
import { Viz, VizPanel, autoShape, blocked, usedColors, forgetColors } from "./viz.js";
import { Recipe, SourcePicker, useTypes } from "./recipe.js";
import { SqlPane, SchemaTree, CardTree, VarPanel } from "./sql.js";
import { ColumnPicker, FilterEditor } from "./filters.js";
import { Param, varParam } from "./params.js";
import { SaveDialog, MoveDialog, AddToBoard, ExportMenu, SqlDialog, RecordDialog, HistoryDialog, OldVersion, trashItem } from "./dialogs.js";
import { autoTitle, tidy, drills, pin, groupFor, askUrl, pack, unpack, newQuery, grouped, sameRef, columnsOf, findCol, filterText } from "./model.js";
import { useCopy, keepCopy, dropCopy, askCopy, useRenewed, OwnCopy } from "./copies.js";
import { UsedCopies } from "./files.js";
import { go, rewrite, unsaved } from "./router.js";

const mem = { get: (k, d) => { try { return JSON.parse(localStorage.getItem("tilik." + k)) ?? d; } catch { return d; } }, set: (k, v) => { try { localStorage.setItem("tilik." + k, JSON.stringify(v)); } catch { /* penyimpanan browser dimatikan */ } } };
export { mem };

/** Pembuka: muat pertanyaan tersimpan atau isi sementara dari alamat. */
export function AskPage({ id, hash, sql, db }) {
  // Isi halaman yang diganti dari dalam: membuka versi lama, atau kembali dari sana.
  const [turn, setTurn] = useState(null);
  const load = useLoad(async () => {
    const list = sources.get() || (await loadSources());
    let card = null, start = null;
    if (id) card = await get(`/api/cards/${id}`);
    if (hash) try { start = unpack(hash); } catch { toast("This question's address is broken, so you're starting over.", { bad: true }); }
    if (!card && !start && sql) {
      const pick = Number(db) || mem.get("db", 0);
      const s = list.find((x) => x.id === pick) || list[0];
      if (!s) return { none: true };
      start = { ask: { native: { db: s.id, sql: "", vars: {} } }, viz: {} };
    }
    return { card, start };
  }, [id]);
  if (load.error?.status === 404) return html`<${Gone} what="Question" />`;
  if (load.error) return html`<main class="page"><${Problem} error=${load.error} retry=${load.again} /></main>`;
  if (!load.data) return html`<main class="page"><${Loading} /></main>`;
  if (load.data.none) return html`<main class="page"><${Empty} icon="database" title="No database yet" action=${html`<a class="btn main" href="/data">Open Data</a>`}>Connect a database or upload a file first.<//></main>`;
  if (!load.data.card && !load.data.start) return html`<main class="page narrow"><h1>New question</h1><p class="muted lead">Pick the data you want to look at. It can be a table or the result of another question.</p><div class="panel flush tall"><${SourcePicker} onPick=${(v) => go(askUrl({ query: newQuery(v.db, v.source) }), { replace: true })} /></div>
    <p class="center"><a class="link" href="/sql"><${Icon} n="sql" size=${15} />Write SQL instead</a></p></main>`;
  return html`<${AskView} key=${turn?.n || 0} card=${load.data.card} start=${load.data.start} ...${turn} onTurn=${(t) => setTurn({ ...t, n: (turn?.n || 0) + 1 })} />`;
}

/** `version` adalah versi lama yang sedang dilihat, dan `back` isi halaman sebelum versi itu dibuka. */
function AskView({ card: first, start, version, back, onTurn }) {
  const [card, setCard] = useState(first);
  const [ask, setAsk0] = useState(() => start?.ask || first.ask);
  const [viz, setViz] = useState(() => start?.viz || first?.viz || {});
  const [vars, setVars] = useState(() => start?.vars || {});
  const [S, setS] = useState(null);
  const [bad, setBad] = useState(null);
  const [r, setR] = useState({ res: null, busy: false, error: null });
  const [dlg, setDlg] = useState(null);
  const [old, setOld] = useState(version);
  const [menu, setMenu] = useState(null);
  const [side, setSide] = useState(() => mem.get("side", true));
  const [panel, setPanel] = useState(false);
  const [peek, setPeek] = useState(false);
  const [tab, setTab] = useState("table");
  // Pertanyaan tersimpan yang dipakai di dalam SQL.
  const [used, setUsed] = useState([]);
  const past = useRef([]);
  const stop = useRef(null), editor = useRef(null), ran = useRef(null);
  const native = !!ask.native, q = ask.query, dbId = (ask.native || ask.query).db;
  const types = useTypes(q);
  const changed = card ? !!old || !same(tidy(ask), tidy(card.ask)) || !same(viz, card.viz || {}) : true;
  // Versi lama yang hanya dilihat boleh ditinggalkan tanpa ditanya.
  const intact = old && same(tidy(ask), tidy(old.ask)) && same(viz, old.viz || {});
  const looking = intact && !back.changed;
  // Isian yang diubah selama melihat versi lama ikut dibawa kembali, seperti filter di dashboard.
  const [arrived] = useState(vars);
  const home = back && { ...back, vars: { ...back.vars } };
  for (const [k, v] of Object.entries(home?.ask.native?.vars || {})) if (ask.native?.vars?.[k]?.type === v.type && !same(vars[k], arrived[k])) {
    if (vars[k] === undefined) delete home.vars[k]; else home.vars[k] = vars[k];
  }
  // Warna versi lama jangan sampai tertinggal di ingatan dan terpakai oleh isi yang sekarang.
  useEffect(() => () => { if (version) forgetColors(first.id); }, []);

  useEffect(() => {
    let on = true;
    setBad(null);
    schema(dbId).then((s) => withCards(s, ask)).then((s) => on && setS({ ...s }), (e) => on && setBad(e));
    mem.set("db", dbId);
    return () => { on = false; };
  }, [dbId, q?.source.card, JSON.stringify(q?.joins?.map((j) => j.source))]);

  const setAsk = (next, keepViz) => {
    past.current.push({ ask, viz });
    if (past.current.length > 60) past.current.shift();
    setAsk0(next);
    if (!keepViz) setViz((v) => {
      // Pilihan sumbu dan warna lama tidak berlaku untuk kolom yang sudah berubah.
      const { x, y, by, colors, ...rest } = v;
      return rest;
    });
  };
  const setQ = (nq, fresh) => {
    const shape = (x) => JSON.stringify([x.aggs?.length || 0, (x.groups || []).map((g) => [g.col, g.bucket?.includes("_of_")])]);
    const swap = fresh || shape(nq) !== shape(q);
    setAsk({ query: nq }, !swap);
    if (swap && viz.type) setViz((v) => { const { type, x, y, by, ...rest } = v; return fresh ? {} : rest; });
  };
  const undo = () => { const p = past.current.pop(); if (p) { setAsk0(p.ask); setViz(p.viz); } };

  const run = useLatest(async () => {
    stop.current?.abort();
    const c = (stop.current = new AbortController());
    const body = { ask: tidy(ask), vars };
    setR((o) => ({ ...o, busy: true, error: null, since: Date.now() }));
    try {
      const res = await post("/api/run", body, c.signal);
      if (c.signal.aborted) return;
      ran.current = JSON.stringify(tidy(ask));
      setR({ res, busy: false, error: null });
    } catch (e) {
      if (!c.signal.aborted) setR((o) => ({ res: native ? null : o.res, busy: false, error: e }));
    }
  });
  const halt = () => { stop.current?.abort(); setR((o) => ({ ...o, busy: false })); };
  useEffect(() => () => stop.current?.abort(), []);
  // Pertanyaan visual jalan sendiri. SQL hanya jalan kalau diminta, kecuali yang sudah tersimpan.
  const key = q ? JSON.stringify(tidy(ask)) : "";
  useEffect(() => { if (q && S) { const t = setTimeout(run, ran.current ? 90 : 0); return () => clearTimeout(t); } }, [key, !!S]);
  useEffect(() => { if (native && (card || start?.run) && ask.native.sql.trim()) run(); }, []);
  const once = useRef(false), result = useRef(null);
  useEffect(() => { if (native && once.current) run(); once.current = true; }, [JSON.stringify(vars)]);

  // Alamat ikut berubah supaya hasilnya tidak hilang saat halaman dimuat ulang. Versi lama yang hanya dilihat
  // tidak ikut ditulis: memuat ulang mengembalikan isi sebelum versi itu dibuka.
  useEffect(() => {
    const at = intact ? home : { ask, viz, vars, changed };
    const body = pack({ ask: tidy(at.ask), viz: at.viz, ...(Object.keys(at.vars).length ? { vars: at.vars } : {}) });
    const base = card ? `/ask/${card.id}` : native ? "/sql" : "/ask/new";
    if (card ? at.changed : true) rewrite(base + "#" + body);
    else rewrite(base);
  }, [JSON.stringify(ask), JSON.stringify(viz), JSON.stringify(vars), card?.id, !!old]);
  useEffect(() => {
    unsaved.check = () => (card ? changed && !looking : native && ask.native.sql.trim().length > 40 && !start?.run);
    return () => { unsaved.check = null; };
  });
  useKey((e) => (e.ctrlKey || e.metaKey) && e.key === "s", () => save());
  useKey((e) => (e.ctrlKey || e.metaKey) && !e.shiftKey && e.key === "z" && !/INPUT|TEXTAREA/.test(document.activeElement?.tagName) && !document.activeElement?.closest?.(".cm-editor"), undo, []);
  const own = useCopy(card), local = S?.source.kind === "uploads";
  useRenewed(r.res?.copies, run);
  useEffect(() => { document.title = `${card?.name || "New question"} \u00b7 Tilik`; }, [card?.name]);

  const title = card?.name || (S ? autoTitle(ask, S, types) : "\u2026");
  const cols = () => (r.res && ran.current === JSON.stringify(tidy(ask)) ? r.res.cols : old && same(tidy(ask), tidy(old.ask)) ? old.cols || [] : same(tidy(ask), card && tidy(card.ask)) ? card.cols : []);
  const store = async (meta, id, keep) => {
    let c = cols();
    if (native && !c.length) c = await post("/api/run", { ask: tidy(ask), vars }).then((x) => x.cols, () => []);
    const body = { name: card?.name, description: card?.description, folder_id: card?.folder_id, ...meta, ask: tidy(ask), viz: { ...viz, ...(viz.type ? {} : r.res ? { type: autoShape(r.res) } : {}), ...usedColors(card?.id) }, cols: c };
    const x = id ? await put(`/api/cards/${id}`, body) : await post("/api/cards", body);
    loadLibrary().catch(() => {});
    const fresh = await get(`/api/cards/${x.id}`);
    S.cards.delete(x.id);
    if (!id) forgetColors(undefined);
    setCard(fresh); setAsk0(fresh.ask); setViz(fresh.viz); setOld(null);
    past.current = [];
    setDlg(null);
    if (keep) keepCopy(fresh);
    toast(id && old ? "Version restored." : id ? "Changes saved." : `"${fresh.name}" saved.`, !id ? { action: { label: "Add to dashboard", on: () => setDlg("board") } } : {});
  };
  const save = useLatest(() => { if (!S || (native && !ask.native.sql.trim())) return; if (!card) setDlg("save"); else if (changed) store(old ? { name: old.name, description: old.description } : {}, card.id).catch(failed); });
  const mayLeave = async () => !old || intact || (await confirm({ title: "Discard changes?", text: "Your changes to this version will be lost.", yes: "Discard changes", danger: true }));
  const openVersion = async (v) => {
    // Versi yang database atau pertanyaan asalnya sudah tidak ada akan gagal di sini, sebelum halamannya diganti.
    try { await withCards(await schema((v.ask.native || v.ask.query).db), v.ask); } catch (e) { throw e.status === 404 ? new Error("This version can't be opened because the data it uses was deleted.") : e; }
    if (!(await mayLeave())) return;
    forgetColors(card.id);
    onTurn({ card, start: { ask: v.ask, viz: v.viz || {} }, version: v, back: old ? home : { ask, viz, vars, changed } });
  };
  const leaveVersion = async () => { if (await mayLeave()) onTurn({ card, start: home }); };
  const meta = (patch) => put(`/api/cards/${card.id}`, { ...card, ...patch }).then(() => { setCard({ ...card, ...patch }); loadLibrary(); }, failed);
  const showSql = () => post("/api/sql", { ask: tidy(ask), vars }).then((x) => setDlg({ sql: x.sql }), failed);

  if (bad) return html`<main class="page"><${Problem} error=${bad} /></main>`;
  if (!S) return html`<main class="page"><${Loading} /></main>`;

  // Klik di grafik dan tabel
  const agg = q && grouped(q);
  const drill = q ? (e) => setMenu({ ...e, kind: "drill" }) : undefined;
  const headMenu = (c, el) => setMenu({ kind: "head", el, c });
  const onCell = (e) => (agg ? setMenu({ kind: "drill", dims: r.res.cols.map((c, i) => ({ col: c, value: e.row[i] })).filter((d) => d.col.role === "dim"), metric: e.col.role === "metric" ? e.col : null, value: e.value, x: e.x, y: e.y }) : setMenu({ kind: "cell", ...e }));
  const pkAt = r.res?.cols.findIndex((c) => c.semantic === "pk" && !c.r?.join && !c.r?.via) ?? -1;
  const openRow = !agg && q ? (row) => setDlg({ row, pk: pkAt >= 0 ? row[pkAt] : undefined }) : undefined;
  const addFilter = (f) => setQ({ ...clone(q), filters: [...(q.filters || []), f] });
  const sortBy = (c, desc) => {
    // Kolom pembanding diurutkan lewat hitungan pemiliknya.
    const own = c.of ? r.res.cols.findIndex((o) => o.name === c.of) : -1, nG = q.groups?.length || 0;
    if (own >= 0) return setQ({ ...clone(q), sort: [{ agg: own - nG, part: c.role, desc }] });
    const i = r.res.cols.indexOf(c);
    setQ({ ...clone(q), sort: [agg ? (i < nG ? { group: i, desc } : { agg: i - nG, desc }) : { col: c.r, desc }] });
  };
  const sortOf = (c, i) => {
    const nG = q?.groups?.length || 0, s = (q?.sort || []).find((x) => (agg ? (x.group !== undefined ? x.group === i : c.of ? x.part === c.role && r.res.cols[x.agg + nG]?.name === c.of : !x.part && x.agg === i - nG) : sameRef(x.col, c.r)));
    return s ? (s.desc ? "desc" : "asc") : null;
  };
  const type = r.res && (viz.type && !blocked(viz.type, r.res) ? viz.type : autoShape(r.res));
  const shot = () => copyImage({ from: result.current, title, note: q ? (q.filters || []).map((f) => filterText(f, columnsOf(q, S, types))).join("  \u00b7  ") : picked(result.current.parentElement) });
  const params = native ? Object.entries(ask.native.vars || {}).map(([k, v]) => ({ ...varParam(k, v, S), value: vars[k] ?? v.default })) : [];

  return html`<div class=${cls("ask", side && "with-side", panel && "with-panel", old && "with-old")}>
    <div class="ask-head">
      <${Btn} kind="bare" icon="panel" aria-label=${side ? "Hide left panel" : "Show left panel"} aria-pressed=${side} onClick=${() => { mem.set("side", !side); setSide(!side); }} />
      <div class="grow ask-title">${old ? html`<h1>${old.name}</h1>` : card ? html`<${Rename} value=${card.name} onSave=${(name) => meta({ name })} />` : html`<h1>${title}</h1>`}${card && !old && changed && html`<span class="tag">Edited</span>`}${(old || card)?.description && html`<p class="muted">${(old || card).description}</p>`}</div>
      ${past.current.length > 0 && html`<${Btn} kind="bare" icon="undo" aria-label="Undo" title="Undo (Ctrl+Z)" onClick=${undo} />`}
      ${card && html`<${Btn} kind="bare" class=${isStar(card.id) && "starred"} aria-label="Star" aria-pressed=${isStar(card.id)} onClick=${() => tag("card", card.id, { starred: !isStar(card.id) }).then(() => setCard({ ...card }), failed)}><${Icon} n="star" fill=${isStar(card.id)} /><//>`}
      <${Menu} items=${[
        card && { label: "Add to dashboard", icon: "board", on: () => setDlg("board") }, card && { label: "Save as new", icon: "copy", on: () => setDlg("save") }, card && !old && { label: "Edit details", icon: "pencil", on: () => setDlg("about") }, card && { label: "Move", icon: "folder", on: () => setDlg("move") },
        card && !old && !local && !own && { label: "Keep a copy on this computer", icon: "copy", on: () => askCopy(card) },
        card && { label: "Version history", icon: "history", on: () => setDlg("history") },
        card && changed && !old && { label: "Revert to saved", icon: "restore", on: () => { setAsk0(card.ask); setViz(card.viz || {}); past.current = []; if (native) setTimeout(run); } },
        q ? { label: "View SQL", icon: "sql", on: showSql } : used.length > 0 && { label: "View full SQL", icon: "sql", on: showSql }, card && "-", card && { label: "Move to trash", icon: "trash", danger: true, on: () => trashItem({ kind: "card", id: card.id, name: card.name }, () => { unsaved.check = null; go("/collection", { force: true }); }) },
      ]} />
      <${Btn} kind=${changed ? "main" : "soft"} icon="save" disabled=${!!card && !changed || (native && !ask.native.sql.trim())} onClick=${save}>${old ? "Restore" : "Save"}<//>
    </div>
    ${old && html`<${OldVersion} at=${old.at} onBack=${leaveVersion} />`}
    ${side && html`<aside class="ask-side">${q ? html`<${Recipe} q=${q} S=${S} types=${types} setQ=${setQ} cardId=${card?.id} />` : html`<div class="sidetabs"><${Seg} label="Panel" value=${tab} options=${[{ value: "table", label: "Tables" }, { value: "card", label: "Questions" }, { value: "var", label: `Variables${params.length ? ` (${params.length})` : ""}` }]} onChange=${setTab} /></div>
      ${tab === "table" ? html`<${SchemaTree} S=${S} insert=${(t) => editor.current?.insert(t)} />` : tab === "card" ? html`<${CardTree} S=${S} n=${ask.native} used=${used} except=${card?.id} editor=${editor} />` : html`<${VarPanel} n=${ask.native} S=${S} onChange=${(v) => setAsk({ native: { ...ask.native, vars: v } }, true)} />`}`}</aside>`}
    <section class="ask-main">
      ${native && html`<${SqlPane} n=${ask.native} S=${S} handle=${editor} used=${used} setUsed=${setUsed} except=${card?.id} busy=${r.busy} onRun=${run} onStop=${halt} setN=${(f) => setAsk0((a) => ({ native: f(a.native) }))} />`}
      ${params.length > 0 && html`<div class="params">${params.map((p) => html`<${Param} key=${p.id} p=${p} value=${p.value} onChange=${(v) => setVars((o) => { const n = { ...o }; if (v === undefined) delete n[p.id]; else n[p.id] = v; return n; })} />`)}</div>`}
      <div class=${cls("result", r.busy && r.res && "stale")} ref=${result}>
        ${r.error ? html`<${Problem} error=${r.error} retry=${run} />` : !r.res ? (r.busy ? html`<${Loading} text="Running\u2026" />` : html`<${Empty} icon="play" title="Not run yet">Write SQL above, then press Run or Ctrl+Enter.<//>`)
          : html`<${Viz} res=${r.res} viz=${peek ? { formats: viz.formats, type: "table", widths: viz.widths } : viz} ask=${tidy(ask)} id=${card?.id} onDrill=${drill} setViz=${setViz} table=${q ? { onHead: headMenu, onCell, onRow: openRow, sort: sortOf } : {}} />`}
        ${r.busy && r.res && html`<${Slow} onStop=${halt} />`}
      </div>
      <div class="ask-foot">
        ${type && type !== "table" && html`<${Seg} label="Result view" value=${peek ? "table" : "chart"} options=${[{ value: "chart", icon: "bar", title: "Chart" }, { value: "table", icon: "table", title: "Table" }]} onChange=${(v) => setPeek(v === "table")} />`}
        <${Btn} small icon="sliders" kind=${panel ? "main" : "soft"} aria-pressed=${panel} disabled=${!r.res} onClick=${() => setPanel(!panel)}>Display<//>
        <span class="grow"></span>
        ${own && !old ? html`<${OwnCopy} card=${card} c=${own} source=${S.source.name} />` : r.res?.copies && !r.error && html`<${UsedCopies} used=${r.res.copies} />`}
        ${r.res && !r.error && html`<span class="muted stat">${r.res.truncated ? `First ${num(r.res.limit)} rows` : count(r.res.rows.length, "row")}<i>\u00b7</i>${r.res.ms < 1000 ? `${r.res.ms} ms` : `${num(r.res.ms / 1000, { max: 1 })} s`}</span><${Btn} small kind="bare" icon="image" aria-label="Copy as image" title="Copy as image" onClick=${shot} /><${ExportMenu} body=${() => ({ ask: tidy(ask), vars })} name=${title} />`}
      </div>
    </section>
    ${panel && r.res && html`<aside class="ask-panel"><header><h2>Display</h2><${Btn} kind="bare" icon="x" aria-label="Close" onClick=${() => setPanel(false)} /></header><${VizPanel} res=${r.res} viz=${viz} ask=${tidy(ask)} id=${card?.id} setViz=${(v) => { setPeek(false); past.current.push({ ask, viz }); setViz(v); }} /></aside>`}

    ${menu && html`<${Pop} at=${menu.el || { x: menu.x, y: menu.y }} width=${270} onClose=${() => setMenu(null)}>
      ${menu.kind === "drill" ? html`<${DrillMenu} m=${menu} ask=${ask} S=${S} types=${types} close=${() => setMenu(null)} addFilter=${addFilter} />`
        : menu.kind === "cell" ? html`<${CellMenu} m=${menu} S=${S} close=${() => setMenu(null)} addFilter=${addFilter} open=${setDlg} />`
        : html`<${HeadMenu} c=${menu.c} q=${q} S=${S} types=${types} agg=${agg} viz=${viz} setViz=${setViz} close=${() => setMenu(null)} addFilter=${addFilter} sortBy=${sortBy} setQ=${setQ} />`}<//>`}
    ${dlg === "save" && html`<${SaveDialog} name=${card ? `${card.name} (copy)` : title} description=${card?.description} folder=${card?.folder_id ?? undefined} keep=${local ? undefined : false} onClose=${() => setDlg(null)} onSave=${(m, keep) => store(m, undefined, keep)} />`}
    ${dlg === "about" && html`<${SaveDialog} title="Name and description" name=${card.name} description=${card.description} folder=${card.folder_id ?? ""} keep=${local && !own ? undefined : !!own} onClose=${() => setDlg(null)} onSave=${async (m, keep) => { await meta(m); setDlg(null); if (keep !== undefined) (keep ? keepCopy : dropCopy)({ ...card, ...m }); }} />`}
    ${dlg === "move" && html`<${MoveDialog} item=${{ kind: "card", ...card }} onClose=${() => setDlg(null)} />`}
    ${dlg === "history" && html`<${HistoryDialog} kind="card" id=${card.id} onOpen=${openVersion} onClose=${() => setDlg(null)} />`}
    ${dlg === "board" && html`<${AddToBoard} card=${card} onClose=${() => setDlg(null)} />`}
    ${dlg?.sql && html`<${SqlDialog} sql=${dlg.sql} onClose=${() => setDlg(null)} onConvert=${q && (() => go("/sql#" + pack({ ask: { native: { db: q.db, sql: dlg.sql, vars: {} } }, viz: { ...viz, x: undefined, y: undefined, by: undefined }, run: true }), { force: !card }))} />`}
    ${dlg?.row && html`<${RecordDialog} S=${S} table=${dlg.table ?? q.source.table} pk=${dlg.pk} row=${dlg.row} cols=${dlg.cols || r.res.cols} onClose=${() => setDlg(null)} />`}
  </div>`;
}
const isStar = (id) => !!library.get()?.some((x) => x.kind === "card" && x.id === id && x.starred);

/** Baru muncul kalau kuerinya memang lama. */
function Slow({ onStop }) {
  const [on, set] = useState(false);
  useEffect(() => { const t = setTimeout(() => set(true), 700); return () => clearTimeout(t); }, []);
  return on && html`<div class="slow"><${Spin} /><span>Running\u2026</span><${Btn} small onClick=${onStop}>Stop<//></div>`;
}

export function DrillMenu({ m, ask, S, types, close, addFilter, more = [] }) {
  const [split, setSplit] = useState(null);
  const items = drills(ask, m.dims, S, types);
  if (split) return html`<div class="pop-head"><button type="button" class="link" onClick=${() => setSplit(null)}><${Icon} n="chevLeft" size=${14} />Back</button><b>Split by</b></div><${ColumnPicker} groups=${split.groups} onPick=${(i) => {
    const n = split.split();
    const g = groupFor(i);
    // Kelompok yang nilainya sudah dikunci tidak perlu ikut lagi.
    n.groups = [g, ...(n.groups || []).filter((x) => !m.dims.some((d) => sameRef(d.col.r, x.col)))];
    n.sort = i.ty === "text" || i.ty === "bool" ? [{ agg: 0, desc: true }] : [];
    close();
    go(askUrl({ query: n }), { force: true });
  }} />`;
  const label = m.dims.map((d) => (d.value === null ? "(empty)" : show(d.value, d.col))).join(", ");
  return html`<div class="pop-head tight"><b>${label}</b>${m.metric && m.value !== undefined && html`<span>${m.metric.label}: ${show(m.value, m.metric)}</span>`}</div>
    <${MenuList} onClose=${() => {}} items=${[
      ...more, more.length > 0 && "-", ...items.map((x) => ({ label: x.label, icon: x.icon, on: () => (x.split ? setSplit(x) : (close(), go(askUrl(x.ask, x.viz), { force: true }))) })), addFilter && "-",
      ...(addFilter ? m.dims.filter((d) => d.col.r).flatMap((d) => { const t = d.value === null ? "(empty)" : show(d.value, d.col), p = pin(d.col, d.value); return [{ label: `Only ${t}`, icon: "filter", on: () => { close(); addFilter(p); } }, p.op === "=" && { label: `Exclude ${t}`, icon: "eyeOff", on: () => { close(); addFilter({ ...p, op: "!=" }); } }]; }) : []),
    ]} />`;
}

function CellMenu({ m, S, close, addFilter, open }) {
  const { col: c, value: v } = m, ref = c.r, f = c.field_id && S.fields.get(c.field_id)?.f;
  const to = f?.fk_field && S.fields.get(f.fk_field);
  const cmp = (op, label, icon) => ({ label, icon, on: () => addFilter(isTime(c.ty) ? { col: ref, op, args: [String(v).slice(0, 10)] } : { col: ref, op, args: [v] }) });
  const t = v === null ? "empty" : show(v, c), cut = t.length > 28 ? t.slice(0, 27) + "\u2026" : t;
  return html`<div class="pop-head tight"><span>${c.label}</span><b>${cut}</b></div><${MenuList} onClose=${close} items=${[
    to && v !== null && { label: `Open in ${to.t.label}`, icon: "expand", on: () => open({ row: null, table: to.t.id, pk: v }) },
    f?.semantic === "pk" && !ref.via && !ref.join && { label: "View row details", icon: "expand", on: () => open({ row: m.row, pk: v }) }, (to || f?.semantic === "pk") && v !== null && "-",
    v === null ? { label: "Only empty", icon: "filter", on: () => addFilter({ col: ref, op: "is_null", args: [] }) } : { label: isTime(c.ty) ? `Only ${show(String(v).slice(0, 10), { ty: "date" })}` : `Only ${cut}`, icon: "filter", on: () => addFilter(isTime(c.ty) ? { col: ref, op: "on", args: [String(v).slice(0, 10)] } : pin(c, v)) },
    v === null ? { label: "Only filled", icon: "filter", on: () => addFilter({ col: ref, op: "not_null", args: [] }) } : !isTime(c.ty) && { label: `Exclude ${cut}`, icon: "eyeOff", on: () => addFilter({ col: ref, op: "!=", args: [v] }) },
    v !== null && isNum(c.ty) && !["pk", "fk"].includes(c.semantic) && cmp(">=", `${cut} or more`, "arrowUp"), v !== null && isNum(c.ty) && !["pk", "fk"].includes(c.semantic) && cmp("<=", `${cut} or less`, "arrowDown"),
    v !== null && isTime(c.ty) && cmp("after", "After this date", "arrowUp"), v !== null && isTime(c.ty) && cmp("before", "Before this date", "arrowDown"),
    "-", { label: "Copy value", icon: "copy", on: () => copy(v === null ? "" : String(v)).then((ok) => ok && toast("Copied.")) },
  ]} />`;
}

function HeadMenu({ c, q, S, types, agg, viz, setViz, close, addFilter, sortBy, setQ }) {
  const [edit, set] = useState(false);
  const groups = columnsOf(q, S, types), item = c.r && findCol(groups, c.r);
  if (edit) return html`<div class="pop-head"><b>${c.label}</b></div><${FilterEditor} item=${item} onSave=${(f) => { close(); addFilter({ col: c.r, ...f }); }} />`;
  const sum = (fn) => () => setQ({ ...clone(q), columns: undefined, sort: [], limit: undefined, aggs: [{ fn, col: c.r }] });
  return html`<${MenuList} onClose=${() => {}} items=${[
    { title: c.label },
    { label: isTime(c.ty) ? "Oldest first" : isNum(c.ty) ? "Smallest first" : "A to Z", icon: "arrowUp", on: () => { close(); sortBy(c, false); } }, { label: isTime(c.ty) ? "Newest first" : isNum(c.ty) ? "Largest first" : "Z to A", icon: "arrowDown", on: () => { close(); sortBy(c, true); } },
    item && { label: "Filter this column\u2026", icon: "filter", on: () => set(true) }, !agg && c.r && "-",
    !agg && c.r && { label: "Count rows per value", icon: "group", on: () => { close(); const g = groupFor(item || { ref: c.r, ty: c.ty }); setQ({ ...clone(q), columns: undefined, limit: undefined, aggs: [{ fn: "count" }], groups: [g], sort: g.bucket || g.bin ? [] : [{ agg: 0, desc: true }] }); } },
    !agg && isNum(c.ty) && !["pk", "fk"].includes(c.semantic) && { label: "Sum", icon: "sigma", on: () => { close(); sum("sum")(); } }, !agg && isNum(c.ty) && !["pk", "fk"].includes(c.semantic) && { label: "Average", icon: "trend", on: () => { close(); sum("avg")(); } }, !agg && c.r && { label: "Count distinct values", icon: "layers", on: () => { close(); sum("distinct")(); } },
    "-", { label: "Hide column", icon: "eyeOff", on: () => { close(); setViz({ ...viz, hide: [...(viz.hide || []), c.name] }); } },
  ]} />`;
}
