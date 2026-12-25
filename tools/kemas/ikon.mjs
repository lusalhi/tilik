// Buat ikon Windows (.ico), macOS (.icns), dan Linux (.png) dari native/page/site/favicon.svg.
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
await b.close();
console.log("ikon siap");
