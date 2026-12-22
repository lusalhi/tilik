// Hanya berlaku saat Tilik tampil di jendelanya sendiri, bukan di browser.
import { post, exportFile } from "./api.js";
import { toast, failed } from "./ui.js";
import { maySkip, unsaved } from "./router.js";

const q = new URLSearchParams(location.search);
if (q.has("window")) {
  sessionStorage.setItem("window", "1");
  q.delete("window");
  history.replaceState(history.state, "", location.pathname + (q.size ? "?" + q : "") + location.hash);
}
export const inWindow = sessionStorage.getItem("window") === "1";
const ask = (body) => post("/api/window", body);
export const openInBrowser = () => ask({ do: "browser" });

/** Mesin web lama tidak mengenal warna dan tata letak yang dipakai Tilik. */
export const tooOld = !globalThis.CSS?.supports?.("color", "color-mix(in srgb, red, blue)");

/** Unduh hasil. Di jendela sendiri berkasnya disimpan langsung ke Downloads. */
export async function download(body) {
  if (!inWindow) return toast(`Saved as ${await exportFile(body)}.`);
  const r = await post("/api/export/save", body);
  toast(`Saved to ${r.folder}: ${r.name}`, { action: { label: "Show in folder", on: () => post("/api/export/reveal", { id: r.id }).catch(failed) } });
}

let asking = false;
if (inWindow) {
  // Dipanggil jendela saat tombol tutup ditekan.
  globalThis.tilikClosing = async () => {
    if (!unsaved.check?.()) return ask({ do: "close" });
    ask({ do: "hold" });
    if (asking) return;
    asking = true;
    const ok = await maySkip();
    asking = false;
    if (ok) ask({ do: "close" });
  };
  addEventListener("keydown", (e) => {
    const cmd = e.ctrlKey || e.metaKey, typing = e.target.closest?.("input, textarea, select, [contenteditable]");
    const zoom = cmd && !e.altKey && ({ "+": "in", "=": "in", "-": "out", _: "out", 0: "reset" })[e.key];
    if (zoom) { e.preventDefault(); ask({ do: "zoom", step: zoom }); return; }
    const mac = /Mac/.test(navigator.platform);
    const back = mac ? e.metaKey && e.key === "[" : e.altKey && e.key === "ArrowLeft", next = mac ? e.metaKey && e.key === "]" : e.altKey && e.key === "ArrowRight";
    if (back || next) { e.preventDefault(); if (back) history.back(); else history.forward(); return; }
    if ((cmd && e.key.toLowerCase() === "r" && !e.shiftKey) || e.key === "F5") { e.preventDefault(); location.reload(); return; }
    // Di luar kotak isian, tombol hapus di sebagian mesin web berarti mundur satu halaman.
    if (e.key === "Backspace" && !typing) e.preventDefault();
  });
  // Tombol mundur dan maju di tetikus.
  addEventListener("mouseup", (e) => { if (e.button === 3 || e.button === 4) { e.preventDefault(); if (e.button === 3) history.back(); else history.forward(); } });
  // Menu klik kanan bawaan mesin web hanya berguna untuk teks.
  addEventListener("contextmenu", (e) => { if (!e.target.closest?.("input, textarea, [contenteditable], .cm-editor") && !String(getSelection())) e.preventDefault(); });
}

/** Salin teks. Cara lama dipakai kalau mesin webnya menolak cara baru. */
export async function copy(text) {
  try { await navigator.clipboard.writeText(text); return true; } catch { /* coba cara lama */ }
  const t = document.createElement("textarea");
  t.value = text;
  t.style.cssText = "position:fixed;opacity:0";
  (document.querySelector("dialog[open]") || document.body).append(t);
  t.select();
  const ok = document.execCommand("copy");
  t.remove();
  return ok;
}
