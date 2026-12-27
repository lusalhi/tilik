//! Daftar mendatar: peringkat, batang mendatar, dan corong.
use crate::format::{brief, num, show, show_n};
use crate::look::*;
use crate::model::*;
use crate::plot::*;
use crate::sketch::{Side, Sketch, round};
use serde_json::Value;
use std::rc::Rc;

/// Tinggi paling kecil satu baris daftar. Kalau semuanya muat dengan baris yang sedikit dirapatkan, dirapatkan.
/// Kalau tidak, baris terakhir yang terlihat sengaja terpotong setengah, supaya ketahuan daftarnya bisa digulir.
fn row_size(h: f64, n: f64, least: f64, ideal: f64) -> f64 {
    if n * least <= h { ideal.min(h / n) } else { h / ((h / ideal - 0.5).round().max(1.0) + 0.5) }
}
/// Baris yang melebar mengisi tempatnya, paling tinggi `max`. Hasilnya tinggi baris dan tinggi seluruh isinya.
fn stretch(h: f64, n: f64, least: f64, gap: f64, max: f64) -> (f64, f64) {
    let each = ((h - (n - 1.0) * gap) / n).clamp(least, max.max(least));
    (each, h.max(each * n + gap * (n - 1.0)))
}
fn most(it: impl Iterator<Item = f64>) -> f64 {
    it.fold(0.0, f64::max)
}
/// Pencari untuk daftar yang barisnya sama tinggi.
fn by_row(n: usize, each: f64, gap: f64, tip: impl Fn(usize, f64) -> (Option<usize>, Tip, Option<Dot>) + 'static) -> Find {
    Rc::new(move |x, y| {
        let i = (y / (each + gap)).floor();
        if i < 0.0 || i >= n as f64 || y - i * (each + gap) > each {
            return None;
        }
        let (s, tip, dot) = tip(i as usize, x);
        Some(Hit { act: Act::mark(i as usize, s), tip: Some(tip), dot, toggle: None })
    })
}

