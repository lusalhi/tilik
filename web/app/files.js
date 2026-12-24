// Asal tabel di "My files": berkas atau folder yang diingat Tilik, umurnya, dan cara membaca ulang isinya.
import { html, useEffect, cls, store } from "./kit.js";
import { get, post, del, dropSchema, loadSources } from "./api.js";
import { Btn, Dialog, Drop, Icon, Spin, toast, failed, confirm } from "./ui.js";
import { count, ago } from "./format.js";
import { ageOf, copyAll, copyList, files, isOld, keepCopy, loadCopies, News, renewed, renewing, useCopies } from "./copies.js";

const all = store(null);
let loading = null, last = 0;
/** Beberapa kartu yang memintanya bersamaan cukup dilayani satu kali. */
export const loadOrigins = () => (loading ||= get("/api/origins").then((l) => { all.set(l); last = Date.now(); }).finally(() => { loading = null; }));

/** Asal semua tabel. Selama ada yang sedang dibaca, keadaannya dicek berkala. */
export function useOrigins(on = true) {
  const list = all.use() || [], busy = on && list.some((o) => o.busy);
  useEffect(() => { if (on && Date.now() - last > 2000) loadOrigins().catch(() => {}); }, [on]);
  useEffect(() => { if (!busy) return; const t = setInterval(() => loadOrigins().catch(() => {}), 1500); return () => clearInterval(t); }, [busy]);
  return list;
}

const names = (list, most = 4) => list.slice(0, most).map((n) => `\u201c${n}\u201d`).join(", ") + (list.length > most ? ` and ${list.length - most} more` : "");
/** Umur isi satu tabel, misalnya "From Targets.xlsx, read 3 days ago". */
export const originText = (o) => (o.many ? "Combined from several uploads" : `From ${o.folder ? `${count(o.files, "file")} in ${o.file}` : o.file}, read ${ago(o.at)}`);
/** Hal yang perlu diketahui tentang berkasnya sekarang. */
export const originNews = (o) => (o.busy ? "Updating\u2026" : o.many ? "" : o.error ? "The last update failed." : o.state === "gone" ? `The ${o.folder ? "folder" : "file"} is no longer there.` : o.state === "changed" ? `The ${o.folder ? "folder" : "file"} has changed.` : "");
/** Sudah diketahui letaknya, jadi bisa dibaca ulang tanpa bertanya. */
const known = (o) => !!o.path && !o.many;

// Jendela pilih berkas milik sistem

/** Isi dialog selama menunggu jendela sistem dijawab. `other` membuka cara lain. */
const asking = store(null);
/** Tabel yang berkasnya akan diunggah lewat halaman, karena jendela sistemnya tidak bisa dibuka. */
export const upInto = store(null);

export const Wait = ({ what = "file", other }) => html`<${Spin} size=${20} /><p>Choose the ${what} in the window that just opened.</p>${other && html`<button type="button" class="link small" onClick=${other}>No window? Choose it here instead</button>`}`;

export function Asking() {
  const a = asking.use();
  return a && html`<${Dialog} title=${a.title} width=${460} onClose=${a.stop}><div class="upbox"><${Wait} what=${a.what} other=${a.other} /></div>${a.text && html`<p class="muted small under">${a.text}</p>`}<//>`;
}

// Memperbarui satu tabel

const KIND = { number: "a number", date: "a date", bool: "yes or no" };
const plain = (k) => KIND[k.split("_")[0]] || "something else";

