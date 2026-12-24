//! Kartu yang isinya satu angka: angka biasa, tren, dan meteran.
use crate::data::Col;
use crate::format::{Fmt, brief, date, number, running, show, show_n};
use crate::look::*;
use crate::model::*;
use crate::plot::*;
use crate::sketch::{Side, Sketch, circle, round, through, tight_wide};
use nsh_core::prelude::AdaptiveColor;
use serde_json::Value;
use std::rc::Rc;

const TIGHT: f64 = -0.025;

/// Isi kartu angka. `spark`: garis kecil di sebelah judulnya, selebar 93 dan setinggi 32.
#[derive(Default)]
pub struct Kpi {
    pub icon: String,
    pub low: bool,
    pub spark: Option<Sketch>,
    pub sketch: Sketch,
    pub find: Option<Find>,
}

/// Tulisan pendamping ikut membesar, tapi lebih pelan daripada angkanya.
fn zoom(size: f64) -> f64 {
    (size / 44.0).clamp(1.0, 1.7)
}
/// Tinggi judul kartu ditambah jarak ke angkanya. Kartu yang sangat pendek memakai yang lebih rapat.
fn lid(h: f64) -> f64 {
    if h < 110.0 { 30.0 } else { 38.0 }
}
/// Letak lencana: di samping angka, di baris sendiri, atau sebaris dengan kalimat pembandingnya.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Row {
    Side,
    Under,
    Join,
}
#[derive(Debug)]
struct Fit {
    text: String,
    size: f64,
    row: Row,
    z: f64,
    lines: usize,
}
struct Want<'a> {
    w: f64,
    h: f64,
    full: &'a str,
    short: &'a str,
    chip: Option<&'a str>,
    part: Option<f64>,
    max: f64,
}
/// Ukuran angka: sebesar yang muat, paling kecil 28px. below(z, ukuran): tinggi isi di bawah angkanya.
fn fit(q: Want, below: impl Fn(f64, f64) -> f64) -> Fit {
    let Want { w, h, .. } = q;
    let cw = q.chip.map_or(0.0, |c| wide(c, 700, 13.0) + 38.0);
    let top = q.part.map_or(28.0 + (h - 138.0) * 0.42, |p| (h - 36.0) * p).min(q.max).max(28.0).floor();
    let unit = |t: &str| wide(t, 700, 28.0) / 28.0;
    let tall = |s: f64, under: bool| lid(h) + s * 1.12 + if under { 4.0 + 22.0 * zoom(s) } else { 0.0 } + below(zoom(s), s);
    let best = |t: &str, under: bool| {
        let mut s = top;
        while s >= 28.0 {
            if unit(t) * s + if under { 0.0 } else { cw * zoom(s) } + 2.0 <= w && tall(s, under) <= h {
                return s;
            }
            s -= 1.0;
        }
        0.0
    };
    let done = |t: &str, size: f64, row: Row| Fit { text: t.into(), size, row, z: zoom(size), lines: if tall(size, row != Row::Side) + 20.0 * zoom(size) <= h { 2 } else { 1 } };
    for t in [q.full, q.short] {
        let (a, b) = (best(t, false), if q.chip.is_some() { best(t, true) } else { 0.0 });
        if a > 0.0 || b > 0.0 {
            return if b > a * 1.25 { done(t, b, Row::Under) } else { done(t, a, Row::Side) };
        }
    }
    let t = if unit(q.full) * 28.0 + 2.0 <= w { q.full } else { q.short };
    done(t, ((w - 2.0) / unit(t)).clamp(15.0, 28.0), if q.chip.is_some() { Row::Join } else { Row::Side })
}

