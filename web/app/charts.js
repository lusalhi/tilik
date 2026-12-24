// Grafik buatan sendiri: satu sumbu, tanda tipis, jarak antar bidang dari warna latar.
import { html, useState, useMemo, useRef, useEffect, createPortal, useSize, cls } from "./kit.js";
import { num, axisFormat, brief, short, show, date, between, part, pieces, stamp, iso, prefs, isTime, isNum, isPct, MONTHS } from "./format.js";
import { Icon } from "./ui.js";

export const COLORS = 6;
export const color = (slot) => (slot >= 0 && slot < COLORS ? `var(--c${slot + 1})` : "var(--c-rest)");

const pen = document.createElement("canvas").getContext("2d");
const widths = new Map();
export function textWidth(s, font = "500 11px 'Hanken Grotesk'") {
  const k = font + s;
  if (!widths.has(k)) {
    if (widths.size > 5000) widths.clear();
    pen.font = font;
    widths.set(k, pen.measureText(s).width);
  }
  return widths.get(k);
}
document.fonts?.ready.then(() => widths.clear());
export function clip(s, max, font) {
  if (textWidth(s, font) <= max) return s;
  let lo = 0, hi = s.length;
  while (lo < hi) { const m = (lo + hi + 1) >> 1; textWidth(s.slice(0, m) + "\u2026", font) <= max ? (lo = m) : (hi = m - 1); }
  return lo ? s.slice(0, lo).trimEnd() + "\u2026" : "";
}

/** Kata pembuka yang sama di semua nama, misalnya nama tokonya di depan nama cabang. */
function lead(names) {
  const real = names.filter((s) => s !== "(empty)" && !/^Other \(\d+\)$/.test(s));
  if (real.length < 3) return "";
  let p = real[0];
  for (const s of real) while (!s.startsWith(p)) p = p.slice(0, -1);
  p = p.slice(0, p.lastIndexOf(" ") + 1);
  return real.every((s) => s.length > p.length) ? p : "";
}
/** Buang kata pembuka yang sama, kalau ada. */
const tail = (names) => { const p = lead(names); return p ? names.map((s) => (s.startsWith(p) ? "\u2026" + s.slice(p.length) : s)) : names; };
/** Pendekkan nama yang tidak muat. Kata pembuka yang sama dibuang dulu, supaya yang tersisa masih bisa dibedakan. max: angka, atau fungsi per nomor. */
export function clipAll(names, max, font) {
  const room = typeof max === "function" ? max : () => max;
  if (names.every((s, i) => textWidth(s, font) <= room(i))) return names;
  return tail(names).map((s, i) => clip(s, room(i), font));
}
/**
 * Tinggi paling kecil satu baris daftar. Kalau semuanya muat dengan baris yang sedikit dirapatkan, dirapatkan.
 * Kalau tidak, baris terakhir yang terlihat sengaja terpotong setengah, supaya ketahuan daftarnya bisa digulir.
 */
export const rowSize = (h, n, least, ideal) => (!h ? ideal : n * least <= h ? Math.min(ideal, h / n) : h / (Math.max(1, Math.round(h / ideal - 0.5)) + 0.5));

/** Batas dan garis sumbu dengan angka bulat. whole: isinya hitungan utuh, jadi tidak ada garis 0,5. */
export function niceScale(lo, hi, want = 5, whole = false) {
  if (!(hi > lo)) hi = lo + (lo === 0 ? 1 : Math.abs(lo) * 0.2 || 1);
  const raw = (hi - lo) / Math.max(1, want), mag = 10 ** Math.floor(Math.log10(raw));
  let step = [1, 2, 2.5, 5, 10].map((s) => s * mag).find((s) => s >= raw * 0.999) || 10 * mag;
  if (whole && step % 1) step = Math.ceil(step);
  const a = Math.floor(lo / step + 1e-9) * step, b = Math.ceil(hi / step - 1e-9) * step;
  const ticks = [];
  for (let i = 0; i <= Math.round((b - a) / step); i++) ticks.push(Number((a + i * step).toPrecision(12)));
  return { lo: a, hi: b, ticks };
}

// Menyusun baris hasil menjadi sumbu dan deret

const FIXED = { minute: 6e4, hour: 36e5, day: 864e5, week: 6048e5 };
const LEAP = { month: 1, quarter: 3, year: 12 };
export function nextBucket(s, unit) {
  if (FIXED[unit]) return iso(stamp(s) + FIXED[unit], unit === "hour" || unit === "minute");
  const p = pieces(s);
  return iso(Date.UTC(p.y, p.m - 1 + LEAP[unit], 1));
}
/** Satuan waktu yang sedang berjalan, jadi angkanya belum lengkap. */
export const running = (key, unit) => {
  if (!unit || unit.includes("_of_") || !FIXED[unit] && !LEAP[unit] || key === null) return false;
  const now = stamp(prefs.now);
  return stamp(key) <= now && now < stamp(nextBucket(key, unit));
};

export function fillKeys(col, keys) {
  const b = col.bucket;
  const has = keys.filter((k) => k !== null), blank = keys.length !== has.length ? [null] : [];
  if (!has.length) return keys;
  if (b && !b.includes("_of_")) {
    const out = [];
    const end = has[has.length - 1];
    for (let k = has[0], i = 0; i < 3000; i++, k = nextBucket(k, b)) {
      out.push(k);
      if (k >= end) return [...out, ...blank];
    }
    return keys;
  }
  if (b) {
    const [lo, hi] = { day_of_week: [1, 7], month_of_year: [1, 12], quarter_of_year: [1, 4] }[b] || [Math.min(...has), Math.max(...has)];
    let all = Array.from({ length: hi - lo + 1 }, (_, i) => lo + i);
    if (b === "day_of_week" && prefs.week_start === "sunday") all = [7, 1, 2, 3, 4, 5, 6];
    return [...all, ...blank];
  }
  if (col.bin_width) {
    const w = col.bin_width, lo = Number(has[0]), n = Math.round((Number(has[has.length - 1]) - lo) / w);
    if (n > 400) return keys;
    return [...Array.from({ length: n + 1 }, (_, i) => Number((lo + i * w).toPrecision(12))), ...blank];
  }
  return keys;
}

export const keyOf = (v) => (v === null || v === undefined ? "\u0000" : typeof v + ":" + v);
export const byValue = (a, b) => (a === null ? 1 : b === null ? -1 : typeof a === "number" && typeof b === "number" ? a - b : a < b ? -1 : a > b ? 1 : 0);

/**
 * res: {cols, rows}; pick: {x, ys, by} nomor kolom; opts: {add(metricIndex), slots, max}.
 * Hasilnya sumbu X lengkap (celah waktu ikut diisi) dan paling banyak delapan deret.
 */
export function shape(res, pick, opts = {}) {
  const { cols, rows } = res, xc = cols[pick.x];
  const ordered = xc.bucket || xc.bin_width || isTime(xc.ty) || (isNum(xc.ty) && xc.role !== "raw");
  const seen = new Map();
  for (const r of rows) { const k = keyOf(r[pick.x]); if (!seen.has(k)) seen.set(k, r[pick.x]); }
  let keys = [...seen.values()];
  if (ordered) keys = fillKeys(xc, keys.sort(byValue));
  const index = new Map(keys.map((k, i) => [keyOf(k), i]));
  const make = (key, name, ci, add) => ({ key, name, ci, add, values: Array(keys.length).fill(null), rows: Array(keys.length).fill(-1) });
  const list = new Map();
  if (pick.by !== null && pick.by !== undefined) {
    const bc = cols[pick.by], y = pick.ys[0], add = !!opts.add?.(y);
    rows.forEach((r, ri) => {
      const k = keyOf(r[pick.by]);
      if (!list.has(k)) list.set(k, Object.assign(make(k, r[pick.by] === null ? "(empty)" : show(r[pick.by], bc), y, add), { raw: r[pick.by] }));
      const s = list.get(k), i = index.get(keyOf(r[pick.x]));
      s.values[i] = add && s.values[i] !== null ? s.values[i] + Number(r[y] ?? 0) : r[y] === null ? null : Number(r[y]);
      s.rows[i] = ri;
    });
  } else {
    for (const y of pick.ys) {
      const s = make("m:" + cols[y].name, cols[y].label, y, !!opts.add?.(y));
      rows.forEach((r, ri) => {
        const i = index.get(keyOf(r[pick.x])), v = r[y] === null || r[y] === undefined ? null : Number(r[y]);
        // Beberapa baris di titik yang sama dijumlahkan, jangan sampai yang terakhir menimpa yang lain.
        s.values[i] = s.values[i] === null ? v : v === null ? s.values[i] : s.values[i] + v;
        s.rows[i] = ri;
      });
      list.set(s.key, s);
    }
  }
  let series = [...list.values()];
  const sum = (s) => s.values.reduce((a, v) => a + Math.abs(v || 0), 0);
  let hidden = 0;
  const cap = opts.max || COLORS;
  if (series.length > cap) {
    const rank = [...series].sort((a, b) => sum(b) - sum(a));
    const add = series[0].add;
    const keep = new Set(rank.slice(0, add ? cap - 1 : cap));
    const rest = series.filter((s) => !keep.has(s));
    series = series.filter((s) => keep.has(s));
    if (add) {
      const o = make("\u0001rest", `Other (${rest.length})`, rest[0].ci, true);
      for (const s of rest) s.values.forEach((v, i) => { if (v !== null) o.values[i] = (o.values[i] || 0) + v; });
      o.rest = true;
      series.push(o);
    } else hidden = rest.length;
  }
  if (ordered) for (const s of series) if (s.add) s.values = s.values.map((v) => v ?? 0);
  paint(series, opts.slots);
  return { x: { col: xc, keys, ordered }, series, hidden };
}

/** Kolom waktu yang benar-benar berjalan. "Monday" sampai "Sunday" berputar, jadi tidak punya arah. */
export const timely = (c) => (c?.bucket ? !c.bucket.includes("_of_") : isTime(c?.ty));
/** Garis lurus yang paling dekat ke semua titik (kuadrat terkecil). pts: [[x, y]]. Dua titik belum bisa disebut arah. */
export function straight(pts) {
  if (pts.length < 3) return null;
  const mean = (k) => pts.reduce((a, p) => a + p[k], 0) / pts.length, mx = mean(0), my = mean(1);
  const wide = pts.reduce((a, p) => a + (p[0] - mx) ** 2, 0), slope = pts.reduce((a, p) => a + (p[0] - mx) * (p[1] - my), 0) / wide;
  return wide ? (x) => my + slope * (x - mx) : null;
}

/** Warna menempel ke nama deret, bukan urutannya, supaya tidak berganti saat disaring. */
export function paint(series, slots = new Map()) {
  const used = new Set(slots.values());
  for (const s of series) if (!s.rest && slots.has(s.key)) used.add(slots.get(s.key));
  for (const s of series) {
    if (s.rest) { s.slot = -1; continue; }
    if (!slots.has(s.key)) {
      let i = 0;
      const now = new Set(series.map((o) => slots.get(o.key)).filter((n) => n !== undefined));
      while (i < COLORS && (used.size < COLORS ? used.has(i) : now.has(i))) i++;
      slots.set(s.key, Math.min(i, COLORS - 1));
      used.add(slots.get(s.key));
    }
    s.slot = slots.get(s.key);
  }
}

// Masa pembanding

