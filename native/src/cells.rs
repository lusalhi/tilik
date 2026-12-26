//! Peta panas, aliran, komposisi, dan pai.
use crate::data::Col;
use crate::format::{brief, date, number, show};
use crate::look::*;
use crate::model::*;
use crate::plot::*;
use crate::sketch::{Side, Sketch, round, through};
use nsh_core::prelude::AdaptiveColor;
use serde_json::Value;
use std::collections::HashMap;
use std::rc::Rc;

fn most(it: impl Iterator<Item = f64>) -> f64 {
    it.fold(0.0, f64::max)
}
fn value(v: f64, c: &Col, o: &Opts) -> String {
    show(&Value::from(v), c, o.fmt(c))
}
fn pct(a: f64, b: f64) -> String {
    if b == 0.0 { "\u{2013}".into() } else { crate::format::num(a / b * 100.0, 0, if a / b < 0.1 { 1 } else { 0 }) + "%" }
}

/// Tingkat warna menurut nilainya, paling banyak lima: makin tua warnanya, makin besar nilainya.
#[derive(Default)]
pub struct Levels {
    pub cuts: Vec<f64>,
    whole: bool,
}
impl Levels {
    /// Batas yang jaraknya sama, dengan angka bulat supaya keterangannya enak dibaca.
    pub fn even(vals: &[f64]) -> Levels {
        let (lo, hi) = vals.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| (a.0.min(*v), a.1.max(*v)));
        let whole = vals.iter().all(|v| v.fract() == 0.0);
        let mut cuts = Vec::new();
        for k in (1..=6).rev().filter(|_| hi > lo) {
            cuts = nice(lo, hi, k as f64, whole).ticks.into_iter().filter(|t| *t > lo && *t <= hi).collect();
            if cuts.len() <= 4 {
                break;
            }
        }
        cuts.truncate(4);
        Levels { cuts, whole }
    }
    /// Batas di celah antara nilai-nilai yang berdekatan. Dipakai peta, karena satu wilayah sering jauh lebih besar dari yang lain
    /// dan batas yang jaraknya sama membuat sisanya sewarna semua.
    pub fn apart(vals: &[f64]) -> Levels {
        let whole = vals.iter().all(|v| v.fract() == 0.0);
        let mut v = vals.to_vec();
        v.sort_by(f64::total_cmp);
        v.dedup();
        // Ribuan nilai cukup diwakili sebagian, asal yang terkecil dan terbesarnya ikut.
        if v.len() > 300 {
            v = (0..300).map(|i| v[i * (v.len() - 1) / 299]).collect();
        }
        let cuts = clusters(&v, 5).into_iter().map(|i| between(v[i - 1], v[i])).collect();
        Levels { cuts, whole }
    }
    /// Tingkat ini di deretan warnanya, dari 0 sampai 4.
    fn depth(&self, level: usize) -> f32 {
        if self.cuts.is_empty() { 2.0 } else { level as f32 * 4.0 / self.cuts.len() as f32 }
    }
    fn ink(&self, level: usize) -> AdaptiveColor {
        shade(self.depth(level))
    }
    /// Apakah warnanya sudah terlalu tua untuk tulisan biasa, jadi perlu ON_SHADE.
    pub fn deep(&self, v: f64) -> bool {
        self.depth(self.level(v)) > 2.5
    }
    fn level(&self, v: f64) -> usize {
        self.cuts.iter().filter(|t| v >= **t).count()
    }
    pub fn of(&self, v: f64) -> AdaptiveColor {
        self.ink(self.level(v))
    }
    /// Keterangan warnanya, setinggi 18. Kalau tidak muat sebaris, tinggal deretan warna dengan batas di kedua ujungnya.
    /// none: ada bagian tanpa data yang juga perlu disebut.
    pub fn key(&self, g: &mut Sketch, c: &Chart, vc: &Col, w: f64, y: f64, none: bool) {
        let (Some(first), Some(last)) = (self.cuts.first(), self.cuts.last()) else { return };
        let f = c.opts.fmt(vc);
        let say = |v: f64| brief(v, vc, f, 1);
        let mut steps = vec![(format!("Under {}", say(*first)), self.ink(0))];
        for (i, t) in self.cuts.windows(2).enumerate() {
            let one = if self.whole && f.style.is_none() && t[1].abs() < 1000.0 { 1.0 } else { 0.0 };
            steps.push((format!("{} to {}", say(t[0]), say(t[1] - one)), self.ink(i + 1)));
        }
        steps.push((format!("{} and more", say(*last)), self.ink(self.cuts.len())));
        let few = steps.len();
        if none {
            steps.push(("No data".into(), WASH));
        }
        let small = |t: &str| wide(t, 500, 12.0);
        let line = base(y, 18.0, 12.0);
        if steps.iter().map(|t| small(&t.0) + 30.0).sum::<f64>() + small(&vc.label) <= w {
            g.text(&vc.label, 0.0, line, 450, 12.0, INK2, Side::Left);
            let mut x = wide(&vc.label, 450, 12.0) + 14.0;
            for (t, ink) in &steps {
                swatch(g, x, y + 9.0, *ink);
                g.text(t, x + 16.0, line, 450, 12.0, INK2, Side::Left);
                x += 16.0 + wide(t, 450, 12.0) + 14.0;
            }
        } else {
            let (a, b) = (format!("<{}", say(*first)), format!("{}+", say(*last)));
            g.text(&a, 0.0, line, 450, 12.0, INK2, Side::Left);
            let mut x = wide(&a, 450, 12.0) + 7.0;
            for (_, ink) in &steps[..few] {
                swatch(g, x, y + 9.0, *ink);
                x += 13.0;
            }
            g.text(&b, x + 4.0, line, 450, 12.0, INK2, Side::Left);
            x += 4.0 + wide(&b, 450, 12.0) + 14.0;
            if none && x + 16.0 + wide("No data", 450, 12.0) <= w {
                swatch(g, x, y + 9.0, WASH);
                g.text("No data", x + 16.0, line, 450, 12.0, INK2, Side::Left);
            }
        }
    }
}
/// Bagi nilai yang sudah urut jadi paling banyak k kelompok yang isinya paling berdekatan (Jenks). Hasilnya awal tiap kelompok
/// setelah yang pertama.
fn clusters(v: &[f64], k: usize) -> Vec<usize> {
    let (n, k) = (v.len(), k.min(v.len()));
    if k < 2 {
        return Vec::new();
    }
    let (mut sum, mut two) = (vec![0.0], vec![0.0]);
    let mid = v[n / 2];
    for x in v.iter().map(|x| x - mid) {
        sum.push(sum[sum.len() - 1] + x);
        two.push(two[two.len() - 1] + x * x);
    }
    // Seberapa jauh isi v[a..b] dari rata-ratanya.
    let far = |a: usize, b: usize| (two[b] - two[a] - (sum[b] - sum[a]).powi(2) / (b - a) as f64).max(0.0);
    let mut best: Vec<f64> = (0..=n).map(|b| if b == 0 { 0.0 } else { far(0, b) }).collect();
    let mut from = Vec::new();
    for g in 1..k {
        let (mut next, mut at) = (vec![f64::INFINITY; n + 1], vec![0; n + 1]);
        for b in g + 1..=n {
            for a in g..b {
                let t = best[a] + far(a, b);
                if t < next[b] {
                    (next[b], at[b]) = (t, a);
                }
            }
        }
        best = next;
        from.push(at);
    }
    let mut b = n;
    let mut out: Vec<usize> = from.iter().rev().map(|at| {
        b = at[b];
        b
    }).collect();
    out.reverse();
    out
}
/// Angka paling bulat yang lebih dari a dan paling besar b.
pub fn between(a: f64, b: f64) -> f64 {
    let mut mag = 10f64.powf(a.abs().max(b.abs()).max(1e-12).log10().ceil());
    for _ in 0..40 {
        for step in [1.0, 0.5, 0.2, 0.1].map(|s| s * mag) {
            let t: f64 = format!("{:.11e}", (b / step + 1e-9).floor() * step).parse().unwrap_or(b);
            if t > a && t <= b {
                return t;
            }
        }
        mag /= 10.0;
    }
    b
}