/// Lencana dan kalimat pembanding.
struct Note {
    chip: Option<(f64, Mood, String)>,
    all: String,
    brief: String,
}
fn terse(v: f64, c: &Col, f: &Fmt) -> String {
    let t = show(&Value::from(v), c, f);
    if t.chars().count() > 12 { brief(v, c, f, 1) } else { t }
}
fn chip(diff: f64, pc: Option<f64>, mood: Mood, c: &Col, f: &Fmt) -> (f64, Mood, String) {
    (diff, mood, pc.map(grew).unwrap_or_else(|| if diff != 0.0 { show(&Value::from(diff.abs()), c, f) } else { "Same".into() }))
}
/// Angka, lencana, dan kalimatnya, ditulis dari bawah ke atas. Hasilnya tinggi yang dipakai.
fn write(g: &mut Sketch, x: f64, bottom: f64, w: f64, fit: &Fit, note: Option<&Note>) -> f64 {
    let z = fit.z;
    let mut y = bottom;
    let chip = note.and_then(|n| n.chip.as_ref());
    if let Some(n) = note.filter(|n| !n.all.is_empty()) {
        let room = if fit.row == Row::Join { w - 84.0 } else { w * if fit.lines > 1 { 1.8 } else { 1.0 } };
        let t = if wide(&n.all, 450, 13.0) * z <= room { &n.all } else { &n.brief };
        let mut from = x;
        if let (Row::Join, Some((d, mood, t))) = (fit.row, chip) {
            y -= 22.0 * z;
            from += pill(g, x, y, *d, *mood, t, z) + 7.0;
            y += 22.0 * z;
        }
        let lines = wrap(t, w - (from - x), if fit.row == Row::Join { 1 } else { fit.lines }, 450, 13.0 * z);
        let (line, high) = (13.0 * z * 1.5, if fit.row == Row::Join { 22.0 * z } else { 0.0 });
        let need = (lines.len() as f64 * line).max(high);
        for (i, t) in lines.iter().enumerate() {
            g.text(t, from, base(y - need + (need - lines.len() as f64 * line) / 2.0 + i as f64 * line, line, 13.0 * z), 450, 13.0 * z, INK2, Side::Left);
        }
        y -= need + 3.0;
    }
    let tall = fit.size * 1.12;
    if let (Row::Under, Some((d, mood, t))) = (fit.row, chip) {
        y -= 22.0 * z;
        pill(g, x, y, *d, *mood, t, z);
        y -= 4.0;
    }
    let row = if fit.row == Row::Side && chip.is_some() { tall.max(22.0 * z) } else { tall };
    y -= row;
    g.tight(&fit.text, x, base(y + (row - tall) / 2.0, tall, fit.size), fit.size, TIGHT, INK);
    if let (Row::Side, Some((d, mood, t))) = (fit.row, chip) {
        pill(g, x + tight_wide(&fit.text, fit.size, TIGHT) + 10.0, y + (row - 22.0 * z) / 2.0, *d, *mood, t, z);
    }
    bottom - y
}

fn glyph(kind: &str, c: &Col, o: &Opts) -> String {
    o.icon.clone().unwrap_or_else(|| match c.semantic.as_deref() {
        Some("money") => "money".into(),
        Some("percent") => "percent".into(),
        Some("score") => "star".into(),
        _ => kind.into(),
    })
}

pub fn draw(c: &Rc<Chart>, w: f64, h: f64, act: Option<Act>) -> Kpi {
    let Some(&y) = c.pick.ys.first() else { return Kpi::default() };
    let mut k = match c.opts.kind.as_str() {
        "trend" => trend(c, y, w, h, act),
        kind => single(c, y, w, h, kind == "gauge"),
    };
    k.low = lid(h) < 38.0;
    k
}