/** Nomor kolom pembanding milik sebuah ukuran, atau -1. */
export const earlier = (cols, i, role = "before") => cols.findIndex((c) => c.role === role && c.of === cols[i]?.name);
/** Nama masa pembandingnya, misalnya "Nov 2026" atau "a year earlier". lean: tanpa tahun kalau masih tahun ini. */
export function pastName(v, lean) {
  if (v.from && v.to && !v.open) return between(v.from, v.to, lean ? pieces(prefs.now)?.y : undefined);
  return v.how === "year" ? "a year earlier" : v.how === "step" ? `previous ${STEP[v.unit + v.n] || v.unit}` : "previous period";
}
const STEP = { day7: "week", month3: "quarter", month12: "year", minute60: "hour" };
/** Nama titik yang jadi pasangan sebuah titik di sumbu waktu, misalnya "3 Nov 2026" untuk 3 Dec 2026. */
export function twin(key, bucket, v) {
  if (key === null || !timely({ bucket: bucket || "day" })) return "";
  const back = (k) => { const p = pieces(k), at = stamp(k); return v.unit === "month" ? iso(Date.UTC(p.y, p.m - 1 - v.n, p.d, p.h, p.i), true) : iso(at - v.n * (v.unit === "day" ? 864e5 : 6e4), true); };
  return between(back(key), back(nextBucket(key, bucket || "day")));
}
/** Nilai masa sebelumnya di tiap titik sumbu. add: titik tanpa data berarti nol, kecuali sebelum datanya mulai. */
export function against(res, pick, add) {
  const { cols, versus } = res, at = earlier(cols, pick.ys[0]);
  if (!versus || at < 0) return null;
  const m = shape(res, { x: pick.x, ys: [at], by: null }), xc = cols[pick.x];
  let values = m.series[0].values;
  const from = values.findIndex((v) => v !== null);
  if (add && from >= 0) values = values.map((v, i) => (i > from ? v ?? 0 : v));
  return { values, name: pastName(versus), lean: pastName(versus, true), how: versus.how, of: (i) => { const k = m.x.keys[i], t = timely(xc) && twin(k, xc.bucket, versus); return t ? t + (versus.partial && running(k, xc.bucket) ? ", to this point" : "") : pastName(versus); } };
}
/** Perubahan dari old ke now. Kosong kalau tidak ada pembandingnya. */
export const shift = (now, old) => (now === null || now === undefined || !old ? null : (now - old) / Math.abs(old));

// Bagian bersama

/** Warna yang dilunakkan untuk latar batang dan sambungan, tetap satu keluarga dengan warna datanya. */
export const tint = (c) => `color-mix(in srgb, ${c} var(--tint), var(--under))`;
export const grew = (p) => num(Math.abs(p) * 100, { max: Math.abs(p) < 0.01 ? 2 : 1 }) + "%";
/** "Orders" jadi "orders" di tengah kalimat, tapi "SKU" dibiarkan. */
export const small = (s) => (/^[A-Z][a-z]/.test(s) ? s[0].toLowerCase() + s.slice(1) : s);

/** Perubahan sebagai label kecil. good: good, bad, atau flat. */
export const Pill = ({ diff, good, children }) => html`<span class=${cls("pill", good)}>${diff ? html`<${Icon} n=${diff > 0 ? "arrowUp" : "arrowDown"} size=${12} />` : null}${children}</span>`;
export const verdict = (diff, up) => (!diff ? "flat" : (diff > 0) === ((up || "up") === "up") ? "good" : "bad");

/** Kalimat utama di atas grafik. of: {big, full, pc, note}. */
export function Headline({ of, good }) {
  if (!of) return null;
  return html`<div class="headline"><b title=${of.full}>${of.big}</b>${of.pc !== undefined && of.pc !== null && html`<${Pill} diff=${of.pc} good=${verdict(of.pc, good)}>${grew(of.pc)}<//>`}<span>${of.note}</span></div>`;
}

// Berapa satuan yang dijumlahkan, dan berapa jauh pembandingnya.
const STRIDE = { day: [30, 30], week: [13, 13], month: [12, 12], quarter: [4, 4] };
/**
 * Dua rentang yang adil dibandingkan. Satuan paling awal tidak dipakai karena datanya bisa baru mulai di tengah jalan.
 * Bulan dan triwulan yang belum genap dua tahun dibandingkan dengan bulan yang sama setahun sebelumnya.
 */
function rivals(keys, n, unit) {
  const [most, lag] = STRIDE[unit] || [], yearly = unit === "month" || unit === "quarter", p = Math.min(most, n - 1 - lag);
  if (!(p >= (yearly ? most / 4 : most))) return null;
  const a = keys[n - p], b = keys[n - 1], from = date(a, unit), to = date(b, unit);
  return { p, lag, note: p === most ? `last ${p} ${unit}s, against the ${p} before` : `${from.slice(-4) === to.slice(-4) ? from.slice(0, -5) : from} to ${to}, against the same ${unit}s a year before` };
}
/**
 * Angka yang paling layak dibaca dulu dari sebuah grafik. adds: ukurannya boleh dijumlahkan.
 * Satuan waktu yang masih berjalan tidak ikut dihitung supaya pembandingnya adil.
 */
export function headline(model, opts, adds, res) {
  const { keys, col } = model.x, all = model.series, s = all[0];
  if (!s || col.bin_width) return null;
  const c = opts.cols[s.ci], f = opts.formats?.[c.name] || {}, unit = col.bucket && !col.bucket.includes("_of_") ? col.bucket : null;
  const v = res?.versus, at = v ? earlier(res.cols, s.ci) : -1;
  if (at >= 0 && all.every((o) => o.ci === s.ci)) {
    const sum = (i, rows) => rows.reduce((t, r) => (r[i] === null ? t : (t ?? 0) + Number(r[i])), null);
    const say = (rows, note) => { const now = sum(s.ci, rows), old = sum(at, rows); return now === null ? null : { big: brief(now, c, f, 2), full: show(now, c, f), pc: shift(now, old), note: note(old) }; };
    // Seluruh rentang dibanding rentang sebelumnya, asal boleh dijumlahkan. Kalau tidak, titik terakhirnya saja.
    if (adds && !v.open && v.how !== "step") return say(res.rows, () => `in total, against ${pastName(v)}`);
    const xi = res.cols.indexOf(col), last = [...keys].reverse().find((k) => k !== null);
    if (unit && last !== undefined && (adds || all.length === 1)) {
      const now = running(last, unit);
      return say(res.rows.filter((r) => r[xi] === last), (old) => `for ${date(last, unit)}${now ? " so far" : ""}${old === null ? "" : `, against ${now ? "the same point in " : ""}${twin(last, unit, v)}`}`);
    }
  }
  if (unit) {
    if (all.length > 1 && (!adds || all.some((o) => o.ci !== s.ci))) return null;
    const end = keys.findIndex((k) => k === null || running(k, unit)), n = end < 0 ? keys.length : end;
    if (n < 2) return null;
    if (adds) {
      const sum = (a, b) => all.reduce((t, o) => t + o.values.slice(a, b).reduce((x, v) => x + (v || 0), 0), 0);
      const two = rivals(keys, n, unit);
      if (two) {
        const now = sum(n - two.p, n), old = sum(n - two.p - two.lag, n - two.lag);
        return { big: brief(now, c, f, 2), full: show(now, c, f), pc: old ? (now - old) / Math.abs(old) : null, note: two.note };
      }
      return { big: brief(sum(0, n), c, f, 2), full: show(sum(0, n), c, f), note: `in total, ${date(keys[0], unit)} to ${date(keys[n - 1], unit)}` };
    }
    const now = s.values[n - 1], old = s.values[n - 2];
    if (now === null) return null;
    return { big: show(now, c, f), pc: old ? (now - old) / Math.abs(old) : null, note: `for ${date(keys[n - 1], unit)}${old === null ? "" : `, against ${date(keys[n - 2], unit)}`}` };
  }
  if (all.length > 1 || isTime(col.ty) || keys.length < 2) return null;
  const i = peak(s.values);
  return i < 0 ? null : { big: keys[i] === null ? "(empty)" : show(keys[i], col, opts.formats?.[col.name]), note: `${show(s.values[i], c, f)} ${small(c.label)}, the highest` };
}
/** Letak nilai tertinggi yang positif, atau -1. */
export const peak = (vs) => vs.reduce((m, v, i) => (v !== null && v > 0 && (m < 0 || v > vs[m]) ? i : m), -1);

/** Baris keterangan tentang masa sebelumnya: nilainya dan perubahannya. */
export function since(past, i, now, c, f, good) {
  const old = past.values[i], pc = shift(now, old);
  if (old === null || old === undefined) return [{ color: "var(--ghost)", name: past.of(i), value: "\u2013" }];
  return [{ color: "var(--ghost)", name: past.of(i), value: show(old, c, f) }, ...(pc === null ? [] : [{ name: "change", value: html`<span class=${cls("delta", verdict(pc, good))}>${pc !== 0 && html`<${Icon} n=${pc > 0 ? "arrowUp" : "arrowDown"} size=${12} />`}${grew(pc)}</span>` }])];
}

export function Tip({ at, title, rows, foot }) {
  const ref = useRef(null);
  const [p, set] = useState(null);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const w = el.offsetWidth, h = el.offsetHeight;
    let x = at.x + 14, y = at.y - h - 12;
    if (x + w > innerWidth - 8) x = at.x - w - 14;
    if (y < 8) y = at.y + 16;
    set({ x: Math.max(8, x), y: Math.min(y, innerHeight - h - 8) });
  }, [at.x, at.y, title, rows.length]);
  return createPortal(html`<div class="tip" ref=${ref} style=${{ left: p?.x ?? 0, top: p?.y ?? 0, opacity: p ? 1 : 0 }}>
    ${title && html`<div class="tip-t">${title}</div>`}
    ${rows.map((r) => html`<div class=${cls("tip-r", r.on && "on")}><i style=${{ background: r.color || "transparent" }}></i><b>${r.value}</b><span>${r.name}</span></div>`)}
    ${foot && html`<div class="tip-f">${foot}</div>`}
  </div>`, document.querySelector("dialog[open]:last-of-type") || document.body);
}

const CHIP = "550 12.5px 'Hanken Grotesk'", CHIPS = "550 12px 'Hanken Grotesk'";
/**
 * Keterangan warna. Barisnya dibatasi menurut tinggi grafiknya supaya gambarnya tetap dapat tempat; sisanya dibuka lewat "+3".
 * rows: jumlah baris yang pasti dipakai. was: contoh warna abu-abu untuk masa sebelumnya.
 */
export function Legend({ series, off, onToggle, mark = "box", also, rows }) {
  const [box, { w, h }] = useSize(true);
  const [open, setOpen] = useState(false);
  const lines = rows ?? (h < 100 ? 0 : h < 240 ? 1 : h < 420 ? 2 : 3), tight = w > 0 && w < 200, room = w + (tight ? 6 : 11), extra = also ? 64 : 0;
  const names = series.map((s) => s.name), sign = (s) => (typeof mark === "function" ? mark(s) : mark);
  /** Berapa nama yang muat kalau baris terakhirnya menyisakan tempat sebesar keep. */
  const pack = (keep, names) => {
    let row = 1, used = 0;
    for (let i = 0; i < series.length; i++) {
      const need = Math.min(room, textWidth(names[i], tight ? CHIPS : CHIP) + (tight ? 25.5 : sign(series[i]) === "line" ? 41.5 : 37.5));
      if (used + need + (row === lines ? keep : 0) > room && used > 0) { row++; used = 0; }
      if (row > lines) return i;
      used += need;
    }
    return used + extra > room && row === lines ? series.length - 1 : series.length;
  };
  const fits = !w || open || pack(0, names) === series.length, tags = fits ? names : tail(names);
  const n = fits || pack(0, tags) === series.length ? series.length : Math.max(1, pack((tight ? 26 : 40) + extra, tags)), rest = series.slice(n);
  if (w && !lines) return html`<div class="legend" ref=${box} hidden></div>`;
  const chip = (s, i) => html`<i class=${cls(sign(s), s.was && "was")} style=${s.was ? undefined : { background: color(s.slot) }}></i><span class="legend-t">${tags[i]}</span>`;
  return html`<div class=${cls("legend", open && "open", tight && "tight")} ref=${box}>${series.slice(0, n).map((s, i) => (onToggle
    ? html`<button type="button" key=${s.key} class=${cls("legend-i", off?.has(s.key) && "off")} aria-pressed=${!off?.has(s.key)} title=${tags[i] === s.name ? "Click to hide or show" : s.name} aria-label=${s.name} onClick=${() => onToggle(s.key)}>${chip(s, i)}</button>`
    : html`<span key=${s.key} class="legend-i" title=${tags[i] === s.name ? undefined : s.name}>${chip(s, i)}</span>`))}${also}
    ${rest.length > 0 && html`<button type="button" class="legend-m" title=${rest.map((s) => s.name).join(", ")} aria-label=${`Show ${rest.length} more`} onClick=${() => setOpen(true)}>+${rest.length}</button>`}
    ${open && html`<button type="button" class="legend-m" onClick=${() => setOpen(false)}>Less</button>`}</div>`;
}
export const useOff = (series) => {
  const [off, set] = useState(() => new Set());
  const toggle = (k) => set((o) => {
    const n = new Set(o);
    n.has(k) ? n.delete(k) : n.add(k);
    return series.every((s) => n.has(s.key)) ? new Set() : n;
  });
  return [off, toggle];
};

