// Memilih bentuk tampilan yang pas, menggambarnya, dan panel pengaturannya.
import { html, useState, useMemo, cls } from "./kit.js";
import { isNum, isTime, show, count } from "./format.js";
import { Cartesian, Duo, RowBars, Share, Pie, Funnel, Scatter, BigNumber, Trend, Meter, shape } from "./charts.js";
import { Table, Pivot, sortRows } from "./grid.js";
import { additive } from "./model.js";
import { Icon, Select, Input, Field, Switch, Seg, Empty, Note } from "./ui.js";

export const SHAPES = [
  ["table", "Table", "table"], ["number", "Number", "number"], ["trend", "Trend", "trend"], ["gauge", "Gauge", "gauge"], ["line", "Line", "line"], ["area", "Area", "area"], ["bar", "Bar", "bar"], ["combo", "Bar + line", "combo"], ["row", "Horizontal bar", "row"],
  ["share", "Composition", "stacked"], ["pie", "Pie", "pie"], ["scatter", "Scatter", "scatter"], ["funnel", "Funnel", "funnel"], ["pivot", "Pivot table", "pivot"],
];
export const shapeIcon = (t) => SHAPES.find((s) => s[0] === t)?.[2] || "table";
const PLOTS = ["line", "area", "bar", "combo", "row", "share", "pie", "funnel"];

const isKey = (c) => ["pk", "fk", "latitude", "longitude"].includes(c.semantic);

const span = (rows, i) => { let m = 0; for (const r of rows) m = Math.max(m, Math.abs(Number(r[i])) || 0); return m; };
/** Dua ukuran masih enak dibaca dalam satu sumbu kalau satuannya sama dan besarnya tidak terpaut jauh. */
export function together(cols, rows, a, b) {
  const unit = (i) => (["money", "percent"].includes(cols[i].semantic) ? cols[i].semantic : "");
  if (unit(a) !== unit(b)) return false;
  const [x, y] = [span(rows, a), span(rows, b)];
  return !x || !y || Math.max(x, y) / Math.min(x, y) <= 25;
}

/** Kolom mana jadi sumbu, ukuran, dan pembeda warna. */
export function roles(cols, v = {}, rows = []) {
  const at = (n) => cols.findIndex((c) => c.name === n);
  const tagged = cols.some((c) => c.role === "dim" || c.role === "metric");
  let dims = [], nums = [];
  cols.forEach((c, i) => {
    if (tagged ? c.role === "metric" : isNum(c.ty) && !isKey(c)) nums.push(i);
    else dims.push(i);
  });
  if (tagged) nums = nums.filter((i) => isNum(cols[i].ty) || cols[i].ty === "unknown" || cols[i].ty === "bool");
  // Hasil SQL yang semuanya angka: kolom pertama jadi sumbu.
  if (!tagged && !dims.length && nums.length > 1) dims = [nums.shift()];
  const time = dims.find((i) => isTime(cols[i].ty) || cols[i].bucket);
  let x = v.x && at(v.x) >= 0 ? at(v.x) : time ?? dims[0] ?? -1;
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
  return t ? (nums.length === 1 ? "line" : "table") : nums.length === 1 ? "pivot" : "table";
}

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
  if (type === "pivot" && dims.length < 2) return "Needs two groups.";
  return null;
}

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
 * table: {onHead, onCell, onRow, sort} diteruskan ke tabel.
 */
