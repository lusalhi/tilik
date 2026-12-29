//! Presentasi jadi PDF. Yang digambar sama dengan yang tampil di layar, dan tulisannya tetap bisa dipilih dan dicari.
use super::draw::{Step, room, steps};
use super::faces::Faces;
use super::{Added, Ask, H, Ink, Op, Photos, Sheet, W, Word};
use crate::types::{Fail, Res};
use krilla::color::rgb;
use krilla::destination::XyzDestination;
use krilla::geom::{Path, PathBuilder, Point, Size, Transform};
use krilla::image::Image;
use krilla::metadata::Metadata;
use krilla::num::NormalizedF32;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::{Page, PageSettings};
use krilla::paint::{Fill, FillRule, LineCap, LineJoin, LinearGradient, Paint, SpreadMethod, Stop, Stroke, StrokeDash};
use krilla::surface::Surface;
use krilla::{Data, Document};
use std::collections::HashMap;
use std::mem::ManuallyDrop;

/// Kertas A4 untuk slide yang disertai catatannya.
const PAPER: (f64, f64) = (595.0, 842.0);
const EDGE: f64 = 48.0;
/// Ukuran huruf dan tinggi baris catatannya.
const NOTE: (f64, f64) = (11.0, 16.5);
/// Paling banyak titik di gambar sebuah bayangan. Slide yang penuh satu bentuk memakai sekitar 170 ribu.
const MOST_DOTS: f64 = 1e6;
/// Bayangan yang sejauh ini tidak digambar. Lebar slidenya 960.
const SEEN: f64 = 1e5;

fn part(v: f64) -> NormalizedF32 {
    NormalizedF32::new(v.clamp(0.0, 1.0) as f32).unwrap_or(NormalizedF32::ONE)
}
fn color(c: Ink) -> rgb::Color {
    rgb::Color::new(c.0[0], c.0[1], c.0[2])
}
fn fill(c: Ink) -> Fill {
    Fill { paint: color(c).into(), opacity: part(c.alpha()), rule: FillRule::NonZero }
}
fn point(x: f64, y: f64) -> Point {
    Point::from_xy(x as f32, y as f32)
}
fn path(all: &[Step]) -> Option<Path> {
    let mut b = PathBuilder::new();
    for s in all {
        match *s {
            Step::Move(x, y) => b.move_to(x as f32, y as f32),
            Step::Line(x, y) => b.line_to(x as f32, y as f32),
            Step::Curve(a, c, d, e, x, y) => b.cubic_to(a as f32, c as f32, d as f32, e as f32, x as f32, y as f32),
            Step::Close => b.close(),
        }
    }
    b.finish()
}
fn square(x: f64, y: f64, w: f64, h: f64) -> Option<Path> {
    path(&[Step::Move(x, y), Step::Line(x + w, y), Step::Line(x + w, y + h), Step::Line(x, y + h), Step::Close])
}

