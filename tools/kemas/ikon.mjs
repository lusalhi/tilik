// Buat ikon Windows (.ico), macOS (.icns), dan Linux (.png) dari native/page/site/favicon.svg, dan gambar di sisi installer Windows.
// Pakai: node tools/kemas/ikon.mjs   (butuh Playwright)
import { createRequire } from "module";
import { readFileSync, writeFileSync } from "fs";
import { dirname, join } from "path";
import { fileURLToPath } from "url";
const { chromium } = createRequire("/")("playwright");
const root = join(dirname(fileURLToPath(import.meta.url)), "../..");
const svg = readFileSync(join(root, "native/page/site/favicon.svg"), "utf8");
/** Sampai 24 piksel dipakai gambar yang pas dengan kisi piksel, supaya batangnya tidak kabur. */
const kecil = readFileSync(join(root, "tools/kemas/ikon-kecil.svg"), "utf8");
const b = await chromium.launch();
/** pad: jarak tepi tambahan. Kotak ikon macOS selebar 824 dari 1024, sedangkan gambarnya sudah memberi tempat untuk bayangan. */
async function png(size, pad = 0) {
  const p = await b.newPage({ viewport: { width: size, height: size }, deviceScaleFactor: 1 });
  const s = Math.round(size * (1 - pad * 2));
  await p.setContent(`<style>*{margin:0}body{width:${size}px;height:${size}px;display:grid;place-items:center;background:transparent}svg{width:${s}px;height:${s}px;display:block}</style>${svg}`);
  const out = await p.screenshot({ omitBackground: true, type: "png" });
  await p.close();
  return out;
}
/** Ukuran kecil disimpan sebagai bitmap biasa, karena tidak semua bagian Windows membaca PNG di dalam .ico. */
async function dib(size) {
  const p = await b.newPage();
  const rgba = Buffer.from(await p.evaluate(async ([svg, n]) => {
    const im = new Image();
    im.src = "data:image/svg+xml;base64," + btoa(svg.replace("<svg ", `<svg width="${n}" height="${n}" `));
    await im.decode();
    const c = document.createElement("canvas"); c.width = c.height = n;
    const x = c.getContext("2d"); x.drawImage(im, 0, 0, n, n);
    return [...x.getImageData(0, 0, n, n).data];
  }, [size <= 24 ? kecil : svg, size]));
  await p.close();
  const h = Buffer.alloc(40), row = Math.ceil(size / 32) * 4, mask = Buffer.alloc(row * size), px = Buffer.alloc(size * size * 4);
  h.writeUInt32LE(40, 0); h.writeInt32LE(size, 4); h.writeInt32LE(size * 2, 8); h.writeUInt16LE(1, 12); h.writeUInt16LE(32, 14); h.writeUInt32LE(px.length + mask.length, 20);
  for (let y = 0; y < size; y++) for (let x = 0; x < size; x++) {
    const a = (y * size + x) * 4, z = ((size - 1 - y) * size + x) * 4;
    px[z] = rgba[a + 2]; px[z + 1] = rgba[a + 1]; px[z + 2] = rgba[a]; px[z + 3] = rgba[a + 3];
    if (!rgba[a + 3]) mask[(size - 1 - y) * row + (x >> 3)] |= 0x80 >> (x & 7);
  }
  return Buffer.concat([h, px, mask]);
}
const ico = [];
for (const s of [16, 20, 24, 32, 40, 48, 64, 128]) ico.push([s, await dib(s)]);
ico.push([256, await png(256)]);
const head = Buffer.alloc(6 + ico.length * 16);
head.writeUInt16LE(1, 2); head.writeUInt16LE(ico.length, 4);
let at = head.length;
ico.forEach(([s, d], i) => {
  const o = 6 + i * 16;
  head[o] = head[o + 1] = s === 256 ? 0 : s;
  head.writeUInt16LE(1, o + 4); head.writeUInt16LE(32, o + 6);
  head.writeUInt32LE(d.length, o + 8); head.writeUInt32LE(at, o + 12);
  at += d.length;
});
writeFileSync(join(root, "assets/tilik.ico"), Buffer.concat([head, ...ico.map((x) => x[1])]));
const parts = [];
for (const [type, s] of [["ic11", 32], ["ic12", 64], ["ic07", 128], ["ic13", 256], ["ic08", 256], ["ic14", 512], ["ic09", 512], ["ic10", 1024]]) {
  const d = await png(s, 0.052), h = Buffer.alloc(8);
  h.write(type, 0, "ascii"); h.writeUInt32BE(d.length + 8, 4);
  parts.push(h, d);
}
const body = Buffer.concat(parts), top = Buffer.alloc(8);
top.write("icns", 0, "ascii"); top.writeUInt32BE(body.length + 8, 4);
writeFileSync(join(root, "assets/tilik.icns"), Buffer.concat([top, body]));
writeFileSync(join(root, "assets/tilik.png"), await png(512));
// GTK tidak memasang ikon jendela yang terlalu besar.
writeFileSync(join(root, "assets/tilik-window.png"), await png(128));
/** Gambar di sisi installer Windows. NSIS hanya membaca BMP, dan warnanya sedikit, jadi cukup 256 warna. */
async function sisi(nama, kali) {
  const [w, h] = [164, 314], p = await b.newPage({ viewport: { width: w, height: h }, deviceScaleFactor: 1 });
  const gambar = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w * kali}" height="${h * kali}"><path fill="#f3f4f8" d="M0 0h${w}v${h}H0z"/><path fill="#4355c9" d="M18 176h36v138H18z"/><circle fill="#4355c9" cx="36" cy="146" r="18"/><path fill="#d99a12" d="M64 84h36v230H64z"/><path fill="#d2512e" d="M110 214h36v100h-36z"/><circle fill="#d2512e" cx="128" cy="184" r="18"/></svg>`;
  const rgba = await p.evaluate(async ([svg, w, h]) => {
    const im = new Image();
    im.src = "data:image/svg+xml;base64," + btoa(svg);
    await im.decode();
    const c = document.createElement("canvas"); c.width = w; c.height = h;
    const x = c.getContext("2d"); x.drawImage(im, 0, 0);
    return [...x.getImageData(0, 0, w, h).data];
  }, [gambar, w * kali, h * kali]);
  await p.close();
  const W = w * kali, H = h * kali, baris = Math.ceil(W / 4) * 4, warna = new Map(), px = Buffer.alloc(baris * H), palet = Buffer.alloc(1024);
  for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) {
    const a = (y * W + x) * 4, k = (rgba[a + 2] | rgba[a + 1] << 8 | rgba[a] << 16) >>> 0;
    if (!warna.has(k)) warna.set(k, warna.size);
    px[(H - 1 - y) * baris + x] = warna.get(k);
  }
  if (warna.size > 256) throw new Error(`${nama} punya ${warna.size} warna`);
  for (const [k, i] of warna) palet.writeUInt32LE(k, i * 4);
  const kepala = Buffer.alloc(54);
  kepala.write("BM", 0, "ascii"); kepala.writeUInt32LE(54 + 1024 + px.length, 2); kepala.writeUInt32LE(54 + 1024, 10);
  kepala.writeUInt32LE(40, 14); kepala.writeInt32LE(W, 18); kepala.writeInt32LE(H, 22); kepala.writeUInt16LE(1, 26); kepala.writeUInt16LE(8, 28);
  kepala.writeUInt32LE(px.length, 34); kepala.writeUInt32LE(256, 46);
  writeFileSync(join(root, "tools/kemas/windows", nama), Buffer.concat([kepala, palet, px]));
}
await sisi("samping.bmp", 1);
await sisi("samping-besar.bmp", 2);
await b.close();
console.log("ikon siap");
