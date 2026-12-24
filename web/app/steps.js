// Grafik yang nilainya dihitung dulu sebelum digambar: air terjun dan kotak sebaran.
import { html, useState, useMemo, useSize, cls } from "./kit.js";
import { show, brief, short, date, axisFormat, isTime, isNum, isPct, count, num } from "./format.js";
import { color, textWidth, niceScale, fillKeys, running, keyOf, byValue, timely, tint, small, shift, Tip, Legend, Headline, Tags, Lines, tagsOf, barPath } from "./charts.js";

const CAP = "600 11px 'Hanken Grotesk'", NONE = "Nothing to draw. All the values are empty.";
const finite = (v) => v !== null && v !== undefined && Number.isFinite(Number(v));
/** Bingkai yang dipakai dua grafik ini: skala, letak, dan label sumbunya. n: jumlah tempat. last: nama tempat tambahan di ujung, kalau ada. */
function frame({ x, n, w, h, lo, hi, whole, col, f, formats, top, last }) {
  const scale = niceScale(lo, hi, Math.max(3, Math.min(6, Math.floor(h / 52))), whole), say = axisFormat(Math.max(Math.abs(scale.lo), Math.abs(scale.hi)), col, f), text = scale.ticks.map(say);
  const left = Math.ceil(Math.max(...text.map((t) => textWidth(t)))) + 12, right = 10, band = Math.max(10, w - left - right) / Math.max(1, n);
  const xt = tagsOf(x, { w, h, left, band, pad: band / 2, formats });
  if (last && xt.tilt) xt.h = Math.max(xt.h, Math.ceil(textWidth(last) * 0.64 + 18));
  const high = Math.max(10, h - xt.h - top);
  return { scale, text, left, right, band, xt, high, top, X: (i) => left + (i + 0.5) * band, Y: (v) => top + high - ((v - scale.lo) / (scale.hi - scale.lo)) * high };
}
/** Tombol panah, Enter, dan Escape. go(langkah): nomor berikutnya, atau -1 kalau sudah di ujung. */
const steer = (e, act, go, set, choose, spot) => {
  const move = { ArrowRight: 1, ArrowLeft: -1 }[e.key], r = e.currentTarget.getBoundingClientRect();
  if (move) { e.preventDefault(); const i = go(act, move); if (i >= 0) { const [x, y] = spot(i); set({ i, x: r.left + x, y: r.top + y }); } }
  else if (e.key === "Enter" && act) choose(act);
  else if (e.key === "Escape") set(null);
};

// Air terjun

/** Warna naik dan turun. Kuncinya ikut tersimpan kalau pengguna menggantinya. */
export const WAYS = [["w:up", "Increase", 0], ["w:down", "Decrease", 1]];

/**
 * Batang yang mulai dari tempat batang sebelumnya berhenti: [{i, from, to, whole}]. whole: batang penuh dari nol.
 * change: isinya tingkat (misalnya penjualan tiap bulan), jadi yang digambar selisihnya dari yang sebelumnya.
 * total: tambahkan batang penuh di ujung, nomornya -1. Nilai yang kosong dilewati.
 */
export function ladder(values, change, total) {
  const out = [];
  let at = 0;
  values.forEach((v, i) => {
    if (!finite(v)) return;
    const whole = change && !out.length;
    out.push({ i, from: whole ? 0 : at, to: change ? v : at + v, whole });
    at = out[out.length - 1].to;
  });
  return total && out.length ? [...out, { i: -1, from: 0, to: at, whole: true }] : out;
}