function Doubts({ r }) {
  const c = r.check, what = r.folder ? "folder" : "file";
  return html`<div class="doubts"><p>The ${what} is different from the last time. Nothing has been changed yet.</p><ul>
    ${c.sheet && html`<li>The sheet \u201c${c.sheet[0]}\u201d is no longer there. \u201c${c.sheet[1]}\u201d would be used instead.</li>`}
    ${c.missing && html`<li>${c.missing.length > 1 ? "Columns" : "Column"} ${names(c.missing)} ${c.missing.length > 1 ? "are" : "is"} no longer in the file. ${c.missing.length > 1 ? "They" : "It"} would stay in the table, but empty.</li>`}
    ${r.added?.length > 0 && html`<li>New in the file: ${names(r.added)}. ${r.added.length > 1 ? "These columns" : "This column"} would be added.</li>`}
    ${c.misfit?.map((m) => html`<li key=${m.name}>\u201c${m.name}\u201d should be ${plain(m.kind)}, but ${count(m.count, "cell")} can't be read that way, such as \u201c${m.example}\u201d. ${m.count > 1 ? "They" : "It"} would be left empty.</li>`)}
    ${c.gone && html`<li>No longer in the folder: ${names(c.gone)}. ${c.gone.length > 1 ? "Their" : "Its"} rows would be removed.</li>`}
    ${c.lost?.slice(0, 4).map((l) => html`<li key=${l.file}>\u201c${l.file}\u201d can't be used anymore. ${l.why}</li>`)}${c.lost?.length > 4 && html`<li>${count(c.lost.length - 4, "more file")} can't be used anymore.</li>`}
  </ul></div>`;
}

const mark = (id, busy) => all.set((l) => (l || []).map((o) => (o.table === id ? { ...o, busy } : o)));
const changed = async (ids) => {
  dropSchema(files());
  await loading?.catch(() => {});
  await Promise.all([loadOrigins(), loadCopies(), loadSources()]).catch(() => {});
  if (ids.length) renewed.set({ tables: ids });
};
const why = (e) => `${e.message}${e.detail ? ` ${e.detail}` : ""}`;
const left = (r) => (r.skipped?.length ? ` ${count(r.skipped.length, "file")} left out: ${names(r.skipped.map((s) => s.file), 2)}.` : "");

/** Baca ulang berkas asal tabel ini. `pick` berarti lokasinya dipilih dulu. */
export async function updateFile({ id, label }, { pick = false, sure = false } = {}) {
  const o = all.get()?.find((x) => x.table === id), what = o?.folder ? "folder" : "file";
  // Tabel yang diunggah sebelum lokasinya diingat, atau yang berkasnya diseret ke halaman.
  if (!pick && !sure && !o?.path) pick = true;
  // Kalau dialognya ditutup atau diganti cara lain, jawaban dari jendela sistem yang terlambat tidak dipakai lagi.
  const ctl = pick && new AbortController(), stop = () => { ctl.abort(); asking.set(null); del(`/api/tables/${id}/update`).catch(() => {}); };
  const it = pick && { title: `Update \u201c${label}\u201d`, what, stop, text: `Tilik remembers where it is, so the next update won't ask.`, other: what === "file" && (() => { stop(); upInto.set(id); }) };
  if (it) asking.set(it); else mark(id, true);
  const slow = !it && setTimeout(() => toast(`Reading ${o?.file || "the file"}. You can keep working.`), 1500);
  let r;
  try { r = await post(`/api/tables/${id}/update`, { pick, sure }, ctl ? ctl.signal : undefined); } catch (e) { r = { bad: e }; }
  clearTimeout(slow);
  if (it && asking.get() === it) asking.set(null);
  mark(id, false);
  if (r.cancelled || (ctl && ctl.signal.aborted)) return false;
  if (r.unable) { if (what === "file") upInto.set(id); else toast(`A window for choosing a folder can't be opened on this computer: ${r.unable}.`, { bad: true }); return false; }
  if (r.need) {
    loadOrigins().catch(() => {});
    return (await confirm({ title: `\u201c${r.file}\u201d is no longer there`, text: `Tilik last read it from ${r.gone}. If it was moved or renamed, choose it again. Until then, the table keeps its current contents.`, yes: `Choose ${r.need}` })) && updateFile({ id, label }, { pick: true });
  }
  if (r.check) return (await confirm({ title: `Update \u201c${label}\u201d anyway?`, body: html`<${Doubts} r=${r} />`, yes: "Update anyway", no: "Keep the current contents" })) && updateFile({ id, label }, { sure: true });
  if (r.bad) {
    if (r.bad.message !== "Reading was stopped.") toast(`\u201c${label}\u201d could not be updated. ${why(r.bad)}`, { bad: true });
    await loadOrigins().catch(() => {});
    return false;
  }
  await changed([id]);
  toast(`\u201c${label}\u201d updated: ${count(r.rows, "row")}${r.files > 1 ? ` from ${count(r.files, "file")}` : ""}.${r.added?.length ? ` New: ${names(r.added)}.` : ""}${left(r)}`, r.skipped?.length ? { ms: 9000 } : {});
  return true;
}

export const stopFile = (id) => del(`/api/tables/${id}/update`).then(loadOrigins).catch(failed);

// Memperbarui semuanya

/** Perbarui semua salinan database dan semua berkas sekaligus. `tables` semua tabel di "My files". */
export async function updateAll(tables) {
  if (renewing.get()) return;
  renewing.set(true);
  try { await updateEach(tables); } finally { renewing.set(false); }
}