/// Satu angka, dan batangnya kalau ada batas atasnya.
fn single(c: &Rc<Chart>, y: usize, w: f64, h: f64, meter: bool) -> Kpi {
    let (o, cols) = (&c.opts, &c.res.cols);
    let (col, f) = (&cols[y], o.fmt(&cols[y]));
    let row = c.res.rows.first();
    let v = row.and_then(|r| number(&r[y]));
    let full = match row {
        Some(r) if !r[y].is_null() => show(&r[y], col, f),
        _ => "\u{2013}".into(),
    };
    let short = v.filter(|_| col.is_num()).map_or(full.clone(), |v| brief(v, col, f, 1));
    let note = c.res.versus.as_ref().zip(earlier(cols, y)).map(|(vs, at)| {
        let name = past_name(vs, false);
        match row.and_then(|r| number(&r[at])) {
            None => Note { chip: None, all: format!("no data for {name}"), brief: "nothing to compare".into() },
            Some(old) => {
                let was = format!("was {}", terse(old, col, f));
                Note { chip: v.map(|v| chip(v - old, shift(Some(v), Some(old)), verdict(Some(v - old), o.down), col, f)), all: format!("{was}, {name}"), brief: was }
            }
        }
    });
    let mut g = Sketch::default();
    let text = |n: Option<&Note>| n.and_then(|n| n.chip.as_ref()).map(|c| c.2.clone());
    let chip = text(note.as_ref());
    let want = Want { w, h, full: &full, short: &short, chip: chip.as_deref(), part: None, max: 160.0 };
    if !meter {
        let said = note.is_some();
        let fit = fit(want, |z, _| if said { 3.0 + 19.5 * z } else { 0.0 });
        write(&mut g, 0.0, h, w, &fit, note.as_ref());
        return Kpi { icon: glyph("number", col, o), sketch: g, ..Kpi::default() };
    }
    let (lo, hi) = (o.min.unwrap_or(0.0), o.max.unwrap_or(100.0));
    let p = v.map_or(0.0, |v| ((v - lo) / if hi == lo { 1.0 } else { hi - lo }).clamp(0.0, 1.0));
    let hue = series(c.slots.get(&format!("m:{}", col.name)).copied().or(Some(0)));
    let thick = |s: f64| (9.0 + (s - 28.0) * 0.24).clamp(9.0, 30.0).round();
    // Kartu yang pendek melepas kalimat pembanding dulu, lalu angka batasnya. Batangnya selalu ada.
    let need = lid(h) + 31.4 + 23.0;
    let (limits, told) = (need + 18.0 <= h, note.is_some() && need + 18.0 + 22.5 <= h);
    let fit = fit(want, |z, s| 14.0 + thick(s) + if limits { 18.0 * z } else { 0.0 } + if told { 3.0 + 19.5 * z } else { 0.0 });
    let (z, bar) = (fit.z, thick(fit.size));
    let mut y = h;
    if limits {
        y -= 18.0 * z;
        let (t, size) = (base(y, 18.0 * z, 12.0 * z), 12.0 * z);
        g.text(&show(&Value::from(lo), col, f), 0.0, t, 450, size, INK2, Side::Left);
        g.text(&o.label, w / 2.0, t, 450, size, INK2, Side::Middle);
        g.text(&show(&Value::from(hi), col, f), w, t, 450, size, INK2, Side::Right);
    }
    y -= 5.0 + bar;
    let r = (bar / 2.0).min(8.0);
    g.rect(0.0, y, w, bar, r, tint(hue));
    g.fill(round(0.0, y, w * p, bar, [r; 4]), hue);
    let bare = note.map(|n| if told { n } else { Note { all: String::new(), ..n } });
    write(&mut g, 0.0, y - 9.0, w, &fit, bare.as_ref());
    Kpi { icon: glyph("gauge", col, o), sketch: g, ..Kpi::default() }
}