const MANY_ROWS: usize = 60;
const MANY_COLS: usize = 62;

/// Dua kelompok sebagai kisi kotak: makin tua warnanya, makin besar nilainya.
pub struct Cells {
    row: usize,
    col: usize,
    val: usize,
    ys: Vec<Value>,
    xs: Vec<Value>,
    cells: Vec<(usize, usize, f64)>,
    levels: Levels,
    best: Option<usize>,
}
impl Cells {
    pub fn new(c: &Chart) -> Cells {
        let (cols, rows, dims) = (&c.res.cols, &c.res.rows, &c.pick.dims);
        let col = c.across();
        let row = dims.iter().copied().find(|i| *i != col).unwrap_or(dims[0]);
        let val = c.pick.ys.first().copied().unwrap_or(0);
        let axis = |i: usize| {
            let mut seen = std::collections::HashSet::new();
            let mut keys: Vec<Value> = rows.iter().map(|r| &r[i]).filter(|v| seen.insert(key_of(v))).cloned().collect();
            keys.sort_by(by_value);
            fill_keys(&cols[i], keys)
        };
        let (ys, xs) = (axis(row), axis(col));
        let at: HashMap<(String, String), f64> = rows.iter().filter_map(|r| Some(((key_of(&r[row]), key_of(&r[col])), number(&r[val])?))).collect();
        let mut cells = Vec::new();
        for (i, y) in ys.iter().take(MANY_ROWS).enumerate() {
            for (j, x) in xs.iter().take(MANY_COLS).enumerate() {
                if let Some(v) = at.get(&(key_of(y), key_of(x))) {
                    cells.push((i, j, *v));
                }
            }
        }
        let levels = Levels::even(&cells.iter().map(|c| c.2).collect::<Vec<_>>());
        let best = peak(&cells.iter().map(|c| Some(c.2)).collect::<Vec<_>>());
        Cells { row, col, val, ys, xs, cells, levels, best }
    }
    fn full(&self, c: &Chart, k: usize) -> String {
        let (i, j, _) = self.cells[k];
        format!("{}, {}", c.opts.name(&self.ys[i], &c.res.cols[self.row]), c.opts.name(&self.xs[j], &c.res.cols[self.col]))
    }
    pub fn say(&self, c: &Chart) -> Option<Say> {
        let (k, vc) = (self.best?, &c.res.cols[self.val]);
        Some(Say { big: self.full(c, k), pc: None, note: format!("{} {}, the highest", value(self.cells[k].2, vc, &c.opts), small(&vc.label)) })
    }
    pub fn draw(self, c: &Rc<Chart>, w: f64, room: f64, act: Option<Act>) -> Vec<Part> {
        let (o, vc) = (&c.opts, &c.res.cols[self.val]);
        let tag = |k: &Value, c: &Col| match c.bucket.as_deref() {
            _ if k.is_null() => "\u{2013}".to_string(),
            Some("day_of_week" | "month_of_year") => o.name(k, c).chars().take(3).collect(),
            Some("hour_of_day") => format!("{:0>2}", k.to_string()),
            Some(b) if !b.contains("_of_") => date(k.as_str().unwrap_or_default(), Some(b), true),
            _ => o.name(k, c),
        };
        let small = |t: &str| wide(t, 500, 12.0);
        let ys = &self.ys[..self.ys.len().min(MANY_ROWS)];
        let xs = &self.xs[..self.xs.len().min(MANY_COLS)];
        let key_h = if !self.levels.cuts.is_empty() && room >= 130.0 { 24.0 } else { 0.0 };
        let h = (room - 18.0 - key_h).max(1.0).min(ys.len() as f64 * 58.0);
        let row_t: Vec<String> = ys.iter().map(|k| clip(&tag(k, &c.res.cols[self.row]), (w * 0.3).max(40.0), 500, 12.0)).collect();
        let col_t: Vec<String> = xs.iter().map(|k| clip(&tag(k, &c.res.cols[self.col]), 90.0, 500, 12.0)).collect();
        let left = most(row_t.iter().map(|t| small(t))).ceil() + 10.0;
        // Baris boleh setipis 5px. Namanya ditulis selang-seling kalau terlalu rapat, dan nama kolomnya selalu terlihat di bawah kisinya.
        let (nr, nc) = (ys.len().max(1) as f64, xs.len().max(1) as f64);
        let cw = (w - left) / nc;
        let ch = (h.max(nr * 5.0) / nr).min(58.0);
        let (skip, need) = ((13.0 / ch).ceil() as usize, ((most(col_t.iter().map(|t| small(t))) + 6.0) / cw).ceil().max(1.0) as usize);
        let space = if cw.min(ch) < 13.0 { 1.5 } else { 3.0 };
        let mut g = Sketch::default();
        for (i, t) in row_t.iter().enumerate().filter(|(i, _)| i % skip == 0) {
            g.text(t, 0.0, ((i as f64 + 0.5) * ch + 3.0).min(ch * nr - 1.0).max(9.0), 500, 12.0, INK2, Side::Left);
        }
        let (bw, bh) = ((cw - space).max(1.0), (ch - space).max(1.0));
        for (i, j, v) in &self.cells {
            g.rect(left + *j as f64 * cw, *i as f64 * ch, bw, bh, (cw / 4.0).min(ch / 4.0).min(4.0), self.levels.of(*v));
        }
        if let Some((i, j, _)) = act.map(|a| a.i).or(self.best).and_then(|k| self.cells.get(k)).filter(|_| o.spot) {
            g.stroke(round(left + *j as f64 * cw, *i as f64 * ch, bw, bh, [(ch / 4.0).min(4.0); 4]), SPOT, if ch < 13.0 { 2.0 } else { 3.0 });
        }
        let mut foot = Sketch::default();
        for (j, t) in col_t.iter().enumerate().filter(|(j, _)| j % need == 0) {
            foot.text(t, (left + (j as f64 + 0.5) * cw - 1.5).min(w - small(t) / 2.0), 13.0, 500, 12.0, INK2, Side::Middle);
        }
        if key_h > 0.0 {
            self.levels.key(&mut foot, c, vc, w, 18.0 + 6.0, false);
        }
        let (c2, tall) = (c.clone(), ch * nr);
        let find: Find = Rc::new(move |x, y| {
            let (i, j) = ((y / ch).floor(), ((x - left) / cw).floor());
            let k = self.cells.iter().position(|c| c.0 as f64 == i && c.1 as f64 == j)?;
            let (v, vc) = (self.cells[k].2, &c2.res.cols[self.val]);
            let tip = Tip { title: self.full(&c2, k), rows: vec![TipRow::new(Some(self.levels.of(v)), value(v, vc, &c2.opts), &vc.label)], foot: String::new() };
            let dot = Dot { dims: vec![(self.row, self.ys[self.cells[k].0].clone()), (self.col, self.xs[self.cells[k].1].clone())], metric: Some((self.val, Some(v))) };
            Some(Hit { act: Act::mark(k, None), tip: Some(tip), dot: Some(dot), toggle: None })
        });
        vec![Part { h, tall: tall.max(h.min(tall)), sketch: g, find: Some(find), ..Part::default() }, Part { y: h.min(tall), h: 18.0 + key_h, tall: 18.0 + key_h, sketch: foot, ..Part::default() }]
    }
}