/// Batang tipis di belakang nama, angka di kolomnya sendiri supaya tidak saling menutupi.
pub fn ranking(c: &Rc<Chart>, m: &Rc<Model>, w: f64, h: f64, act: Option<Act>) -> Vec<Part> {
    let (o, x, s) = (&c.opts, &m.x, &m.series[0]);
    let (col, f) = (&c.res.cols[s.ci], o.fmt(&c.res.cols[s.ci]));
    let hue = series(s.slot);
    let n = x.keys.len().max(1) as f64;
    let moves = m.moves.clone().or_else(|| m.past.as_ref().map(|p| Moves { title: format!("vs {}", p.lean), of: s.values.iter().zip(&p.values).map(|(a, b)| shift(*a, *b)).collect() }));
    let top = most(s.values.iter().flatten().copied()).max(1e-12);
    let bare = o.labels == "none";
    let text = |v: Option<f64>| if o.exact { show_n(v, col, f) } else { v.map_or("\u{2013}".into(), |v| brief(v, col, f, 1)) };
    let long_value = most(s.values.iter().map(|v| wide(&text(*v), 600, 13.5)));
    let val_w = (wide(&col.label, 500, 12.0).max(long_value).ceil()).min(150.0) + 4.0;
    let side = moves.as_ref().map_or(0.0, |m| wide(&m.title, 500, 12.0).max(54.0).ceil() + 2.0);
    // Baris yang tinggi ikut membesar tulisannya. Kalau sempit, perubahannya pindah ke bawah angkanya (under).
    // Yang paling sempit, atau yang barisnya terlalu pendek untuk itu, menulis semuanya di bawah nama (stack).
    let list_h = |stack: bool| (h - if stack { 0.0 } else { 23.0 }).max(1.0);
    let names: Vec<String> = x.keys.iter().map(|k| o.name(k, &x.col)).collect();
    let long = most(names.iter().map(|t| wide(t, 600, 13.0)));
    let left = w - 34.0 - val_w - 12.0;
    let stack = !bare && (left < long.min(80.0) || moves.is_some() && list_h(false) / n < 44.0 && left - side - 12.0 < long.min(96.0));
    let lh = list_h(stack);
    let z = (lh / n / 40.0).min(if stack { (w - 32.0) / long } else { 9.0 }).clamp(1.0, 1.45);
    let val = if bare || stack { 0.0 } else { val_w * z + 12.0 };
    let row = if stack { row_size(lh, n, 38.0, 42.0) } else { row_size(lh, n, 20.0, 29.0) };
    let gap = if row < 26.0 { 2.0 } else { 4.0 };
    let room = w - 34.0 - val;
    let narrow = moves.is_some() && !stack && room - side * z - 12.0 < (96.0 * z).min(long * z);
    let (under, beside) = (narrow && !bare, moves.is_some() && !narrow && !stack);
    let tags = clip_all(&names, |_| (room - if beside { side * z + 12.0 } else { 0.0 }) / z, 600, 13.0);
    let (each, tall) = stretch(lh, n, row - gap, gap, 72.0);

    let inner = w - if stack { 0.0 } else { 10.0 };
    let (side_w, val_col) = (if beside { (side * z).ceil() } else { 0.0 }, if bare || stack { 0.0 } else { (val_w * z).ceil() });
    let val_x = inner - if beside { side_w + 12.0 } else { 0.0 };
    let name_w = val_x - if val_col > 0.0 { val_col + 12.0 } else { 0.0 };
    let mut parts = Vec::new();
    if !stack {
        let mut head = Sketch::default();
        let y = base(0.0, 18.0, 12.0);
        let title = x.col.label.strip_suffix(" \u{2192} Name").unwrap_or(&x.col.label);
        head.text(&clip(title, name_w, 450, 12.0), 0.0, y, 450, 12.0, INK2, Side::Left);
        if val_col > 0.0 {
            head.text(&clip(&col.label, val_col, 450, 12.0), val_x, y, 450, 12.0, INK2, Side::Right);
        }
        if let (true, Some(m)) = (beside, &moves) {
            head.text(&clip(&m.title, side_w, 450, 12.0), inner, y, 450, 12.0, INK2, Side::Right);
        }
        parts.push(Part { h: 23.0, tall: 23.0, sketch: head, ..Part::default() });
    }
    let mut g = Sketch::default();
    // Perubahan satu baris, rata kanan di `right` atau rata kiri kalau `left`.
    let change = |g: &mut Sketch, i: usize, x: f64, y: f64, size: f64, right: bool| {
        let Some(m) = &moves else { return };
        let d = m.of[i];
        let new = m.of[i].is_none() && c.opts.kind == "row" && s.add && s.values[i].unwrap_or(0.0) > 0.0 && c.res.versus.is_some();
        let t = d.map_or(if new { "New" } else { "\u{2013}" }.to_string(), grew);
        let ink = match verdict(d, o.down) {
            Mood::Flat => INK2,
            m => mood_colors(m).1,
        };
        let turned = d.filter(|d| *d != 0.0);
        let long = wide(&t, 600, size) + if turned.is_some() { 14.0 } else { 0.0 };
        let from = if right { x - long } else { x };
        if let Some(d) = turned {
            arrow(g, from, y - size * 0.35 - 6.0, 12.0, d > 0.0, ink);
        }
        g.text(&t, from + long, y, 600, size, ink, Side::Right);
    };
    for (i, v) in s.values.iter().enumerate() {
        let y = i as f64 * (each + gap);
        let mid = y + each / 2.0;
        if act.is_some_and(|a| a.on == On::Mark && a.i == i) {
            g.rect(0.0, y, w, each, 6.0, WASH);
        }
        let bw = (v.unwrap_or(0.0) / top * name_w).max(3.0);
        g.fill(round(0.0, y, bw, each, [0.0, 6.0, 6.0, 0.0]), tint(hue));
        g.rect(0.0, y, 3.0, each, 0.0, hue);
        let line = |mid: f64, size: f64| base(mid - size * 0.65, size * 1.3, size);
        if stack {
            let (a, b) = (13.0 * z, 12.0 * z);
            let start = mid - (a + b) * 1.35 / 2.0;
            g.text(&tags[i], 12.0, base(start, a * 1.35, a), 600, a, INK, Side::Left);
            let (t, y) = (text(*v), base(start + a * 1.35, b * 1.35, b));
            g.text(&t, 12.0, y, 600, b, INK, Side::Left);
            change(&mut g, i, 12.0 + wide(&t, 600, b) + 7.0, y, 12.0, false);
            continue;
        }
        g.text(&tags[i], 12.0, line(mid, 13.0 * z), 600, 13.0 * z, INK, Side::Left);
        if !bare {
            let size = 13.5 * z;
            let at = if under { mid - 12.0 * 0.65 } else { mid };
            g.text(&text(*v), val_x, line(at, size), 600, size, INK, Side::Right);
            if under {
                change(&mut g, i, val_x, line(mid + size * 0.65, 12.0), 12.0, true);
            }
        }
        if beside {
            change(&mut g, i, inner, line(mid, 13.0 * z), 13.0 * z, true);
        }
    }
    let (c2, m2, mv) = (c.clone(), m.clone(), moves);
    let find = by_row(x.keys.len(), each, gap, move |i, _| {
        let (s, o) = (&m2.series[0], &c2.opts);
        let (col, f) = (&c2.res.cols[s.ci], o.fmt(&c2.res.cols[s.ci]));
        let mut rows = vec![TipRow::new(Some(hue), show_n(s.values[i], col, f), &s.name)];
        match (&m2.past, &m2.moves) {
            (Some(p), None) => rows.extend(since(p, i, s.values[i], col, f, o.down)),
            _ => if let (true, Some(m)) = (narrow, &mv) && let Some(d) = m.of[i] {
                rows.push(TipRow::new(None, format!("{}{}", if d < 0.0 { "\u{2212}" } else { "+" }, grew(d)), &m.title));
            },
        }
        (None, Tip { title: names[i].clone(), rows, foot: String::new() }, Dot::at(&c2, &m2, i, Some(s)))
    });
    let y = if stack { 0.0 } else { 23.0 };
    parts.push(Part { y, h: lh, tall, sketch: g, find: Some(find), ..Part::default() });
    parts
}

