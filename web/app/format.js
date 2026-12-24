// Angka, uang, dan tanggal dalam gaya yang dipilih di Pengaturan.
export const prefs = { number_style: "en", currency: "Rp", week_start: "monday", timezone: "UTC", now: "" };

const NB = "\u00a0";
/** Angka dengan kata bendanya: 1 row, 3 rows. */
export const count = (n, word, many = word + "s") => `${num(n)} ${Number(n) === 1 ? word : many}`;
/** Baca angka yang diketik orang, mengikuti gaya penulisan di Pengaturan. */
export const readNum = (s) => {
  const t = String(s ?? "").trim().replace(/\s/g, "");
  if (t === "") return null;
  // Gaya Indonesia: "50.000" itu lima puluh ribu, tapi "12.5" dan "0.125" pasti maksudnya desimal.
  const n = Number(prefs.number_style === "id" ? (t.includes(",") || /^-?[1-9]\d{0,2}(\.\d{3})+$/.test(t) ? t.replace(/\./g, "").replace(",", ".") : t) : t.replace(/,/g, ""));
  return Number.isFinite(n) ? n : NaN;
};
const SEP = { id: [".", ","], en: [",", "."] };
export const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
export const DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
export const isNum = (ty) => ty === "int" || ty === "float";
export const isTime = (ty) => ty === "date" || ty === "datetime";

/** Angka lengkap. Angka yang terlalu panjang untuk JavaScript datang sebagai teks dan tetap utuh. */
export function num(v, { min = 0, max = 2 } = {}) {
  if (v === null || v === undefined || v === "") return "";
  const [g, d] = SEP[prefs.number_style] || SEP.en;
  let neg = false, int, frac = "";
  if (typeof v === "string") {
    const m = /^(-?)(\d+)(?:\.(\d+))?$/.exec(v);
    if (!m) return v;
    [neg, int, frac] = [m[1] === "-", m[2], (m[3] || "").slice(0, max)];
  } else {
    if (!Number.isFinite(v)) return String(v);
    const a = Math.abs(v);
    // Angka kecil diberi desimal tambahan supaya tidak terbaca nol.
    const dec = a > 0 && a < 1 && max > 0 ? Math.min(8, Math.max(max, 1 - Math.floor(Math.log10(a)))) : max;
    const s = a.toFixed(dec);
    if (s.includes("e")) return String(v);
    [int, frac = ""] = s.split(".");
    neg = v < 0 && Number(s) !== 0;
  }
  while (frac.length > min && frac.endsWith("0")) frac = frac.slice(0, -1);
  frac = frac.padEnd(min, "0");
  return (neg ? "\u2212" : "") + int.replace(/\B(?=(\d{3})+(?!\d))/g, g) + (frac ? d + frac : "");
}

const UNITS = [[1e12, "T"], [1e9, "B"], [1e6, "M"], [1e3, "K"]];
const unitFor = (a) => UNITS.find(([n]) => a >= n) || [1, ""];

/** Angka ringkas: 12.4K, 3.1M, 2B, 1.5T. */
export function short(v, max = 1) {
  const n = Number(v);
  if (v === null || v === undefined || !Number.isFinite(n)) return num(v);
  const a = Math.abs(n);
  if (a < 1000) return num(n, { max: 2 });
  let [u, s] = unitFor(a);
  if (Number((a / u).toFixed(max)) >= 1000 && u < 1e12) [u, s] = unitFor(u * 1000);
  return num(n / u, { max }) + s;
}

/** Satu gaya untuk seluruh label sumbu, dipilih dari nilai terbesarnya. */
export function axisFormat(top, col, f = {}) {
  if (isPct(col, f)) return (v) => num(v * 100, { max: 1 }) + "%";
  const [u, s] = top >= 10000 ? unitFor(top) : [1, ""];
  const pre = isMoney(col, f) ? "" : f.prefix || "";
  return (v) => (v === 0 ? "0" : pre + num(v / u, { max: 2 }) + s + (f.suffix || ""));
}