/** Label sumbu waktu dua tingkat: rincian di atas, tahun atau tanggal di bawah saat berganti. */
function timeLabel(k, unit) {
  const p = pieces(k);
  if (!p) return [String(k), ""];
  const two = (n) => String(n).padStart(2, "0");
  switch (unit) {
    case "year": return [String(p.y), ""];
    case "quarter": return ["Q" + Math.ceil(p.m / 3), String(p.y)];
    case "month": return [MONTHS[p.m - 1], String(p.y)];
    case "hour": case "minute": return [`${two(p.h)}:${two(p.i)}`, `${p.d} ${MONTHS[p.m - 1]}`];
    default: return [`${p.d} ${MONTHS[p.m - 1]}`, String(p.y)];
  }
}
function pickTimeTicks(keys, unit, gap) {
  const labels = keys.map((k) => (k === null ? ["(empty)", ""] : timeLabel(k, unit)));
  const wide = Math.max(...labels.map((l) => Math.max(textWidth(l[0]), l[1] ? textWidth(l[1]) : 0))) + 12;
  const need = Math.max(1, Math.ceil(wide / gap));
  let ok;
  if (unit === "month" && need > 1) {
    const k = [2, 3, 4, 6, 12, 24, 60, 120].find((n) => n >= need) || need;
    ok = keys.map((s) => { const p = pieces(s); return p && (p.y * 12 + p.m - 1) % k === 0; });
  } else if (unit === "quarter" && need > 1) {
    const k = need <= 2 ? 2 : Math.ceil(need / 4) * 4;
    ok = keys.map((s) => { const p = pieces(s); return p && (p.y * 4 + (p.m - 1) / 3) % k === 0; });
  }
  if (!ok || !ok.some(Boolean)) ok = keys.map((_, i) => i % need === 0);
  let last = null;
  return keys.map((_, i) => {
    if (!ok[i]) return null;
    const sub = labels[i][1] !== last ? labels[i][1] : "";
    last = labels[i][1];
    return [labels[i][0], sub];
  });
}

/**
 * Label sumbu mendatar: {items: [[atas, bawah] atau null], h: tinggi yang dipakai, tilt, edge}.
 * band: lebar satu nama, pad: jarak nama pertama dari tepi sumbu, room: bagian tinggi yang boleh dipakai label miring.
 */
export function tagsOf(x, { w, h, left, band, pad, room = 0.32, formats }) {
  const unit = x.col.bucket && !x.col.bucket.includes("_of_") ? x.col.bucket : null, n = x.keys.length;
  if (unit || isTime(x.col.ty)) {
    const t = pickTimeTicks(x.keys, unit || "day", band);
    return h < 110 ? { items: t.map((l) => l && [l[0], ""]), h: 20 } : { items: t, h: t.some((l) => l?.[1]) ? 36 : 22 };
  }
  // Histogram: label di batas batang, bukan di tengahnya.
  if (x.col.bin_width) {
    const f = axisFormat(Math.max(...x.keys.map((k) => Math.abs(Number(k || 0)))), x.col, formats?.[x.col.name]);
    const t = x.keys.map((k) => (k === null ? "(empty)" : f(Number(k))));
    const need = Math.max(1, Math.ceil((Math.max(...t.map((s) => textWidth(s))) + 14) / band));
    return { items: t.map((s, i) => (i % need === 0 ? [s, ""] : null)), h: 22, edge: true };
  }
  const t = x.keys.map((k) => (k === null ? "(empty)" : show(k, x.col, formats?.[x.col.name])));
  const wide = Math.max(...t.map((s) => textWidth(s)));
  if (wide + 8 <= band) return { items: t.map((s) => [s, ""]), h: 22 };
  const bare = tail(t);
  if (!x.col.bucket && Math.max(...bare.map((s) => textWidth(s))) + 6 <= band) return { items: bare.map((s) => [s, ""]), h: 22 };
  if (x.col.bucket) {
    const need = Math.max(1, Math.ceil((wide + 10) / band));
    return { items: t.map((s, i) => (i % need === 0 ? [s, ""] : null)), h: 22 };
  }
  // Label miring tidak boleh lewat dari tepi kiri. Grafik yang terlalu pendek untuk menulis nama tidak menulisnya sama sekali.
  const max = Math.min(110, Math.max(h * room, Math.min(48, (h - 62) / 0.64)));
  if (max < 30) return { items: [], h: 6 };
  const cut = clipAll(t, (i) => Math.min(max, (left + pad + (n > 1 ? (i * (band * n - pad * 2)) / (n - 1) : 0)) / 0.79 - 2));
  const tall = Math.ceil(Math.max(...cut.map((s) => textWidth(s))) * 0.64 + 18);
  if (band >= 13) return { items: cut.map((s) => [s, ""]), h: tall, tilt: true };
  const need = Math.ceil(13 / band);
  return { items: cut.map((s, i) => (i % need === 0 ? [s, ""] : null)), h: tall, tilt: true };
}
/** Label sumbu mendatar yang sudah dipilih tagsOf. at(i): letak tengahnya. Label di ujung digeser secukupnya supaya tidak terpotong. */
export const Tags = ({ of, at, y, w }) => {
  const inside = (p, l) => { const half = Math.max(textWidth(l[0]), l[1] ? textWidth(l[1]) : 0) / 2 + 1; return Math.max(half, Math.min(w - half, p)); };
  return html`<g class="xaxis">${of.items.map((l, i) => l && html`<g key=${i} transform=${`translate(${of.tilt ? at(i) : inside(at(i), l)} ${y})`}>${of.tilt ? html`<text transform="rotate(-38)" text-anchor="end" x="2" y="0">${l[0]}</text>` : html`<text text-anchor="middle">${l[0]}</text>${l[1] && html`<text text-anchor="middle" y="14" class="sub">${l[1]}</text>`}`}</g>`)}</g>`;
};
/** Garis sumbu tegak dan angkanya. Yang terlalu rapat ditulis selang-seling. Yang paling atas selalu ditulis, dan sebisanya yang paling bawah juga. */
export const Lines = ({ ticks, text, Y, high, left, to }) => {
  const T = ticks.length - 1, every = (() => { let k = Math.ceil(15 / (high / Math.max(1, T))); while (k < T && T % k) k++; return k; })(), marked = (i) => (T - i) % every === 0;
  return html`<g class="grid">${ticks.map((t, i) => (marked(i) || t === 0) && html`<g key=${i}><line x1=${left} x2=${to} y1=${Math.round(Y(t)) + 0.5} y2=${Math.round(Y(t)) + 0.5} class=${t === 0 ? "base" : ""} /><text x=${left - 8} y=${Y(t) + 4} text-anchor="end">${marked(i) ? text[i] : ""}</text></g>`)}</g>`;
};

export const barPath = (x, y, w, h, r, end) => {
  if (h <= 0.01 || w <= 0) return "";
  r = Math.min(r, w / 2, h);
  if (end === "up") return `M${x} ${y + h}V${y + r}Q${x} ${y} ${x + r} ${y}H${x + w - r}Q${x + w} ${y} ${x + w} ${y + r}V${y + h}Z`;
  if (end === "down") return `M${x} ${y}V${y + h - r}Q${x} ${y + h} ${x + r} ${y + h}H${x + w - r}Q${x + w} ${y + h} ${x + w} ${y + h - r}V${y}Z`;
  return `M${x} ${y}H${x + w}V${y + h}H${x}Z`;
};

/** Batang dan garis dalam satu grafik. Kalau satuannya beda, jadi dua panel yang sumbunya sejajar. */
export const Duo = ({ split, ...rest }) => (split ? html`<${Twin} ...${rest} />` : html`<${Cartesian} ...${rest} />`);

function Twin({ model, opts, onPick, mini }) {
  const [box, { w, h }] = useSize();
  const [pads, setPads] = useState({});
  const [hot, setHot] = useState(null);
  const parts = useMemo(() => [{ ...model, series: model.series.slice(0, 1) }, { ...model, series: model.series.slice(1) }], [model]);
  // Tempat yang lebar tapi pendek: bersebelahan. Yang kecil: satu baris keterangan untuk dua panel.
  const beside = h > 0 && h < 230 && w >= 600, low = h > 0 && h < 190 && !beside, line = (s) => (s !== model.series[0] && model.x.ordered ? "line" : "box");
  const all = Object.values(pads), l = Math.max(0, ...all.map((p) => p[0])), r = Math.max(0, ...all.map((p) => p[1]));
  const also = (i, own) => model.series.filter((s) => !own.includes(s.key)).map((s) => ({ color: color(s.slot), name: s.name, value: s.values[i] === null ? "\u2013" : show(s.values[i], opts.cols[s.ci], opts.formats?.[opts.cols[s.ci].name]) }));
  return html`<div class=${cls("duo", beside && "beside", low && "low")} ref=${box}>
    <div class="duo-l" hidden=${!low}>${low && html`<${Legend} series=${model.series} rows=${1} mark=${line} />`}</div>
    ${h > 0 && parts.map((m, k) => html`<div class="duo-p" key=${k}>
    ${!low && html`<${Legend} series=${m.series} rows=${1} mark=${line} />`}
    <${Cartesian} model=${m} mini=${mini} onPick=${onPick} opts=${{ ...opts, type: k && model.x.ordered ? "line" : "bar", stack: "none", goal: k ? null : opts.goal, plain: true, also, hot, setHot, bare: !k && !beside, pad: { l: beside ? 0 : l, r: beside ? 0 : r, set: (a, b) => setPads((o) => (o[k]?.[0] === a && o[k]?.[1] === b ? o : { ...o, [k]: [a, b] })) } }} />
  </div>`)}</div>`;
}

/**
 * Garis, area, batang, dan gabungannya. opts: {type, stack: none|stack|full, labels: auto|all|none,
 * missing: gap|line, goal: {value, label}, trendline, zero, fmt}. model.past: masa sebelumnya, digambar abu-abu. Isian pad, hot, also, bare, dan plain dipakai Duo.
 */
