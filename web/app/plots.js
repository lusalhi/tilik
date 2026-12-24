// Grafik yang membandingkan nama dengan nama: peringkat, corong, peta panas, dan aliran.
import { html, useState, useMemo, useSize, cls } from "./kit.js";
import { Icon } from "./ui.js";
import { num, show, brief, date, MONTHS } from "./format.js";
import { color, textWidth, clip, clipAll, rowSize, niceScale, fillKeys, running, keyOf, byValue, shape, paint, tint, grew, small, peak, since, shift, Tip, Headline } from "./charts.js";

const BOLD = "600 13px 'Hanken Grotesk'", SMALL = "500 12px 'Hanken Grotesk'";
const pct = (a, b) => (b ? num((a / b) * 100, { max: a / b < 0.1 ? 1 : 0 }) + "%" : "\u2013");
const empty = (k) => k === null || k === undefined;

// Peringkat

/**
 * Jumlah per nama dari semua waktu, ditambah perubahan antara dua waktu terakhir yang sudah lengkap.
 * Ukuran yang tidak boleh dijumlahkan memakai nilai waktu terakhirnya.
 */
export function ranked(res, pick, adds, slots) {
  const { cols, rows } = res, tc = cols[pick.by], y = pick.ys[0], sums = new Map();
  const times = [...new Set(rows.map((r) => r[pick.by]))].filter((k) => k !== null && !running(k, tc.bucket)).sort(byValue);
  const now = times[times.length - 1], old = times[times.length - 2];
  for (const r of rows) {
    const k = keyOf(r[pick.x]), v = r[y] === null ? null : Number(r[y]);
    if (!sums.has(k)) sums.set(k, { k: r[pick.x], v: null, now: null, old: null });
    const o = sums.get(k);
    if (adds) o.v = (o.v || 0) + (v || 0);
    if (r[pick.by] === now) o.now = v;
    if (r[pick.by] === old) o.old = v;
  }
  if (!adds) for (const o of sums.values()) o.v = o.now;
  const list = [...sums.values()].sort((a, b) => (b.v ?? -Infinity) - (a.v ?? -Infinity));
  const flat = list.map((o) => { const r = Array(cols.length).fill(null); r[pick.x] = o.k; r[y] = o.v; return r; });
  const m = shape({ cols, rows: flat }, { x: pick.x, ys: [y], by: null }, { add: () => adds, slots });
  const tag = (k) => (tc.bucket === "month" ? MONTHS[Number(k.slice(5, 7)) - 1] : date(k, tc.bucket, true));
  const part = (o) => (!o || !o.old ? null : ((o.now ?? (adds ? 0 : o.old)) - o.old) / Math.abs(o.old));
  return times.length > 1 ? { ...m, moves: { title: `${tag(now)} vs ${tag(old)}`, of: m.x.keys.map((k) => part(sums.get(keyOf(k)))) } } : m;
}

