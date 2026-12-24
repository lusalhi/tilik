// Memilih bentuk tampilan yang pas, menggambarnya, dan panel pengaturannya.
import { html, useState, useEffect, useMemo, cls } from "./kit.js";
import { isNum, isTime, isPct, show, count, prefs, readNum } from "./format.js";
import { Cartesian, Duo, RowBars, Share, Pie, Scatter, BigNumber, Trend, Meter, Headline, COLORS, color, headline, keyOf, peak, shape, small, timely, against, earlier, pastName } from "./charts.js";
import { Ranking, Funnel, Heat, Flow, ranked } from "./plots.js";
import { Waterfall, BoxPlot, WAYS, crowd } from "./steps.js";
import { Table, Pivot, sortRows } from "./grid.js";
import { additive } from "./model.js";
import { TONES, kindOf, opsOf, needs, ruleText } from "./rules.js";
import { Btn, Icon, Select, Input, Field, Switch, Seg, Empty, Note } from "./ui.js";

export const SHAPES = [
  ["table", "Table", "table"], ["number", "Number", "number"], ["trend", "Trend", "trend"], ["gauge", "Gauge", "gauge"], ["line", "Line", "line"], ["area", "Area", "area"], ["bar", "Bar", "bar"], ["combo", "Bar + line", "combo"], ["row", "Horizontal bar", "row"],
  ["share", "Composition", "stacked"], ["pie", "Pie", "pie"], ["waterfall", "Waterfall", "waterfall"], ["scatter", "Scatter", "scatter"], ["box", "Box plot", "spread"], ["funnel", "Funnel", "funnel"], ["flow", "Flow", "flow"], ["heat", "Heatmap", "heat"], ["pivot", "Pivot table", "pivot"],
];
export const shapeIcon = (t) => SHAPES.find((s) => s[0] === t)?.[2] || "table";
const PLOTS = ["line", "area", "bar", "combo", "row", "share", "pie", "funnel", "waterfall"];

const isKey = (c) => ["pk", "fk", "latitude", "longitude"].includes(c.semantic);

const span = (rows, i) => { let m = 0; for (const r of rows) m = Math.max(m, Math.abs(Number(r[i])) || 0); return m; };
/** Dua ukuran masih enak dibaca dalam satu sumbu kalau satuannya sama dan besarnya tidak terpaut jauh. */
export function together(cols, rows, a, b) {
  const unit = (i) => (["money", "percent"].includes(cols[i].semantic) ? cols[i].semantic : "");
  if (unit(a) !== unit(b)) return false;
  const [x, y] = [span(rows, a), span(rows, b)];
  return !x || !y || Math.max(x, y) / Math.min(x, y) <= 25;
}

/** Kolom pembanding menempel ke ukurannya, bukan ukuran sendiri. */
const extra = (c) => c.role === "before" || c.role === "change";
/** Nomor hitungan di balik sebuah kolom hasil. */
const metricAt = (cols, i) => (cols[i]?.role === "metric" ? cols.slice(0, i).filter((c) => c.role === "metric").length : -1);
/** Urutan kolom tabel: pembanding tepat di samping ukurannya. */
const laid = (cols) => cols.filter((c) => !extra(c)).flatMap((c) => [c.name, ...cols.filter((o) => extra(o) && o.of === c.name).map((o) => o.name)]);

const clocked = (c) => !!c?.bucket && !c.bucket.includes("_of_");
/** Peringkat dengan kolom perubahan butuh nama di sumbu dan satuan waktu sebagai pemecahnya. */
const changes = (type, cols, r, v) => type === "row" && v.stack === "change" && r.by !== null && clocked(cols[r.by]);
/** Kolom yang isinya menentukan warna. Kosong berarti warnanya menempel ke ukuran. */
const painter = (type, cols, r) => (type === "flow" ? cols[r.x]?.name : ["funnel", "trend", "gauge", "number", "waterfall", "box"].includes(type) || r.by === null || r.by < 0 ? "" : cols[r.by].name);

/** Kolom mana jadi sumbu, ukuran, dan pembeda warna. */
export function roles(cols, v = {}, rows = []) {
  const at = (n) => cols.findIndex((c) => c.name === n);
  const tagged = cols.some((c) => c.role === "dim" || c.role === "metric");
  let dims = [], nums = [];
  cols.forEach((c, i) => {
    if (extra(c)) return;
    if (tagged ? c.role === "metric" : isNum(c.ty) && !isKey(c)) nums.push(i);
    else dims.push(i);
  });
  if (tagged) nums = nums.filter((i) => isNum(cols[i].ty) || cols[i].ty === "unknown" || cols[i].ty === "bool");
  // Hasil SQL yang semuanya angka: kolom pertama jadi sumbu.
  if (!tagged && !dims.length && nums.length > 1) dims = [nums.shift()];
  const time = dims.find((i) => isTime(cols[i].ty) || cols[i].bucket);
  let x = v.x && at(v.x) >= 0 ? at(v.x) : v.type === "box" && dims.length ? crowd(cols, rows, dims, nums) : time ?? dims[0] ?? -1;
  let ys = (v.y || []).map(at).filter((i) => i >= 0);
  const duo = v.type === "combo";
  if (duo && ys.length < 2) ys = [...new Set([...ys, ...nums.filter((i) => i !== x)])].slice(0, 2);
  if (!ys.length) { ys = nums.filter((i) => i !== x); ys = ys.filter((i) => together(cols, rows, ys[0], i)); }
  if (duo) return { x, ys, by: null, dims, nums };
  let by = v.by === "" ? null : v.by && at(v.by) >= 0 ? at(v.by) : null;
  if (by === null && v.by !== "" && tagged) by = dims.find((i) => i !== x) ?? null;
  if (by === x) by = null;
  return { x, ys, by, dims, nums };
}

