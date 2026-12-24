// Menggambar ulang sebagian halaman ke kanvas, lalu menyalinnya sebagai gambar PNG.
// Letak dan warnanya dibaca dari halaman yang sudah tampil, jadi hasilnya sama di semua mesin web.
import { post, saveBlob } from "./api.js";
import { inWindow } from "./window.js";
import { toast, failed } from "./ui.js";
import { num } from "./format.js";

/** Yang hanya berguna di layar tidak ikut digambar. */
const SKIP = ".tile-more, .tip-i, .spin, .lead, .grab, .slow, .tip";
const px = (v) => parseFloat(v) || 0;
const fontOf = (s) => `${s.fontWeight} ${s.fontSize} ${s.fontFamily}`;

/** Warna yang tidak dikenal kanvas jadi bening, bukan mengikuti warna sebelumnya. */
const ink = (g, prop, color) => { g[prop] = "#0000"; g[prop] = color; };

// Tulisan

/**
 * Satu baris tulisan. bits: [{c, x, w}], yaitu tiap huruf dengan letak dan lebarnya di halaman.
 * Kanvas tidak mengenal angka selebar sama, jadi kalau lebarnya berbeda hurufnya ditaruh satu per satu.
 */
function put(g, bits, y, stroke) {
  const text = bits.map((b) => b.c).join(""), x = Math.min(...bits.map((b) => b.x)), wide = Math.max(...bits.map((b) => b.x + b.w)) - x;
  const each = Math.abs(g.measureText(text).width - wide) > 0.5;
  for (const how of stroke ? ["strokeText", "fillText"] : ["fillText"]) {
    if (!each) g[how](text, x, y);
    else for (const b of bits) if (b.c.trim()) g[how](b.c, b.x + (b.w - g.measureText(b.c).width) / 2, y);
  }
  return wide;
}

/** Tulisan di dalam elemen biasa, dipecah menurut baris yang tampil. */
function words(g, node, s, at) {
  if (!node.data.trim()) return;
  g.font = fontOf(s);
  ink(g, "fillStyle", s.color);
  g.globalAlpha = at.alpha;
  const range = document.createRange(), lines = [];
  let i = 0, line = null;
  for (const c of node.data) {
    range.setStart(node, i);
    range.setEnd(node, (i += c.length));
    const r = range.getClientRects()[0];
    // Spasi yang dilipat tidak punya lebar. Tanda baca di atas huruf juga tidak, tapi harus tetap ikut.
    if (!r || (!r.width && !c.trim())) continue;
    if (!line || Math.abs(r.top - line.top) > r.height / 2) lines.push((line = { top: r.top, h: r.height, bits: [] }));
    line.bits.push({ c, x: r.left, w: r.width });
  }
  const m = g.measureText("x"), up = m.fontBoundingBoxAscent, tall = up + m.fontBoundingBoxDescent, size = px(s.fontSize);
  for (const l of lines) {
    let { bits } = l;
    if (at.end && bits[bits.length - 1].x + bits[bits.length - 1].w > at.end + 0.5) {
      const dots = g.measureText("\u2026").width;
      while (bits.length && bits[bits.length - 1].x + bits[bits.length - 1].w + dots > at.end) bits = bits.slice(0, -1);
      const last = bits[bits.length - 1];
      bits = [...bits, { c: "\u2026", x: last ? last.x + last.w : l.bits[0].x, w: dots }];
    }
    const y = l.top + (l.h - tall) / 2 + up, w = put(g, bits, y);
    if (at.rule) g.fillRect(bits[0].x, Math.round(y + (at.rule === "underline" ? size * 0.16 : -size * 0.3)), w, Math.max(1, size / 14));
  }
}

// Kotak

/** Tepi kotak dengan sudut membulat, digeser ke dalam sejauh d. */
function outline(g, r, s, d = 0) {
  const max = Math.max(0, Math.min(r.width, r.height) / 2 - d);
  g.beginPath();
  g.roundRect(r.left + d, r.top + d, Math.max(0, r.width - 2 * d), Math.max(0, r.height - 2 * d), ["TopLeft", "TopRight", "BottomRight", "BottomLeft"].map((c) => Math.max(0, Math.min(max, px(s[`border${c}Radius`]) - d))));
}

