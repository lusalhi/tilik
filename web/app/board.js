// Halaman dashboard: melihat, menyaring, dan menyusun.
import { html, memo, useSize, useState, useEffect, useLayoutEffect, useMemo, useRef, useLoad, useLatest, useKey, clone, same, cls } from "./kit.js";
import { get, post, put, lastResult, schema, withCards, loadLibrary, library, tag } from "./api.js";
import { download } from "./window.js";
import { copyImage, picked } from "./picture.js";
import { Btn, Icon, Spin, Menu, MenuList, Drop, Pop, Rename, Problem, Gone, Loading, Empty, Dialog, Field, Input, Area, Select, Check, SearchList, toast, failed, confirm } from "./ui.js";
import { isNum, isTime, iso, ago, when, count } from "./format.js";
import { Viz, shapeIcon, shapeOf, isKpi } from "./viz.js";
import { ColumnPicker, hasList, loadValues } from "./filters.js";
import { Param, filled } from "./params.js";
import { DrillMenu } from "./ask.js";
import { SaveDialog, MoveDialog, SqlDialog, HistoryDialog, OldVersion, trashItem } from "./dialogs.js";
import { columnsOf, refLabel, sameRef, meet, askUrl, pack, pin, tidy, BUCKETS } from "./model.js";
import { Grid, settle, room, split, join, nextTab } from "./layout.js";
import { JumpDialog, goalOf, jumpUrl } from "./jump.js";
import { UsedCopies, keepCopy, useRenewed, ageOf, isOld } from "./copies.js";
import { go, rewrite, unsaved } from "./router.js";

let serial = 0;
/** Isian dari alamat. Bentuk yang tidak dikenal diabaikan supaya dashboard tetap terbuka. */
function fromUrl(p, raw) {
  let v;
  try { v = JSON.parse(raw); } catch { v = raw; }
  if (v === null || v === "") return undefined;
  if (p.type === "unit") return typeof v === "string" ? v : undefined;
  if (typeof v === "object" && !Array.isArray(v)) return typeof v.op === "string" ? { op: v.op, args: Array.isArray(v.args) ? v.args : [] } : undefined;
  if (p.type === "date") return /^\d{4}-\d\d-\d\d$/.test(v) ? { op: "on", args: [v] } : undefined;
  return { op: "=", args: [].concat(v) };
}
const withKeys = (b) => ({ ...b, params: b.params || [], ...split(b.tiles.map((t) => ({ ...t, opts: t.opts || {}, k: t.k || `k${++serial}` }))) });
/** Ganti beberapa kotak tanpa mengubah urutan yang lain. */
const swap = (d, list) => ({ ...d, tiles: d.tiles.map((t) => list.find((n) => n.k === t.k) || t) });
/** Lepas satu kotak dari tabnya, lalu rapikan yang tersisa di sana. */
const without = (d, k) => {
  const t = d.tiles.find((x) => x.k === k), rest = d.tiles.filter((x) => x.k !== k);
  return swap({ ...d, tiles: rest }, settle(rest.filter((x) => x.tab === t.tab)));
};

export function BoardPage({ id, query }) {
  // Isi halaman yang diganti dari dalam: membuka versi lama, atau kembali dari sana.
  const [turn, setTurn] = useState(null);
  const { data, error, again } = useLoad(async () => withKeys(await get(`/api/boards/${id}`)), [id]);
  if (error?.status === 404) return html`<${Gone} what="Dashboard" />`;
  if (error) return html`<main class="page"><${Problem} error=${error} retry=${again} /></main>`;
  if (!data) return html`<main class="page"><${Loading} /></main>`;
  return html`<${BoardView} key=${`${id}/${turn?.n || 0}`} first=${data} query=${query} ...${turn} onTurn=${(t) => setTurn({ ...t, n: (turn?.n || 0) + 1 })} />`;
}
export function NewBoard() {
  return html`<${BoardView} first=${withKeys({ name: "New dashboard", description: null, folder_id: null, params: [], tiles: [] })} query=${new URLSearchParams()} fresh />`;
}
/** Ringkasan otomatis satu tabel, belum disimpan. */
export function InsightPage({ table, query }) {
  const { data, error, again } = useLoad(async () => {
    const d = await get(`/api/tables/${table}/insight`);
    const maps = d.when ? { waktu: { col: { field: d.when } } } : {};
    return withKeys({ ...d, folder_id: null, tiles: d.tiles.map((t) => (t.kind === "card" ? { ...t, opts: { ...t.opts, maps } } : t)) });
  }, [table]);
  if (error?.status === 404) return html`<${Gone} what="Table" />`;
  if (error) return html`<main class="page"><${Problem} error=${error} retry=${again} /></main>`;
  if (!data) return html`<main class="page"><${Loading} text="Reading the table\u2026" /></main>`;
  return html`<${BoardView} key=${"r" + table} first=${data} query=${query} insight=${table} />`;
}

const cardDb = (c) => (c.ask.query || c.ask.native).db;
const homeOf = (schemas, field) => [...schemas.values()].find((s) => s.fields.has(field));
/** Lepas satu filter dari daftar yang menyempitkan filter lain. */
const unlink = ({ by, ...p }, id) => { const left = by?.filter((x) => x !== id); return left?.length ? { ...p, by: left } : p; };

/** Tebak kolom yang disaring untuk sebuah kartu. */
function guess(p, card, S) {
  if (p.type === "unit" || !S) return undefined;
  const n = card.ask.native;
  if (n) {
    const vs = Object.entries(n.vars || {});
    const at = (v) => v.type === "field" && S.fields.get(v.field)?.f;
    const x = vs.find(([, v]) => p.field && v.type === "field" && v.field === p.field) || vs.find(([, v]) => p.type === "date" && at(v) && (isTime(at(v).ty) || at(v).coerce)) || vs.find(([k, v]) => p.type !== "date" && v.type !== "date" && [k, v.label || k].some((s) => s.toLowerCase() === p.name.toLowerCase()));
    return x && { var: x[0] };
  }
  const q = card.ask.query, groups = columnsOf(q, S), all = groups.flatMap((g) => g.items);
  if (p.field) {
    const x = all.find((i) => i.ref.field === p.field && !i.ref.via) || all.find((i) => i.ref.field === p.field);
    return x && { col: x.ref };
  }
  if (p.type === "date") {
    const g = (q.groups || []).find((x) => x.bucket);
    const x = g ? { ref: g.col } : groups[0]?.items.find((i) => isTime(i.ty)) || groups.filter((x) => !x.linked).flatMap((x) => x.items).find((i) => isTime(i.ty));
    return x && { col: x.ref };
  }
  return undefined;
}

/** Saringan dashboard yang berlaku untuk satu kartu. */
function applied(t, params, values) {
  const out = { filters: [], vars: {}, missed: [] };
  if (t.kind !== "card") return out;
  for (const p of params) {
    const v = values[p.id];
    if (!filled(v)) continue;
    if (p.type === "unit") { if ((t.card.ask.query?.groups || []).some((g) => g.bucket && !g.bucket.includes("_of_"))) out.unit = v; continue; }
    const m = t.opts.maps?.[p.id];
    if (m?.col) out.filters.push({ col: m.col, op: v.op, args: v.args });
    else if (m?.var) {
      const d = t.card.ask.native?.vars?.[m.var];
      if (d?.type === "field") out.vars[m.var] = v;
      else if (v.args?.length && typeof v.args[0] !== "object") out.vars[m.var] = v.args.length === 1 ? v.args[0] : v.args;
    } else out.missed.push(p.name);
  }
  return out;
}
const merged = (ask, x) => {
  if (!ask.query) return ask;
  const q = clone(ask.query);
  if (x.filters.length) q.filters = [...(q.filters || []), ...x.filters];
  if (x.unit) for (const g of q.groups || []) if (g.bucket && !g.bucket.includes("_of_")) g.bucket = x.unit;
  return { query: q };
};