/** opts.change: gambar perubahannya. opts.total: batang penuh di ujung. */
export function Waterfall({ model, opts, onPick, mini }) {
  const [box, { w, h }] = useSize();
  const [act, setAct] = useState(null);
  const { x } = model, s = model.series[0], c = opts.cols[s.ci], f = opts.formats?.[c.name] || {}, { change } = opts, unit = timely(x.col) ? x.col.bucket : null;
  // Satuan waktu yang masih berjalan selalu tampak turun dibanding yang sudah lengkap, jadi perubahannya belum digambar.
  const live = unit ? x.keys.findIndex((k) => running(k, unit)) : -1, blank = change && x.ordered && x.keys[x.keys.length - 1] === null ? 1 : 0;
  const n = change && live >= 2 ? live : x.keys.length - blank, cut = change && live >= 2;
  const list = useMemo(() => ladder(s.values.slice(0, n), change, opts.total), [model, n, change, opts.total]);
  const last = change ? "End" : "Total", end = opts.total && list.length ? n : -1, slots = n + (end >= 0 ? 1 : 0), at = (o) => (o.i < 0 ? end : o.i);
  const name = (i) => (x.keys[i] === null ? "(empty)" : unit ? date(x.keys[i], unit) : show(x.keys[i], x.col, opts.formats?.[x.col.name]));
  const ink = (o) => (o.whole ? "var(--c-rest)" : color(opts.slots.get(WAYS[o.to < o.from ? 1 : 0][0]) ?? WAYS[o.to < o.from ? 1 : 0][2]));
  const sign = (o, say) => { const v = o.whole ? o.to : o.to - o.from; return (!o.whole && v > 0 ? "+" : "") + say(v); };
  const lo = Math.min(0, ...list.map((o) => o.to)), hi = Math.max(0, ...list.map((o) => o.to)), tall = h >= 130 && opts.labels !== "none";
  const g = w && list.length ? frame({ x: { ...x, keys: x.keys.slice(0, n) }, n: slots, w, h, lo, hi, whole: s.values.every((v) => v === null || Number.isInteger(v)), col: c, f, formats: opts.formats, top: tall ? 18 : 8, last: end >= 0 && last }) : null;

  // Angka di batang ditulis kalau semuanya muat. Kalau perlu, tanda mata uangnya dilepas dulu.
  const says = [(v) => brief(v, c, f), ...(isPct(c, f) ? [] : [short])], room = g ? g.band - 3 : 0, wide = (say) => Math.max(0, ...list.map((o) => textWidth(sign(o, say), CAP)));
  const say = says.find((t) => wide(t) <= room) || (opts.labels === "all" && says[says.length - 1]);
  let prev = null;
  const caps = !tall || !say || !g ? [] : list.map((o) => {
    const t = sign(o, say), up = o.to >= o.from, a = Math.min(g.Y(o.from), g.Y(o.to)), b = Math.max(g.Y(o.from), g.Y(o.to));
    const p = { t, w: textWidth(t, CAP), x: g.X(at(o)), y: up || b + 15 > g.top + g.high ? a - 6 : b + 14 };
    if (prev && p.x - prev.x < (p.w + prev.w) / 2 + 3 && Math.abs(p.y - prev.y) < 12) return null;
    return (prev = p);
  });
  const tags = g && (() => {
    if (end < 0 || !g.xt.items.length) return g.xt;
    // Nama batang ujungnya selalu ditulis. Nama lain yang menabraknya mengalah.
    const mine = textWidth(last), items = g.xt.items.map((l, i) => (l && !g.xt.tilt && (end - i) * g.band < (Math.max(textWidth(l[0]), textWidth(l[1] || "")) + mine) / 2 + 6 ? null : l));
    return { ...g.xt, items: [...items, [last, ""]] };
  })();

  const lit = act && list.find((o) => at(o) === act.i);
  const where = (e) => { const r = e.currentTarget.getBoundingClientRect(), i = Math.max(0, Math.min(slots - 1, Math.floor((e.clientX - r.left - g.left) / g.band))); return { i, x: e.clientX, y: e.clientY }; };
  const choose = (a) => { if (a && a.i !== end) onPick?.({ i: a.i, s, x: a.x, y: a.y }); };
  const go = (a, move) => { const k = a ? list.findIndex((o) => at(o) === a.i) + move : move > 0 ? 0 : list.length - 1; return list[k] ? at(list[k]) : -1; };
  const thick = g && Math.max(1, Math.min(g.band * 0.74, Math.max(26, Math.min(60, w * 0.05))));
  const down = list.reduce((a, o) => a + (o.whole ? 0 : Math.min(0, o.to - o.from)), 0), sum = list.length ? list[list.length - 1].to : 0;
  // Bulan pertama bisa baru mulai di tengah jalan, jadi untuk waktu yang disebut adalah perubahan terakhirnya, bukan dari awal sampai akhir.
  const own = list.filter((o) => o.i >= 0), z = own[own.length - 1], since = unit ? z?.from : own[0]?.to;
  const head = !opts.head || !list.length ? null : change ? (own.length < 2 ? null : { big: sign({ from: since, to: sum }, (v) => brief(v, c, f, 2)), pc: shift(sum, since), note: unit ? `in ${name(z.i)}, against ${name(own[own.length - 2].i)}` : `from ${name(own[0].i)} to ${name(z.i)}` })
    : { big: brief(sum, c, f, 2), full: show(sum, c, f), note: down < 0 ? `in total, after ${brief(-down, c, f)} of decreases` : "in total" };
  const both = list.some((o) => !o.whole && o.to < o.from) && list.some((o) => !o.whole && o.to >= o.from);
  const rows = lit && (lit.i < 0 ? [{ color: ink(lit), name: change ? c.label : `Total ${small(c.label)}`, value: show(lit.to, c, f) }]
    : change ? [{ color: ink(lit), name: c.label, value: show(s.values[lit.i], c, f) }, ...(lit.whole ? [] : [{ name: "change", value: sign(lit, (v) => show(v, c, f)) + (lit.from ? ` (${num(((lit.to - lit.from) / Math.abs(lit.from)) * 100, { max: 1 })}%)` : "") }])]
    : [{ color: ink(lit), name: c.label, value: sign(lit, (v) => show(v, c, f)) }, { name: "total so far", value: show(lit.to, c, f) }]);
  return html`<${Headline} of=${head} good=${opts.good} /><div class="chart">
    ${both && html`<${Legend} series=${[...WAYS.map(([key, name, d]) => ({ key, name, slot: opts.slots.get(key) ?? d })), ...(list.some((o) => o.whole) ? [{ key: "w:all", name: !change ? "Total" : end < 0 ? "Start" : "Start and end", slot: -1 }] : [])]} />`}
    <div class="chart-in" ref=${box}>${g && w > 40 && h > 22 && html`<svg width=${w} height=${h} role="img" tabindex="0" class=${cls("plot", onPick && act?.i !== end && "pickable")} aria-label=${`Waterfall chart of ${c.label} by ${x.col.label}. Use the left and right arrow keys to read the values.`}
        onPointerMove=${(e) => setAct(where(e))} onPointerLeave=${() => setAct(null)} onClick=${(e) => { const a = where(e); if (onPick) setAct(null); choose(a); }} onKeyDown=${(e) => steer(e, act, go, setAct, choose, (i) => [g.X(i), g.top + 20])} onBlur=${() => setAct(null)}>
      <${Lines} ticks=${g.scale.ticks} text=${g.text} Y=${g.Y} high=${g.high} left=${g.left} to=${w - g.right} />
      ${act && html`<rect class="hoverband" x=${g.left + act.i * g.band} y=${g.top} width=${g.band} height=${g.high} />`}
      ${g.band >= 7 && html`<path class="joint" d=${list.slice(1).map((o, k) => { const p = list[k], y = (Math.round(g.Y(p.to)) + 0.5).toFixed(1); return `M${(g.X(at(p)) + thick / 2).toFixed(1)} ${y}H${(g.X(at(o)) - thick / 2).toFixed(1)}`; }).join("")} />`}
      ${list.map((o) => { const a = g.Y(o.from), b = g.Y(o.to), flat = Math.abs(a - b) < 1.5; return html`<path key=${o.i} class=${cls("batang", o.i >= 0 && o.i === live && "part", lit === o && "on")} fill=${ink(o)} d=${flat ? barPath(g.X(at(o)) - thick / 2, Math.min(a, b) - (1.5 - Math.abs(a - b)) / 2, thick, 1.5, 0) : barPath(g.X(at(o)) - thick / 2, Math.min(a, b), thick, Math.abs(a - b), Math.min(4, Math.abs(a - b) / 3), o.to > o.from ? "up" : "down")} />`; })}
      ${caps.map((p, i) => p && html`<text key=${i} class="cap halo" x=${p.x} y=${p.y} text-anchor="middle">${p.t}</text>`)}
      <${Tags} of=${tags} at=${(i) => (g.xt.edge && i !== end ? g.left + i * g.band : g.X(i))} y=${g.top + g.high + 15} w=${w} />
    </svg>`}</div>
    ${!list.length && html`<p class="chart-note">${NONE}</p>`}
    ${cut && !mini && html`<p class="chart-note">${name(live)} is still in progress, so its change is not drawn yet.</p>`}
    ${lit && html`<${Tip} at=${act} title=${lit.i < 0 ? last : name(lit.i)} rows=${rows} foot=${lit.i >= 0 && lit.i === live ? "Still in progress, so this number is not final" : null} />`}
  </div>`;
}