struct Pt {
    k: Value,
    v: Option<f64>,
    old: Option<f64>,
}
/// Nilai terakhir dibanding sebelumnya. Garisnya kecil di pojok, atau mengisi kartu kalau tempatnya ada.
fn trend(c: &Rc<Chart>, y: usize, w: f64, h: f64, act: Option<Act>) -> Kpi {
    let (o, cols, res) = (&c.opts, &c.res.cols, &c.res);
    let (yc, f) = (&cols[y], o.fmt(&cols[y]));
    let icon = glyph("trend", yc, o);
    let past = res.versus.as_ref().and_then(|_| earlier(cols, y));
    let Some(x) = c.pick.x else { return Kpi { icon, ..Kpi::default() } };
    let xc = &cols[x];
    let mut pts: Vec<Pt> = res.rows.iter().filter(|r| !r[x].is_null()).map(|r| Pt { k: r[x].clone(), v: number(&r[y]), old: past.and_then(|p| number(&r[p])) }).collect();
    pts.sort_by(|a, b| by_value(&a.k, &b.k));
    let mut g = Sketch::default();
    let Some(now) = pts.last() else {
        let fit = fit(Want { w, h, full: "\u{2013}", short: "\u{2013}", chip: None, part: None, max: 160.0 }, |_, _| 0.0);
        write(&mut g, 0.0, h, w, &fit, None);
        return Kpi { icon, sketch: g, ..Kpi::default() };
    };
    let old = if past.is_some() { now.old } else { pts.iter().rev().nth(1).and_then(|p| p.v) };
    let has_old = if past.is_some() { now.old.is_some() } else { pts.len() > 1 };
    let diff = now.v.zip(old).map(|(a, b)| a - b);
    let partial = running(&now.k, xc.unit());
    let mood = if partial && past.is_none() { Mood::Flat } else { verdict(diff, o.down) };
    let hue = series(c.slots.get(&format!("m:{}", yc.name)).copied().or(Some(0)));
    let when = {
        let xc = xc.clone();
        move |k: &Value| match (xc.unit(), k.as_str()) {
            (Some(u), Some(k)) => date(k, Some(u), false),
            _ => show(k, &xc, &Fmt::default()),
        }
    };
    let (full, short) = (show_n(now.v, yc, f), now.v.map_or("\u{2013}".into(), |v| brief(v, yc, f, 1)));
    let first = when(&now.k) + if partial { ", so far" } else { "" };
    let was = old.map(|v| format!(", was {}", terse(v, yc, f))).unwrap_or_default();
    let all = if was.is_empty() { first.clone() } else {
        let word = match xc.bucket.as_deref() {
            Some("month" | "quarter" | "year") => "in",
            Some("day") => "on",
            _ => "for",
        };
        let than = match (&res.versus, past) {
            (Some(v), Some(_)) => if timely(xc) { twin(&now.k, xc, v) } else { past_name(v, false) },
            _ => when(&pts[pts.len() - 2].k),
        };
        format!("{first}{was} {}{word} {than}", if past.is_some() && partial { "at this point " } else { "" })
    };
    let note = Note { chip: has_old.then(|| chip(diff.unwrap_or(0.0), shift(now.v, old), mood, yc, f)), all, brief: first + &was };
    let known: Vec<f64> = pts.iter().filter_map(|p| p.v).collect();
    let drawn = known.len() > 2;
    let tall = drawn && h >= 190.0;
    let beside = drawn && !tall && w >= 480.0 && h >= 110.0;
    let tw = if beside { w * 0.5 } else { w };
    let label = note.chip.as_ref().map(|c| c.2.clone());
    let fit = fit(Want { w: tw, h, full: &full, short: &short, chip: label.as_deref(), part: tall.then_some(0.17), max: if tall { 104.0 } else { 160.0 } }, |z, _| 3.0 + 19.5 * z + if tall { 82.0 } else { 0.0 });
    let head = if lid(h) < 38.0 { 28.0 } else { 32.0 };
    let mut k = Kpi { icon, ..Kpi::default() };
    if !tall && !beside {
        write(&mut g, 0.0, h, w, &fit, Some(&note));
        if drawn {
            let (lo, hi) = known.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| (a.0.min(*v), a.1.max(*v)));
            let r = 3.5;
            let dots: Vec<(f64, f64)> = pts.iter().enumerate().filter_map(|(i, p)| p.v.map(|v| (r + 1.0 + i as f64 / (pts.len() - 1) as f64 * (93.0 - r * 2.0 - 2.0), r + 1.0 + (1.0 - (v - lo) / if hi > lo { hi - lo } else { 1.0 }) * (32.0 - r * 2.0 - 2.0)))).collect();
            let mut s = Sketch::default();
            s.stroke(through(&dots), hue, 2.0);
            let (x, y) = dots[dots.len() - 1];
            s.dot(x, y, r, hue);
            k.spark = Some(s);
        }
        k.sketch = g;
        return k;
    }
    let (sx, sy, sw) = if tall {
        // Tulisannya di atas, garisnya mengisi sisanya.
        let mut t = Sketch::default();
        let used = write(&mut t, 0.0, 0.0, w, &fit, Some(&note));
        g.place(t, 0.0, head + 8.0 + used);
        (0.0, head + 8.0 + used + 12.0, w)
    } else {
        write(&mut g, 0.0, h, tw, &fit, Some(&note));
        let text = wide(&note.all, 450, 13.0 * fit.z).min(tw).max(tight_wide(&fit.text, fit.size, TIGHT) + 80.0).min(tw);
        (text + 28.0, head + 6.0, w - text - 28.0)
    };
    let sh = h - sy;
    let (part, find) = spark(&pts, sw, sh, hue, partial && now.v.is_some(), &when, act.map(|a| a.i));
    g.place(part, sx, sy);
    if let Some(at) = find {
        let (c2, when) = (c.clone(), when.clone());
        let points: Vec<(String, Option<f64>)> = pts.iter().map(|p| (when(&p.k), p.v)).collect();
        k.find = Some(Rc::new(move |x, y| {
            if x < sx || y < sy {
                return None;
            }
            let i = at(x - sx)?;
            let (yc, (title, v)) = (&c2.res.cols[c2.pick.ys[0]], &points[i]);
            Some(Hit { act: Act::mark(i, None), tip: Some(Tip { title: title.clone(), rows: vec![TipRow::new(Some(hue), show_n(*v, yc, c2.opts.fmt(yc)), &yc.label)], foot: String::new() }), dot: None, toggle: None })
        }));
    }
    k.sketch = g;
    k
}