/** `version` adalah versi lama yang sedang dilihat. Isinya jadi suntingan yang belum disimpan. */
function BoardView({ first, query, fresh, insight, version, onTurn }) {
  const [board, setBoard] = useState(first);
  const [old, setOld] = useState(() => version && withKeys({ ...clone(first), name: version.name, description: version.description, params: version.params, tiles: version.tiles }));
  const [draft, setDraft] = useState(fresh ? clone(first) : old ? clone(old) : null);
  const [schemas, setSchemas] = useState(null);
  const [bad, setBad] = useState(null);
  const [tick, setTick] = useState(0);
  const [every, setEvery] = useState(0);
  const [full, setFull] = useState(false);
  const [dlg, setDlg] = useState(null);
  const [busy, setBusy] = useState(false);
  const b = draft || board, edit = !!draft;
  const [values, setValues] = useState(() => {
    const v = {};
    for (const p of (old || first).params) {
      const raw = query.get(p.id);
      if (raw !== null) v[p.id] = fromUrl(p, raw);
      else if (p.default !== undefined) v[p.id] = p.default;
    }
    return v;
  });
  const [arrived] = useState(values);
  // Garis bawah di depan dipakai supaya tidak pernah sama dengan nama filter.
  const [at, setAt] = useState(() => query.get("_tab"));
  const [naming, setNaming] = useState(null);
  const tab = b.tabs.find((x) => x.id === at) || b.tabs[0];
  const here = tab ? b.tiles.filter((t) => t.tab === tab.id) : b.tiles;
  // Hasil tiap kartu diingat, supaya pindah tab tidak menjalankan semuanya lagi.
  const kept = useRef(new Map());
  const [live] = useState(tally);
  const dbs = [...new Set(b.tiles.filter((t) => t.card).map((t) => cardDb(t.card)))].sort().join();
  const srcs = b.tiles.map((t) => t.card?.ask.query?.source.card || "").join();
  useEffect(() => {
    let on = true;
    Promise.all(dbs.split(",").filter(Boolean).map((d) => schema(Number(d)))).then(async (list) => {
      const m = new Map(list.map((s) => [s.source.id, s]));
      await Promise.all(b.tiles.filter((t) => t.card && m.has(cardDb(t.card))).map((t) => withCards(m.get(cardDb(t.card)), t.card.ask).catch(() => {})));
      if (on) setSchemas(m);
    }).catch((e) => on && setBad(e));
    return () => { on = false; };
  }, [dbs, srcs]);

  const path = insight ? `/summary/${insight}` : board.id ? `/dashboard/${board.id}` : "/dashboard/new";
  useEffect(() => {
    const u = new URLSearchParams();
    for (const p of b.params) if (filled(values[p.id]) ? !same(values[p.id], p.default) : p.default !== undefined) u.set(p.id, JSON.stringify(values[p.id] ?? null));
    if (tab && tab !== b.tabs[0]) u.set("_tab", tab.id);
    rewrite(path + (u.size ? "?" + u : ""));
  }, [JSON.stringify(values), path, tab?.id, b.tabs[0]?.id]);
  useEffect(() => { document.title = `${b.name} \u00b7 Tilik`; }, [b.name]);
  useEffect(() => { if (!every) return; const t = setInterval(() => setTick((n) => n + 1), every * 60e3); return () => clearInterval(t); }, [every]);
  useEffect(() => { document.documentElement.classList.toggle("full", full); return () => document.documentElement.classList.remove("full"); }, [full]);
  useKey((e) => e.key === "Escape" && !document.querySelector("dialog[open],.pop"), () => setFull(false), []);
  useKey((e) => (e.ctrlKey || e.metaKey) && e.key === "s", () => edit && saveRef(), []);
  const changed = edit && !same(strip(draft), strip(board));
  // Versi lama yang hanya dilihat boleh ditinggalkan tanpa ditanya.
  const looking = old && same(strip(draft), strip(old));
  useEffect(() => { unsaved.check = () => changed && !looking; return () => { unsaved.check = null; }; });

  const setValue = useLatest((id, v) => setValues((o) => { const n = { ...o }; if (filled(v)) n[id] = v; else delete n[id]; return n; }));
  const change = (patch) => setDraft((d) => ({ ...d, ...patch }));
  const setTile = (k, f) => setDraft((d) => ({ ...d, tiles: d.tiles.map((t) => (t.k === k ? f(t) : t)) }));
  const add = (t, w, h) => setDraft((d) => {
    // Tabnya bisa saja sudah dihapus selama kartunya dimuat.
    const to = (d.tabs.find((x) => x.id === tab?.id) || d.tabs[0])?.id;
    const n = { opts: {}, card_id: null, ...t, ...room(d.tiles.filter((x) => x.tab === to), w, h), tab: to, k: `k${++serial}` };
    if (n.card) n.opts = { ...n.opts, maps: Object.fromEntries(d.params.map((p) => [p.id, guess(p, n.card, schemas?.get(cardDb(n.card)))]).filter(([, m]) => m)) };
    setTimeout(() => document.querySelector(".grid .tile:last-child")?.scrollIntoView({ block: "nearest", behavior: "smooth" }), 60);
    return { ...d, tiles: [...d.tiles, n] };
  });
  const addCard = async (id) => {
    try {
      const c = await get(`/api/cards/${id}`), s = await withCards(await schema(cardDb(c)), c.ask);
      setSchemas((m) => new Map(m).set(s.source.id, s));
      const small = ["number", "trend", "gauge"].includes(c.viz?.type);
      add({ kind: "card", card_id: c.id, card: c }, small ? 6 : 12, small ? 4 : 8);
    } catch (e) { failed(e); }
  };
  const openTab = (id) => {
    setAt(id);
    // Kepala halaman selalu terlihat, jadi isi tab yang baru dimulai dari atas. Di layar HP tabnya ikut tergulung, jadi tidak perlu.
    if (page.current?.querySelector(".board-head").offsetHeight) scrollTo(0, 0);
  };
  const addTab = () => {
    // Kartu yang sudah ada jadi isi tab pertama.
    const had = b.tabs.length ? b.tabs : [{ id: "t1", text: "Tab 1" }], id = nextTab(had);
    setDraft((d) => ({ ...d, tabs: [...had, { id, text: `Tab ${had.length + 1}` }], tiles: d.tabs.length ? d.tiles : d.tiles.map((t) => ({ ...t, tab: "t1" })) }));
    openTab(id);
    setNaming(id);
  };
  const dropTab = async (x) => {
    if (b.tiles.some((t) => t.tab === x.id) && !(await confirm({ title: `Delete "${x.text}"?`, text: "Everything on this tab is removed from the dashboard. The questions themselves stay in your collection.", yes: "Delete tab", danger: true }))) return;
    const i = b.tabs.indexOf(x);
    openTab((b.tabs[i + 1] || b.tabs[i - 1]).id);
    setDraft((d) => {
      const tabs = d.tabs.filter((o) => o.id !== x.id), tiles = d.tiles.filter((t) => t.tab !== x.id);
      // Tab yang tinggal satu tidak ada gunanya, jadi dashboard kembali jadi satu halaman.
      return tabs.length > 1 ? { ...d, tabs, tiles } : { ...d, tabs: [], tiles: tiles.map(({ tab, ...t }) => t) };
    });
  };
  const shiftTab = (x, by) => setDraft((d) => {
    const tabs = d.tabs.filter((o) => o.id !== x.id);
    tabs.splice(d.tabs.findIndex((o) => o.id === x.id) + by, 0, x);
    return { ...d, tabs };
  });
  const toTab = (k, to) => {
    setDraft((d) => {
      const t = d.tiles.find((x) => x.k === k), left = without(d, k);
      return { ...d, tiles: d.tiles.map((o) => (o.k === k ? { ...t, ...room(d.tiles.filter((x) => x.tab === to.id), t.w, t.h), tab: to.id } : left.tiles.find((x) => x.k === o.k))) };
    });
    toast(`Moved to "${to.text}".`, { action: { label: "Open tab", on: () => openTab(to.id) } });
  };
  const addParam = (p) => {
    let id = p.name.toLowerCase().normalize("NFKD").replace(/[^a-z0-9]+/g, "_").replace(/^_|_$/g, "") || "filter", n = 2;
    while (b.params.some((x) => x.id === id)) id = `${id.replace(/_\d+$/, "")}_${n++}`;
    const np = { ...p, id };
    setDraft((d) => ({ ...d, params: [...d.params, np], tiles: d.tiles.map((t) => { const m = t.card && guess(np, t.card, schemas.get(cardDb(t.card))); return m ? { ...t, opts: { ...t.opts, maps: { ...t.opts.maps, [id]: m } } } : t; }) }));
    setDlg({ param: id });
  };
  const save = async (meta) => {
    setBusy(true);
    try {
      const src = { ...b, ...meta };
      const body = { name: src.name, description: src.description || null, folder_id: src.folder_id ?? null, params: src.params, tiles: join(src).map(({ k, card, id, ...t }) => (t.kind === "card" && !t.card_id ? { ...t, card: { name: card.name, description: card.description ?? null, ask: card.ask, viz: { ...card.viz, colors: card.viz.colors } } } : t)) };
      if (insight) body.folder_id = (await post("/api/folders", { name: src.name, parent_id: body.folder_id })).id;
      const r = board.id ? await put(`/api/boards/${board.id}`, body) : await post("/api/boards", body);
      loadLibrary().catch(() => {});
      unsaved.check = null;
      if (!board.id) { toast("Dashboard saved."); return go(`/dashboard/${r.id}`, { force: true, replace: true }); }
      kept.current.clear();
      setBoard(withKeys(await get(`/api/boards/${r.id}`)));
      setDraft(null);
      setOld(null);
      toast(old ? "Version restored." : "Changes saved.");
    } catch (e) { failed(e); }
    setBusy(false);
  };
  const saveRef = useLatest(() => (board.id ? changed && save({}) : setDlg("save")));
  const cancel = async () => {
    if (changed && !looking && !(await confirm({ title: "Discard changes?", text: "Your recent layout and settings changes will be lost.", yes: "Discard changes", danger: true }))) return;
    if (fresh) { unsaved.check = null; return go("/", { force: true }); }
    if (old) {
      // Filter yang diubah selama melihat versi lama ikut dibawa kembali. Yang lain tetap seperti sebelumnya.
      const q = new URLSearchParams(query);
      for (const p of b.params) if (!same(values[p.id], arrived[p.id])) q.set(p.id, JSON.stringify(values[p.id] ?? null));
      if (tab) q.set("_tab", tab.id);
      return onTurn({ first: board, query: q });
    }
    setDraft(null);
  };
  const star = !!library.use()?.some((x) => x.kind === "board" && x.id === board.id && x.starred);
  const cards = b.tiles.filter((t) => t.kind === "card");
  const page = useRef(null);
  // Tabel dan relasi yang sudah dipakai kartu, supaya filter yang saling terhubung ikut jalan yang sama.
  const like = useMemo(() => ({ tables: new Set(cards.flatMap((t) => { const q = t.card.ask.query; return q ? [q.source, ...(q.joins || []).map((j) => j.source)].map((s) => s.table) : []; })), vias: new Set(cards.flatMap((t) => Object.values(t.opts.maps || {}).map((m) => m.col?.via))) }), [b.tiles]);
  // Syarat dari filter lain yang menyempitkan pilihan tiap filter: {names, from}.
  const within = useMemo(() => {
    const out = {};
    for (const p of schemas ? b.params : []) {
      const by = b.params.filter((x) => p.by?.includes(x.id) && filled(values[x.id])), S = by.length && homeOf(schemas, p.field);
      const at = S && meet(S, [p.field, ...by.map((x) => x.field)], like);
      if (at) out[p.id] = { names: by.map((x) => x.name), from: { table: at.table, joins: at.joins, col: at.cols[0], filters: by.map((x, i) => ({ col: at.cols[i + 1], op: values[x.id].op, args: values[x.id].args })) } };
    }
    return out;
  }, [b.params, values, schemas, like]);
  // Pilihan yang tidak cocok lagi dilepas begitu filter yang menyempitkannya diganti. Yang dibawa saat dashboard dibuka dibiarkan.
  const last = useRef(null);
  useEffect(() => {
    if (!schemas) return;
    const was = last.current;
    last.current = within;
    for (const p of was ? b.params : []) {
      const w = within[p.id], v = values[p.id];
      if (!w || v?.op !== "=" || same(w.from, was[p.id]?.from)) continue;
      loadValues(p.field, "", { ...w.from, filters: [...w.from.filters, { col: w.from.col, op: "=", args: v.args }] }).then((r) => {
        // Database yang tidak membedakan huruf besar bisa menjawab dengan tulisan yang sedikit lain dari pilihannya.
        const low = (x) => String(x).toLowerCase(), args = v.args.map(String), loose = new Set(r.values.filter((x) => !args.includes(String(x))).map(low)), have = new Set(r.values.map(String));
        if (!r.more) keepOnly(p, w, v, v.args.filter((x) => have.has(String(x)) || loose.has(low(x))));
      }, () => {});
    }
  }, [within]);
  const keepOnly = useLatest((p, w, v, left) => {
    // Jawabannya bisa datang setelah pilihannya diganti lagi, atau setelah halamannya ditinggalkan.
    if (!page.current || left.length === v.args.length || !same(values[p.id], v) || !same(within[p.id]?.from, w.from)) return;
    const gone = v.args.filter((x) => !left.includes(x)), names = new Intl.ListFormat("en").format(w.names);
    setValue(p.id, left.length ? { ...v, args: left } : undefined);
    toast(gone.length > 1 ? `Removed ${gone.length} choices from ${p.name} that don't match ${names}.` : `Removed "${gone[0]}" from ${p.name} because it doesn't match ${names}.`);
  });
  const shot = () => copyImage({ from: page.current.querySelector(":scope > .grid"), title: tab ? `${b.name} \u00b7 ${tab.text}` : b.name, note: picked(page.current), page: true });

  const panel = tab && { id: "tab-page", role: "tabpanel", "aria-labelledby": `tab-${tab.id}` };

  if (bad) return html`<main class="page"><${Problem} error=${bad} /></main>`;
  if (!schemas) return html`<main class="page"><${Loading} /></main>`;
  const paramCol = (p) => { if (p.type === "number") return { ty: "float", ref: {}, field: null }; const x = p.field && [...schemas.values()].map((s) => s.fields.get(p.field)).find(Boolean); return x ? { ty: x.f.coerce ? "datetime" : x.f.ty, semantic: x.f.semantic, field: x.f, ref: {} } : undefined; };

  return html`<main class=${cls("board", edit && "editing")} ref=${page}>
    <header class="board-head">
      <div class="grow">${edit ? html`<${Rename} value=${b.name} onSave=${(name) => change({ name })} />` : html`<h1>${b.name}</h1>`}<${Updates} live=${live} tiles=${here} page=${page} /></div>
      ${b.params.length > 0 && html`<div class="params">${b.params.map((p) => {
        const gear = edit && html`<button type="button" class="chip-x" title="Edit filter" aria-label=${`Edit ${p.name}`} onClick=${() => setDlg({ param: p.id })}><${Icon} n="sliders" size=${13} /></button>`;
        if (p.type === "unit") return html`<span key=${p.id} class=${cls("param", values[p.id] && "set")}><${Drop} class="param-b" panel=${(close) => html`<${MenuList} onClose=${close} items=${[["", "Card default"], ...BUCKETS.filter(([k]) => !["minute", "hour"].includes(k))].map(([k, l]) => ({ label: l, checked: (values[p.id] || "") === k, on: () => setValue(p.id, k || undefined) }))} />`}><span class="param-n">${p.name}</span>${values[p.id] && html`<b>${BUCKETS.find((x) => x[0] === values[p.id])?.[1].toLowerCase()}</b>`}<${Icon} n="chevDown" size=${13} /><//>${gear}</span>`;
        return html`<${Param} key=${p.id} p=${{ ...p, col: paramCol(p), within: within[p.id] }} value=${values[p.id]} onChange=${(v) => setValue(p.id, v)} extra=${gear} />`;
      })}${!edit && b.params.some((p) => !same(values[p.id], p.default)) && html`<button type="button" class="link" onClick=${() => setValues(Object.fromEntries(b.params.filter((p) => p.default !== undefined).map((p) => [p.id, p.default])))}>Reset</button>`}</div>`}
      <div class="acts">${edit ? html`${!old && html`<${Btn} kind="bare" onClick=${cancel}>Cancel<//>`}<${Btn} kind="main" icon="save" busy=${busy} disabled=${!!board.id && !changed} onClick=${saveRef}>${old ? "Restore" : "Save"}<//>`
        : insight ? html`<${Btn} icon="refresh" kind="bare" aria-label="Refresh" onClick=${() => setTick(tick + 1)} /><${Btn} icon="image" kind="bare" aria-label="Copy as image" title="Copy as image" disabled=${!here.length} onClick=${shot} /><${Btn} icon="pencil" onClick=${() => setDraft(clone(board))}>Edit<//><${Btn} kind="main" icon="save" onClick=${() => setDlg("save")}>Save dashboard<//>`
        : html`<${Btn} kind="bare" icon="refresh" aria-label="Refresh all" title="Refresh all" onClick=${() => setTick(tick + 1)} />
          <${Btn} kind="bare" class=${star && "starred"} aria-label="Star" aria-pressed=${star} onClick=${() => tag("board", board.id, { starred: !star }).catch(failed)}><${Icon} n="star" fill=${star} /><//>
          <${Btn} kind="bare" icon=${full ? "shrink" : "expand"} aria-label=${full ? "Exit full screen" : "Full screen"} title=${full ? "Exit full screen" : "Full screen"} onClick=${() => setFull(!full)} />
          <${Menu} items=${[
            { label: "Copy as image", icon: "image", disabled: !here.length, on: shot }, "-",
            { title: "Auto-refresh" }, ...[[0, "Off"], [1, "Every minute"], [5, "Every 5 minutes"], [15, "Every 15 minutes"], [60, "Every hour"]].map(([n, label]) => ({ label, checked: every === n, on: () => setEvery(n) })), "-",
            { label: "Edit details", icon: "pencil", on: () => setDlg("about") }, { label: "Duplicate", icon: "copy", on: () => post("/api/boards", { ...strip(board), name: `${board.name} (copy)`, tiles: join(board).map(({ k, id, card, ...t }) => t) }).then((r) => { loadLibrary(); go(`/dashboard/${r.id}`); toast("Copy created."); }, failed) },
            { label: "Move", icon: "folder", on: () => setDlg("move") }, { label: "Version history", icon: "history", on: () => setDlg("history") }, "-", { label: "Move to trash", icon: "trash", danger: true, on: () => trashItem({ kind: "board", id: board.id, name: board.name }, () => go("/collection", { force: true })) },
          ]} />
          <${Btn} icon="pencil" onClick=${() => setDraft(clone(board))}>Edit<//>`}</div>
      ${tab && html`<${Tabs} tabs=${b.tabs} at=${tab.id} edit=${edit} naming=${naming} onOpen=${openTab} onNaming=${setNaming} onName=${(id, text) => setDraft((d) => ({ ...d, tabs: d.tabs.map((x) => (x.id === id ? { ...x, text } : x)) }))} onShift=${shiftTab} onDrop=${dropTab} />`}
    </header>
    ${old && html`<${OldVersion} at=${version.at} lost=${version.lost} onBack=${cancel} />`}
    ${b.description && html`<p class="muted about">${b.description}</p>`}
    ${edit && html`<div class="toolbar"><${Drop} class="btn soft small" width=${340} panel=${(close) => html`<${CardPicker} onPick=${(id) => { close(); addCard(id); }} />`}><${Icon} n="plus" size=${14} /><span>Card</span><//>
      <${Btn} small icon="heading" onClick=${() => add({ kind: "heading", opts: { text: "Section heading" } }, 24, 1)}>Heading<//><${Btn} small icon="text" onClick=${() => add({ kind: "text", opts: { text: "" } }, 8, 4)}>Text<//>
      <${Drop} class="btn soft small" width=${320} disabled=${!cards.length} panel=${(close) => html`<${NewParam} cards=${cards} schemas=${schemas} close=${close} onAdd=${addParam} />`}><${Icon} n="filter" size=${14} /><span>Filter</span><//><${Btn} small icon="tabs" onClick=${addTab}>Tab<//>
      <span class="muted">Drag a card's title to move it, or its corner to resize it.</span></div>`}
    ${!here.length ? html`<div ...${panel}><${Empty} icon="board" title=${tab ? "This tab is empty" : "This dashboard is empty"}>${edit ? "Add cards from saved questions, headings, or notes with the buttons above." : "Press Edit to start adding cards."}<//></div>`
      : html`<${Grid} panel=${panel} tiles=${here} edit=${edit} onLayout=${(list) => setDraft((d) => swap(d, list))} render=${(t, grab) => html`<${Tile} t=${t} S=${t.card && schemas.get(cardDb(t.card))} params=${b.params} values=${values} edit=${edit} tick=${tick} grab=${grab} setValue=${setValue} insight=${!!insight} kept=${kept.current} live=${live} own=${board.id} others=${b.tabs.filter((x) => x !== tab)} onTab=${(x) => toTab(t.k, x)}
          onDrop=${() => setDraft((d) => without(d, t.k))} onChange=${(f) => setTile(t.k, f)} />`} />`}
    ${dlg === "save" && html`<${SaveDialog} title="Save dashboard" what="dashboard" name=${b.name} description=${insight ? "" : b.description} onClose=${() => setDlg(null)} onSave=${(m) => save(m)} />`}
    ${dlg === "about" && html`<${SaveDialog} title="Name and description" what="dashboard" name=${board.name} description=${board.description} folder=${board.folder_id ?? ""} onClose=${() => setDlg(null)} onSave=${async (m) => { await save(m); setDlg(null); }} />`}
    ${dlg === "move" && html`<${MoveDialog} item=${{ kind: "board", ...board }} onClose=${() => setDlg(null)} />`}
    ${dlg === "history" && html`<${HistoryDialog} kind="board" id=${board.id} onOpen=${(v) => onTurn({ first: board, version: v, query: new URLSearchParams(location.search) })} onClose=${() => setDlg(null)} />`}
    ${dlg?.param && b.params.some((p) => p.id === dlg.param) && html`<${ParamDialog} p=${b.params.find((p) => p.id === dlg.param)} params=${b.params} like=${like} cards=${cards} tabs=${b.tabs} schemas=${schemas} col=${paramCol(b.params.find((p) => p.id === dlg.param))} value=${values[dlg.param]} onClose=${() => setDlg(null)}
      onChange=${(p) => change({ params: b.params.map((x) => (x.id === p.id ? p : x)) })} onMap=${(k, m) => setTile(k, (t) => { const maps = { ...t.opts.maps }; if (m) maps[dlg.param] = m; else delete maps[dlg.param]; return { ...t, opts: { ...t.opts, maps } }; })}
      onDrop=${() => { const id = dlg.param; setDlg(null); setValue(id, undefined); setDraft((d) => ({ ...d, params: d.params.filter((x) => x.id !== id).map((x) => unlink(x, id)), tiles: d.tiles.map((t) => { if (!t.opts.maps?.[id]) return t; const { [id]: _, ...maps } = t.opts.maps; return { ...t, opts: { ...t.opts, maps } }; }) })); }} />`}
  </main>`;
}
const strip = (b) => ({ name: b.name, description: b.description || null, folder_id: b.folder_id ?? null, params: b.params, tabs: b.tabs, tiles: b.tiles.map(({ tab, kind, card_id, x, y, w, h, opts, card }) => ({ tab, kind, card_id: card_id ?? null, x, y, w, h, opts, name: card?.name })) });

/** Deretan tab di bawah judul. Saat menyusun, tab yang terbuka punya menu untuk mengubahnya. */
function Tabs({ tabs, at, edit, naming, onOpen, onNaming, onName, onShift, onDrop }) {
  const [box, { w }] = useSize();
  // Sisi yang masih menyembunyikan tab dibuat memudar, supaya terlihat bahwa deretannya bisa digeser.
  const [more, setMore] = useState("");
  const look = () => { const e = box.current, x = e.scrollLeft; setMore(cls(x > 1 && "more-l", x < e.scrollWidth - e.clientWidth - 1 && "more-r")); };
  useLayoutEffect(look, [w, tabs, at, edit, naming]);
  const wheel = (e) => {
    const from = box.current.scrollLeft;
    if (!e.deltaY || e.shiftKey || e.ctrlKey) return;
    box.current.scrollLeft += e.deltaY;
    if (box.current.scrollLeft !== from) e.preventDefault();
  };
  useEffect(() => { box.current.querySelector("[aria-selected=true], input")?.scrollIntoView({ block: "nearest", inline: "nearest" }); }, [at, tabs.length]);
  const keys = (e) => {
    const i = tabs.findIndex((x) => x.id === at), to = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: tabs.length - 1 }[e.key];
    if (to === undefined || e.target.getAttribute("role") !== "tab") return;
    e.preventDefault();
    const n = (to + tabs.length) % tabs.length;
    onOpen(tabs[n].id);
    box.current.querySelectorAll(".tab")[n].querySelector("[role=tab]")?.focus();
  };
  return html`<div class=${cls("tabs", more)} role="tablist" aria-label="Tabs" ref=${box} onKeyDown=${keys} onScroll=${look} onWheel=${wheel}>${tabs.map((x, i) => html`<span key=${x.id} class=${cls("tab", x.id === at && "on")} role="presentation">
    ${edit && naming === x.id ? html`<${TabName} value=${x.text} onSave=${(text) => { onNaming(null); if (text) onName(x.id, text); }} />`
      : html`<button type="button" role="tab" id=${`tab-${x.id}`} aria-controls=${x.id === at ? "tab-page" : undefined} aria-selected=${x.id === at} tabindex=${x.id === at ? 0 : -1} onClick=${() => onOpen(x.id)} onDblClick=${() => edit && onNaming(x.id)}>${x.text}</button>`}
    ${edit && x.id === at && naming !== x.id && html`<${Menu} class="btn bare small square" icon="chevDown" label="Tab options" align="start" items=${[
      { label: "Rename", icon: "pencil", on: () => onNaming(x.id) }, { label: "Move left", icon: "chevLeft", disabled: !i, on: () => onShift(x, -1) }, { label: "Move right", icon: "chevRight", disabled: i === tabs.length - 1, on: () => onShift(x, 1) }, "-",
      { label: "Delete tab", icon: "trash", danger: true, on: () => onDrop(x) },
    ]} />`}</span>`)}</div>`;
}
function TabName({ value, onSave }) {
  const [v, set] = useState(value);
  const ref = useRef(null), over = useRef(false);
  // Fokusnya langsung, bukan menyusul, supaya ketikan pertama tidak jatuh ke tombol sebelumnya.
  useLayoutEffect(() => { ref.current.focus(); ref.current.select(); }, []);
  // Input yang dilepas dari halaman juga kehilangan fokus, jadi hanya jawaban pertama yang dipakai.
  const done = (text) => { if (!over.current) { over.current = true; onSave(text); } };
  return html`<span class="rename" data-v=${v || "Name"}><input ref=${ref} value=${v} placeholder="Name" aria-label="Tab name" size="1" maxlength="80" onInput=${(e) => set(e.target.value)} onBlur=${() => done(v.trim())}
    onKeyDown=${(e) => { if (e.key === "Enter") done(v.trim()); if (e.key === "Escape") { e.stopPropagation(); done(""); } }} /></span>`;
}

function CardPicker({ onPick }) {
  const lib = library.use() || [];
  const list = lib.filter((x) => x.kind === "card" && !x.trashed_at);
  const folder = Object.fromEntries(lib.filter((x) => x.kind === "folder").map((f) => [f.id, f.name]));
  return html`<${SearchList} groups=${[{ items: list.map((c) => ({ key: c.id, label: c.name, sub: folder[c.folder_id], icon: shapeIcon(c.shape) })) }]} placeholder="Search saved questions" empty="No saved questions yet." onPick=${(x) => onPick(x.key)}
    foot=${html`<div class="slist-foot"><a class="menu-item" href="/ask"><${Icon} n="plus" /><span>Create a new question</span></a></div>`} />`;
}

/** Kolom dari semua tabel yang dipakai kartu di dashboard ini. */
function NewParam({ cards, schemas, onAdd, close }) {
  const [pick, set] = useState(false);
  const groups = useMemo(() => {
    const out = new Map();
    for (const t of cards) {
      const S = schemas.get(cardDb(t.card));
      if (!S) continue;
      const refs = t.card.ask.query ? columnsOf(t.card.ask.query, S).flatMap((g) => g.items) : Object.values(t.card.ask.native.vars || {}).map((v) => ({ ref: { field: v.field } }));
      for (const i of refs) {
        const x = i.ref.field && S.fields.get(i.ref.field);
        if (!x || x.f.hidden || ["pk", "fk", "long_text"].includes(x.f.semantic)) continue;
        if (!out.has(x.t.id)) out.set(x.t.id, { title: x.t.label, items: new Map() });
        out.get(x.t.id).items.set(x.f.id, { ref: { field: x.f.id }, label: x.f.label, ty: x.f.coerce ? "datetime" : x.f.ty, semantic: x.f.semantic, field: x.f });
      }
    }
    return [...out.values()].map((g) => ({ ...g, items: [...g.items.values()] }));
  }, [cards, schemas]);
  if (pick) return html`<${ColumnPicker} groups=${groups} only=${(i) => !isTime(i.ty)} onPick=${(i) => { close(); onAdd({ name: i.label, type: isNum(i.ty) && !["category", "score"].includes(i.semantic) ? "number" : "text", field: i.ref.field }); }} />`;
  return html`<${MenuList} onClose=${() => {}} items=${[{ label: "Time", icon: "calendar", hint: "all cards", on: () => { close(); onAdd({ name: "Time", type: "date" }); } }, { label: "Column value", icon: "text", hint: "city, category\u2026", on: () => set(true) }, { label: "Chart time unit", icon: "clock", hint: "day, month\u2026", on: () => { close(); onAdd({ name: "Time unit", type: "unit" }); } }]} />`;
}

function ParamDialog({ p, params, like, cards, tabs, schemas, col, value, onChange, onMap, onDrop, onClose }) {
  // Filter lain yang bisa menyempitkan pilihan filter ini, kalau kolomnya bertemu di sebuah tabel.
  const S = p.field && col && hasList(col) && homeOf(schemas, p.field), linked = params.filter((x) => p.by?.includes(x.id));
  const kin = S ? params.filter((x) => x.id !== p.id && x.field).map((x) => ({ x, on: linked.includes(x), ok: linked.includes(x) || !!meet(S, [p.field, ...linked.map((o) => o.field), x.field], like) })) : [];
  const rows = cards.map((t) => {
    const S = schemas.get(cardDb(t.card)), n = t.card.ask.native, m = t.opts.maps?.[p.id];
    if (n) {
      const vs = Object.entries(n.vars || {}).filter(([, v]) => v.type !== "date" || p.type === "date");
      return { t, m, pick: html`<${Select} value=${m?.var || ""} aria-label="Variables" options=${[{ value: "", label: vs.length ? "Not linked" : "Has no variables" }, ...vs.map(([k, v]) => ({ value: k, label: v.label || k }))]} onChange=${(v) => onMap(t.k, v ? { var: v } : null)} />` };
    }
    const groups = columnsOf(t.card.ask.query, S), fit = p.type === "date" ? (i) => isTime(i.ty) : p.type === "number" ? (i) => isNum(i.ty) : (i) => !isTime(i.ty);
    return { t, m, pick: html`<span class="inline"><${Drop} class="btn soft small" width=${300} align="end" panel=${(close) => html`<${ColumnPicker} groups=${groups} only=${fit} onPick=${(i) => { onMap(t.k, { col: i.ref }); close(); }} />`}><span>${m?.col ? refLabel(m.col, groups) : "Not linked"}</span><${Icon} n="chevDown" size=${13} /><//>${m && html`<${Btn} small kind="bare" icon="x" aria-label="Remove" onClick=${() => onMap(t.k, null)} />`}</span>` };
  });
  return html`<${Dialog} title="Edit filter" width=${560} onClose=${onClose} foot=${html`<${Btn} kind="bare" icon="trash" onClick=${onDrop}>Delete filter<//><span class="grow"></span><${Btn} kind="main" onClick=${onClose}>Done<//>`}>
    <div class="form"><${Field} label="Name"><${Input} value=${p.name} onInput=${(name) => onChange({ ...p, name: name || "Filter" })} /><//>
      <div class="field"><span class="field-label">Value when the dashboard opens</span>${p.type === "unit" ? html`<${Select} value=${p.default || ""} aria-label="Default value" options=${[{ value: "", label: "Card default" }, ...BUCKETS.filter(([k]) => !["minute", "hour"].includes(k)).map(([value, label]) => ({ value, label }))]} onChange=${(v) => { const n = { ...p, default: v || undefined }; if (!v) delete n.default; onChange(n); }} />`
        : html`<div class="inline"><${Param} p=${{ ...p, name: p.default ? "" : "All data", col }} value=${p.default} onChange=${(v) => { const n = { ...p, default: v }; if (!filled(v)) delete n.default; onChange(n); }} />${filled(value) && !same(value, p.default) && html`<button type="button" class="link" onClick=${() => onChange({ ...p, default: value })}>Use current value</button>`}</div>`}</div>
      ${kin.length > 0 && html`<div class="field"><span class="field-label">Only offer values that match</span><div class="kin">${kin.map(({ x, on, ok }) => html`<${Check} key=${x.id} on=${on} disabled=${!ok} onChange=${() => onChange(on ? unlink(p, x.id) : { ...p, by: params.filter((o) => o === x || linked.includes(o)).map((o) => o.id) })}>${x.name}${!ok && html` <small class="muted">not linked in the database</small>`}<//>`)}</div></div>`}
      ${p.type !== "unit" && html`<div class="field"><span class="field-label">Column to filter on each card</span><ul class="maps">${rows.map((r) => html`<li key=${r.t.k} class=${cls(!r.m && "off")}><span class="grow">${r.t.opts.title || r.t.card.name}${tabs.length > 0 && html` <small class="muted">${tabs.find((x) => x.id === r.t.tab).text}</small>`}</span>${r.pick}</li>`)}</ul></div>`}
    </div><//>`;
}

