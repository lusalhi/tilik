//! Grafik Tilik jadi grafik PowerPoint: angka, warna, dan format yang sama, dalam bentuk yang bisa diubah di sana.
//! Jenis yang tidak dikenal PowerPoint, misalnya peta panas, tidak ditangani di sini dan ikut sebagai bentuk.
use crate::cells::slices;
use crate::data::Col;
use crate::format::{Fmt, axis, brief, date, num, number, prefs, running, show, show_n};
use crate::look::*;
use crate::model::{Axis, Chart, Model, Mood, Moves, Series, grew, key_of, peak, shift, straight, timely, together, verdict};
use crate::plot::{Scale, headline, most, nice};
use crate::sketch::{Op, Side, Sketch};
use crate::stage::{Skin, ZOOM};
use nsh_core::prelude::AdaptiveColor;
use serde_json::{Value, json};
use std::rc::Rc;

/// Warna sebagai teks, dengan kepekatannya.
pub fn ink(c: AdaptiveColor) -> String {
    let c = c.light.to_rgb();
    let [r, g, b, a] = [c.r, c.g, c.b, c.a].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8);
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

fn quoted(s: &str) -> String {
    if s.is_empty() { String::new() } else { format!("\"{}\"", s.replace('"', "")) }
}
/// Bagian-bagian sebuah angka yang sudah ditulis: awalan, banyaknya desimal, berapa kali dibagi seribu, persen atau bukan, dan akhiran.
/// pre: awalan yang diatur pengguna. Isinya boleh angka, misalnya "Q1 ", jadi angkanya dicari sesudahnya.
fn parts(t: &str, v: f64, pre: &str) -> Option<(String, usize, usize, bool, String)> {
    let t = t.trim_start_matches(['\u{2212}', '-']);
    let skip = if t.starts_with(pre) { pre.len() } else { 0 };
    let from = skip + t[skip..].find(|c: char| c.is_ascii_digit())?;
    let len = t[from..].find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').unwrap_or(t.len() - from);
    let (group, point) = if prefs().indonesian { ('.', ',') } else { (',', '.') };
    let digits = t[from..from + len].trim_end_matches([group, point]);
    let end = from + digits.len();
    let dec = digits.split_once(point).map_or(0, |d| d.1.len());
    let n: f64 = digits.replace(group, "").replace(point, ".").parse().ok()?;
    let rest = &t[end..];
    let by = if n == 0.0 || v == 0.0 { if rest.starts_with('%') { -2.0 } else { 0.0 } } else { (v.abs() / n).log10() };
    let pct = rest.starts_with('%') && by < -1.0;
    // Minusnya ditulis Excel sendiri.
    Some((t[..from].trim_end_matches(['\u{2212}', '-']).into(), dec, if pct { 0 } else { (by / 3.0).round().max(0.0) as usize }, pct, if pct { rest[1..].into() } else { rest.into() }))
}
/// Format Excel yang menulis angka itu persis seperti di Tilik.
fn code(t: &str, v: f64, f: &Fmt) -> String {
    code_with(t, v, f, None)
}
fn code_with(t: &str, v: f64, f: &Fmt, least: Option<usize>) -> String {
    let Some((pre, dec, k, pct, post)) = parts(t, v, &f.prefix) else { return "General".into() };
    let dec = least.map_or(dec, |l| dec.max(l));
    let point = if dec > 0 { format!(".{}", "0".repeat(dec)) } else { String::new() };
    format!("{}#,##0{point}{}{}{}", quoted(&pre), ",".repeat(k), if pct { "%" } else { "" }, quoted(&post))
}
/// Satu format untuk semua angka sumbu.
fn axis_code(ticks: &[f64], f: &Fmt, say: impl Fn(f64) -> String) -> String {
    let Some(top) = ticks.iter().copied().filter(|v| *v != 0.0).max_by(|a, b| a.abs().total_cmp(&b.abs())) else { return "General".into() };
    let dec = ticks.iter().filter_map(|v| parts(&say(*v), *v, &f.prefix)).map(|p| p.1).max();
    let c = code_with(&say(top), top, f, dec);
    format!("{c};-{c};{}", quoted(&say(0.0)))
}
/// Format untuk angka lengkap di lembar datanya.
fn full_code(s: &[Option<f64>], c: &Col, f: &Fmt) -> String {
    let say = |v: f64| show(&Value::from(v), c, f);
    let dec = s.iter().flatten().filter_map(|v| parts(&say(*v), *v, &f.prefix)).map(|p| p.1).max();
    s.iter().flatten().copied().max_by(|a, b| a.abs().total_cmp(&b.abs())).map_or("General".into(), |v| code_with(&say(v), v, f, dec))
}

/// Warna untuk satu grafik.
struct Dye<'a>(&'a Skin);
impl Dye<'_> {
    fn of(&self, c: AdaptiveColor) -> String {
        ink(self.0.dye(c, false))
    }
    fn faint(&self, c: AdaptiveColor, by: f32) -> String {
        ink(fade(self.0.dye(c, false), by, by))
    }
    fn base(&self, form: &str) -> Value {
        json!({ "form": form, "size": 11.0 * ZOOM, "ink": self.of(INK), "sub": self.of(INK2), "line": self.of(LINE2), "page": self.of(TILE) })
    }
}