/** Kolom perubahan berisi pecahan (0,1 artinya naik 10%), jadi tampil sebagai persen kecuali diatur lain. */
export const isPct = (col, f = {}) => f.style === "percent" || (!f.style && col?.role === "change");
export const isMoney = (col, f = {}) => f.style === "money" || (!f.style && col?.semantic === "money");
export const money = (text) => {
  const c = prefs.currency;
  if (!c) return text;
  const neg = text.startsWith("\u2212");
  return (neg ? "\u2212" : "") + c + (/[A-Za-z]$/.test(c) ? NB : "") + (neg ? text.slice(1) : text);
};

export function pieces(s) {
  const m = /^(\d{4,})-(\d\d)-(\d\d)(?:[ T](\d\d):(\d\d)(?::(\d\d))?)?/.exec(String(s));
  return m && { y: +m[1], m: +m[2], d: +m[3], h: +(m[4] || 0), i: +(m[5] || 0), s: +(m[6] || 0), clock: m[4] !== undefined };
}
export const stamp = (s) => {
  const p = pieces(s);
  return p ? Date.UTC(p.y, p.m - 1, p.d, p.h, p.i, p.s) : NaN;
};
const two = (n) => String(n).padStart(2, "0");
export const iso = (ms, clock) => {
  const d = new Date(ms);
  const day = `${d.getUTCFullYear()}-${two(d.getUTCMonth() + 1)}-${two(d.getUTCDate())}`;
  return clock ? `${day} ${two(d.getUTCHours())}:${two(d.getUTCMinutes())}:${two(d.getUTCSeconds())}` : day;
};

/** Tanggal yang enak dibaca, mengikuti satuan pengelompokannya. */
export function date(s, unit, brief) {
  const p = pieces(s);
  if (!p) return String(s);
  const mon = MONTHS[p.m - 1], day = `${p.d} ${mon}`, full = `${day} ${p.y}`, clock = `${two(p.h)}:${two(p.i)}`;
  switch (unit) {
    case "year": return String(p.y);
    case "quarter": return `Q${Math.ceil(p.m / 3)} ${p.y}`;
    case "month": return `${mon} ${p.y}`;
    case "week": {
      if (brief) return day;
      const e = pieces(iso(stamp(s) + 6 * 864e5));
      const end = `${e.d} ${MONTHS[e.m - 1]} ${e.y}`;
      return (e.y !== p.y ? full : e.m !== p.m ? day : p.d) + "\u2013" + end;
    }
    case "day": return brief ? day : full;
    case "hour": case "minute": return brief ? clock : `${full} ${clock}`;
    default: return p.clock ? `${full} ${clock}${p.s ? ":" + two(p.s) : ""}` : full;
  }
}

/**
 * Rentang waktu sependek mungkin: "Nov 2026", "Q3 2026", "1\u201324 Nov 2026", atau "23 Dec 2026, until 13:45".
 * to tidak termasuk. Jam di ujung rentang yang lebih dari sehari tidak ditulis. thisYear: tahun yang tidak perlu disebut.
 */
export function between(from, to, thisYear) {
  const a = pieces(from), end = stamp(to), b = pieces(iso(end - 1e3, true));
  if (!a || !b) return "";
  const z = pieces(iso(end, true)), midnight = (p) => !p.h && !p.i && !p.s, year = (y) => (y === thisYear ? "" : ` ${y}`);
  const mon = (p) => MONTHS[p.m - 1], day = (p) => `${p.d} ${mon(p)}`, clock = (p) => `${two(p.h)}:${two(p.i)}`, dash = "\u2013";
  if (midnight(a) && midnight(z) && a.d === 1 && z.d === 1) {
    const n = (z.y - a.y) * 12 + z.m - a.m;
    if (n === 1) return mon(a) + year(a.y);
    if (n === 12 && a.m === 1) return String(a.y);
    if (n === 3 && a.m % 3 === 1) return `Q${Math.ceil(a.m / 3)}${year(a.y)}`;
    return a.y === b.y ? `${mon(a)}${dash}${mon(b)}${year(a.y)}` : `${mon(a)} ${a.y}${dash}${mon(b)} ${b.y}`;
  }
  if (a.y === b.y && a.m === b.m && a.d === b.d) {
    if (midnight(a)) return day(a) + year(a.y) + (midnight(z) ? "" : `, until ${clock(z)}`);
    return `${day(a)}${year(a.y)} ${clock(a)}` + (end - stamp(from) === 36e5 || end - stamp(from) <= 6e4 ? "" : `${dash}${clock(z)}`);
  }
  if (a.y !== b.y) return `${day(a)} ${a.y}${dash}${day(b)} ${b.y}`;
  return (a.m === b.m ? String(a.d) : day(a)) + dash + day(b) + year(b.y);
}

