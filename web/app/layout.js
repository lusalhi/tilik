// Kisi dashboard: 24 kolom, kotak bisa digeser dan diubah ukurannya.
import { html, useState, useRef, useEffect, useSize, cls } from "./kit.js";
import { Icon } from "./ui.js";

export const COLS = 24, ROW = 44, GAP = 12;
const hit = (a, b) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
const cross = (a, b) => a.x < b.x + b.w && b.x < a.x + a.w;

/** Rapikan susunan: tidak ada yang bertumpuk dan tidak ada celah di atas. `hold` diutamakan. */
export function settle(tiles, hold) {
  const me = tiles.find((t) => t.k === hold);
  const order = tiles.filter((t) => t !== me).sort((a, b) => a.y - b.y || a.x - b.x);
  if (me) {
    const i = order.findIndex((o) => cross(o, me) && me.y < o.y + o.h / 2);
    order.splice(i < 0 ? order.length : i, 0, me);
  }
  const done = [];
  for (const t of order) {
    const n = { ...t };
    while (done.some((o) => hit(o, n))) n.y++;
    while (n.y > 0) {
      n.y--;
      if (done.some((o) => hit(o, n))) { n.y++; break; }
    }
    done.push(n);
  }
  return tiles.map((t) => done.find((d) => d.k === t.k));
}

const clamp = (v, a, b) => Math.max(a, Math.min(b, v));
export const least = (t) => (t.kind === "heading" ? [4, 1] : t.kind === "text" ? [3, 2] : ["number", "trend", "gauge"].includes(t.card?.viz?.type) ? [4, 3] : [5, 4]);

/** `panel`: atribut tambahan untuk wadahnya. */
export function Grid({ tiles, edit, onLayout, render, panel }) {
  const [box, { w }] = useSize();
  const [drag, setDrag] = useState(null);
  const stop = useRef(null);
  useEffect(() => () => stop.current?.(), []);
  const narrow = w > 0 && w < 720;
  const cw = (w + GAP) / COLS;
  // Dihitung dari kedua tepi yang sudah dibulatkan, supaya kartu paling kanan pas di tepi dan jaraknya selalu sama.
  const wide = (t) => Math.round((t.x + t.w) * cw) - Math.round(t.x * cw) - GAP;
  const shape = (t, mode, gx, gy) => {
    const [mw, mh] = least(t);
    return mode === "move" ? { ...t, x: clamp(t.x + gx, 0, COLS - t.w), y: Math.max(0, t.y + gy) } : { ...t, w: clamp(t.w + gx, mw, COLS - t.x), h: clamp(t.h + gy, mh, 40) };
  };
  const start = (t, mode) => (e) => {
    if (e.button) return;
    e.preventDefault();
    const x0 = e.clientX, y0 = e.clientY + scrollY;
    let at = { x: e.clientX, y: e.clientY }, last = null, raf = 0;
    const step = () => {
      // Halaman ikut bergulir kalau kotaknya didekatkan ke tepi layar.
      const pull = at.y > innerHeight - 56 ? 12 : at.y < 110 ? -12 : 0;
      if (pull) scrollBy(0, pull);
      const dx = at.x - x0, dy = at.y + scrollY - y0;
      const n = shape(t, mode, Math.round(dx / cw), Math.round(dy / ROW));
      const key = [n.x, n.y, n.w, n.h, dx, dy].join();
      if (key !== last) {
        last = key;
        setDrag({ k: t.k, mode, dx, dy, layout: settle(tiles.map((o) => (o.k === t.k ? n : o)), t.k) });
      }
      raf = requestAnimationFrame(step);
    };
    const move = (ev) => { at = { x: ev.clientX, y: ev.clientY }; };
    const end = (keep) => {
      stop.current?.();
      setDrag((d) => { if (keep && d) queueMicrotask(() => onLayout(d.layout)); return null; });
    };
    const up = () => end(true), key = (ev) => { if (ev.key === "Escape") { ev.stopPropagation(); end(false); } };
    stop.current = () => {
      cancelAnimationFrame(raf);
      removeEventListener("pointermove", move); removeEventListener("pointerup", up); removeEventListener("pointercancel", up); removeEventListener("keydown", key, true);
      document.documentElement.classList.remove("dragging");
      stop.current = null;
    };
    addEventListener("pointermove", move); addEventListener("pointerup", up); addEventListener("pointercancel", up); addEventListener("keydown", key, true);
    document.documentElement.classList.add("dragging");
    raf = requestAnimationFrame(step);
  };
  // Panah untuk menggeser, Shift + panah untuk mengubah ukuran.
  const keys = (t) => (e) => {
    const d = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
    if (!d) return;
    e.preventDefault();
    let n = shape(t, e.shiftKey ? "size" : "move", d[0], d[1]);
    if (!e.shiftKey && d[1] > 0) {
      const below = tiles.filter((o) => o !== t && cross(o, t) && o.y >= t.y + t.h).sort((a, b) => a.y - b.y)[0];
      if (below) n = { ...t, y: below.y + Math.ceil(below.h / 2) };
    } else if (!e.shiftKey && d[1] < 0) {
      const above = tiles.filter((o) => o !== t && cross(o, t) && o.y + o.h <= t.y).sort((a, b) => b.y - a.y)[0];
      if (above) n = { ...t, y: above.y };
    }
    onLayout(settle(tiles.map((o) => (o.k === t.k ? n : o)), t.k));
  };
  const show = drag?.layout || tiles;
  const tall = show.reduce((m, t) => Math.max(m, t.y + t.h), 0) * ROW - GAP + (edit ? ROW * 2 : 0);
  if (narrow) {
    const list = [...tiles].sort((a, b) => a.y - b.y || a.x - b.x);
    return html`<div ref=${box} class="grid narrow" ...${panel}>${list.map((t) => html`<div key=${t.k} class=${cls("tile", t.kind, t.w > 8 && "full")} style=${{ height: t.kind === "text" ? "auto" : (t.kind === "heading" ? 1 : Math.max(t.h, least(t)[1])) * ROW - GAP + "px" }}>${render(t, {})}</div>`)}</div>`;
  }
  return html`<div ref=${box} class=${cls("grid", edit && "edit")} style=${{ height: Math.max(0, tall) + "px", "--cw": cw + "px" }} ...${panel}>
    ${w > 0 && drag && (() => { const p = show.find((t) => t.k === drag.k); return html`<div class="ghost" style=${{ left: Math.round(p.x * cw) + "px", top: p.y * ROW + "px", width: wide(p) + "px", height: p.h * ROW - GAP + "px" }}></div>`; })()}
    ${w > 0 && show.map((t) => {
      const me = drag?.k === t.k, o = me && tiles.find((x) => x.k === t.k);
      const px = me && drag.mode === "move" ? { left: o.x * cw + drag.dx, top: o.y * ROW + drag.dy, width: wide(o), height: o.h * ROW - GAP } : { left: t.x * cw, top: t.y * ROW, width: wide(t), height: t.h * ROW - GAP };
      return html`<div key=${t.k} class=${cls("tile", t.kind, me && "lift")} style=${Object.fromEntries(Object.entries(px).map(([k, v]) => [k, Math.round(v) + "px"]))}>
        ${render(t, edit ? { onPointerDown: start(o || t, "move"), onKeyDown: keys(t) } : {})}
        ${edit && html`<i class="resize" onPointerDown=${start(o || t, "size")} title="Drag to resize"><${Icon} n="grip" size=${12} /></i>`}
      </div>`;
    })}
  </div>`;
}

