//! Grafik yang nilainya dihitung dulu sebelum digambar: air terjun, kotak sebaran, dan titik. Pasangannya di web: steps.js dan charts.js.
use crate::data::Col;
use crate::format::{Fmt, axis, brief, count, date, is_pct, num, number, running, short, show};
use crate::look::*;
use crate::model::*;
use crate::plot::*;
use crate::sketch::{Side, Sketch, circle, round};
use nsh_core::prelude::AdaptiveColor;
use serde_json::Value;
use std::collections::HashMap;
use std::fmt::Write;
use std::rc::Rc;

const NONE: &str = "Nothing to draw. All the values are empty.";

fn value(v: f64, c: &Col, f: &Fmt) -> String {
    show(&Value::from(v), c, f)
}
/// Catatan di bawah grafik. Hasilnya tinggi yang dipakai.
pub fn note(s: &mut Sketch, t: &str, w: f64, h: f64) -> f64 {
    if t.is_empty() {
        return 0.0;
    }
    let lines = wrap(t, w, 3, 450, 12.5);
    let tall = lines.len() as f64 * 18.75;
    for (i, l) in lines.iter().enumerate() {
        s.text(l, 0.0, base(h - tall + i as f64 * 18.75, 18.75, 12.5), 450, 12.5, INK2, Side::Left);
    }
    tall + 4.0
}

/// Skala, letak, dan label sumbu yang dipakai air terjun dan kotak sebaran.
struct Frame {
    scale: Scale,
    text: Vec<String>,
    left: f64,
    right: f64,
    band: f64,
    tags: Tags,
    high: f64,
    top: f64,
}
struct Plan<'a> {
    x: &'a Axis,
    /// Jumlah tempat, termasuk tempat tambahan di ujung.
    n: usize,
    lo: f64,
    hi: f64,
    whole: bool,
    top: f64,
    /// Nama tempat tambahan di ujung.
    last: Option<&'a str>,
}
impl Frame {
    fn new(p: Plan, w: f64, h: f64, c: &Col, o: &Opts) -> Frame {
        let scale = nice(p.lo, p.hi, (h / 52.0).floor().clamp(3.0, 6.0), p.whole);
        let say = axis(scale.lo.abs().max(scale.hi.abs()), c, o.fmt(c));
        let text: Vec<String> = scale.ticks.iter().map(|t| say(*t)).collect();
        let (left, right) = (most(text.iter().map(|t| w11(t))).ceil() + 12.0, 10.0);
        let band = (w - left - right).max(10.0) / p.n.max(1) as f64;
        let mut tags = tags_of(p.x, o, Room { h, left, band, pad: band / 2.0, part: 0.32 });
        if let (Some(t), true) = (p.last, tags.tilt) {
            tags.h = tags.h.max((w11(t) * 0.64 + 18.0).ceil());
        }
        let high = (h - tags.h - p.top).max(10.0);
        Frame { scale, text, left, right, band, tags, high, top: p.top }
    }
    fn x(&self, i: usize) -> f64 {
        self.left + (i as f64 + 0.5) * self.band
    }
    fn y(&self, v: f64) -> f64 {
        self.top + self.high - (v - self.scale.lo) / (self.scale.hi - self.scale.lo) * self.high
    }
    fn slot(&self, x: f64, n: usize) -> usize {
        ((x - self.left) / self.band).floor().clamp(0.0, n.max(1) as f64 - 1.0) as usize
    }
    fn grid(&self, s: &mut Sketch, w: f64, on: Option<usize>) {
        lines(s, &self.scale.ticks, &self.text, |v| self.y(v), self.high, self.left, w - self.right);
        if let Some(i) = on {
            s.rect(self.left + i as f64 * self.band, self.top, self.band, self.high, 0.0, fade(INK, 0.045, 0.045));
        }
    }
}

// Air terjun

/// Warna naik dan turun. Kuncinya ikut tersimpan kalau pengguna menggantinya.
pub const WAYS: [(&str, &str, usize); 2] = [("w:up", "Increase", 0), ("w:down", "Decrease", 1)];

/// Satu batang. i kosong berarti batang penuh di ujung. whole: batang penuh dari nol.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Step {
    i: Option<usize>,
    from: f64,
    to: f64,
    whole: bool,
}
/// Batang yang mulai dari tempat batang sebelumnya berhenti. change: isinya tingkat (misalnya penjualan tiap bulan), jadi yang
/// digambar selisihnya dari yang sebelumnya. Nilai yang kosong dilewati.
fn ladder(values: &[Option<f64>], change: bool, total: bool) -> Vec<Step> {
    let (mut out, mut at) = (Vec::new(), 0.0);
    for (i, v) in values.iter().enumerate().filter_map(|(i, v)| v.map(|v| (i, v))) {
        let whole = change && out.is_empty();
        let to = if change { v } else { at + v };
        out.push(Step { i: Some(i), from: if whole { 0.0 } else { at }, to, whole });
        at = to;
    }
    if total && !out.is_empty() {
        out.push(Step { i: None, from: 0.0, to: at, whole: true });
    }
    out
}

