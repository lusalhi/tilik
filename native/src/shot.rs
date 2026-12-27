//! Menyalin dashboard atau hasil pertanyaan sebagai gambar PNG. Isinya digambar ulang dengan hitungan yang sama
//! seperti di layar, jadi gambarnya tidak bergantung pada jendela yang sedang tertutup atau tergulir.
use crate::app::Shell;
use crate::data::{Tile, escape, send};
use crate::format::num;
use crate::look::*;
use crate::model::{Chart, blocked, is_kpi};
use crate::sketch::{Side, Sketch, round};
use crate::tile::{Seen, done, marks};
use crate::ui::p;
use nsh_core::canvas::render::RenderOptions;
use nsh_core::element::{clipboard_has_image, pixel_ratio, set_clipboard_image};
use nsh_core::platform::clipboard::data_uri;
use nsh_core::prelude::*;
use std::rc::Rc;

/// Gambar beserta ukurannya. foot: keterangan di bawahnya, misalnya baris mana saja yang ikut.
#[derive(Clone, Default)]
pub struct Shot {
    pub sketch: Sketch,
    pub w: f64,
    pub h: f64,
    pub foot: String,
}
/// Yang ditulis di atas gambarnya. page: seluruh dashboard.
pub struct Words {
    pub title: String,
    pub note: String,
    pub page: bool,
}

/// Isi sebuah hasil, tanpa bingkai kartunya.
fn inside(c: &Rc<Chart>, w: f64, h: f64, seen: Seen, card: bool) -> Shot {
    let kind = c.opts.kind.as_str();
    let mut g = Sketch::default();
    let why = if kind == "table" { None } else if c.res.rows.is_empty() { Some("No data") } else { blocked(kind, &c.res) };
    if let Some(t) = why {
        g.text(&clip(t, w, 600, 14.0), w / 2.0, h / 2.0 + 5.0, 600, 14.0, INK2, Side::Middle);
        return Shot { sketch: g, w, h, foot: String::new() };
    }
    match kind {
        "table" => crate::table::sheet(c, w, h, seen, card),
        "pivot" => crate::table::woven(c, w, h, seen, card),
        _ => {
            for part in crate::plot::draw(c, w, h, None, &seen.off.get_untracked(), seen.zoom.get_untracked()) {
                // Bagian yang bisa digulir digambar persis di gulirannya yang sekarang.
                let down = if part.tall > part.h + 0.5 { seen.at.get_untracked().1 } else { 0.0 };
                g.inside(part.sketch, (0.0, part.y, w, part.h), (0.0, -down));
            }
            Shot { sketch: g, w, h, foot: String::new() }
        }
    }
}

/// Hasil di halaman pertanyaan, yang tempatnya selebar w dan setinggi h.
pub fn answer(c: &Rc<Chart>, (w, h): (f64, f64), seen: Seen) -> Shot {
    let kind = c.opts.kind.as_str();
    if is_kpi(kind) && !c.res.rows.is_empty() {
        // Satu angka tidak butuh gambar setinggi jendelanya.
        let (w, h) = ((w - 36.0).min(if kind == "number" { 480.0 } else { 760.0 }), (h - 24.0).min(if kind == "trend" { 320.0 } else { 200.0 }));
        return Shot { sketch: crate::kpi::large(c, w, h, None).sketch, w, h, foot: String::new() };
    }
    if matches!(kind, "table" | "pivot") { inside(c, w, h, seen, false) } else { inside(c, w - 36.0, h - 24.0, seen, false) }
}

/// Hasil satu kartu dashboard yang disalin sendirian. Judulnya sudah ditulis di atas gambarnya.
pub fn lone(c: &Rc<Chart>, (w, h): (f64, f64), seen: Seen) -> Shot {
    if is_kpi(&c.opts.kind) && !c.res.rows.is_empty() {
        return answer(c, (w + 4.0, h - 6.0), seen);
    }
    let (w, h) = if flat(c) { (w - 2.0, h - 45.0) } else { (w - 32.0, h - 56.0) };
    inside(c, w, h, seen, true)
}
/// Tabel memakai seluruh lebar kartunya.
pub fn flat(c: &Chart) -> bool {
    c.opts.kind == "table" || c.opts.kind == "pivot" && !c.res.rows.is_empty()
}