/** Teks sederhana: tebal, miring, kode, tautan, daftar, dan judul kecil. */
function Prose({ text }) {
  const inline = (s) => {
    const out = [], re = /\*\*(.+?)\*\*|\*(.+?)\*|`(.+?)`|\[(.+?)\]\((https?:\/\/[^\s)]+)\)/g;
    let i = 0, m;
    while ((m = re.exec(s))) {
      if (m.index > i) out.push(s.slice(i, m.index));
      out.push(m[1] ? html`<b>${m[1]}</b>` : m[2] ? html`<i>${m[2]}</i>` : m[3] ? html`<code>${m[3]}</code>` : html`<a href=${m[5]} target="_blank" rel="noopener noreferrer">${m[4]}</a>`);
      i = re.lastIndex;
    }
    return [...out, s.slice(i)];
  };
  const blocks = [];
  for (const line of text.split("\n")) {
    const li = /^\s*[-*] (.+)/.exec(line), h = /^#{1,3} (.+)/.exec(line), last = blocks[blocks.length - 1];
    if (li) { if (last?.li) last.li.push(li[1]); else blocks.push({ li: [li[1]] }); }
    else if (h) blocks.push({ h: h[1] });
    else if (!line.trim()) blocks.push({});
    else if (last?.p) last.p.push(line);
    else blocks.push({ p: [line] });
  }
  return html`<div class="prose">${blocks.map((x) => x.li ? html`<ul>${x.li.map((l) => html`<li>${inline(l)}</li>`)}</ul>` : x.h ? html`<h4>${inline(x.h)}</h4>` : x.p ? html`<p>${x.p.map((l, i) => html`${i > 0 && html`<br />`}${inline(l)}`)}</p>` : null)}</div>`;
}