pub struct Falls {
    list: Vec<Step>,
    n: usize,
    /// Tempat batang penuh di ujung.
    end: Option<usize>,
    live: Option<usize>,
    change: bool,
}
impl Falls {
    pub fn new(c: &Chart, m: &Model) -> Falls {
        let y = c.pick.ys[0];
        // Rata-rata dan sejenisnya tidak bisa dijumlahkan, jadi yang bisa digambar hanya perubahannya.
        let change = c.text("steps") == "change" || c.res.cols[y].role("metric") && !additive(&c.ask, &c.res.cols, y);
        let unit = m.x.col.unit();
        // Satuan waktu yang masih berjalan selalu tampak turun dibanding yang sudah lengkap, jadi perubahannya belum digambar.
        let live = m.x.keys.iter().position(|k| running(k, unit)).filter(|_| unit.is_some());
        let blank = (change && m.x.ordered && m.x.keys.last().is_some_and(Value::is_null)) as usize;
        let cut = change && live.is_some_and(|i| i >= 1);
        let n = if let (true, Some(i)) = (cut, live) { i } else { m.x.keys.len() - blank };
        let total = c.on("totals", true);
        let list = ladder(&m.series[0].values[..n], change, total);
        Falls { end: (total && !list.is_empty()).then_some(n), list, n, live, change }
    }
    fn name(&self, c: &Chart, m: &Model, i: usize) -> String {
        match (m.x.col.unit(), m.x.keys[i].as_str()) {
            (Some(u), Some(k)) => date(k, Some(u), false),
            _ => c.opts.name(&m.x.keys[i], &m.x.col),
        }
    }
    fn at(&self, s: &Step) -> usize {
        s.i.or(self.end).unwrap_or(0)
    }
    pub fn say(&self, c: &Chart, m: &Model) -> Option<Say> {
        let col = &c.res.cols[m.series[0].ci];
        let f = c.opts.fmt(col);
        let sum = self.list.last()?.to;
        let down: f64 = self.list.iter().filter(|s| !s.whole).map(|s| (s.to - s.from).min(0.0)).sum();
        if !self.change {
            let note = if down < 0.0 { format!("in total, after {} of decreases", brief(-down, col, f, 1)) } else { "in total".into() };
            return Some(Say { big: brief(sum, col, f, 2), pc: None, note });
        }
        // Bulan pertama bisa baru mulai di tengah jalan, jadi untuk waktu yang disebut adalah perubahan terakhirnya.
        let own: Vec<&Step> = self.list.iter().filter(|s| s.i.is_some()).collect();
        let [first, .., before, z] = own.as_slice() else { return if own.len() == 2 { self.two(c, m, col, own[0], own[1]) } else { None } };
        self.moved(c, m, col, first, before, z)
    }
    fn two(&self, c: &Chart, m: &Model, col: &Col, a: &Step, b: &Step) -> Option<Say> {
        self.moved(c, m, col, a, a, b)
    }
    fn moved(&self, c: &Chart, m: &Model, col: &Col, first: &Step, before: &Step, z: &Step) -> Option<Say> {
        let f = c.opts.fmt(col);
        let timed = m.x.col.unit().is_some();
        let since = if timed { z.from } else { first.to };
        let name = |s: &Step| self.name(c, m, s.i.unwrap_or(0));
        Some(Say {
            big: signed(z.to - since, false, |v| brief(v, col, f, 2)),
            pc: shift(Some(z.to), Some(since)),
            note: if timed { format!("in {}, against {}", name(z), name(before)) } else { format!("from {} to {}", name(first), name(z)) },
        })
    }
    pub fn draw(self, c: &Rc<Chart>, m: &Rc<Model>, w: f64, full: f64, act: Option<Act>) -> (Sketch, Option<Find>) {
        let (o, s) = (&c.opts, &m.series[0]);
        let col = &c.res.cols[s.ci];
        let f = o.fmt(col);
        let mut g = Sketch::default();
        if self.list.is_empty() {
            note(&mut g, NONE, w, full);
            return (g, None);
        }
        let ways = WAYS.map(|(key, _, d)| c.slots.get(key).copied().unwrap_or(d));
        let ink = move |s: &Step| if s.whole { series(None) } else { series(Some(ways[(s.to < s.from) as usize])) };
        let (up, down) = (self.list.iter().any(|s| !s.whole && s.to >= s.from), self.list.iter().any(|s| !s.whole && s.to < s.from));
        let mut top = 0.0;
        let mut legend_find = None;
        if up && down {
            let mut chips: Vec<Chip> = WAYS.iter().zip(ways).map(|((key, name, _), i)| Chip { key: key.to_string(), name: name.to_string(), color: series(Some(i)), line: false }).collect();
            if self.list.iter().any(|s| s.whole) {
                let name = if !self.change { "Total" } else if self.end.is_none() { "Start" } else { "Start and end" };
                chips.push(Chip { key: "w:all".into(), name: name.into(), color: series(None), line: false });
            }
            if let Some((sketch, find, tall)) = legend(&chips, None, w, full, false, None, act) {
                g.place(sketch, 0.0, 0.0);
                (top, legend_find) = (tall + 6.0, Some(find));
            }
        }
        let h = full - top;
        if w <= 40.0 || h <= 22.0 {
            return (g, legend_find);
        }
        let last = if self.change { "End" } else { "Total" };
        let slots = self.n + self.end.is_some() as usize;
        let (lo, hi) = self.list.iter().fold((0.0_f64, 0.0_f64), |a, s| (a.0.min(s.to), a.1.max(s.to)));
        let tall = h >= 130.0 && o.labels != "none";
        let x = Axis { keys: m.x.keys[..self.n].to_vec(), ..m.x.clone() };
        let whole = s.values.iter().flatten().all(|v| v.fract() == 0.0);
        let mut fr = Frame::new(Plan { x: &x, n: slots, lo, hi, whole, top: if tall { 18.0 } else { 8.0 }, last: self.end.map(|_| last) }, w, h, col, o);

        // Angka di batang ditulis kalau semuanya muat. Kalau perlu, tanda mata uangnya dilepas dulu.
        let tell = |s: &Step, bare: bool| signed(if s.whole { s.to } else { s.to - s.from }, s.whole, |v| if bare { short(v, 1) } else { brief(v, col, f, 1) });
        let fits = |bare: bool| self.list.iter().all(|s| cap11(&tell(s, bare)) <= fr.band - 3.0);
        let bare = if fits(false) { Some(false) } else if !is_pct(col, f) && fits(true) { Some(true) } else { (o.labels == "all").then_some(!is_pct(col, f)) };
        let mut caps: Vec<(String, f64, f64, f64)> = Vec::new();
        for s in self.list.iter().filter(|_| tall) {
            let Some(bare) = bare else { break };
            let t = tell(s, bare);
            let (a, b) = (fr.y(s.from).min(fr.y(s.to)), fr.y(s.from).max(fr.y(s.to)));
            let (cw, cx) = (cap11(&t), fr.x(self.at(s)));
            let cy = if s.to >= s.from || b + 15.0 > fr.top + fr.high { a - 6.0 } else { b + 14.0 };
            if !caps.last().is_some_and(|p| cx - p.2 < (cw + p.1) / 2.0 + 3.0 && (cy - p.3).abs() < 12.0) {
                caps.push((t, cw, cx, cy));
            }
        }
        if let (Some(end), false) = (self.end, fr.tags.items.is_empty()) {
            // Nama batang ujungnya selalu ditulis. Nama lain yang menabraknya mengalah.
            let (mine, band, tilt) = (w11(last), fr.band, fr.tags.tilt);
            for (i, l) in fr.tags.items.iter_mut().enumerate().filter(|_| !tilt) {
                if l.as_ref().is_some_and(|l| (end - i) as f64 * band < (w11(&l.0).max(w11(&l.1)) + mine) / 2.0 + 6.0) {
                    *l = None;
                }
            }
            fr.tags.items.push(Some((last.into(), String::new())));
        }

        let mark = act.filter(|a| a.on == On::Mark).map(|a| a.i);
        let thick = (fr.band * 0.74).min((w * 0.05).clamp(26.0, 60.0)).max(1.0);
        let mut p = Sketch::default();
        fr.grid(&mut p, w, mark);
        if fr.band >= 7.0 {
            for k in self.list.windows(2) {
                let y = fr.y(k[0].to).round() + 0.5;
                p.line(fr.x(self.at(&k[0])) + thick / 2.0, y, fr.x(self.at(&k[1])) - thick / 2.0, y, EDGE);
            }
        }
        for s in &self.list {
            let (a, b, x, i) = (fr.y(s.from), fr.y(s.to), fr.x(self.at(s)) - thick / 2.0, self.at(s));
            let tall = (a - b).abs();
            let d = if tall < 1.5 { bar_path(x, a.min(b) - (1.5 - tall) / 2.0, thick, 1.5, 0.0, None) } else { bar_path(x, a.min(b), thick, tall, (tall / 3.0).min(4.0), Some(s.to > s.from)) };
            let color = if mark == Some(i) { bright(ink(s)) } else { ink(s) };
            p.fill(d, if s.i.is_some() && s.i == self.live { fade(color, 0.5, 0.5) } else { color });
        }
        for (t, _, x, y) in &caps {
            p.cap(t, *x, *y, Side::Middle);
        }
        write_tags(&mut p, &fr.tags, |i| if fr.tags.edge && Some(i) != self.end { fr.left + i as f64 * fr.band } else { fr.x(i) }, fr.top + fr.high + 15.0, w);
        g.place(p, 0.0, top);

        let (c2, m2) = (c.clone(), m.clone());
        let find: Find = Rc::new(move |px, py| {
            if py > h {
                return None;
            }
            let i = fr.slot(px, slots);
            let act = Act::mark(i, None);
            let Some(s) = self.list.iter().find(|s| self.at(s) == i) else { return Some(Hit { act, tip: None, dot: None, toggle: None }) };
            let col = &c2.res.cols[m2.series[0].ci];
            let f = c2.opts.fmt(col);
            let step = signed(s.to - s.from, s.whole, |v| value(v, col, f));
            let color = Some(ink(s));
            let rows = match s.i {
                None => vec![TipRow::new(color, value(s.to, col, f), if self.change { col.label.clone() } else { format!("Total {}", small(&col.label)) })],
                Some(_) if self.change => {
                    let mut rows = vec![TipRow::new(color, value(s.to, col, f), &col.label)];
                    if !s.whole {
                        let pc = if s.from != 0.0 { format!(" ({}%)", num((s.to - s.from) / s.from.abs() * 100.0, 0, 1)) } else { String::new() };
                        rows.push(TipRow::new(None, step + &pc, "change"));
                    }
                    rows
                }
                Some(_) => vec![TipRow::new(color, step, &col.label), TipRow::new(None, value(s.to, col, f), "total so far")],
            };
            let title = s.i.map_or(last.to_string(), |i| self.name(&c2, &m2, i));
            let foot = if s.i.is_some() && s.i == self.live { LIVE.to_string() } else { String::new() };
            Some(Hit { act, tip: Some(Tip { title, rows, foot }), dot: s.i.and_then(|i| Dot::at(&c2, &m2, i, m2.series.first())), toggle: None })
        });
        (g, if top > 0.0 { stack_find(legend_find, Some(find), top) } else { Some(find) })
    }
}
fn signed(v: f64, whole: bool, say: impl Fn(f64) -> String) -> String {
    if !whole && v > 0.0 { format!("+{}", say(v)) } else { say(v) }
}

