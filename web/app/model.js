// Logika pertanyaan di sisi antarmuka: daftar kolom, kalimat filter, dan penelusuran.
import { clone, same } from "./kit.js";
import { isNum, isTime, num, date, part, stamp, DAYS, MONTHS } from "./format.js";

export const typeIcon = (c) => {
  if (c.semantic === "pk" || c.semantic === "fk") return "key";
  if (isTime(c.ty)) return "calendar";
  if (isNum(c.ty)) return c.semantic === "latitude" || c.semantic === "longitude" ? "pin" : "number";
  return { bool: "bool", json: "json", binary: "binary", time: "clock" }[c.ty] || "text";
};
export const TYPE_NAME = { int: "Whole number", float: "Decimal", text: "Text", bool: "Yes/no", date: "Date", datetime: "Date & time", time: "Time", json: "JSON", binary: "Binary", other: "Other", unknown: "Unknown" };
export const SEMANTIC = [
  ["", "No special meaning"], ["pk", "Primary key"], ["fk", "Foreign key"], ["name", "Name"], ["category", "Category"], ["money", "Money"], ["quantity", "Quantity"], ["score", "Score/rating"],
  ["created_at", "Created time"], ["updated_at", "Updated time"], ["email", "Email"], ["url", "Link"], ["image", "Image address"], ["phone", "Phone number"], ["city", "City"], ["state", "Province"],
  ["country", "Country"], ["latitude", "Latitude"], ["longitude", "Longitude"], ["long_text", "Long text"],
];

export const BUCKETS = [["minute", "Minute"], ["hour", "Hour"], ["day", "Day"], ["week", "Week"], ["month", "Month"], ["quarter", "Quarter"], ["year", "Year"]];
export const EXTRACTS = [["hour_of_day", "Hour of day"], ["day_of_week", "Day of week"], ["day_of_month", "Day of month"], ["month_of_year", "Month of year"], ["quarter_of_year", "Quarter of year"]];
export const BUCKET_NAME = Object.fromEntries([...BUCKETS, ...EXTRACTS, ["minute_of_hour", "Minute of hour"]].map(([k, v]) => [k, v.toLowerCase()]));
export const FN = { count: "Number of rows", sum: "Sum", avg: "Average", median: "Median", min: "Minimum", max: "Maximum", distinct: "Distinct values", stddev: "Standard deviation", cum_sum: "Running total", cum_count: "Running row count", expr: "Formula" };

const effective = (f) => ({ ty: f.coerce ? "datetime" : f.ty, semantic: f.semantic, field: f });

/** Semua kolom yang bisa dipakai sebuah kueri, dikelompokkan per tabel. */
export function columnsOf(q, S, types = {}) {
  const out = [];
  const add = (source, join, title) => {
    const x = {};
    if (join) x.join = join;
    if (source.table) {
      const t = S.byId.get(source.table);
      if (!t) return;
      const shown = t.fields.filter((f) => !f.hidden);
      out.push({ title: title || t.label, items: shown.map((f) => ({ ref: { field: f.id, ...x }, label: f.label, ...effective(f) })) });
      for (const f of shown) {
        const to = f.fk_field && S.fields.get(f.fk_field);
        if (!to || (to.t.id === t.id && to.f.id === f.id)) continue;
        // Kalau tabelnya sudah digabungkan lewat kolom yang sama, jalan pintasnya tidak ditawarkan dua kali.
        const dup = (q.joins || []).some((j) => j.source.table === to.t.id && ["left", "full"].includes(j.kind) && j.on.length === 1 && j.on[0].left?.field === f.id && (j.on[0].left.join || undefined) === join && j.on[0].right?.field === to.f.id);
        out.push({ title: (join ? join + " → " : "") + to.t.label, sub: "through " + f.label, linked: true, dup, items: to.t.fields.filter((k) => !k.hidden).map((k) => ({ ref: { field: k.id, via: f.id, ...x }, label: k.label, ...effective(k) })) });
      }
    } else {
      const c = S.cards.get(source.card);
      if (c) out.push({ title: title || c.name, items: c.cols.map((k) => ({ ref: { src: k.name, ...x }, label: k.label, ty: k.ty, semantic: ["pk", "fk"].includes(k.semantic) ? null : k.semantic, bucket: k.bucket })) });
    }
  };
  add(q.source);
  if (q.custom?.length) out.splice(1, 0, { title: "Formula column", items: q.custom.map((c) => ({ ref: { custom: c.name }, label: c.name, ty: types[c.name] || "unknown", semantic: null })) });
  for (const j of q.joins || []) add(j.source, j.alias, j.alias);
  return out;
}