export function Cartesian({ model, opts, onPick, mini }) {
  const [box, { w, h }] = useSize();
  const [own, setOwn] = useState(null);
  const setAct = (a) => { setOwn(a); opts.setHot?.(a ? a.i : null); };
  // Panel pasangannya ikut menyorot titik yang sama.
  const act = own || (opts.hot !== null && opts.hot !== undefined ? { i: opts.hot, s: -1 } : null);
  const [off, toggle] = useOff(model.series);
  const { x } = model;
  const series = model.series.filter((s) => !off.has(s.key));
  const unit = x.col.bucket && !x.col.bucket.includes("_of_") ? x.col.bucket : null;
  const n = x.keys.length;
  const type = opts.type, combo = type === "combo", bars = type === "bar" || combo;
  const barS = combo ? series.filter((s) => s === model.series[0]) : bars ? series : [], lineS = combo ? series.filter((s) => s !== model.series[0]) : bars ? [] : series;
  const stack = (type !== "line" && !combo && opts.stack) || "none";
  const col = (s) => opts.cols[s.ci];
  const f = (s) => opts.formats?.[col(s).name] || {};

  // Untuk "bulan sebelumnya" garisnya hanya salinan yang tergeser, jadi cukup disebut di keterangan titiknya.
  const past = !combo && !opts.plain && series.length === 1 && model.series.length === 1 ? model.past : null, ghost = past && past.how !== "step" && stack === "none" && past.values.some((v) => v !== null) ? past.values : null;

  const stacked = useMemo(() => {
    if (stack === "none") return null;
    const up = Array(n).fill(0), down = Array(n).fill(0);
    const total = Array.from({ length: n }, (_, i) => series.reduce((a, s) => a + Math.abs(s.values[i] || 0), 0));
    return series.map((s) => s.values.map((v, i) => {
      if (v === null) return null;
      const y = stack === "full" ? (total[i] ? v / total[i] : 0) : v;
      const side = y >= 0 ? up : down, a = side[i];
      side[i] += y;
      return [a, side[i]];
    }));
  }, [model, off, stack, n]);

  const timed = !unit && isTime(x.col.ty) && !bars && !opts.pad && n > 1;
  // Garis tren: satu untuk tiap deret, atau satu untuk jumlahnya kalau bertumpuk.
  // Satuan waktu yang masih berjalan tidak ikut dihitung, karena angkanya yang belum lengkap membuat tren tampak turun.
  const trends = useMemo(() => {
    if (!opts.trendline || !timely(x.col) || stack === "full") return [];
    const stop = x.keys.findIndex((k) => k === null || running(k, unit)), at = (i) => (timed ? stamp(x.keys[i]) : i);
    const sums = stacked && x.keys.map((_, i) => series.reduce((a, s) => (s.values[i] === null ? a : (a || 0) + s.values[i]), null));
    return (stacked ? [{ s: series[0], values: sums }] : series.map((s) => ({ s, values: s.values }))).map(({ s, values }) => {
      const used = values.map((v, i) => i).filter((i) => (stop < 0 || i < stop) && values[i] !== null && Number.isFinite(values[i]));
      const line = straight(used.map((i) => [at(i), values[i]]));
      return line && { s, from: used[0], to: used[used.length - 1], at: (i) => line(at(i)) };
    }).filter(Boolean);
  }, [model, off, stacked, stack, opts.trendline, timed]);

  const scale = useMemo(() => {
    let lo = Infinity, hi = -Infinity;
    if (stacked) for (const s of stacked) for (const p of s) { if (p) { lo = Math.min(lo, p[0], p[1]); hi = Math.max(hi, p[0], p[1]); } }
    else for (const s of series) for (const v of s.values) if (v !== null && Number.isFinite(v)) { lo = Math.min(lo, v); hi = Math.max(hi, v); }
    if (ghost) for (const v of ghost) if (v !== null) { lo = Math.min(lo, v); hi = Math.max(hi, v); }
    // Ujung garis tren ikut diberi tempat, asal sumbunya tidak jadi melewati nol karena itu.
    const [min, max] = [lo >= 0 ? 0 : -Infinity, hi <= 0 ? 0 : Infinity];
    for (const t of trends) for (const i of [t.from, t.to]) { const v = Math.max(min, Math.min(max, t.at(i))); lo = Math.min(lo, v); hi = Math.max(hi, v); }
    if (opts.goal && Number.isFinite(opts.goal.value) && stack !== "full") { lo = Math.min(lo, opts.goal.value); hi = Math.max(hi, opts.goal.value); }
    if (!Number.isFinite(lo)) [lo, hi] = [0, 1];
    if (stack === "full") return niceScale(Math.min(0, lo), Math.max(hi, 0), 4);
    // Batang dan area selalu mulai dari nol. Garis boleh tidak kalau rentangnya sempit dan jauh dari nol.
    if (type !== "line" || opts.zero || (lo >= 0 && lo < hi * 0.6) || (hi <= 0 && hi > lo * 0.6)) { lo = Math.min(0, lo); hi = Math.max(0, hi); }
    const whole = series.every((s) => s.values.every((v) => v === null || Number.isInteger(v)));
    return niceScale(lo, hi, Math.max(3, Math.min(6, Math.floor(h / 52))), whole);
  }, [model, off, stacked, trends, opts.goal?.value, opts.zero, type, h]);

  const main = series[0] || model.series[0];
  const tick = stack === "full" ? (v) => num(v * 100, { max: 0 }) + "%" : axisFormat(Math.max(Math.abs(scale.lo), Math.abs(scale.hi)), col(main), f(main));
  const yLabels = scale.ticks.map(tick);
  const ownL = Math.ceil(Math.max(...yLabels.map((t) => textWidth(t)))) + 12, left = Math.max(ownL, opts.pad?.l || 0);
  const last = series.map((s) => { let i = n - 1; while (i >= 0 && s.values[i] === null) i--; return i; });
  const ends = type === "line" && !mini && series.length <= 4 && opts.labels !== "none" ? series.map((s, k) => (last[k] === n - 1 ? brief(s.values[n - 1], col(s), f(s)) : "")) : [];
  const goal = opts.goal && Number.isFinite(opts.goal.value) && stack !== "full" ? { name: clip(opts.goal.label || "Target", 110, "600 11px 'Hanken Grotesk'"), value: brief(opts.goal.value, col(main), f(main)) } : null;
  const ownR = Math.ceil(Math.max(10, ...[...ends, goal?.name, goal?.value, trends.length === 1 && "Trend"].map((t) => (t ? textWidth(t, "600 11px 'Hanken Grotesk'") + 14 : 0)))), right = Math.max(ownR, opts.pad?.r || 0);
  useEffect(() => { opts.pad?.set(ownL, ownR); }, [ownL, ownR]);
  const iw = Math.max(10, w - left - right);
  const band = iw / n;
  const spot = type === "bar" && model.series.length === 1 && series.length === 1 && !x.col.bin_width && !opts.plain && opts.spot !== false && !ghost && n > 2;
  // Grafik yang pendek tidak menulis nilai di atas batangnya, supaya batangnya sendiri tetap punya tinggi.
  const low = h < 130;
  const capRoom = spot && !low ? 38 : bars && !mini && opts.labels !== "none" ? 16 : 8;

  const edge = bars || opts.pad ? band / 2 : Math.min(14, band / 2);
  const xt = useMemo(() => (!w ? { items: [], h: 22 } : opts.bare ? { items: [], h: 6 } : tagsOf(x, { w, h, left, band, pad: edge, room: opts.pad ? 0.5 : 0.32, formats: opts.formats })), [model, w, h, band, left, unit, opts.bare]);

  const ih = Math.max(10, h - xt.h - capRoom);
  const Y = (v) => capRoom + ih - ((v - scale.lo) / (scale.hi - scale.lo)) * ih;
  const t0 = timed ? stamp(x.keys[0]) : 0, t1 = timed ? stamp(x.keys.filter((k) => k !== null).pop()) : 1;
  const X = (i) => left + (timed && x.keys[i] !== null ? edge + ((stamp(x.keys[i]) - t0) / Math.max(1, t1 - t0)) * (iw - edge * 2) : n === 1 ? iw / 2 : edge + (i * (iw - edge * 2)) / (n - 1));
  const part_ = unit ? x.keys.findIndex((k) => running(k, unit)) : -1;

  // Batang: paling tebal 24px, sedikit lebih di grafik yang lebar, kecuali histogram yang memang sambung-menyambung.
  const thick = Math.max(24, Math.min(46, w * 0.032));
  const groupN = stacked ? 1 : Math.max(1, barS.length);
  const hist = !!x.col.bin_width;
  const slot = hist ? band - 2 : ghost ? Math.min(band * 0.5, thick - 4) : Math.min(band * 0.78, groupN * thick + (groupN - 1) * 2);
  const bw = Math.max(1, (slot - (groupN - 1) * 2) / groupN);
  const geo = bars ? barS.map((s, k) => s.values.map((v, i) => {
    if (v === null) return null;
    const a = stacked ? stacked[k][i][0] : 0, b = stacked ? stacked[k][i][1] : v;
    const y0 = Y(Math.max(scale.lo, Math.min(scale.hi, a))), y1 = Y(b);
    const px = X(i) - slot / 2 + (stacked ? 0 : k * (bw + 2));
    const top = !stacked || !barS.slice(k + 1).some((o) => o.values[i] !== null && o.values[i] !== 0 && Math.sign(o.values[i]) === Math.sign(v));
    const cut = stacked && !top ? 2 : 0;
    const y = Math.min(y0, y1), hh = Math.abs(y1 - y0);
    return { x: px, y: b >= a ? y + cut : y, w: bw, h: Math.max(v ? Math.min(1, hh) : 0, hh - cut), end: top ? (b >= a ? "up" : "down") : null };
  })) : null;

  // Masa sebelumnya: batang yang lebih lebar di belakang, atau garis abu-abu.
  const wideG = Math.min(band * 0.84, slot + 14);
  const ghostBars = ghost && bars ? ghost.map((v, i) => { if (!v) return null; const y0 = Y(Math.max(scale.lo, Math.min(scale.hi, 0))), y1 = Y(v); return barPath(X(i) - wideG / 2, Math.min(y0, y1), wideG, Math.abs(y1 - y0), 4, v > 0 ? "up" : "down"); }) : null;
  const ghostLine = ghost && !bars ? (() => {
    let d = "", on = false;
    ghost.forEach((v, i) => { if (v === null) { if (opts.missing !== "line") on = false; return; } d += `${on ? "L" : "M"}${X(i).toFixed(1)} ${Y(v).toFixed(1)}`; on = true; });
    return d;
  })() : null;

  const where = (e) => {
    const r = e.currentTarget.getBoundingClientRect(), px = e.clientX - r.left, py = e.clientY - r.top;
    let i = 0;
    if (timed) { let best = Infinity; x.keys.forEach((_, k) => { const d = Math.abs(X(k) - px); if (d < best) { best = d; i = k; } }); }
    else i = Math.max(0, Math.min(n - 1, bars ? Math.floor((px - left) / band) : Math.round(((px - left - edge) / Math.max(1, iw - edge * 2)) * (n - 1))));
    let s = 0;
    if (combo) {
      let best = 14;
      s = -1;
      for (const o of lineS) { const v = o.values[i]; if (v === null) continue; const d = Math.abs(Y(v) - py); if (d < best) { best = d; s = series.indexOf(o); } }
      const b = geo[0]?.[i];
      if (s < 0 && b && px >= b.x - 1 && px <= b.x + b.w + 1) s = series.indexOf(barS[0]);
    } else if (bars) {
      s = geo.findIndex((g) => { const b = g[i]; return b && px >= b.x - 1 && px <= b.x + b.w + 1 && (stacked ? py >= b.y - 1 && py <= b.y + b.h + 1 : true); });
      if (s < 0) s = stacked || series.length > 1 ? -1 : 0;
    } else {
      let best = Infinity;
      series.forEach((o, k) => { const v = stacked ? stacked[k][i]?.[1] : o.values[i]; if (v === null || v === undefined) return; const d = Math.abs(Y(v) - py); if (d < best) { best = d; s = k; } });
    }
    return { i, s, x: e.clientX, y: e.clientY };
  };
  const choose = (a) => { if (a && onPick && series.length) { const k = a.s >= 0 ? a.s : 0; onPick({ i: a.i, s: series[k], all: a.s < 0, x: a.x, y: a.y }); } };
  const keys = (e) => {
    const move = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    const r = e.currentTarget.getBoundingClientRect();
    if (move) {
      e.preventDefault();
      const i = Math.max(0, Math.min(n - 1, (act?.i ?? (move > 0 ? -1 : n)) + move));
      setAct({ i, s: 0, x: r.left + X(i), y: r.top + capRoom + 20 });
    } else if (e.key === "Enter" && act) choose(act);
    else if (e.key === "Escape") setAct(null);
  };
  const title = (i) => (x.keys[i] === null ? "(empty)" : unit ? date(x.keys[i], unit) : show(x.keys[i], x.col, opts.formats?.[x.col.name]));
  const total = (i) => series.reduce((a, s) => a + (s.values[i] || 0), 0);

  const lines = lineS.length && w ? lineS.map((s, k) => {
    const pts = s.values.map((v, i) => (v === null ? null : [X(i), Y(stacked ? stacked[k][i][1] : v), i]));
    const runs = [];
    let run = [];
    for (const p of pts) { if (p) run.push(p); else if (opts.missing !== "line" && run.length) { runs.push(run); run = []; } }
    if (run.length) runs.push(run);
    const d = (a) => a.map((p, i) => `${i ? "L" : "M"}${p[0].toFixed(1)} ${p[1].toFixed(1)}`).join("");
    // Ruas menuju satuan waktu yang masih berjalan digambar putus-putus.
    const cut = part_ === n - 1 && n > 1;
    const solid = runs.map((r) => d(cut ? r.filter((p) => p[2] < n - 1) : r)).join("");
    const tail = cut ? d(pts.filter((p) => p && p[2] >= n - 2)) : "";
    const floor = (p) => Y(stacked ? stacked[k][p[2]][0] : Math.max(scale.lo, Math.min(scale.hi, 0)));
    const area = type === "area" ? runs.map((r) => d(r) + [...r].reverse().map((p) => `L${p[0].toFixed(1)} ${floor(p).toFixed(1)}`).join("") + "Z").join("") : "";
    return { s, solid, tail, area, pts, end: pts.filter(Boolean).pop(), lone: runs.filter((r) => r.length === 1).map((r) => r[0]) };
  }) : [];

  const goalY = goal ? Y(opts.goal.value) : null;
  const spots = goal ? [{ y: goalY - 6, t: goal.name }, { y: goalY + 7, t: goal.value, soft: true }] : [];
  if (ends.length) series.forEach((s, k) => { if (ends[k]) { const y = Y(s.values[n - 1]); if (!spots.some((o) => Math.abs(o.y - y) < 14)) spots.push({ y, t: ends[k] }); } });
  const slopes = trends.map((t) => {
    const a = [X(t.from), t.at(t.from)], b = [X(t.to), t.at(t.to)];
    // Yang keluar dari sumbu dipotong tepat di batasnya.
    const cut = (p, q) => { const v = Math.max(scale.lo, Math.min(scale.hi, p[1])); return v === p[1] ? p : [p[0] + ((v - p[1]) / (q[1] - p[1])) * (q[0] - p[0]), v]; };
    const [p, q] = [cut(a, b), cut(b, a)];
    return { key: t.s.key, color: trends.length > 1 ? color(t.s.slot) : "var(--ink)", d: `M${p[0].toFixed(1)} ${Y(p[1]).toFixed(1)}L${q[0].toFixed(1)} ${Y(q[1]).toFixed(1)}`, end: Y(q[1]) };
  });
  if (slopes.length === 1) {
    // Namanya digeser ke tempat kosong terdekat kalau ujungnya sudah ditempati angka lain.
    const y = [0, -14, 14, -28, 28, -42, 42].map((d) => slopes[0].end + d).find((y) => y >= 8 && y <= capRoom + ih && !spots.some((o) => Math.abs(o.y - y) < 13));
    if (y !== undefined) spots.push({ y, t: "Trend", soft: true });
  }
  const showCaps = bars && !lineS.length && !mini && stack !== "full" && (stacked || series.length === 1) && opts.labels !== "none" && (opts.labels === "all" ? band >= 16 : n <= 8);
  // Satu batang disorot: yang ditunjuk, atau yang tertinggi. Nilainya ditulis di atasnya.
  const lit = spot ? act?.i ?? peak(series[0].values) : -1, glow = main.slot === 1 ? "var(--c1)" : "var(--spot)";
  const said = !low && lit >= 0 && series[0].values[lit] !== null && !showCaps && opts.labels !== "all" && !(past && own) ? (() => {
    const v = series[0].values[lit], a = title(lit) + (lit === part_ ? ", so far" : ""), t = show(v, col(main), f(main)), wide = Math.max(textWidth(a), textWidth(t, "700 12px 'Hanken Grotesk'"));
    return { a, t, wide, x: Math.max(left + wide / 2, Math.min(w - right - wide / 2, X(lit))), y: Math.max(26, Y(Math.max(v, 0)) - 8) };
  })() : null;
  const capV = (i) => (stacked ? total(i) || null : series[0]?.values[i]) ?? null;
  const capW = (t) => textWidth(t, "600 11px 'Hanken Grotesk'");
  // Kalau tidak muat dengan "Rp"-nya, tulis angkanya saja. Yang masih bertabrakan dengan tetangganya dilewati.
  const tight = showCaps && !isPct(col(main), f(main)) && x.keys.some((_, i) => capV(i) !== null && capW(brief(capV(i), col(main), f(main))) > band - 4);
  let prev = null;
  const caps = showCaps ? x.keys.map((_, i) => {
    const v = capV(i);
    if (v === null) return null;
    const t = tight ? short(v) : brief(v, col(main), f(main));
    const hi = stacked ? Math.max(...stacked.map((s) => s[i]?.[1] ?? 0)) : Math.max(v, 0);
    const c = { x: X(i), y: v < 0 && !stacked ? Y(v) + 14 : Y(Math.max(hi, ghost?.[i] ?? 0)) - 6, t, w: capW(t) };
    if (prev && c.x - prev.x < (c.w + prev.w) / 2 + 4 && Math.abs(c.y - prev.y) < 12) return null;
    return (prev = c);
  }) : [];

  return html`<div class="chart">
    ${model.series.length > 1 && !opts.plain && html`<${Legend} series=${model.series} off=${off} onToggle=${toggle} mark=${(s) => (type === "line" || (combo && s !== model.series[0]) ? "line" : "box")} also=${trends.length > 1 && html`<span><svg class="dashes" width="18" height="2" aria-hidden="true"><line x2="18" y1="1" y2="1" /></svg>Trend</span>`} />`}
    ${ghost && html`<${Legend} mark=${bars ? "box" : "line"} series=${[{ key: "now", name: main.name, slot: main.slot }, { key: "was", name: past.name[0].toUpperCase() + past.name.slice(1), was: true }]} />`}
    <div class="chart-in" ref=${box}>
      ${w > 40 && h > 22 && html`<svg width=${w} height=${h} role="img" aria-label=${`Chart of ${model.series.map((s) => s.name).join(", ")} by ${x.col.label}${past ? `, compared with ${past.name}` : ""}. Use the left and right arrow keys to read the values.`} tabindex="0" class=${cls("plot", onPick && "pickable")}
        onPointerMove=${(e) => setAct(where(e))} onPointerLeave=${() => setAct(null)} onClick=${(e) => { const a = where(e); if (onPick) setAct(null); choose(a); }} onKeyDown=${keys} onBlur=${() => setAct(null)}>
        <${Lines} ticks=${scale.ticks} text=${yLabels} Y=${Y} high=${ih} left=${left} to=${w - right} />
        ${bars && act && html`<rect class="hoverband" x=${left + act.i * band} y=${capRoom} width=${band} height=${ih} />`}
        ${bars && goalY !== null && html`<line class="goal" x1=${left} x2=${w - right} y1=${goalY} y2=${goalY} />`}
        ${ghostBars && html`<g class="was">${ghostBars.map((d, i) => d && html`<path key=${i} d=${d} />`)}</g>`}
        ${bars && geo.map((g, k) => html`<g key=${barS[k].key} fill=${color(barS[k].slot)}>${g.map((b, i) => b && html`${ghost && i === part_ && html`<path d=${barPath(b.x, b.y, b.w, b.h, 4, b.end)} fill="var(--under)" />`}<path key=${i} d=${barPath(b.x, b.y, b.w, b.h, 4, b.end)} fill=${i === lit ? glow : undefined} class=${cls("batang", i === part_ && "part", act && act.i === i && (act.s < 0 || series[act.s] === barS[k]) && "on")} />`)}</g>`)}
        ${lines.map((l) => html`<g key=${l.s.key}>${l.area && html`<path d=${l.area} fill=${color(l.s.slot)} class=${stacked && series.length > 1 ? "area thick" : "area"} />`}</g>`)}
        ${!bars && goalY !== null && html`<line class="goal" x1=${left} x2=${w - right} y1=${goalY} y2=${goalY} />`}
        ${!bars && act && html`<line class="cross" x1=${X(act.i)} x2=${X(act.i)} y1=${capRoom} y2=${capRoom + ih} />`}
        ${ghostLine && html`<path d=${ghostLine} class="was" />`}
        ${ghostLine && act && ghost[act.i] !== null && html`<circle cx=${X(act.i)} cy=${Y(ghost[act.i])} r="4" class="was dot" />`}
        ${lines.map((l) => html`<g key=${"l" + l.s.key} stroke=${color(l.s.slot)} class="line">${(!combo || x.ordered) && html`<path d=${l.solid} />`}${l.tail && html`<path d=${l.tail} class="tail" />`}
          ${(combo && !x.ordered ? l.pts.filter(Boolean) : l.lone).map((p) => html`<circle cx=${p[0]} cy=${p[1]} r="4" fill=${color(l.s.slot)} class="dot" />`)}
          ${!mini && l.end && html`<circle cx=${l.end[0]} cy=${l.end[1]} r="4" fill=${color(l.s.slot)} class="dot" />`}
          ${act && l.pts[act.i] && html`<circle cx=${l.pts[act.i][0]} cy=${l.pts[act.i][1]} r="5" fill=${color(l.s.slot)} class="dot" />`}</g>`)}
        ${slopes.map((t) => html`<g key=${"t" + t.key} class="slope">${(bars || stacked) && html`<path d=${t.d} class="under" />`}<path d=${t.d} stroke=${t.color} /></g>`)}
        ${spots.map((s) => html`<text class=${cls("cap", s.soft && "soft")} x=${w - right + 9} y=${s.y + 4}>${s.t}</text>`)}
        ${caps.map((c, i) => c && html`<text key=${i} class="cap halo" x=${c.x} y=${c.y} text-anchor="middle">${c.t}</text>`)}
        ${said && html`<g class="said"><rect x=${said.x - said.wide / 2 - 4} y=${said.y - 26} width=${said.wide + 8} height="31" rx="4" /><text x=${said.x} y=${said.y - 14} text-anchor="middle">${said.a}</text><text x=${said.x} y=${said.y} text-anchor="middle" class="cap">${said.t}</text></g>`}
        <${Tags} of=${xt} at=${(i) => (xt.edge ? left + i * band : X(i))} y=${capRoom + ih + 15} w=${w} />
      </svg>`}
    </div>
    ${own && series.length > 0 && !said && html`<${Tip} at=${own} title=${title(own.i)} foot=${act.i === part_ ? "Still in progress, so this number is not final" : null}
      rows=${[...series.map((s, k) => ({ color: act.i === lit ? glow : color(s.slot), name: s.name, on: act.s === k && series.length > 1, value: s.values[act.i] === null ? "\u2013" : show(s.values[act.i], col(s), f(s)) + (stack === "full" ? ` (${num((Math.abs(s.values[act.i]) / (series.reduce((a, o) => a + Math.abs(o.values[act.i] || 0), 0) || 1)) * 100, { max: 1 })}%)` : "") })),
        ...(past ? since(past, act.i, series[0].values[act.i], col(main), f(main), opts.good) : []),
        ...(opts.also?.(own.i, series.map((s) => s.key)) || []),
        ...(stacked && stack !== "full" && series.length > 1 && series.every((s) => s.add) ? [{ name: "Total", value: show(total(act.i), col(main), f(main)) }, ...(model.past && !off.size ? since(model.past, act.i, total(act.i), col(main), f(main), opts.good) : [])] : []),
        ...(trends.length === 1 && act.i >= trends[0].from && act.i <= trends[0].to && trends[0].at(act.i) >= scale.lo ? [{ name: "Trend", value: brief(trends[0].at(act.i), col(main), f(main)) }] : [])]} />`}
  </div>`;
}

