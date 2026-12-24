// Semua percakapan dengan mesin Tilik di komputer ini.
import { store } from "./kit.js";
import { prefs } from "./format.js";

export class ApiError extends Error {
  constructor(message, detail, status) {
    super(message);
    this.detail = detail;
    this.status = status;
  }
}

/** true kalau mesin Tilik tidak menjawab, misalnya jendelanya sudah ditutup. */
export const offline = store(false);

async function send(method, path, body, signal) {
  const raw = body instanceof FormData || body instanceof Blob;
  let r;
  try {
    r = await fetch(path, {
      method, signal,
      headers: { "x-tilik": "1", ...(body !== undefined && !raw ? { "content-type": "application/json" } : {}) },
      body: body === undefined ? undefined : raw ? body : JSON.stringify(body),
    });
  } catch (e) {
    if (e.name === "AbortError") throw e;
    offline.set(true);
    throw new ApiError("Tilik is not responding.", "Tilik may have been closed.", 0);
  }
  if (offline.get()) offline.set(false);
  if (!r.ok) {
    const e = await r.json().catch(() => ({}));
    throw new ApiError(e.error || `Failed (${r.status})`, e.detail, r.status);
  }
  return r;
}
const call = (m) => async (path, body, signal) => (await send(m, path, body, signal)).json();
export const get = (path, signal) => call("GET")(path, undefined, signal);
export const post = call("POST");
export const put = call("PUT");
export const del = (path) => call("DELETE")(path);

// Pengaturan

export const boot = store(null);
export async function loadBoot(v) {
  v = v || (await get("/api/boot"));
  Object.assign(prefs, v.settings, { timezone: v.timezone, now: v.now });
  const t = v.settings.theme;
  if (t === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = t;
  boot.set(v);
}
export const saveSettings = async (v) => loadBoot(await put("/api/settings", v));

// Sumber data dan skema

export const sources = store(null);
export async function loadSources() {
  const list = await get("/api/sources");
  // Skema lama dibuang begitu sinkronisasi baru selesai.
  for (const s of list) {
    const old = sources.get()?.find((o) => o.id === s.id);
    if (old && old.synced_at !== s.synced_at) schemas.delete(s.id);
  }
  sources.set(list);
  return list;
}

const schemas = new Map();
export function dropSchema(db) {
  if (db) schemas.delete(db);
  else schemas.clear();
}

/** Tabel dan kolom satu database, dilengkapi peta pencarian. Hasilnya diingat. */
export function schema(db) {
  if (!schemas.has(db)) {
    const p = get(`/api/sources/${db}/schema`).then((s) => {
      s.byId = new Map(s.tables.map((t) => [t.id, t]));
      s.fields = new Map();
      for (const t of s.tables) for (const f of t.fields) s.fields.set(f.id, { t, f });
      s.cards = new Map();
      return s;
    });
    p.catch(() => schemas.delete(db));
    schemas.set(db, p);
  }
  return schemas.get(db);
}

/** Muat definisi pertanyaan yang dipakai sebagai sumber data, sekali saja. */
export async function withCards(s, ask) {
  const q = ask?.query;
  const ids = q ? [q.source, ...(q.joins || []).map((j) => j.source)].map((x) => x?.card).filter(Boolean) : [];
  await Promise.all(ids.filter((id) => !s.cards.has(id)).map(async (id) => s.cards.set(id, await get(`/api/cards/${id}`))));
  return s;
}

let asked = null;
/**
 * Hasil terakhir yang tersimpan untuk satu kartu, atau null: { at, res }. Pertanyaan dari kartu-kartu yang muncul
 * bersamaan dikirim sekali jalan, supaya tidak mengantre di belakang kuerinya.
 */
export function lastResult(body) {
  if (boot.get()?.settings.remember === "off") return Promise.resolve(null);
  if (!asked) {
    const items = [];
    asked = { items, got: Promise.resolve().then(() => { asked = null; return post("/api/last", { items }); }).catch(() => []) };
  }
  const i = asked.items.push(body) - 1;
  return asked.got.then((all) => all[i] || null);
}

// Koleksi

export const library = store(null);
export async function loadLibrary() {
  const v = await get("/api/library");
  library.set(v);
  return v;
}
export async function tag(kind, id, patch) {
  await put(`/api/library/${kind}/${id}`, patch);
  return loadLibrary();
}

/** Unduh hasil lewat blob supaya kesalahan server bisa ditampilkan dengan benar. */
export async function exportFile(body) {
  const r = await send("POST", "/api/export", body);
  const cd = r.headers.get("content-disposition") || "";
  const name = decodeURIComponent(/filename\*=UTF-8''([^;]+)/.exec(cd)?.[1] || "result");
  saveBlob(await r.blob(), name);
  return name;
}
export function saveBlob(blob, name) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 60e3);
}