/// Umur data sebuah kartu: ikon, tulisan, dan warnanya.
pub type Age = Option<(&'static str, String, AdaptiveColor)>;
/// Tulis umurnya sampai ke tepi kanan x, atau ikonnya saja kalau sempit. mid: tengah barisnya. Hasilnya lebar yang terpakai.
fn since(g: &mut Sketch, age: &Age, x: f64, mid: f64, tight: bool) -> f64 {
    let Some((sign, text, ink)) = age else { return 0.0 };
    let words = if tight { 0.0 } else { wide(text, 500, 12.0) };
    if !tight {
        g.text(text, x, base(mid - 9.0, 18.0, 12.0), 500, 12.0, *ink, Side::Right);
    }
    if !tight && *sign != "alert" {
        return words + 12.0;
    }
    let gap = if tight { 0.0 } else { 4.0 };
    g.mark(sign, x - words - gap - 14.0, mid - 7.0, 14.0, 2.0, *ink);
    words + gap + 14.0 + 12.0
}

/// Satu kotak dashboard. fail: alasan hasilnya tidak ada.
pub fn tile(t: &Tile, chart: Option<&Rc<Chart>>, fail: Option<&str>, age: &Age, (w, h): (f64, f64), seen: Seen) -> Sketch {
    let mut g = Sketch::default();
    let words = t.opts["text"].as_str().unwrap_or_default();
    if t.kind == "heading" {
        g.text(&clip(words, w, 700, 17.0), 0.0, base((h - 23.0) / 2.0, 23.0, 17.0), 700, 17.0, INK, Side::Left);
        return g;
    }
    g.fill(round(0.5, 0.5, w - 1.0, h - 1.0, [11.5; 4]), TILE);
    g.stroke(round(0.5, 0.5, w - 1.0, h - 1.0, [11.5; 4]), LINE, 1.0);
    if t.kind == "text" {
        g.inside(note(words, w - 34.0), (1.0, 1.0, w - 2.0, h - 2.0), (16.0, 14.0));
        return g;
    }
    let Some(card) = &t.card else { return g };
    let title = t.opts["title"].as_str().filter(|s| !s.is_empty()).unwrap_or(&card.name);
    let tiny = w <= 210.0;
    let say = |g: &mut Sketch, t: &str| g.text(&clip(t, w - 32.0, 600, 14.0), w / 2.0, h / 2.0 + 5.0, 600, 14.0, INK2, Side::Middle);
    if let Some(c) = chart.filter(|c| !card.trashed && is_kpi(&c.opts.kind) && !c.res.rows.is_empty()) {
        figure(&mut g, c, title, age, (w - 32.0, h - 30.0), tiny);
        return g;
    }
    let body = chart.filter(|_| !card.trashed).map(|c| {
        let at = if flat(c) { (1.0, 44.0, w - 2.0, h - 45.0) } else { (16.0, 42.0, w - 32.0, h - 56.0) };
        (inside(c, at.2, at.3, seen, true), at)
    });
    // Tabel di gambar tidak bisa digulir, jadi yang tidak ikut disebutkan di sebelah judulnya.
    let cut = body.as_ref().map_or("", |b| &b.0.foot);
    let end = w - 16.0 - if body.is_some() { since(&mut g, age, w - 16.0, 24.0, tiny) } else { 0.0 };
    let mut room = end - 11.0;
    if !tiny && !cut.is_empty() && end - 32.0 - wide(cut, 450, 12.5) > wide(title, 650, 14.0).min(80.0) {
        g.text(cut, end, base(13.5, 21.0, 12.5), 450, 12.5, INK2, Side::Right);
        room = end - 32.0 - wide(cut, 450, 12.5);
    }
    for (i, l) in heading(title, room, tiny).iter().enumerate() {
        let size = if tiny { 12.5 } else { 14.0 };
        g.text(l, 16.0, if tiny { base(17.0 + i as f64 * 14.0, 14.0, size) } else { base(13.5, 21.0, size) }, 650, size, INK, Side::Left);
    }
    match (body, fail) {
        _ if card.trashed => say(&mut g, "This peek is in the trash"),
        (Some((body, at)), _) => g.inside(body.sketch, at, (0.0, 0.0)),
        (None, Some(why)) => say(&mut g, why),
        _ => {}
    }
    g
}
fn heading(t: &str, w: f64, tiny: bool) -> Vec<String> {
    if tiny { wrap(t, w, 2, 650, 12.5) } else { vec![clip(t, w, 650, 14.0)] }
}
/// Kartu satu angka: ikon, judul, garis kecil, lalu angkanya. Ukurannya sama dengan `figure` di tile.rs.
fn figure(g: &mut Sketch, c: &Rc<Chart>, title: &str, age: &Age, (iw, ih): (f64, f64), tiny: bool) {
    let k = crate::kpi::draw(c, iw, ih, None);
    let (box_, gap) = (if k.low || tiny { 28.0 } else { 32.0 }, if tiny { 8.0 } else { 10.0 });
    let high = if k.low { 28.0 } else { 32.0 };
    let mut at = 0.0;
    if iw > 180.0 {
        g.rect(16.0, 16.0 + (high - box_) / 2.0, box_, box_, 8.0, NOOK);
        g.mark(&k.icon, 16.0 + (box_ - 17.0) / 2.0, 16.0 + (high - 17.0) / 2.0, 17.0, 2.0, INK);
        at = box_ + gap;
    }
    let mut room = iw - at;
    // Umurnya ditulis di antara judul dan garis kecilnya, jadi tempatnya dihitung dulu.
    let tight = tiny || iw + 32.0 <= 380.0;
    let old = since(&mut Sketch::default(), age, 0.0, 0.0, tight);
    if let Some(s) = k.spark.filter(|_| iw > 210.0) {
        // Garis kecilnya mengalah ke judul, dan ujung kanannya yang tetap tampil.
        let w = (room - old - wide(title, 650, 14.0) - gap - 6.0).clamp(40.0, 93.0);
        g.inside(s, (16.0 + iw - w, 16.0, w, 32.0), (w - 93.0, 0.0));
        room -= w + gap;
    }
    since(g, age, 16.0 + at + room, 16.0 + high / 2.0, tight);
    let lines = heading(title, room - old, tiny);
    let (size, line) = if tiny { (12.5, 14.0) } else { (14.0, 22.0) };
    let top = 16.0 + (high - lines.len() as f64 * line) / 2.0;
    for (i, l) in lines.iter().enumerate() {
        g.text(l, 16.0 + at, base(top + i as f64 * line, line, size), 650, size, INK, Side::Left);
    }
    g.place(k.sketch, 16.0, 16.0);
}

/// Catatan, dipecah menjadi baris selebar w. Tandanya sama dengan `note` di tile.rs.
fn note(words: &str, w: f64) -> Sketch {
    let mut g = Sketch::default();
    let mut y = 0.0;
    for l in words.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let head = l.trim_start_matches('#');
        let head = head.strip_prefix(' ').filter(|_| (1..=3).contains(&(l.len() - head.len())));
        let bullet = l.strip_prefix("- ").or(l.strip_prefix("* "));
        let (weight, size) = if head.is_some() { (700, 14.5) } else { (450, 14.0) };
        let mut left = 0.0;
        if head.is_none() && bullet.is_some() {
            g.text("\u{2022}", 5.0, base(y, 21.0, 14.0), 450, 14.0, INK, Side::Left);
            left = 14.0 + wide("\u{2022}", 450, 14.0);
        }
        y += flow(&mut g, head.or(bullet).unwrap_or(l).trim(), (left, y), w, (weight, size)) + 7.0;
    }
    g
}
/// Tulis satu paragraf dan pindah baris di antara kata. Hasilnya tinggi paragrafnya.
fn flow(g: &mut Sketch, t: &str, (left, top): (f64, f64), w: f64, (weight, size): (u16, f64)) -> f64 {
    let line = size * 1.5;
    let (mut x, mut y) = (left, top);
    for (kind, t, _) in marks(t) {
        let (face, ink) = match kind {
            'b' => (font(700, size), INK),
            'i' => (format!("italic {}", font(weight, size)), INK),
            'c' => (format!("{weight} {size:.2}px '{MONO}'"), INK),
            'a' => (font(weight, size), LINK),
            _ => (font(weight, size), INK),
        };
        for word in t.split_inclusive(' ') {
            let bare = word.trim_end();
            let own = span(bare, &face);
            if x + own > w && x > left && !bare.is_empty() {
                (x, y) = (left, y + line);
            }
            let full = if bare.len() == word.len() { own } else { span(word, &face).max(own + size * 0.2) };
            if kind == 'c' {
                g.rect(x, y + (line - size * 1.3) / 2.0, own, size * 1.3, 0.0, WASH);
            }
            if kind == 'a' {
                g.rect(x, base(y, line, size) + 2.0, full.min(w - x), 1.0, 0.0, LINK);
            }
            g.word(bare, x, base(y, line, size), face.clone(), ink);
            x += full;
        }
    }
    y - top + line
}