/** Bentuk bawaan kalau pengguna belum memilih sendiri. */
export function autoShape(res) {
  const { cols, rows } = res;
  const tagged = cols.some((c) => c.role === "dim" || c.role === "metric");
  if (!tagged) return cols.length === 1 && rows.length === 1 && isNum(cols[0].ty) ? "number" : "table";
  const dims = cols.filter((c) => c.role === "dim"), nums = cols.filter((c) => c.role === "metric" && isNum(c.ty));
  if (!nums.length) return "table";
  if (!dims.length) return nums.length === 1 ? "number" : "table";
  if (dims.length > 2) return "table";
  const t = dims.find((c) => isTime(c.ty) || c.bucket);
  if (dims.length === 1) {
    // Dua ukuran yang satuannya beda digambar berdampingan supaya dua-duanya kelihatan.
    if (nums.length === 2 && rows.length > 1 && rows.length <= 40 && !blocked("combo", res) && !together(cols, rows, cols.indexOf(nums[0]), cols.indexOf(nums[1]))) return "combo";
    if (t) return t.bucket?.includes("_of_") ? "bar" : rows.length > 1 ? "line" : "bar";
    if (dims[0].bin_width) return "bar";
    const long = Math.max(0, ...rows.slice(0, 50).map((r) => String(show(r[0], dims[0])).length));
    return rows.length > 60 ? "table" : rows.length > 8 || long > 12 ? "row" : "bar";
  }
  // Tabel silang tidak punya tempat untuk pembandingnya.
  return t ? (nums.length === 1 ? "line" : "table") : nums.length === 1 && !cols.some(extra) ? "pivot" : "table";
}

/** Bentuk yang benar-benar digambar: pilihan pengguna kalau bisa, kalau tidak yang paling dekat. */
export const shapeOf = (res, viz = {}) => (viz.type ? (blocked(viz.type, res) ? "table" : viz.type) : autoShape(res));
/** Kartu yang isinya satu angka. */
export const isKpi = (type) => ["number", "trend", "gauge"].includes(type);

/** Alasan sebuah bentuk belum bisa dipakai untuk hasil ini. */
export function blocked(type, res) {
  const { dims, nums, x, ys } = roles(res.cols);
  if (type === "table") return null;
  if (!nums.length && !ys.length) return "Needs at least one number column.";
  if (["number", "gauge"].includes(type)) return null;
  if (type === "scatter") return res.cols.filter((c) => isNum(c.ty)).length < 2 ? "Needs two number columns." : null;
  if (type === "trend") return res.cols.some((c) => isTime(c.ty) || c.bucket) ? null : "Needs one time group, for example by month.";
  if (x < 0) return "Needs at least one group.";
  if (type === "combo") return nums.filter((i) => i !== x).length < 2 ? "Needs two measures, for example revenue and number of orders." : dims.length > 1 && res.cols[dims[0]].role === "dim" ? "Needs exactly one group." : null;
  if (type === "waterfall") return dims.length > 1 && res.cols[dims[0]].role === "dim" ? "Needs exactly one group." : null;
  if (type === "box") return dims.length < 2 && res.cols[dims[0]]?.role === "dim" ? "Needs two groups, for example city and month. Each box shows how much the second one varies." : null;
  if (["pivot", "heat", "flow"].includes(type) && dims.length < 2) return "Needs two groups.";
  return null;
}

/** Peran kolom untuk bentuk yang digambar. */
function parts({ cols, rows }, viz, type, ask) {
  const p = roles(cols, { ...viz, type }, rows), rest = p.dims.filter((i) => i !== p.x);
  // Rata-rata per kota tidak bisa dijumlahkan jadi rata-rata keseluruhan, jadi pemecahnya tetap dipakai.
  if (p.by === null && rest.length === 1 && cols[rest[0]].role === "dim" && !p.ys.every((i) => additive(ask, metricAt(cols, i)))) p.by = rest[0];
  return p;
}

/** Rata-rata dan sejenisnya tidak bisa dijumlahkan, jadi air terjunnya hanya bisa menggambar perubahan. */
const summable = (ask, cols, i) => cols[i]?.role !== "metric" || additive(ask, metricAt(cols, i));

// Warna tiap kartu diingat selama aplikasi terbuka supaya tetap sama saat disaring.
// Pemecah yang berbeda punya ingatan sendiri: per kanal dan per kota tidak berebut warna.
const slotsOf = new Map();
function slots(id, by, saved) {
  const k = id ?? "draft";
  if (!slotsOf.has(k)) slotsOf.set(k, { sets: new Map() });
  const c = slotsOf.get(k);
  c.by = by;
  if (!c.sets.has(by)) c.sets.set(by, new Map(saved?.by === by ? Object.entries(saved.set || {}) : []));
  return c.sets.get(by);
}
export function usedColors(id) {
  const c = slotsOf.get(id ?? "draft"), set = c?.sets.get(c.by);
  return set?.size > 1 ? { colors: { by: c.by, set: Object.fromEntries(set) } } : {};
}
export const forgetColors = (id) => slotsOf.delete(id ?? "draft");