/**
 * Tabel tempat beberapa kolom bertemu lewat relasi, misalnya pesanan untuk nama cabang dan kota pelanggan.
 * Tabel milik kolom pertama didahulukan karena isinya paling lengkap, lalu yang jalannya paling pendek.
 * like: {tables, vias} yang dipakai kartu, penentu kalau ada beberapa yang sama pendeknya.
 */
export function meet(S, ids, like) {
  const want = ids.map((id) => S.fields.get(id)?.t.id);
  if (want.includes(undefined)) return null;
  // Kolom relasi tiap tabel dicatat sekali, supaya database dengan ribuan tabel tetap cepat.
  const links = (S.links ||= new Map(S.tables.map((t) => [t.id, t.fields.filter((f) => S.fields.has(f.fk_field))])));
  // Jalan terpendek dari satu tabel ke tabel lain, berupa deretan kolom relasinya.
  const reach = (t) => {
    const ways = new Map([[t.id, []]]);
    for (const [id, way] of ways) {
      if (way.length === 3) continue;
      const out = links.get(id);
      for (const f of [...out.filter((x) => like.vias.has(x.id)), ...out.filter((x) => !like.vias.has(x.id))]) {
        const to = S.fields.get(f.fk_field).t.id;
        if (!ways.has(to)) ways.set(to, [...way, f.id]);
      }
    }
    return want.every((id) => ways.has(id)) ? ways : null;
  };
  const own = S.byId.get(want[0]);
  let best = { table: own, ways: reach(own), cost: 0 };
  if (!best.ways) for (const table of S.tables) {
    const ways = reach(table), cost = ways && want.reduce((n, id) => n + ways.get(id).length, 0) - (like.tables.has(table.id) ? 0.5 : 0);
    if (ways && (!best.ways || cost < best.cost)) best = { table, ways, cost };
  }
  if (!best.ways) return null;
  const joins = [];
  // Relasi terakhir digabung sendiri oleh mesin lewat `via`. Yang sebelumnya harus digabung di sini.
  const join = (way) => {
    if (!way.length) return {};
    const alias = `j${way.join("_")}`, left = join(way.slice(0, -1)), field = way[way.length - 1], to = S.fields.get(S.fields.get(field).f.fk_field);
    if (!joins.some((j) => j.alias === alias)) joins.push({ alias, source: { table: to.t.id }, kind: "left", on: [{ left: { field, ...left }, right: { field: to.f.id } }], show: false });
    return { join: alias };
  };
  const cols = ids.map((field, i) => { const way = best.ways.get(want[i]); return way.length ? { field, via: way[way.length - 1], ...join(way.slice(0, -1)) } : { field }; });
  return { table: best.table.id, joins, cols };
}

export const findCol = (groups, ref) => {
  for (const g of groups) for (const i of g.items) if (same(sorted(i.ref), sorted(ref))) return { ...i, group: g };
  return null;
};
const sorted = (r) => (r ? [r.field ?? null, r.via ?? null, r.join ?? null, r.custom?.toLowerCase() ?? null, r.src ?? null] : null);
export const sameRef = (a, b) => same(sorted(a), sorted(b));

export function refLabel(ref, groups) {
  const c = findCol(groups, ref);
  if (!c) return ref?.custom || ref?.src || "Missing column";
  return ref.via || ref.join ? `${c.group.title} → ${c.label}` : c.label;
}

// Pembanding dengan masa sebelumnya

const RANGED = ["rel", "on", "after", "between", "bucket", "="];
/**
 * Satuan terhalus dari kelompok waktu, misalnya "month". Kosong kalau tidak ada.
 * Sama seperti server, hanya kolom waktu pertama yang dihitung. Tanggal tanpa satuan berarti per hari.
 */
