// Klik pada kartu yang membuka dashboard lain, dengan nilai yang diklik sebagai filternya.
import { html, useLoad, useState } from "./kit.js";
import { get, library } from "./api.js";
import { isNum, isTime } from "./format.js";
import { Btn, Dialog, Icon, Loading, Problem, SearchList, Select } from "./ui.js";
import { pin, sameRef, BUCKET_NAME } from "./model.js";
import { filled } from "./params.js";

// Disimpan di kotaknya sebagai opts.jump: { board, set: { [filter tujuan]: asal } }. Asalnya salah satu dari
// { col, bucket } kolom pertanyaan, { name, unit } kolom hasil SQL, atau { param } filter di dashboard ini.

/** Tanggal dari hasil SQL. Banyak database menulisnya sebagai teks, misalnya "2026-12" atau "2026-12-24". */
const dayOf = (v) => { const m = /^(\d{4}-\d\d)(-\d\d)?(?!\d)/.exec(String(v)); return m && m[1] + (m[2] || "-01"); };
const datesIn = (c, i, rows) => { const all = rows.map((r) => r[i]).filter((v) => v !== null); return isTime(c.ty) || (c.ty === "text" && all.length > 0 && all.every(dayOf)) ? all.map(dayOf) : null; };
/** Hasil SQL tidak menyebut satuan waktunya, jadi dikira dari isinya: kalau semuanya tanggal 1, itu bulan. */
const unitIn = (days) => (new Set(days).size < 2 ? "day" : days.every((d) => d.endsWith("-01-01")) ? "year" : days.every((d) => d.endsWith("-01")) ? "month" : "day");
const UNITS = ["day", "week", "month", "quarter", "year"];

const low = (s) => String(s).trim().toLowerCase();
const place = (s, cols) => {
  if (s.name !== undefined) return cols.findIndex((c) => c.name === s.name);
  const i = cols.findIndex((c) => c.r && sameRef(c.r, s.col) && (c.bucket || undefined) === s.bucket);
  // Satuan waktunya bisa sedang diganti dari filter dashboard.
  return i >= 0 ? i : cols.findIndex((c) => c.r && sameRef(c.r, s.col));
};
const alike = (a, b) => a.type === b.type && (a.type === "date" || a.type === "unit" || (a.field && b.field ? a.field === b.field : low(a.name) === low(b.name)));

/** Yang bisa mengisi satu filter tujuan: [{from, label, good}]. `good` untuk yang pantas dipilih tanpa ditanya. */
export function sources(p, res, params) {
  const out = [];
  for (const [i, c] of p.type === "unit" || !res ? [] : res.cols.entries()) {
    if (!["dim", "raw"].includes(c.role)) continue;
    if (c.r) {
      if (p.type === "date" ? isTime(c.ty) : p.type === "number" ? isNum(c.ty) && !c.bucket : !isTime(c.ty) && !c.bucket) out.push({ from: { col: c.r, ...(c.bucket && { bucket: c.bucket }) }, label: `Clicked ${c.label}`, good: p.field ? p.field === c.field_id : p.type === "date" && !c.bucket?.includes("_of_") });
      continue;
    }
    const days = p.type === "date" && datesIn(c, i, res.rows), unit = days && unitIn(days);
    if (days) out.push(...UNITS.map((u) => ({ from: { name: c.name, unit: u }, label: `Clicked ${c.label} (${BUCKET_NAME[u]})`, good: u === unit })));
    else if (p.type === "number" ? isNum(c.ty) : p.type !== "date" && !isTime(c.ty)) out.push({ from: { name: c.name }, label: `Clicked ${c.label}`, good: [c.name, c.label].some((x) => low(x) === low(p.name)) });
  }
  for (const x of params) if (x.type === p.type) out.push({ from: { param: x.id }, label: `${x.name} filter from here`, good: alike(x, p) });
  return out;
}
export const guess = (goal, res, params) => Object.fromEntries(goal.params.map((p) => [p.id, sources(p, res, params).find((x) => x.good)?.from]).filter(([, x]) => x));

/** Syarat untuk satu nilai yang diklik. */
function only(c, v, unit) {
  if (v === null || (c.r && (c.bucket || c.bin_width))) return pin(c, v);
  if (unit || isTime(c.ty)) { const d = dayOf(v); return d ? (unit && unit !== "day" ? { op: "bucket", args: [unit, d] } : { op: "on", args: [d] }) : undefined; }
  return { op: "=", args: [v] };
}