function panel(g, r, s) {
  ink(g, "fillStyle", s.backgroundColor);
  outline(g, r, s);
  g.fill();
  const [t, b, l, e] = ["Top", "Bottom", "Left", "Right"].map((k) => ({ w: s[`border${k}Style`] === "none" ? 0 : px(s[`border${k}Width`]), c: s[`border${k}Color`] }));
  if (t.w && [b, l, e].every((o) => o.w === t.w && o.c === t.c)) {
    ink(g, "strokeStyle", t.c);
    g.lineWidth = t.w;
    outline(g, r, s, t.w / 2);
    g.stroke();
    return;
  }
  for (const [o, x, y, w, h] of [[t, r.left, r.top, r.width, t.w], [b, r.left, r.bottom - b.w, r.width, b.w], [l, r.left, r.top, l.w, r.height], [e, r.right - e.w, r.top, e.w, r.height]]) {
    if (o.w) { ink(g, "fillStyle", o.c); g.fillRect(x, y, w, h); }
  }
}

// Gambar vektor

const FORM = {
  // Kanvas membuang garis sepanjang nol, padahal di halaman ujung bulatnya tampil sebagai titik.
  path: (n) => new Path2D((n.getAttribute("d") || "").replace(/h0(?![.\d])/g, "h.01")),
  rect: (n) => { const p = new Path2D(); p.roundRect(n.x.baseVal.value, n.y.baseVal.value, n.width.baseVal.value, n.height.baseVal.value, n.rx.baseVal.value); return p; },
  circle: (n) => { const p = new Path2D(); p.arc(n.cx.baseVal.value, n.cy.baseVal.value, n.r.baseVal.value, 0, Math.PI * 2); return p; },
  ellipse: (n) => { const p = new Path2D(); p.ellipse(n.cx.baseVal.value, n.cy.baseVal.value, n.rx.baseVal.value, n.ry.baseVal.value, 0, 0, Math.PI * 2); return p; },
  line: (n) => { const p = new Path2D(); p.moveTo(n.x1.baseVal.value, n.y1.baseVal.value); p.lineTo(n.x2.baseVal.value, n.y2.baseVal.value); return p; },
};

function vector(g, n, alpha) {
  const s = getComputedStyle(n);
  if (s.display === "none" || s.visibility === "hidden") return;
  alpha *= Number(s.opacity);
  if (n.localName === "g") { for (const c of n.children) vector(g, c, alpha); return; }
  const text = n.localName === "text", form = FORM[n.localName];
  if (!text && !form) return;
  const m = n.getScreenCTM(), stroke = s.stroke !== "none";
  if (!m) return;
  g.save();
  g.transform(m.a, m.b, m.c, m.d, m.e, m.f);
  ink(g, "fillStyle", s.fill === "none" ? "#0000" : s.fill);
  if (stroke) {
    ink(g, "strokeStyle", s.stroke);
    g.lineWidth = px(s.strokeWidth);
    g.lineCap = s.strokeLinecap;
    g.lineJoin = s.strokeLinejoin;
    g.setLineDash(s.strokeDasharray === "none" ? [] : s.strokeDasharray.split(/[\s,]+/).map(px));
  }
  g.globalAlpha = alpha;
  if (text) {
    g.font = fontOf(s);
    const t = n.textContent, bits = [];
    for (let i = 0; i < t.length && i < n.getNumberOfChars(); i++) { const x = n.getStartPositionOfChar(i).x; bits.push({ c: t[i], x, w: n.getEndPositionOfChar(i).x - x }); }
    if (bits.length) put(g, bits, n.getStartPositionOfChar(0).y, stroke);
  } else {
    const p = form(n);
    if (n.localName !== "line") g.fill(p, s.fillRule);
    if (stroke) g.stroke(p);
  }
  g.restore();
}

// Halaman

