// Tabel yang tetap ringan untuk ribuan baris, dan tabel silang.
import { html, useState, useMemo, useEffect, useSize, cls } from "./kit.js";
import { show, isNum, isPct, num } from "./format.js";
import { textWidth, verdict } from "./charts.js";
import { Icon } from "./ui.js";
import { ready, fits, ruleText } from "./rules.js";
import { typeIcon } from "./model.js";

const ROW = 34, HEAD = 36;
const right = (c, f) => isNum(c.ty) && !c.bucket && f.style !== "plain" || !!c.bin_width;
const safeUrl = (v) => /^https?:\/\//i.test(v);

function Cell({ v, c, f, good }) {
  if (v === null || v === undefined) return html`<span class="nil">\u2013</span>`;
  if (c.role === "change" && isPct(c, f)) return html`<${Delta} v=${v} good=${good}>${show(Math.abs(v), c, f)}<//>`;
  const t = show(v, c, f);
  if (typeof v === "string" && !c.bucket) {
    if (f.style === "image" && safeUrl(v)) return html`<img src=${v} alt="" loading="lazy" referrerpolicy="no-referrer" />`;
    if ((c.semantic === "url" || f.style === "link") && safeUrl(v)) return html`<a href=${v} target="_blank" rel="noopener noreferrer" onClick=${(e) => e.stopPropagation()}>${t}</a>`;
    if (c.semantic === "email" || f.style === "email") return html`<a href=${"mailto:" + encodeURIComponent(v)} onClick=${(e) => e.stopPropagation()}>${t}</a>`;
  }
  if (typeof v === "boolean") return html`<span class=${cls("yn", v && "yes")}>${t}</span>`;
  return t;
}

/** Naik atau turun sekian persen, dengan panah supaya artinya tidak bergantung pada warna. */
const Delta = ({ v, good, children }) => html`<span class=${cls("delta", verdict(v, good))}>${v !== 0 && html`<${Icon} n=${v > 0 ? "arrowUp" : "arrowDown"} size=${12} />`}${children}</span>`;

/** Urutkan salinan baris di layar tanpa menjalankan kueri lagi. */
export function sortRows(rows, i, desc, col) {
  const val = isNum(col.ty) ? (v) => (v === null ? null : Number(v)) : (v) => v;
  const s = rows.map((r) => r).sort((a, b) => {
    const x = val(a[i]), y = val(b[i]);
    if (x === null || x === undefined) return y === null || y === undefined ? 0 : 1;
    if (y === null || y === undefined) return -1;
    const d = typeof x === "string" && typeof y === "string" ? x.localeCompare(y, "en", { numeric: true }) : x < y ? -1 : x > y ? 1 : 0;
    return desc ? -d : d;
  });
  return s;
}

/**
 * res: {cols, rows}. hide: nama kolom yang disembunyikan. order: urutan nama kolom.
 * onHead(col, el), onCell({col, value, row, el}), onRow(row): semuanya opsional.
 * good: arah yang bagus untuk kolom perubahan. rules: aturan warna sel. Kalau beberapa cocok untuk satu sel, yang paling atas yang dipakai.
 */