/// Bayangan yang kabur digambar dulu jadi gambar kecil, karena PDF tidak punya bayangan. Hasilnya gambar dan letaknya.
/// Bentuk yang tembus pandang bayangannya ikut tipis.
fn shade(op: &Op) -> Option<(Image, (f64, f64, f64, f64))> {
    use resvg::{tiny_skia, usvg};
    let (d, defs, paint) = match op {
        Op::Fill { d, c } => (d, String::new(), format!(r##"fill="#000" fill-opacity="{:.4}""##, 0.28 * c.alpha())),
        Op::Blend { d, a, b, area: [x, y, w, h] } => {
            let (cx, cy, half) = (x + w / 2.0, y + h / 2.0, (w + h) / 4.0);
            let stop = |c: &Ink, at: u8| format!(r#"<stop offset="{at}" stop-opacity="{:.4}"/>"#, 0.28 * c.alpha());
            (d, format!(r#"<linearGradient id="g" gradientUnits="userSpaceOnUse" x1="{}" y1="{}" x2="{}" y2="{}">{}{}</linearGradient>"#, cx - half, cy - half, cx + half, cy + half, stop(a, 0), stop(b, 1)), r##"fill="url(#g)""##.into())
        }
        _ => return None,
    };
    // Sama dengan bayangan di layar: kabur 34, turun 14, kepekatan 28%.
    const FAR: f64 = 52.0;
    // Ditulis lagi dari yang terbaca, supaya yang bukan garis tidak ikut masuk ke SVG-nya. Slidenya bisa datang dari komputer lain, dan
    // sebuah SVG bisa menyebut berkas di komputer ini.
    let all = steps(d);
    let (a, b, c, e) = room(&all).filter(|r| [r.0, r.1, r.2, r.3].iter().all(|v| v.abs() < SEEN))?;
    let d = svg(&all);
    let (x, y, w, h) = (a - FAR, b + 14.0 - FAR, c - a + FAR * 2.0, e - b + FAR * 2.0);
    let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="{x} {y} {w} {h}"><filter id="b" filterUnits="userSpaceOnUse" x="{x}" y="{y}" width="{w}" height="{h}"><feGaussianBlur stdDeviation="17"/></filter>{defs}<g filter="url(#b)"><path d="{d}" transform="translate(0 14)" {paint}/></g></svg>"##);
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).ok()?;
    // Yang kabur tidak butuh titik yang rapat.
    let k = (MOST_DOTS / (w * h)).sqrt().min(0.5);
    let (pw, ph) = ((w * k).ceil().max(1.0) as u32, (h * k).ceil().max(1.0) as u32);
    let mut map = tiny_skia::Pixmap::new(pw, ph)?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(k as f32, k as f32), &mut map.as_mut());
    let dots = map.pixels().iter().flat_map(|p| [0, 0, 0, p.alpha()]).collect();
    Some((Image::from_rgba8(dots, pw, ph), (x, y, pw as f64 / k, ph as f64 / k)))
}

/// Garis yang sama, ditulis seperti di SVG.
fn svg(all: &[Step]) -> String {
    all.iter().map(|s| match *s {
        Step::Move(x, y) => format!("M{x} {y}"),
        Step::Line(x, y) => format!("L{x} {y}"),
        Step::Curve(a, b, c, d, x, y) => format!("C{a} {b} {c} {d} {x} {y}"),
        Step::Close => "Z".into(),
    }).collect()
}

struct Pen<'a> {
    photos: &'a Photos,
    faces: Faces,
    images: HashMap<i64, Option<Image>>,
}
impl Pen<'_> {
    fn image(&mut self, id: i64) -> Option<Image> {
        let photos = self.photos;
        self.images.entry(id).or_insert_with(|| {
            let p = photos.get(id)?;
            let data: Data = p.data.clone().into();
            if p.jpeg { Image::from_jpeg(data, true) } else { Image::from_png(data, true) }.ok()
        }).clone()
    }
    fn word(&mut self, g: &mut Surface, t: &Word) {
        let all = self.faces.set(&t.s, &t.font, t.b, t.z, t.gap);
        if t.i {
            // Hurufnya dimiringkan dari garis dasarnya, sama seperti di layar.
            let lean = 14f64.to_radians().tan();
            g.push_transform(&Transform::from_row(1.0, 0.0, -lean as f32, 1.0, (lean * t.y) as f32, 0.0));
        }
        // Tepinya digambar sebagai garis, supaya tulisannya tidak tercatat dua kali.
        for halo in [true, false] {
            let mut x = t.x;
            if let (true, Some(c)) = (halo, t.halo) {
                g.set_fill(None);
                g.set_stroke(Some(Stroke { paint: color(c).into(), width: 4.0, line_join: LineJoin::Round, opacity: part(c.alpha()), ..Stroke::default() }));
            } else if halo {
                continue;
            } else {
                g.set_stroke(None);
                g.set_fill(Some(fill(t.c)));
            }
            for p in &all {
                g.draw_glyphs(point(x, t.y), &p.glyphs, p.font.clone(), &p.text, t.z as f32, halo);
                x += p.wide;
            }
        }
        if t.i {
            g.pop();
        }
    }
    fn draw(&mut self, g: &mut Surface, ops: &[Op]) {
        // Yang dipasang harus dilepas lagi sebanyak itu juga. Bayangan tidak memasang apa-apa.
        let mut open: Vec<bool> = Vec::new();
        let mut lift = false;
        for op in ops {
            if lift && matches!(op, Op::Fill { .. } | Op::Blend { .. }) {
                lift = false;
                if let Some((image, (x, y, w, h))) = shade(op) {
                    g.push_transform(&Transform::from_translate(x as f32, y as f32));
                    if let Some(s) = Size::from_wh(w as f32, h as f32) {
                        g.draw_image(image, s);
                    }
                    g.pop();
                }
            }
            match op {
                Op::Fill { d, c } => {
                    if let Some(p) = path(&steps(d)) {
                        g.set_stroke(None);
                        g.set_fill(Some(fill(*c)));
                        g.draw_path(&p);
                    }
                }
                Op::Stroke { d, c, w, dash, round } => {
                    if let Some(p) = path(&steps(d)) {
                        let (line_cap, line_join) = if *round { (LineCap::Round, LineJoin::Round) } else { (LineCap::Butt, LineJoin::Miter) };
                        let dash = (!dash.is_empty()).then(|| StrokeDash { array: dash.iter().map(|v| *v as f32).collect(), offset: 0.0 });
                        g.set_fill(None);
                        g.set_stroke(Some(Stroke { paint: color(*c).into(), width: *w as f32, line_cap, line_join, opacity: part(c.alpha()), dash, ..Stroke::default() }));
                        g.draw_path(&p);
                    }
                }
                Op::Text(t) => self.word(g, t),
                Op::Turn { x, y, a } => {
                    g.push_transform(&Transform::from_translate(*x as f32, *y as f32).pre_turn(*a));
                    open.push(true);
                }
                Op::Grow { x, y, by } => {
                    g.push_transform(&Transform::from_row(*by as f32, 0.0, 0.0, *by as f32, *x as f32, *y as f32));
                    open.push(true);
                }
                Op::Clip { x, y, w, h } => open.push(clip(g, square(*x, *y, w.max(0.01), h.max(0.01)))),
                Op::Cut { d } => open.push(clip(g, path(&steps(d)))),
                Op::Blend { d, a, b, area: [x, y, w, h] } => {
                    if let Some(p) = path(&steps(d)) {
                        let (cx, cy, half) = (x + w / 2.0, y + h / 2.0, (w + h) / 4.0);
                        let at = |v: f64| v as f32;
                        let stop = |c: &Ink, offset: f64| Stop { offset: part(offset), color: color(*c).into(), opacity: part(c.alpha()) };
                        let paint: Paint = LinearGradient {
                            x1: at(cx - half), y1: at(cy - half), x2: at(cx + half), y2: at(cy + half),
                            transform: Transform::identity(), spread_method: SpreadMethod::Pad, stops: vec![stop(a, 0.0), stop(b, 1.0)], anti_alias: false,
                        }.into();
                        g.set_stroke(None);
                        g.set_fill(Some(Fill { paint, opacity: NormalizedF32::ONE, rule: FillRule::NonZero }));
                        g.draw_path(&p);
                    }
                }
                Op::Image { id, x, y, w, h } => {
                    if let (Some(i), Some(s)) = (self.image(*id), Size::from_wh(*w as f32, *h as f32)) {
                        g.push_transform(&Transform::from_translate(*x as f32, *y as f32));
                        g.draw_image(i, s);
                        g.pop();
                    }
                }
                Op::Dim { by } => {
                    g.push_opacity(part(*by));
                    open.push(true);
                }
                Op::Lift => {
                    lift = true;
                    open.push(false);
                }
                Op::Back => {
                    lift = false;
                    if open.pop() == Some(true) {
                        g.pop();
                    }
                }
            }
        }
        for _ in open.into_iter().filter(|o| *o) {
            g.pop();
        }
    }
}
fn clip(g: &mut Surface, p: Option<Path>) -> bool {
    // Bentuk yang kosong tidak menampilkan apa pun.
    if let Some(p) = p.or_else(|| square(-9.0, -9.0, 0.01, 0.01)) {
        g.push_clip_path(&p, &FillRule::NonZero);
        return true;
    }
    false
}
trait Turned {
    fn pre_turn(self, a: f64) -> Transform;
}
impl Turned for Transform {
    fn pre_turn(self, a: f64) -> Transform {
        let (s, c) = a.to_radians().sin_cos();
        Transform::from_row(c as f32, s as f32, -s as f32, c as f32, self.tx(), self.ty())
    }
}

fn paper(w: f64, h: f64) -> Res<PageSettings> {
    PageSettings::from_wh(w as f32, h as f32).ok_or_else(|| Fail::new("The page has no size."))
}
/// Tempat menggambar di satu halaman. krilla tidak mau dilepas di tengah gambar, jadi gambar yang gagal karena angkanya tidak masuk akal
/// akan mematikan seluruh Tilik. Yang gagal tidak dilepas, dan hanya ekspornya yang batal.
fn sheet<'a>(page: &'a mut Page) -> ManuallyDrop<Surface<'a>> {
    ManuallyDrop::new(page.surface())
}
fn finish(g: ManuallyDrop<Surface>) {
    ManuallyDrop::into_inner(g).finish();
}
/// Slide di atas, catatannya di bawah. Catatan yang panjang berlanjut ke halaman berikutnya.
fn noted(doc: &mut Document, pen: &mut Pen, s: &Sheet) -> Res<usize> {
    let k = (PAPER.0 - EDGE * 2.0) / W;
    let (mut rest, mut pages) = (s.notes.as_slice(), 0);
    loop {
        let mut page = doc.start_page_with(paper(PAPER.0, PAPER.1)?);
        let mut g = sheet(&mut page);
        let mut y = EDGE;
        if pages == 0 {
            g.push_transform(&Transform::from_row(k as f32, 0.0, 0.0, k as f32, EDGE as f32, EDGE as f32));
            pen.draw(&mut g, &s.ops);
            g.pop();
            if let Some(p) = square(EDGE, EDGE, W * k, H * k) {
                g.set_fill(None);
                g.set_stroke(Some(Stroke { paint: rgb::Color::new(0xcf, 0xd5, 0xda).into(), width: 0.75, ..Stroke::default() }));
                g.draw_path(&p);
            }
            y += H * k + 26.0;
        }
        let fits = ((PAPER.1 - EDGE - y) / NOTE.1).floor() as usize;
        let (now, next) = rest.split_at(fits.min(rest.len()));
        for l in now {
            y += NOTE.1;
            pen.word(&mut g, &Word { s: l.clone(), x: EDGE, y: y - 4.5, b: 450, z: NOTE.0, c: Ink([0x17, 0x19, 0x1c, 255]), font: "Hanken Grotesk".into(), ..Word::default() });
        }
        finish(g);
        page.finish();
        pages += 1;
        rest = next;
        if rest.is_empty() {
            return Ok(pages);
        }
    }
}

