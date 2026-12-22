// Perpindahan halaman tanpa memuat ulang.
import { store } from "./kit.js";
import { confirm } from "./ui.js";

const read = (key) => ({ path: location.pathname, query: new URLSearchParams(location.search), hash: location.hash.slice(1), key });
let turn = 0, at = location.href;
const where = store(read(0));
export const useWhere = () => where.use();

/** Halaman yang punya perubahan belum disimpan mengisi ini dengan fungsi pemeriksa. */
export const unsaved = { check: null };
export const maySkip = async () => !unsaved.check?.() || (await confirm({ title: "Discard changes?", text: "This page has unsaved changes.", yes: "Discard changes", no: "Stay here", danger: true }));

export async function go(url, { replace, force } = {}) {
  if (!force && !(await maySkip())) return;
  unsaved.check = null;
  history[replace ? "replaceState" : "pushState"]({ n: ++turn }, "", url);
  at = location.href;
  where.set(read(turn));
  scrollTo(0, 0);
}
/** Ubah alamat diam-diam, tanpa memuat ulang isi halaman. */
export const rewrite = (url) => {
  history.replaceState(history.state, "", url);
  at = location.href;
};

addEventListener("popstate", async () => {
  if (unsaved.check?.()) {
    const to = location.href;
    history.pushState({ n: turn }, "", at);
    if (!(await maySkip())) return;
    unsaved.check = null;
    history.replaceState({ n: ++turn }, "", to);
  }
  at = location.href;
  where.set(read(++turn));
});
addEventListener("beforeunload", (e) => { if (unsaved.check?.()) e.preventDefault(); });
document.addEventListener("click", (e) => {
  const a = e.target.closest?.("a[href^='/']");
  if (!a || e.defaultPrevented || e.button || e.ctrlKey || e.metaKey || e.shiftKey || a.target || a.hasAttribute("download")) return;
  e.preventDefault();
  go(a.getAttribute("href"));
});