const NAMES = "500 13px 'Hanken Grotesk'", VALUES = "700 18px 'Hanken Grotesk'", TINY = "600 12px 'Hanken Grotesk'";

/** Batang mendatar, cocok untuk nama yang panjang. Isinya bisa digulir. */
export function RowBars({ model, opts, onPick }) {
  const [box, { w, h }] = useSize();
  const [act, setAct] = useState(null);
  const [off, toggle] = useOff(model.series);
  const series = model.series.filter((s) => !off.has(s.key));
  const { x } = model;
  const full = opts.stack === "full";
  const col = (s) => opts.cols[s.ci], f = (s) => opts.formats?.[col(s).name] || {};
  const sums = x.keys.map((_, i) => series.reduce((a, s) => a + (s.values[i] || 0), 0));
  const abs = x.keys.map((_, i) => series.reduce((a, s) => a + Math.abs(s.values[i] || 0), 0));
  const lo = full ? 0 : Math.min(0, ...sums), hi = full ? 1 : Math.max(0, ...(series.length > 1 ? abs : sums), 1e-12);
  const main = series[0] || model.series[0];
  const name = (k) => (k === null ? "(empty)" : show(k, x.col, opts.formats?.[x.col.name]));
  const text = (i) => (full ? "" : opts.labels === "none" ? "" : series.length === 1 && series[0].values[i] === null ? "\u2013" : opts.exact ? show(sums[i], col(main), f(main)) : brief(sums[i], col(main), f(main)));
  // Baris, tulisan, dan batangnya ikut membesar kalau kartunya tinggi. Nama paling banyak memakai sepertiga lebarnya.
  const n = x.keys.length, z = Math.max(1, Math.min(1.5, h / Math.max(1, n) / 44)), NAME = "500 12.5px 'Hanken Grotesk'", names = x.keys.map(name);
  const stack = w > 0 && (w < 200 || (w < 260 && h / Math.max(1, n) >= 36)), row = stack ? rowSize(h, n, 30, 35) : rowSize(h, n, 18, 25);
  const wide = Math.min(190 * z, w ? Math.max(64, w * 0.36) : 190, Math.max(...names.map((s) => textWidth(s, NAME))) * z + 6), large = Math.max(...x.keys.map((_, i) => textWidth(text(i), TINY))) * z;
  const vals = Math.ceil(large) + 13, tags = clipAll(names, stack ? (w - large - 12) / z : (wide - 2) / z, NAME);
  const at = (e, i, s) => { const r = e.currentTarget.getBoundingClientRect(); setAct({ i, s, x: e.clientX || r.left + 120, y: e.clientY || r.top }); };
  return html`<div class="chart">
    ${model.series.length > 1 && html`<${Legend} series=${model.series} off=${off} onToggle=${toggle} />`}
    <div class=${cls("rowbars", stack && "stack")} ref=${box} style=${{ "--row": row.toFixed(1) + "px", "--name": wide + "px", "--val": vals + "px", "--z": z.toFixed(2) }}>
      ${x.keys.map((k, i) => {
        const part_ = 100 / (hi - lo);
        return html`<button type="button" key=${keyOf(k)} class=${cls("rowbar", act?.i === i && "on")} disabled=${!onPick} aria-label=${[names[i], text(i)].filter(Boolean).join(", ")} onPointerMove=${(e) => at(e, i, e.target.dataset?.s)} onPointerLeave=${() => setAct(null)} onFocus=${(e) => at(e, i)} onBlur=${() => setAct(null)}
          onClick=${(e) => onPick?.({ i, s: series[Number(e.target.dataset?.s) || 0], all: series.length > 1 && e.target.dataset?.s === undefined, x: e.clientX, y: e.clientY })}>
          ${stack ? html`<span class="rowbar-h"><span class="rowbar-n" title=${names[i]}>${tags[i]}</span><b>${text(i)}</b></span>` : html`<span class="rowbar-n" title=${names[i]}>${tags[i]}</span>`}
          <span class="rowbar-t"><span class="rowbar-w">
            ${series.length === 1 && !full ? html`<i data-s="0" style=${{ background: color(main.slot), left: `${((Math.min(sums[i], 0) - lo) * part_).toFixed(3)}%`, width: `${(Math.abs(sums[i]) * part_).toFixed(3)}%` }} class=${sums[i] < 0 ? "neg" : ""}></i>`
              : html`<span class="rowbar-s" style=${{ width: full ? "100%" : `${(abs[i] * part_).toFixed(3)}%` }}>${series.map((s, j) => s.values[i] ? html`<i data-s=${j} style=${{ background: color(s.slot), flexGrow: Math.abs(s.values[i]) }}></i>` : null)}</span>`}
            ${!stack && text(i) && html`<b style=${{ left: `${((Math.max(series.length > 1 ? abs[i] : sums[i], 0) - lo) * part_).toFixed(3)}%` }}>${text(i)}</b>`}
          </span></span>
        </button>`;
      })}
    </div>
    ${act && html`<${Tip} at=${act} title=${name(x.keys[act.i])} rows=${series.map((s, j) => ({ color: color(s.slot), name: s.name, on: String(j) === String(act.s) && series.length > 1, value: s.values[act.i] === null ? "\u2013" : show(s.values[act.i], col(s), f(s)) + (series.length > 1 && full ? ` (${num((Math.abs(s.values[act.i]) / (abs[act.i] || 1)) * 100, { max: 1 })}%)` : "") }))} />`}
  </div>`;
}