/** Batang tipis di belakang nama, angka di kolomnya sendiri supaya tidak saling menutupi. */
export function Ranking({ model, opts, onPick }) {
  const [box, { w, h }] = useSize();
  const [act, setAct] = useState(null);
  const { x, past } = model, s = model.series[0], moves = model.moves || (past && { title: `vs ${past.lean}`, of: x.keys.map((_, i) => shift(s.values[i], past.values[i])) }), c = opts.cols[s.ci], f = opts.formats?.[c.name] || {}, hue = color(s.slot);
  const top = Math.max(...s.values.map((v) => v || 0), 1e-12), bare = opts.labels === "none";
  const name = (k) => (empty(k) ? "(empty)" : show(k, x.col, opts.formats?.[x.col.name]));
  const text = (v) => (empty(v) ? "\u2013" : opts.exact ? show(v, c, f) : brief(v, c, f));
  const wide = Math.min(150, Math.ceil(Math.max(textWidth(c.label, SMALL), ...s.values.map((v) => textWidth(text(v), "600 13.5px 'Hanken Grotesk'")))) + 4);
  const side = moves ? Math.ceil(Math.max(textWidth(moves.title, SMALL), 54)) + 2 : 0;
  const at = (e, i) => { const r = e.currentTarget.getBoundingClientRect(); setAct({ i, x: e.clientX || r.left + 120, y: e.clientY || r.top }); };
  // Baris yang tinggi ikut membesar tulisannya. Kalau sempit, perubahannya pindah ke bawah angkanya (under).
  // Yang paling sempit, atau yang barisnya terlalu pendek untuk itu, menulis semuanya di bawah nama (stack).
  const n = x.keys.length, tall = h / Math.max(1, n), names = x.keys.map(name), long = Math.max(...names.map((t) => textWidth(t, BOLD))), left = w - 34 - wide - 12;
  const stack = !bare && w > 0 && (left < Math.min(80, long) || (!!moves && tall < 44 && left - side - 12 < Math.min(96, long)));
  const z = Math.max(1, Math.min(1.45, tall / 40, stack ? (w - 32) / long : 9)), val = bare || stack ? 0 : wide * z + 12, row = stack ? rowSize(h, n, 38, 42) : rowSize(h, n, 20, 29), gap = row < 26 ? 2 : 4;
  const room = w ? w - 34 - val : 400, narrow = !!moves && !stack && room - side * z - 12 < Math.min(96 * z, long * z), under = narrow && !bare;
  const told = (i) => `${names[i]}, ${text(s.values[i])}${moves && !empty(moves.of[i]) ? `, ${moves.of[i] < 0 ? "\u2212" : "+"}${grew(moves.of[i])} ${moves.title}` : ""}`;
  const beside = moves && !narrow && !stack, tags = clipAll(names, (room - (beside ? side * z + 12 : 0)) / z, BOLD);
  return html`<div class=${cls("rank", stack && "stack")} style=${{ "--z": z.toFixed(2), "--row": `${(row - gap).toFixed(1)}px`, "--gap": `${gap}px`, "--cols": `minmax(0, 1fr)${bare || stack ? "" : ` ${Math.ceil(wide * z)}px`}${beside ? ` ${Math.ceil(side * z)}px` : ""}` }}>
    ${!stack && html`<div class="rank-h"><span>${x.col.label.replace(/ \u2192 Name$/, "")}</span>${!bare && !stack && html`<span>${c.label}</span>`}${beside && html`<span>${moves.title}</span>`}</div>`}
    <div class="rank-l" ref=${box}>${x.keys.map((k, i) => {
      const v = s.values[i], d = moves?.of[i];
      const move = moves && (empty(d) ? html`<em>${past && s.add && v > 0 ? "New" : "\u2013"}</em>` : html`<em class=${d ? ((d > 0) === (opts.good !== "down") ? "good" : "bad") : ""}>${d !== 0 && html`<${Icon} n=${d > 0 ? "arrowUp" : "arrowDown"} size=${12} />`}${grew(d)}</em>`);
      return html`<button type="button" key=${keyOf(k)} class=${cls("rank-r", act?.i === i && "on")} disabled=${!onPick} aria-label=${told(i)} onPointerMove=${(e) => at(e, i)} onPointerLeave=${() => setAct(null)} onFocus=${(e) => at(e, i)} onBlur=${() => setAct(null)} onClick=${(e) => onPick?.({ i, s, x: e.clientX, y: e.clientY })}>
        <span class="rank-n"><i style=${{ width: `${((v || 0) / top) * 100}%`, background: tint(hue), borderColor: hue }}></i><span title=${names[i]}>${tags[i]}</span>${stack && html`<b>${text(v)}${move}</b>`}</span>
        ${!bare && !stack && html`<b>${text(v)}${under && move}</b>`}
        ${beside && move}
      </button>`;
    })}</div>
    ${act && html`<${Tip} at=${act} title=${name(x.keys[act.i])} rows=${[{ color: hue, name: s.name, value: empty(s.values[act.i]) ? "\u2013" : show(s.values[act.i], c, f) }, ...(past && !model.moves ? since(past, act.i, s.values[act.i], c, f, opts.good) : model.moves && narrow && !empty(moves.of[act.i]) ? [{ name: moves.title, value: (moves.of[act.i] < 0 ? "\u2212" : "+") + grew(moves.of[act.i]) }] : [])]} />`}
  </div>`;
}