fn frame(x: f64, y: f64, w: f64, h: f64) -> Value {
    json!({ "x": x, "y": y, "w": w, "h": h })
}
fn with(mut a: Value, b: Value) -> Value {
    if let (Some(a), Value::Object(b)) = (a.as_object_mut(), b) {
        a.extend(b);
    }
    a
}
/// Coretan sebagai isi slide.
pub fn drawing(g: &Sketch, name: &str, alt: &str, x: f64, y: f64, w: f64, h: f64) -> Value {
    with(frame(x, y, w, h), json!({ "t": "draw", "name": name, "alt": alt, "ops": strokes(g) }))
}
/// Coretan sebagai daftar perintah.
pub fn strokes(g: &Sketch) -> Vec<Value> {
    g.ops.iter().map(|op| match op {
        Op::Fill { d, color } => json!({ "k": "fill", "d": d, "c": ink(*color) }),
        Op::Stroke { d, color, width, dash, round } => json!({ "k": "stroke", "d": d, "c": ink(*color), "w": width, "dash": dash, "round": round }),
        Op::Text { s, x, y, weight, size, color, side, halo } => {
            let w = wide(s, *weight, *size);
            let (left, a) = match side {
                Side::Left => (*x, 0),
                Side::Middle => (x - w / 2.0, 1),
                Side::Right => (x - w, 2),
            };
            json!({ "k": "text", "s": s, "x": left, "y": y, "w": w, "a": a, "b": weight, "z": size, "c": ink(*color), "font": SANS, "halo": halo.map(ink) })
        }
        Op::Tight { s, x, y, size, gap, color } => json!({ "k": "text", "s": s, "x": x, "y": y, "w": crate::sketch::tight_wide(s, *size, *gap), "b": 700, "z": size, "c": ink(*color), "font": SANS, "gap": gap * size }),
        Op::Word { s, x, y, font, color } => {
            // Ditulis Type::css, jadi bentuknya selalu "500 20.00px 'Nama'", dengan "italic " di depannya kalau miring.
            let upright = font.strip_prefix("italic ");
            let mut p = upright.unwrap_or(font).splitn(3, ' ');
            let weight: u16 = p.next().and_then(|v| v.parse().ok()).unwrap_or(500);
            let size: f64 = p.next().and_then(|v| v.trim_end_matches("px").parse().ok()).unwrap_or(20.0);
            json!({ "k": "text", "s": s, "x": x, "y": y, "b": weight, "i": upright.is_some(), "z": size, "c": ink(*color), "font": p.next().unwrap_or_default().trim_matches('\'') })
        }
        Op::Turn { x, y, angle } => json!({ "k": "turn", "x": x, "y": y, "a": angle }),
        Op::Grow { x, y, by } => json!({ "k": "grow", "x": x, "y": y, "by": by }),
        Op::Clip { x, y, w, h } => json!({ "k": "clip", "x": x, "y": y, "w": w, "h": h }),
        Op::Cut { d } => json!({ "k": "cut", "d": d }),
        Op::Blend { d, from, to, area: (x, y, w, h) } => json!({ "k": "blend", "d": d, "a": ink(*from), "b": ink(*to), "area": [x, y, w, h] }),
        Op::Image { id, x, y, w, h } => json!({ "k": "image", "id": id, "x": x, "y": y, "w": w, "h": h }),
        Op::Dim { by } => json!({ "k": "dim", "by": by }),
        Op::Lift => json!({ "k": "lift" }),
        Op::Back => json!({ "k": "back" }),
    }).collect()
}

/// Nama tiap titik di sumbu mendatarnya.
fn names(x: &Axis, c: &Chart) -> Vec<String> {
    x.keys.iter().map(|k| match (x.col.unit(), k.as_str()) {
        (Some(_), Some(s)) => date(s, x.col.unit(), false),
        _ => c.opts.name(k, &x.col),
    }).collect()
}
/// Grafik ini bisa jadi grafik PowerPoint.
pub fn native(c: &Chart) -> bool {
    let Some(m) = &c.model else { return false };
    !c.res.rows.is_empty() && crate::model::blocked(&c.opts.kind, &c.res).is_none() && matches!(c.opts.kind.as_str(), "line" | "area" | "bar" | "combo" | "row" | "pie" | "scatter") && !m.series.is_empty() && (c.opts.kind == "scatter" || !m.x.keys.is_empty())
        // Lingkaran hanya bisa membagi angka yang lebih dari nol.
        && (c.opts.kind != "pie" || m.series[0].values.iter().flatten().any(|v| *v > 0.0))
}