/** Bagian-bagian dari satu keseluruhan, dipakai batang komposisi dan pai. */
function slices(model, max) {
  const s = model.series[0];
  let list = model.x.keys.map((k, i) => ({ k, i, v: Math.max(0, s.values[i] || 0) })).filter((p) => p.v > 0);
  const total = list.reduce((a, p) => a + p.v, 0);
  if (list.length > max) {
    const rank = [...list].sort((a, b) => b.v - a.v), keep = new Set(rank.slice(0, max - 1));
    const rest = list.filter((p) => !keep.has(p));
    list = [...list.filter((p) => keep.has(p)), { k: "\u0001", rest: rest.length, v: rest.reduce((a, p) => a + p.v, 0), i: -1 }];
  }
  return { list, total };
}
function useSlices(model, opts, max) {
  const { list, total } = slices(model, max);
  const parts = list.map((p) => ({ ...p, key: keyOf(p.k), rest: p.rest }));
  paint(parts, opts.slots);
  const main = model.series[0], c = opts.cols[main.ci], f = opts.formats?.[c.name] || {};
  const name = (p) => (p.rest ? `Other (${p.rest})` : p.k === null ? "(empty)" : show(p.k, model.x.col));
  const pct = (p) => num((p.v / (total || 1)) * 100, { max: p.v / total < 0.1 ? 1 : 0 }) + "%";
  return { parts, total, name, pct, c, f, main };
}

/** Batang yang dibagi-bagi, dengan rincian di bawahnya: berjajar kalau kartunya lebar, daftar kalau sempit, dua kolom ringkas kalau pendek. */
export function Share({ model, opts, onPick }) {
  const [box, { w, h }] = useSize();
  const [act, setAct] = useState(null);
  const { parts, total, name, pct, c, f, main } = useSlices(model, opts, 6), n = parts.length;
  const inner = Math.max(0, w - (n - 1) * 2);
  const pick = (p, e) => p.i >= 0 && onPick?.({ i: p.i, s: main, x: e.clientX, y: e.clientY });
  const over = (p) => (e) => { const r = e.currentTarget.getBoundingClientRect(); setAct({ p, x: e.clientX || r.left + r.width / 2, y: e.clientY || r.top }); };
  const zoomed = Math.max(1, Math.min(1.6, h / 320, w / 420));
  const cell = Math.max(...parts.map((p) => Math.max(textWidth(name(p), NAMES) + 19, textWidth(show(p.v, c, f), VALUES) + textWidth(pct(p), NAMES) + 9))) + 22;
  const fit = (() => {
    if (!w || !h) return { mode: "list", z: 1, bar: 40, cols: 1, some: n };
    // Sebaris kalau bisa, lalu dua baris. Yang tinggi lebih pas sebagai daftar.
    for (const z of [zoomed, 1]) for (const cols of [n, Math.ceil(n / 2)]) {
      const bar = Math.min(260, Math.max(30, h * 0.36)), rows = Math.ceil(n / cols);
      if (h < w * 1.05 && cols * cell * z <= w + 22 && bar + 18 + rows * 50 * z + (rows - 1) * 12 <= h) return { mode: "tiles", z, bar, cols, some: n };
    }
    const line = Math.max(...parts.map((p) => textWidth(name(p), NAMES) + textWidth(show(p.v, c, f), NAMES) + textWidth(pct(p), NAMES))) + 50;
    for (const z of [zoomed, 1]) { const bar = Math.min(180, Math.max(28, h * 0.22)); if ((w >= 200 || line * z <= w) && bar + 14 + n * 26 * z <= h) return { mode: "list", z, bar, cols: 1, some: n }; }
    const bar = Math.max(18, Math.min(110, h * 0.2)), cols = w >= 220 ? 2 : 1, rest = h - bar - 8, room = Math.max(1, Math.floor(rest / 17)) * cols;
    return { mode: "small", z: 1, bar, cols, some: n > room ? Math.max(1, room - 1) : n, row: Math.max(17, Math.min(h > 240 ? 32 : 20, rest / Math.ceil(n / cols))) };
  })();
  const row = fit.row || (fit.mode === "list" && h ? Math.min(46, (h - fit.bar - 14) / n) : undefined);
  const { mode, z, some } = fit, fits = (p) => (p.v / total) * inner > (textWidth(pct(p), TINY) + 16) * z, small = mode === "small";
  const tags = small ? clipAll(parts.map(name), w / fit.cols - (fit.cols > 1 ? 62 : 54), "500 12.5px 'Hanken Grotesk'") : parts.map(name);
  return html`<div class="share" ref=${box} style=${{ "--z": z.toFixed(2), gap: small ? "8px" : undefined }}><div class="share-bar" style=${{ height: `${Math.round(fit.bar)}px` }}>${parts.map((p) =>
      html`<button type="button" key=${p.key} disabled=${!onPick || p.i < 0} aria-label=${`${name(p)}: ${show(p.v, c, f)}, ${pct(p)}`} style=${{ flexGrow: p.v / total, background: color(p.slot), color: p.rest ? "var(--card)" : `var(--on${p.slot + 1})` }} class=${act?.p.key === p.key ? "on" : ""} onPointerMove=${over(p)} onPointerLeave=${() => setAct(null)} onFocus=${over(p)} onBlur=${() => setAct(null)} onClick=${(e) => pick(p, e)}>${fits(p) && pct(p)}</button>`)}</div>
    <ul class=${cls("parts", mode)} style=${{ "--n": fit.cols, "--row": row && `${Math.floor(row)}px` }}>${parts.slice(0, some).map((p, i) => html`<li key=${p.key} title=${small ? `${name(p)}: ${show(p.v, c, f)}` : undefined}><i class="box" style=${{ background: color(p.slot) }}></i><span>${tags[i]}</span><b>${small ? pct(p) : show(p.v, c, f)}</b>${!small && html`<em>${fits(p) ? "" : pct(p)}</em>`}</li>`)}
      ${some < n && html`<li class="more" title=${parts.slice(some).map((p) => `${name(p)}: ${pct(p)}`).join("\n")}>+${n - some} more</li>`}</ul>
    ${act && html`<${Tip} at=${act} title=${name(act.p)} rows=${[{ color: color(act.p.slot), name: main.name, value: show(act.p.v, c, f) }, { name: "of total", value: pct(act.p) }]} />`}
  </div>`;
}

export function Pie({ model, opts, onPick }) {
  const [box, { w, h }] = useSize();
  const [act, setAct] = useState(null);
  const { parts, total, name, pct, c, f, main } = useSlices(model, opts, 7), n = parts.length;
  // Lingkaran dan daftarnya berbagi tempat. Daftar yang tidak muat diringkas, bukan dipotong di tengah barisnya.
  const wide = w > h * 1.25 && (w > 200 || h < 150), z = Math.max(1, Math.min(1.6, h / (wide ? 300 : 420), w / (wide ? 460 : 300)));
  const row = (n * 26 * z <= (wide ? h : h * 0.55) ? 26 : Math.max(17, Math.min(20, (wide ? h : h * 0.55) / n))) * z, d = Math.max(56, Math.min(wide ? w * 0.48 : w, wide ? h : Math.max(h * 0.45, h - 12 - n * row)) - 6), R = d / 2, r = R * 0.62;
  const room = Math.max(1, Math.floor((wide ? h : h - d - 12) / row)), some = h && n > room ? Math.max(1, room - 1) : n;
  const side = wide ? Math.min(260 * z, w - d - (w > 320 ? 26 : 12)) : Math.min(320 * z, w), told = side >= 104, tags = w ? clipAll(parts.map(name), side / z - (told ? 62 : 20), NAMES) : parts.map(name);
  const sum = brief(total, c, f), size = Math.min(R * 0.26, 40, (r * 1.6) / (textWidth(sum, "700 17px 'Hanken Grotesk'") / 17));
  let a = -Math.PI / 2;
  const arcs = parts.map((p) => {
    const t = (p.v / total) * Math.PI * 2, a0 = a, a1 = (a += t);
    const gap = parts.length > 1 ? 1 : 0;
    const pt = (rad, ang, off) => `${(R + rad * Math.cos(ang + off / rad)).toFixed(2)} ${(R + rad * Math.sin(ang + off / rad)).toFixed(2)}`;
    const big = t > Math.PI ? 1 : 0;
    const path = parts.length === 1
      ? `M${R} 0A${R} ${R} 0 1 1 ${R - 0.01} 0ZM${R} ${R - r}A${r} ${r} 0 1 0 ${R + 0.01} ${R - r}Z`
      : `M${pt(R, a0, gap)}A${R} ${R} 0 ${big} 1 ${pt(R, a1, -gap)}L${pt(r, a1, -gap)}A${r} ${r} 0 ${big} 0 ${pt(r, a0, gap)}Z`;
    return { p, path };
  });
  return html`<div class=${cls("pie", wide && "wide")} ref=${box} style=${{ "--z": z.toFixed(2), gap: wide && w <= 320 ? "12px" : undefined }}>
    ${w > 40 && html`<svg width=${d} height=${d} role="img" aria-label=${parts.map((p) => `${name(p)} ${pct(p)}`).join(", ")}>
      ${arcs.map(({ p, path }) => html`<path key=${p.key} d=${path} fill=${color(p.slot)} fill-rule="evenodd" class=${cls("batang", onPick && p.i >= 0 && "pick", act?.p.key === p.key && "on")} onPointerMove=${(e) => setAct({ p, x: e.clientX, y: e.clientY })} onPointerLeave=${() => setAct(null)} onClick=${(e) => p.i >= 0 && onPick?.({ i: p.i, s: main, x: e.clientX, y: e.clientY })} />`)}
      ${size >= 11 && html`<text x=${R} y=${d > 110 ? R + size * 0.04 : R + size * 0.35} class="pie-n" style=${{ fontSize: `${size.toFixed(1)}px` }} text-anchor="middle">${sum}</text>${d > 110 && html`<text x=${R} y=${R + size * 0.04 + 8 + 11 * z} class="pie-l" text-anchor="middle">total</text>`}`}
    </svg>`}
    <ul class="parts" style=${{ "--row": `${row}px` }}>${parts.slice(0, some).map((p, i) => html`<li key=${p.key} title=${`${name(p)}: ${show(p.v, c, f)}`}><i class="box" style=${{ background: color(p.slot) }}></i><span>${tags[i]}</span>${told && html`<b>${pct(p)}</b>`}</li>`)}
      ${some < n && html`<li class="more" title=${parts.slice(some).map((p) => `${name(p)}: ${pct(p)}`).join("\n")}>+${n - some} more</li>`}</ul>
    ${act && html`<${Tip} at=${act} title=${name(act.p)} rows=${[{ color: color(act.p.slot), name: main.name, value: show(act.p.v, c, f) }, { name: "of total", value: pct(act.p) }]} />`}
  </div>`;
}