// Corong

/** Urutan tahap. Tegak kalau tempatnya cukup, mendatar kalau sempit atau tahapnya banyak. */
export function Funnel({ model, opts, onPick }) {
  const [box, { w, h }] = useSize();
  const [act, setAct] = useState(null);
  const s = model.series[0], c = opts.cols[s.ci], f = opts.formats?.[c.name] || {}, hue = color(s.slot);
  const steps = model.x.keys.map((k, i) => ({ k, i, v: s.values[i] || 0 })), n = steps.length;
  const top = Math.max(...steps.map((p) => p.v), 1e-12), first = steps[0]?.v || 0;
  const pc = (a, b) => (b ? num((a / b) * 100, { max: 1 }) + "%" : "\u2013");
  const name = (p) => (p.k === null ? "(empty)" : show(p.k, model.x.col));
  const pick = (p) => (e) => onPick?.({ i: p.i, s, x: e.clientX, y: e.clientY });
  const over = (i) => (e) => setAct({ i, x: e.clientX, y: e.clientY });
  /** Nama tahap di grafik tegak. Yang terakhir rata kanan kalau batangnya lebih sempit daripada namanya. */
  const under = (p, i, u) => {
    if (i < n - 1) return [i * 5 * u, clip(name(p), 5 * u - 8, BOLD), "start"];
    if (textWidth(name(p), BOLD) <= 3 * u) return [i * 5 * u, name(p), "start"];
    return [w, clip(name(p), w - (i - 1) * 5 * u - Math.min(textWidth(name(steps[i - 1]), BOLD), 5 * u - 8) - 10, BOLD), "end"];
  };
  const tip = act && html`<${Tip} at=${act} title=${name(steps[act.i])} rows=${[{ color: hue, name: s.name, value: show(steps[act.i].v, c, f) }, { name: "of first step", value: pc(steps[act.i].v, first) }, ...(act.i ? [{ name: "of previous step", value: pc(steps[act.i].v, steps[act.i - 1].v) }] : [])]} />`;
  const head = opts.head && n > 1 && first > 0 && steps[n - 1].v <= first && html`<${Headline} of=${{ big: pc(steps[n - 1].v, first), note: `made it from ${name(steps[0])} to ${name(steps[n - 1])}` }} />`;
  const u = w / (5 * n - 2), tall = n > 1 && n <= 8 && u * 5 >= 74 && h >= 150;
  // Tempat yang sempit atau pendek: batangnya di belakang tulisan, jadi semua tahap tetap terlihat.
  const each = (h - (n - 1) * 3) / Math.max(1, n), small = !tall && (w < 340 || each < 46), two = small && each >= 40 && w < 230, thin = small && each < 22;
  const tags = small ? clipAll(steps.map(name), two ? w - 20 : w - 24 - (w >= 230 ? 112 : 52), BOLD) : [];
  const H = h - 40, Y = (v) => 24 + (1 - v / top) * (H - 24);
  return html`${head}<div class=${cls("funnel", tall && "tall", small && "small")} ref=${box}>
    ${!w ? null : tall ? html`<svg width=${w} height=${h} role="img" aria-label=${steps.map((p) => `${name(p)} ${show(p.v, c, f)}, ${pc(p.v, first)}`).join("; ")}>
      ${steps.map((p, i) => i < n - 1 && html`<path key=${"s" + i} d=${`M${(i * 5 + 3) * u} ${Y(p.v)}L${(i * 5 + 5) * u} ${Y(steps[i + 1].v)}V${H}H${(i * 5 + 3) * u}Z`} style=${{ fill: tint(hue) }} />`)}
      ${steps.map((p, i) => { const x = i * 5 * u, y = Y(p.v), r = Math.min(4, H - y), [tx, t, side] = under(p, i, u); return html`<g key=${i} class=${cls(onPick && "pick", act?.i === i && "on")} onPointerMove=${over(i)} onPointerLeave=${() => setAct(null)} onClick=${pick(p)}>
        <rect x=${x} y="0" width=${5 * u} height=${h} fill="transparent" />
        ${H - y > 0.01 && html`<path class="batang" d=${`M${x} ${H}V${y + r}Q${x} ${y} ${x + r} ${y}H${x + 3 * u - r}Q${x + 3 * u} ${y} ${x + 3 * u} ${y + r}V${H}Z`} fill=${hue} />`}
        <text x=${x} y=${y - 7} class="step-v">${brief(p.v, c, f)}</text>
        <text x=${tx} y=${H + 18} text-anchor=${side} class="step-n">${t}</text><text x=${tx} y=${H + 35} text-anchor=${side}>${i ? pc(p.v, first) : "100%"}</text></g>`; })}
      <line x1="0" x2=${w} y1=${H + 0.5} y2=${H + 0.5} class="base" />
    </svg>` : small ? steps.map((p, i) => html`<button type="button" key=${i} disabled=${!onPick} title=${`${name(p)}: ${show(p.v, c, f)}`} aria-label=${`${name(p)}, ${show(p.v, c, f)}, ${pc(p.v, first)}`} class=${cls("slim", two && "two", thin && "thin", act?.i === i && "on")} onPointerMove=${over(i)} onPointerLeave=${() => setAct(null)} onClick=${pick(p)}>
      <i style=${{ width: `${(p.v / top) * 100}%`, background: tint(hue), borderColor: hue }}></i><b>${tags[i]}</b><span>${(two || w >= 230) && brief(p.v, c, f)}<small>${pc(p.v, first)}</small></span>
    </button>`) : steps.map((p, i) => html`<button type="button" key=${i} disabled=${!onPick} class=${act?.i === i ? "on" : ""} onPointerMove=${over(i)} onPointerLeave=${() => setAct(null)} onClick=${pick(p)}>
      <span class="funnel-n"><b>${name(p)}</b>${i > 0 && html`<small>${pc(p.v, steps[i - 1].v)} of previous step</small>`}</span>
      <span class="funnel-t"><i style=${{ width: `${(p.v / top) * 100}%`, background: hue }}></i></span>
      <span class="funnel-v"><b>${show(p.v, c, f)}</b><small>${pc(p.v, first)}</small></span>
    </button>`)}
    ${tip}
  </div>`;
}