/**
 * Gambarkan hasil. onDrill({dims, metric, x, y}) dipanggil saat titik diklik.
 * table: {onHead, onCell, onRow, sort} diteruskan ke tabel. head(ikon, samping): judul kartu angka di dashboard.
 */
export function Viz({ res, viz = {}, ask, id, mini, head, onDrill, table = {}, setViz }) {
  const type = shapeOf(res, viz);
  const { cols, rows } = res;
  const [own, setOwn] = useState(null);
  const pick = useMemo(() => parts(res, viz, type, ask), [cols, rows, viz.x, viz.y, viz.by, type, ask]);
  const formats = useMemo(() => {
    const f = { ...(viz.formats || {}) };
    if (viz.decimals !== undefined) for (const i of pick.ys) f[cols[i].name] = { decimals: viz.decimals, ...f[cols[i].name] };
    for (const c of cols) if (c.role === "before" && !f[c.name] && f[c.of]) f[c.name] = f[c.of];
    return f;
  }, [viz.formats, viz.decimals, cols, pick]);
  const opts = { type, cols, formats, stack: viz.stack === true ? "stack" : viz.stack || "none", labels: viz.labels || "auto", goal: viz.goal?.value !== undefined && viz.goal.value !== "" ? { ...viz.goal, value: Number(viz.goal.value) } : null, trendline: viz.trendline, zero: viz.zero, missing: viz.missing || "line", slots: slots(id, painter(type, cols, pick), viz.colors), paint: viz.paint, min: viz.min, max: viz.max, label: viz.label, good: viz.good, exact: viz.exact, spot: viz.spot, icon: viz.icon, head: viz.head !== false };
  for (const [k, n] of Object.entries(viz.paint || {})) opts.slots.set(k, n);
  const adds = pick.ys.length > 0 && pick.ys.every((i) => additive(ask, metricAt(cols, i)));
  const model = useMemo(() => {
    if (!PLOTS.includes(type) || pick.x < 0 || !pick.ys.length) return null;
    const whole = ["share", "pie", "funnel", "waterfall"].includes(type), p = whole ? { ...pick, by: null, ys: pick.ys.slice(0, 1) } : pick;
    const nD = pick.dims.length;
    if (changes(type, cols, pick, viz)) return ranked(res, pick, adds, opts.slots);
    const add = (i) => viz.missing !== "gap" && additive(ask, metricAt(cols, i)) && nD > 0;
    const m = shape(res, p, { add, slots: type === "funnel" ? opts.slots : whole ? new Map() : opts.slots });
    if (!whole && type !== "combo" && p.ys.length === 1 && (p.by === null || adds)) m.past = against(res, p, add(p.ys[0]));
    return m;
  }, [res, type, pick, viz.missing, viz.stack, viz.paint, ask]);
  const hit = onDrill && ((e) => {
    if (e.dims) return onDrill(e);
    if (e.row !== undefined) return onDrill({ row: rows[e.row], dims: pick.dims.map((i) => ({ col: cols[i], value: rows[e.row][i] })), x: e.x, y: e.y });
    const dims = [{ col: model.x.col, value: model.x.keys[e.i] }];
    if (pick.by !== null && !e.all && e.s && !e.s.rest && "raw" in e.s) dims.push({ col: cols[pick.by], value: e.s.raw });
    onDrill({ dims, metric: e.s && cols[e.s.ci], value: e.all ? undefined : e.s?.values[e.i], x: e.x, y: e.y });
  });

  if (!rows.length && type !== "table") return html`<${Empty} icon="filter" title="No data">${mini ? "" : "No rows match these choices. Try loosening the filters."}<//>`;
  const before = isKpi(type) ? earlier(cols, pick.ys[0]) : -1, past = res.versus && before >= 0 ? { old: rows[0]?.[before], name: pastName(res.versus) } : undefined;
  if (type === "number") return html`<${BigNumber} past=${past} value=${rows[0]?.[pick.ys[0]]} col=${cols[pick.ys[0]]} f=${formats[cols[pick.ys[0]].name]} label=${mini ? null : viz.label || cols[pick.ys[0]].label} mini=${mini} head=${head} opts=${opts} />`;
  if (type === "gauge") return html`<${Meter} past=${past} value=${rows[0]?.[pick.ys[0]]} col=${cols[pick.ys[0]]} f=${formats[cols[pick.ys[0]].name]} opts=${opts} mini=${mini} head=${head} />`;
  if (type === "trend") return html`<${Trend} res=${res} pick=${pick} opts=${opts} mini=${mini} head=${head} />`;
  if (type === "scatter") {
    const n = cols.map((c, i) => i).filter((i) => isNum(cols[i].ty) && !isKey(cols[i]));
    const at = (k) => cols.findIndex((c) => c.name === k);
    const x = viz.x && isNum(cols[at(viz.x)]?.ty) ? at(viz.x) : n[0] ?? 0, y = (viz.y || []).map(at).find((i) => i >= 0 && i !== x) ?? n.find((i) => i !== x) ?? 1;
    const by = viz.by && at(viz.by) >= 0 ? at(viz.by) : null;
    return html`<${Scatter} res=${res} pick=${{ x, ys: [y], by }} opts=${{ ...opts, nameCol: cols.findIndex((c) => c.semantic === "name" || c.role === "dim") }} onPick=${hit} />`;
  }
  if (type === "flow") {
    return html`<${Flow} res=${res} pick=${{ x: pick.x, by: pick.dims.find((i) => i !== pick.x), ys: pick.ys }} opts=${opts} onPick=${hit} />`;
  }
  if (type === "box") return html`<${BoxPlot} res=${res} pick=${{ x: pick.x, y: pick.ys[0], dims: pick.dims }} opts=${{ ...opts, far: viz.far !== false, sorted: !ask?.query || !!ask.query.sort?.length }} onPick=${hit} mini=${mini} />`;
  if (type === "waterfall" && model) return html`<${Waterfall} model=${model} opts=${{ ...opts, change: viz.steps === "change" || !summable(ask, cols, pick.ys[0]), total: viz.totals !== false }} onPick=${hit} mini=${mini} />`;
  if (type === "pivot" || type === "heat") {
    const cs = pick.dims, col = viz.pivotCol && cs.find((i) => cols[i].name === viz.pivotCol) !== undefined ? cs.find((i) => cols[i].name === viz.pivotCol) : cs[cs.length - 1];
    const val = pick.ys[0], k = metricAt(cols, val);
    if (type === "heat") return html`<${Heat} res=${res} pick=${{ row: cs.find((i) => i !== col), col, val }} opts=${opts} onPick=${hit} />`;
    return html`<${Pivot} res=${res} pick=${{ rows: cs.filter((i) => i !== col), col, val }} formats=${formats} heat=${viz.heat !== false} total=${viz.totals ?? additive(ask, k)} onPick=${hit} />`;
  }
  if (model) {
    // Peringkat hanya untuk satu deret tanpa nilai minus. Selain itu batangnya butuh sumbu nol.
    const solo = type === "row" && model.series.length === 1 && viz.stack !== "full" && model.series[0].values.every((v) => v === null || v >= 0);
    const whole = ["share", "pie"].includes(type), top = whole ? peak(model.series[0].values) : -1, all = whole ? model.series[0].values.reduce((a, v) => a + Math.max(0, v || 0), 0) : 0;
    const say = !opts.head || type === "combo" || type === "row" || type === "funnel" ? null
      : whole ? top >= 0 && model.x.keys.length > 1 && { big: model.x.keys[top] === null ? "(empty)" : show(model.x.keys[top], model.x.col), note: `${Math.round((model.series[0].values[top] / all) * 100)}% of ${small(cols[pick.ys[0]].label)}` } : headline(model, opts, adds, res);
    const body = solo ? html`<${Ranking} model=${model} opts=${opts} onPick=${hit} />` : type === "combo" ? html`<${Duo} model=${model} opts=${opts} split=${!together(cols, rows, pick.ys[0], pick.ys[1])} onPick=${hit} mini=${mini} />` : type === "row" ? html`<${RowBars} model=${model} opts=${opts} onPick=${hit} />` : type === "share" ? html`<${Share} model=${model} opts=${opts} onPick=${hit} />` : type === "pie" ? html`<${Pie} model=${model} opts=${opts} onPick=${hit} />` : type === "funnel" ? html`<${Funnel} model=${model} opts=${opts} onPick=${hit} />` : html`<${Cartesian} model=${model} opts=${opts} onPick=${hit} mini=${mini} />`;
    return html`${say && html`<${Headline} of=${say} good=${viz.good} />`}${body}${model.hidden > 0 && html`<p class="chart-note">Only the 8 largest series are drawn, ${count(model.hidden, "other is", "others are")} in the table.</p>`}`;
  }
  // Tabel: klik judul kolom bisa mengurutkan hasil di layar kalau tidak ada pengurutan di kueri.
  const local = !table.onHead;
  const i = own ? cols.findIndex((c) => c.name === own.name) : -1;
  const shown = local && i >= 0 ? { ...res, rows: sortRows(rows, i, own.desc, cols[i]) } : res;
  return html`<${Table} res=${shown} formats=${formats} hide=${viz.hide} order=${viz.order || laid(cols)} good=${viz.good} rules=${viz.rules} widths=${viz.widths} mini=${mini}
    sort=${table.sort || ((c) => (own?.name === c.name ? (own.desc ? "desc" : "asc") : null))} onHead=${table.onHead || ((c) => setOwn((o) => (o?.name !== c.name ? { name: c.name, desc: isNum(c.ty) } : o.desc === isNum(c.ty) ? { name: c.name, desc: !o.desc } : null)))}
    onCell=${table.onCell} onRow=${table.onRow} onWidth=${setViz && ((name, w) => setViz({ ...viz, widths: { ...(viz.widths || {}), [name]: w } }))} />`;
}