/// Isi slide untuk satu grafik, diukur dari sudut kiri atasnya. Kosong kalau jenisnya tidak ada di PowerPoint.
pub fn graph(c: &Rc<Chart>, w: f64, h: f64, skin: &Skin, alt: &str) -> Option<Vec<Value>> {
    let m = c.model.as_ref().filter(|_| native(c))?;
    let mut out = Vec::new();
    let (mut top, mut low) = (0.0, h);
    let mut words = |g: Sketch, y: f64, tall: f64| {
        let mut all = Sketch::default();
        all.ops.push(Op::Grow { x: 0.0, y: 0.0, by: ZOOM });
        all.ops.extend(g.ops);
        all.ops.push(Op::Back);
        skin.over(&mut all);
        out.push(drawing(&all, "Text", "", 0.0, y, w, tall));
    };
    let mut notes: Vec<String> = Vec::new();
    if m.hidden > 0 {
        let more = if m.hidden == 1 { "1 other is".to_string() } else { format!("{} others are", num(m.hidden as f64, 0, 0)) };
        notes.push(format!("Only the {} largest series are drawn, {more} in the table.", m.series.len()));
    }
    let kind = c.opts.kind.as_str();
    // Baris yang tidak muat tidak ikut, seperti daftar yang tergulung di layar.
    let fits = ((h - top) / (19.0 * ZOOM)).floor().max(3.0) as usize;
    if kind == "row" && m.x.keys.len() > fits {
        notes.push(format!("{fits} of {} rows.", num(m.x.keys.len() as f64, 0, 0)));
    }
    if let Some(m) = moves(m).filter(|_| kind == "row" && c.opts.labels != "none") {
        notes.push(format!("\u{25b2} and \u{25bc} show {}.", if m.title.starts_with("vs ") { format!("the change {}", m.title) } else { m.title }));
    }
    if !notes.is_empty() {
        let mut g = Sketch::default();
        let tall = crate::steps::note(&mut g, &notes.join(" "), w / ZOOM, 60.0) * ZOOM;
        low -= tall;
        words(g, h - 60.0 * ZOOM, 60.0 * ZOOM);
    }
    if let Some(s) = c.say.as_ref().filter(|_| h / ZOOM > 200.0) {
        let (g, tall) = headline(s, w / ZOOM, c.opts.down);
        top = (tall + 10.0) * ZOOM;
        words(g, 0.0, top);
    }
    let (y, h) = (top, (low - top).max(40.0));
    let d = Dye(skin);
    let put = |out: &mut Vec<Value>, y: f64, h: f64, g: Value| out.push(with(frame(0.0, y, w, h), json!({ "t": "chart", "alt": alt, "graph": g })));
    match kind {
        "row" => put(&mut out, y, h, side(c, m, w, &d, fits)),
        "scatter" => put(&mut out, y, h, dots(c, m, w, h, &d)),
        "pie" => {
            let (g, text) = pie(c, m, w, h, skin)?;
            put(&mut out, y, h, g);
            out.push(drawing(&text, "Total", "", 0.0, y, w, h));
        }
        // Dua ukuran yang satuannya beda jadi dua grafik yang sumbunya sejajar.
        "combo" if !together(&c.res, c.pick.ys[0], c.pick.ys[1]) => {
            let part = |s: &[Series]| Rc::new(Model { series: s.to_vec(), x: m.x.clone(), ..Model::default() });
            let line = m.x.ordered;
            let half = (h - 12.0) / 2.0;
            for (k, one) in [part(&m.series[..1]), part(&m.series[1..])].iter().enumerate() {
                let g = up(c, one, w, half, &d, if k == 1 && line { "line" } else { "bar" }, "none", true);
                put(&mut out, y + k as f64 * (half + 12.0), half, g);
            }
        }
        _ => put(&mut out, y, h, up(c, m, w, h, &d, kind, if matches!(kind, "line" | "combo") { "none" } else { &c.opts.stack }, false)),
    }
    Some(out)
}