export function Viz({ res, viz = {}, ask, id, mini, onDrill, table = {}, setViz }) {
  const type = viz.type && !blocked(viz.type, res) ? viz.type : viz.type ? "table" : autoShape(res);
  const { cols, rows } = res;
  const [own, setOwn] = useState(null);
  const pick = useMemo(() => {
    const p = roles(cols, { ...viz, type }, rows), rest = p.dims.filter((i) => i !== p.x);
    // Rata-rata per kota tidak bisa dijumlahkan jadi rata-rata keseluruhan, jadi pemecahnya tetap dipakai.
    if (p.by === null && rest.length === 1 && cols[rest[0]].role === "dim" && !p.ys.every((i) => additive(ask, i - (cols.length - p.nums.length)))) p.by = rest[0];
    return p;
  }, [cols, rows, viz.x, viz.y, viz.by, type, ask]);
  const formats = useMemo(() => {
    const f = { ...(viz.formats || {}) };
    if (viz.decimals !== undefined) for (const i of pick.ys) f[cols[i].name] = { decimals: viz.decimals, ...f[cols[i].name] };
    return f;
  }, [viz.formats, viz.decimals, cols, pick]);
  const opts = { type, cols, formats, stack: viz.stack === true ? "stack" : viz.stack || "none", labels: viz.labels || "auto", goal: viz.goal?.value !== undefined && viz.goal.value !== "" ? { ...viz.goal, value: Number(viz.goal.value) } : null, zero: viz.zero, missing: viz.missing || "line", slots: slots(id, pick.by !== null && pick.by >= 0 ? cols[pick.by].name : "", viz.colors), min: viz.min, max: viz.max, label: viz.label, good: viz.good, exact: viz.exact };
  const model = useMemo(() => {
    if (!PLOTS.includes(type) || pick.x < 0 || !pick.ys.length) return null;
    const whole = ["share", "pie", "funnel"].includes(type), p = whole ? { ...pick, by: null, ys: pick.ys.slice(0, 1) } : pick;
    const nD = pick.dims.length;
    return shape(res, p, { add: (i) => viz.missing !== "gap" && additive(ask, i - (cols.length - pick.nums.length)) && nD > 0, slots: whole ? new Map() : opts.slots });
  }, [res, type, pick, viz.missing, ask]);
  const hit = onDrill && ((e) => {
    if (e.dims) return onDrill(e);
    if (e.row !== undefined) return onDrill({ row: rows[e.row], dims: pick.dims.map((i) => ({ col: cols[i], value: rows[e.row][i] })), x: e.x, y: e.y });
    const dims = [{ col: model.x.col, value: model.x.keys[e.i] }];
    if (pick.by !== null && !e.all && e.s && !e.s.rest && "raw" in e.s) dims.push({ col: cols[pick.by], value: e.s.raw });
    onDrill({ dims, metric: e.s && cols[e.s.ci], value: e.all ? undefined : e.s?.values[e.i], x: e.x, y: e.y });
  });

  if (!rows.length && type !== "table") return html`<${Empty} icon="filter" title="No data">${mini ? "" : "No rows match these choices. Try loosening the filters."}<//>`;
  if (type === "number") return html`<${BigNumber} value=${rows[0]?.[pick.ys[0]]} col=${cols[pick.ys[0]]} f=${formats[cols[pick.ys[0]].name]} label=${mini ? null : viz.label || cols[pick.ys[0]].label} mini=${mini} />`;
  if (type === "gauge") return html`<${Meter} value=${rows[0]?.[pick.ys[0]]} col=${cols[pick.ys[0]]} f=${formats[cols[pick.ys[0]].name]} opts=${opts} mini=${mini} />`;
  if (type === "trend") return html`<${Trend} res=${res} pick=${pick} opts=${opts} mini=${mini} />`;
  if (type === "scatter") {
    const n = cols.map((c, i) => i).filter((i) => isNum(cols[i].ty) && !isKey(cols[i]));
    const at = (k) => cols.findIndex((c) => c.name === k);
    const x = viz.x && isNum(cols[at(viz.x)]?.ty) ? at(viz.x) : n[0] ?? 0, y = (viz.y || []).map(at).find((i) => i >= 0 && i !== x) ?? n.find((i) => i !== x) ?? 1;
    const by = viz.by && at(viz.by) >= 0 ? at(viz.by) : null;
    return html`<${Scatter} res=${res} pick=${{ x, ys: [y], by }} opts=${{ ...opts, nameCol: cols.findIndex((c) => c.semantic === "name" || c.role === "dim") }} onPick=${hit} />`;
  }
  if (type === "pivot") {
    const cs = pick.dims, col = viz.pivotCol && cs.find((i) => cols[i].name === viz.pivotCol) !== undefined ? cs.find((i) => cols[i].name === viz.pivotCol) : cs[cs.length - 1];
    const val = pick.ys[0], k = val - (cols.length - pick.nums.length);
    return html`<${Pivot} res=${res} pick=${{ rows: cs.filter((i) => i !== col), col, val }} formats=${formats} heat=${viz.heat !== false} total=${viz.totals ?? additive(ask, k)} onPick=${hit} />`;
  }
  if (model) {
    const body = type === "combo" ? html`<${Duo} model=${model} opts=${opts} split=${!together(cols, rows, pick.ys[0], pick.ys[1])} onPick=${hit} mini=${mini} />` : type === "row" ? html`<${RowBars} model=${model} opts=${opts} onPick=${hit} />` : type === "share" ? html`<${Share} model=${model} opts=${opts} onPick=${hit} />` : type === "pie" ? html`<${Pie} model=${model} opts=${opts} onPick=${hit} />` : type === "funnel" ? html`<${Funnel} model=${model} opts=${opts} onPick=${hit} />` : html`<${Cartesian} model=${model} opts=${opts} onPick=${hit} mini=${mini} />`;
    return html`${body}${model.hidden > 0 && html`<p class="chart-note">Only the 8 largest series are drawn, ${count(model.hidden, "other is", "others are")} in the table.</p>`}`;
  }
  // Tabel: klik judul kolom bisa mengurutkan hasil di layar kalau tidak ada pengurutan di kueri.
  const local = !table.onHead;
  const i = own ? cols.findIndex((c) => c.name === own.name) : -1;
  const shown = local && i >= 0 ? { ...res, rows: sortRows(rows, i, own.desc, cols[i]) } : res;
  return html`<${Table} res=${shown} formats=${formats} hide=${viz.hide} order=${viz.order} widths=${viz.widths} mini=${mini}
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

const STYLES = (c) => isNum(c.ty) ? [["", c.semantic === "money" ? "Automatic (money)" : "Automatic"], ["number", "Number"], ["money", "Money"], ["percent", "Percent"], ["compact", "Compact (K, M)"], ["plain", "As is"]]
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

/** Panel pengaturan tampilan. */
export function VizPanel({ res, viz, setViz }) {
  const type = viz.type && !blocked(viz.type, res) ? viz.type : autoShape(res);
  const { cols } = res;
  const up = (patch) => { const n = { ...viz, ...patch }; for (const k of Object.keys(n)) if (n[k] === undefined) delete n[k]; setViz(n); };
  const r = roles(cols, { ...viz, type }, res.rows), duo = type === "combo";
  const clash = r.ys.slice(duo ? 1 : 0).some((i, _, a) => !together(cols, res.rows, a[0], i));
  const [open, setOpen] = useState(null);
  const names = (list, blank) => [...(blank ? [{ value: "", label: blank }] : []), ...list.map((i) => ({ value: cols[i].name, label: cols[i].label }))];
  const all = cols.map((_, i) => i), numeric = all.filter((i) => isNum(cols[i].ty));
  const plot = ["line", "area", "bar", "combo"].includes(type), axis = plot || ["row", "share", "pie", "funnel", "scatter"].includes(type);
  const fmtFor = (i) => { const c = cols[i]; return html`<li key=${c.name}><button type="button" class="menu-item" aria-expanded=${open === c.name} onClick=${() => setOpen(open === c.name ? null : c.name)}><span class="grow">${c.label}</span><${Icon} n=${open === c.name ? "chevUp" : "chevDown"} size=${14} /></button>
    ${open === c.name && html`<${FormatBox} c=${c} f=${viz.formats?.[c.name] || {}} set=${(f) => up({ formats: { ...(viz.formats || {}), [c.name]: f } })} />`}</li>`; };
  return html`<div class="vizp">
    <${ShapePicker} res=${res} type=${type} onPick=${(t) => up({ type: t })} />
    ${axis && html`<section><h4>Axes and measures</h4>
      <${Field} label=${type === "scatter" ? "Horizontal axis" : type === "share" || type === "pie" || type === "funnel" ? "Parts" : "Axis"}><${Select} value=${cols[type === "scatter" ? numeric.find((i) => cols[i].name === viz.x) ?? numeric[0] : r.x]?.name} options=${names(type === "scatter" ? numeric : all.filter((i) => !(r.nums.includes(i) && cols[i].role === "metric")))} onChange=${(v) => up({ x: v })} /><//>
      ${type === "scatter" || ["share", "pie", "funnel"].includes(type) || r.by !== null ? html`<${Field} label="Measures"><${Select} value=${cols[type === "scatter" ? (viz.y || []).map((n) => all.find((i) => cols[i].name === n)).find((i) => i !== undefined) ?? numeric[1] : r.ys[0]]?.name} options=${names(numeric.filter((i) => type === "scatter" || i !== r.x))} onChange=${(v) => up({ y: [v] })} /><//>`
        : r.nums.length > 1 && html`<div class="field"><span class="field-label">Measures</span>${r.nums.filter((i) => i !== r.x).map((i) => html`<label class="check"><input type="checkbox" checked=${r.ys.includes(i)} onChange=${(e) => { const n = e.target.checked ? (duo ? [...r.ys, i] : [...r.ys, i].sort((a, b) => a - b)) : r.ys.filter((k) => k !== i); if (n.length > (duo ? 1 : 0)) up({ y: n.map((k) => cols[k].name) }); }} /><span>${cols[i].label}</span></label>`)}${clash && html`<${Note}>The values are far apart, so the small ones are barely visible. Two separate charts would be clearer.<//>`}</div>`}
      ${duo && html`<${Field} label="Drawn as bars"><${Select} value=${cols[r.ys[0]].name} options=${names(r.ys)} onChange=${(v) => up({ y: [v, ...r.ys.map((i) => cols[i].name).filter((n) => n !== v)] })} /><//>`}
      ${((plot && !duo) || type === "row" || type === "scatter") && all.filter((i) => i !== r.x && !r.ys.includes(i) && !(cols[i].role === "metric")).length > 0 && html`<${Field} label="Color by"><${Select} value=${r.by === null ? "" : cols[r.by].name} options=${names(all.filter((i) => i !== r.x && cols[i].role !== "metric" && !(isNum(cols[i].ty) && cols[i].role === "raw")), "None")} onChange=${(v) => up({ by: v })} /><//>`}
    </section>`}
    ${(plot || type === "row") && html`<section><h4>Display</h4>
      ${type !== "line" && !duo && (r.by !== null || r.ys.length > 1) && html`<div class="field"><span class="field-label">Stacking</span><${Seg} label="Stacking" value=${viz.stack === true ? "stack" : viz.stack || "none"} options=${[...(type === "row" ? [] : [{ value: "none", label: "None" }]), { value: "stack", label: "Stacked" }, { value: "full", label: "100%" }]} onChange=${(v) => up({ stack: v })} /></div>`}
      <div class="field"><span class="field-label">Numbers on chart</span><${Seg} label="Numbers on chart" value=${viz.labels || "auto"} options=${[{ value: "auto", label: "Automatic" }, { value: "all", label: "All" }, { value: "none", label: "None" }]} onChange=${(v) => up({ labels: v })} /></div>
      ${type === "line" && html`<${Switch} on=${!!viz.zero} onChange=${(v) => up({ zero: v || undefined })} label="Always start the axis at zero" />`}
      ${plot && type !== "bar" && html`<${Field} label="Times with no data"><${Select} value=${viz.missing || ""} options=${[{ value: "", label: "Zero for sums, connected for the rest" }, { value: "gap", label: "Leave a gap" }]} onChange=${(v) => up({ missing: v || undefined })} /><//>`}
      ${plot && html`<div class="two"><${Field} label="Goal line"><${Input} type="number" value=${viz.goal?.value} placeholder="None" onInput=${(v) => up({ goal: v === "" ? undefined : { ...(viz.goal || {}), value: v } })} /><//>${viz.goal && html`<${Field} label="Goal name"><${Input} value=${viz.goal.label} placeholder="Target" onInput=${(v) => up({ goal: { ...viz.goal, label: v } })} /><//>`}</div>`}
    </section>`}
    ${type === "trend" && html`<section><h4>Good direction</h4><${Seg} label="Good direction" value=${viz.good || "up"} options=${[{ value: "up", label: "Up", icon: "arrowUp" }, { value: "down", label: "Down", icon: "arrowDown" }]} onChange=${(v) => up({ good: v })} /></section>`}
    ${type === "gauge" && html`<section><h4>Bounds</h4><div class="two"><${Field} label="Lowest"><${Input} type="number" value=${viz.min ?? 0} onInput=${(v) => up({ min: v === "" ? undefined : Number(v) })} /><//><${Field} label="Highest"><${Input} type="number" value=${viz.max ?? 100} onInput=${(v) => up({ max: v === "" ? undefined : Number(v) })} /><//></div></section>`}
    ${type === "pivot" && html`<section><h4>Pivot table</h4><${Field} label="Columns across"><${Select} value=${viz.pivotCol || cols[r.dims[r.dims.length - 1]].name} options=${names(r.dims)} onChange=${(v) => up({ pivotCol: v })} /><//><${Switch} on=${viz.heat !== false} onChange=${(v) => up({ heat: v ? undefined : false })} label="Color cells by value" /></section>`}
    ${type === "table" && html`<section><h4>Visible columns</h4><ul class="colset">${all.map((i) => { const c = cols[i], on = !(viz.hide || []).includes(c.name); return html`<li key=${c.name}><label class="check"><input type="checkbox" checked=${on} onChange=${(e) => up({ hide: e.target.checked ? (viz.hide || []).filter((n) => n !== c.name) : [...(viz.hide || []), c.name] })} /><span>${c.label}</span></label></li>`; })}</ul></section>`}
    <section><h4>Value format</h4><ul class="fmts">${(type === "table" ? all : [...new Set([...r.ys, ...(plot || type === "row" ? [] : [])])]).map(fmtFor)}</ul></section>
  </div>`;
}