/** at: {alpha, end, rule, raised, drop}. raised menampung elemen yang harus tampil di atas saudaranya. */
function element(g, n, at, top) {
  if (n.matches(SKIP) || at.drop.has(n)) return;
  const s = getComputedStyle(n);
  if (s.display === "none" || s.visibility === "hidden" || s.opacity === "0") return;
  if (!top && Number(s.zIndex) > 0) { at.raised.push({ n, at, z: Number(s.zIndex) }); return; }
  const r = n.getBoundingClientRect(), alpha = at.alpha * Number(s.opacity);
  const cuts = s.overflowX !== "visible" || s.overflowY !== "visible";
  g.globalAlpha = alpha;
  if (n.localName === "img") {
    // Gambar dari alamat lain tidak boleh dibaca kanvas, jadi hanya tempatnya yang ditandai.
    ink(g, "fillStyle", getComputedStyle(document.documentElement).getPropertyValue("--wash"));
    outline(g, r, s);
    g.fill();
    return;
  }
  panel(g, r, s);
  g.save();
  if (cuts) { outline(g, r, s, px(s.borderTopWidth)); g.clip(); }
  if (n.localName === "svg") { for (const c of n.children) vector(g, c, alpha); g.restore(); return; }
  if (s.display === "list-item" && s.listStyleType === "disc") {
    const size = px(s.fontSize);
    ink(g, "fillStyle", s.color);
    g.beginPath();
    g.arc(r.left - size * 0.75, r.top + px(s.lineHeight) / 2, size * 0.18, 0, Math.PI * 2);
    g.fill();
  }
  const own = {
    alpha,
    end: s.textOverflow === "ellipsis" && cuts && n.scrollWidth > n.clientWidth ? r.left + n.clientLeft + n.clientWidth - px(s.paddingRight) : at.end,
    rule: s.textDecorationLine === "none" ? at.rule : s.textDecorationLine,
    raised: cuts || top ? [] : at.raised,
    drop: at.drop,
  };
  for (const c of n.childNodes) {
    if (c.nodeType === Node.TEXT_NODE) words(g, c, s, own);
    else if (c.nodeType === Node.ELEMENT_NODE) element(g, c, own);
  }
  if (own.raised !== at.raised) lift(g, own.raised);
  g.restore();
}
const lift = (g, list) => { for (const x of list.sort((a, b) => a.z - b.z)) element(g, x.n, x.at, true); };

/** Potong menurut kata supaya muat selebar w. */
function wrap(g, text, w) {
  const out = [];
  for (const t of text.split(/\s+/)) {
    const last = out[out.length - 1];
    if (last !== undefined && g.measureText(`${last} ${t}`).width <= w) out[out.length - 1] = `${last} ${t}`;
    else out.push(t);
  }
  return out;
}

/**
 * Baris dan kolom tabel yang tampil utuh. Sel yang terpotong dicatat di drop supaya tidak digambar,
 * karena "Rp 22" yang sebenarnya "Rp 22,500" bisa salah dibaca.
 */