pub fn write(ask: &Ask, photos: &Photos, added: Added) -> Res<Vec<u8>> {
    let mut doc = Document::new();
    doc.set_metadata(Metadata::new().title(ask.name.clone()).creator("Tilik".into()));
    let mut pen = Pen { photos, faces: Faces::with(added), images: HashMap::new() };
    let (mut list, mut at) = (Outline::new(), 0);
    for s in &ask.sheets {
        if !s.title.is_empty() {
            list.push_child(OutlineNode::new(s.title.clone(), XyzDestination::new(at, Point::from_xy(0.0, 0.0))));
        }
        if ask.notes {
            at += noted(&mut doc, &mut pen, s)?;
            continue;
        }
        let mut page = doc.start_page_with(paper(W, H)?);
        let mut g = sheet(&mut page);
        pen.draw(&mut g, &s.ops);
        finish(g);
        page.finish();
        at += 1;
    }
    doc.set_outline(list);
    doc.finish().map_err(|e| Fail::with("The PDF file could not be made.", format!("{e:?}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn made(notes: usize) -> Vec<u8> {
        let ops = json!([
            { "k": "fill", "d": "M0 0H960V540H0Z", "c": "#ffffff" }, { "k": "lift" }, { "k": "blend", "d": "M10 10H90V50H10Z", "a": "#4355c9", "b": "#ffb020", "area": [10, 10, 80, 40] }, { "k": "back" },
            { "k": "text", "s": "Revenue", "x": 40, "y": 60, "w": 100, "a": 0, "b": 800, "z": 30, "c": "#111111", "font": "Hanken Grotesk", "halo": "#ffffff" },
            { "k": "cut", "d": "" }, { "k": "dim", "by": 0.5 }, { "k": "stroke", "d": "M0 0L20 20", "c": "#111111", "w": 2, "dash": [4, 4], "round": true }, { "k": "image", "id": 9, "x": 0, "y": 0, "w": 10, "h": 10 },
        ]);
        let lines: Vec<String> = (0..notes).map(|i| format!("Line {i}")).collect();
        let ask: Ask = serde_json::from_value(json!({ "name": "Sales", "form": "pdf", "notes": notes > 0, "sheets": [{ "ops": ops, "title": "Revenue grows", "notes": lines }, { "ops": ops, "title": "", "notes": [] }] })).unwrap();
        write(&ask, &Photos::default(), Added::default()).unwrap()
    }
    fn pages(d: &[u8]) -> usize {
        d.windows(7).enumerate().filter(|(_, w)| *w == b"/Count ").filter_map(|(i, _)| String::from_utf8_lossy(&d[i + 7..i + 11]).split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()).max().unwrap_or(0)
    }

    #[test]
    fn each_slide_is_one_page() {
        let d = made(0);
        assert!(d.starts_with(b"%PDF-"));
        assert_eq!(pages(&d), 2);
    }

    #[test]
    fn a_shadow_draws_only_its_shape() {
        let made = |d: &str| {
            let ask: Ask = serde_json::from_value(json!({ "form": "pdf", "sheets": [{ "ops": [{ "k": "lift" }, { "k": "fill", "d": d, "c": "#ffffff" }] }] })).unwrap();
            write(&ask, &Photos::default(), Added::default()).unwrap()
        };
        let png = std::env::temp_dir().join(format!("tilik-shade-{}.png", std::process::id()));
        std::fs::write(&png, include_bytes!("../../assets/tilik.png")).unwrap();
        // Bayangannya digambar lewat SVG, dan sebuah SVG bisa membaca berkas di komputer ini.
        let square = "M200 200H400V400H200Z";
        let tail = format!(r#""/><image x="150" y="150" width="300" height="300" href="{}"/><path d="M0 0"#, png.display());
        assert!([made(square), made("")].contains(&made(&format!("{square}{tail}"))));
        let _ = std::fs::remove_file(&png);
        // Yang jauh lebih besar dari slidenya tidak memakan memori sebanyak itu.
        assert!(made("M0 0H90000V90000H0Z").len() < 2_000_000 && made("M0 0H9V1e38H0Z").len() < 100_000);
    }

    #[test]
    fn numbers_that_make_no_sense_fail_only_this_file() {
        for notes in [false, true] {
            let ask: Ask = serde_json::from_value(json!({ "form": "pdf", "notes": notes, "sheets": [{ "ops": [{ "k": "dim", "by": 0.5 }, { "k": "grow", "x": 1e308, "y": 0, "by": 1e308 }, { "k": "fill", "d": "M0 0H9V9Z", "c": "#112233" }] }] })).unwrap();
            assert!(std::panic::catch_unwind(|| write(&ask, &Photos::default(), Added::default())).is_err());
        }
    }

    #[test]
    fn long_notes_run_on_to_the_next_page() {
        // 26 baris di bawah slidenya, lalu 45 baris tiap halaman. Slide kedua tidak punya catatan.
        assert_eq!((pages(&made(26)), pages(&made(27)), pages(&made(120))), (2, 3, 5));
    }
}