export function Table({ res, formats = {}, hide = [], order, rules, good, sort, onHead, onCell, onRow, mini, widths, onWidth }) {
  const { cols, rows } = res;
  const [box, { w, h }] = useSize();
  const [top, setTop] = useState(0);
  const [drag, setDrag] = useState(null);
  const [cur, setCur] = useState(null);
  const vis = useMemo(() => {
    const idx = cols.map((_, i) => i).filter((i) => !hide.includes(cols[i].name));
    if (order?.length) {
      const pos = (i) => { const p = order.indexOf(cols[i].name); return p < 0 ? 1e6 + i : p; };
      idx.sort((a, b) => pos(a) - pos(b));
    }
    return idx;
  }, [cols, hide, order]);
  const tones = useMemo(() => cols.map((c) => (rules || []).filter((r) => r.col === c.name && ready(r, c))), [cols, rules]);
  // Lebar kolom dikira dari isi 80 baris pertama. Sel berwarna ditebalkan, jadi butuh tempat lebih.
  const size = useMemo(() => vis.map((i) => {
    const c = cols[i], f = formats[c.name] || {};
    if (widths?.[c.name]) return widths[c.name];
    const font = `${tones[i].length ? 600 : 450} 13px 'Hanken Grotesk'`;
    let m = textWidth(f.title || c.label, "650 12.5px 'Hanken Grotesk'") + (mini ? 28 : 48);
    for (let r = 0; r < Math.min(80, rows.length); r++) {
      const v = rows[r][i];
      if (v !== null && v !== undefined) m = Math.max(m, textWidth(String(show(v, c, f)).slice(0, 80), font) + (c.role === "change" ? 42 : 28));
    }
    return Math.round(Math.max(64, Math.min(320, m)));
  }), [vis, rows, formats, widths, tones, mini]);
  const lead = onRow ? 34 : 0;
  // Sisa lebarnya dibagi ke kolom yang tidak diatur sendiri, sebanding dengan isinya, supaya tabel mengisi tempatnya.
  const full = useMemo(() => {
    const own = vis.map((i) => !!widths?.[cols[i].name]), spare = w - lead - size.reduce((a, b) => a + b, 0), auto = size.reduce((a, s, k) => a + (own[k] ? 0 : s), 0);
    return spare > 0 && auto ? size.map((s, k) => (own[k] ? s : Math.floor(s + (spare * s) / auto))) : size;
  }, [size, w, lead, widths]);
  const live = drag ? full.map((s, k) => (k === drag.k ? drag.w : s)) : full;
  const total = live.reduce((a, b) => a + b, lead);
  const from = Math.max(0, Math.floor(top / ROW) - 6), to = Math.min(rows.length, Math.ceil((top + h) / ROW) + 6);
  const grid = (lead ? `${lead}px ` : "") + live.map((x) => x + "px").join(" ") + " minmax(0,1fr)";
  const start = (k) => (e) => {
    e.preventDefault(); e.stopPropagation();
    const x0 = e.clientX, w0 = full[k];
    const move = (ev) => setDrag({ k, w: Math.max(48, w0 + ev.clientX - x0) });
    const up = (ev) => { removeEventListener("pointermove", move); removeEventListener("pointerup", up); setDrag(null); onWidth?.(cols[vis[k]].name, Math.max(48, Math.round(w0 + ev.clientX - x0))); };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
  };
  useEffect(() => { if (box.current) box.current.scrollTop = 0; setTop(0); }, [rows]);
  const keys = (e) => {
    const d = { ArrowDown: [1, 0], ArrowUp: [-1, 0], ArrowRight: [0, 1], ArrowLeft: [0, -1], PageDown: [12, 0], PageUp: [-12, 0] }[e.key];
    if (!d && !(e.key === "Enter" && cur)) return;
    if (!d) return void box.current.querySelector(".td.cur")?.click();
    e.preventDefault();
    const n = { r: Math.max(0, Math.min(rows.length - 1, (cur?.r ?? -1) + d[0] + (cur ? 0 : d[0] ? 0 : 1))), k: Math.max(0, Math.min(vis.length - 1, (cur?.k ?? 0) + d[1])) };
    setCur(n);
    const b = box.current, y = n.r * ROW, x = lead + live.slice(0, n.k).reduce((a, s) => a + s, 0);
    if (y < b.scrollTop) b.scrollTop = y;
    else if (y + ROW + HEAD > b.scrollTop + b.clientHeight) b.scrollTop = y + ROW + HEAD - b.clientHeight;
    if (x < b.scrollLeft) b.scrollLeft = x;
    else if (x + live[n.k] > b.scrollLeft + b.clientWidth) b.scrollLeft = x + live[n.k] - b.clientWidth;
  };
  return html`<div class=${cls("table", mini && "mini")} ref=${box} tabindex="0" role="grid" aria-rowcount=${rows.length + 1} aria-colcount=${vis.length} data-cut=${res.truncated ? "1" : undefined} aria-label="Result table" onScroll=${(e) => setTop(e.currentTarget.scrollTop)} onKeyDown=${keys}>
    <div class="tr th" role="row" style=${{ gridTemplateColumns: grid, minWidth: total + "px" }}>
      ${lead ? html`<span class="lead"></span>` : null}
      ${vis.map((i, k) => {
        const c = cols[i], f = formats[c.name] || {}, s = sort?.(c, i);
        return html`<div role="columnheader" aria-sort=${s ? (s === "desc" ? "descending" : "ascending") : "none"} key=${c.name} class=${cls("hcell", right(c, f) && "num")}>
          <button type="button" title=${c.label} disabled=${!onHead} onClick=${(e) => onHead?.(c, e.currentTarget, i)}>${!mini && !right(c, f) && html`<${Icon} n=${typeIcon(c)} size=${13} />`}<span>${f.title || c.label}</span>${s && html`<${Icon} n=${s === "desc" ? "arrowDown" : "arrowUp"} size=${12} />`}</button>
          ${onWidth && html`<i class="grab" onPointerDown=${start(k)}></i>`}
        </div>`;
      })}<span></span>
    </div>
    <div class="tbody" style=${{ height: rows.length * ROW + "px", minWidth: total + "px" }}>
      ${rows.slice(from, to).map((r, n) => {
        const ri = from + n;
        return html`<div class="tr" role="row" aria-rowindex=${ri + 2} key=${ri} style=${{ gridTemplateColumns: grid, transform: `translateY(${ri * ROW}px)` }}>
          ${lead ? html`<button type="button" class="lead" tabindex="-1" aria-label="Open row details" title="Open row details" onClick=${() => onRow(r)}><${Icon} n="expand" size=${12} /></button>` : null}
          ${vis.map((i, k) => {
            const c = cols[i], f = formats[c.name] || {}, v = r[i], tone = tones[i].find((t) => fits(t, v, c));
            return html`<div role="gridcell" key=${c.name} class=${cls("td", right(c, f) && "num", onCell && "hot", tone && "tone tone-" + tone.tone, cur?.r === ri && cur.k === k && "cur")} title=${(v === null || v === undefined ? "Empty" : String(v).slice(0, 600)) + (tone ? "\n" + ruleText(tone, c, f) : "")} onClick=${onCell && ((e) => { setCur({ r: ri, k }); onCell({ col: c, value: v, row: r, x: e.clientX || e.currentTarget.getBoundingClientRect().left + 20, y: e.clientY || e.currentTarget.getBoundingClientRect().bottom }); })}><${Cell} v=${v} c=${c} f=${f} good=${good} /></div>`;
          })}<span></span>
        </div>`;
      })}
    </div>
    ${!rows.length && html`<p class="table-none">No matching rows.</p>`}
  </div>`;
}

