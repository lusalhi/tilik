//! Grafik bersumbu (batang, garis, area, dan gabungannya) serta bagian yang dipakai semua grafik.
use crate::data::Col;
use crate::format::{Fmt, axis, brief, date, num, pieces, running, show, show_n, stamp};
use crate::look::*;
use crate::maps::{Pan, Zoom};
use crate::model::*;
use crate::sketch::{Op, Side, Sketch, round, through, tight_wide};
use nsh_core::prelude::AdaptiveColor;
use serde_json::Value;
use std::collections::HashSet;
use std::rc::Rc;

/// Bagian grafik yang sedang ditunjuk.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Act {
    pub i: usize,
    pub s: Option<usize>,
    pub on: On,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum On {
    Mark,
    Legend,
    Left,
    Right,
}
impl Act {
    pub fn mark(i: usize, s: Option<usize>) -> Act {
        Act { i, s, on: On::Mark }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TipRow {
    pub color: Option<AdaptiveColor>,
    pub value: String,
    pub name: String,
    pub on: bool,
    /// Isinya sebuah perubahan: arah panahnya dan apakah itu kabar baik.
    pub mood: Option<(f64, Mood)>,
}
impl TipRow {
    pub fn new(color: Option<AdaptiveColor>, value: impl Into<String>, name: impl Into<String>) -> TipRow {
        TipRow { color, value: value.into(), name: name.into(), ..TipRow::default() }
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tip {
    pub title: String,
    pub rows: Vec<TipRow>,
    pub foot: String,
}
/// Nilai di balik bagian yang ditunjuk. Dipakai saat bagian itu diklik.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dot {
    /// Nomor kolom kelompoknya, dan isinya.
    pub dims: Vec<(usize, Value)>,
    /// Nomor kolom ukurannya, dan nilainya.
    pub metric: Option<(usize, Option<f64>)>,
}
impl Dot {
    /// Satu titik di sumbu, dan deretnya kalau yang ditunjuk memang satu deret.
    pub fn at(c: &Chart, m: &Model, i: usize, s: Option<&Series>) -> Option<Dot> {
        let mut dims = vec![(c.pick.x?, m.x.keys.get(i)?.clone())];
        if let (Some(by), Some(raw)) = (c.pick.by, s.and_then(|s| s.raw.clone())) {
            dims.push((by, raw));
        }
        Some(Dot { dims, metric: s.map(|s| (s.ci, s.values.get(i).copied().flatten())) })
    }
    /// Satu baris hasil.
    pub fn row(c: &Chart, r: usize, metric: Option<usize>) -> Dot {
        let r = &c.res.rows[r];
        Dot { dims: c.pick.dims.iter().map(|&i| (i, r[i].clone())).collect(), metric: metric.map(|i| (i, crate::format::number(&r[i]))) }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub act: Act,
    pub tip: Option<Tip>,
    pub dot: Option<Dot>,
    /// Deret yang disembunyikan atau ditampilkan lagi kalau bagian ini diklik.
    pub toggle: Option<String>,
}
pub type Find = Rc<dyn Fn(f64, f64) -> Option<Hit>>;
pub type Off = HashSet<String>;

/// Satu bagian gambar. `tall` lebih besar dari `h` berarti isinya bisa digulir.
#[derive(Default)]
pub struct Part {
    pub y: f64,
    pub h: f64,
    pub tall: f64,
    pub sketch: Sketch,
    pub find: Option<Find>,
    /// Isinya peta yang bisa digeser dan diperbesar.
    pub pan: Option<Pan>,
}

/// Gambar satu grafik di tempat selebar w dan setinggi h. zoom: perbesaran peta kalau berbeda dari yang disimpan.
pub fn draw(c: &Rc<Chart>, w: f64, h: f64, act: Option<Act>, off: &Off, zoom: Option<Zoom>) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut top = 0.0;
    // Deret yang tidak ikut digambar disebut di bawah grafiknya.
    let (left, some) = c.model.as_ref().map_or((0, 0), |m| (m.hidden, m.series.len()));
    let mut foot = Sketch::default();
    let full = h;
    let h = if left > 0 {
        let more = if left == 1 { "1 other is".to_string() } else { format!("{} others are", num(left as f64, 0, 0)) };
        h - crate::steps::note(&mut foot, &format!("Only the {some} largest series are drawn, {more} in the table."), w, h)
    } else {
        h
    };
    // Kartu yang pendek tidak menulis angka utama, supaya gambarnya tetap dapat tempat.
    let mut say = |of: &Say, parts: &mut Vec<Part>| {
        if h <= 200.0 {
            return;
        }
        let (sketch, tall) = headline(of, w, c.opts.down);
        parts.push(Part { h: tall, tall, sketch, ..Part::default() });
        top = tall + 10.0;
    };
    if let Some(s) = &c.say {
        say(s, &mut parts);
    }
    let body = |top: f64| (h - top).max(0.0);
    let one = |top: f64, (sketch, find): (Sketch, Option<Find>)| vec![Part { y: top, h: body(top), tall: body(top), sketch, find, ..Part::default() }];
    let kind = c.opts.kind.as_str();
    let more = match (kind, &c.model) {
        ("heat", _) => {
            let grid = crate::cells::Cells::new(c);
            if let (true, Some(s)) = (c.opts.head, grid.say(c)) {
                say(&s, &mut parts);
            }
            grid.draw(c, w, body(top), act)
        }
        ("map", _) => match &c.map {
            Some(map) => {
                if let (true, Some(s)) = (c.opts.head, map.say(c)) {
                    say(&s, &mut parts);
                }
                map.draw(c, w, body(top), act, zoom)
            }
            None => Vec::new(),
        },
        ("flow", _) => {
            let flow = crate::cells::Streams::new(c);
            if let (true, Some(s)) = (c.opts.head, flow.say(c)) {
                say(&s, &mut parts);
            }
            flow.draw(c, w, body(top), act)
        }
        ("funnel", Some(m)) => {
            if let Some(s) = crate::rows::funnel_say(c, m).filter(|_| c.opts.head) {
                say(&s, &mut parts);
            }
            crate::rows::funnel(c, m, w, body(top), act)
        }
        ("row", Some(m)) if m.series.len() == 1 && c.opts.stack != "full" && m.series[0].values.iter().flatten().all(|v| *v >= 0.0) => crate::rows::ranking(c, m, w, h, act),
        ("row", Some(m)) => crate::rows::bars(c, m, w, h, act, off),
        ("waterfall", Some(m)) => {
            let falls = crate::steps::Falls::new(c, m);
            if let (true, Some(s)) = (c.opts.head, falls.say(c, m)) {
                say(&s, &mut parts);
            }
            one(top, falls.draw(c, m, w, body(top), act))
        }
        ("box", _) => {
            let sets = crate::steps::Boxes::new(c);
            if let (true, Some(s)) = (c.opts.head, sets.say(c)) {
                say(&s, &mut parts);
            }
            one(top, sets.draw(c, w, body(top), act))
        }
        ("scatter", Some(m)) => one(top, crate::steps::scatter(c, m, w, body(top), act)),
        ("share", Some(m)) => one(top, crate::cells::share(c, m, w, body(top), act)),
        ("pie", Some(m)) => one(top, crate::cells::pie(c, m, w, body(top), act)),
        ("combo", Some(m)) if !together(&c.res, c.pick.ys[0], c.pick.ys[1]) => one(top, twin_panels(c, m, w, h, act)),
        ("line" | "area" | "bar" | "combo", Some(m)) => {
            let spec = Spec { kind, stack: if matches!(kind, "line" | "combo") { "none" } else { &c.opts.stack }, ..Spec::default() };
            let (sketch, find, _) = cartesian(c, m, &spec, w, body(top), act, off);
            one(top, (sketch, find))
        }
        _ => Vec::new(),
    };
    // Yang ini letaknya dihitung dari bawah angka utama, yang lain sudah dari atas kartu.
    let below = if matches!(kind, "heat" | "map" | "flow" | "funnel" | "row") { top } else { 0.0 };
    parts.extend(more.into_iter().map(|p| Part { y: p.y + below, ..p }));
    if left > 0 {
        parts.insert(0, Part { h: full, tall: full, sketch: foot, ..Part::default() });
    }
    parts
}

/// Angka utama, perubahannya, dan keterangannya. Yang tidak muat sebaris turun ke bawah.
pub fn headline(of: &Say, w: f64, down: bool) -> (Sketch, f64) {
    let mut s = Sketch::default();
    let big = clip(&of.big, w + 12.0, 700, 24.0);
    s.tight(&big, 0.0, base(0.0, 30.0, 24.0), 24.0, -0.02, INK);
    let (mut x, mut y, mut line, mut tall) = (tight_wide(&big, 24.0, -0.02) + 9.0, 0.0, 30.0, 30.0);
    let mut fit = |need: f64, own: f64| {
        if x + need > w && x > 0.0 {
            y += line;
            (x, line) = (0.0, own);
            tall = y + own;
        }
        let at = (x, y + (line - own) / 2.0);
        x += need + 9.0;
        at
    };
    if let Some(pc) = of.pc {
        let t = grew(pc);
        let (px, py) = fit(pill_wide(&t, true, 1.0), 22.0);
        pill(&mut s, px, py, pc, verdict(Some(pc), down), &t, 1.0);
    }
    let long = wide(&of.note, 450, 13.0);
    let (nx, ny) = fit(long.min(w), 20.0);
    let lines = if long > w { wrap(&of.note, w, 2, 450, 13.0) } else { vec![of.note.clone()] };
    for (i, t) in lines.iter().enumerate() {
        s.text(t, nx, base(ny + i as f64 * 20.0, 20.0, 13.0), 450, 13.0, INK2, Side::Left);
    }
    (s, tall + (lines.len() - 1) as f64 * 20.0)
}

pub fn mood_colors(m: Mood) -> (AdaptiveColor, AdaptiveColor) {
    match m {
        Mood::Good => (GOOD_WASH, GOOD),
        Mood::Bad => (DANGER_WASH, DANGER),
        Mood::Flat => (WASH, INK2),
    }
}
pub fn pill_wide(t: &str, arrow: bool, z: f64) -> f64 {
    wide(t, 700, 13.0 * z) + if arrow { 27.0 * z } else { 14.0 * z }
}
/// Perubahan sebagai label kecil. Hasilnya lebar labelnya.
pub fn pill(s: &mut Sketch, x: f64, y: f64, diff: f64, mood: Mood, t: &str, z: f64) -> f64 {
    let (wash, ink) = mood_colors(mood);
    let (w, h) = (pill_wide(t, diff != 0.0, z), 22.0 * z);
    s.rect(x, y, w, h, 6.0, wash);
    let mut at = x + 7.0 * z;
    if diff != 0.0 {
        arrow(s, x + 5.0 * z, y + (h - 12.0 * z) / 2.0, 12.0 * z, diff > 0.0, ink);
        at = x + 20.0 * z;
    }
    s.text(t, at, base(y, h, 13.0 * z), 700, 13.0 * z, ink, Side::Left);
    w
}
/// Panah naik atau turun, sebesar kotak `size`.
pub fn arrow(s: &mut Sketch, x: f64, y: f64, size: f64, up: bool, color: AdaptiveColor) {
    let k = size / 24.0;
    let p = |a: f64, b: f64| (x + a * k, y + if up { b } else { 24.0 - b } * k);
    s.stroke(through(&[p(5.0, 12.0), p(12.0, 5.0), p(19.0, 12.0)]) + &through(&[p(12.0, 19.0), p(12.0, 5.0)]), color, 2.6 * k);
}

/// Baris keterangan tentang masa sebelumnya: nilainya dan perubahannya.
pub fn since(past: &Past, i: usize, now: Option<f64>, c: &Col, f: &Fmt, down: bool) -> Vec<TipRow> {
    let old = past.values.get(i).copied().flatten();
    let mut rows = vec![TipRow::new(Some(GHOST), show_n(old, c, f), past.of.get(i).cloned().unwrap_or_default())];
    if let Some(pc) = shift(now, old) {
        rows.push(TipRow { mood: Some((pc, verdict(Some(pc), down))), ..TipRow::new(None, grew(pc), "change") });
    }
    rows
}

/// Satu nama di keterangan warna.
pub struct Chip {
    pub key: String,
    pub name: String,
    pub color: AdaptiveColor,
    pub line: bool,
}
impl Chip {
    pub fn of(s: &Series, line: bool) -> Chip {
        Chip { key: s.key.clone(), name: s.name.clone(), color: series(s.slot), line }
    }
}
/// Keterangan warna. Barisnya dibatasi menurut tinggi grafiknya supaya gambarnya tetap dapat tempat; sisanya disingkat jadi "+3".
/// room: tinggi grafik seluruhnya. Hasil terakhirnya tinggi yang dipakai.
pub fn legend(chips: &[Chip], lines: Option<usize>, w: f64, room: f64, trend: bool, off: Option<&Off>, act: Option<Act>) -> Option<(Sketch, Find, f64)> {
    let lines = lines.unwrap_or(if room < 100.0 { 0 } else if room < 240.0 { 1 } else if room < 420.0 { 2 } else { 3 });
    if lines == 0 {
        return None;
    }
    let tight = w < 200.0;
    let (size, pad, inner, gap, out, high) = if tight { (12.0, 4.0, 5.0, 2.0, 4.0, 22.0) } else { (12.5, 8.0, 7.0, 4.0, 7.0, 22.75) };
    let (all, extra) = (w + out + gap, if trend { 64.0 } else { 0.0 });
    let mark = |c: &Chip| if c.line && !tight { 14.0 } else { 10.0 };
    let need = |c: &Chip, t: &str| (pad * 2.0 + mark(c) + inner + wide(t, 550, size)).min(w);
    // Berapa nama yang muat kalau baris terakhirnya menyisakan tempat sebesar keep.
    let pack = |keep: f64, tags: &[String]| {
        let (mut row, mut used) = (1, 0.0);
        for (i, c) in chips.iter().enumerate() {
            let n = need(c, &tags[i]) + gap;
            if used > 0.0 && used + n + if row == lines { keep } else { 0.0 } > all {
                (row, used) = (row + 1, 0.0);
            }
            if row > lines {
                return i;
            }
            used += n;
        }
        if used + extra > all && row == lines { chips.len() - 1 } else { chips.len() }
    };
    let mut tags: Vec<String> = chips.iter().map(|c| c.name.clone()).collect();
    let mut n = pack(0.0, &tags);
    if n < chips.len() {
        tags = tail(&tags);
        n = pack(0.0, &tags);
        if n < chips.len() {
            n = pack(if tight { 26.0 } else { 40.0 } + extra, &tags).max(1);
        }
    }
    let (mut s, mut zones) = (Sketch::default(), Vec::new());
    let (mut x, mut y) = (-out, 0.0);
    let mut spot = |need: f64| {
        if x > -out && x + need > w {
            (x, y) = (-out, y + high + 2.0);
        }
        let at = (x, y);
        x += need + gap;
        at
    };
    let lit = |i: usize| act.is_some_and(|a| a.on == On::Legend && a.i == i);
    for (i, c) in chips.iter().enumerate().take(n) {
        let need = need(c, &tags[i]);
        let (x, y) = spot(need);
        let gone = off.is_some_and(|o| o.contains(&c.key));
        let pale = |c: AdaptiveColor| if gone { fade(c, 0.42, 0.42) } else { c };
        if off.is_some() && lit(i) {
            s.rect(x, y, need, high, 6.0, WASH);
        }
        let mid = y + high / 2.0;
        match c.line {
            true => s.rect(x + pad, mid - 1.5, mark(c), 3.0, 3.0, pale(c.color)),
            false => s.rect(x + pad, mid - 5.0, 10.0, 10.0, 3.0, pale(c.color)),
        }
        let at = x + pad + mark(c) + inner;
        let t = clip(&tags[i], need - pad * 2.0 - mark(c) - inner + 0.5, 550, size);
        s.text(&t, at, base(y, high, size), 550, size, pale(INK), Side::Left);
        if gone {
            s.line(at, mid + 0.5, at + wide(&t, 550, size), mid + 0.5, pale(INK));
        }
        zones.push((x, y, need, i));
    }
    if trend {
        let (x, y) = spot(pad * 2.0 + 25.0 + wide("Trend", 550, size));
        s.dash(through(&[(x + pad, y + high / 2.0), (x + pad + 18.0, y + high / 2.0)]), INK2, 2.0, &[5.0, 3.0]);
        s.text("Trend", x + pad + 25.0, base(y, high, size), 550, size, INK, Side::Left);
    }
    if n < chips.len() {
        let t = format!("+{}", chips.len() - n);
        let need = pad * 2.0 + wide(&t, 550, size);
        let (x, y) = spot(need);
        s.text(&t, x + pad, base(y, high, size), 550, size, INK2, Side::Left);
        zones.push((x, y, need, n));
    }
    let rest = Tip { rows: chips[n..].iter().map(|c| TipRow::new(Some(c.color), "", &c.name)).collect(), ..Tip::default() };
    let keys: Vec<String> = chips[..n].iter().map(|c| c.key.clone()).collect();
    let can = off.is_some();
    let find: Find = Rc::new(move |px, py| {
        let (.., i) = *zones.iter().find(|(x, y, w, _)| px >= *x && px < x + w && py >= *y && py < y + high)?;
        let act = Act { i, s: None, on: On::Legend };
        match keys.get(i) {
            Some(k) => can.then(|| Hit { act, tip: None, dot: None, toggle: Some(k.clone()) }),
            None => Some(Hit { act, tip: Some(rest.clone()), dot: None, toggle: None }),
        }
    });
    Some((s, find, y + high))
}
/// Gabungkan dua pencari yang bertumpuk: yang kedua mulai di `top`.
pub fn stack_find(a: Option<Find>, b: Option<Find>, top: f64) -> Option<Find> {
    Some(Rc::new(move |x, y| if y < top { a.as_ref()?(x, y) } else { b.as_ref()?(x, y - top) }))
}

/// Batas dan garis sumbu dengan angka bulat. whole: isinya hitungan utuh, jadi tidak ada garis 0,5.
pub struct Scale {
    pub lo: f64,
    pub hi: f64,
    pub ticks: Vec<f64>,
}
pub fn nice(lo: f64, hi: f64, want: f64, whole: bool) -> Scale {
    let hi = if hi > lo { hi } else { lo + if lo == 0.0 { 1.0 } else { lo.abs() * 0.2 } };
    let raw = (hi - lo) / want.max(1.0);
    let mag = 10f64.powf(raw.log10().floor());
    let mut step = [1.0, 2.0, 2.5, 5.0, 10.0].map(|s| s * mag).into_iter().find(|s| *s >= raw * 0.999).unwrap_or(10.0 * mag);
    if whole && step % 1.0 != 0.0 {
        step = step.ceil();
    }
    let (a, b) = ((lo / step + 1e-9).floor() * step, (hi / step - 1e-9).ceil() * step);
    let ticks = (0..=((b - a) / step).round() as usize).map(|i| format!("{:.11e}", a + i as f64 * step).parse().unwrap_or(0.0));
    Scale { lo: a, hi: b, ticks: ticks.collect() }
}

pub fn w11(t: &str) -> f64 {
    wide(t, 500, 11.0)
}
pub fn cap11(t: &str) -> f64 {
    wide(t, 600, 11.0)
}
pub fn most(it: impl Iterator<Item = f64>) -> f64 {
    it.fold(0.0, f64::max)
}

/// Untuk bulan atau minggu yang belum selesai.
pub const LIVE: &str = "Still in progress, so this number is not final";

pub type Label = Option<(String, String)>;
/// Label sumbu waktu dua tingkat: rincian di atas, tahun atau tanggal di bawah saat berganti.
fn time_label(k: &Value, unit: &str) -> (String, String) {
    let Some(p) = k.as_str().and_then(pieces) else { return ("(empty)".into(), String::new()) };
    let day = format!("{} {}", p.d, crate::format::MONTHS[p.m as usize - 1]);
    match unit {
        "year" => (p.y.to_string(), String::new()),
        "quarter" => (format!("Q{}", (p.m + 2) / 3), p.y.to_string()),
        "month" => (crate::format::MONTHS[p.m as usize - 1].into(), p.y.to_string()),
        "hour" | "minute" => (format!("{:02}:{:02}", p.h, p.i), day),
        _ => (day, p.y.to_string()),
    }
}
fn time_ticks(keys: &[Value], unit: &str, gap: f64) -> Vec<Label> {
    let labels: Vec<_> = keys.iter().map(|k| time_label(k, unit)).collect();
    let need = (((most(labels.iter().map(|l| w11(&l.0).max(w11(&l.1)))) + 12.0) / gap).ceil() as i64).max(1);
    let at = |k: &Value| k.as_str().and_then(pieces);
    let mut ok: Vec<bool> = match unit {
        "month" if need > 1 => {
            let k = [2, 3, 4, 6, 12, 24, 60, 120].into_iter().find(|n| *n >= need).unwrap_or(need);
            keys.iter().map(|s| at(s).is_some_and(|p| (p.y * 12 + p.m - 1) % k == 0)).collect()
        }
        "quarter" if need > 1 => {
            let k = if need <= 2 { 2 } else { (need + 3) / 4 * 4 };
            keys.iter().map(|s| at(s).is_some_and(|p| (p.y * 4 + (p.m - 1) / 3) % k == 0)).collect()
        }
        _ => Vec::new(),
    };
    if !ok.contains(&true) {
        ok = (0..keys.len()).map(|i| i as i64 % need == 0).collect();
    }
    let mut last = None;
    labels.into_iter().zip(ok).map(|(l, ok)| ok.then(|| {
        let sub = if last.as_ref() == Some(&l.1) { String::new() } else { l.1.clone() };
        last = Some(l.1);
        (l.0, sub)
    })).collect()
}
#[derive(Default)]
pub struct Tags {
    pub items: Vec<Label>,
    pub h: f64,
    pub tilt: bool,
    pub edge: bool,
}
pub struct Room {
    pub h: f64,
    pub left: f64,
    pub band: f64,
    pub pad: f64,
    pub part: f64,
}
pub fn tags_of(x: &Axis, o: &Opts, r: Room) -> Tags {
    let (n, one) = (x.keys.len(), |s: &String| Some((s.clone(), String::new())));
    let every = |t: &[String], need: usize| t.iter().enumerate().map(|(i, s)| if i % need == 0 { one(s) } else { None }).collect::<Vec<_>>();
    if x.col.unit().is_some() || x.col.bucket.is_none() && x.col.is_time() {
        let mut t = time_ticks(&x.keys, x.col.unit().unwrap_or("day"), r.band);
        if r.h < 110.0 {
            t.iter_mut().flatten().for_each(|l| l.1.clear());
            return Tags { items: t, h: 20.0, ..Tags::default() };
        }
        let two = t.iter().flatten().any(|l| !l.1.is_empty());
        return Tags { items: t, h: if two { 36.0 } else { 22.0 }, ..Tags::default() };
    }
    // Histogram: label di batas batang, bukan di tengahnya.
    if x.col.bin_width.is_some() {
        let v = |k: &Value| crate::format::number(k);
        let f = axis(most(x.keys.iter().filter_map(v).map(f64::abs)), &x.col, o.fmt(&x.col));
        let t: Vec<String> = x.keys.iter().map(|k| v(k).map_or("(empty)".into(), &f)).collect();
        let need = ((most(t.iter().map(|s| w11(s))) + 14.0) / r.band).ceil().max(1.0) as usize;
        return Tags { items: every(&t, need), h: 22.0, edge: true, tilt: false };
    }
    let t: Vec<String> = x.keys.iter().map(|k| o.name(k, &x.col)).collect();
    let long = most(t.iter().map(|s| w11(s)));
    if long + 8.0 <= r.band {
        return Tags { items: every(&t, 1), h: 22.0, ..Tags::default() };
    }
    if x.col.bucket.is_some() {
        return Tags { items: every(&t, ((long + 10.0) / r.band).ceil().max(1.0) as usize), h: 22.0, ..Tags::default() };
    }
    let bare = tail(&t);
    if most(bare.iter().map(|s| w11(s))) + 6.0 <= r.band {
        return Tags { items: every(&bare, 1), h: 22.0, ..Tags::default() };
    }
    // Label miring tidak boleh lewat dari tepi kiri. Grafik yang terlalu pendek untuk menulis nama tidak menulisnya sama sekali.
    let max = (r.h * r.part).max(((r.h - 62.0) / 0.64).min(48.0)).min(110.0);
    if max < 30.0 {
        return Tags { h: 6.0, ..Tags::default() };
    }
    let step = if n > 1 { (r.band * n as f64 - r.pad * 2.0) / (n - 1) as f64 } else { 0.0 };
    let cut = clip_all(&t, |i| max.min((r.left + r.pad + i as f64 * step) / 0.79 - 2.0), 500, 11.0);
    let tall = (most(cut.iter().map(|s| w11(s))) * 0.64 + 18.0).ceil();
    Tags { items: every(&cut, if r.band >= 13.0 { 1 } else { (13.0 / r.band).ceil() as usize }), h: tall, tilt: true, edge: false }
}
/// Label di ujung digeser secukupnya supaya tidak terpotong.
pub fn write_tags(s: &mut Sketch, of: &Tags, at: impl Fn(usize) -> f64, y: f64, w: f64) {
    for (i, l) in of.items.iter().enumerate() {
        let Some((a, b)) = l else { continue };
        if of.tilt {
            s.ops.push(Op::Turn { x: at(i), y, angle: -38.0 });
            s.text(a, 2.0, 0.0, 500, 11.0, INK2, Side::Right);
            s.ops.push(Op::Back);
        } else {
            let half = w11(a).max(w11(b)) / 2.0 + 1.0;
            let x = at(i).min(w - half).max(half);
            s.text(a, x, y, 500, 11.0, INK2, Side::Middle);
            s.text(b, x, y + 14.0, 500, 11.0, INK3, Side::Middle);
        }
    }
}

/// Garis sumbu tegak dan angkanya. Yang terlalu rapat ditulis selang-seling. Yang paling atas selalu ditulis.
pub fn lines(g: &mut Sketch, ticks: &[f64], text: &[String], yy: impl Fn(f64) -> f64, high: f64, left: f64, to: f64) {
    let top = ticks.len() - 1;
    let mut every = (15.0 / (high / top.max(1) as f64)).ceil().max(1.0) as usize;
    while every < top && top % every != 0 {
        every += 1;
    }
    for (i, t) in ticks.iter().enumerate() {
        let marked = (top - i) % every == 0;
        if marked || *t == 0.0 {
            let y = yy(*t);
            g.line(left, y.round() + 0.5, to, y.round() + 0.5, if *t == 0.0 { EDGE } else { LINE2 });
            if marked {
                g.text(&text[i], left - 8.0, y + 4.0, 500, 11.0, INK2, Side::Right);
            }
        }
    }
}

pub fn bar_path(x: f64, y: f64, w: f64, h: f64, r: f64, up: Option<bool>) -> String {
    if h <= 0.01 || w <= 0.0 {
        return String::new();
    }
    let r = r.min(w / 2.0).min(h);
    match up {
        Some(true) => format!("M{x:.2} {:.2}V{:.2}Q{x:.2} {y:.2} {:.2} {y:.2}H{:.2}Q{:.2} {y:.2} {:.2} {:.2}V{:.2}Z", y + h, y + r, x + r, x + w - r, x + w, x + w, y + r, y + h),
        Some(false) => format!("M{x:.2} {y:.2}V{:.2}Q{x:.2} {:.2} {:.2} {:.2}H{:.2}Q{:.2} {:.2} {:.2} {:.2}V{y:.2}Z", y + h - r, y + h, x + r, y + h, x + w - r, x + w, y + h, x + w, y + h - r),
        None => round(x, y, w, h, [0.0; 4]),
    }
}

/// Apa yang digambar satu panel, dan berapa tempat yang disisakan untuk panel pasangannya.
#[derive(Default)]
pub struct Spec<'a> {
    pub kind: &'a str,
    pub stack: &'a str,
    pub plain: bool,
    pub bare: bool,
    pub no_goal: bool,
    pub pad: Option<(f64, f64)>,
    /// Seluruh deret, supaya keterangan titiknya ikut menyebut panel pasangannya.
    pub also: Option<Rc<Model>>,
}

/// Batang dan garis yang satuannya beda, jadi dua panel yang sumbunya sejajar.
fn twin_panels(c: &Rc<Chart>, m: &Rc<Model>, w: f64, h: f64, act: Option<Act>) -> (Sketch, Option<Find>) {
    let part = |s: &[Series]| Rc::new(Model { series: s.to_vec(), ..Model { x: m.x.clone(), ..Model::default() } });
    let (a, b) = (part(&m.series[..1]), part(&m.series[1..]));
    // Tempat yang lebar tapi pendek: bersebelahan. Yang kecil: satu baris keterangan untuk dua panel.
    let beside = h < 230.0 && w >= 600.0;
    let low = h < 190.0 && !beside;
    let line = m.x.ordered;
    let chips = |s: &[Series], from: usize| s.iter().enumerate().map(|(i, s)| Chip::of(s, line && i + from > 0)).collect::<Vec<_>>();
    let mut s = Sketch::default();
    let mut top = 0.0;
    if low {
        if let Some((sketch, ..)) = legend(&chips(&m.series, 0), Some(1), w, h, false, None, None) {
            s.place(sketch, 0.0, 0.0);
        }
        top = 26.0;
    }
    let rest = h - top;
    let boxes = if beside {
        let half = (w - 26.0) / 2.0;
        [(0.0, 0.0, half, h), (half + 26.0, 0.0, half, h)]
    } else {
        let gap = if low { 2.0 } else { 8.0 };
        let (one, two) = if low { ((rest - gap - 16.0) / 2.0, (rest - gap - 16.0) / 2.0 + 16.0) } else { ((rest - gap) / 2.1, (rest - gap) * 1.1 / 2.1) };
        [(0.0, top, w, one), (0.0, top + one + gap, w, two)]
    };
    let panel = |k: usize, pad, act: Option<Act>, w: f64, h: f64| {
        let (m2, from) = if k == 0 { (&a, 0) } else { (&b, 1) };
        let spec = Spec { kind: if k == 1 && line { "line" } else { "bar" }, stack: "none", plain: true, bare: k == 0 && !beside, no_goal: k == 1, pad: Some(pad), also: Some(m.clone()) };
        let act = act.map(|a| Act { s: a.s.filter(|s| (*s >= 1) == (k == 1)).map(|s| s - from), ..a });
        cartesian(c, m2, &spec, w, h, act, &Off::new())
    };
    let head = if low { 0.0 } else { 24.75 };
    let mut pad = (0.0, 0.0);
    if !beside {
        for (k, b) in boxes.iter().enumerate() {
            let own = panel(k, (0.0, 0.0), None, b.2, b.3 - head).2;
            pad = (f64::max(pad.0, own.0), f64::max(pad.1, own.1));
        }
    }
    let mut finds = Vec::new();
    for (k, (x, y, w, h)) in boxes.into_iter().enumerate() {
        if !low && let Some((sketch, ..)) = legend(&chips(if k == 0 { &m.series[..1] } else { &m.series[1..] }, k), Some(1), w, h, false, None, None) {
            s.place(sketch, x, y);
        }
        let (sketch, find, _) = panel(k, pad, act, w, h - head);
        s.place(sketch, x, y + head);
        finds.push((x, y + head, w, h - head, k, find));
    }
    let find: Find = Rc::new(move |px, py| {
        let (x, y, _, _, k, find) = finds.iter().find(|(x, y, w, h, ..)| px >= *x && px < x + w && py >= *y && py < y + h)?;
        find.as_ref()?(px - x, py - y).map(|mut hit| {
            hit.act.s = hit.act.s.map(|s| s + k);
            hit
        })
    });
    (s, Some(find))
}

#[derive(Clone, Copy)]
struct Bar {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    up: Option<bool>,
}

/// Garis, area, batang, dan gabungannya. Hasil terakhirnya tempat yang dipakai angka di kiri dan kanannya.
pub fn cartesian(c: &Rc<Chart>, m: &Rc<Model>, sp: &Spec, w: f64, full: f64, act: Option<Act>, off: &Off) -> (Sketch, Option<Find>, (f64, f64)) {
    let (o, cols, x) = (&c.opts, &c.res.cols, &m.x);
    let shown: Vec<Series> = m.series.iter().filter(|s| !off.contains(&s.key)).cloned().collect();
    let (unit, n) = (x.col.unit(), x.keys.len());
    let (combo, bars) = (sp.kind == "combo", sp.kind == "bar" || sp.kind == "combo");
    let first = m.series.first().map(|s| s.key.clone()).unwrap_or_default();
    let bar_at: Vec<usize> = (0..shown.len()).filter(|&k| if combo { shown[k].key == first } else { bars }).collect();
    let line_at: Vec<usize> = (0..shown.len()).filter(|k| !bar_at.contains(k)).collect();
    let stack = if sp.stack.is_empty() { "none" } else { sp.stack };
    let main = shown.first().or(m.series.first()).cloned().unwrap_or_default();
    let (mc, mf) = (&cols[main.ci], o.fmt(&cols[main.ci]));

    // Untuk "bulan sebelumnya" garisnya hanya salinan yang tergeser, jadi cukup disebut di keterangan titiknya.
    let past = m.past.clone().filter(|_| !combo && !sp.plain && shown.len() == 1 && m.series.len() == 1);
    let ghost = past.as_ref().filter(|p| p.how != "step" && stack == "none" && p.values.iter().any(Option::is_some)).map(|p| p.values.clone());

    let mut s = Sketch::default();
    let mut top = 0.0;
    let mut legend_find = None;
    let mut put = |chips: Vec<Chip>, trend: bool, can: bool| {
        if !o.legend {
            return;
        }
        if let Some((sketch, find, tall)) = legend(&chips, None, w, full, trend, can.then_some(off), act) {
            s.place(sketch, 0.0, 0.0);
            top = tall + 6.0;
            legend_find = Some(find);
        }
    };

    let totals: Vec<f64> = (0..n).map(|i| shown.iter().filter_map(|s| s.values[i]).sum()).collect();
    let piled: Option<Vec<Vec<Option<(f64, f64)>>>> = (stack != "none").then(|| {
        let (mut up, mut down) = (vec![0.0; n], vec![0.0; n]);
        let total: Vec<f64> = (0..n).map(|i| shown.iter().filter_map(|s| s.values[i]).map(f64::abs).sum()).collect();
        shown.iter().map(|s| s.values.iter().enumerate().map(|(i, v)| v.map(|v| {
            let y = if stack != "full" { v } else if total[i] > 0.0 { v / total[i] } else { 0.0 };
            let side = if y >= 0.0 { &mut up } else { &mut down };
            let a = side[i];
            side[i] += y;
            (a, side[i])
        })).collect()).collect()
    });

    let secs = |i: usize| x.keys[i].as_str().and_then(stamp).unwrap_or(0) as f64;
    let timed = unit.is_none() && x.col.is_time() && x.col.bucket.is_none() && !bars && sp.pad.is_none() && n > 1;
    // Garis tren: satu untuk tiap deret, atau satu untuk jumlahnya kalau bertumpuk.
    // Satuan waktu yang masih berjalan tidak ikut dihitung, karena angkanya yang belum lengkap membuat tren tampak turun.
    let mut trends: Vec<(usize, usize, usize, f64, f64)> = Vec::new();
    if o.trendline && timely(&x.col) && stack != "full" {
        let stop = x.keys.iter().position(|k| k.is_null() || running(k, unit)).unwrap_or(n);
        let sums: Vec<Option<f64>> = (0..n).map(|i| shown.iter().any(|s| s.values[i].is_some()).then_some(totals[i])).collect();
        let sets: Vec<(usize, &Vec<Option<f64>>)> = if piled.is_some() { vec![(0, &sums)] } else { shown.iter().enumerate().map(|(k, s)| (k, &s.values)).collect() };
        for (k, vs) in sets.into_iter().filter(|(k, _)| *k < shown.len()) {
            let pts: Vec<(usize, f64)> = vs[..stop].iter().enumerate().filter_map(|(i, v)| v.map(|v| (i, v))).collect();
            let at: Vec<(f64, f64)> = pts.iter().map(|&(i, v)| (if timed { secs(i) } else { i as f64 }, v)).collect();
            if let Some((a, b)) = straight(&at) {
                trends.push((k, pts[0].0, pts[pts.len() - 1].0, a, b));
            }
        }
    }
    let trend_at = move |t: &(usize, usize, usize, f64, f64), i: f64| t.3 + t.4 * i;
    let trend_x = |i: usize| if timed { secs(i) } else { i as f64 };

    if m.series.len() > 1 && !sp.plain {
        put(m.series.iter().map(|s| Chip::of(s, sp.kind == "line" || combo && s.key != first)).collect(), trends.len() > 1, true);
    }
    if let (Some(_), Some(p)) = (&ghost, &past) {
        let mut name = p.name.clone();
        name[..1].make_ascii_uppercase();
        put(vec![Chip::of(&main, !bars), Chip { key: "was".into(), name, color: if bars { GHOST_BAR } else { GHOST }, line: !bars }], false, false);
    }
    let h = full - top;
    if w <= 40.0 || h <= 22.0 {
        return (s, legend_find, (0.0, 0.0));
    }

    let goal_value = o.goal.as_ref().filter(|_| !sp.no_goal && stack != "full").map(|g| g.0);
    let scale = {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        let mut see = |v: f64| (lo, hi) = (lo.min(v), hi.max(v));
        match &piled {
            Some(p) => p.iter().flatten().flatten().for_each(|(a, b)| {
                see(*a);
                see(*b);
            }),
            None => shown.iter().flat_map(|s| &s.values).flatten().for_each(|v| see(*v)),
        }
        ghost.iter().flatten().flatten().for_each(|v| see(*v));
        // Ujung garis tren ikut diberi tempat, asal sumbunya tidak jadi melewati nol karena itu.
        let (min, max) = (if lo >= 0.0 { 0.0 } else { f64::NEG_INFINITY }, if hi <= 0.0 { 0.0 } else { f64::INFINITY });
        for t in &trends {
            for i in [t.1, t.2] {
                let v = trend_at(t, trend_x(i)).min(max).max(min);
                (lo, hi) = (lo.min(v), hi.max(v));
            }
        }
        if let Some(g) = goal_value {
            (lo, hi) = (lo.min(g), hi.max(g));
        }
        if !lo.is_finite() {
            (lo, hi) = (0.0, 1.0);
        }
        if stack == "full" {
            nice(lo.min(0.0), hi.max(0.0), 4.0, false)
        } else {
            // Batang dan area selalu mulai dari nol. Garis boleh tidak kalau rentangnya sempit dan jauh dari nol.
            if sp.kind != "line" || o.zero || lo >= 0.0 && lo < hi * 0.6 || hi <= 0.0 && hi > lo * 0.6 {
                (lo, hi) = (lo.min(0.0), hi.max(0.0));
            }
            let whole = shown.iter().flat_map(|s| &s.values).flatten().all(|v| v.fract() == 0.0);
            nice(lo, hi, (h / 52.0).floor().clamp(3.0, 6.0), whole)
        }
    };
    let far = scale.lo.abs().max(scale.hi.abs());
    let y_labels: Vec<String> = if stack == "full" { scale.ticks.iter().map(|v| num(v * 100.0, 0, 0) + "%").collect() } else { scale.ticks.iter().map(|v| axis(far, mc, mf)(*v)).collect() };
    let own_l = if o.lines { most(y_labels.iter().map(|t| w11(t))).ceil() + 12.0 } else { 0.0 };
    let goal = goal_value.map(|v| (clip(o.goal.as_ref().map(|g| g.1.as_str()).filter(|t| !t.is_empty()).unwrap_or("Target"), 110.0, 600, 11.0), brief(v, mc, mf, 1)));
    let mut side = 10.0_f64;
    for t in goal.iter().flat_map(|g| [g.0.as_str(), g.1.as_str()]).chain((trends.len() == 1).then_some("Trend")) {
        side = side.max(cap11(t) + 14.0);
    }
    let own_r = if o.lines || side > 10.0 { side.ceil() } else { 0.0 };
    let (left, right) = sp.pad.map_or((own_l, own_r), |p| (own_l.max(p.0), own_r.max(p.1)));
    let iw = (w - left - right).max(10.0);
    let band = iw / n.max(1) as f64;
    let spot = sp.kind == "bar" && m.series.len() == 1 && shown.len() == 1 && x.col.bin_width.is_none() && !sp.plain && o.spot && ghost.is_none() && n > 2;
    // Grafik yang pendek tidak menulis nilai di atas batangnya, supaya batangnya sendiri tetap punya tinggi.
    let low = h < 130.0;
    let cap_room = if spot && !low { 38.0 } else if o.values { 20.0 } else { 8.0 };
    let edge = if bars || sp.pad.is_some() { band / 2.0 } else { (band / 2.0).min(14.0) };
    let xt = if sp.bare { Tags { h: 6.0, ..Tags::default() } } else { tags_of(x, o, Room { h, left, band, pad: edge, part: if sp.pad.is_some() { 0.5 } else { 0.32 } }) };
    let ih = (h - xt.h - cap_room).max(10.0);
    let (lo, hi) = (scale.lo, scale.hi);
    let yy = move |v: f64| cap_room + ih - (v - lo) / (hi - lo) * ih;
    let (t0, t1) = if timed { (secs(0), x.keys.iter().rposition(|k| !k.is_null()).map_or(1.0, secs)) } else { (0.0, 1.0) };
    let xs: Vec<f64> = (0..n).map(|i| left + if timed && !x.keys[i].is_null() { edge + (secs(i) - t0) / (t1 - t0).max(1.0) * (iw - edge * 2.0) } else if n == 1 { iw / 2.0 } else { edge + i as f64 * (iw - edge * 2.0) / (n - 1) as f64 }).collect();
    let part = x.keys.iter().position(|k| running(k, unit));

    // Batang: paling tebal 24px, sedikit lebih di grafik yang lebar, kecuali histogram yang memang sambung-menyambung.
    let thick = (w * 0.032).clamp(24.0, 46.0);
    let group = if piled.is_some() { 1.0 } else { bar_at.len().max(1) as f64 };
    let slot = if x.col.bin_width.is_some() { band - 2.0 } else if ghost.is_some() { (band * 0.5).min(thick - 4.0) } else { (band * 0.78).min(group * thick + (group - 1.0) * 2.0) };
    let bw = ((slot - (group - 1.0) * 2.0) / group).max(1.0);
    let geo: Vec<Vec<Option<Bar>>> = bar_at.iter().enumerate().map(|(k, &si)| shown[si].values.iter().enumerate().map(|(i, v)| v.map(|v| {
        let (a, b) = piled.as_ref().and_then(|p| p[si][i]).unwrap_or((0.0, v));
        let (y0, y1) = (yy(a.min(hi).max(lo)), yy(b));
        let px = xs[i] - slot / 2.0 + if piled.is_some() { 0.0 } else { k as f64 * (bw + 2.0) };
        let last = piled.is_none() || !bar_at[k + 1..].iter().any(|&o| shown[o].values[i].is_some_and(|u| u != 0.0 && u.signum() == v.signum()));
        let cut = if piled.is_some() && !last { 2.0 } else { 0.0 };
        let (y, hh) = (y0.min(y1), (y1 - y0).abs());
        Bar { x: px, y: if b >= a { y + cut } else { y }, w: bw, h: (hh - cut).max(if v != 0.0 { hh.min(1.0) } else { 0.0 }), up: last.then_some(b >= a) }
    })).collect()).collect();

    let title = |i: usize| match (unit, x.keys[i].as_str()) {
        (Some(_), Some(k)) => date(k, unit, false),
        _ => o.name(&x.keys[i], &x.col),
    };
    let mark = act.filter(|a| a.on == On::Mark && a.i < n);
    let zero = yy(0.0_f64.min(hi).max(lo));

    let mut g = Sketch::default();
    if o.lines {
        lines(&mut g, &scale.ticks, &y_labels, yy, ih, left, w - right);
    } else {
        g.line(left, zero.round() + 0.5, w - right, zero.round() + 0.5, EDGE);
    }
    if let (true, Some(a)) = (bars, mark) {
        g.rect(left + a.i as f64 * band, cap_room, band, ih, 0.0, fade(INK, 0.045, 0.045));
    }
    let goal_line = |g: &mut Sketch| {
        if let Some(v) = goal_value {
            g.dash(through(&[(left, yy(v)), (w - right, yy(v))]), INK2, 1.5, &[5.0, 4.0]);
        }
    };
    if bars {
        goal_line(&mut g);
    }
    // Masa sebelumnya: batang yang lebih lebar di belakang, atau garis abu-abu.
    if let (Some(vs), true) = (&ghost, bars) {
        let wide_g = (band * 0.84).min(slot + 14.0);
        for (i, v) in vs.iter().enumerate().filter_map(|(i, v)| v.filter(|v| *v != 0.0).map(|v| (i, v))) {
            let y1 = yy(v);
            g.fill(bar_path(xs[i] - wide_g / 2.0, zero.min(y1), wide_g, (y1 - zero).abs(), 4.0, Some(v > 0.0)), GHOST_BAR);
        }
    }
    // Satu batang disorot: yang ditunjuk, atau yang tertinggi. Nilainya ditulis di atasnya.
    let lit = if spot { mark.map(|a| a.i).or_else(|| peak(&shown[0].values)) } else { None };
    let glow = if main.slot == Some(1) { SERIES[0] } else { SPOT };
    for (k, bars_k) in geo.iter().enumerate() {
        for (i, b) in bars_k.iter().enumerate().filter_map(|(i, b)| b.map(|b| (i, b))) {
            let d = bar_path(b.x, b.y, b.w, b.h, 4.0, b.up);
            let mut color = if lit == Some(i) { glow } else { series(shown[bar_at[k]].slot) };
            if mark.is_some_and(|a| a.i == i && a.s.is_none_or(|s| s == bar_at[k])) {
                color = bright(color);
            }
            if part == Some(i) {
                if ghost.is_some() {
                    g.fill(d.clone(), TILE);
                }
                color = fade(color, 0.5, 0.5);
            }
            g.fill(d, color);
        }
    }
    struct Line {
        si: usize,
        pts: Vec<Option<(f64, f64)>>,
        runs: Vec<Vec<(usize, f64, f64)>>,
    }
    let runs_of = |pts: &[Option<(f64, f64)>]| {
        let (mut runs, mut run) = (Vec::new(), Vec::new());
        for (i, p) in pts.iter().enumerate() {
            match p {
                Some((x, y)) => run.push((i, *x, *y)),
                None if o.missing != "line" && !run.is_empty() => runs.push(std::mem::take(&mut run)),
                None => {}
            }
        }
        if !run.is_empty() {
            runs.push(run);
        }
        runs
    };
    let paths: Vec<Line> = line_at.iter().map(|&si| {
        let pts: Vec<_> = shown[si].values.iter().enumerate().map(|(i, v)| v.map(|v| (xs[i], yy(piled.as_ref().and_then(|p| p[si][i]).map_or(v, |p| p.1))))).collect();
        Line { si, runs: runs_of(&pts), pts }
    }).collect();
    let flat = |r: &[(usize, f64, f64)]| r.iter().map(|p| (p.1, p.2)).collect::<Vec<_>>();
    if sp.kind == "area" {
        for l in &paths {
            let c = series(shown[l.si].slot);
            let floor = |i: usize| piled.as_ref().and_then(|p| p[l.si][i]).map_or(zero, |p| yy(p.0));
            let d: String = l.runs.iter().map(|r| {
                let mut pts = flat(r);
                pts.extend(r.iter().rev().map(|p| (p.1, floor(p.0))));
                through(&pts) + "Z"
            }).collect();
            g.fill(d, if piled.is_some() && shown.len() > 1 { fade(c, 0.82, 0.82) } else { fade(c, 0.13, 0.24) });
        }
    }
    if !bars {
        goal_line(&mut g);
        if let Some(a) = mark {
            g.line(xs[a.i], cap_room, xs[a.i], cap_room + ih, EDGE);
        }
        if let Some(vs) = &ghost {
            let pts: Vec<_> = vs.iter().enumerate().map(|(i, v)| v.map(|v| (xs[i], yy(v)))).collect();
            g.stroke(runs_of(&pts).iter().map(|r| through(&flat(r))).collect::<String>(), GHOST, 1.75);
            if let Some((x, y)) = mark.and_then(|a| pts[a.i]) {
                g.dot(x, y, 4.0, GHOST);
            }
        }
    }
    for l in &paths {
        let c = series(shown[l.si].slot);
        if !combo || x.ordered {
            // Ruas menuju satuan waktu yang masih berjalan digambar putus-putus.
            let cut = part == Some(n - 1) && n > 1;
            g.stroke(l.runs.iter().map(|r| through(&flat(if cut && r.last().is_some_and(|p| p.0 == n - 1) { &r[..r.len() - 1] } else { r }))).collect::<String>(), c, 2.0);
            if cut {
                g.dash(through(&l.pts[n - 2..].iter().flatten().copied().collect::<Vec<_>>()), c, 2.0, &[2.0, 5.0]);
            }
        }
        for (x, y) in if combo && !x.ordered { l.pts.iter().flatten().copied().collect() } else { l.runs.iter().filter(|r| r.len() == 1).map(|r| (r[0].1, r[0].2)).collect::<Vec<_>>() } {
            g.dot(x, y, 4.0, c);
        }
        if let Some((x, y)) = mark.and_then(|a| l.pts[a.i]) {
            g.dot(x, y, 5.0, c);
        }
    }

    let mut spots: Vec<(f64, String, bool)> = Vec::new();
    if let (Some(v), Some((name, value))) = (goal_value, goal) {
        spots.extend([(yy(v) - 6.0, name, false), (yy(v) + 7.0, value, true)]);
    }
    for t in &trends {
        // Yang keluar dari sumbu dipotong tepat di batasnya.
        let (a, b) = ((xs[t.1], trend_at(t, trend_x(t.1))), (xs[t.2], trend_at(t, trend_x(t.2))));
        let cut = |p: (f64, f64), q: (f64, f64)| {
            let v = p.1.min(hi).max(lo);
            if v == p.1 { p } else { (p.0 + (v - p.1) / (q.1 - p.1) * (q.0 - p.0), v) }
        };
        let (p, q) = (cut(a, b), cut(b, a));
        let d = through(&[(p.0, yy(p.1)), (q.0, yy(q.1))]);
        if bars || piled.is_some() {
            g.stroke(d.clone(), fade(TILE, 0.7, 0.7), 4.5);
        }
        g.dash(d, if trends.len() > 1 { series(shown[t.0].slot) } else { INK }, 1.75, &[9.0, 5.0]);
        if trends.len() == 1 {
            // Namanya digeser ke tempat kosong terdekat kalau ujungnya sudah ditempati angka lain.
            let end = yy(q.1);
            if let Some(y) = [0.0, -14.0, 14.0, -28.0, 28.0, -42.0, 42.0].map(|d| end + d).into_iter().find(|y| *y >= 8.0 && *y <= cap_room + ih && !spots.iter().any(|o| (o.0 - y).abs() < 13.0)) {
                spots.push((y, "Trend".into(), true));
            }
        }
    }
    for (y, t, soft) in &spots {
        let (weight, color) = if *soft { (500, INK2) } else { (600, INK) };
        g.text(t, w - right + 9.0, y + 4.0, weight, 11.0, color, Side::Left);
    }
    let told = !low && lit.is_some() && o.labels != "all" && !(past.is_some() && mark.is_some());
    if let (true, Some(i)) = (told, lit)
        && let Some(v) = shown[0].values[i]
    {
        let (a, t) = (title(i) + if Some(i) == part { ", so far" } else { "" }, show(&Value::from(v), mc, mf));
        let long = w11(&a).max(wide(&t, 700, 12.0));
        let (cx, cy) = (xs[i].min(w - right - long / 2.0).max(left + long / 2.0), (yy(v.max(0.0)) - 8.0).max(26.0));
        g.rect(cx - long / 2.0 - 4.0, cy - 26.0, long + 8.0, 31.0, 4.0, TILE);
        g.text(&a, cx, cy - 14.0, 500, 11.0, INK2, Side::Middle);
        g.text(&t, cx, cy, 600, 11.0, INK, Side::Middle);
    }
    if o.values && stack != "full" {
        // Nilai tiap batang atau titik: tengahnya, atasnya, nilainya, lebar tempatnya, dan deretnya. Yang bertumpuk menulis jumlahnya.
        let mut at: Vec<(f64, f64, f64, f64, usize)> = Vec::new();
        if piled.is_some() {
            at.extend((0..n).filter(|&i| shown.iter().any(|s| s.values[i].is_some())).map(|i| {
                // Jumlahnya ditulis di luar tumpukannya, karena yang minus menumpuk ke bawah.
                let up: f64 = shown.iter().filter_map(|s| s.values[i]).filter(|v| *v > 0.0).sum();
                (xs[i], if up > 0.0 || totals[i] == 0.0 { yy(up) } else { yy(totals[i]) + 17.0 }, totals[i], band, 0)
            }));
        } else {
            for (bars_k, &si) in geo.iter().zip(&bar_at) {
                for (i, b) in bars_k.iter().enumerate().filter_map(|(i, b)| b.map(|b| (i, b))).filter(|(i, _)| !(told && lit == Some(*i))) {
                    let y = if b.up == Some(false) { b.y + b.h + 17.0 } else { b.y };
                    at.push((b.x + b.w / 2.0, y, shown[si].values[i].unwrap_or(0.0), if group > 1.0 { bw + 2.0 } else { band }, si));
                }
            }
            for l in &paths {
                at.extend(l.pts.iter().zip(&shown[l.si].values).filter_map(|(p, v)| Some(((*p)?, (*v)?))).map(|((x, y), v)| (x, y - 3.0, v, band, l.si)));
            }
        }
        for (x, y, v, room, si) in at {
            let col = &c.res.cols[shown[si].ci];
            let t = brief(v, col, o.fmt(col), 1);
            // Yang tidak muat tidak ditulis.
            if w11(&t) <= room + 8.0 {
                g.text(&t, x.min(w - right - w11(&t) / 2.0).max(left + w11(&t) / 2.0), y - 5.0, 600, 11.0, INK, Side::Middle);
            }
        }
    }
    write_tags(&mut g, &xt, |i| if xt.edge { left + i as f64 * band } else { xs[i] }, cap_room + ih + 15.0, w);
    s.place(g, 0.0, top);

    // Titik yang ditunjuk, dan apa yang ditulis di keterangannya.
    let (chart, whole, spots_shown) = (c.clone(), sp.also.clone(), told);
    let (stacked, full_stack, has_part) = (piled.is_some(), stack == "full", part);
    let titles: Vec<String> = (0..n).map(title).collect();
    let trend_vals: Option<(usize, usize, Vec<f64>)> = match trends.as_slice() {
        [t] => Some((t.1, t.2, (0..n).map(|i| trend_at(t, trend_x(i))).collect())),
        _ => None,
    };
    let (line_pts, lit_glow) = (paths.iter().map(|l| (l.si, l.pts.clone())).collect::<Vec<_>>(), spot.then_some(glow));
    let model_past = m.past.clone();
    let model = m.clone();
    let find: Find = Rc::new(move |px, py| {
        let i = if timed {
            (0..n).min_by(|a, b| (xs[*a] - px).abs().total_cmp(&(xs[*b] - px).abs()))?
        } else {
            let at = if bars { ((px - left) / band).floor() } else { ((px - left - edge) / (iw - edge * 2.0).max(1.0) * (n as f64 - 1.0)).round() };
            at.clamp(0.0, n as f64 - 1.0) as usize
        };
        let on_bar = |b: &Bar| px >= b.x - 1.0 && px <= b.x + b.w + 1.0;
        let near = |most: f64| line_pts.iter().filter_map(|(si, p)| p[i].map(|p| (*si, (p.1 - py).abs()))).filter(|p| p.1 < most).min_by(|a, b| a.1.total_cmp(&b.1)).map(|p| p.0);
        let si = if combo {
            near(14.0).or_else(|| geo.first().and_then(|g| g[i]).filter(on_bar).map(|_| bar_at[0]))
        } else if bars {
            geo.iter().position(|g| g[i].is_some_and(|b| on_bar(&b) && (!stacked || py >= b.y - 1.0 && py <= b.y + b.h + 1.0))).or((!stacked && shown.len() == 1).then_some(0))
        } else {
            near(f64::INFINITY)
        };
        let (o, cols) = (&chart.opts, &chart.res.cols);
        let sum = shown.iter().filter_map(|s| s.values[i]).map(f64::abs).sum::<f64>();
        let row = |s: &Series| {
            let c = &cols[s.ci];
            TipRow::new(Some(series(s.slot)), show_n(s.values[i], c, o.fmt(c)), &s.name)
        };
        let mut rows: Vec<TipRow> = shown.iter().enumerate().map(|(k, s)| {
            let mut r = row(s);
            r.on = si == Some(k) && shown.len() > 1;
            if let (true, Some(v)) = (full_stack, s.values[i]) {
                r.value += &format!(" ({}%)", num(v.abs() / if sum > 0.0 { sum } else { 1.0 } * 100.0, 0, 1));
            }
            if let Some(g) = lit_glow {
                r.color = Some(g);
            }
            r
        }).collect();
        let main = &shown.first()?;
        let (mc, mf) = (&cols[main.ci], o.fmt(&cols[main.ci]));
        if let Some(p) = &past {
            rows.extend(since(p, i, main.values[i], mc, mf, o.down));
        }
        if let Some(all) = &whole {
            rows.extend(all.series.iter().filter(|s| !shown.iter().any(|o| o.key == s.key)).map(row));
        }
        if stacked && !full_stack && shown.len() > 1 && shown.iter().all(|s| s.add) {
            let total = Some(shown.iter().filter_map(|s| s.values[i]).sum());
            rows.push(TipRow::new(None, show_n(total, mc, mf), "Total"));
            if let Some(p) = &model_past {
                rows.extend(since(p, i, total, mc, mf, o.down));
            }
        }
        if let Some((a, b, vs)) = &trend_vals
            && i >= *a && i <= *b && vs[i] >= lo
        {
            rows.push(TipRow::new(None, brief(vs[i], mc, mf, 1), "Trend"));
        }
        let foot = if has_part == Some(i) { LIVE.to_string() } else { String::new() };
        // Yang nilainya sudah tertulis di atas batangnya tidak perlu keterangan lagi.
        let tip = (!spots_shown || past.is_some()).then(|| Tip { title: titles[i].clone(), rows, foot });
        Some(Hit { act: Act::mark(i, si), tip, dot: Dot::at(&chart, &model, i, si.map(|k| &shown[k]).or(shown.first().filter(|_| shown.len() == 1))), toggle: None })
    });
    let find = if top > 0.0 { stack_find(legend_find, Some(find), top) } else { Some(find) };
    (s, find, (own_l, own_r))
}

/// Kotak kecil sewarna datanya.
pub fn swatch(s: &mut Sketch, x: f64, mid: f64, c: AdaptiveColor) {
    s.rect(x, mid - 5.0, 10.0, 10.0, 3.0, c);
}