/// Batang tegak, garis, dan area. panel: salah satu dari dua grafik yang sejajar.
fn up(c: &Rc<Chart>, m: &Model, w: f64, h: f64, d: &Dye, kind: &str, stack: &str, panel: bool) -> Value {
    let (o, x, all) = (&c.opts, &m.x, &m.series);
    let (vw, vh, n) = (w / ZOOM, h / ZOOM, x.keys.len());
    let stack = if matches!(stack, "" | "none") { "" } else { stack };
    let (combo, bars) = (kind == "combo", matches!(kind, "bar" | "combo"));
    let main = &all[0];
    let (mc, mf) = (&c.res.cols[main.ci], o.fmt(&c.res.cols[main.ci]));
    let part = x.keys.iter().position(|k| running(k, x.col.unit()));
    let past = m.past.as_ref().filter(|p| !combo && !panel && all.len() == 1 && p.how != "step" && stack.is_empty() && p.values.iter().any(Option::is_some));
    let sums: Vec<Option<f64>> = (0..n).map(|i| all.iter().any(|s| s.values[i].is_some()).then(|| all.iter().filter_map(|s| s.values[i]).sum())).collect();

    // Garis tren dan sasaran jadi deret sendiri, karena angkanya dihitung Tilik.
    let mut lines: Vec<(String, AdaptiveColor, Vec<Option<f64>>, bool)> = Vec::new();
    if o.trendline && timely(&x.col) && stack != "full" {
        let stop = part.unwrap_or(n);
        let one = [("Trend".to_string(), &sums, None)];
        let each: Vec<(String, &Vec<Option<f64>>, Option<usize>)> = all.iter().map(|s| ("Trend".into(), &s.values, s.slot)).collect();
        for (name, vs, slot) in if stack.is_empty() && all.len() > 1 { each } else { one.into() } {
            let pts: Vec<(f64, f64)> = vs[..stop].iter().enumerate().filter_map(|(i, v)| v.map(|v| (i as f64, v))).collect();
            if let (Some((a, b)), Some(from), Some(to)) = (straight(&pts), pts.first(), pts.last()) {
                let vals = (0..n).map(|i| i as f64).map(|i| (i >= from.0 && i <= to.0).then_some(a + b * i)).collect();
                lines.push((name, slot.map_or(INK, |s| series(Some(s))), vals, true));
            }
        }
    }
    let goal = o.goal.as_ref().filter(|_| stack != "full" && !panel);
    if let Some((v, name)) = goal {
        lines.push((if name.is_empty() { "Target".into() } else { name.clone() }, INK2, vec![Some(*v); n], true));
    }

    let (lo, hi) = {
        let piles = |f: fn(f64) -> bool| (0..n).map(|i| all.iter().filter_map(|s| s.values[i]).filter(|v| f(*v)).sum::<f64>()).collect::<Vec<_>>();
        let seen: Vec<f64> = if stack.is_empty() { all.iter().flat_map(|s| &s.values).flatten().copied().collect() } else { piles(|v| v >= 0.0).into_iter().chain(piles(|v| v < 0.0)).collect() };
        let more = past.iter().flat_map(|p| p.values.iter().flatten().copied()).chain(lines.iter().flat_map(|l| l.2.iter().flatten().copied()));
        seen.into_iter().chain(more).fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| (a.0.min(v), a.1.max(v)))
    };
    let (mut lo, mut hi) = if lo.is_finite() { (lo, hi) } else { (0.0, 1.0) };
    if kind != "line" || o.zero || lo >= 0.0 && lo < hi * 0.6 || hi <= 0.0 && hi > lo * 0.6 {
        (lo, hi) = (lo.min(0.0), hi.max(0.0));
    }
    let whole = all.iter().flat_map(|s| &s.values).flatten().all(|v| v.fract() == 0.0);
    let scale = if stack == "full" { nice(0.0, 1.0, 4.0, false) } else { nice(lo, hi, (vh / 52.0).floor().clamp(3.0, 6.0), whole) };
    let far = scale.lo.abs().max(scale.hi.abs());
    let said = axis(far, mc, mf);
    let y_code = if stack == "full" { "0%".into() } else { axis_code(&scale.ticks, mf, &said) };
    let left = if o.lines { most(scale.ticks.iter().map(|v| wide(&said(*v), 500, 11.0))) + 12.0 } else { 0.0 };
    let band = (vw - left - 10.0).max(10.0) / n.max(1) as f64;

    // Batang tertinggi disorot dan angkanya ditulis, seperti di Tilik.
    let spot = kind == "bar" && all.len() == 1 && x.col.bin_width.is_none() && !panel && o.spot && past.is_none() && n > 2;
    let lit = if spot { peak(&main.values) } else { None };
    let glow = if main.slot == Some(1) { SERIES[0] } else { SPOT };
    let note = |v: f64, size: f64, c: &Col, f: &Fmt| {
        let t = brief(v, c, f, 1);
        (wide(&t, 600, 11.0) <= size + 8.0).then(|| code(&t, v, f))
    };
    let group = if stack.is_empty() { all.len().max(1) as f64 } else { 1.0 };
    let mut out: Vec<Value> = Vec::new();
    let mut over: Vec<Value> = Vec::new();
    if let Some(p) = past {
        let mut name = p.name.clone();
        name[..1].make_ascii_uppercase();
        let form = if bars { "bar" } else { "line" };
        out.push(json!({ "name": name, "form": form, "c": d.of(if bars { GHOST_BAR } else { GHOST }), "w": 1.75 * ZOOM, "v": p.values, "code": full_code(&p.values, mc, mf) }));
    }
    for (k, s) in all.iter().enumerate() {
        let form = match kind {
            "combo" if k > 0 => "line",
            "combo" | "bar" => "bar",
            k => k,
        };
        let (col, f, hue) = (&c.res.cols[s.ci], o.fmt(&c.res.cols[s.ci]), series(s.slot));
        let mut spots: Vec<Value> = Vec::new();
        for i in 0..n {
            let mut one = json!({ "i": i });
            let now = part == Some(i);
            match form {
                "bar" if lit == Some(i) => one["c"] = json!(if now { d.faint(glow, 0.5) } else { d.of(glow) }),
                "bar" if now => one["c"] = json!(d.faint(hue, 0.5)),
                // Ruas menuju satuan waktu yang masih berjalan digambar putus-putus.
                "line" if now && i + 1 == n && n > 1 => one["dash"] = json!(true),
                _ => {}
            }
            if let Some(v) = s.values[i].filter(|_| stack.is_empty() && form != "area") {
                if o.values {
                    one["code"] = json!(note(v, if form == "bar" { band * 0.8 / group.min(band) } else { band }, col, f));
                } else if lit == Some(i) && vh >= 130.0 && o.labels != "none" {
                    one["code"] = json!(code(&brief(v, mc, mf, 1), v, mf));
                }
            }
            if one.as_object().is_some_and(|m| m.iter().any(|(k, v)| k != "i" && !v.is_null())) {
                spots.push(one);
            }
        }
        // Area tunggal samar dengan garis di atasnya. Yang bertumpuk lebih pekat supaya batasnya terlihat.
        let color = match form {
            "area" if stack.is_empty() || all.len() < 2 => d.faint(hue, 0.13),
            "area" => d.faint(hue, 0.82),
            _ => d.of(hue),
        };
        let at = out.len();
        if form == "area" {
            // Yang tampil di keterangan warna garisnya, bukan bidangnya yang samar.
            over.push(json!({ "name": s.name, "form": "line", "c": d.of(hue), "w": 2.0 * ZOOM, "v": s.values, "of": at, "hush": !stack.is_empty() }));
        }
        out.push(json!({ "name": s.name, "form": form, "c": color, "w": 2.0 * ZOOM, "v": s.values, "code": full_code(&s.values, col, f), "spots": spots, "hush": form == "area" && stack.is_empty() }));
    }
    if stack.is_empty() {
        out.append(&mut over);
    }
    if o.values && stack == "stack" {
        let spots: Vec<Value> = sums.iter().enumerate().filter_map(|(i, v)| Some(json!({ "i": i, "code": note((*v)?, band, mc, mf)? }))).collect();
        out.push(json!({ "name": "Total", "form": "line", "c": d.of(INK), "w": 0, "v": sums, "code": full_code(&sums, mc, mf), "spots": spots, "hush": true }));
    }
    let ends: Vec<String> = lines.iter().map(|(name, _, vals, _)| match vals.first().copied().flatten().filter(|v| goal.is_some_and(|g| g.0 == *v)) {
        Some(v) => format!("{name}\n{}", brief(v, mc, mf, 1)),
        None => name.clone(),
    }).collect();
    let end_wide = most(ends.iter().flat_map(|t| t.split('\n')).map(|t| wide(t, 700, 11.0))) + 10.0;

    let cats = names(x, c);
    let long = most(cats.iter().map(|t| wide(t, 500, 11.0)));
    let word = most(cats.iter().flat_map(|t| t.split(' ')).map(|t| wide(t, 500, 11.0)));
    let time = x.col.is_time() || x.col.bin_width.is_some();
    let skip = if time { ((long + 12.0) / band).ceil().max(1.0) as usize } else { 1 };
    let (slant, legend) = (!time && word > band, o.legend && (all.len() > 1 || past.is_some()));
    // Nama garis tren dan sasaran ditulis di sebelah kanan ujungnya, jadi grafiknya disempitkan selebar nama itu.
    let beside = !ends.is_empty() && !slant && end_wide < vw * 0.3 && vh > 110.0;
    let area = beside.then(|| {
        // Nama bulan bisa ditulis miring, jadi butuh tempat lebih tinggi.
        let (x, y, low) = (left + 6.0, if legend { 28.0 } else { 9.0 }, if time && long > band { 24.0 + long * 0.55 } else { 24.0 });
        [x / vw, y / vh, (vw - x - end_wide) / vw, (vh - y - low) / vh]
    });
    for ((name, hue, vals, dash), say) in lines.into_iter().zip(ends) {
        let spots: Vec<Value> = vals.iter().rposition(Option::is_some).map(|i| json!({ "i": i, "say": say, "ink": d.of(INK2) })).into_iter().collect();
        out.push(json!({ "name": name, "form": "line", "c": d.of(hue), "w": 1.6 * ZOOM, "dash": dash, "v": vals, "code": full_code(&vals, mc, mf), "spots": spots, "hush": true, "pos": if beside { "r" } else { "" } }));
    }
    let thick = (vw * 0.032).clamp(24.0, 46.0);
    let slot = if x.col.bin_width.is_some() { band - 2.0 } else { (band * 0.78).min(group * thick + (group - 1.0) * 2.0) };
    let bar = ((slot - (group - 1.0) * 2.0) / group).max(1.0);
    let step = scale.ticks.windows(2).next().map(|t| t[1] - t[0]);
    let title = if panel { all.iter().map(|s| s.name.clone()).collect::<Vec<_>>().join(", ") } else { String::new() };
    with(d.base("up"), json!({
        "cats": cats, "label": x.col.label, "series": out, "stack": stack, "lines": o.lines, "span": o.missing == "line",
        "legend": legend, "skip": skip, "slant": time || slant, "area": area, "gap": (band - slot) / bar * 100.0,
        "y": { "lo": scale.lo, "hi": scale.hi, "step": step, "code": y_code, "hide": !o.lines, "title": title },
    }))
}