// Peta panas

const RAMP = ["var(--r5)", "var(--r4)", "var(--r3)", "var(--r2)", "var(--r1)"];
const MANY = { rows: 60, cols: 62 };

/** Warna di antara dua tingkat ikut dicampur, supaya jaraknya tetap rata berapa pun banyaknya tingkat. */
const shade = (at) => { const i = Math.floor(at), rest = Math.round((at - i) * 100); return rest ? `color-mix(in srgb, ${RAMP[i + 1]} ${rest}%, ${RAMP[i]})` : RAMP[i]; };
/** Dua kelompok sebagai kisi kotak: makin tua warnanya, makin besar nilainya. pick: {row, col, val}. */
export function Heat({ res, pick, opts, onPick }) {
  const [all, { h: room }] = useSize();
  const [box, { w, h }] = useSize();
  const [slid, setSlid] = useState(0);
  const [act, setAct] = useState(null);
  const { cols, rows } = res, rc = cols[pick.row], cc = cols[pick.col], vc = cols[pick.val], f = opts.formats?.[vc.name] || {};
  const m = useMemo(() => {
    const axis = (i) => fillKeys(cols[i], [...new Map(rows.map((r) => [keyOf(r[i]), r[i]])).values()].sort(byValue));
    const ys = axis(pick.row), xs = axis(pick.col), at = new Map();
    for (const r of rows) if (r[pick.val] !== null) at.set(keyOf(r[pick.row]) + "\u0002" + keyOf(r[pick.col]), Number(r[pick.val]));
    const cells = [];
    ys.slice(0, MANY.rows).forEach((y, i) => xs.slice(0, MANY.cols).forEach((x, j) => { const v = at.get(keyOf(y) + "\u0002" + keyOf(x)); if (v !== undefined) cells.push({ i, j, v }); }));
    const vs = cells.map((o) => o.v), lo = Math.min(...vs), hi = Math.max(...vs), whole = vs.every(Number.isInteger);
    // Batas warnanya angka bulat supaya keterangannya enak dibaca, paling banyak lima tingkat.
    let cuts = [];
    for (let k = 6; k > 0 && hi > lo; k--) { cuts = niceScale(lo, hi, k, whole).ticks.filter((t) => t > lo && t <= hi); if (cuts.length <= 4) break; }
    return { ys, xs, cells, whole, cuts: cuts.slice(0, 4), best: peak(vs) };
  }, [res, pick.row, pick.col, pick.val]);
  const { cuts, cells } = m, ys = m.ys.slice(0, MANY.rows), xs = m.xs.slice(0, MANY.cols);
  const level = (v) => cuts.filter((t) => v >= t).length, ink = (l) => shade(cuts.length ? (l * 4) / cuts.length : 2);
  const name = (k, c) => (empty(k) ? "(empty)" : show(k, c, opts.formats?.[c.name]));
  const tag = (k, c) => (empty(k) ? "\u2013" : c.bucket === "day_of_week" || c.bucket === "month_of_year" ? name(k, c).slice(0, 3) : c.bucket === "hour_of_day" ? String(k).padStart(2, "0") : c.bucket && !c.bucket.includes("_of_") ? date(k, c.bucket, true) : name(k, c));
  const rowT = ys.map((k) => clip(tag(k, rc), Math.max(40, w * 0.3), SMALL)), left = Math.ceil(Math.max(0, ...rowT.map((t) => textWidth(t, SMALL)))) + 10;
  const colT = xs.map((k) => clip(tag(k, cc), 90, SMALL)), W = Math.max(w, left + xs.length * 13), H = Math.max(h, ys.length * 5);
  // Baris boleh setipis 5px. Namanya ditulis selang-seling kalau terlalu rapat, dan nama kolomnya selalu terlihat di bawah kisinya.
  const cw = (W - left) / xs.length, ch = Math.min(58, H / Math.max(1, ys.length)), skip = Math.ceil(13 / ch), need = Math.max(1, Math.ceil((Math.max(0, ...colT.map((t) => textWidth(t, SMALL))) + 6) / cw));
  const space = Math.min(cw, ch) < 13 ? 1.5 : 3, lit = act ? cells[act.k] : cells[m.best];
  const find = (e) => { const r = e.currentTarget.getBoundingClientRect(), j = Math.floor((e.clientX - r.left - left) / cw), i = Math.floor((e.clientY - r.top) / ch), k = cells.findIndex((o) => o.i === i && o.j === j); return k < 0 ? null : { k, x: e.clientX, y: e.clientY }; };
  const choose = (a) => { const o = a && cells[a.k]; if (o && onPick) onPick({ dims: [{ col: rc, value: ys[o.i] }, { col: cc, value: xs[o.j] }], metric: vc, value: o.v, x: a.x, y: a.y }); };
  const keys = (e) => {
    const d = { ArrowLeft: [0, -1], ArrowRight: [0, 1], ArrowUp: [-1, 0], ArrowDown: [1, 0] }[e.key], r = e.currentTarget.getBoundingClientRect();
    if (e.key === "Enter" && act) return choose(act);
    if (e.key === "Escape") return setAct(null);
    if (!d || !lit) return;
    e.preventDefault();
    for (let i = lit.i + d[0], j = lit.j + d[1]; i >= 0 && j >= 0 && i < ys.length && j < xs.length; i += d[0], j += d[1]) {
      const k = cells.findIndex((o) => o.i === i && o.j === j);
      if (k >= 0) return setAct({ k, x: r.left + left + (j + 0.5) * cw, y: r.top + i * ch });
    }
  };
  const say = (v) => brief(v, vc, f), one = m.whole && !f.style ? 1 : 0;
  const steps = cuts.length ? [`Under ${say(cuts[0])}`, ...cuts.slice(1).map((t, i) => `${say(cuts[i])} to ${say(t - (Math.abs(t) < 1000 ? one : 0))}`), `${say(cuts[cuts.length - 1])} and more`] : [];
  // Kalau tidak muat sebaris, keterangannya tinggal deretan warna dengan batas di kedua ujungnya.
  const key = steps.reduce((a, t) => a + textWidth(t, SMALL) + 30, textWidth(vc.label, SMALL)) <= w;
  const full = (o) => `${name(ys[o.i], rc)}, ${name(xs[o.j], cc)}`;
  return html`${opts.head && m.best >= 0 && html`<${Headline} of=${{ big: full(cells[m.best]), note: `${show(cells[m.best].v, vc, f)} ${small(vc.label)}, the highest` }} />`}
  <div class="heat" ref=${all}>
    <div class="heat-in" ref=${box} style=${{ maxHeight: `${ys.length * 58}px` }} onScroll=${(e) => setSlid(e.currentTarget.scrollLeft)}>${w > 40 && h > 10 && html`<svg width=${W} height=${ch * ys.length} role="img" tabindex="0" class=${cls("plot", onPick && "pickable")} aria-label=${`${vc.label} by ${rc.label} and ${cc.label}. Use the arrow keys to read the values.`}
        onPointerMove=${(e) => setAct(find(e))} onPointerLeave=${() => setAct(null)} onClick=${(e) => { const a = find(e); if (onPick) setAct(null); choose(a); }} onKeyDown=${keys} onBlur=${() => setAct(null)}>
      ${rowT.map((t, i) => (i % skip === 0 ? html`<text key=${"y" + i} x="0" y=${Math.max(9, Math.min(ch * ys.length - 1, (i + 0.5) * ch + 3))}>${t}</text>` : null))}
      ${cells.map((o, k) => html`<rect key=${k} x=${left + o.j * cw} y=${o.i * ch} width=${Math.max(1, cw - space)} height=${Math.max(1, ch - space)} rx=${Math.min(4, cw / 4, ch / 4)} fill=${ink(level(o.v))} />`)}
      ${lit && opts.spot !== false && html`<rect x=${left + lit.j * cw} y=${lit.i * ch} width=${Math.max(1, cw - space)} height=${Math.max(1, ch - space)} rx=${Math.min(4, ch / 4)} class="ring" style=${{ strokeWidth: ch < 13 ? 2 : 3 }} />`}
    </svg>`}</div>
    ${w > 40 && html`<svg width=${w} height="18" class="heat-x" aria-hidden="true">${colT.map((t, j) => (j % need === 0 ? html`<text key=${j} x=${Math.min(W - textWidth(t, SMALL) / 2, left + (j + 0.5) * cw - 1.5) - slid} y="13" text-anchor="middle">${t}</text>` : null))}</svg>`}
    ${steps.length > 0 && room >= 130 && html`<div class="heat-k">${key ? html`<span>${vc.label}</span>${steps.map((t, i) => html`<span><i class="box" style=${{ background: ink(i) }}></i>${t}</span>`)}` : html`<span class="heat-r" title=${steps.join(", ")}>${`<${say(cuts[0])}`}${steps.map((t, i) => html`<i class="box" style=${{ background: ink(i) }}></i>`)}${`${say(cuts[cuts.length - 1])}+`}</span>`}</div>`}
    ${(m.ys.length > MANY.rows || m.xs.length > MANY.cols) && html`<p class="chart-note">Showing the first ${num(ys.length)} of ${num(m.ys.length)} rows and ${num(xs.length)} of ${num(m.xs.length)} columns.</p>`}
    ${act && cells[act.k] && html`<${Tip} at=${act} title=${full(cells[act.k])} rows=${[{ color: ink(level(cells[act.k].v)), name: vc.label, value: show(cells[act.k].v, vc, f) }]} />`}
  </div>`;
}