const stepOf = (q, groups) => {
  const clocks = (q.groups || []).filter((g) => { const ty = findCol(groups, g.col)?.ty; return g.bucket ? isTime(ty) && !g.bucket.includes("_of_") : ty === "date"; });
  const u = clocks.filter((g) => sameRef(g.col, clocks[0].col)).map((g) => g.bucket || "day");
  return BUCKETS.map(([k]) => k).find((k) => u.includes(k));
};
/** Ada filter tanggal yang punya awal, jadi masa sebelumnya bisa dihitung. Setahun sebelumnya cukup dengan akhir saja (ops). */
const dated = (q, groups, ops = RANGED) => (q.filters || []).some((f) => f.col && ops.includes(f.op) && isTime(findCol(groups, f.col)?.ty));
const yearly = (q, groups) => !!stepOf(q, groups) || dated(q, groups, [...RANGED, "before"]);

/** Pilihan pembanding: [kunci, nama, alasan kalau belum bisa dipakai]. */
export function compares(q, groups) {
  const u = stepOf(q, groups), wait = "Add a date filter, here or on a dashboard, to see the comparison.";
  return [...(u ? [["step", `Previous ${u}`]] : []), ["period", "Previous period", dated(q, groups) ? null : wait], ["year", "Same time last year", yearly(q, groups) ? null : wait]];
}
/** Yang paling mungkin dimaksud saat Compare baru ditekan. */
export const firstCompare = (q, groups) => (dated(q, groups) ? "period" : stepOf(q, groups) ? "step" : yearly(q, groups) ? "year" : "period");

/** Judul sebuah urutan yang memakai hasil hitungan. */
export const sortedLabel = (s, q, groups) => aggLabel(q.aggs[s.agg], groups) + ({ before: " (earlier)", change: " change" }[s.part] || "");

export const sourceName = (s, S) => (s?.table ? S.byId.get(s.table)?.label : S.cards.get(s?.card)?.name) || "Missing source";

export function aggLabel(a, groups) {
  if (a.name) return a.name;
  if (a.fn === "expr") return "Custom calculation";
  if (!a.col) return FN[a.fn] || a.fn;
  const c = refLabel(a.col, groups);
  return { sum: `Sum of ${c}`, avg: `Average ${c}`, median: `Median ${c}`, min: `Min ${c}`, max: `Max ${c}`, distinct: `Distinct ${c}`, count: `Filled ${c}`, stddev: `Standard deviation of ${c}`, cum_sum: `Running total of ${c}` }[a.fn] || `${FN[a.fn]} ${c}`;
}
export const groupLabel = (g, groups) => refLabel(g.col, groups) + (g.bucket ? `: ${BUCKET_NAME[g.bucket] || g.bucket}` : g.bin ? (g.bin.width ? `: ranges of ${num(g.bin.width)}` : ": automatic ranges") : "");

// Kalimat filter

export function relText({ dir, n = 1, unit, current }) {
  const now = unit === "day" ? "today" : `this ${unit}`;
  if (dir === "this") return now;
  if (n === 1 && !current) {
    if (unit === "day") return dir === "past" ? "yesterday" : "tomorrow";
    return `${dir === "past" ? "last" : "next"} ${unit}`;
  }
  return `${dir === "past" ? "last" : "next"} ${n === 1 ? unit : `${n} ${unit}s`}` + (current ? ` + ${now}` : "");
}
const val = (v, c) => {
  if (v === null) return "empty";
  if (typeof v === "boolean") return v ? "Yes" : "No";
  if (isNum(c?.ty)) return num(typeof v === "string" ? v : Number(v), { max: 6 });
  return String(v);
};
const many = (a, c) => (a.length <= 2 ? a.map((v) => val(v, c)).join(" or ") : `${val(a[0], c)} and ${a.length - 1} more`);