const Tile = memo(function Tile({ t, S, params, values, edit, tick, grab, setValue, onDrop, onChange, insight, kept, live, own, others, onTab }) {
  const tools = edit && html`<span class="tile-tools"><button type="button" class="grab-b" aria-label="Move this card. Use the arrow keys to move it, Shift and arrow keys to resize it." title="Drag to move" ...${grab}><${Icon} n="grip" size=${14} /></button>${others.length > 0 && html`<${Menu} class="btn bare small square" icon="tabs" label="Move to another tab" items=${[{ title: "Move to tab" }, ...others.map((x) => ({ label: x.text, on: () => onTab(x) }))]} />`}<${Btn} small kind="bare" icon="x" aria-label="Remove from dashboard" title="Remove from dashboard" onClick=${onDrop} /></span>`;
  if (t.kind === "heading") return html`<div class="tile-h">${edit ? html`<${Rename} value=${t.opts.text || ""} placeholder="Section heading" onSave=${(text) => onChange((x) => ({ ...x, opts: { ...x.opts, text } }))} />` : html`<h2>${t.opts.text}</h2>`}<span class="grow"></span>${tools}</div>`;
  if (t.kind === "text") return html`<div class="tile-in">${edit && html`<header ...${{ onPointerDown: grab.onPointerDown }}><span class="grow muted">Note</span>${tools}</header>`}${edit ? html`<${Area} value=${t.opts.text} placeholder="Write a note. You can use **bold**, *italic*, - lists, and [links](https://...)." aria-label="Note" onInput=${(text) => onChange((x) => ({ ...x, opts: { ...x.opts, text } }))} />` : html`<${Prose} text=${t.opts.text || ""} />`}</div>`;
  return html`<${CardTile} t=${t} S=${S} params=${params} values=${values} edit=${edit} tick=${tick} grab=${grab} tools=${tools} setValue=${setValue} onChange=${onChange} insight=${insight} kept=${kept} live=${live} own=${own} />`;
}, (a, b) => !a.edit && !b.edit && a.t === b.t && a.S === b.S && a.params === b.params && a.values === b.values && a.tick === b.tick);