// Kotak sebaran

/// Nilai di sepersekian jalan dari yang terkecil, dihitung lurus di antara dua nilai seperti QUARTILE.INC di Excel.
fn cut_at(s: &[f64], q: f64) -> f64 {
    let p = (s.len() - 1) as f64 * q;
    let i = p.floor() as usize;
    s[i] + (s.get(i + 1).copied().unwrap_or(s[i]) - s[i]) * (p - i as f64)
}
/// Ringkasan sebaran satu kelompok. Kotaknya separuh nilai yang di tengah, garisnya sampai nilai terjauh yang masih dalam 1,5 kali
/// tinggi kotak, dan sisanya jadi titik: nilainya dan nomor barisnya.
#[derive(Clone, Debug, Default)]
struct Spread {
    key: Value,
    n: usize,
    min: f64,
    max: f64,
    q1: f64,
    mid: f64,
    q3: f64,
    lo: f64,
    hi: f64,
    few: bool,
    dots: Vec<(f64, usize)>,
}
/// far false: garisnya sampai ke nilai terkecil dan terbesar.
fn spread(key: Value, mut all: Vec<(f64, usize)>, far: bool) -> Spread {
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let vs: Vec<f64> = all.iter().map(|o| o.0).collect();
    let [q1, mid, q3] = [0.25, 0.5, 0.75].map(|q| cut_at(&vs, q));
    let reach = 1.5 * (q3 - q1);
    let out = |v: f64| far && (v < q1 - reach || v > q3 + reach);
    let near = || vs.iter().copied().filter(|v| !out(*v));
    let few = all.len() < 5;
    Spread {
        key, n: all.len(), min: vs[0], max: vs[vs.len() - 1], q1, mid, q3, few,
        lo: near().fold(q1, f64::min),
        hi: near().fold(q3, f64::max),
        dots: all.into_iter().filter(|o| few || out(o.0)).collect(),
    }
}