/// Judul dan catatan di atas, isinya, lalu keterangannya. Hasilnya beserta ukuran seluruh gambarnya.
fn compose(words: &Words, body: Shot) -> Shot {
    let (pad, big, high) = if words.page { (28.0, (700, 24.0), 31.0) } else { (22.0, (650, 16.0), 22.0) };
    // Gambar yang sempit dilebarkan sedikit supaya judulnya tidak terpotong-potong.
    let w = if words.page { body.w } else { body.w.max((wide(&words.title, big.0, big.1) + 1.0).min(400.0)) }.ceil();
    let split = |t: &str, weight, size| if t.is_empty() { Vec::new() } else { wrap(t, w, 12, weight, size) };
    let (heads, notes) = (split(&words.title, big.0, big.1), split(&words.note, 500, 12.5));
    let mut g = Sketch::default();
    let mut y = pad;
    for l in &heads {
        g.text(l, pad, base(y, high, big.1), big.0, big.1, INK, Side::Left);
        y += high;
    }
    y += if notes.is_empty() { 0.0 } else { 2.0 };
    for l in &notes {
        g.text(l, pad, base(y, 18.0, 12.5), 500, 12.5, INK2, Side::Left);
        y += 18.0;
    }
    y += if words.page { 18.0 } else if heads.len() + notes.len() > 0 { 12.0 } else { 0.0 };
    g.place(body.sketch, pad, y);
    y += body.h;
    if !body.foot.is_empty() {
        g.text(&body.foot, pad, base(y + 8.0, 18.0, 12.5), 500, 12.5, INK2, Side::Left);
        y += 26.0;
    }
    let (w, h) = (w + pad * 2.0, (y + pad).ceil());
    let mut out = Sketch::default();
    out.rect(0.0, 0.0, w, h, 0.0, if words.page { PAGE } else { TILE });
    out.place(g, 0.0, 0.0);
    Shot { sketch: out, w, h, foot: String::new() }
}