export function part(v, bucket) {
  switch (bucket) {
    case "day_of_week": return DAYS[v - 1] || String(v);
    case "month_of_year": return MONTHS[v - 1] || String(v);
    case "quarter_of_year": return "Q" + v;
    case "hour_of_day": return two(v) + ":00";
    default: return String(v);
  }
}

/** Isi sel sebagai teks, sesuai jenis kolom dan format pilihan pengguna. */
export function show(v, c = {}, f = {}) {
  if (v === null || v === undefined) return "";
  if (c.bucket) return c.bucket.includes("_of_") ? part(v, c.bucket) : date(v, c.bucket);
  if (c.bin_width) return num(v) + "\u2013" + num(Number(v) + c.bin_width);
  if (typeof v === "boolean") return v ? "Yes" : "No";
  if (isNum(c.ty) || typeof v === "number") {
    if (f.style === "plain" || (!f.style && ["pk", "fk", "latitude", "longitude"].includes(c.semantic))) return String(v);
    const fixed = f.decimals === 0 || f.decimals > 0 ? { min: f.decimals, max: f.decimals } : null;
    let t;
    if (isPct(c, f)) t = num(Number(v) * 100, fixed || { max: 1 }) + "%";
    else if (f.style === "compact") t = short(v, fixed ? f.decimals : 1);
    else if (isMoney(c, f)) t = money(num(v, fixed || { max: Math.abs(Number(v)) >= 1000 ? 0 : 2 }));
    else t = num(v, fixed || { max: 2 });
    return (f.prefix || "") + t + (f.suffix || "");
  }
  if (isTime(c.ty)) return f.style === "raw" ? String(v) : date(v, f.unit);
  return (f.prefix || "") + String(v) + (f.suffix || "");
}

/** Versi pendek untuk label di atas batang dan kotak angka. Ribuan kecil tetap ditulis utuh. */
export function brief(v, c = {}, f = {}, max = 1) {
  if (v === null || v === undefined) return "";
  if (isPct(c, f)) return show(v, c, f);
  const a = Math.abs(Number(v)), t = a >= 1000 && a < 10000 ? num(v, { max: 0 }) : short(v, max);
  return isMoney(c, f) ? money(t) : (f.prefix || "") + t + (f.suffix || "");
}

/** Waktu UTC dari penyimpanan sebagai jam di komputer ini, misalnya "12 Dec 2026 14:20". */
export const when = (utc) => { const t = new Date(stamp(utc)); return date(iso(t - t.getTimezoneOffset() * 6e4, true), "minute"); };

const AGO = [[31536e3, "year"], [2592e3, "month"], [604800, "week"], [86400, "day"], [3600, "hour"], [60, "minute"]];
export function ago(utc) {
  const t = Date.parse(String(utc).replace(" ", "T") + (/Z|[+-]\d\d:?\d\d$/.test(utc) ? "" : "Z"));
  if (Number.isNaN(t)) return "";
  const s = (Date.now() - t) / 1000;
  const hit = AGO.find(([n]) => s >= n);
  return hit ? `${count(Math.floor(s / hit[0]), hit[1])} ago` : "just now";
}