function whole(box, drop) {
  const pivot = box.matches(".pivot"), all = (q) => [...box.querySelectorAll(q)], at = (n) => n.getBoundingClientRect(), view = at(box);
  const cells = (r) => [...r.querySelectorAll("th, td, .hcell, .td")], heads = all(pivot ? "thead th" : ".hcell"), rows = all(pivot ? "tbody tr" : ".tbody > .tr"), foot = box.querySelector("tfoot tr"), none = box.querySelector(".table-none");
  // Kolom pertama tabel silang, kepala, dan baris total tetap di tempat saat digulir.
  const fixed = pivot && heads.length > 1 ? 1 : 0, left = fixed ? at(heads[0]).right : view.left, right = view.left + box.clientLeft + box.clientWidth;
  const head = heads.length ? at(pivot ? heads[0] : heads[0].parentElement).bottom : view.top;
  // Geser sedikit supaya baris dan kolom pertama yang tampil utuh. Yang memanggil mengembalikannya.
  const row = box.scrollTop && rows.find((r) => at(r).bottom > head + 1), col = box.scrollLeft && heads.find((h, i) => i >= fixed && at(h).right > left + 1);
  if (row) box.scrollTop += Math.min(0, at(row).top - head);
  if (col) box.scrollLeft += Math.min(0, at(col).left - left);
  const end = foot ? at(foot.lastElementChild).top : view.top + box.clientTop + box.clientHeight;
  // Jarak tepi sel boleh terpotong selama tulisannya masih utuh.
  const inX = (r) => r.left >= left - 11 && r.right <= right + 11, inY = (r) => r.top >= head - 6 && r.bottom <= end + 6;
  const cols = heads.filter((h, i) => i >= fixed && inX(at(h))), seen = rows.filter((r) => inY(at(r)));
  if (seen.length) for (const r of rows) if (!seen.includes(r)) drop.add(r);
  if (cols.length) heads.forEach((h, i) => {
    if (i < fixed || cols.includes(h)) return;
    // Dihitung dari kanan karena sel "Total" bisa selebar beberapa kolom.
    for (const r of [h.parentElement, ...seen, foot]) if (r) { const c = cells(r); drop.add(c[c.length - heads.length + i]); }
  });
  const count = pivot ? Number(box.dataset.rows) : Number(box.getAttribute("aria-rowcount")) - 1;
  const nth = (r) => num(pivot ? rows.indexOf(r) + 1 : Number(r.getAttribute("aria-rowindex")) - 1), span = (a, b) => (a === b ? a : `${a}\u2013${b}`);
  const total = pivot ? Number(box.dataset.cols) : heads.length, wide = heads.length - fixed - cols.length;
  return {
    right: cols.length && wide ? Math.min(right, at(cols[cols.length - 1]).right) : right,
    bottom: foot ? at(foot.lastElementChild).bottom : seen.length ? at(seen[seen.length - 1]).bottom : none ? at(none).bottom : end,
    foot: [
      seen.length && seen.length < count && `Rows ${span(nth(seen[0]), nth(seen[seen.length - 1]))} of ${box.dataset.cut ? "the first " : ""}${num(count)}`,
      cols.length && wide && `${num(cols.length + fixed)} of ${num(total)} columns`,
    ].filter(Boolean).join("  \u00b7  "),
  };
}

/** Kartu angka sudah memuat judulnya sendiri di samping ikon. */
const titled = (n) => { const t = n.querySelector(".kpi .tile-t"); return !!t && t.scrollWidth <= t.clientWidth && t.scrollHeight <= t.clientHeight + 2; };

/** Isi sebuah wadah tanpa jarak tepinya dan tanpa ruang kosong di atas dan bawahnya. */
function frame(n, page) {
  const s = getComputedStyle(n), r = n.getBoundingClientRect(), drop = new Set();
  const b = { x: r.left + px(s.paddingLeft), y: r.top + px(s.paddingTop), foot: "", drop };
  let right = r.right - px(s.paddingRight), bottom = r.bottom - px(s.paddingBottom);
  const own = [...n.querySelectorAll(".table, .pivot")].map((t) => [t, whole(t, drop)]).find(([t]) => t.parentElement === n)?.[1];
  if (own) ({ right, bottom, foot: b.foot } = own);
  else if (!page) {
    // Judul kartu angka yang terpotong ditulis utuh di atas gambar, jadi yang di dalam tidak digambar lagi.
    if (!titled(n)) for (const t of n.querySelectorAll("header .tile-t")) drop.add(t);
    const ends = [...n.querySelectorAll("*")].filter((e) => (e.localName === "svg" || (!e.firstElementChild && !e.closest("svg"))) && !e.closest(SKIP)).map((e) => e.getBoundingClientRect()).filter((o) => o.width && o.height);
    if (ends.length) {
      b.y = Math.max(b.y, Math.min(...ends.map((o) => o.top)));
      bottom = Math.min(bottom, Math.max(...ends.map((o) => o.bottom)));
    }
  }
  b.w = right - b.x;
  b.h = bottom - b.y;
  return b;
}

/** Gambar sebuah wadah dengan judul dan catatan di atasnya. page: seluruh dashboard. */
export function draw({ from, title, note, page }) {
  const spots = [...from.querySelectorAll(".table, .pivot")].map((t) => [t, t.scrollLeft, t.scrollTop]);
  // Tombol menu yang sedang disorot jangan sampai menggeser garis kecil di kartu angka.
  from.classList.add("shot");
  try { return paint({ from, title, note, page }); } finally { from.classList.remove("shot"); for (const [t, x, y] of spots) t.scrollTo({ left: x, top: y, behavior: "instant" }); }
}