const foot = (tiles) => tiles.reduce((m, t) => Math.max(m, t.y + t.h), 0);

/** Tempat kosong pertama untuk kotak baru. */
export function room(tiles, w, h) {
  const bottom = foot(tiles);
  for (let y = Math.max(0, bottom - h); y <= bottom; y++) for (let x = 0; x + w <= COLS; x++) if (!tiles.some((t) => hit(t, { x, y, w, h }))) return { x, y, w, h };
  return { x: 0, y: bottom, w, h };
}

// Tab disimpan sebagai judul selebar halaman yang membawa `opts.tab`, dan kotak di bawahnya jadi isinya.
// Tilik lama menampilkannya sebagai satu halaman panjang berjudul, jadi datanya tetap bisa dipakai di sana.
const marks = (t) => t.kind === "heading" && typeof t.opts?.tab === "string";

/** Pisahkan kotak dari penyimpanan menjadi tab dan isinya. Letak tiap kotak dihitung dari atas tabnya. */
export function split(all) {
  const heads = all.filter(marks).sort((a, b) => a.y - b.y);
  // Tab yang tinggal satu, misalnya karena yang lain dihapus di Tilik lama, jadi judul biasa.
  if (heads.length < 2) return { tabs: [], tiles: all.map((t) => (marks(t) ? { ...t, opts: { text: t.opts.text } } : t)) };
  const tabs = [];
  for (const h of heads) tabs.push({ id: tabs.some((x) => x.id === h.opts.tab) ? nextTab([...tabs, ...heads.map((x) => ({ id: x.opts.tab }))]) : h.opts.tab, text: h.opts.text || `Tab ${tabs.length + 1}` });
  const tiles = all.filter((t) => !marks(t)).map((t) => {
    // Kotak yang berada di atas tab pertama ikut tab pertama.
    const i = Math.max(0, heads.filter((h) => h.y <= t.y).length - 1), h = heads[i];
    return { ...t, tab: tabs[i].id, y: t.y < h.y ? t.y : Math.max(0, t.y - h.y - h.h) };
  });
  // Tilik lama bisa menaruh kotak di samping judulnya, jadi yang bertumpuk dirapikan lagi.
  const tidy = new Map(tabs.flatMap((x) => {
    const mine = tiles.filter((t) => t.tab === x.id);
    return (mine.some((a, i) => mine.some((b, j) => j > i && hit(a, b))) ? settle(mine) : mine).map((t) => [t.k, t]);
  }));
  return { tabs, tiles: tiles.map((t) => tidy.get(t.k)) };
}

/** Kebalikan dari `split`: satu deret kotak yang siap disimpan. */
export function join({ tabs, tiles }) {
  const bare = ({ tab, ...t }, down) => ({ ...t, y: t.y + down });
  if (!tabs.length) return tiles.map((t) => bare(t, 0));
  let y = 0;
  return tabs.flatMap((x) => {
    const mine = tiles.filter((t) => t.tab === x.id), top = y + 1;
    const head = { kind: "heading", card_id: null, x: 0, y, w: COLS, h: 1, opts: { text: x.text, tab: x.id } };
    y = top + foot(mine);
    return [head, ...mine.map((t) => bare(t, top))];
  });
}

/** Tanda pengenal untuk tab baru, yang belum dipakai tab lain. */
export const nextTab = (tabs) => `t${1 + Math.max(0, ...tabs.map((x) => Number(/^t(\d{1,9})$/.exec(x.id)?.[1] || 0)))}`;