const MOST: usize = 60;
pub struct Boxes {
    x: usize,
    y: usize,
    sets: Vec<Spread>,
    /// Banyaknya kelompok sebelum dipotong.
    all: usize,
    /// Bulan atau minggu yang belum selesai, jadi tidak ikut dihitung. Di kartu dashboard tidak ditulis, sama seperti di web.
    #[cfg_attr(not(test), allow(dead_code))]
    cut: String,
    others: Vec<usize>,
    per: String,
}
impl Boxes {
    pub fn new(c: &Chart) -> Boxes {
        let (cols, rows) = (&c.res.cols, &c.res.rows);
        let (x, y) = (c.pick.x.unwrap_or(0), c.pick.ys.first().copied().unwrap_or(0));
        let others: Vec<usize> = c.pick.dims.iter().copied().filter(|&i| i != x && cols[i].role("dim")).collect();
        // Bulan yang baru berjalan separuh bukan nilai yang rendah, hanya belum lengkap.
        let live = |r: &Vec<Value>, i: usize| running(&r[i], cols[i].bucket.as_deref());
        let done: Vec<usize> = (0..rows.len()).filter(|&k| !others.iter().any(|&i| live(&rows[k], i))).collect();
        let some = !done.is_empty() && done.len() < rows.len();
        let cut: Vec<String> = others.iter().filter(|_| some).filter_map(|&i| {
            let r = rows.iter().find(|r| live(r, i))?;
            Some(date(r[i].as_str()?, cols[i].bucket.as_deref(), false))
        }).collect();
        let mut at: HashMap<String, usize> = HashMap::new();
        let mut groups: Vec<(Value, Vec<(f64, usize)>)> = Vec::new();
        for k in if done.is_empty() { (0..rows.len()).collect() } else { done } {
            let Some(v) = number(&rows[k][y]) else { continue };
            let i = *at.entry(key_of(&rows[k][x])).or_insert_with(|| {
                groups.push((rows[k][x].clone(), Vec::new()));
                groups.len() - 1
            });
            groups[i].1.push((v, k));
        }
        let far = c.on("far", true);
        let mut sets: Vec<Spread> = groups.into_iter().map(|(k, list)| spread(k, list, far)).collect();
        let xc = &cols[x];
        if xc.bucket.is_some() || xc.bin_width.is_some() || xc.is_time() || xc.is_num() && !xc.role("raw") {
            let mut keys: Vec<Value> = sets.iter().map(|s| s.key.clone()).collect();
            keys.sort_by(by_value);
            let mut by: HashMap<String, Spread> = sets.into_iter().map(|s| (key_of(&s.key), s)).collect();
            sets = fill_keys(xc, keys).into_iter().map(|k| by.remove(&key_of(&k)).unwrap_or(Spread { key: k, ..Spread::default() })).collect();
        } else if c.ask.get("query").is_some() && !c.ask["query"]["sort"].as_array().is_some_and(|s| !s.is_empty()) {
            sets.sort_by(|a, b| b.mid.total_cmp(&a.mid));
        }
        let per: Vec<String> = others.iter().map(|&i| match &cols[i].bucket {
            Some(b) => b.replace('_', " "),
            None => small(cols[i].label.split(" \u{2192} ").next().unwrap_or_default()),
        }).collect();
        let all = sets.len();
        sets.truncate(MOST);
        Boxes { x, y, sets, all, cut: cut.join(", "), others, per: per.join(" and ") }
    }
    fn name(&self, c: &Chart, k: &Value) -> String {
        let xc = &c.res.cols[self.x];
        match (xc.unit(), k.as_str()) {
            (Some(u), Some(k)) => date(k, Some(u), false),
            _ => c.opts.name(k, xc),
        }
    }
    pub fn say(&self, c: &Chart) -> Option<Say> {
        let real: Vec<&Spread> = self.sets.iter().filter(|s| s.n > 0).collect();
        let mut top = *real.get(1).and(real.first())?;
        for s in &real {
            top = if s.mid > top.mid { s } else { top };
        }
        let col = &c.res.cols[self.y];
        let per = if self.per.is_empty() { String::new() } else { format!(" per {}", self.per) };
        Some(Say { big: self.name(c, &top.key), pc: None, note: format!("{} median {}{per}, the highest", brief(top.mid, col, c.opts.fmt(col), 1), small(&col.label)) })
    }
    pub fn draw(self, c: &Rc<Chart>, w: f64, full: f64, act: Option<Act>) -> (Sketch, Option<Find>) {
        let (o, col) = (&c.opts, &c.res.cols[self.y]);
        let mut g = Sketch::default();
        let real = || self.sets.iter().filter(|s| s.n > 0);
        let mut notes = Vec::new();
        if real().next().is_none() {
            notes.push(NONE.to_string());
        }
        if self.all > self.sets.len() {
            notes.push(format!("Showing the first {} of {} boxes.", self.sets.len(), num(self.all as f64, 0, 0)));
        }
        if let (true, Some(n)) = (c.res.truncated, c.res.limit) {
            notes.push(format!("Based on the first {} rows only.", num(n as f64, 0, 0)));
        }
        let h = full - note(&mut g, &notes.join(" "), w, full);
        if real().next().is_none() || w <= 40.0 || h <= 22.0 {
            return (g, None);
        }
        let hue = series(Some(c.slots.get(&format!("m:{}", col.name)).copied().unwrap_or(0)));
        let (mut lo, mut hi) = real().fold((f64::INFINITY, f64::NEG_INFINITY), |a, s| (a.0.min(s.min), a.1.max(s.max)));
        // Kotak dibaca dari letaknya, bukan panjangnya, jadi sumbunya boleh tidak mulai dari nol.
        if o.zero || lo >= 0.0 && lo < hi * 0.4 {
            lo = lo.min(0.0);
        }
        if o.zero || hi <= 0.0 && hi > lo * 0.4 {
            hi = hi.max(0.0);
        }
        let xc = &c.res.cols[self.x];
        let x = Axis { col: xc.clone(), keys: self.sets.iter().map(|s| s.key.clone()).collect(), ordered: false };
        let fr = Frame::new(Plan { x: &x, n: self.sets.len(), lo, hi, whole: false, top: 10.0, last: None }, w, h, col, o);
        let mark = act.filter(|a| a.on == On::Mark);
        fr.grid(&mut g, w, mark.map(|a| a.i));
        let thick = (fr.band * 0.62).min((w * 0.045).clamp(24.0, 54.0)).max(2.0);
        let r = (fr.band / 6.0).clamp(1.5, 3.5);
        for (i, s) in self.sets.iter().enumerate().filter(|(_, s)| s.n > 0) {
            let part = running(&s.key, xc.unit());
            let dim = |c: AdaptiveColor| if part { fade(c, 0.5, 0.5) } else { c };
            let (cx, a, tip) = (fr.x(i), fr.x(i) - thick / 2.0, thick * 0.24);
            if !s.few {
                let (y, tall) = (fr.y(s.q3), (fr.y(s.q1) - fr.y(s.q3)).max(0.5));
                let (hi, lo) = (fr.y(s.hi), fr.y(s.lo));
                g.blunt(format!("M{cx:.1} {hi:.1}V{y:.1}M{cx:.1} {:.1}V{lo:.1}M{:.1} {hi:.1}h{:.1}M{:.1} {lo:.1}h{:.1}", y + tall, cx - tip, tip * 2.0, cx - tip, tip * 2.0), dim(hue), 1.5);
                let d = round(a, y, thick, tall, [3.0_f64.min(thick / 4.0).min(tall / 2.0); 4]);
                g.fill(d.clone(), dim(tint(hue)));
                g.blunt(d, dim(hue), 1.5);
            }
            g.blunt(format!("M{a:.1} {0:.1}H{1:.1}", fr.y(s.mid), a + thick), dim(hue), 3.0);
            g.fill(s.dots.iter().map(|d| circle(cx, fr.y(d.0), r)).collect::<String>(), dim(fade(hue, 0.72, 0.88)));
        }
        if let Some((i, v)) = mark.and_then(|a| Some((a.i, self.sets.get(a.i)?.dots.get(a.s?)?.0))) {
            g.dot(fr.x(i), fr.y(v), r + 2.0, hue);
        }
        write_tags(&mut g, &fr.tags, |i| if fr.tags.edge { fr.left + i as f64 * fr.band } else { fr.x(i) }, fr.top + fr.high + 15.0, w);

        let c2 = c.clone();
        let find: Find = Rc::new(move |px, py| {
            if py > h {
                return None;
            }
            let i = fr.slot(px, self.sets.len());
            let s = Some(&self.sets[i]).filter(|s| s.n > 0)?;
            let far = |d: &(f64, usize)| (fr.y(d.0) - py).abs();
            let dot = (0..s.dots.len()).filter(|_| (px - fr.x(i)).abs() < 9.0).filter(|&k| far(&s.dots[k]) < 9.0).min_by(|a, b| far(&s.dots[*a]).total_cmp(&far(&s.dots[*b])));
            let (cols, o) = (&c2.res.cols, &c2.opts);
            let told = |v: f64| value(v, &cols[self.y], o.fmt(&cols[self.y]));
            let row = |v: f64, name: &str| TipRow::new((name == "median").then_some(hue), told(v), name);
            let tip = match dot.map(|k| s.dots[k]) {
                Some((v, r)) => {
                    let mut names = vec![self.name(&c2, &s.key)];
                    names.extend(self.others.iter().map(|&i| match (&c2.res.rows[r][i], &cols[i].bucket) {
                        (Value::String(v), Some(b)) => date(v, Some(b), false),
                        (v, _) => o.name(v, &cols[i]),
                    }));
                    Tip { title: names.join(", "), rows: vec![TipRow::new(Some(hue), told(v), &cols[self.y].label)], foot: if s.few { String::new() } else { "Far from the other values".into() } }
                }
                None => {
                    let rows = if s.few {
                        vec![row(s.max, "highest"), row(s.mid, "median"), row(s.min, "lowest")]
                    } else {
                        vec![row(s.max, "highest"), row(s.q3, "a quarter are above"), row(s.mid, "median"), row(s.q1, "a quarter are below"), row(s.min, "lowest")]
                    };
                    let per = if self.per.is_empty() { String::new() } else { format!(", one per {}", self.per) };
                    Tip { title: self.name(&c2, &s.key), rows, foot: count(s.n as i64, "value") + &per + if s.few { ". Too few for a box." } else { "" } }
                }
            };
            let from = match dot.map(|k| s.dots[k].1) {
                Some(r) => Dot::row(&c2, r, Some(self.y)),
                None => Dot { dims: vec![(self.x, s.key.clone())], metric: None },
            };
            Some(Hit { act: Act::mark(i, dot), tip: Some(tip), dot: Some(from), toggle: None })
        });
        (g, Some(find))
    }
}