/** Deretan pilihan bentuk. */
export function ShapePicker({ res, type, onPick }) {
  return html`<div class="shapes" role="radiogroup" aria-label="Chart type">${SHAPES.map(([k, name, icon]) => {
    const no = blocked(k, res);
    return html`<button type="button" role="radio" aria-checked=${k === type} key=${k} class=${cls(k === type && "on")} disabled=${!!no} title=${no || name} onClick=${() => onPick(k)}><${Icon} n=${icon} size=${18} /><span>${name}</span></button>`;
  })}</div>`;
}

const STYLES = (c) => c.role === "change" ? [["", "Automatic (percent)"], ["number", "Number"], ["plain", "As is"]] : isNum(c.ty) ? [["", c.semantic === "money" ? "Automatic (money)" : "Automatic"], ["number", "Number"], ["money", "Money"], ["percent", "Percent"], ["compact", "Compact (K, M)"], ["plain", "As is"]]
  : isTime(c.ty) ? [["", "Readable date"], ["raw", "As is"]] : [["", "Text"], ["link", "Link"], ["email", "Email"], ["image", "Image from its address"]];

function FormatBox({ c, f, set }) {
  const up = (k, v) => { const n = { ...f, [k]: v }; for (const x of Object.keys(n)) if (n[x] === "" || n[x] === undefined || n[x] === null) delete n[x]; set(n); };
  return html`<div class="fmt">
    <${Field} label="Style"><${Select} value=${f.style || ""} options=${STYLES(c).map(([value, label]) => ({ value, label }))} onChange=${(v) => up("style", v)} /><//>
    ${isNum(c.ty) && html`<div class="two"><${Field} label="Decimals"><${Select} value=${f.decimals ?? ""} options=${[{ value: "", label: "Automatic" }, ...[0, 1, 2, 3, 4].map((n) => ({ value: n, label: String(n) }))]} onChange=${(v) => up("decimals", v)} /><//>
      <${Field} label="Suffix"><${Input} value=${f.suffix} onInput=${(v) => up("suffix", v)} placeholder="e.g. kg" /><//></div>`}
    ${f.style === "image" && html`<${Note} icon="alert">Images are loaded from their original address on the internet.<//>`}
  </div>`;
}

/** Angka yang diketik bebas. Selama belum terbaca sebagai angka, aturannya menunggu. */
function NumBox({ label, value, pct, onValue }) {
  const plain = (v) => (v === undefined ? "" : String(pct ? Number((v * 100).toPrecision(12)) : v).replace(".", prefs.number_style === "id" ? "," : "."));
  const [text, set] = useState(() => plain(value));
  const read = (t) => { const n = readNum(t); return n === null || Number.isNaN(n) ? undefined : pct ? n / 100 : n; };
  useEffect(() => { if (read(text) !== value) set(plain(value)); }, [value, pct]);
  return html`<${Field} label=${label} error=${text.trim() && read(text) === undefined && "Type a number."}><${Input} value=${text} inputmode="decimal" onInput=${(t) => { set(t); onValue(read(t)); }} /><//>`;
}