/// Perubahan tiap batangnya, dan dibandingkan dengan apa.
fn moves(m: &Model) -> Option<Moves> {
    let past = || m.past.as_ref().map(|p| Moves { title: format!("vs {}", p.lean), of: m.series[0].values.iter().zip(&p.values).map(|(a, b)| shift(*a, *b)).collect() });
    m.moves.clone().or_else(past).filter(|_| m.series.len() == 1)
}
/// Batang mendatar, termasuk peringkat.
fn side(c: &Rc<Chart>, m: &Model, w: f64, d: &Dye, fits: usize) -> Value {
    let (o, x, all) = (&c.opts, &m.x, &m.series);
    let n = x.keys.len().min(fits);
    let main = &all[0];
    let (col, f) = (&c.res.cols[main.ci], o.fmt(&c.res.cols[main.ci]));
    let full = o.stack == "full";
    let sums: Vec<f64> = (0..n).map(|i| all.iter().filter_map(|s| s.values[i]).sum()).collect();
    let abs: Vec<f64> = (0..n).map(|i| all.iter().filter_map(|s| s.values[i]).map(f64::abs).sum()).collect();
    let moves = moves(m);
    let text = |i: usize| if o.exact { show_n(Some(sums[i]), col, f) } else { brief(sums[i], col, f, 1) };
    let quiet = full || o.labels == "none";
    // Perubahannya ditulis di sebelah angkanya.
    let moved = |i: usize| moves.as_ref().and_then(|m| m.of[i]).map(|p| (format!("   {} {}", if p < 0.0 { '\u{25bc}' } else { '\u{25b2}' }, grew(p)), p));
    let label = |i: usize| match moved(i) {
        Some((more, p)) => json!({ "i": i, "say": text(i), "more": more, "tone": ink(d.0.dye(match verdict(Some(p), o.down) {
            Mood::Good => GOOD,
            Mood::Bad => DANGER,
            Mood::Flat => INK2,
        }, true)) }),
        None => json!({ "i": i, "code": code(&text(i), sums[i], f) }),
    };
    let single = all.len() == 1 && !full;
    let mut out: Vec<Value> = all.iter().map(|s| {
        let (col, f) = (&c.res.cols[s.ci], o.fmt(&c.res.cols[s.ci]));
        let spots: Vec<Value> = if single && !quiet { (0..n).filter(|i| s.values[*i].is_some()).map(label).collect() } else { Vec::new() };
        json!({ "name": s.name, "form": "bar", "c": d.of(series(s.slot)), "v": s.values[..n], "code": full_code(&s.values[..n], col, f), "spots": spots })
    }).collect();
    if !single && !quiet {
        let spots: Vec<Value> = (0..n).map(|i| json!({ "i": i, "say": text(i) })).collect();
        // Deret kosong yang hanya membawa jumlahnya. Namanya kosong, supaya tidak tampak di keterangan warnanya.
        out.push(json!({ "name": " ", "form": "bar", "c": "#00000000", "v": vec![0.0; n], "spots": spots, "pos": "inBase" }));
    }
    let cats = names(x, c)[..n].to_vec();
    let tail = if quiet { 0.0 } else { most((0..n).map(|i| wide(&(text(i) + &moved(i).map(|m| m.0).unwrap_or_default()), 700, 11.0))) + 10.0 };
    let all_room = w / ZOOM - 14.0 - most(cats.iter().map(|t| wide(t, 500, 11.0))).min(w / ZOOM * 0.4);
    let (mut lo, mut hi) = if full { (0.0, 1.0) } else { (sums.iter().copied().fold(0.0, f64::min), most(if single { &sums } else { &abs }.iter().copied()).max(0.0)) };
    if !full {
        // Sumbunya dilebihkan selebar angka di ujung batangnya, supaya angkanya tidak keluar atau menimpa nama.
        hi = if hi - lo > 0.0 { hi } else { 1.0 };
        let left = if lo < 0.0 { tail } else { 0.0 };
        let unit = (hi - lo) / (all_room - tail - left).max(all_room * 0.25);
        (lo, hi) = (lo - left * unit, hi + tail * unit);
    }
    with(d.base("side"), json!({
        "cats": cats, "label": x.col.label, "series": out, "stack": if full { "full" } else if all.len() > 1 { "stack" } else { "" },
        "legend": o.legend && all.len() > 1, "gap": 61.0, "skip": 1,
        "y": { "lo": lo, "hi": hi, "hide": true },
    }))
}