/// Salin ke papan klip. Kalau papan klipnya tidak bisa dipakai, gambarnya disimpan sebagai berkas.
pub fn copy(sh: Shell, words: Words, body: Shot) {
    let all = compose(&words, body);
    // Dua kali ukuran layar supaya tetap tajam. Dashboard yang sangat panjang dikecilkan supaya masih bisa dibuat.
    let k = (untracked(pixel_ratio) as f64).max(2.0).min(16000.0 / all.w.max(all.h)).min((6e7 / (all.w * all.h)).sqrt());
    let mut how = RenderOptions::default();
    how.scale = Some(k as f32);
    let made = all.sketch.painter(untracked(dark)).render(size(p(all.w), p(all.h)), how);
    spawn(async move {
        let png = match made.await {
            Ok(png) => png,
            Err(e) => return sh.toast(format!("The image could not be made. {}", e.message()), true, None),
        };
        set_clipboard_image(data_uri("image/png", &png));
        // Di browser, memeriksa papan klip memunculkan pertanyaan izin, jadi tidak diperiksa.
        if cfg!(target_arch = "wasm32") || clipboard_has_image().await {
            return sh.toast("Copied as an image.", false, None);
        }
        match send(format!("/api/image?name={}", escape(&words.title)), png).await {
            Ok(v) => done(sh, "The clipboard can't be used here. ", &v),
            Err(e) => sh.failed(&e),
        }
    });
}