/** Penyunting satu aturan warna sel. */
function RuleBox({ rule, cols, formats, set, onUp, onDrop }) {
  const c = cols.find((o) => o.name === rule.col), kind = kindOf(c), n = needs(rule.op), pct = kind === "num" && isPct(c, formats?.[c.name]);
  const move = (name) => { const to = cols.find((o) => o.name === name); set(kindOf(to) === kind ? { ...rule, col: name } : { col: name, op: opsOf(to)[0][0], tone: rule.tone }); };
  const box = (k, label) => { const on = (v) => set({ ...rule, [k]: v }); return kind === "num" ? html`<${NumBox} key=${rule.col + k} label=${label + (pct ? " (%)" : "")} value=${rule[k]} pct=${pct} onValue=${on} />` : html`<${Field} key=${rule.col + k} label=${label}><${Input} type=${kind === "time" ? "date" : "text"} value=${rule[k]} onInput=${(v) => on(v || undefined)} /><//>`; };
  return html`<div class="fmt">
    <${Field} label="Column"><${Select} value=${rule.col} options=${cols.map((o) => ({ value: o.name, label: o.label }))} onChange=${move} /><//>
    <${Field} label="Condition"><${Select} value=${rule.op} options=${opsOf(c).map(([value, label]) => ({ value, label }))} onChange=${(op) => set({ ...rule, op })} /><//>
    ${n === 1 && box("a", kind === "time" ? "Date" : "Value")}
    ${n === 2 && html`<div class="two">${box("a", "From")}${box("b", "To")}</div>`}
    <div class="field"><span class="field-label">Color</span><div class="tones" role="radiogroup" aria-label="Color">${TONES.map(([t, name]) => html`<button type="button" role="radio" key=${t} class=${"tone-" + t} aria-checked=${rule.tone === t} aria-label=${name} title=${name} onClick=${() => set({ ...rule, tone: t })}></button>`)}</div></div>
    <div class="rule-foot">${onUp && html`<${Btn} small icon="arrowUp" onClick=${onUp}>Move up<//>`}<${Btn} small icon="trash" onClick=${onDrop}>Remove<//></div>
  </div>`;
}

/** Daftar aturan warna sel. Aturan untuk kolom yang sedang tidak ada tetap disimpan, hanya tidak ditampilkan. */
function Rules({ cols, hide = [], list = [], formats, save }) {
  const [open, setOpen] = useState(null);
  const shown = list.map((r, i) => i).filter((i) => cols.some((c) => c.name === list[i].col));
  const put = (l) => save(l.length ? l : undefined);
  const add = () => {
    const free = cols.filter((c) => !hide.includes(c.name)), c = free.find((o) => kindOf(o) === "num" && !isKey(o)) || free[0] || cols[0];
    put([...list, { col: c.name, op: opsOf(c)[0][0], tone: "bad" }]);
    setOpen(list.length);
  };
  const twice = shown.some((i, k) => shown.slice(k + 1).some((j) => list[i].col === list[j].col));
  return html`<section><h4>Cell colors</h4>
    ${shown.length > 0 && html`<ul class="fmts">${shown.map((i, k) => { const r = list[i], c = cols.find((o) => o.name === r.col); return html`<li key=${i}><button type="button" class="menu-item" aria-expanded=${open === i} onClick=${() => setOpen(open === i ? null : i)}><i class=${"swatch tone-" + r.tone}></i><span class="grow">${ruleText(r, c, formats?.[c.name])}</span><${Icon} n=${open === i ? "chevUp" : "chevDown"} size=${14} /></button>
      ${open === i && html`<${RuleBox} rule=${r} cols=${cols} formats=${formats} set=${(n) => put(list.map((o, j) => (j === i ? n : o)))} onDrop=${() => { put(list.filter((_, j) => j !== i)); setOpen(null); }}
        onUp=${k > 0 && (() => { const to = shown[k - 1], l = [...list]; [l[to], l[i]] = [l[i], l[to]]; put(l); setOpen(to); })} />`}</li>`; })}</ul>`}
    ${twice && html`<p class="field-hint">If several rules fit a cell, the top one is used.</p>`}
    <div><${Btn} small icon="plus" onClick=${add}>Add a rule<//></div></section>`;
}