/** Syarat tanpa nama kolom, misalnya "last 3 months" atau "greater than 50,000". */
export function condText(op, args = [], c) {
  switch (op) {
    case "is_null": case "is_empty": return "empty";
    case "not_null": case "not_empty": return "not empty";
    case "rel": return relText(args[0] || {});
    case "on": return date(args[0]);
    case "before": return `before ${date(args[0])}`;
    case "after": return `after ${date(args[0])}`;
    case "bucket": return date(args[1], args[0]);
    case "part": return (args[1] || []).map((v) => part(v, args[0])).join(", ");
    case "bin": return `${num(args[0])}\u2013${num(args[0] + args[1])}`;
    case "between":
      if (isTime(c?.ty) || typeof args[0] === "string" && /^\d{4}-/.test(args[0])) return `${date(args[0])} \u2013 ${date(args[1])}`;
      return args[0] === null || args[0] === undefined ? `at most ${val(args[1], c)}` : args[1] === null || args[1] === undefined ? `at least ${val(args[0], c)}` : `${val(args[0], c)} to ${val(args[1], c)}`;
    case "=": return many(args, c);
    case "!=": return "not " + many(args, c);
    case ">": return "greater than " + val(args[0], c);
    case ">=": return "at least " + val(args[0], c);
    case "<": return "less than " + val(args[0], c);
    case "<=": return "at most " + val(args[0], c);
    case "contains": return `contains "${args.join('" or "')}"`;
    case "not_contains": return `doesn't contain "${args.join('" or "')}"`;
    case "starts": return `starts with "${args.join('" or "')}"`;
    case "ends": return `ends with "${args.join('" or "')}"`;
    default: return op;
  }
}
export function filterText(f, groups) {
  if (f.expr) return f.expr;
  const c = findCol(groups, f.col);
  return `${refLabel(f.col, groups)}: ${condText(f.op, f.args, c)}`;
}

// Kueri awal dan judul otomatis

export const newQuery = (db, source) => ({ db, source });
export const grouped = (q) => !!(q.aggs?.length || q.groups?.length);

/** Satuan waktu yang pas dengan panjang datanya. */
export function goodBucket(field) {
  const st = field?.stats;
  const days = st ? (stamp(st.max) - stamp(st.min)) / 864e5 : NaN;
  if (!Number.isFinite(days)) return "month";
  return days <= 1.5 ? "hour" : days <= 45 ? "day" : days <= 200 ? "week" : days <= 2200 ? "month" : days <= 7000 ? "quarter" : "year";
}

/** "A", "A and B", "A, B, and C". */
const both = (l) => (l.length > 2 ? `${l.slice(0, -1).join(", ")}, and ${l.at(-1)}` : l.join(" and "));

export function autoTitle(ask, S, types) {
  if (ask.native) return "New SQL query";
  const q = ask.query, G = columnsOf(q, S, types), base = sourceName(q.source, S);
  if (!grouped(q)) return q.filters?.length ? `${base} (filtered)` : base;
  const a = both((q.aggs || []).map((x) => aggLabel(x, G))) || "List";
  const what = q.aggs?.length === 1 && q.aggs[0].fn === "count" && !q.aggs[0].name ? `Number of ${base}` : a;
  const by = (q.groups || []).map((g) => refLabel(g.col, G) + (g.bucket ? ` (${BUCKET_NAME[g.bucket]})` : ""));
  return what + (by.length ? " by " + both(by) : "");
}

/** Buang isian kosong supaya dua pertanyaan yang sama artinya terbaca sama. */
export function tidy(ask) {
  const a = clone(ask);
  const q = a.query;
  if (!q) return a;
  for (const k of ["joins", "custom", "filters", "aggs", "groups", "having", "sort"]) if (!q[k]?.length) delete q[k];
  if (!q.limit) delete q.limit;
  if (!q.columns) delete q.columns;
  if (!q.compare || !q.aggs) delete q.compare;
  return a;
}

/** Hapus rujukan yang sudah tidak berlaku setelah sebuah langkah diubah. */
export function repair(q, S) {
  const n = clone(q);
  const known = columnsOf(n, S);
  const ok = (r) => !!findCol(known, r);
  n.joins = (n.joins || []).filter((j) => (j.source.table ? S.byId.has(j.source.table) : true));
  n.filters = (n.filters || []).filter((f) => f.expr || ok(f.col));
  n.aggs = (n.aggs || []).filter((a) => !a.col || ok(a.col));
  n.groups = (n.groups || []).filter((g) => ok(g.col));
  if (n.columns) n.columns = n.columns.filter(ok);
  const agg = grouped(n);
  n.having = (n.having || []).filter((h) => h.agg < n.aggs.length);
  if (!n.aggs.length) delete n.compare;
  // Tanpa kelompok waktu tidak ada "bulan sebelumnya".
  if (n.compare === "step" && !stepOf(n, known)) n.compare = "period";
  n.sort = (n.sort || []).filter((s) => (s.agg !== undefined ? agg && s.agg < n.aggs.length && (!s.part || !!n.compare) : s.group !== undefined ? agg && s.group < n.groups.length : !agg && ok(s.col)));
  if (agg) delete n.columns;
  return n;
}