// Kotak sebaran

/** Nilai di sepersekian jalan dari yang terkecil, dihitung lurus di antara dua nilai seperti QUARTILE.INC di Excel. */
const cutAt = (s, q) => { const p = (s.length - 1) * q, i = Math.floor(p); return s[i] + ((s[i + 1] ?? s[i]) - s[i]) * (p - i); };
/**
 * Ringkasan sebaran sekumpulan nilai [{v}]. Kotaknya separuh nilai yang di tengah, garisnya sampai nilai terjauh yang
 * masih dalam 1,5 kali tinggi kotak, dan sisanya jadi titik. far false: garisnya sampai ke nilai terkecil dan terbesar.
 */
export function spread(list, far = true) {
  const all = [...list].sort((a, b) => a.v - b.v), vs = all.map((o) => o.v), [q1, mid, q3] = [0.25, 0.5, 0.75].map((q) => cutAt(vs, q)), reach = 1.5 * (q3 - q1);
  const near = far ? vs.filter((v) => v >= q1 - reach && v <= q3 + reach) : vs, few = all.length < 5;
  return { n: all.length, min: vs[0], max: vs[vs.length - 1], q1, mid, q3, few, lo: Math.min(q1, ...near), hi: Math.max(q3, ...near), dots: few ? all : far ? all.filter((o) => o.v < q1 - reach || o.v > q3 + reach) : [] };
}