function paint({ from, title, note, page }) {
  const root = getComputedStyle(document.documentElement), v = (k) => root.getPropertyValue(k).trim(), sans = v("--sans");
  const canvas = document.createElement("canvas"), g = canvas.getContext("2d"), b = frame(from, page);
  const pad = page ? 28 : 22, big = page ? { font: `700 24px ${sans}`, h: 31 } : { font: `650 16px ${sans}`, h: 22 }, small = { font: `500 12.5px ${sans}`, h: 18 };
  g.font = big.font;
  // Kartu yang sempit dilebarkan sedikit supaya judulnya tidak terpotong-potong.
  const w = Math.ceil(page ? b.w : Math.max(b.w, Math.min(400, g.measureText(title).width + 1)));
  const heads = !page && titled(from) ? [] : wrap(g, title, w);
  g.font = small.font;
  const notes = note ? wrap(g, note, w) : [];
  const top = pad + heads.length * big.h + (notes.length ? 2 + notes.length * small.h : 0) + (page ? 18 : heads.length || notes.length ? 12 : 0);
  const W = w + pad * 2, H = Math.ceil(top + b.h + (b.foot ? 26 : 0) + pad);
  // Dua kali ukuran layar supaya tetap tajam. Dashboard yang sangat panjang dikecilkan agar muat di kanvas.
  const k = Math.min(Math.max(2, devicePixelRatio), 16000 / Math.max(W, H), Math.sqrt(6e7 / (W * H)));
  canvas.width = Math.round(W * k);
  canvas.height = Math.round(H * k);
  g.scale(k, k);
  g.fillStyle = page ? v("--page") : getComputedStyle(from).getPropertyValue("--under").trim();
  g.fillRect(0, 0, W, H);
  const say = (list, o, color, y) => { g.font = o.font; g.fillStyle = v(color); list.forEach((t, i) => g.fillText(t, pad, y + (i + 0.72) * o.h)); };
  say(heads, big, "--ink", pad);
  say(notes, small, "--ink-2", pad + heads.length * big.h + 2);
  if (b.foot) say([b.foot], small, "--ink-2", top + b.h + 8);
  g.beginPath();
  g.rect(pad, top, w, b.h);
  g.clip();
  g.translate(pad - b.x, top - b.y);
  const at = { alpha: 1, end: 0, rule: "", raised: [], drop: b.drop };
  for (const c of from.children) element(g, c, at);
  lift(g, at.raised);
  return canvas;
}

/** Isian yang sedang dipakai, ditulis sebagai catatan supaya gambarnya tidak menyesatkan. */
export const picked = (at, skip = []) => [...(at?.querySelectorAll(":scope > .params > .param.set, :scope > .board-head > .params > .param.set") || [])]
  .map((p) => [p.querySelector(".param-n")?.textContent, p.querySelector("b")?.textContent]).filter(([n]) => !skip.includes(n)).map(([n, t]) => (n ? `${n}: ${t}` : t)).join("  \u00b7  ");

/**
 * Salin sebagai gambar. Harus dipanggil langsung saat tombolnya ditekan, karena papan klip hanya terbuka sesaat.
 * Kalau papan klipnya menolak, gambarnya disimpan sebagai berkas.
 */
export async function copyImage(what) {
  if (what.from.matches(".stale") || what.from.querySelector(".loading, .stale")) return toast("Still loading. Try again in a moment.", { bad: true });
  const made = new Promise((ok, no) => draw(what).toBlob((b) => (b ? ok(b) : no(new Error("The image could not be made."))), "image/png"));
  try {
    await navigator.clipboard.write([new ClipboardItem({ "image/png": made })]);
    return toast("Copied as an image.");
  } catch { /* simpan saja */ }
  try {
    const blob = await made, sorry = "The clipboard can't be used here.";
    if (!inWindow) { saveBlob(blob, `${what.title}.png`); return toast(`${sorry} The image was downloaded instead.`); }
    const r = await post(`/api/image?name=${encodeURIComponent(what.title)}`, blob);
    toast(`${sorry} Saved to ${r.folder}: ${r.name}`, { ms: 9000, action: { label: "Show in folder", on: () => post("/api/export/reveal", { id: r.id }).catch(failed) } });
  } catch (e) { failed(e); }
}