// Menelusuri: dari titik grafik ke data di baliknya

/** Filter yang menunjuk tepat ke satu nilai kelompok. */
export function pin(col, value) {
  const r = col.r;
  if (value === null) return { col: r, op: "is_null", args: [] };
  if (col.bucket?.includes("_of_")) return { col: r, op: "part", args: [col.bucket, [value]] };
  if (col.bucket) return { col: r, op: "bucket", args: [col.bucket, value] };
  if (col.bin_width) return { col: r, op: "bin", args: [Number(value), col.bin_width] };
  if (isTime(col.ty)) return { col: r, op: "between", args: [String(value).replace(" ", "T").slice(0, 16), String(value).replace(" ", "T").slice(0, 16)] };
  return { col: r, op: "=", args: [value] };
}

const FINER = { year: "quarter", quarter: "month", month: "week", week: "day", day: "hour", hour: "minute" };

/** Pilihan penelusuran untuk satu titik. dims: [{col, value}]. */
export function drills(ask, dims, S, types) {
  const q = ask.query;
  if (!q) return [];
  const pins = dims.filter((d) => d.col?.r).map((d) => pin(d.col, d.value));
  const base = () => ({ ...clone(q), filters: [...(q.filters || []), ...pins] });
  const out = [];
  const rows = base();
  for (const k of ["aggs", "groups", "having", "sort", "limit", "columns", "compare"]) delete rows[k];
  out.push({ key: "rows", label: "View the rows", icon: "rows", ask: { query: rows }, viz: { type: "table" } });
  const t = dims.find((d) => d.col?.bucket && FINER[d.col.bucket] && d.value !== null);
  if (t && !(t.col.ty === "date" && FINER[t.col.bucket] === "hour" && fieldTy(t.col.r, q, S) === "date")) {
    const z = base();
    const finer = FINER[t.col.bucket];
    z.groups = (z.groups || []).map((g) => (sameRef(g.col, t.col.r) && g.bucket === t.col.bucket ? { ...g, bucket: finer } : g));
    out.push({ key: "zoom", label: `Break down by ${BUCKET_NAME[finer]}`, icon: "zoom", ask: { query: z } });
  }
  if (q.aggs?.length) out.push({ key: "split", label: "Split by\u2026", icon: "split", split: base, groups: columnsOf(q, S, types) });
  return out;
}
const fieldTy = (r, q, S) => {
  const x = r?.field && S.fields.get(r.field);
  return x ? (x.f.coerce ? "datetime" : x.f.ty) : null;
};

/** Kelompok bawaan untuk sebuah kolom yang baru dipilih. */
export function groupFor(item) {
  const g = { col: item.ref };
  if (isTime(item.ty)) g.bucket = goodBucket(item.field);
  else if (isNum(item.ty) && !["pk", "fk", "category", "score"].includes(item.semantic) && (item.field?.stats?.distinct ?? 99) > 20) g.bin = { count: 8 };
  return g;
}

/** Hitungan yang boleh dijumlahkan lagi antar kelompok. */
export const additive = (ask, metric) => {
  const a = ask?.query?.aggs?.[metric];
  return !!a && ["count", "sum"].includes(a.fn);
};

/** Alamat halaman pertanyaan sementara. Isinya ikut di alamat supaya tombol kembali berfungsi. */
export const pack = (o) => btoa(String.fromCharCode(...new TextEncoder().encode(JSON.stringify(o)))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
export const unpack = (s) => JSON.parse(new TextDecoder().decode(Uint8Array.from(atob(s.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0))));
export const askUrl = (ask, viz, extra) => "/ask/new#" + pack({ ask: tidy(ask), viz: viz || {}, ...extra });

export { DAYS, MONTHS };