/** Alamat dashboard tujuan. at: { dims } titik yang diklik, atau { row } baris tabel. */
export function jumpUrl(jump, { dims = [], row }, res, params, values) {
  const at = dims.map((d) => [res.cols.findIndex((c) => c.name === d.col.name), d.value]);
  // Kolom yang tidak ikut digambar tetap bisa dibawa, asal nilainya sama di semua baris yang diklik.
  const near = row ? [row] : res.rows.filter((r) => at.every(([i, v]) => r[i] === v)), u = new URLSearchParams();
  for (const [id, s] of Object.entries(jump.set || {})) {
    let v;
    if (s.param !== undefined) {
      const p = params.find((x) => x.id === s.param);
      // Filter yang sedang kosong tetap disebut, supaya nilai bawaan di sana tidak dipakai.
      if (p) v = filled(values[p.id]) ? values[p.id] : null;
    } else {
      const i = place(s, res.cols), hit = at.find(([k]) => k === i);
      if (i >= 0 && (hit || (near.length && near.every((r) => r[i] === near[0][i])))) v = only(res.cols[i], hit ? hit[1] : near[0][i], s.unit);
    }
    if (v !== undefined) u.set(id, JSON.stringify(v));
  }
  return `/dashboard/${jump.board}${u.size ? "?" + u : ""}`;
}

/** Dashboard tujuan, atau null kalau tidak ada atau sudah dibuang. */
export const goalOf = (jump, lib) => (!jump ? null : !lib ? { id: jump.board, name: "the linked dashboard" } : lib.find((x) => x.kind === "board" && x.id === jump.board && !x.trashed_at) || null);

export function JumpDialog({ jump, res, params, own, title, onChange, onClose }) {
  const lib = library.use(), [again, setAgain] = useState(false), goal = goalOf(jump, lib);
  const pick = async (id) => {
    setAgain(false);
    onChange({ board: id, set: {} });
    const b = await get(`/api/boards/${id}`).catch(() => null);
    // Selama ditunggu, dashboardnya bisa sudah diganti lagi atau tautannya dilepas.
    if (b) onChange((o) => (o?.board === id && !Object.keys(o.set).length ? { board: id, set: guess(b, res, params) } : o));
  };
  if (!goal || again) {
    const boards = (lib || []).filter((x) => x.kind === "board" && !x.trashed_at && x.id !== own);
    return html`<${Dialog} title="Open a dashboard on click" sub=${title} onClose=${onClose}>
      ${jump && !goal && html`<p class="jump-gone"><${Icon} n="alert" size=${15} /><span>The dashboard this card opened is gone. Pick another one, or <button type="button" class="link" onClick=${() => onChange(undefined)}>remove the link</button>.</span></p>`}
      <${SearchList} groups=${[{ items: boards.map((x) => ({ key: x.id, label: x.name, icon: "board" })) }]} placeholder="Search dashboards" empty=${boards.length ? "No matches." : "There is no other dashboard yet."} onPick=${(x) => pick(x.key)} /><//>`;
  }
  return html`<${Dialog} title="Open a dashboard on click" sub=${title} class="jump" width=${540} onClose=${onClose} foot=${html`<${Btn} kind="bare" icon="trash" onClick=${() => { onChange(undefined); onClose(); }}>Remove link<//><span class="grow"></span><${Btn} kind="main" onClick=${onClose}>Done<//>`}>
    <div class="form"><div class="field"><span class="field-label">Dashboard to open</span><div class="inline"><${Btn} icon="board" aria-label=${`${goal.name}. Pick another dashboard`} onClick=${() => setAgain(true)}>${goal.name}<//></div></div>
      <${Fill} key=${goal.id} jump=${jump} res=${res} params=${params} onChange=${onChange} /></div><//>`;
}

/** Isian tiap filter di dashboard tujuan. */
function Fill({ jump, res, params, onChange }) {
  const { data, error, again } = useLoad(() => get(`/api/boards/${jump.board}`), [jump.board]);
  if (error) return html`<${Problem} error=${error} retry=${again} />`;
  if (!data) return html`<${Loading} />`;
  if (!data.params.length) return html`<p class="muted">That dashboard has no filters yet. Add one there to carry over what was clicked.</p>`;
  return html`<div class="field"><span class="field-label">Filters to set there</span><ul class="maps">${data.params.map((p) => {
    const list = sources(p, res, params), now = jump.set?.[p.id], key = (x) => (x ? JSON.stringify(x) : ""), known = !now || list.some((x) => key(x.from) === key(now));
    return html`<li key=${p.id} class=${!now && "off"}><span class="grow">${p.name}</span><${Select} value=${key(now)} aria-label=${p.name} options=${[{ value: "", label: list.length ? "Not set" : "Nothing fits" }, ...(known ? [] : [{ value: key(now), label: res ? "No longer on this card" : "Set" }]), ...list.map((x) => ({ value: key(x.from), label: x.label }))]}
      onChange=${(v) => { const set = { ...jump.set }; if (v) set[p.id] = JSON.parse(v); else delete set[p.id]; onChange({ ...jump, set }); }} /></li>`;
  })}</ul></div>`;
}