/** Sebaran titik. Warna paling banyak tiga kelompok supaya tetap terbedakan. */
export function Scatter({ res, pick, opts, onPick }) {
  const [box, { w, h }] = useSize();
  const [act, setAct] = useState(null);
  const { cols, rows } = res, xc = cols[pick.x], yc = cols[pick.ys[0]];
  const f = (c) => opts.formats?.[c.name] || {};
  const { pts, groups, hidden } = useMemo(() => {
    const g = new Map(), p = [];
    rows.forEach((r, ri) => {
      const x = Number(r[pick.x]), y = Number(r[pick.ys[0]]);
      if (r[pick.x] === null || r[pick.ys[0]] === null || !Number.isFinite(x) || !Number.isFinite(y)) return;
      const k = pick.by === null || pick.by === undefined ? "" : keyOf(r[pick.by]);
      if (!g.has(k)) g.set(k, { key: k, name: k ? (r[pick.by] === null ? "(empty)" : show(r[pick.by], cols[pick.by])) : yc.label, n: 0 });
      g.get(k).n++;
      p.push({ x, y, k, ri });
    });
    const top = [...g.values()].sort((a, b) => b.n - a.n), keep = top.slice(0, 3);
    const rest = top.length > keep.length ? { key: "\u0001", name: `Other (${top.length - keep.length})`, rest: true } : null;
    paint(keep, opts.slots);
    if (rest) paint([rest]);
    const slot = new Map(keep.map((s) => [s.key, s.slot]));
    for (const o of p) o.c = slot.has(o.k) ? slot.get(o.k) : -1;
    return { pts: p, groups: rest ? [...keep, rest] : keep, hidden: 0 };
  }, [res, pick.x, pick.ys[0], pick.by]);
  const span = (k) => { let lo = Infinity, hi = -Infinity; for (const p of pts) { lo = Math.min(lo, p[k]); hi = Math.max(hi, p[k]); } if (!pts.length) return [0, 1]; if (lo >= 0 && lo < hi * 0.4) lo = 0; return [lo, hi]; };
  const sx = niceScale(...span("x"), Math.max(2, Math.floor(w / 110))), sy = niceScale(...span("y"), Math.max(2, Math.floor(h / 56)));
  const fx = axisFormat(Math.max(Math.abs(sx.lo), Math.abs(sx.hi)), xc, f(xc)), fy = axisFormat(Math.max(Math.abs(sy.lo), Math.abs(sy.hi)), yc, f(yc));
  const left = Math.ceil(Math.max(...sy.ticks.map((t) => textWidth(fy(t))))) + 12, right = 14, topPad = 26, bottom = 38;
  const X = (v) => left + ((v - sx.lo) / (sx.hi - sx.lo)) * (w - left - right), Y = (v) => topPad + (1 - (v - sy.lo) / (sy.hi - sy.lo)) * (h - topPad - bottom);
  const near = (e) => {
    const r = e.currentTarget.getBoundingClientRect(), px = e.clientX - r.left, py = e.clientY - r.top;
    let best = 26 * 26, hit = null;
    for (const p of pts) { const d = (X(p.x) - px) ** 2 + (Y(p.y) - py) ** 2; if (d < best) { best = d; hit = p; } }
    return hit && { p: hit, x: e.clientX, y: e.clientY };
  };
  // Titik digambar sebagai satu jalur per kelompok supaya ribuan titik tetap ringan.
  const path = (g) => pts.filter((p) => (g.rest ? p.c < 0 : p.k === g.key)).map((p) => `M${X(p.x).toFixed(1)} ${Y(p.y).toFixed(1)}h0`).join("");
  return html`<div class="chart">${groups.length > 1 && html`<${Legend} series=${groups} />`}<div class="chart-in" ref=${box}>
    ${w > 60 && h > 60 && html`<svg width=${w} height=${h} role="img" aria-label=${`Scatter plot of ${yc.label} against ${xc.label}, ${pts.length} points`} class=${cls("plot", onPick && "pickable")} onPointerMove=${(e) => setAct(near(e))} onPointerLeave=${() => setAct(null)} onClick=${(e) => { const a = near(e); if (a) onPick?.({ row: a.p.ri, x: e.clientX, y: e.clientY }); }}>
      <g class="grid">${sy.ticks.map((t) => html`<g key=${t}><line x1=${left} x2=${w - right} y1=${Y(t)} y2=${Y(t)} class=${t === 0 ? "base" : ""} /><text x=${left - 8} y=${Y(t) + 4} text-anchor="end">${fy(t)}</text></g>`)}<text class="axis-n" x="0" y="11">${yc.label}</text></g>
      <g class="xaxis">${sx.ticks.map((t) => html`<text key=${t} x=${X(t)} y=${h - bottom + 17} text-anchor="middle">${fx(t)}</text>`)}<text class="axis-n" x=${w - right} y=${h - 4} text-anchor="end">${xc.label}</text></g>
      ${groups.map((g) => html`<path key=${g.key} d=${path(g)} stroke=${color(g.slot)} class=${cls("dots", pts.length > 600 && "many")} />`)}
      ${act && html`<circle cx=${X(act.p.x)} cy=${Y(act.p.y)} r="6" fill=${color(act.p.c)} class="dot" />`}
    </svg>`}</div>
    ${act && html`<${Tip} at=${act} title=${pick.by !== null && pick.by !== undefined ? show(rows[act.p.ri][pick.by], cols[pick.by]) || "(empty)" : opts.nameCol !== undefined && opts.nameCol >= 0 ? show(rows[act.p.ri][opts.nameCol], cols[opts.nameCol]) : ""} rows=${[{ color: color(act.p.c), name: yc.label, value: show(rows[act.p.ri][pick.ys[0]], yc, f(yc)) }, { name: xc.label, value: show(rows[act.p.ri][pick.x], xc, f(xc)) }]} />`}
  </div>`;
}

// Angka

const BIG = "700 28px 'Hanken Grotesk'";

/** Angka besar yang selalu muat: dikecilkan sampai 36px, lalu pakai tulisan yang lebih pendek, baru dikecilkan lagi. */
function fitted(full, short, size, w) {
  const wide = (t) => textWidth(t, `700 ${size}px 'Hanken Grotesk'`);
  let text = full;
  if (w && wide(full) > w - 4 && (size * (w - 4)) / wide(full) >= 36) return { text, size: (size * (w - 4)) / wide(full) };
  if (w && wide(full) > w - 4) { const s = short(); if (wide(s) < wide(full)) text = s; }
  return { text, size: w && wide(text) > w - 4 ? Math.max(15, (size * (w - 4)) / wide(text)) : size };
}
/** Ukuran angka di halaman pertanyaan: ikut membesar di layar yang tinggi. */
const roomy = (h, part) => Math.max(22, Math.min(h * part || 40, Math.max(72, Math.min(128, h * 0.16))));

/** Tulisan pendamping ikut membesar, tapi lebih pelan daripada angkanya. */
const zoom = (size) => Math.max(1, Math.min(1.7, size / 44));
/** Tinggi judul kartu ditambah jarak ke angkanya. Kartu yang sangat pendek memakai yang lebih rapat. */
const lid = (h) => (h < 110 ? 30 : 38);

/**
 * Ukuran angka di kartu dashboard: sebesar yang muat, paling kecil 28px. low(z, size): tinggi isi di bawah angkanya.
 * row: lencana di samping angka (side), di baris sendiri (under), atau sebaris dengan kalimat pembandingnya (join).
 */
function kpiFit({ w, h, full, short, chip, low = () => 0, part, max = 160 }) {
  if (!w) return { text: full, size: 28, z: 1, row: "side", lines: 1 };
  const cw = chip ? textWidth(chip, "700 13px 'Hanken Grotesk'") + 38 : 0, top = Math.floor(Math.max(28, Math.min(max, part ? (h - 36) * part : 28 + (h - 138) * 0.42)));
  const unit = (t) => textWidth(t, BIG) / 28, tall = (s, under) => lid(h) + s * 1.12 + (under ? 4 + 22 * zoom(s) : 0) + low(zoom(s), s);
  const best = (t, under) => { for (let s = top; s >= 28; s--) if (unit(t) * s + (under ? 0 : cw * zoom(s)) + 2 <= w && tall(s, under) <= h) return s; return 0; };
  const done = (text, size, row) => ({ text, size, row, z: zoom(size), lines: tall(size, row !== "side") + 20 * zoom(size) <= h ? 2 : 1 });
  for (const t of [full, short()]) {
    const a = best(t, false), b = chip ? best(t, true) : 0;
    if (a || b) return b > a * 1.25 ? done(t, b, "under") : done(t, a, "side");
  }
  const t = unit(full) * 28 + 2 <= w ? full : short();
  return done(t, Math.max(15, Math.min(28, (w - 2) / unit(t))), chip ? "join" : "side");
}

/** Kerangka kartu angka di dashboard: ikon, judul, garis kecil, lalu isinya. head dibuat oleh kartunya. */
const Kpi = ({ head, icon, side, children, box, fit, h }) => html`<div class=${cls("kpi", h > 0 && lid(h) < 38 && "low")} ref=${box} style=${{ "--z": fit.z.toFixed(2), "--lines": fit.lines }}>${head(html`<span class="kpi-i"><${Icon} n=${icon} size=${17} /></span>`, side)}${children}</div>`;
/** Angka, lencana, dan kalimat pembandingnya, disusun menurut kpiFit. said: {all, brief, title}; brief dipakai kalau all tidak muat. */
const KpiText = ({ fit, full, pill, said, w }) => {
  const text = html`<span class="big-n" title=${full} style=${{ fontSize: `${fit.size}px` }}>${fit.text}</span>`;
  const room = fit.row === "join" ? w - 84 : (w || 1e4) * (fit.lines > 1 ? 1.8 : 1);
  const than = said && html`<span class="than" title=${said.title}>${textWidth(said.all, "450 13px 'Hanken Grotesk'") * fit.z <= room ? said.all : said.brief}</span>`;
  return fit.row === "join" ? html`<div class="kpi-n">${text}</div><div class="kpi-j">${pill}${than}</div>` : html`<div class=${cls("kpi-n", fit.row)}>${text}${pill}</div>${than}`;
};
export const glyph = (type, c, icon) => icon || { money: "money", percent: "percent", score: "star" }[c?.semantic] || type;

