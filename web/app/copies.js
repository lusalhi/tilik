// Salinan hasil pertanyaan di komputer ini: keadaannya, umurnya, dan tombol untuk memperbaruinya.
import { html, useState, useEffect, cls, store } from "./kit.js";
import { get, post, del, dropSchema, loadSources, loadLibrary, sources } from "./api.js";
import { Btn, Icon, Drop, Note, Spin, toast, failed, confirm } from "./ui.js";
import { count, when, ago } from "./format.js";
import { askUrl, newQuery } from "./model.js";
import { go } from "./router.js";

/** Kosong sebelum pertama kali dibaca. */
const list = store(null);
/** Salinan milik satu pertanyaan. Sebelum daftarnya terbaca, yang dipakai adalah kabar yang ikut dengan pertanyaannya. */
export function useCopy(card) {
  const all = useCopies();
  return card ? (list.get() ? all.find((c) => c.card === card.id) : card.copy || undefined) : undefined;
}

/** Pertanyaan yang salinannya baru saja berganti isi. Hasil yang membacanya perlu dihitung lagi. */
export const renewed = store(null);
export const loadCopies = async () => list.set(await get("/api/copies"));

/** Semua salinan. Selama ada yang sedang dibuat, keadaannya dicek berkala. */
export function useCopies() {
  const all = list.use() || [], busy = all.some((c) => c.busy);
  useEffect(() => { loadCopies().catch(() => {}); }, []);
  useEffect(() => { if (!busy) return; const t = setInterval(() => loadCopies().catch(() => {}), 1500); return () => clearInterval(t); }, [busy]);
  return all;
}

export const files = () => sources.get()?.find((s) => s.kind === "uploads")?.id;
export const WHY = "Its result becomes a table in \u201cMy files\u201d, so you can combine it with uploaded files. You decide when to update it. The copy isn't encrypted.";

const changed = async () => {
  dropSchema(files());
  await Promise.all([loadCopies(), loadSources(), loadLibrary()]).catch(() => {});
};

/** Buat salinannya, atau perbarui yang sudah ada. */
export async function keepCopy({ id, name }) {
  const mine = () => list.get()?.find((c) => c.card === id);
  // Dari dashboard, daftar salinannya bisa jadi belum pernah dibaca.
  if (!mine()) await loadCopies().catch(() => {});
  const had = mine();
  list.set((l) => (had ? l.map((c) => (c.card === id ? { ...c, busy: true } : c)) : [...(l || []), { card: id, name, busy: true }]));
  let done;
  const slow = setTimeout(() => toast(`${had?.at ? "Updating the copy of" : "Copying"} "${name}". You can keep working.`), 1500);
  try { done = await post(`/api/cards/${id}/copy`); } catch (e) { if (e.message !== "Copying was stopped.") toast(`${had?.at ? "The copy could not be updated." : "The copy could not be made."} ${e.message}${e.detail ? ` ${e.detail}` : ""}`, { bad: true }); }
  clearTimeout(slow);
  await changed();
  if (!done) return false;
  renewed.set({ cards: [id] });
  toast(`${had?.at ? "Copy updated" : `"${name}" is now a table in My files`}: ${count(done.rows, "row")}.`, had?.at || !done.table ? {} : { action: { label: "Open table", on: () => go(tableUrl(done)) } });
  return true;
}

/** Sedang memperbarui semua salinan sekaligus. */
export const renewing = store(false);

/** Perbarui semua salinan. Yang dari database yang sama bergantian, supaya database itu tidak dibebani sekaligus. */
export async function updateCopies() {
  if (renewing.get()) return;
  const by = new Map(), done = [], bad = [];
  for (const c of list.get() || []) if (!c.busy) by.set(c.source, [...(by.get(c.source) || []), c]);
  const busy = (id, on) => list.set((l) => (l || []).map((c) => (c.card === id ? { ...c, busy: on } : c)));
  renewing.set(true);
  const slow = setTimeout(() => toast("Updating copies. You can keep working."), 1500);
  await Promise.all([...by.values()].map(async (some) => {
    for (const c of some) {
      busy(c.card, true);
      try { await post(`/api/cards/${c.card}/copy`); done.push(c); } catch (e) { if (e.message !== "Copying was stopped.") bad.push({ c, e }); }
      busy(c.card, false);
    }
  }));
  clearTimeout(slow);
  await changed();
  renewing.set(false);
  if (done.length) renewed.set({ cards: done.map((c) => c.card) });
  const ok = done.length ? `${count(done.length, "copy", "copies")} updated.` : "";
  if (bad.length) toast(`${ok} ${bad.map(({ c, e }) => `"${c.name}" could not be updated: ${e.message}`).join(" ")}`.trim(), { bad: true });
  else if (ok) toast(ok);
}
const tableUrl = (c) => askUrl({ query: newQuery(files(), { table: c.table }) }, {});