/// Lingkaran, dan jumlahnya yang ditulis di tengahnya.
fn pie(c: &Rc<Chart>, m: &Model, w: f64, h: f64, skin: &Skin) -> Option<(Value, Sketch)> {
    let (all, total) = slices(c, m, 7);
    if all.is_empty() {
        return None;
    }
    let d = Dye(skin);
    let (s, n) = (&m.series[0], all.len());
    let (col, f) = (&c.res.cols[s.ci], c.opts.fmt(&c.res.cols[s.ci]));
    let row = 11.0 * ZOOM * 1.75;
    let long = most(all.iter().map(|p| wide(&p.name, 500, 11.0 * ZOOM))) + 44.0;
    let beside = w > h * 1.25;
    let ring = if beside { (w * 0.48).min(h) } else { w.min((h - n as f64 * row - 14.0).max(h * 0.45)) } - 8.0;
    let list = if beside { long.min(w - ring - 26.0).max(60.0) } else { long.min(w) };
    let tall = (n as f64 * row).min(if beside { h } else { h - ring - 14.0 });
    let (x, y, lx, ly) = if beside {
        let x = ((w - ring - 26.0 - list) / 2.0).max(0.0);
        (x, (h - ring) / 2.0, x + ring + 26.0, (h - tall) / 2.0)
    } else {
        ((w - ring) / 2.0, 4.0, (w - list) / 2.0, ring + 14.0)
    };
    let spots: Vec<Value> = all.iter().enumerate().map(|(i, p)| {
        let told = p.v / total >= 0.05 && ring > 130.0;
        let on = if p.rest { CARD } else { on_series(p.slot) };
        json!({ "i": i, "c": d.of(series(p.slot)), "code": told.then_some("0%"), "ink": ink(skin.dye(on, true)) })
    }).collect();
    let vals: Vec<Option<f64>> = all.iter().map(|p| Some(p.v)).collect();
    let part = |x: f64, y: f64, a: f64, b: f64| [x / w, y / h, a / w, b / h];
    let g = with(d.base("pie"), json!({
        "cats": all.iter().map(|p| &p.name).collect::<Vec<_>>(), "label": m.x.col.label, "legend": true, "area": part(x, y, ring, ring), "key": part(lx, ly, list, tall),
        "series": [{ "name": s.name, "form": "pie", "c": d.of(series(s.slot)), "v": vals, "code": full_code(&vals, col, f), "spots": spots }],
    }));
    let mut t = Sketch::default();
    let sum = brief(total, col, f, 1);
    let size = (ring * 0.13).min(40.0 * ZOOM).min(ring * 0.5 / (wide(&sum, 700, 17.0) / 17.0));
    if size >= 11.0 {
        let (cx, cy) = (x + ring / 2.0, y + ring / 2.0);
        let two = ring > 150.0;
        t.text(&sum, cx, cy + size * if two { 0.04 } else { 0.35 }, 700, size, INK, Side::Middle);
        if two {
            t.text("total", cx, cy + size * 0.04 + 24.0, 500, 16.0, INK2, Side::Middle);
        }
    }
    skin.over(&mut t);
    Some((g, t))
}