/**
 * Sumbu bawaannya: kelompok yang tiap namanya punya banyak nilai. Waktu paling akhir, karena biasanya waktulah yang membuat
 * nilainya berubah-ubah. Di hasil SQL, nomor hari atau nomor cabang juga bisa jadi kelompok selama masih ada angka lain untuk diukur.
 */
export function crowd(cols, rows, dims, nums) {
  const rank = (i) => (isTime(cols[i].ty) || cols[i].bucket ? 2 : ["pk", "fk"].includes(cols[i].semantic) ? 1 : 0), list = [...dims].sort((a, b) => rank(a) - rank(b));
  if (cols[list[0]]?.role === "dim") return list[0];
  const kinds = new Map([...list, ...nums].map((i) => [i, new Set(rows.map((r) => keyOf(r[i]))).size])), many = (i) => kinds.get(i) * 5 <= rows.length;
  return list.find(many) ?? (nums.length > 1 ? nums.find((i) => cols[i].ty === "int" && many(i)) : undefined) ?? list.sort((a, b) => kinds.get(a) - kinds.get(b))[0];
}

const MOST = 60;
/** Kotak sebaran. pick: {x, y, dims}. opts.far: nilai yang jauh digambar sebagai titik. opts.sorted: urutannya sudah dipilih pengguna. */
export function BoxPlot({ res, pick, opts, onPick, mini }) {
  const [box, { w, h }] = useSize();
  const [act, setAct] = useState(null);
  const { cols, rows } = res, xc = cols[pick.x], c = cols[pick.y], f = opts.formats?.[c.name] || {}, hue = color(opts.slots.get("m:" + c.name) ?? 0);
  const others = pick.dims.filter((i) => i !== pick.x && cols[i].role === "dim"), unit = timely(xc) ? xc.bucket : null;
  const m = useMemo(() => {
    // Bulan yang baru berjalan separuh bukan nilai yang rendah, hanya belum lengkap. Jadi tidak ikut dihitung.
    const live = (r) => others.some((i) => running(r[i], cols[i].bucket)), full = rows.filter((r) => !live(r)), use = full.length ? full : rows;
    const map = new Map();
    use.forEach((r) => { if (!finite(r[pick.y])) return; const k = keyOf(r[pick.x]); if (!map.has(k)) map.set(k, { k: r[pick.x], list: [] }); map.get(k).list.push({ v: Number(r[pick.y]), r }); });
    let sets = [...map.values()].map((o) => ({ k: o.k, ...spread(o.list, opts.far) }));
    const ordered = xc.bucket || xc.bin_width || isTime(xc.ty) || (isNum(xc.ty) && xc.role !== "raw");
    if (ordered) { const by = new Map(sets.map((o) => [keyOf(o.k), o])); sets = fillKeys(xc, sets.map((o) => o.k).sort(byValue)).map((k) => by.get(keyOf(k)) || { k, n: 0, dots: [] }); }
    else if (!opts.sorted) sets.sort((a, b) => b.mid - a.mid);
    const cut = full.length && full.length < rows.length ? others.filter((i) => rows.some((r) => running(r[i], cols[i].bucket))).map((i) => date(rows.find((r) => running(r[i], cols[i].bucket))[i], cols[i].bucket)).join(", ") : "";
    return { sets: sets.slice(0, MOST), all: sets.length, cut };
  }, [res, pick.x, pick.y, opts.far, opts.sorted]);
  const { sets } = m, real = sets.filter((o) => o.n), x = { col: xc, keys: sets.map((o) => o.k) };
  const name = (k) => (k === null ? "(empty)" : unit ? date(k, unit) : show(k, xc, opts.formats?.[xc.name]));
  const per = others.map((i) => (cols[i].bucket ? cols[i].bucket.replaceAll("_", " ") : small(cols[i].label.replace(/ \u2192 .*$/, "")))).join(" and ");
  let lo = Math.min(...real.map((o) => o.min)), hi = Math.max(...real.map((o) => o.max));
  // Kotak dibaca dari letaknya, bukan panjangnya, jadi sumbunya boleh tidak mulai dari nol.
  if (opts.zero || (lo >= 0 && lo < hi * 0.4)) lo = Math.min(0, lo);
  if (opts.zero || (hi <= 0 && hi > lo * 0.4)) hi = Math.max(0, hi);
  const g = w && real.length ? frame({ x, n: sets.length, w, h, lo, hi, whole: false, col: c, f, formats: opts.formats, top: 10 }) : null;
  const thick = g && Math.max(2, Math.min(g.band * 0.62, Math.max(24, Math.min(54, w * 0.045)))), r = g && Math.max(1.5, Math.min(3.5, g.band / 6));

  const where = (e) => {
    const q = e.currentTarget.getBoundingClientRect(), px = e.clientX - q.left, py = e.clientY - q.top, i = Math.max(0, Math.min(sets.length - 1, Math.floor((px - g.left) / g.band)));
    let dot = null, best = 9;
    if (Math.abs(px - g.X(i)) < 9) for (const o of sets[i].dots) { const d = Math.abs(g.Y(o.v) - py); if (d < best) { best = d; dot = o; } }
    return sets[i].n ? { i, dot, x: e.clientX, y: e.clientY } : null;
  };
  const choose = (a) => { if (a && onPick) onPick(a.dot && others.length ? { dims: pick.dims.map((i) => ({ col: cols[i], value: a.dot.r[i] })), metric: c, value: a.dot.v, x: a.x, y: a.y } : { dims: [{ col: xc, value: sets[a.i].k }], x: a.x, y: a.y }); };
  const go = (a, move) => { let i = a ? a.i + move : move > 0 ? 0 : sets.length - 1; while (sets[i] && !sets[i].n) i += move; return sets[i] ? i : -1; };
  const top = real.reduce((b, o) => (b && b.mid >= o.mid ? b : o), null), now = act && sets[act.i], told = (v) => show(v, c, f);
  const head = opts.head && real.length > 1 && { big: name(top.k), note: `${brief(top.mid, c, f)} median ${small(c.label)}${per ? ` per ${per}` : ""}, the highest` };
  const notes = [m.all > sets.length && `Showing the first ${num(sets.length)} of ${num(m.all)} boxes.`, res.truncated && `Based on the first ${num(res.limit)} rows only.`, m.cut && !mini && `${m.cut} is still in progress, so it is left out.`].filter(Boolean);
  if (!real.length) notes.unshift(NONE);
  const mark = (d, o) => html`<path class="far" stroke=${hue} style=${{ strokeWidth: r * 2 }} d=${o.map((p) => `M${g.X(d).toFixed(1)} ${g.Y(p.v).toFixed(1)}h0`).join("")} />`;
  return html`${head && html`<${Headline} of=${head} />`}<div class="chart">
    <div class="chart-in" ref=${box}>${g && w > 40 && h > 22 && html`<svg width=${w} height=${h} role="img" tabindex="0" class=${cls("plot", onPick && "pickable")} aria-label=${`Box plot of ${c.label} by ${xc.label}. ${real.map((o) => `${name(o.k)}: median ${brief(o.mid, c, f)}, from ${brief(o.min, c, f)} to ${brief(o.max, c, f)}`).join("; ")}`}
        onPointerMove=${(e) => setAct(where(e))} onPointerLeave=${() => setAct(null)} onClick=${(e) => { const a = where(e); if (onPick) setAct(null); choose(a); }} onKeyDown=${(e) => steer(e, act, go, setAct, choose, (i) => [g.X(i), g.Y(sets[i].max)])} onBlur=${() => setAct(null)}>
      <${Lines} ticks=${g.scale.ticks} text=${g.text} Y=${g.Y} high=${g.high} left=${g.left} to=${w - g.right} />
      ${act && html`<rect class="hoverband" x=${g.left + act.i * g.band} y=${g.top} width=${g.band} height=${g.high} />`}
      ${sets.map((o, i) => { if (!o.n) return null; const X = g.X(i), a = X - thick / 2, tip = thick * 0.24, Y = (v) => g.Y(v).toFixed(1); return html`<g key=${keyOf(o.k)} class=${cls("kotak", unit && running(o.k, unit) && "part")} stroke=${hue}>
        ${!o.few && html`<path d=${`M${X} ${Y(o.hi)}V${Y(o.q3)}M${X} ${Y(o.q1)}V${Y(o.lo)}M${X - tip} ${Y(o.hi)}h${tip * 2}M${X - tip} ${Y(o.lo)}h${tip * 2}`} /><rect x=${a} y=${Y(o.q3)} width=${thick} height=${Math.max(0.5, g.Y(o.q1) - g.Y(o.q3))} rx=${Math.min(3, thick / 4, (g.Y(o.q1) - g.Y(o.q3)) / 2)} fill=${tint(hue)} />`}
        <path class="mid" d=${`M${a} ${Y(o.mid)}h${thick}`} />${o.dots.length > 0 && mark(i, o.dots)}</g>`; })}
      ${act?.dot && html`<circle cx=${g.X(act.i)} cy=${g.Y(act.dot.v)} r=${r + 2} fill=${hue} class="dot" />`}
      <${Tags} of=${g.xt} at=${g.xt.edge ? (i) => g.left + i * g.band : g.X} y=${g.top + g.high + 15} w=${w} />
    </svg>`}</div>
    ${notes.length > 0 && html`<p class="chart-note">${notes.join(" ")}</p>`}
    ${act?.dot ? html`<${Tip} at=${act} title=${[name(now.k), ...others.map((i) => { const v = act.dot.r[i]; return v === null ? "(empty)" : cols[i].bucket ? date(v, cols[i].bucket) : show(v, cols[i], opts.formats?.[cols[i].name]); })].join(", ")} rows=${[{ color: hue, name: c.label, value: told(act.dot.v) }]} foot=${now.few ? null : "Far from the other values"} />`
      : now && html`<${Tip} at=${act} title=${name(now.k)} rows=${now.few ? [{ name: "highest", value: told(now.max) }, { color: hue, name: "median", value: told(now.mid) }, { name: "lowest", value: told(now.min) }] : [{ name: "highest", value: told(now.max) }, { name: "a quarter are above", value: told(now.q3) }, { color: hue, name: "median", value: told(now.mid) }, { name: "a quarter are below", value: told(now.q1) }, { name: "lowest", value: told(now.min) }]} foot=${count(now.n, "value") + (per ? `, one per ${per}` : "") + (now.few ? ". Too few for a box." : "")} />`}
  </div>`;
}