/// Batang mendatar, cocok untuk nama yang panjang.
pub fn bars(c: &Rc<Chart>, m: &Rc<Model>, w: f64, h: f64, act: Option<Act>, off: &Off) -> Vec<Part> {
    let (o, x) = (&c.opts, &m.x);
    let shown: Vec<Series> = m.series.iter().filter(|s| !off.contains(&s.key)).cloned().collect();
    let main = shown.first().unwrap_or(&m.series[0]).clone();
    let (col, f) = (&c.res.cols[main.ci], o.fmt(&c.res.cols[main.ci]));
    let (full, n) = (o.stack == "full", x.keys.len());
    let mut parts = Vec::new();
    let mut top = 0.0;
    if m.series.len() > 1 && o.legend && let Some((sketch, find, tall)) = legend(&m.series.iter().map(|s| Chip::of(s, false)).collect::<Vec<_>>(), None, w, h, false, Some(off), act) {
        parts.push(Part { h: tall, tall, sketch, find: Some(find), ..Part::default() });
        top = tall + 6.0;
    }
    let h = (h - top).max(1.0);
    let sums: Vec<f64> = (0..n).map(|i| shown.iter().filter_map(|s| s.values[i]).sum()).collect();
    let abs: Vec<f64> = (0..n).map(|i| shown.iter().filter_map(|s| s.values[i]).map(f64::abs).sum()).collect();
    let far = if shown.len() > 1 { &abs } else { &sums };
    let lo = if full { 0.0 } else { sums.iter().copied().fold(0.0, f64::min) };
    let hi = if full { 1.0 } else { most(far.iter().copied()).max(1e-12) };
    let text = |i: usize| if full || o.labels == "none" { String::new() } else if shown.len() == 1 && shown[0].values[i].is_none() { "\u{2013}".into() } else if o.exact { show(&Value::from(sums[i]), col, f) } else { brief(sums[i], col, f, 1) };
    // Baris, tulisan, dan batangnya ikut membesar kalau kartunya tinggi. Nama paling banyak memakai sepertiga lebarnya.
    let nf = n.max(1) as f64;
    let z = (h / nf / 44.0).clamp(1.0, 1.5);
    let names: Vec<String> = x.keys.iter().map(|k| o.name(k, &x.col)).collect();
    let stack = w < 200.0 || w < 260.0 && h / nf >= 36.0;
    let row = if stack { row_size(h, nf, 30.0, 35.0) } else { row_size(h, nf, 18.0, 25.0) };
    let name_w = (190.0 * z).min((w * 0.36).max(64.0)).min(most(names.iter().map(|s| wide(s, 500, 12.5))) * z + 6.0);
    let large = most((0..n).map(|i| wide(&text(i), 600, 12.0))) * z;
    let tags = clip_all(&names, |_| if stack { (w - large - 12.0) / z } else { (name_w - 2.0) / z }, 500, 12.5);
    let (each, tall) = stretch(h, nf, row, 0.0, 96.0);
    let (left, track) = if stack { (0.0, w) } else { (name_w + 11.0, w - name_w - 11.0 - large.ceil() - 13.0) };
    let unit = track / (hi - lo);
    let mut g = Sketch::default();
    let mut segments: Vec<Vec<(f64, f64, usize)>> = Vec::new();
    for i in 0..n {
        let y = i as f64 * each;
        let here = act.filter(|a| a.on == On::Mark && a.i == i);
        if here.is_some() {
            g.rect(0.0, y, w, each, 6.0, fade(INK, 0.045, 0.045));
        }
        let (size, line) = (12.5 * z, 12.5 * z * 1.3);
        let (bar_y, bar_h) = if stack {
            let bar_h = (each - line - 3.0).clamp(8.0, 30.0);
            let start = y + (each - line - 3.0 - bar_h) / 2.0;
            g.text(&tags[i], 0.0, base(start, line, size), 500, size, INK, Side::Left);
            g.text(&text(i), w, base(start, line, 12.0 * z), 600, 12.0 * z, INK, Side::Right);
            (start + line + 3.0, bar_h)
        } else {
            g.text(&tags[i], name_w, base(y, each, size), 500, size, INK, Side::Right);
            let bar_h = (each * 0.62).min(52.0);
            (y + (each - bar_h) / 2.0, bar_h)
        };
        let mut row = Vec::new();
        if shown.len() == 1 && !full {
            let v = sums[i];
            let (bx, bw) = (left + (v.min(0.0) - lo) * unit, (v.abs() * unit).max(2.0));
            g.fill(round(bx, bar_y, bw, bar_h, if v < 0.0 { [4.0, 0.0, 0.0, 4.0] } else { [0.0, 4.0, 4.0, 0.0] }), series(main.slot));
            row.push((bx, bx + bw, 0));
        } else {
            let parts: Vec<(usize, f64)> = shown.iter().enumerate().filter_map(|(k, s)| s.values[i].filter(|v| *v != 0.0).map(|v| (k, v.abs()))).collect();
            let long = if full { track } else { abs[i] * unit } - 2.0 * parts.len().saturating_sub(1) as f64;
            let mut bx = left;
            for (j, (k, v)) in parts.iter().enumerate() {
                let bw = (v / abs[i] * long).max(1.0);
                let r = if j + 1 == parts.len() { 4.0 } else { 0.0 };
                g.fill(round(bx, bar_y, bw, bar_h, [0.0, r, r, 0.0]), series(shown[*k].slot));
                row.push((bx, bx + bw + 2.0, *k));
                bx += bw + 2.0;
            }
        }
        if !stack {
            g.text(&text(i), left + (far[i].max(0.0) - lo) * unit + 7.0, base(y, each, 12.0 * z), 600, 12.0 * z, INK, Side::Left);
        }
        segments.push(row);
    }
    let (c2, m2) = (c.clone(), m.clone());
    let find = by_row(n, each, 0.0, move |i, px| {
        let on = segments[i].iter().find(|s| px >= s.0 && px < s.1).map(|s| s.2);
        let rows = shown.iter().enumerate().map(|(k, s)| {
            let col = &c2.res.cols[s.ci];
            let mut value = show_n(s.values[i], col, c2.opts.fmt(col));
            if let (true, true, Some(v)) = (full, shown.len() > 1, s.values[i]) {
                value += &format!(" ({}%)", num(v.abs() / if abs[i] > 0.0 { abs[i] } else { 1.0 } * 100.0, 0, 1));
            }
            TipRow { on: on == Some(k) && shown.len() > 1, ..TipRow::new(Some(series(s.slot)), value, &s.name) }
        });
        let dot = Dot::at(&c2, &m2, i, on.map(|k| &shown[k]).or(shown.first().filter(|_| shown.len() == 1)));
        (on, Tip { title: names[i].clone(), rows: rows.collect(), foot: String::new() }, dot)
    });
    parts.push(Part { y: top, h, tall, sketch: g, find: Some(find), ..Part::default() });
    parts
}