// Aliran

const SIDE = 6;
/** Isi satu sisi, terbesar dulu. Yang ketujuh dan seterusnya digabung jadi satu. */
function sideOf(sums, name) {
  const all = [...sums.entries()].map(([key, o]) => ({ key, ...o, name: name(o.k) })).sort((a, b) => b.v - a.v);
  if (all.length <= SIDE) return all;
  const rest = all.slice(SIDE - 1);
  return [...all.slice(0, SIDE - 1), { key: "\u0001", rest: true, keys: new Set(rest.map((o) => o.key)), name: `Other (${rest.length})`, v: rest.reduce((a, o) => a + o.v, 0) }];
}

/** Dari mana ke mana: tebal pita sebanding dengan nilainya. pick: {x: kiri, by: kanan, ys}. */
export function Flow({ res, pick, opts, onPick }) {
  const [box, { w, h: room }] = useSize();
  const [act, setAct] = useState(null);
  const { cols, rows } = res, lc = cols[pick.x], rc = cols[pick.by], vc = cols[pick.ys[0]], f = opts.formats?.[vc.name] || {};
  const m = useMemo(() => {
    const L = new Map(), R = new Map();
    let total = 0;
    const add = (map, k, v) => { const id = keyOf(k), o = map.get(id) || { k, v: 0 }; o.v += v; map.set(id, o); };
    for (const r of rows) { const v = Math.max(0, Number(r[pick.ys[0]]) || 0); if (!v) continue; add(L, r[pick.x], v); add(R, r[pick.by], v); total += v; }
    const name = (c) => (k) => (empty(k) ? "(empty)" : show(k, c, opts.formats?.[c.name]));
    const left = sideOf(L, name(lc)), right = sideOf(R, name(rc)), links = new Map();
    const of = (list, k) => list.findIndex((o) => o.key === k || o.keys?.has(k));
    for (const r of rows) {
      const v = Math.max(0, Number(r[pick.ys[0]]) || 0);
      if (!v) continue;
      const a = of(left, keyOf(r[pick.x])), b = of(right, keyOf(r[pick.by])), id = a * 100 + b;
      links.set(id, { a, b, v: (links.get(id)?.v || 0) + v });
    }
    // Warna dibagi menurut urutan datanya, sama seperti grafik lain, supaya satu nama tidak ganti warna antar kartu.
    const turn = [...L.keys()];
    paint([...left].sort((a, b) => (a.rest ? 1 : b.rest ? -1 : turn.indexOf(a.key) - turn.indexOf(b.key))), opts.slots);
    return { left, right, total, links: [...links.values()].sort((p, q) => p.a - q.a || p.b - q.b) };
  }, [res, pick.x, pick.by, pick.ys[0], opts.formats, opts.paint]);
  const { left, right, total, links } = m, say = (o) => `${brief(o.v, vc, f)}, ${pct(o.v, total)}`;
  const span = (list) => Math.ceil(Math.min(w * 0.3, Math.max(0, ...list.map((o) => Math.max(textWidth(o.name, BOLD), textWidth(say(o), SMALL)))))) + 12;
  const lw = span(left), rw = span(right), x0 = lw + 8, x1 = Math.max(x0 + 20, w - rw - 8), most = Math.max(left.length, right.length), gap = most > 1 ? 14 : 0, h = Math.max(room, most * 22 + 12);
  const k = Math.max(0, h - 12 - gap * (most - 1)) / (total || 1);
  const stack = (list) => { let y = 6 + (h - 12 - total * k - gap * (list.length - 1)) / 2; return list.map((o) => { const n = { ...o, y, h: Math.max(1, o.v * k), at: y }; y += o.v * k + gap; return n; }); };
  const A = stack(left), B = stack(right), two = h / Math.max(most, 1) >= 34, tall = two ? 34 : 16;
  /** Nama digeser secukupnya supaya tidak saling menimpa saat pitanya tipis. */
  const spread = (list) => { const ys = list.map((o) => o.y + o.h / 2); for (let i = 1; i < ys.length; i++) ys[i] = Math.max(ys[i], ys[i - 1] + tall); let max = h - tall / 2; for (let i = ys.length - 1; i >= 0; i--) { ys[i] = Math.min(ys[i], max); max = ys[i] - tall; } return ys; };
  const ribbons = links.map((l) => { const a = A[l.a], b = B[l.b], t = l.v * k, y0 = a.at, y1 = b.at, c = (x1 - x0) * 0.48; a.at += t; b.at += t; return { ...l, d: `M${x0} ${y0}C${x0 + c} ${y0} ${x1 - c} ${y1} ${x1} ${y1}V${y1 + t}C${x1 - c} ${y1 + t} ${x0 + c} ${y0 + t} ${x0} ${y0 + t}Z` }; });
  const on = (l, i) => !act || (act.link !== undefined ? act.link === i : act.left !== undefined ? act.left === l.a : act.right === l.b);
  const best = links.reduce((b, l) => (left[l.a].rest || right[l.b].rest || (b && b.v >= l.v) ? b : l), null), path = (l) => `${left[l.a].name} to ${right[l.b].name}`;
  const dim = (o, c) => (o.rest ? null : { col: c, value: o.k });
  const go = (dims, v, e) => onPick && dims.every(Boolean) && onPick({ dims, metric: vc, value: v, x: e.clientX, y: e.clientY });
  const labels = (list, ys, side) => list.map((o, i) => {
    const x = side === "left" ? 0 : x1 + 18, max = (side === "left" ? lw : rw) - 8, i0 = { [side]: i };
    return html`<g key=${side + o.key} class=${cls(onPick && !o.rest && "pick")} onPointerMove=${(e) => setAct({ ...i0, x: e.clientX, y: e.clientY })} onPointerLeave=${() => setAct(null)} onClick=${(e) => go([dim(o, side === "left" ? lc : rc)], o.v, e)}>
      <rect x=${side === "left" ? 0 : x1} y=${Math.min(o.y, ys[i] - tall / 2)} width=${(side === "left" ? lw : rw) + 8} height=${Math.max(o.h, tall)} fill="transparent" />
      <rect x=${side === "left" ? lw : x1} y=${o.y} width="8" height=${o.h} rx="2" fill=${side === "left" ? color(o.slot) : "var(--c-rest)"} />
      <text x=${x} y=${ys[i] + (two ? -3 : 4)} class="node-n">${clip(o.name, max, BOLD)}</text>${two && html`<text x=${x} y=${ys[i] + 13}>${clip(say(o), max, SMALL)}</text>`}</g>`;
  });
  const now = act && (act.link !== undefined ? { t: path(links[act.link]), v: links[act.link].v, c: color(left[links[act.link].a].slot) } : act.left !== undefined ? { t: left[act.left].name, v: left[act.left].v, c: color(left[act.left].slot) } : { t: right[act.right].name, v: right[act.right].v, c: "var(--c-rest)" });
  return html`${opts.head && best && html`<${Headline} of=${{ big: path(best), note: `${pct(best.v, total)} of ${small(vc.label)}, the largest flow` }} />`}
  <div class="flow" ref=${box}>${w > 160 && room > 20 && links.length > 0 && html`<svg width=${w} height=${h} role="img" aria-label=${`${vc.label} from ${lc.label} to ${rc.label}. ${links.map((l) => `${path(l)} ${brief(l.v, vc, f)}`).join("; ")}`}>
      ${ribbons.map((l, i) => html`<path key=${i} d=${l.d} fill=${color(left[l.a].slot)} style=${{ opacity: act ? (on(l, i) ? 0.75 : 0.16) : 0.36 }} class=${cls(onPick && !left[l.a].rest && !right[l.b].rest && "pick")} onPointerMove=${(e) => setAct({ link: i, x: e.clientX, y: e.clientY })} onPointerLeave=${() => setAct(null)} onClick=${(e) => go([dim(left[l.a], lc), dim(right[l.b], rc)], l.v, e)} />`)}
      ${labels(A, spread(A), "left")}${labels(B, spread(B), "right")}
    </svg>`}
    ${!links.length && html`<p class="chart-note">Nothing to draw. A flow needs values above zero.</p>`}
    ${now && html`<${Tip} at=${act} title=${now.t} rows=${[{ color: now.c, name: vc.label, value: show(now.v, vc, f) }, { name: "of total", value: pct(now.v, total) }]} />`}
  </div>`;
}