const SIDE: usize = 6;
#[derive(Clone)]
struct End {
    raw: Value,
    keys: Vec<String>,
    name: String,
    v: f64,
    rest: bool,
    slot: Option<usize>,
}
/// Dari mana ke mana: tebal pita sebanding dengan nilainya.
pub struct Streams {
    left: Vec<End>,
    right: Vec<End>,
    links: Vec<(usize, usize, f64)>,
    total: f64,
    x: usize,
    by: usize,
    val: usize,
}
impl Streams {
    pub fn new(c: &Chart) -> Streams {
        let (x, val) = (c.pick.x.unwrap_or(0), c.pick.ys.first().copied().unwrap_or(0));
        let by = c.pick.dims.iter().copied().find(|i| *i != x).unwrap_or(x);
        let rows: Vec<(&Value, &Value, f64)> = c.res.rows.iter().map(|r| (&r[x], &r[by], number(&r[val]).unwrap_or(0.0))).filter(|r| r.2 > 0.0).collect();
        // Isi satu sisi, terbesar dulu. Yang ketujuh dan seterusnya digabung jadi satu.
        let side = |i: usize, pick: &dyn Fn(&(&Value, &Value, f64)) -> Value| {
            let mut all: Vec<End> = Vec::new();
            for r in &rows {
                let (k, v) = (pick(r), r.2);
                let key = key_of(&k);
                match all.iter_mut().find(|e| e.keys[0] == key) {
                    Some(e) => e.v += v,
                    None => all.push(End { raw: k.clone(), keys: vec![key], name: c.opts.name(&k, &c.res.cols[i]), v, rest: false, slot: None }),
                }
            }
            let turn: Vec<String> = all.iter().map(|e| e.keys[0].clone()).collect();
            all.sort_by(|a, b| b.v.total_cmp(&a.v));
            if all.len() > SIDE {
                let rest = all.split_off(SIDE - 1);
                all.push(End { raw: Value::Null, name: format!("Other ({})", rest.len()), v: rest.iter().map(|e| e.v).sum(), keys: rest.into_iter().flat_map(|e| e.keys).collect(), rest: true, slot: None });
            }
            (all, turn)
        };
        let ((mut left, turn), (right, _)) = (side(x, &|r| r.0.clone()), side(by, &|r| r.1.clone()));
        let of = |list: &[End], k: &Value| list.iter().position(|e| e.keys.contains(&key_of(k))).unwrap_or(0);
        let mut links: Vec<(usize, usize, f64)> = Vec::new();
        for (a, b, v) in &rows {
            let (a, b) = (of(&left, a), of(&right, b));
            match links.iter_mut().find(|l| l.0 == a && l.1 == b) {
                Some(l) => l.2 += v,
                None => links.push((a, b, *v)),
            }
        }
        links.sort_by_key(|l| (l.0, l.1));
        // Warna dibagi menurut urutan datanya, sama seperti grafik lain, supaya satu nama tidak ganti warna antar kartu.
        let mut slots = c.slots.clone();
        let mut order: Vec<Series> = turn.iter().filter(|k| left.iter().any(|e| !e.rest && e.keys[0] == **k)).map(|k| Series { key: k.clone(), ..Series::default() }).collect();
        paint(&mut order, &mut slots);
        for s in order {
            if let Some(e) = left.iter_mut().find(|e| !e.rest && e.keys[0] == s.key) {
                e.slot = s.slot;
            }
        }
        Streams { total: rows.iter().map(|r| r.2).sum(), left, right, links, x, by, val }
    }
    fn path(&self, l: &(usize, usize, f64)) -> String {
        format!("{} to {}", self.left[l.0].name, self.right[l.1].name)
    }
    pub fn say(&self, c: &Chart) -> Option<Say> {
        let real = self.links.iter().filter(|l| !self.left[l.0].rest && !self.right[l.1].rest);
        let best = real.fold(None, |b: Option<&(usize, usize, f64)>, l| if b.is_some_and(|b| b.2 >= l.2) { b } else { Some(l) })?;
        Some(Say { big: self.path(best), pc: None, note: format!("{} of {}, the largest flow", pct(best.2, self.total), small(&c.res.cols[self.val].label)) })
    }
    pub fn draw(self, c: &Rc<Chart>, w: f64, room: f64, act: Option<Act>) -> Vec<Part> {
        let vc = &c.res.cols[self.val];
        let f = c.opts.fmt(vc);
        let mut g = Sketch::default();
        if self.links.is_empty() {
            g.text("Nothing to draw. A flow needs values above zero.", 0.0, 16.0, 450, 12.5, INK2, Side::Left);
            return vec![Part { h: room, tall: room, sketch: g, ..Part::default() }];
        }
        if w <= 160.0 || room <= 20.0 {
            return Vec::new();
        }
        let say = |e: &End| format!("{}, {}", brief(e.v, vc, f, 1), pct(e.v, self.total));
        let span = |list: &[End]| most(list.iter().map(|e| wide(&e.name, 600, 13.0).max(wide(&say(e), 500, 12.0)))).min(w * 0.3).ceil() + 12.0;
        let (lw, rw) = (span(&self.left), span(&self.right));
        let x0 = lw + 8.0;
        let x1 = (w - rw - 8.0).max(x0 + 20.0);
        let many = self.left.len().max(self.right.len()) as f64;
        let gap = if many > 1.0 { 14.0 } else { 0.0 };
        let h = room.max(many * 22.0 + 12.0);
        let k = (h - 12.0 - gap * (many - 1.0)).max(0.0) / self.total;
        let pile = |list: &[End]| {
            let mut y = 6.0 + (h - 12.0 - self.total * k - gap * (list.len() as f64 - 1.0)) / 2.0;
            list.iter().map(|e| {
                let at = y;
                y += e.v * k + gap;
                (at, (e.v * k).max(1.0))
            }).collect::<Vec<_>>()
        };
        let (a, b) = (pile(&self.left), pile(&self.right));
        let two = h / many >= 34.0;
        let tall = if two { 34.0 } else { 16.0 };
        // Nama digeser secukupnya supaya tidak saling menimpa saat pitanya tipis.
        let spread = |list: &[(f64, f64)]| {
            let mut ys: Vec<f64> = list.iter().map(|e| e.0 + e.1 / 2.0).collect();
            for i in 1..ys.len() {
                ys[i] = ys[i].max(ys[i - 1] + tall);
            }
            let mut max = h - tall / 2.0;
            for y in ys.iter_mut().rev() {
                *y = y.min(max);
                max = *y - tall;
            }
            ys
        };
        let (mut at_a, mut at_b): (Vec<f64>, Vec<f64>) = (a.iter().map(|e| e.0).collect(), b.iter().map(|e| e.0).collect());
        let bend = (x1 - x0) * 0.48;
        let mut ribbons = Vec::new();
        for l in &self.links {
            let t = l.2 * k;
            ribbons.push((at_a[l.0], at_b[l.1], t));
            at_a[l.0] += t;
            at_b[l.1] += t;
        }
        for (i, (l, (y0, y1, t))) in self.links.iter().zip(&ribbons).enumerate() {
            let on = act.is_none_or(|a| match a.on {
                On::Left => a.i == l.0,
                On::Right => a.i == l.1,
                _ => a.i == i,
            });
            let alpha = if act.is_none() { 0.36 } else if on { 0.75 } else { 0.16 };
            let d = format!("M{x0:.2} {y0:.2}C{:.2} {y0:.2} {:.2} {y1:.2} {x1:.2} {y1:.2}V{:.2}C{:.2} {:.2} {:.2} {:.2} {x0:.2} {:.2}Z", x0 + bend, x1 - bend, y1 + t, x1 - bend, y1 + t, x0 + bend, y0 + t, y0 + t);
            g.fill(d, fade(series(self.left[l.0].slot), alpha, alpha));
        }
        let mut zones = Vec::new();
        for (on, list, at, x, wide_, bar) in [(On::Left, &self.left, &a, 0.0, lw, lw), (On::Right, &self.right, &b, x1 + 18.0, rw, x1)] {
            for (i, (e, y)) in list.iter().zip(spread(at)).enumerate() {
                let (top, high) = at[i];
                g.rect(bar, top, 8.0, high, 2.0, if on == On::Left { series(e.slot) } else { REST });
                g.text(&clip(&e.name, wide_ - 8.0, 600, 13.0), x, y + if two { -3.0 } else { 4.0 }, 600, 13.0, INK, Side::Left);
                if two {
                    g.text(&clip(&say(e), wide_ - 8.0, 500, 12.0), x, y + 13.0, 500, 12.0, INK2, Side::Left);
                }
                zones.push((if on == On::Left { 0.0 } else { x1 }, wide_ + 8.0, top.min(y - tall / 2.0), high.max(tall), on, i));
            }
        }
        let c2 = c.clone();
        let find: Find = Rc::new(move |x, y| {
            let vc = &c2.res.cols[self.val];
            let hit = |on: On, i: usize, title: String, v: f64, color: AdaptiveColor, ends: &[(usize, &End)]| Hit {
                act: Act { i, s: None, on },
                tip: Some(Tip { title, rows: vec![TipRow::new(Some(color), value(v, vc, &c2.opts), &vc.label), TipRow::new(None, pct(v, self.total), "of total")], foot: String::new() }),
                dot: ends.iter().all(|e| !e.1.rest).then(|| Dot { dims: ends.iter().map(|e| (e.0, e.1.raw.clone())).collect(), metric: Some((self.val, Some(v))) }),
                toggle: None,
            };
            if let Some((.., on, i)) = zones.iter().find(|z| x >= z.0 && x < z.0 + z.1 && y >= z.2 && y < z.2 + z.3) {
                let e = if *on == On::Left { &self.left[*i] } else { &self.right[*i] };
                return Some(hit(*on, *i, e.name.clone(), e.v, if *on == On::Left { series(e.slot) } else { REST }, &[(if *on == On::Left { self.x } else { self.by }, e)]));
            }
            if x < x0 || x > x1 {
                return None;
            }
            // Cari letak di sepanjang lengkungnya, lalu lihat pita mana yang ada di ketinggian itu.
            let (mut lo, mut hi) = (0.0, 1.0);
            let curve = |t: f64, a: f64, b: f64, c: f64, d: f64| { let u = 1.0 - t; u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d };
            for _ in 0..24 {
                let m = (lo + hi) / 2.0;
                if curve(m, x0, x0 + bend, x1 - bend, x1) < x { lo = m } else { hi = m }
            }
            let i = ribbons.iter().rposition(|(y0, y1, t)| { let top = curve(lo, *y0, *y0, *y1, *y1); y >= top && y <= top + t })?;
            let l = &self.links[i];
            Some(hit(On::Mark, i, self.path(l), l.2, series(self.left[l.0].slot), &[(self.x, &self.left[l.0]), (self.by, &self.right[l.1])]))
        });
        vec![Part { h: room, tall: h, sketch: g, find: Some(find), ..Part::default() }]
    }
}