fn pc(a: f64, b: f64) -> String {
    if b == 0.0 { "\u{2013}".into() } else { num(a / b * 100.0, 0, 1) + "%" }
}
pub fn funnel_say(c: &Chart, m: &Model) -> Option<Say> {
    let vs: Vec<f64> = m.series[0].values.iter().map(|v| v.unwrap_or(0.0)).collect();
    let (first, last) = (*vs.first()?, *vs.last()?);
    let name = |i: usize| c.opts.name(&m.x.keys[i], &m.x.col);
    (vs.len() > 1 && first > 0.0 && last <= first).then(|| Say { big: pc(last, first), pc: None, note: format!("made it from {} to {}", name(0), name(vs.len() - 1)) })
}
/// Urutan tahap. Tegak kalau tempatnya cukup, mendatar kalau sempit atau tahapnya banyak.
pub fn funnel(c: &Rc<Chart>, m: &Rc<Model>, w: f64, h: f64, act: Option<Act>) -> Vec<Part> {
    let (o, s) = (&c.opts, &m.series[0]);
    let (col, f, hue) = (&c.res.cols[s.ci], o.fmt(&c.res.cols[s.ci]), series(s.slot));
    let vs: Vec<f64> = s.values.iter().map(|v| v.unwrap_or(0.0)).collect();
    let names: Vec<String> = m.x.keys.iter().map(|k| o.name(k, &m.x.col)).collect();
    let (n, nf) = (vs.len(), vs.len().max(1) as f64);
    let (top, first) = (most(vs.iter().copied()).max(1e-12), vs.first().copied().unwrap_or(0.0));
    let u = w / (5.0 * nf - 2.0);
    let lit = |i: usize| act.is_some_and(|a| a.i == i);
    let mut g = Sketch::default();
    let (c2, names2, vs2, name) = (c.clone(), names.clone(), vs.clone(), s.name.clone());
    let (c3, m3) = (c.clone(), m.clone());
    let ci = s.ci;
    let tip = move |i: usize| {
        let (col, f) = (&c2.res.cols[ci], c2.opts.fmt(&c2.res.cols[ci]));
        let mut rows = vec![TipRow::new(Some(hue), show(&Value::from(vs2[i]), col, f), &name), TipRow::new(None, pc(vs2[i], first), "of first step")];
        if i > 0 {
            rows.push(TipRow::new(None, pc(vs2[i], vs2[i - 1]), "of previous step"));
        }
        Tip { title: names2[i].clone(), rows, foot: String::new() }
    };
    if n > 1 && n <= 8 && u * 5.0 >= 74.0 && h >= 150.0 {
        let floor = h - 40.0;
        let y = |v: f64| 24.0 + (1.0 - v / top) * (floor - 24.0);
        for i in 0..n - 1 {
            let x = i as f64 * 5.0 * u;
            g.fill(format!("M{:.2} {:.2}L{:.2} {:.2}V{floor:.2}H{:.2}Z", x + 3.0 * u, y(vs[i]), x + 5.0 * u, y(vs[i + 1]), x + 3.0 * u), tint(hue));
        }
        for (i, v) in vs.iter().enumerate() {
            let x = i as f64 * 5.0 * u;
            g.fill(bar_path(x, y(*v), 3.0 * u, floor - y(*v), 4.0, Some(true)), if lit(i) { bright(hue) } else { hue });
            g.text(&brief(*v, col, f, 1), x, y(*v) - 7.0, 700, 14.0, INK, Side::Left);
            // Nama yang terakhir rata kanan kalau batangnya lebih sempit daripada namanya.
            let long = |t: &str| wide(t, 600, 13.0);
            let (tx, t, side) = if i < n - 1 {
                (x, clip(&names[i], 5.0 * u - 8.0, 600, 13.0), Side::Left)
            } else if long(&names[i]) <= 3.0 * u {
                (x, names[i].clone(), Side::Left)
            } else {
                (w, clip(&names[i], w - (i as f64 - 1.0) * 5.0 * u - long(&names[i - 1]).min(5.0 * u - 8.0) - 10.0, 600, 13.0), Side::Right)
            };
            g.text(&t, tx, floor + 18.0, 600, 13.0, INK, side);
            g.text(&if i > 0 { pc(*v, first) } else { "100%".into() }, tx, floor + 35.0, 500, 12.0, INK2, side);
        }
        g.line(0.0, floor + 0.5, w, floor + 0.5, EDGE);
        let find: Find = Rc::new(move |x, _| {
            let i = (x / (5.0 * u)).floor().clamp(0.0, nf - 1.0) as usize;
            Some(Hit { act: Act::mark(i, None), tip: Some(tip(i)), dot: Dot::at(&c3, &m3, i, m3.series.first()), toggle: None })
        });
        return vec![Part { h, tall: h, sketch: g, find: Some(find), ..Part::default() }];
    }
    // Tempat yang sempit atau pendek: batangnya di belakang tulisan, jadi semua tahap tetap terlihat.
    let fit = (h - (nf - 1.0) * 3.0) / nf;
    let small = w < 340.0 || fit < 46.0;
    let (two, thin) = (small && fit >= 40.0 && w < 230.0, small && fit < 22.0);
    let gap = if small { 3.0 } else { 4.0 };
    let each = if small { fit.clamp(17.0, 92.0) } else { fit.min(62.0) };
    let used = each * nf + gap * (nf - 1.0);
    let start = ((h - used) / 2.0).max(0.0);
    let size = if thin { 11.5 } else { 13.0 };
    let tags = clip_all(&names, |_| if two { w - 20.0 } else { w - 24.0 - if w >= 230.0 { 112.0 } else { 52.0 } }, 600, 13.0);
    for (i, v) in vs.iter().enumerate() {
        let y = start + i as f64 * (each + gap);
        let share = pc(*v, first);
        if small {
            if lit(i) {
                g.rect(0.0, y, w, each, 8.0, fade(INK, 0.045, 0.045));
            }
            g.fill(round(0.0, y, (v / top * w).max(3.0), each, [0.0, 6.0, 6.0, 0.0]), tint(hue));
            g.rect(0.0, y, 3.0, each, 0.0, hue);
            let note = if thin { 11.0 } else { 12.0 };
            if two {
                let at = y + (each - size * 3.0) / 2.0;
                g.text(&tags[i], 11.0, base(at, size * 1.5, size), 600, size, INK, Side::Left);
                let t = brief(*v, col, f, 1);
                let y = base(at + size * 1.5, size * 1.5, size);
                g.text(&t, 11.0, y, 600, size, INK, Side::Left);
                g.text(&share, 11.0 + wide(&t, 600, size) + 6.0, y, 600, note, INK2, Side::Left);
            } else {
                let y = base(y, each, size);
                g.text(&tags[i], 11.0, y, 600, size, INK, Side::Left);
                g.text(&share, w - 8.0, y, 600, note, INK2, Side::Right);
                if w >= 230.0 {
                    g.text(&brief(*v, col, f, 1), w - 8.0 - wide(&share, 600, note).max(40.0) - 6.0, y, 600, size, INK, Side::Right);
                }
            }
            continue;
        }
        if lit(i) {
            g.rect(0.0, y, w, each, 8.0, fade(INK, 0.045, 0.045));
        }
        let last = most(vs.iter().map(|v| wide(&show(&Value::from(*v), col, f), 650, 14.0))).max(84.0);
        let free = w - 14.0 - 28.0 - last;
        let (a, b) = (free / 3.6, free * 2.6 / 3.6);
        let mid = y + each / 2.0;
        g.text(&clip(&names[i], a, 650, 14.0), 7.0, if i > 0 { mid - 4.0 } else { mid + 5.0 }, 650, 14.0, INK, Side::Left);
        if i > 0 {
            g.text(&clip(&format!("{} of previous step", pc(*v, vs[i - 1])), a, 450, 12.0), 7.0, mid + 14.0, 450, 12.0, INK2, Side::Left);
        }
        let bw = (v / top * b).max(2.0);
        g.rect(7.0 + a + 14.0 + (b - bw) / 2.0, y + 5.0, bw, each - 10.0, 4.0, hue);
        g.text(&show(&Value::from(*v), col, f), w - 7.0, mid - 4.0, 650, 14.0, INK, Side::Right);
        g.text(&share, w - 7.0, mid + 14.0, 450, 12.0, INK2, Side::Right);
    }
    let rows = by_row(n, each, gap, move |i, _| (None, tip(i), Dot::at(&c3, &m3, i, m3.series.first())));
    let find: Find = Rc::new(move |x, y| rows(x, y - start));
    vec![Part { h, tall: h.max(used), sketch: g, find: Some(find), ..Part::default() }]
}
