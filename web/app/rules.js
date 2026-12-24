// Aturan warna sel di tabel: syaratnya, pencocokannya, dan kalimatnya.
import { isNum, isTime, num, date, show } from "./format.js";

export const TONES = [["bad", "Red"], ["warn", "Yellow"], ["good", "Green"], ["note", "Blue"]];

const EMPTY = ["empty", "is empty"];
const OPS = {
  num: [["<", "is less than"], ["<=", "is at most"], [">", "is greater than"], [">=", "is at least"], ["between", "is between"], ["=", "is exactly"], EMPTY],
  time: [["before", "is before"], ["after", "is after"], ["between", "is between"], EMPTY],
  text: [["=", "is"], ["!=", "is not"], ["contains", "contains"], EMPTY],
  bool: [["yes", "is Yes"], ["no", "is No"], EMPTY],
};

/** Cara sebuah kolom dibandingkan. "Monday" dan sejenisnya dibaca sebagai tulisan yang tampil. */
export const kindOf = (c) => (c.bucket ? (c.bucket.includes("_of_") ? "text" : "time") : c.ty === "bool" ? "bool" : isTime(c.ty) ? "time" : isNum(c.ty) ? "num" : "text");
export const opsOf = (c) => OPS[kindOf(c)];
/** Banyaknya isian yang dibutuhkan sebuah syarat. */
export const needs = (op) => (op === "between" ? 2 : ["empty", "yes", "no"].includes(op) ? 0 : 1);

const given = (v, kind) => (kind === "num" ? typeof v === "number" && Number.isFinite(v) : typeof v === "string" && v.trim() !== "");
/** Aturan yang isiannya belum lengkap, atau tidak cocok lagi dengan jenis kolomnya, tidak mewarnai apa-apa. */
export const ready = (r, c) => TONES.some(([t]) => t === r.tone) && opsOf(c).some(([op]) => op === r.op) && [r.a, r.b].slice(0, needs(r.op)).every((v) => given(v, kindOf(c)));

const inside = (v, a, b) => (a <= b ? v >= a && v <= b : v >= b && v <= a);

/** Apakah isi sel memenuhi aturan. Aturannya harus sudah lolos ready. */
export function fits(r, v, c) {
  const none = v === null || v === undefined || v === "";
  if (r.op === "empty" || none) return r.op === "empty" && none;
  switch (kindOf(c)) {
    case "bool": return r.op === (v ? "yes" : "no");
    case "num": {
      const n = Number(v), { a, b } = r;
      if (Number.isNaN(n)) return false;
      switch (r.op) {
        case "<": return n < a;
        case "<=": return n <= a;
        case ">": return n > a;
        case ">=": return n >= a;
        case "between": return inside(n, a, b);
        // 0.1 + 0.2 tetap dianggap sama dengan 0.3, tapi dua nomor besar yang berurutan tidak.
        default: return Math.abs(n - a) <= Math.min(1e-12 * Math.max(Math.abs(n), Math.abs(a)), 1e-3);
      }
    }
    case "time": {
      // Dibandingkan per hari, sama seperti saringan: jam berapa pun di hari itu bukan "after" hari itu.
      const d = String(v).slice(0, 10);
      return r.op === "before" ? d < r.a : r.op === "after" ? d > r.a : inside(d, r.a, r.b);
    }
    default: {
      const t = show(v, c).trim().toLowerCase(), a = r.a.trim().toLowerCase();
      return r.op === "contains" ? t.includes(a) : (t === a) === (r.op === "=");
    }
  }
}

/** Kalimat sebuah aturan, misalnya "Stock is less than 10". */
export function ruleText(r, c, f = {}) {
  const kind = kindOf(c), word = opsOf(c).find(([op]) => op === r.op)?.[1];
  if (!word) return c.label;
  const say = (v) => (!given(v, kind) ? "\u2026" : kind === "num" ? (f.style === "percent" ? num(v * 100, { max: 6 }) + "%" : num(v, { max: 6 })) : kind === "time" ? date(v) : v.trim());
  return `${f.title || c.label} ${word}${[r.a, r.b].slice(0, needs(r.op)).map((v, i) => (i ? " and " : " ") + say(v)).join("")}`;
}