function CardTile({ t, S, params, values, edit, tick, grab, tools, setValue, onChange, insight, kept, live, own }) {
  const card = t.card;
  const x = useMemo(() => applied(t, params, values), [t, params, values]);
  const [menu, setMenu] = useState(null);
  const [sql, setSql] = useState(null);
  const [link, setLink] = useState(false);
  const box = useRef(null);
  const body = { ask: card.ask, filters: x.filters, vars: x.vars, ...(x.unit ? { unit: x.unit } : {}) };
  const key = JSON.stringify(body);
  // { key, res, busy }, ditambah `at` kalau hasilnya dari waktu lalu, dan `error` kalau hitungan terbarunya gagal.
  const [r, setR] = useState(() => { const had = kept.get(t.k); return had?.key === key ? { key, res: had.res, busy: had.tick !== tick } : { key, busy: true }; });
  const [turn, setTurn] = useState(0);
  useEffect(() => {
    if (card.trashed) return;
    const had = kept.get(t.k);
    if (had?.key === key && had.tick === tick) return setR((o) => (o.res === had.res && !o.busy ? o : { key, res: had.res }));
    const stop = new AbortController();
    let old = had?.key === key ? had : null, done = false, broke = null;
    setR((o) => (o.key === key ? { ...o, busy: true } : { key, res: o.res, busy: true }));
    // Hasil terakhir langsung tampil. Hitungan barunya tetap jalan dan menggantikannya.
    if (!old) lastResult(body).then((x) => {
      if (!x || done || stop.signal.aborted) return;
      old = x;
      setR({ key, res: x.res, at: x.at, error: broke, busy: !broke });
    });
    Promise.resolve().then(() => post("/api/run", { ...body, keep: true }, stop.signal)).then((res) => {
      done = true;
      kept.set(t.k, { key, tick, res, at: iso(Date.now(), true) });
      setR({ key, res });
    }, (error) => {
      if (stop.signal.aborted) return;
      broke = error;
      setR(old ? { key, res: old.res, at: old.at, error } : { key, error });
    });
    return () => stop.abort();
  }, [key, tick, turn]);
  const title = t.opts.title || card.name;
  // Salinan yang dibaca kartu ini baru diperbarui, jadi hasilnya dihitung lagi.
  useRenewed(r.res?.copies, () => { kept.delete(t.k); setTurn((n) => n + 1); });
  useEffect(() => live.set(t.k, card.trashed ? null : { title, box, busy: r.busy, has: !!r.res, at: r.at, error: r.error }), [title, r]);
  useEffect(() => () => live.set(t.k, null), []);
  const now = useMemo(() => tidy(merged(card.ask, x)), [key]);
  const plain = !x.filters.length && !Object.keys(x.vars).length && !x.unit;
  const href = !card.id ? askUrl(now, card.viz) : plain ? `/ask/${card.id}` : card.ask.native ? `/ask/${card.id}#${pack({ ask: card.ask, viz: card.viz, vars: x.vars })}` : askUrl(now, card.viz);
  const q = now.query;
  // Kartu yang diatur membuka dashboard lain langsung pindah ke sana, tanpa menu.
  const goal = goalOf(t.opts.jump, library.use()), leap = !edit && goal && r.res && !card.trashed ? (at) => go(jumpUrl(t.opts.jump, at, r.res, params, values)) : null;
  const drill = leap || (!edit && q ? (e) => setMenu(e) : undefined);
  const onCell = leap || (!edit && q && (q.aggs?.length || q.groups?.length) ? (e) => setMenu({ dims: r.res.cols.map((c, i) => ({ col: c, value: e.row[i] })).filter((d) => d.col.role === "dim"), metric: e.col.role === "metric" ? e.col : null, value: e.value, x: e.x, y: e.y }) : undefined);
  // Titik yang diklik bisa langsung jadi saringan seluruh dashboard.
  const whole = (menu?.dims || []).flatMap((d) => params.filter((p) => p.type !== "unit" && (p.field ? p.field === d.col.field_id : p.type === "date" && t.opts.maps?.[p.id]?.col && sameRef(t.opts.maps[p.id].col, d.col.r))).map((p) => { const { op, args } = pin(d.col, d.value); return { label: `Filter dashboard: ${p.name}`, icon: "filter", on: () => { setMenu(null); setValue(p.id, { op, args }); } }; }));
  // Kartu angka menaruh ikon dan garis kecilnya sejajar dengan judul, jadi kepalanya digambar bersama isinya.
  const kpi = !card.trashed && r.res && isKpi(shapeOf(r.res, card.viz)) && (r.res.rows.length > 0);
  // Yang sedang diperbarui cukup disebut di kepala dashboard. Yang gagal ditandai juga di kartunya.
  const aged = r.res && r.at && r.error && html`<span onPointerDown=${(e) => e.stopPropagation()}><${Drop} class="aged" width=${300} align="end" label=${`Could not update. These results are from ${ago(r.at)}.`} panel=${(close) => html`<div class="form"><p><b>These results are from ${when(r.at)}.</b> Tilik could not update them.</p><${Problem} error=${r.error} retry=${() => { close(); setTurn(turn + 1); }} /></div>`}><${Icon} n="alert" size=${14} /><span>${ago(r.at)}</span><//></span>`
    // Salinan yang umurnya belum sehari cukup disebut di menunya.
    || isOld(r.res?.copies) && html`<span onPointerDown=${(e) => e.stopPropagation()}><${UsedCopies} used=${r.res.copies} class="aged calm" label=${ago(r.res.copies.map((c) => c.at).sort()[0])} /></span>`;
  const bar = (icon, side) => html`<header ...${edit ? { onPointerDown: grab.onPointerDown } : {}}>
      ${icon}${edit ? html`<span class="tile-t" title=${title}>${title}</span>` : html`<a class="tile-t" href=${href} title=${title}>${title}</a>`}
      ${card.description && html`<span class="tip-i" title=${card.description}><${Icon} n="info" size=${14} /></span>`}
      ${x.missed.length > 0 && html`<span class="tip-i warn" title=${`Not affected by: ${x.missed.join(", ")}`}><${Icon} n="eyeOff" size=${14} /></span>`}
      ${leap && !kpi && html`<span class="tip-i leap" title=${`Click a value to open \u201c${goal.name}\u201d`}><${Icon} n="link" size=${14} /></span>`}
      <span class="grow"></span>${aged}${!edit && side}
      ${edit ? html`<span onPointerDown=${(e) => e.stopPropagation()}><${Drop} class="btn bare small square" align="end" width=${280} label="Title and click" panel=${(close) => html`<${TileTitle} t=${t} onSave=${(v) => { onChange((o) => ({ ...o, opts: { ...o.opts, title: v || undefined } })); close(); }} />
          <div class="tile-link"><span class="field-label">When clicked</span><button type="button" class="menu-item" onClick=${() => { close(); setLink(true); }}><${Icon} n=${t.opts.jump ? "board" : "list"} /><span class="grow">${!t.opts.jump ? "Show a menu" : goal ? `Open \u201c${goal.name}\u201d` : "Linked dashboard is gone"}</span><${Icon} n="chevRight" size=${14} /></button></div>`}><${Icon} n="pencil" size=${14} /><//>${tools}</span>`
        : html`<span class="tile-more"><${Menu} class="btn bare small square" items=${[...(r.res?.copies ? [{ title: ageOf(r.res.copies) }, ...r.res.copies.map((c) => ({ label: r.res.copies.length > 1 ? `Update "${c.name}"` : "Update copy", icon: "refresh", on: () => keepCopy({ id: c.card, name: c.name }) })), "-"] : []), leap && kpi && { label: `Open \u201c${goal.name}\u201d`, icon: "board", on: () => leap({}) }, { label: insight || !card.id ? "Open as question" : "Open question", icon: "expand", on: () => go(href) }, card.ask.query && { label: "View SQL", icon: "sql", on: () => post("/api/sql", { ask: now }).then((s) => setSql(s.sql), failed) }, r.res && { label: "Copy as image", icon: "image", on: () => copyImage({ from: box.current, title, note: picked(box.current.closest("main"), [...x.missed, ...params.filter((p) => p.type === "unit" && !x.unit).map((p) => p.name)]) }) }, "-", { title: "Download all rows" }, ...["xlsx", "csv"].map((f) => ({ label: f === "xlsx" ? "Excel (.xlsx)" : "CSV", icon: "download", on: () => download({ ...body, format: f, name: title }).catch(failed) }))]} /></span>`}
    </header>`;
  return html`<div class=${cls("tile-in", kpi && "has-kpi", r.busy ? "is-busy" : r.error && "is-bad")}>${!kpi && bar()}
    <div class=${cls("tile-b", r.busy && r.res && !r.at && "stale", leap && kpi && "leaps")} ref=${box} ...${leap && kpi ? { title: `Open \u201c${goal.name}\u201d`, onClick: (e) => !e.target.closest("a,button") && leap({}) } : {}}>
      ${card.trashed ? html`<${Empty} icon="trash" title="This question is in the trash"><a class="link" href="/trash">Open trash</a><//>` : r.error && !r.res ? html`<${Problem} error=${r.error} />` : !r.res ? html`<${Loading} />` : html`<${Viz} res=${r.res} viz=${card.viz} ask=${now} id=${card.id || t.k} mini head=${kpi ? bar : undefined} onDrill=${drill} table=${{ onCell }} />`}
    </div>
    ${menu && html`<${Pop} at=${{ x: menu.x, y: menu.y }} width=${270} onClose=${() => setMenu(null)}><${DrillMenu} m=${menu} ask=${now} S=${S} close=${() => setMenu(null)} more=${whole} /><//>`}
    ${sql && html`<${SqlDialog} sql=${sql} onClose=${() => setSql(null)} />`}
    ${link && html`<${JumpDialog} jump=${t.opts.jump} res=${r.res} params=${params} own=${own} title=${title} onClose=${() => setLink(false)} onChange=${(v) => onChange((o) => ({ ...o, opts: { ...o.opts, jump: typeof v === "function" ? v(o.opts.jump) : v } }))} />`}
  </div>`;
}

/** Keadaan tiap kartu. Disimpan di luar halaman supaya perubahannya tidak menggambar ulang semua kartu. */
function tally() {
  const all = new Map(), subs = new Set();
  return {
    all,
    set(k, v) { if (v) all.set(k, v); else all.delete(k); subs.forEach((f) => f()); },
    on(f) { subs.add(f); f(); return () => subs.delete(f); },
  };
}

/** Satu tanda untuk seluruh dashboard. Rinciannya terbuka saat disorot, diketuk, atau lewat papan ketik. */
function Updates({ live, tiles, page }) {
  const [, draw] = useState(0);
  const [open, setOpen] = useState(null); // "hover" atau "pin"
  const btn = useRef(null), wait = useRef(0);
  useEffect(() => live.on(() => draw((n) => n + 1)), []);
  useEffect(() => () => clearTimeout(wait.current), []);
  useEffect(() => { page.current?.classList.toggle("show-upd", !!open); }, [open]);
  const rows = tiles.filter((t) => t.card).sort((a, b) => a.y - b.y || a.x - b.x).map((t) => live.all.get(t.k)).filter(Boolean);
  const busy = rows.filter((r) => r.busy), bad = rows.filter((r) => !r.busy && r.error);
  // Kartu yang belum punya isi sudah menampilkan tanda memuatnya sendiri.
  if (!open && !bad.length && !busy.some((r) => r.has)) return html`<span class="upds"></span>`;
  // Penunda sorot yang masih berjalan dibatalkan, supaya daftarnya tidak terbuka lagi.
  const turn = (to) => { clearTimeout(wait.current); setOpen(to); };
  const later = (to, ms) => (e) => { if (e.pointerType !== "mouse") return; clearTimeout(wait.current); wait.current = setTimeout(() => setOpen((o) => (o === "pin" ? o : to)), ms); };
  const hover = { onPointerEnter: later("hover", 120), onPointerLeave: later(null, 250) };
  const old = busy.map((r) => r.at).filter(Boolean).sort()[0], age = old && ago(old), even = busy.every((r) => r.at && ago(r.at) === age);
  const [long, short] = busy.length ? [!age || age === "just now" ? "Updating" : even ? `Updating results from ${age}` : `Updating results up to ${age.replace(" ago", " old")}`, "Updating"]
    : bad.length ? [`${count(bad.length, "card")} could not be ${bad.some((r) => r.has) ? "updated" : "loaded"}`, `${bad.length} failed`] : ["Up to date", "Up to date"];
  const show = (r) => { turn(null); const el = r.box.current?.closest(".tile-in"); el?.scrollIntoView({ block: "center", behavior: "smooth" }); el?.animate([{ outline: "3px solid var(--link)", outlineOffset: "-3px" }, { outline: "3px solid transparent", outlineOffset: "-3px" }], { duration: 1600, easing: "ease-in" }); };
  const row = (r) => html`<button type="button" class="menu-item" onClick=${() => show(r)}><span class="grow">${r.title}</span><span class="hint">${r.at ? ago(r.at) : r.has ? "" : "No results yet"}</span></button>`;
  return html`<span class="upds"><button type="button" ref=${btn} class=${cls("upd", !busy.length && (bad.length ? "warn" : "done"))} aria-expanded=${!!open} aria-haspopup="dialog" aria-label=${long} ...${hover} onClick=${() => turn(open === "pin" ? null : "pin")}>
      ${busy.length ? html`<${Spin} size=${12} />` : html`<${Icon} n=${bad.length ? "alert" : "check"} size=${14} />`}<span class="long">${long}</span><span class="short">${short}</span></button>
    ${open && html`<${Pop} at=${btn.current} width=${330} quiet=${open === "hover"} label="Card updates" onClose=${() => turn(null)}><div class="menu upd-list" ...${hover}>
      ${busy.length > 0 && html`<div class="menu-title">Updating now</div>${busy.map(row)}`}
      ${bad.length > 0 && html`<div class="menu-title warn">Could not update</div>${[...new Set(bad.map((r) => r.error.message))].map((m) => html`<p class="upd-why">${m}</p>${bad.filter((r) => r.error.message === m).map(row)}`)}`}
      ${!busy.length && !bad.length && html`<p class="upd-why">All cards are up to date.</p>`}</div><//>`}</span>`;
}

function TileTitle({ t, onSave }) {
  const [v, set] = useState(t.opts.title || "");
  return html`<div class="form"><${Field} label="Title on this dashboard"><${Input} autofocus value=${v} placeholder=${t.card.name} onInput=${set} onKeyDown=${(e) => e.key === "Enter" && onSave(v.trim())} /><//><div class="pop-foot"><span class="grow"></span><${Btn} kind="main" onClick=${() => onSave(v.trim())}>Save<//></div></div>`;
}