async function updateEach(tables) {
  const slow = setTimeout(() => toast("Updating. You can keep working."), 1500);
  // Daftarnya bisa jadi belum selesai dimuat waktu tombolnya ditekan.
  await Promise.all([loadOrigins(), loadCopies()]).catch(() => {});
  const mine = new Set(copyList().map((c) => c.table)), had = new Map((all.get() || []).map((o) => [o.table, o]));
  const done = [], bad = [], ask = [], unknown = tables.filter((t) => !mine.has(t.id) && !had.get(t.id)?.many && !had.get(t.id)?.path).map((t) => t.label);
  let same = 0;
  const read = async () => {
    for (const o of [...had.values()].filter((o) => known(o) && !o.busy)) {
      mark(o.table, true);
      try {
        const r = await post(`/api/tables/${o.table}/update`, { lazy: true });
        if (r.same) same++; else if (r.need) bad.push([o.name, `${o.path} is no longer there.`]); else if (r.check) ask.push(o); else done.push(o.table);
      } catch (e) { if (e.message !== "Reading was stopped.") bad.push([o.name, why(e)]); }
      mark(o.table, false);
    }
  };
  const [copies] = await Promise.all([copyAll(), read()]);
  clearTimeout(slow);
  await changed(done);
  if (copies.done.length) renewed.set({ cards: copies.done, tables: done });
  const n = copies.done.length + done.length, fail = [...copies.bad, ...bad];
  const text = [n ? `${count(n, "table")} updated.` : !fail.length && !ask.length ? "Everything is up to date." : "", n && same ? `${count(same, "file")} had no changes.` : "",
    ...fail.map(([name, e]) => `\u201c${name}\u201d could not be updated: ${e}`),
    unknown.length ? `Skipped ${names(unknown)}: choose ${unknown.length > 1 ? "their files" : "its file"} once with \u201cUpdate from file\u201d.` : ""].filter(Boolean).join(" ");
  if (text) toast(text, { bad: fail.length > 0, ...(unknown.length || fail.length ? { ms: 9000 } : {}) });
  // Yang susunannya berubah ditanyakan satu per satu.
  for (const o of ask) await updateFile({ id: o.table, label: o.name });
}

/** Ada yang bisa diperbarui tanpa memilih apa-apa lagi. */
export const canUpdate = (origins, copies) => copies.length > 0 || origins.some(known);

// Umur data di hasil pertanyaan

/** Daftar salinan dan berkas yang dibaca sebuah hasil, dengan tombol untuk memperbaruinya. */
function UsedList({ used }) {
  const copies = useCopies(), origins = useOrigins(used.some((c) => c.file)), live = used.filter((c) => !c.file).length;
  return html`<div class="form copy-l"><p>${live ? `${used.length > 1 ? "These results use copies" : "This result uses a copy"} on this computer, not the live data.` : `${used.length > 1 ? "These results show the files" : "This result shows the file"} as last read.`}</p>
    ${used.map((u) => {
      if (u.file) {
        const o = { ...u, ...origins.find((o) => o.table === u.table) }, news = originNews(o);
        return html`<div key=${`f${u.table}`} class="copy-r"><div class="grow"><a class="link" href=${`/table/${u.table}`}>${u.name}</a><small>${originText(o)}${news && !o.busy ? `. ${news}` : ""}</small></div>${!o.many && html`<${Btn} small icon="refresh" busy=${o.busy} onClick=${() => updateFile({ id: u.table, label: u.name })}>Update<//>`}</div>`;
      }
      const c = { ...u, ...copies.find((c) => c.card === u.card) };
      return html`<div key=${c.card} class="copy-r"><div class="grow"><a class="link" href=${`/ask/${c.card}`}>${c.name}</a><small>${c.source ? `${c.source}, ` : ""}${c.at ? `copied ${ago(c.at)}` : "not copied yet"}</small></div><${Btn} small icon="refresh" busy=${c.busy} onClick=${() => keepCopy({ id: c.card, name: c.name })}>Update<//></div><${News} c=${c} />`;
    })}</div>`;
}

/** Umur salinan dan berkas di bawah hasil sebuah pertanyaan. */
export const UsedCopies = ({ used, label = ageOf(used), class: c }) => html`<${Drop} class=${cls("copied", c)} width=${360} align="end" label=${label === ageOf(used) ? label : `${label}. ${ageOf(used)}`} panel=${() => html`<${UsedList} used=${used} />`}><${Icon} n=${used.every((c) => c.file) ? "sheet" : "copy"} size=${14} /><span>${label}</span><//>`;

/** Di kartu dashboard, umur salinan baru disebut setelah sehari, dan berkas hanya kalau isinya sudah berubah. */
export function CardAge({ used }) {
  const read = used.filter((c) => c.file), origins = useOrigins(read.length > 0);
  const moved = read.some((c) => origins.find((o) => o.table === c.table)?.state === "changed"), copies = used.filter((c) => !c.file);
  const label = moved ? "File changed" : isOld(copies) ? ago(copies.map((c) => c.at).sort()[0]) : null;
  return label && html`<span onPointerDown=${(e) => e.stopPropagation()}><${UsedCopies} used=${used} class="aged calm" label=${label} /></span>`;
}

/** Pilihan untuk memperbarui data sebuah kartu, untuk ditaruh di menunya. */
export const ageMenu = (used) => (used ? [{ title: ageOf(used) }, ...used.filter((c) => !c.many).map((c) => ({ label: used.length > 1 ? `Update "${c.name}"` : c.file ? "Update from file" : "Update copy", icon: "refresh", on: () => (c.file ? updateFile({ id: c.table, label: c.name }) : keepCopy({ id: c.card, name: c.name })) })), "-"] : []);