/// Sebaran titik.
fn dots(c: &Rc<Chart>, m: &Model, w: f64, h: f64, d: &Dye) -> Value {
    let (cols, x, y, by) = (&c.res.cols, c.pick.x.unwrap_or(0), c.pick.ys[0], c.pick.by);
    let mut sets: Vec<(Vec<f64>, Vec<f64>)> = vec![Default::default(); m.series.len()];
    for r in &c.res.rows {
        if let (Some(a), Some(b)) = (number(&r[x]), number(&r[y])) {
            let key = by.map(|b| key_of(&r[b])).unwrap_or_default();
            let k = m.series.iter().position(|s| s.key == key).unwrap_or(m.series.len() - 1);
            sets[k].0.push(a);
            sets[k].1.push(b);
        }
    }
    let span = |v: Vec<f64>| -> (f64, f64) {
        let (lo, hi) = v.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| (a.0.min(*v), a.1.max(*v)));
        if v.is_empty() { (0.0, 1.0) } else if lo >= 0.0 && lo < hi * 0.4 { (0.0, hi) } else { (lo, hi) }
    };
    let (a, b) = (span(sets.iter().flat_map(|s| s.0.clone()).collect()), span(sets.iter().flat_map(|s| s.1.clone()).collect()));
    let (sx, sy) = (nice(a.0, a.1, (w / ZOOM / 110.0).floor().max(2.0), false), nice(b.0, b.1, (h / ZOOM / 56.0).floor().max(2.0), false));
    let axis_of = |s: &Scale, i: usize| {
        let code = axis_code(&s.ticks, c.opts.fmt(&cols[i]), axis(s.lo.abs().max(s.hi.abs()), &cols[i], c.opts.fmt(&cols[i])));
        json!({ "lo": s.lo, "hi": s.hi, "step": s.ticks.windows(2).next().map(|t| t[1] - t[0]), "code": code, "title": cols[i].label })
    };
    let many = c.res.rows.len() > 600;
    let all: Vec<Value> = m.series.iter().zip(&sets).map(|(s, p)| {
        let v: Vec<Option<f64>> = p.1.iter().map(|v| Some(*v)).collect();
        json!({ "name": if s.name.is_empty() { &cols[y].label } else { &s.name }, "form": "dots", "c": d.faint(series(s.slot), if many { 0.45 } else { 0.72 }), "at": p.0, "v": v, "code": full_code(&v, &cols[y], c.opts.fmt(&cols[y])) })
    }).collect();
    with(d.base("dots"), json!({ "series": all, "legend": c.opts.legend && m.series.len() > 1, "x": axis_of(&sx, x), "y": axis_of(&sy, y), "lines": true }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{Card, Res};
    use crate::deck::Dress;
    use crate::model::chart;

    fn made(cols: Value, rows: Value, viz: Value) -> Rc<Chart> {
        crate::format::set_prefs("2026-12-24 10:00:00", &Default::default());
        let res: Rc<Res> = Rc::new(serde_json::from_value(json!({ "cols": cols, "rows": rows })).unwrap());
        Rc::new(chart(res, &Card { viz, ask: json!({ "query": { "aggs": [{ "fn": "sum" }] } }), ..Card::default() }, "slide"))
    }
    fn city(viz: Value) -> Rc<Chart> {
        made(json!([{ "name": "c", "label": "City", "ty": "text", "role": "dim" }, { "name": "n", "label": "Orders", "ty": "int", "role": "metric" }]), json!([["Solo", 4], ["Bali", 9], ["Medan", 2]]), viz)
    }
    fn monthly(viz: Value) -> Rc<Chart> {
        let rows: Vec<Value> = (0..12).map(|i| json!([format!("2026-{:02}-01", i + 1), match i {
            4 => 1_900_000,
            11 => 400_000,
            _ => 1_000_000 + i * 50_000,
        }])).collect();
        made(json!([{ "name": "m", "label": "Month", "ty": "date", "role": "dim", "bucket": "month" }, { "name": "n", "label": "Revenue", "ty": "int", "role": "metric" }]), json!(rows), viz)
    }
    fn split(viz: Value) -> Rc<Chart> {
        made(json!([{ "name": "c", "label": "City", "ty": "text", "role": "dim" }, { "name": "k", "label": "Kind", "ty": "text", "role": "dim" }, { "name": "n", "label": "Orders", "ty": "int", "role": "metric" }]),
            json!([["Solo", "Tea", 4], ["Solo", "Milk", 6], ["Bali", "Tea", 1], ["Bali", "Milk", 2]]), viz)
    }
    fn sent(c: &Rc<Chart>) -> Vec<Value> {
        graph(c, 600.0, 300.0, &Skin::new(&Dress::tilik("nila").theme.over("bg"), ""), "Sales").unwrap()
    }
    fn only(c: &Rc<Chart>) -> Value {
        sent(c).into_iter().find(|i| i["t"] == "chart").unwrap()["graph"].clone()
    }

    #[test]
    fn numbers_keep_their_look_in_excel() {
        let code = |t: &str, v: f64| code(t, v, &Fmt::default());
        assert_eq!(code("Rp 125.1M", 125_121_500.0), "\"Rp \"#,##0.0,,\"M\"");
        assert_eq!(code("12.4%", 0.124), "#,##0.0%");
        assert_eq!(code("1,175", 1175.0), "#,##0");
        assert_eq!(code("\u{2212}80.25", -80.25), "#,##0.00");
        assert_eq!(code("Rp 1.31B", 1.31e9), "\"Rp \"#,##0.00,,,\"B\"");
        assert_eq!(code("-", 3.0), "General");
        // Nilai yang memang sudah persen tidak dikali seratus lagi.
        assert_eq!(code("12%", 12.0), "#,##0\"%\"");
        assert_eq!(axis_code(&[0.0, 500_000.0, 1_000_000.0, 1_500_000.0], &Fmt::default(), |v| if v == 0.0 { "0".into() } else { format!("{}M", v / 1e6) }), "#,##0.0,,\"M\";-#,##0.0,,\"M\";\"0\"");
        // Awalan yang diatur pengguna boleh berisi angka.
        let own = Fmt { prefix: "Q1 ".into(), suffix: " m2".into(), ..Fmt::default() };
        assert_eq!(super::code("Q1 1,234 m2", 1234.0, &own), "\"Q1 \"#,##0\" m2\"");
        assert_eq!(super::code("Q1 \u{2212}1,234 m2", -1234.0, &own), "\"Q1 \"#,##0\" m2\"");
        // Desimalnya dilihat dari semua angka, bukan hanya yang di awal.
        let mut many = vec![Some(1000.0); 80];
        many.push(Some(999.25));
        assert_eq!(full_code(&many, &Col { ty: "float".into(), ..Col::default() }, &Fmt::default()), "#,##0.00");
    }
    #[test]
    fn a_pie_without_anything_to_share_is_not_promised_as_a_chart() {
        let made = |a: i64, b: i64| made(json!([{ "name": "c", "label": "City", "ty": "text", "role": "dim" }, { "name": "n", "label": "Orders", "ty": "int", "role": "metric" }]), json!([["Solo", a], ["Bali", b]]), json!({ "type": "pie" }));
        for (c, on) in [(made(4, 9), true), (made(0, -3), false)] {
            assert_eq!((native(&c), graph(&c, 600.0, 300.0, &Skin::new(&Dress::tilik("nila").theme.over("bg"), ""), "").is_some()), (on, on));
        }
    }
    #[test]
    fn each_series_writes_its_values_its_own_way() {
        let cols = json!([{ "name": "c", "label": "City", "ty": "text", "role": "dim" }, { "name": "a", "label": "Orders", "ty": "int", "role": "metric" }, { "name": "b", "label": "Returned", "ty": "int", "role": "metric" }]);
        let g = only(&made(cols, json!([["Solo", 40, 4], ["Bali", 90, 9]]), json!({ "type": "bar", "head": false, "values": true, "stack": "none", "formats": { "b": { "suffix": " pcs" } } })));
        let code = |k: usize| g["series"][k]["spots"][0]["code"].as_str().unwrap_or_default().to_string();
        assert_eq!((code(0).as_str(), code(1).as_str()), ("#,##0", "#,##0\" pcs\""), "{g}");
    }
    #[test]
    fn dots_can_go_without_their_legend() {
        let dots = |viz: Value| only(&made(json!([{ "name": "a", "label": "Price", "ty": "int", "role": "metric" }, { "name": "b", "label": "Sold", "ty": "int", "role": "metric" }, { "name": "k", "label": "Kind", "ty": "text", "role": "dim" }]), json!([[1, 4, "Tea"], [2, 9, "Milk"], [3, 2, "Tea"]]), viz));
        assert_eq!(dots(json!({ "type": "scatter", "head": false, "by": "k" }))["legend"], true);
        assert_eq!(dots(json!({ "type": "scatter", "head": false, "by": "k", "legend": false }))["legend"], false);
    }

    #[test]
    fn the_highest_bar_is_marked_and_the_running_month_is_faint() {
        let g = only(&monthly(json!({ "type": "bar", "head": false })));
        let spots = g["series"][0]["spots"].as_array().unwrap().clone();
        assert_eq!(spots.iter().map(|s| s["i"].as_u64().unwrap()).collect::<Vec<_>>(), [4, 11]);
        assert!(spots[0]["code"].is_string() && spots[0]["c"] != g["series"][0]["c"]);
        assert!(spots[1]["c"].as_str().unwrap().ends_with("80"));
        assert_eq!((g["form"].as_str(), g["y"]["lo"].as_f64(), g["cats"].as_array().unwrap().len()), (Some("up"), Some(0.0), 12));
        assert_eq!(g["cats"][0], "Jan 2026");
        // Di grafik garis, ruas menuju bulan yang belum selesai putus-putus.
        let g = only(&monthly(json!({ "type": "line", "head": false })));
        assert_eq!(g["series"][0]["spots"], json!([{ "i": 11, "dash": true }]));
    }

    #[test]
    fn a_target_becomes_a_line_with_its_name_beside_it() {
        let g = only(&monthly(json!({ "type": "line", "head": false, "goal": { "value": 1_200_000, "label": "Plan" } })));
        let all = g["series"].as_array().unwrap();
        let goal = all.last().unwrap();
        assert_eq!((goal["dash"].as_bool(), goal["hush"].as_bool(), goal["pos"].as_str()), (Some(true), Some(true), Some("r")));
        assert!(goal["spots"][0]["say"].as_str().unwrap().contains('\n') && goal["v"].as_array().unwrap().iter().all(|v| v == 1_200_000.0));
        let area: Vec<f64> = g["area"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert!(area[0] + area[2] < 0.97 && area[1] + area[3] < 1.0, "{area:?}");
    }

    #[test]
    fn stacked_rows_carry_their_totals_in_a_hidden_series() {
        let g = only(&split(json!({ "type": "row", "head": false, "stack": "stack" })));
        let all = g["series"].as_array().unwrap();
        assert_eq!((g["stack"].as_str(), all.len()), (Some("stack"), 3));
        assert_eq!((all[2]["name"].as_str(), all[2]["c"].as_str()), (Some(" "), Some("#00000000")));
        assert_eq!(all[2]["spots"].as_array().unwrap().iter().map(|s| s["say"].as_str().unwrap()).collect::<Vec<_>>(), ["10", "3"]);
        // Sampai seratus persen: jumlahnya tidak bermakna lagi.
        let g = only(&split(json!({ "type": "row", "head": false, "stack": "full" })));
        assert_eq!((g["series"].as_array().unwrap().len(), g["y"]["hi"].as_f64()), (2, Some(1.0)));
    }

    #[test]
    fn a_ring_has_its_total_in_the_middle() {
        let all = sent(&city(json!({ "type": "pie", "head": false })));
        let g = all.iter().find(|i| i["t"] == "chart").unwrap();
        assert_eq!((g["alt"].as_str(), g["graph"]["cats"][0].as_str()), (Some("Sales"), Some("Solo")));
        let colors: Vec<&Value> = g["graph"]["series"][0]["spots"].as_array().unwrap().iter().map(|s| &s["c"]).collect();
        assert!(colors[0] != colors[1] && colors[1] != colors[2]);
        let words: Vec<&str> = all.iter().filter(|i| i["t"] == "draw").flat_map(|i| i["ops"].as_array().unwrap()).filter_map(|o| o["s"].as_str()).collect();
        assert_eq!(words, ["15", "total"]);
    }

    #[test]
    fn only_kinds_that_powerpoint_knows_are_native() {
        assert!(["bar", "line", "area", "row", "pie"].iter().all(|k| native(&city(json!({ "type": k })))));
        assert!(!["share", "fall", "funnel", "table"].iter().any(|k| native(&city(json!({ "type": k })))));
        assert!(graph(&city(json!({ "type": "funnel" })), 600.0, 300.0, &Skin::new(&Dress::tilik("nila").theme.over("bg"), ""), "").is_none());
    }
}