/// Warna yang baru dibagikan saat digambar, supaya ikut diingat dan bisa diganti.
pub fn dyed(c: &Chart) -> Vec<(String, usize)> {
    let named = |list: Vec<(String, Option<usize>)>| list.into_iter().filter_map(|(k, s)| Some((k, s?))).collect();
    match (c.opts.kind.as_str(), &c.model) {
        ("flow", _) if c.pick.x.is_some() && !c.res.rows.is_empty() => named(Streams::new(c).left.into_iter().map(|e| (e.keys[0].clone(), e.slot)).collect()),
        ("share" | "pie", Some(m)) if !m.series.is_empty() => named(slices(c, m, if c.opts.kind == "pie" { 7 } else { 6 }).0.into_iter().filter(|p| !p.rest).map(|p| (key_of(&m.x.keys[p.i]), p.slot)).collect()),
        _ => Vec::new(),
    }
}

/// Bagian-bagian dari satu keseluruhan.
pub struct Slice {
    pub name: String,
    pub v: f64,
    pub slot: Option<usize>,
    pub rest: bool,
    /// Letaknya di sumbu.
    i: usize,
}
pub fn slices(c: &Chart, m: &Model, max: usize) -> (Vec<Slice>, f64) {
    let mut list: Vec<(usize, f64)> = m.series[0].values.iter().enumerate().map(|(i, v)| (i, v.unwrap_or(0.0).max(0.0))).filter(|p| p.1 > 0.0).collect();
    let total: f64 = list.iter().map(|p| p.1).sum();
    let mut rest = (0, 0.0);
    if list.len() > max {
        let mut rank = list.clone();
        rank.sort_by(|a, b| b.1.total_cmp(&a.1));
        let keep: Vec<usize> = rank[..max - 1].iter().map(|p| p.0).collect();
        rest = (list.len() - keep.len(), rank[max - 1..].iter().map(|p| p.1).sum());
        list.retain(|p| keep.contains(&p.0));
    }
    let mut keys: Vec<Series> = list.iter().map(|p| Series { key: key_of(&m.x.keys[p.0]), ..Series::default() }).collect();
    paint(&mut keys, &mut c.slots.clone());
    let mut out: Vec<Slice> = list.iter().zip(keys).map(|(p, s)| Slice { name: c.opts.name(&m.x.keys[p.0], &m.x.col), v: p.1, slot: s.slot, rest: false, i: p.0 }).collect();
    if rest.0 > 0 {
        out.push(Slice { name: format!("Other ({})", rest.0), v: rest.1, slot: None, rest: true, i: 0 });
    }
    (out, total)
}
fn slice_dot(c: &Chart, m: &Model, p: &Slice) -> Option<Dot> {
    Dot::at(c, m, p.i, m.series.first()).filter(|_| !p.rest)
}
fn slice_tip(c: &Chart, m: &Model, p: &Slice, total: f64) -> Tip {
    let col = &c.res.cols[m.series[0].ci];
    Tip { title: p.name.clone(), rows: vec![TipRow::new(Some(series(p.slot)), value(p.v, col, &c.opts), &m.series[0].name), TipRow::new(None, pct(p.v, total), "of total")], foot: String::new() }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Tiles,
    List,
    Small,
}
/// Batang yang dibagi-bagi, dengan rincian di bawahnya: berjajar kalau kartunya lebar, daftar kalau sempit, dua kolom ringkas kalau pendek.
pub fn share(c: &Rc<Chart>, m: &Rc<Model>, w: f64, h: f64, act: Option<Act>) -> (Sketch, Option<Find>) {
    let (parts, total) = slices(c, m, 6);
    let mut g = Sketch::default();
    if parts.is_empty() || w <= 0.0 || h <= 0.0 {
        return (g, None);
    }
    let col = &c.res.cols[m.series[0].ci];
    let say = |p: &Slice| value(p.v, col, &c.opts);
    let (n, nf) = (parts.len(), parts.len() as f64);
    let long = |t: &str| wide(t, 500, 13.0);
    let zoomed = (h / 320.0).min(w / 420.0).clamp(1.0, 1.6);
    let cell = most(parts.iter().map(|p| (long(&p.name) + 19.0).max(wide(&say(p), 700, 18.0) + long(&pct(p.v, total)) + 9.0))) + 22.0;
    let (mode, z, bar, cols, some, row) = 'fit: {
        // Sebaris kalau bisa, lalu dua baris. Yang tinggi lebih pas sebagai daftar.
        for z in [zoomed, 1.0] {
            for cols in [n, n.div_ceil(2)] {
                let (bar, rows) = ((h * 0.36).clamp(30.0, 260.0), n.div_ceil(cols) as f64);
                if h < w * 1.05 && cols as f64 * cell * z <= w + 22.0 && bar + 18.0 + rows * 50.0 * z + (rows - 1.0) * 12.0 <= h {
                    break 'fit (Mode::Tiles, z, bar, cols, n, 0.0);
                }
            }
        }
        let line = most(parts.iter().map(|p| long(&p.name) + long(&say(p)) + long(&pct(p.v, total)))) + 50.0;
        for z in [zoomed, 1.0] {
            let bar = (h * 0.22).clamp(28.0, 180.0);
            if (w >= 200.0 || line * z <= w) && bar + 14.0 + nf * 26.0 * z <= h {
                break 'fit (Mode::List, z, bar, 1, n, ((h - bar - 14.0) / nf).min(46.0).floor());
            }
        }
        let (bar, cols) = ((h * 0.2).clamp(18.0, 110.0), if w >= 220.0 { 2 } else { 1 });
        let rest = h - bar - 8.0;
        let room = (rest / 17.0).floor().max(1.0) as usize * cols;
        let row = (rest / n.div_ceil(cols) as f64).min(if h > 240.0 { 32.0 } else { 20.0 }).max(17.0);
        (Mode::Small, 1.0, bar, cols, if n > room { (room - 1).max(1) } else { n }, row.floor())
    };
    let gap = if mode == Mode::Small { 8.0 } else { 14.0 };
    let (bar, cols_f) = (bar.round(), cols as f64);
    let rows = some.div_ceil(cols) as f64;
    let tile_h = 13.0 * z * 1.5 + 9.0 + 18.0 * z * 1.45;
    let used = bar + gap + match mode {
        Mode::Tiles => rows * tile_h + (rows - 1.0) * 12.0,
        _ => rows * row,
    };
    let top = ((h - used) / 2.0).max(0.0);
    let inner = w - (nf - 1.0) * 2.0;
    let mut zones = Vec::new();
    let mut x = 0.0;
    let fits = |p: &Slice| p.v / total * inner > (wide(&pct(p.v, total), 600, 12.0) + 16.0) * z;
    for (i, p) in parts.iter().enumerate() {
        let pw = (p.v / total * inner).max(2.0);
        let (a, b) = (if i == 0 { 6.0 } else { 0.0 }, if i + 1 == n { 6.0 } else { 0.0 });
        let color = series(p.slot);
        g.fill(round(x, top, pw, bar, [a, b, b, a]), if act.is_some_and(|a| a.i == i) { bright(color) } else { color });
        if fits(p) {
            g.text(&pct(p.v, total), x + pw / 2.0, base(top, bar, 12.0 * z), 600, 12.0 * z, if p.rest { CARD } else { on_series(p.slot) }, Side::Middle);
        }
        zones.push((x, x + pw + 2.0, i));
        x += pw + 2.0;
    }
    let y0 = top + bar + gap;
    let names: Vec<String> = parts.iter().map(|p| p.name.clone()).collect();
    let between = if mode == Mode::Small { 14.0 } else { 22.0 };
    let cw = (w - between * (cols_f - 1.0)) / cols_f;
    let size = if mode == Mode::Small { 12.5 } else { 13.0 * z };
    let tags = if mode == Mode::Small { clip_all(&names, |_| w / cols_f - if cols > 1 { 62.0 } else { 54.0 }, 500, 12.5) } else { names };
    for (i, p) in parts.iter().enumerate().take(some) {
        let (cx, line) = ((i % cols) as f64 * (cw + between), (i / cols) as f64);
        if mode == Mode::Tiles {
            let y = y0 + line * (tile_h + 12.0);
            swatch(&mut g, cx, y + size * 0.75, series(p.slot));
            g.text(&clip(&tags[i], cw - 18.0, 450, size), cx + 18.0, base(y, size * 1.5, size), 450, size, INK, Side::Left);
            let big = 18.0 * z;
            let yb = base(y + size * 1.5 + 9.0, big * 1.45, big);
            g.text(&say(p), cx, yb, 650, big, INK, Side::Left);
            if !fits(p) {
                g.text(&pct(p.v, total), cx + wide(&say(p), 650, big) + 8.0, yb, 450, size, INK2, Side::Left);
            }
            continue;
        }
        let y = y0 + line * row;
        swatch(&mut g, cx, y + row / 2.0, series(p.slot));
        let gap = if mode == Mode::Small { 7.0 } else { 9.0 };
        let ty = base(y, row, size);
        let mut right = cx + cw;
        if mode == Mode::List && !fits(p) {
            g.text(&pct(p.v, total), right, ty, 450, size, INK2, Side::Right);
            right -= wide(&pct(p.v, total), 450, size) + gap;
        }
        let v = if mode == Mode::Small { pct(p.v, total) } else { say(p) };
        g.text(&v, right, ty, 650, size, INK, Side::Right);
        right -= wide(&v, 650, size) + gap;
        g.text(&clip(&tags[i], right - cx - 10.0 - gap, 450, size), cx + 10.0 + gap, ty, 450, size, INK, Side::Left);
    }
    if some < n {
        let (cx, line) = ((some % cols) as f64 * (cw + between), (some / cols) as f64);
        g.text(&format!("+{} more", n - some), cx, base(y0 + line * row, row, size), 450, size, INK2, Side::Left);
    }
    let (c2, m2) = (c.clone(), m.clone());
    let find: Find = Rc::new(move |x, y| {
        let i = zones.iter().find(|z| y >= top && y < top + bar && x >= z.0 && x < z.1)?.2;
        Some(Hit { act: Act::mark(i, None), tip: Some(slice_tip(&c2, &m2, &parts[i], total)), dot: slice_dot(&c2, &m2, &parts[i]), toggle: None })
    });
    (g, Some(find))
}