/// Banyaknya kartu yang belum selesai dihitung, untuk pesannya.
pub fn wait(sh: Shell, left: usize) {
    let what = if left == 1 { "1 card is".into() } else { format!("{} cards are", num(left as f64, 0, 0)) };
    sh.toast(if left == 0 { "Still loading. Try again in a moment.".into() } else { format!("{what} still loading. Try again in a moment.") }, true, None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sketch::Op;

    fn said(g: &Sketch) -> Vec<String> {
        g.ops.iter().filter_map(|o| match o {
            Op::Text { s, .. } | Op::Word { s, .. } | Op::Tight { s, .. } => Some(s.clone()),
            _ => None,
        }).collect()
    }
    fn balanced(g: &Sketch) -> bool {
        let mut open = 0;
        g.ops.iter().all(|o| {
            open += match o {
                Op::Turn { .. } | Op::Grow { .. } | Op::Clip { .. } => 1,
                Op::Back => -1,
                _ => 0,
            };
            open >= 0
        }) && open == 0
    }

    #[test]
    fn a_picture_says_what_it_shows() {
        let body = Shot { w: 100.0, h: 50.0, foot: "Rows 1\u{2013}3 of 9".into(), ..Shot::default() };
        let s = compose(&Words { title: "Revenue by month".into(), note: "City: Bali".into(), page: false }, body.clone());
        assert_eq!(said(&s.sketch), ["Revenue by month", "City: Bali", "Rows 1\u{2013}3 of 9"]);
        assert!(balanced(&s.sketch));
        // Yang sempit dilebarkan sampai judulnya muat.
        assert!(s.w > 100.0 + 44.0 && s.h == 22.0 + 22.0 + 2.0 + 18.0 + 12.0 + 50.0 + 26.0 + 22.0);
        assert_eq!(compose(&Words { title: "Revenue by month".into(), note: String::new(), page: true }, body).w, 156.0);
    }

    #[test]
    fn the_age_of_the_data_is_part_of_the_picture() {
        let draw = |age: &Age, tight| {
            let mut g = Sketch::default();
            let used = since(&mut g, age, 200.0, 24.0, tight);
            assert!(balanced(&g));
            (said(&g).join("|"), g.ops.len(), used)
        };
        assert_eq!(draw(&None, false), (String::new(), 0, 0.0));
        let copy = Some(("copy", "3 days ago".to_string(), INK2));
        let (words, ops, used) = draw(&copy, false);
        assert_eq!((words.as_str(), ops), ("3 days ago", 1));
        assert!(used > 12.0);
        // Di tempat sempit cukup ikonnya, dan peringatan selalu memakai ikon.
        let (words, ops, used) = draw(&copy, true);
        assert!(words.is_empty() && ops > 2 && used == 26.0);
        let (words, ops, _) = draw(&Some(("alert", "1 hour ago".into(), WARN)), false);
        assert!(words == "1 hour ago" && ops > 3);
    }

    #[test]
    fn notes_wrap_between_words() {
        let g = note("# Title\n- one **two** three", 60.0);
        assert_eq!(said(&g), ["Title", "\u{2022}", "one", "two", "", "three"]);
        let at = |t: &str| g.ops.iter().find_map(|o| match o {
            Op::Word { s, y, .. } if s == t => Some(*y),
            _ => None,
        }).unwrap();
        assert!(at("three") > at("one"));
    }
}