const kid = (v) => (v === null ? "\u0000" : typeof v + ":" + v);
const cmp = (a, b) => (a === null ? 1 : b === null ? -1 : typeof a === "string" && typeof b === "string" ? a.localeCompare(b, "en", { numeric: true }) : a - b);

/** Tabel silang. pick: {rows: [i], col: i, val: i}; total hanya kalau nilainya boleh dijumlahkan. */
export function Pivot({ res, pick, formats = {}, total, heat = true, onPick }) {
  const { cols, rows } = res;
  const m = useMemo(() => {
    const cs = new Map(), rs = new Map();
    let lo = Infinity, hi = -Infinity;
    for (const r of rows) {
      const ck = pick.col >= 0 ? kid(r[pick.col]) : "", rk = pick.rows.map((i) => kid(r[i])).join("\u0002");
      if (!cs.has(ck)) cs.set(ck, { k: ck, v: pick.col >= 0 ? r[pick.col] : null, sum: 0 });
      if (!rs.has(rk)) rs.set(rk, { k: rk, vs: pick.rows.map((i) => r[i]), cells: new Map(), sum: 0 });
      const v = r[pick.val] === null ? null : Number(r[pick.val]);
      rs.get(rk).cells.set(ck, v);
      rs.get(rk).sum += v || 0;
      cs.get(ck).sum += v || 0;
      if (v !== null) { lo = Math.min(lo, v); hi = Math.max(hi, v); }
    }
    return { cs: [...cs.values()].sort((a, b) => cmp(a.v, b.v)), rs: [...rs.values()].sort((a, b) => { for (let i = 0; i < a.vs.length; i++) { const d = cmp(a.vs[i], b.vs[i]); if (d) return d; } return 0; }), lo, hi };
  }, [res, pick.col, pick.val, pick.rows.join()]);
  const vc = cols[pick.val], f = formats[vc.name] || {};
  const wash = (v) => (heat && v !== null && m.hi > m.lo ? `color-mix(in srgb, var(--c1) ${(4 + ((v - m.lo) / (m.hi - m.lo)) * 34).toFixed(1)}%, transparent)` : undefined);
  const MAXC = 200, MAXR = 1000;
  const cs = m.cs.slice(0, MAXC), rs = m.rs.slice(0, MAXR);
  const dims = (r, c) => [...pick.rows.map((i, k) => ({ col: cols[i], value: r.vs[k] })), ...(c && pick.col >= 0 ? [{ col: cols[pick.col], value: c.v }] : [])];
  return html`<div class="pivot" tabindex="0" role="region" aria-label="Pivot table" data-rows=${m.rs.length} data-cols=${pick.rows.length + m.cs.length + (total && pick.col >= 0 ? 1 : 0)}><table>
    <thead><tr>${pick.rows.map((i) => html`<th scope="col" class="rh">${cols[i].label}</th>`)}${cs.map((c) => html`<th scope="col" key=${c.k}>${pick.col < 0 ? vc.label : c.v === null ? "(empty)" : show(c.v, cols[pick.col])}</th>`)}${total && pick.col >= 0 && html`<th scope="col" class="sum">Total</th>`}</tr></thead>
    <tbody>${rs.map((r, ri) => html`<tr key=${r.k}>${r.vs.map((v, k) => html`<th scope="row" class="rh">${k < r.vs.length - 1 && ri > 0 && rs[ri - 1].vs.slice(0, k + 1).every((o, j) => o === r.vs[j]) ? "" : v === null ? "(empty)" : show(v, cols[pick.rows[k]])}</th>`)}
      ${cs.map((c) => { const v = r.cells.get(c.k); return html`<td key=${c.k} style=${{ background: v === undefined ? undefined : wash(v) }} class=${onPick && v !== undefined ? "hot" : ""} onClick=${(e) => onPick && v !== undefined && onPick({ dims: dims(r, c), x: e.clientX, y: e.clientY })}>${v === undefined || v === null ? html`<span class="nil">\u2013</span>` : show(v, vc, f)}</td>`; })}
      ${total && pick.col >= 0 && html`<td class="sum">${show(r.sum, vc, f)}</td>`}</tr>`)}</tbody>
    ${total && rs.length > 1 && html`<tfoot><tr><th scope="row" class="rh" colspan=${Math.max(1, pick.rows.length)}>Total</th>${cs.map((c) => html`<td key=${c.k}>${show(c.sum, vc, f)}</td>`)}${pick.col >= 0 && html`<td class="sum">${show(m.rs.reduce((a, r) => a + r.sum, 0), vc, f)}</td>`}</tr></tfoot>`}
  </table>${(m.cs.length > MAXC || m.rs.length > MAXR) && html`<p class="muted pad">Showing ${num(rs.length)} of ${num(m.rs.length)} rows and ${num(cs.length)} of ${num(m.cs.length)} columns.</p>`}</div>`;
}