type Near = Box<dyn Fn(f64) -> Option<usize>>;
/// Garis yang mengisi tempatnya, untuk kartu tren yang cukup besar. Tanggal awal dan akhir ditulis kalau cukup tinggi.
fn spark(pts: &[Pt], w: f64, h: f64, hue: AdaptiveColor, tail: bool, when: &impl Fn(&Value) -> String, lit: Option<usize>) -> (Sketch, Option<Near>) {
    let mut g = Sketch::default();
    if w <= 40.0 || h <= 20.0 {
        return (g, None);
    }
    let axis = h >= 90.0;
    let high = h - if axis { 22.0 } else { 0.0 };
    let (lo, hi) = pts.iter().filter_map(|p| p.v).fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| (a.0.min(v), a.1.max(v)));
    let dots: Vec<(usize, f64, f64)> = pts.iter().enumerate().filter_map(|(i, p)| p.v.map(|v| (i, 5.0 + i as f64 / (pts.len() - 1) as f64 * (w - 10.0), 6.0 + (1.0 - (v - lo) / if hi > lo { hi - lo } else { 1.0 }) * (high - 12.0)))).collect();
    let flat: Vec<(f64, f64)> = dots.iter().map(|d| (d.1, d.2)).collect();
    let here = lit.and_then(|i| dots.iter().find(|d| d.0 == i));
    if let Some(d) = here {
        g.line(d.1, 0.0, d.1, high, EDGE);
    }
    let n = flat.len();
    g.stroke(through(if tail { &flat[..n - 1] } else { &flat }), hue, 2.0);
    if tail {
        g.dash(through(&flat[n - 2..]), hue, 2.0, &[2.0, 5.0]);
    }
    g.dot(flat[n - 1].0, flat[n - 1].1, 4.0, hue);
    if let Some(d) = here.filter(|d| d.0 != dots[n - 1].0) {
        g.fill(circle(d.1, d.2, 5.5), TILE);
        g.fill(circle(d.1, d.2, 3.5), hue);
    }
    if axis {
        g.text(&when(&pts[0].k), 0.0, h - 3.0, 500, 12.0, INK2, Side::Left);
        g.text(&when(&pts[pts.len() - 1].k), w, h - 3.0, 500, 12.0, INK2, Side::Right);
    }
    let near: Near = Box::new(move |x| dots.iter().min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs())).map(|d| d.0));
    (g, Some(near))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_shrink_before_they_are_cut() {
        let want = |w| Want { w, h: 134.0, full: "Rp 118,524,000", short: "Rp 118.5M", chip: Some("2.4%"), part: None, max: 160.0 };
        let below = |z: f64, _: f64| 3.0 + 19.5 * z;
        let wide = fit(want(400.0), below);
        assert_eq!((wide.text.as_str(), wide.size, wide.row), ("Rp 118,524,000", 28.0, Row::Side));
        assert_eq!(fit(want(250.0), below).row, Row::Under);
        let slim = fit(want(150.0), below);
        assert_eq!((slim.text.as_str(), slim.row), ("Rp 118.5M", Row::Under));
        assert!(fit(want(80.0), below).size < 28.0);
    }
}