const terse = (v, col, f) => (show(v, col, f).length > 12 ? brief(v, col, f) : show(v, col, f));
/** Lencana dan kalimat pembanding untuk kartu satu angka. past: {old, name}. chip: tulisan di lencananya. */
function versusText({ now, old, name }, col, f, good) {
  const some = old !== null && old !== undefined, n = now === null || now === undefined ? null : Number(now), diff = some && n !== null ? n - Number(old) : null, pc = diff === null ? null : shift(n, Number(old));
  const chip = diff === null ? null : pc !== null ? grew(pc) : diff ? show(Math.abs(diff), col, f) : "Same";
  return {
    chip, pill: diff !== null && html`<${Pill} diff=${diff} good=${verdict(diff, good)}>${chip}<//>`,
    said: some ? { all: `was ${terse(old, col, f)}, ${name}`, brief: `was ${terse(old, col, f)}`, title: `${show(old, col, f)}, ${name}` } : { all: `no data for ${name}`, brief: "nothing to compare" },
  };
}

export function BigNumber({ value, col, f = {}, label, mini, head, past, opts = {} }) {
  const [box, { w, h }] = useSize();
  const full = value === null || value === undefined ? "\u2013" : show(value, col, f), short = () => (isNum(col?.ty) ? brief(value, col, f) : full);
  const { pill, said, chip } = past ? versusText({ now: value, ...past }, col, f, opts.good) : {};
  if (head) {
    const fit = kpiFit({ w, h, full, short, chip, low: (z) => (said ? 3 + 19.5 * z : 0) });
    return html`<${Kpi} box=${box} h=${h} fit=${fit} head=${head} icon=${glyph("number", col, opts.icon)}><${KpiText} fit=${fit} w=${w} full=${full} pill=${pill} said=${said} /><//>`;
  }
  const part = past ? 0.34 : label ? 0.42 : 0.6, big = fitted(full, short, mini ? Math.max(22, Math.min(44, h * part || 40)) : roomy(h, part), w);
  const text = html`<span class="big-n" title=${full} style=${{ fontSize: `${big.size}px` }}>${big.text}</span>`;
  return html`<div class=${cls("big", past && "vs")} ref=${box} style=${{ "--z": zoom(big.size).toFixed(2) }}>${past ? html`<div class="kpi-n">${text}${pill}</div>` : text}${label && html`<span class="big-l">${label}</span>`}${said && html`<span class="than" title=${said.title}>${said.all}</span>`}</div>`;
}

/** Garis yang mengisi tempatnya, untuk kartu tren yang cukup besar. Tanggal awal dan akhir ditulis kalau cukup tinggi. */
function Spark({ pts, hue, when, tail, name, say }) {
  const [box, { w, h }] = useSize();
  const [act, setAct] = useState(null);
  const axis = h >= 90, H = h - (axis ? 22 : 0), vs = pts.map((p) => p.v).filter((v) => v !== null), lo = Math.min(...vs), hi = Math.max(...vs), n = pts.length;
  const at = pts.map((p, i) => (p.v === null ? null : [5 + (i / (n - 1)) * (w - 10), 6 + (1 - (p.v - lo) / (hi - lo || 1)) * (H - 12), i])), dots = at.filter(Boolean), end = dots[dots.length - 1];
  const line = (a) => a.map((q, i) => `${i ? "L" : "M"}${q[0].toFixed(1)} ${q[1].toFixed(1)}`).join("");
  const near = (e) => { const x = e.clientX - e.currentTarget.getBoundingClientRect().left; const q = dots.reduce((b, d) => (Math.abs(d[0] - x) < Math.abs(b[0] - x) ? d : b)); setAct({ i: q[2], x: e.clientX, y: e.clientY }); };
  return html`<div class="sparks" ref=${box}>
    ${w > 40 && h > 20 && html`<svg width=${w} height=${h} class="spark" role="img" aria-label=${`From ${when(pts[0].k)} to ${when(pts[n - 1].k)}`} onPointerMove=${near} onPointerLeave=${() => setAct(null)}>
      <rect width=${w} height=${h} fill="transparent" />
      ${act && html`<line class="cross" x1=${at[act.i][0]} x2=${at[act.i][0]} y1="0" y2=${H} />`}
      <path d=${line(tail ? dots.slice(0, -1) : dots)} stroke=${hue} />${tail && html`<path d=${line(dots.slice(-2))} stroke=${hue} class="tail" />`}
      <circle cx=${end[0]} cy=${end[1]} r="4" fill=${hue} />
      ${act && act.i !== end[2] && html`<circle cx=${at[act.i][0]} cy=${at[act.i][1]} r="4.5" fill=${hue} />`}
      ${axis && html`<text x="0" y=${h - 3}>${when(pts[0].k)}</text><text x=${w} y=${h - 3} text-anchor="end">${when(pts[n - 1].k)}</text>`}
    </svg>`}
    ${act && html`<${Tip} at=${act} title=${when(pts[act.i].k)} rows=${[{ color: hue, name, value: say(pts[act.i].v) }]} />`}
  </div>`;
}

/** Nilai terakhir dibanding sebelumnya. Garisnya kecil di pojok, atau mengisi kartu kalau tempatnya ada. */
export function Trend({ res, pick, opts, mini, head }) {
  const { cols, rows } = res, xc = cols[pick.x], yc = cols[pick.ys[0]], f = opts.formats?.[yc.name] || {};
  const [box, { w, h }] = useSize();
  const past = res.versus ? earlier(cols, pick.ys[0]) : -1, read = (v) => (v === null || v === undefined ? null : Number(v));
  const pts = rows.filter((r) => r[pick.x] !== null).map((r) => ({ k: r[pick.x], v: read(r[pick.ys[0]]), old: past < 0 ? null : read(r[past]) })).sort((a, b) => byValue(a.k, b.k));
  const now = pts[pts.length - 1], old = past < 0 ? pts[pts.length - 2] : now && now.old !== null ? { v: now.old } : undefined;
  if (!now) return html`<${BigNumber} value=${null} col=${yc} head=${head} opts=${opts} />`;
  const diff = old && old.v !== null && now.v !== null ? now.v - old.v : null;
  const pc = diff !== null && old.v ? diff / Math.abs(old.v) : null;
  const partial = running(now.k, xc.bucket), good = partial && past < 0 ? "flat" : verdict(diff, opts.good), hue = color(opts.slots?.get("m:" + yc.name) ?? 0);
  const u = xc.bucket, when = (k) => (u ? (u.includes("_of_") ? part(k, u) : date(k, u)) : show(k, xc));
  const full = show(now.v, yc, f), short = () => brief(now.v, yc, f);
  const sv = pts.map((p) => p.v).filter((v) => v !== null), lo = Math.min(...sv), hi = Math.max(...sv), drawn = sv.length > 2;
  /** Garis kecil selebar W setinggi H. Titik akhirnya ditandai karena itulah angka yang sedang dibaca. */
  const spark = (W, H, r) => {
    const at = (p, i) => [r + 1 + (i / (pts.length - 1)) * (W - r * 2 - 2), r + 1 + (1 - (p.v - lo) / (hi - lo || 1)) * (H - r * 2 - 2)];
    const dots = pts.map((p, i) => (p.v === null ? null : at(p, i))).filter(Boolean), end = dots[dots.length - 1];
    return html`<path d=${dots.map((q, i) => `${i ? "L" : "M"}${q[0].toFixed(1)} ${q[1].toFixed(1)}`).join("")} stroke=${hue} /><circle cx=${end[0]} cy=${end[1]} r=${r} fill=${hue} />`;
  };
  const chip = old ? (pc !== null ? grew(pc) : diff ? show(Math.abs(diff), yc, f) : "Same") : null;
  const pill = old && html`<${Pill} diff=${diff} good=${good}>${chip}<//>`;
  const first = when(now.k) + (partial ? ", so far" : ""), was = old && old.v !== null ? `, was ${terse(old.v, yc, f)}` : "";
  const said = { all: first + (was && `${was} ${past >= 0 && partial ? "at this point " : ""}${{ month: "in", quarter: "in", year: "in", day: "on" }[u] || "for"} ${past < 0 ? when(old.k) : timely(xc) ? twin(now.k, u, res.versus) : pastName(res.versus)}`), brief: first + was };
  const wide = html`<${Spark} pts=${pts} hue=${hue} when=${when} tail=${partial && now.v !== null} name=${yc.label} say=${(v) => show(v, yc, f)} />`;
  if (head) {
    const tall = drawn && h >= 190, beside = drawn && !tall && w >= 480 && h >= 110;
    const fit = kpiFit({ w: beside ? w * 0.5 : w, h, full, short, chip, low: (z) => 3 + 19.5 * z + (tall ? 82 : 0), ...(tall && { part: 0.17, max: 104 }) }), text = html`<${KpiText} fit=${fit} w=${beside ? w * 0.5 : w} full=${full} pill=${pill} said=${said} />`;
    return html`<${Kpi} box=${box} h=${h} fit=${fit} head=${head} icon=${glyph("trend", yc, opts.icon)} side=${drawn && !tall && !beside && html`<svg width="93" height="32" viewBox="0 0 93 32" preserveAspectRatio="xMaxYMid slice" role="img" aria-label=${`From ${when(pts[0].k)} to ${when(now.k)}`} class="spark side">${spark(93, 32, 3.5)}</svg>`}>
      ${tall ? html`<div class="kpi-up">${text}</div>${wide}` : beside ? html`<div class="kpi-2"><div>${text}</div>${wide}</div>` : text}<//>`;
  }
  const big = fitted(full, short, mini ? Math.max(20, Math.min(34, h * 0.34 || 30)) : roomy(h, 0.34), w);
  return html`<div class="trend" ref=${box} style=${{ "--z": zoom(big.size).toFixed(2) }}><div class="kpi-n"><span class="big-n" style=${{ fontSize: `${big.size}px` }} title=${full}>${big.text}</span>${pill}</div><span class="than">${said.all}</span>
    ${drawn && h > 130 && html`<div class="trend-g" style=${{ height: `${Math.min(320, h * 0.38)}px` }}>${wide}</div>`}
  </div>`;
}

/** Satu nilai terhadap batas atasnya. */
export function Meter({ value, col, f = {}, opts, mini, head, past }) {
  const lo = Number(opts.min ?? 0), hi = Number(opts.max ?? 100), v = value === null || value === undefined ? null : Number(value);
  const p = v === null ? 0 : Math.max(0, Math.min(1, (v - lo) / (hi - lo || 1)));
  const [box, { w, h }] = useSize();
  const full = v === null ? "\u2013" : show(value, col, f), short = () => brief(value, col, f), hue = color(opts.slots?.get("m:" + col?.name) ?? 0);
  const { pill, said, chip } = past ? versusText({ now: value, ...past }, col, f, opts.good) : {};
  const thick = (s) => Math.round(Math.max(9, Math.min(30, 9 + (s - 28) * 0.24)));
  const bar = (tall) => html`<div class="meter-t" role="meter" aria-valuemin=${lo} aria-valuemax=${hi} aria-valuenow=${v ?? undefined} aria-label=${col?.label} style=${{ background: tint(hue), height: `${tall}px` }}><i style=${{ width: `${p * 100}%`, background: hue }}></i></div>`;
  const ends = html`<div class="meter-l"><span>${show(lo, col, f)}</span><span>${opts.label || ""}</span><span>${show(hi, col, f)}</span></div>`;
  if (head) {
    // Kartu yang pendek melepas kalimat pembanding dulu, lalu angka batasnya. Batangnya selalu ada.
    const base = lid(h) + 31.4 + 23, limits = !h || base + 18 <= h, told = !!said && (!h || base + 18 + 22.5 <= h);
    const fit = kpiFit({ w, h, full, short, chip, low: (z, s) => 14 + thick(s) + (limits ? 18 * z : 0) + (told ? 3 + 19.5 * z : 0) });
    return html`<${Kpi} box=${box} h=${h} fit=${fit} head=${head} icon=${glyph("gauge", col, opts.icon)}><${KpiText} fit=${fit} full=${full} w=${w} pill=${pill} said=${told && said} />${bar(thick(fit.size))}${limits && ends}<//>`;
  }
  const big = fitted(full, short, mini ? Math.max(20, Math.min(34, h * 0.36 || 30)) : roomy(h, 0.36), w), text = html`<span class="big-n" style=${{ fontSize: `${big.size}px` }} title=${full}>${big.text}</span>`;
  return html`<div class="meter" ref=${box} style=${{ "--z": zoom(big.size).toFixed(2) }}>${pill ? html`<div class="kpi-n">${text}${pill}</div><span class="than" title=${said.title}>${said.all}</span>` : text}${bar(mini ? 9 : thick(big.size) * 0.8)}${ends}</div>`;
}