pub fn pie(c: &Rc<Chart>, m: &Rc<Model>, w: f64, h: f64, act: Option<Act>) -> (Sketch, Option<Find>) {
    let (parts, total) = slices(c, m, 7);
    let mut g = Sketch::default();
    if parts.is_empty() || w <= 40.0 {
        return (g, None);
    }
    let col = &c.res.cols[m.series[0].ci];
    let (n, nf) = (parts.len(), parts.len() as f64);
    // Lingkaran dan daftarnya berbagi tempat. Daftar yang tidak muat diringkas, bukan dipotong di tengah barisnya.
    let beside = w > h * 1.25 && (w > 200.0 || h < 150.0);
    let z = (h / if beside { 300.0 } else { 420.0 }).min(w / if beside { 460.0 } else { 300.0 }).clamp(1.0, 1.6);
    let list_room = if beside { h } else { h * 0.55 };
    let row = z * if nf * 26.0 * z <= list_room { 26.0 } else { (list_room / nf).clamp(17.0, 20.0) };
    let d = (if beside { (w * 0.48).min(h) } else { w.min((h * 0.45).max(h - 12.0 - nf * row)) } - 6.0).max(56.0);
    let (big, hole) = (d / 2.0, d / 2.0 * 0.62);
    let room = ((if beside { h } else { h - d - 12.0 }) / row).floor().max(1.0) as usize;
    let some = if n > room { (room - 1).max(1) } else { n };
    let shown = some + (some < n) as usize;
    let gap = if !beside { 12.0 } else if w > 320.0 { 26.0 } else { 12.0 };
    let side = if beside { (260.0 * z).min(w - d - gap) } else { (320.0 * z).min(w) };
    let told = side >= 104.0;
    let size = 13.0 * z;
    let names: Vec<String> = parts.iter().map(|p| p.name.clone()).collect();
    let tags = clip_all(&names, |_| side / z - if told { 62.0 } else { 20.0 }, 500, 13.0);
    let list_h = shown as f64 * row;
    let (px, py, lx, ly) = if beside {
        let x = (w - d - gap - side) / 2.0;
        (x, (h - d) / 2.0, x + d + gap, (h - list_h) / 2.0)
    } else {
        let y = ((h - d - 12.0 - list_h) / 2.0).max(0.0);
        ((w - d) / 2.0, y, (w - side) / 2.0, y + d + 12.0)
    };
    let (cx, cy) = (px + big, py + big);
    let mut a = -std::f64::consts::FRAC_PI_2;
    let mut ends = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        let t = p.v / total * std::f64::consts::TAU;
        let (a0, a1) = (a, a + t);
        a = a1;
        ends.push(a1);
        let gap = if n > 1 { 1.0 } else { 0.0 };
        let steps = ((t * 24.0).ceil() as usize).max(2);
        let arc = |r: f64| (0..=steps).map(move |k| {
            let (from, to) = (a0 + gap / r, a1 - gap / r);
            let ang = from + (to - from) * k as f64 / steps as f64;
            (cx + r * ang.cos(), cy + r * ang.sin())
        });
        let mut pts: Vec<(f64, f64)> = arc(big).collect();
        pts.extend(arc(hole).rev());
        let color = series(p.slot);
        g.fill(through(&pts) + "Z", if act.is_some_and(|a| a.i == i) { bright(color) } else { color });
    }
    let sum = brief(total, col, c.opts.fmt(col), 1);
    let mid = (big * 0.26).min(40.0).min(hole * 1.6 / (wide(&sum, 700, 17.0) / 17.0));
    if mid >= 11.0 {
        g.text(&sum, cx, cy + mid * if d > 110.0 { 0.04 } else { 0.35 }, 700, mid, INK, Side::Middle);
        if d > 110.0 {
            g.text("total", cx, cy + mid * 0.04 + 8.0 + 11.0 * z, 500, 12.0 * z, INK2, Side::Middle);
        }
    }
    for (i, p) in parts.iter().enumerate().take(some) {
        let y = ly + i as f64 * row;
        swatch(&mut g, lx, y + row / 2.0, series(p.slot));
        g.text(&tags[i], lx + 19.0, base(y, row, size), 450, size, INK, Side::Left);
        if told {
            g.text(&pct(p.v, total), lx + side, base(y, row, size), 650, size, INK, Side::Right);
        }
    }
    if some < n {
        g.text(&format!("+{} more", n - some), lx, base(ly + some as f64 * row, row, size), 450, size, INK2, Side::Left);
    }
    let (c2, m2) = (c.clone(), m.clone());
    let find: Find = Rc::new(move |x, y| {
        let (dx, dy) = (x - cx, y - cy);
        let r = dx.hypot(dy);
        if r > big || r < hole {
            return None;
        }
        let mut ang = dy.atan2(dx);
        if ang < -std::f64::consts::FRAC_PI_2 {
            ang += std::f64::consts::TAU;
        }
        let i = ends.iter().position(|e| ang <= *e)?;
        Some(Hit { act: Act::mark(i, None), tip: Some(slice_tip(&c2, &m2, &parts[i], total)), dot: slice_dot(&c2, &m2, &parts[i]), toggle: None })
    });
    (g, Some(find))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_steps_split_where_the_values_do() {
        let cuts = |v: &[f64]| Levels::apart(v).cuts;
        assert_eq!(cuts(&[3.0, 4.0, 5.0, 210.0, 230.0, 990.0, 1010.0, 4900.0, 51000.0]), [200.0, 500.0, 4000.0, 50000.0]);
        assert_eq!((cuts(&[7.0, 7.0]), cuts(&[]), cuts(&[1.0, 2.0])), (vec![], vec![], vec![2.0]));
        assert_eq!((between(-7.0, -3.0), between(-7.0, 3.0), between(0.12, 0.19), between(1234.0, 1301.0)), (-5.0, 0.0, 0.15, 1300.0));
    }
}