// Titik

/// Dua ukuran berhadapan. Titik terdekat yang ditunjuk.
pub fn scatter(c: &Rc<Chart>, m: &Rc<Model>, w: f64, full: f64, act: Option<Act>) -> (Sketch, Option<Find>) {
    let (cols, rows) = (&c.res.cols, &c.res.rows);
    let (x, y, by) = (c.pick.x.unwrap_or(0), c.pick.ys[0], c.pick.by);
    let (xc, yc) = (&cols[x], &cols[y]);
    let mut g = Sketch::default();
    let (mut top, mut legend_find) = (0.0, None);
    if m.series.len() > 1
        && let Some((sketch, find, tall)) = legend(&m.series.iter().map(|s| Chip::of(s, false)).collect::<Vec<_>>(), None, w, full, false, None, act)
    {
        g.place(sketch, 0.0, 0.0);
        (top, legend_find) = (tall + 6.0, Some(find));
    }
    let h = full - top;
    if w <= 60.0 || h <= 60.0 {
        return (g, legend_find);
    }
    // Titik: letaknya, kelompoknya, dan nomor barisnya.
    let pts: Vec<(f64, f64, usize, usize)> = rows.iter().enumerate().filter_map(|(k, r)| {
        let key = by.map(|b| key_of(&r[b])).unwrap_or_default();
        Some((number(&r[x])?, number(&r[y])?, m.series.iter().position(|s| s.key == key).unwrap_or(m.series.len() - 1), k))
    }).collect();
    let span = |v: &dyn Fn(&(f64, f64, usize, usize)) -> f64| {
        let (lo, hi) = pts.iter().map(v).fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| (a.0.min(v), a.1.max(v)));
        if pts.is_empty() { (0.0, 1.0) } else if lo >= 0.0 && lo < hi * 0.4 { (0.0, hi) } else { (lo, hi) }
    };
    let ((x0, x1), (y0, y1)) = (span(&|p| p.0), span(&|p| p.1));
    let (sx, sy) = (nice(x0, x1, (w / 110.0).floor().max(2.0), false), nice(y0, y1, (h / 56.0).floor().max(2.0), false));
    let fx = axis(sx.lo.abs().max(sx.hi.abs()), xc, c.opts.fmt(xc));
    let fy = axis(sy.lo.abs().max(sy.hi.abs()), yc, c.opts.fmt(yc));
    let (left, right, head, bottom) = (most(sy.ticks.iter().map(|t| w11(&fy(*t)))).ceil() + 12.0, 14.0, 26.0, 38.0);
    let at = {
        let (xl, xh, yl, yh) = (sx.lo, sx.hi, sy.lo, sy.hi);
        move |p: (f64, f64)| (left + (p.0 - xl) / (xh - xl) * (w - left - right), head + (1.0 - (p.1 - yl) / (yh - yl)) * (h - head - bottom))
    };
    let mut p = Sketch::default();
    for t in &sy.ticks {
        let y = at((0.0, *t)).1;
        p.line(left, y.round() + 0.5, w - right, y.round() + 0.5, if *t == 0.0 { EDGE } else { LINE2 });
        p.text(&fy(*t), left - 8.0, y + 4.0, 500, 11.0, INK2, Side::Right);
    }
    p.text(&clip(&yc.label, w, 600, 11.0), 0.0, 11.0, 600, 11.0, INK2, Side::Left);
    for t in &sx.ticks {
        p.text(&fx(*t), at((*t, 0.0)).0, h - bottom + 17.0, 500, 11.0, INK2, Side::Middle);
    }
    p.text(&clip(&xc.label, w - right, 600, 11.0), w - right, h - 4.0, 600, 11.0, INK2, Side::Right);
    // Titik digambar sebagai satu bentuk per kelompok supaya ribuan titik tetap ringan.
    let many = pts.len() > 600;
    for (k, s) in m.series.iter().enumerate() {
        let mut d = String::new();
        for (px, py) in pts.iter().filter(|p| p.2 == k).map(|p| at((p.0, p.1))) {
            let _ = d.write_str(&circle(px, py, if many { 2.5 } else { 4.0 }));
        }
        p.fill(d, if many { fade(series(s.slot), 0.45, 0.45) } else { fade(series(s.slot), 0.72, 0.88) });
    }
    if let Some(q) = act.filter(|a| a.on == On::Mark).and_then(|a| pts.get(a.i)) {
        let (px, py) = at((q.0, q.1));
        p.dot(px, py, 6.0, series(m.series[q.2].slot));
    }
    g.place(p, 0.0, top);

    let (c2, m2) = (c.clone(), m.clone());
    // Tanpa pemecah warna, titiknya disebut dengan nama barisnya kalau ada.
    let named = by.or(cols.iter().position(|c| c.means("name") || c.role("dim")));
    let find: Find = Rc::new(move |px, py| {
        let far = |p: &(f64, f64, usize, usize)| {
            let (a, b) = at((p.0, p.1));
            (a - px).powi(2) + (b - py).powi(2)
        };
        let i = (0..pts.len()).map(|i| (i, far(&pts[i]))).filter(|p| p.1 < 26.0 * 26.0).min_by(|a, b| a.1.total_cmp(&b.1))?.0;
        let (r, cols, o) = (&c2.res.rows[pts[i].3], &c2.res.cols, &c2.opts);
        let told = |i: usize| show(&r[i], &cols[i], o.fmt(&cols[i]));
        let title = match named {
            Some(i) if r[i].is_null() && by.is_some() => "(empty)".into(),
            Some(i) => show(&r[i], &cols[i], &Fmt::default()),
            None => String::new(),
        };
        let rows = vec![TipRow::new(Some(series(m2.series[pts[i].2].slot)), told(y), &cols[y].label), TipRow::new(None, told(x), &cols[x].label)];
        Some(Hit { act: Act::mark(i, None), tip: Some(Tip { title, rows, foot: String::new() }), dot: Some(Dot::row(&c2, pts[i].3, Some(y))), toggle: None })
    });
    (g, if top > 0.0 { stack_find(legend_find, Some(find), top) } else { Some(find) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{Card, Res};
    use serde_json::json;

    #[test]
    fn steps_start_where_the_last_one_stopped() {
        let v = [Some(10.0), None, Some(-4.0), Some(7.0)];
        let at = |l: &[Step]| l.iter().map(|s| (s.i, s.from, s.to, s.whole)).collect::<Vec<_>>();
        assert_eq!(at(&ladder(&v, false, true)), [(Some(0), 0.0, 10.0, false), (Some(2), 10.0, 6.0, false), (Some(3), 6.0, 13.0, false), (None, 0.0, 13.0, true)]);
        assert_eq!(at(&ladder(&v, true, false)), [(Some(0), 0.0, 10.0, true), (Some(2), 10.0, -4.0, false), (Some(3), -4.0, 7.0, false)]);
        assert!(ladder(&[None], false, true).is_empty());
    }

    #[test]
    fn boxes_match_excel_and_leave_out_the_running_month() {
        let s = spread(Value::Null, [1.0, 2.0, 3.0, 4.0, 5.0, 40.0].iter().map(|v| (*v, 0)).collect(), true);
        assert_eq!((s.q1, s.mid, s.q3, s.lo, s.hi), (2.25, 3.5, 4.75, 1.0, 5.0));
        assert_eq!(s.dots, [(40.0, 0)]);

        crate::format::set_prefs("2026-12-24 10:00:00", &Default::default());
        let rows: Vec<Value> = ["Bali", "Solo"].iter().flat_map(|c| (7..=12).map(move |m| json!([c, format!("2026-{m:02}-01"), m * 10]))).collect();
        let res: Res = serde_json::from_value(json!({ "cols": [{ "name": "c", "label": "City", "ty": "text", "role": "dim" }, { "name": "m", "label": "Month", "ty": "date", "role": "dim", "bucket": "month" }, { "name": "n", "label": "Orders", "ty": "int", "role": "metric" }], "rows": rows })).unwrap();
        let card = Card { viz: json!({ "type": "box" }), ask: json!({ "query": { "aggs": [{ "fn": "count" }] } }), ..Card::default() };
        let c = chart(Rc::new(res), &card, "kotak");
        let b = Boxes::new(&c);
        assert_eq!((b.sets.len(), b.sets[0].n, b.sets[0].max, b.cut.as_str()), (2, 5, 110.0, "Dec 2026"));
        assert_eq!(b.say(&c).unwrap().note, "90 median orders per month, the highest");
    }
}
