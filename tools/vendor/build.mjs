// Bungkus pustaka pihak ketiga jadi berkas lokal di web/. Hanya perlu dijalankan
// kalau versi pustakanya diganti: npm install && npm run build
import { build } from "esbuild";
import { readFileSync, writeFileSync, copyFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const mods = process.env.TILIK_VENDOR_MODULES || join(here, "node_modules");
const web = join(here, "../../web");
mkdirSync(join(web, "vendor"), { recursive: true });
mkdirSync(join(web, "fonts"), { recursive: true });

const pack = (name) => build({
  entryPoints: [join(here, `${name}.entry.js`)], outfile: join(web, `vendor/${name}.js`),
  bundle: true, format: "esm", minify: true, target: "es2022", legalComments: "none", nodePaths: [mods], logLevel: "warning",
});
await pack("preact");
await pack("editor");

const fonts = [
  ["hanken-grotesk", "latin"], ["hanken-grotesk", "latin-ext"], ["geist-mono", "latin"], ["geist-mono", "latin-ext"],
];
for (const [f, s] of fonts) copyFileSync(join(mods, `@fontsource-variable/${f}/files/${f}-${s}-wght-normal.woff2`), join(web, `fonts/${f}-${s}.woff2`));

// Nama pendek di aplikasi -> nama ikon Lucide.
const icons = {
  board: "layout-dashboard", table: "table-2", line: "chart-line", area: "chart-area", bar: "chart-column", row: "chart-bar", pie: "chart-pie", scatter: "chart-scatter", spread: "chart-candlestick",
  funnel: "funnel", number: "hash", trend: "trending-up", down: "trending-down", gauge: "gauge", pivot: "grid-3x3", split: "split", stacked: "chart-bar-stacked", search: "search", plus: "plus", x: "x", check: "check",
  chevDown: "chevron-down", chevRight: "chevron-right", chevLeft: "chevron-left", chevUp: "chevron-up", arrowUp: "arrow-up", arrowDown: "arrow-down", sort: "arrow-up-down", more: "ellipsis",
  star: "star", folder: "folder", folderPlus: "folder-plus", trash: "trash-2", pencil: "pencil", copy: "copy", download: "download", upload: "upload", database: "database",
  sheet: "file-spreadsheet", settings: "settings-2", sliders: "sliders-horizontal", calendar: "calendar", text: "type", bool: "toggle-left", key: "key-round", link: "link-2", clock: "clock",
  eye: "eye", eyeOff: "eye-off", sql: "terminal", play: "play", save: "save", refresh: "refresh-cw", power: "power", sun: "sun", moon: "moon", monitor: "monitor", filter: "filter", sigma: "sigma",
  group: "group", limit: "list-ordered", columns: "columns-3", join: "merge", formula: "square-function", info: "info", alert: "triangle-alert", ok: "circle-check", home: "house", library: "library",
  sparkles: "sparkles", expand: "maximize", shrink: "minimize", grip: "grip-vertical", heading: "heading", undo: "undo-2", compare: "arrow-left-right", external: "external-link", pin: "map-pin", image: "image", mail: "mail",
  phone: "phone", json: "braces", binary: "binary", restore: "archive-restore", history: "history", lock: "lock", server: "server", zoom: "zoom-in", list: "list", rows: "rows-3", panel: "panel-left", tabs: "panel-top",
  layers: "layers", combo: "chart-no-axes-combined", help: "circle-help", heat: "layout-grid", flow: "spline", palette: "palette",
  money: "banknote", receipt: "receipt-text", bag: "shopping-bag", users: "users", box: "package", percent: "percent", target: "target", heart: "heart", store: "store", truck: "truck",
};
let out = "// Dibuat oleh tools/vendor/build.mjs dari ikon Lucide (ISC). Jangan diedit langsung.\nexport const ICONS = {\n";
for (const [k, n] of Object.entries(icons)) {
  const svg = readFileSync(join(mods, `lucide-static/icons/${n}.svg`), "utf8");
  const body = svg.replace(/<!--[\s\S]*?-->/g, "").replace(/<svg[\s\S]*?>/, "").replace("</svg>", "").replace(/\s+/g, " ").trim();
  out += `  ${k}: ${JSON.stringify(body)},\n`;
}
// Lucide belum punya grafik air terjun.
out += `  waterfall: ${JSON.stringify('<path d="M3 3v16a2 2 0 0 0 2 2h16" /> <path d="M8 17v-5" /> <path d="M13 12V6" /> <path d="M18 6v5" />')},\n`;
writeFileSync(join(web, "app/icons.js"), out + "};\n");

const lic = [["Preact", "preact/LICENSE"], ["htm", "htm/LICENSE"], ["CodeMirror", "codemirror/LICENSE"], ["Lezer", "@lezer/highlight/LICENSE"], ["Lucide", "lucide-static/LICENSE"], ["Hanken Grotesk", "@fontsource-variable/hanken-grotesk/LICENSE"], ["Geist Mono", "@fontsource-variable/geist-mono/LICENSE"]];
writeFileSync(join(web, "vendor/LICENSES.txt"), lic.map(([n, p]) => `==== ${n} ====\n\n${readFileSync(join(mods, p), "utf8").trim()}\n`).join("\n\n"));
console.log("selesai");