export async function dropCopy({ id, name }) {
  if (!(await confirm({ title: `Delete the copy of "${name}"?`, text: "The table is deleted from this computer. The question itself stays. Questions that use this copy will stop working.", yes: "Delete copy", danger: true }))) return false;
  try { await del(`/api/cards/${id}/copy`); } catch (e) { failed(e); return false; }
  await changed();
  toast("Copy deleted.");
  return true;
}

/** Hentikan yang sedang berjalan. Yang belum pernah jadi sekalian dibatalkan. */
const stopCopy = (c) => (c.at ? post(`/api/cards/${c.card}/copy/stop`) : del(`/api/cards/${c.card}/copy`)).then(loadCopies).catch(failed);

export const askCopy = async (card) => (await confirm({ title: "Keep a copy on this computer?", text: WHY, yes: "Keep a copy" })) && keepCopy(card);

/** Kabar yang perlu diketahui tentang satu salinan, kalau ada. */
const News = ({ c }) => html`${c.error && !c.busy && html`<${Note} icon="alert" kind="warn">${c.at ? "The last update failed, so the older copy is still used." : "The copy could not be made."} ${c.error}<//>`}
  ${c.stale && !c.busy && html`<${Note}>The question has changed since this copy was made. Update it to match.<//>`}`;

/** Keadaan salinan milik pertanyaan yang sedang dibuka. */
export function OwnCopy({ card, c, source }) {
  const it = { id: card.id, name: card.name };
  const text = c.busy ? (c.at ? "Updating copy" : "Copying") : !c.at ? (c.error ? "Copy failed" : "Not copied yet") : `Copied ${ago(c.at)}`;
  return html`<${Drop} class=${cls("copied", !c.busy && (c.error || !c.at) && "warn")} width=${330} align="end" label="Copy on this computer" panel=${(close) => html`<div class="form">
    <p><b>${c.at ? `Copied ${when(c.at)}` : "No copy yet"}</b>${c.at && html`<br /><span class="muted">${count(c.rows, "row")} in \u201cMy files\u201d</span>`}</p>
    <${News} c=${c} />
    ${c.at && html`<p class="muted">This page reads ${source} directly. Only questions on \u201cMy files\u201d use the copy.</p>`}
    <div class="copy-b"><${Btn} small kind="main" icon="refresh" busy=${c.busy} onClick=${() => keepCopy(it)}>${c.busy ? "Copying" : c.at ? "Update copy" : "Try again"}<//>${c.table && html`<${Btn} small onClick=${() => { close(); go(tableUrl(c)); }}>Open table<//>`}<span class="grow"></span>${c.busy ? html`<${Btn} small kind="bare" onClick=${() => stopCopy(c)}>Stop<//>` : html`<${Btn} small kind="bare" onClick=${() => { close(); dropCopy(it); }}>Delete copy<//>`}</div></div>`}>
    ${c.busy ? html`<${Spin} size=${12} />` : html`<${Icon} n=${c.error || !c.at ? "alert" : "copy"} size=${14} />`}<span>${text}</span><//>`;
}

const oldest = (used) => used.map((c) => c.at).sort()[0];
/** Kalimat pendek tentang umur data salinan yang dibaca sebuah hasil. */
export const ageOf = (used) => (used.length > 1 ? `${used.length} copies, oldest ${ago(oldest(used))}` : `${used[0].source || "Data"}, copied ${ago(used[0].at)}`);
export const isOld = (used) => !!used?.length && Date.now() - Date.parse(oldest(used).replace(" ", "T") + "Z") >= 864e5;

/** Daftar salinan yang dibaca sebuah hasil, dengan tombol untuk memperbaruinya. */
export function CopyList({ used }) {
  const all = useCopies();
  const rows = used.map((u) => ({ ...u, ...all.find((c) => c.card === u.card) }));
  return html`<div class="form copy-l"><p>${used.length > 1 ? "These results use copies" : "This result uses a copy"} on this computer, not the live data.</p>
    ${rows.map((c) => html`<div key=${c.card} class="copy-r"><div class="grow"><a class="link" href=${`/ask/${c.card}`}>${c.name}</a><small>${c.source ? `${c.source}, ` : ""}${c.at ? `copied ${ago(c.at)}` : "not copied yet"}</small></div><${Btn} small icon="refresh" busy=${c.busy} onClick=${() => keepCopy({ id: c.card, name: c.name })}>Update<//></div><${News} c=${c} />`)}</div>`;
}

/** Umur salinan di bawah hasil sebuah pertanyaan. */
export const UsedCopies = ({ used, label = ageOf(used), class: c }) => html`<${Drop} class=${cls("copied", c)} width=${360} align="end" label=${ageOf(used)} panel=${() => html`<${CopyList} used=${used} />`}><${Icon} n="copy" size=${14} /><span>${label}</span><//>`;

/** Jalankan `f` kalau salinan yang dibaca hasil ini baru saja diperbarui. */
export function useRenewed(used, f) {
  const now = renewed.use(), [seen] = useState({ v: now });
  useEffect(() => {
    if (now === seen.v) return;
    seen.v = now;
    if (used?.some((c) => now.cards.includes(c.card))) f();
  }, [now]);
}