const HUES = ["Blue", "Orange", "Teal", "Yellow", "Plum", "Sky"];
/** Pilihan warna untuk tiap deret. Enam warna ini sudah diuji terbedakan, jadi tidak ada warna bebas. */
function Hues({ list, set, reset }) {
  // Warna yang sudah dipakai deret lain ditukar supaya tidak ada dua deret yang kembar.
  const choose = (key, was, n) => { const twin = list.find((o) => o.key !== key && o.slot === n); set({ [key]: n, ...(twin ? { [twin.key]: was } : {}) }); };
  return html`<section><h4>Colors</h4><ul class="hues">${list.map((o) => html`<li key=${o.key}><span title=${o.name}>${o.name}</span><div role="radiogroup" aria-label=${`Color of ${o.name}`}>${HUES.map((n, i) => html`<button type="button" role="radio" aria-checked=${o.slot === i} aria-label=${n} title=${n} style=${{ background: color(i) }} onClick=${() => choose(o.key, o.slot, i)}></button>`)}</div></li>`)}</ul>${reset && html`<button type="button" class="link" onClick=${reset}>Use automatic colors</button>`}</section>`;
}
/** Deret yang sedang tampil dan bisa diganti warnanya. */
function painted(res, viz, type, ask, id) {
  if (["table", "pivot", "heat", "number"].includes(type)) return [];
  if (type === "waterfall") return WAYS.map(([key, name, slot]) => ({ key, name, slot: viz.paint?.[key] ?? slot }));
  const { cols, rows } = res, p = parts(res, viz, type, ask), whole = ["share", "pie"].includes(type), by = whole || type === "flow" ? p.x : ["funnel", "trend", "gauge", "box"].includes(type) || changes(type, cols, p, viz) ? null : type === "scatter" ? (viz.by ? p.by : null) : p.by;
  const set = slotsOf.get(id ?? "draft")?.sets.get(painter(type, cols, p));
  const all = by !== null && by >= 0 ? [...new Map(rows.map((r) => [keyOf(r[by]), r[by]])).entries()].map(([key, v]) => ({ key, name: v === null ? "(empty)" : show(v, cols[by]) }))
    : type === "scatter" ? [{ key: "", name: "Points" }] : (["trend", "gauge", "funnel", "box"].includes(type) ? p.ys.slice(0, 1) : p.ys).map((i) => ({ key: "m:" + cols[i].name, name: cols[i].label }));
  return all.map((o) => ({ ...o, slot: set?.get(o.key) ?? (["trend", "gauge", "box"].includes(type) ? 0 : undefined) })).filter((o) => o.slot !== undefined && o.slot >= 0 && o.slot < COLORS).slice(0, 12);
}

const GLYPHS = ["trend", "money", "receipt", "bag", "users", "box", "store", "truck", "star", "heart", "percent", "target", "number", "clock", "calendar"];

/** Panel pengaturan tampilan. */
export function VizPanel({ res, viz, setViz, ask, id }) {
  const type = viz.type && !blocked(viz.type, res) ? viz.type : autoShape(res);
  const { cols } = res;
  const up = (patch) => { const n = { ...viz, ...patch }; for (const k of Object.keys(n)) if (n[k] === undefined) delete n[k]; setViz(n); };
  const r = roles(cols, { ...viz, type }, res.rows), duo = type === "combo";
  const clash = r.ys.slice(duo ? 1 : 0).some((i, _, a) => !together(cols, res.rows, a[0], i));
  const [open, setOpen] = useState(null);
  const names = (list, blank) => [...(blank ? [{ value: "", label: blank }] : []), ...list.map((i) => ({ value: cols[i].name, label: cols[i].label }))];
  const all = cols.map((_, i) => i), numeric = all.filter((i) => isNum(cols[i].ty));
  const plot = ["line", "area", "bar", "combo"].includes(type), axis = plot || ["row", "share", "pie", "funnel", "scatter", "flow", "waterfall", "box"].includes(type);
  const adds = type === "waterfall" && summable(ask, cols, r.ys[0]), rises = type === "waterfall" && (!adds || viz.steps === "change");
  const over = clocked(cols[r.by]) && r.x >= 0 && !clocked(cols[r.x]), shift = changes(type, cols, r, viz), hues = painted(res, viz, type, ask, id);
  const says = ["line", "area", "bar", "share", "pie", "funnel", "heat", "flow", "waterfall", "box"].includes(type), alone = type === "bar" && r.by === null && r.ys.length === 1 && !cols[r.x]?.bin_width && (!res.versus || res.versus.how === "step");
  const fmtFor = (i) => { const c = cols[i]; return html`<li key=${c.name}><button type="button" class="menu-item" aria-expanded=${open === c.name} onClick=${() => setOpen(open === c.name ? null : c.name)}><span class="grow">${c.label}</span><${Icon} n=${open === c.name ? "chevUp" : "chevDown"} size=${14} /></button>
    ${open === c.name && html`<${FormatBox} c=${c} f=${viz.formats?.[c.name] || {}} set=${(f) => up({ formats: { ...(viz.formats || {}), [c.name]: f } })} />`}</li>`; };
  return html`<div class="vizp">
    <${ShapePicker} res=${res} type=${type} onPick=${(t) => up({ type: t })} />
    ${axis && html`<section><h4>Axes and measures</h4>
      <${Field} label=${type === "scatter" ? "Horizontal axis" : type === "flow" ? "From" : type === "share" || type === "pie" || type === "funnel" ? "Parts" : "Axis"}><${Select} value=${cols[type === "scatter" ? numeric.find((i) => cols[i].name === viz.x) ?? numeric[0] : r.x]?.name} options=${names(type === "scatter" ? numeric : all.filter((i) => !(r.nums.includes(i) && cols[i].role === "metric") && !extra(cols[i])))} onChange=${(v) => up({ x: v })} /><//>
      ${["scatter", "share", "pie", "funnel", "flow", "waterfall", "box"].includes(type) || r.by !== null ? html`<${Field} label="Measures"><${Select} value=${cols[type === "scatter" ? (viz.y || []).map((n) => all.find((i) => cols[i].name === n)).find((i) => i !== undefined) ?? numeric[1] : r.ys[0]]?.name} options=${names(numeric.filter((i) => type === "scatter" || (i !== r.x && !extra(cols[i]))))} onChange=${(v) => up({ y: [v] })} /><//>`
        : r.nums.length > 1 && html`<div class="field"><span class="field-label">Measures</span>${r.nums.filter((i) => i !== r.x).map((i) => html`<label class="check"><input type="checkbox" checked=${r.ys.includes(i)} onChange=${(e) => { const n = e.target.checked ? (duo ? [...r.ys, i] : [...r.ys, i].sort((a, b) => a - b)) : r.ys.filter((k) => k !== i); if (n.length > (duo ? 1 : 0)) up({ y: n.map((k) => cols[k].name) }); }} /><span>${cols[i].label}</span></label>`)}${clash && html`<${Note}>The values are far apart, so the small ones are barely visible. Two separate charts would be clearer.<//>`}</div>`}
      ${duo && html`<${Field} label="Drawn as bars"><${Select} value=${cols[r.ys[0]].name} options=${names(r.ys)} onChange=${(v) => up({ y: [v, ...r.ys.map((i) => cols[i].name).filter((n) => n !== v)] })} /><//>`}
      ${((plot && !duo) || type === "row" || type === "scatter") && all.filter((i) => i !== r.x && !r.ys.includes(i) && !(cols[i].role === "metric") && !extra(cols[i])).length > 0 && html`<${Field} label="Color by"><${Select} value=${r.by === null ? "" : cols[r.by].name} options=${names(all.filter((i) => i !== r.x && cols[i].role !== "metric" && !extra(cols[i]) && !(isNum(cols[i].ty) && cols[i].role === "raw")), "None")} onChange=${(v) => up({ by: v })} /><//>`}
    </section>`}
    ${(plot || type === "row") && html`<section><h4>Display</h4>
      ${type !== "line" && !duo && (r.by !== null || r.ys.length > 1) && html`<div class="field"><span class="field-label">Stacking</span><${Seg} label="Stacking" value=${viz.stack === true || (type === "row" && !viz.stack) || (viz.stack === "change" && !shift) ? "stack" : viz.stack || "none"} options=${[...(type === "row" ? [] : [{ value: "none", label: "None" }]), { value: "stack", label: "Stacked" }, { value: "full", label: "100%" }, ...(type === "row" && over ? [{ value: "change", label: "Change" }] : [])]} onChange=${(v) => up({ stack: v })} /></div>`}
      <div class="field"><span class="field-label">Numbers on chart</span><${Seg} label="Numbers on chart" value=${viz.labels || "auto"} options=${[{ value: "auto", label: "Automatic" }, { value: "all", label: "All" }, { value: "none", label: "None" }]} onChange=${(v) => up({ labels: v })} /></div>
      ${type === "line" && html`<${Switch} on=${!!viz.zero} onChange=${(v) => up({ zero: v || undefined })} label="Always start the axis at zero" />`}
      ${plot && timely(cols[r.x]) && (type === "line" || duo || viz.stack !== "full") && html`<${Switch} on=${!!viz.trendline} onChange=${(v) => up({ trendline: v || undefined })} label="Trend line" />`}
      ${plot && type !== "bar" && html`<${Field} label="Times with no data"><${Select} value=${viz.missing || ""} options=${[{ value: "", label: "Zero for sums, connected for the rest" }, { value: "gap", label: "Leave a gap" }]} onChange=${(v) => up({ missing: v || undefined })} /><//>`}
      ${plot && html`<div class="two"><${Field} label="Goal line"><${Input} type="number" value=${viz.goal?.value} placeholder="None" onInput=${(v) => up({ goal: v === "" ? undefined : { ...(viz.goal || {}), value: v } })} /><//>${viz.goal && html`<${Field} label="Goal name"><${Input} value=${viz.goal.label} placeholder="Target" onInput=${(v) => up({ goal: { ...viz.goal, label: v } })} /><//>`}</div>`}
    </section>`}
    ${type === "waterfall" && html`<section><h4>Waterfall</h4>
      ${adds ? html`<div class="field"><span class="field-label">Each bar shows</span><${Seg} label="Each bar shows" value=${viz.steps || "value"} options=${[{ value: "value", label: "The value" }, { value: "change", label: "The change" }]} onChange=${(v) => up({ steps: v === "change" ? v : undefined })} /></div>` : html`<p class="field-hint">${cols[r.ys[0]].label} can't be added up, so each bar shows the change from the one before.</p>`}
      <div class="field"><span class="field-label">Numbers on chart</span><${Seg} label="Numbers on chart" value=${viz.labels || "auto"} options=${[{ value: "auto", label: "Automatic" }, { value: "all", label: "All" }, { value: "none", label: "None" }]} onChange=${(v) => up({ labels: v })} /></div>
      <${Switch} on=${viz.totals !== false} onChange=${(v) => up({ totals: v ? undefined : false })} label=${rises ? "End bar" : "Total bar"} /></section>`}
    ${type === "box" && html`<section><h4>Box plot</h4>
      <${Switch} on=${viz.far !== false} onChange=${(v) => up({ far: v ? undefined : false })} label="Show far-off values as dots" />
      <${Switch} on=${!!viz.zero} onChange=${(v) => up({ zero: v || undefined })} label="Always start the axis at zero" /></section>`}
    ${(says || alone) && html`<section><h4>Emphasis</h4>
      ${says && html`<${Switch} on=${viz.head !== false} onChange=${(v) => up({ head: v ? undefined : false })} label="Headline above the chart" />`}
      ${(alone || type === "heat") && html`<${Switch} on=${viz.spot !== false} onChange=${(v) => up({ spot: v ? undefined : false })} label="Highlight the highest value" />`}</section>`}
    ${isKpi(type) && html`<section><h4>Icon on dashboards</h4><div class="glyphs" role="radiogroup" aria-label="Icon"><button type="button" role="radio" class="auto" aria-checked=${!viz.icon} onClick=${() => up({ icon: undefined })}>Auto</button>${GLYPHS.map((g) => html`<button type="button" role="radio" key=${g} aria-checked=${viz.icon === g} aria-label=${g} title=${g} onClick=${() => up({ icon: g })}><${Icon} n=${g} size=${17} /></button>`)}</div></section>`}
    ${hues.length > 0 && html`<${Hues} list=${hues} set=${(p) => up({ paint: { ...(viz.paint || {}), ...p } })} reset=${viz.paint && (() => { forgetColors(id); up({ paint: undefined, colors: undefined }); })} />`}
    ${(type === "trend" || shift || rises || (res.versus && ["table", "number", "gauge", "row", "line", "area", "bar"].includes(type)) || (viz.head !== false && plot && !duo && clocked(cols[r.x]))) && html`<section><h4>Good direction</h4><${Seg} label="Good direction" value=${viz.good || "up"} options=${[{ value: "up", label: "Up", icon: "arrowUp" }, { value: "down", label: "Down", icon: "arrowDown" }]} onChange=${(v) => up({ good: v })} /></section>`}
    ${type === "gauge" && html`<section><h4>Bounds</h4><div class="two"><${Field} label="Lowest"><${Input} type="number" value=${viz.min ?? 0} onInput=${(v) => up({ min: v === "" ? undefined : Number(v) })} /><//><${Field} label="Highest"><${Input} type="number" value=${viz.max ?? 100} onInput=${(v) => up({ max: v === "" ? undefined : Number(v) })} /><//></div></section>`}
    ${type === "heat" && html`<section><h4>Heatmap</h4><${Field} label="Columns across"><${Select} value=${viz.pivotCol || cols[r.dims[r.dims.length - 1]].name} options=${names(r.dims)} onChange=${(v) => up({ pivotCol: v })} /><//></section>`}
    ${type === "pivot" && html`<section><h4>Pivot table</h4><${Field} label="Columns across"><${Select} value=${viz.pivotCol || cols[r.dims[r.dims.length - 1]].name} options=${names(r.dims)} onChange=${(v) => up({ pivotCol: v })} /><//><${Switch} on=${viz.heat !== false} onChange=${(v) => up({ heat: v ? undefined : false })} label="Color cells by value" /></section>`}
    ${type === "table" && html`<section><h4>Visible columns</h4><ul class="colset">${all.map((i) => { const c = cols[i], on = !(viz.hide || []).includes(c.name); return html`<li key=${c.name}><label class="check"><input type="checkbox" checked=${on} onChange=${(e) => up({ hide: e.target.checked ? (viz.hide || []).filter((n) => n !== c.name) : [...(viz.hide || []), c.name] })} /><span>${c.label}</span></label></li>`; })}</ul></section>`}
    ${type === "table" && cols.length > 0 && html`<${Rules} cols=${cols} hide=${viz.hide} list=${viz.rules} formats=${viz.formats} save=${(rules) => up({ rules })} />`}
    <section><h4>Value format</h4><ul class="fmts">${(type === "table" ? all : [...new Set([...r.ys, ...(plot || type === "row" ? [] : [])])]).map(fmtFor)}</ul></section>
  </div>`;
}
