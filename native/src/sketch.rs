//! Gambar sebagai daftar bentuk. Dipisah dari layar supaya hitungannya bisa diuji tanpa jendela.
use crate::look::{INK, TILE, font, wide};
use nsh_core::canvas::{CanvasTextAlign, LineCap, LineJoin};
use nsh_core::prelude::*;
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Left,
    Middle,
    Right,
}
#[derive(Clone, Debug)]
pub enum Op {
    Fill { d: String, color: AdaptiveColor },
    Stroke { d: String, color: AdaptiveColor, width: f64, dash: &'static [f32], round: bool },
    /// halo: warna tepinya, supaya tulisan kecil tetap terbaca di atas gambar.
    Text { s: String, x: f64, y: f64, weight: u16, size: f64, color: AdaptiveColor, side: Side, halo: Option<AdaptiveColor> },
    /// Tulisan besar yang jarak antar hurufnya diubah. gap: bagian dari ukuran hurufnya.
    Tight { s: String, x: f64, y: f64, size: f64, gap: f64, color: AdaptiveColor },
    /// Tulisan dengan huruf selain huruf biasa.
    Word { s: String, x: f64, y: f64, font: String, color: AdaptiveColor },
    Turn { x: f64, y: f64, angle: f64 },
    Grow { x: f64, y: f64, by: f64 },
    /// Yang digambar setelahnya hanya tampil di kotak ini.
    Clip { x: f64, y: f64, w: f64, h: f64 },
    /// Sama dengan Clip, tapi bentuknya bebas.
    Cut { d: String },
    /// Dua warna yang menyatu miring, dari kiri atas ke kanan bawah kotaknya: x, y, lebar, tinggi.
    Blend { d: String, from: AdaptiveColor, to: AdaptiveColor, area: (f64, f64, f64, f64) },
    /// Gambar yang tersimpan di Tilik.
    Image { id: i64, x: f64, y: f64, w: f64, h: f64 },
    /// Yang digambar setelahnya transparan sebanyak ini.
    Dim { by: f64 },
    /// Yang digambar setelahnya punya bayangan.
    Lift,
    Back,
}
#[derive(Clone, Debug, Default)]
pub struct Sketch {
    pub ops: Vec<Op>,
}

impl Sketch {
    pub fn fill(&mut self, d: impl Into<String>, color: AdaptiveColor) {
        let d = d.into();
        if !d.is_empty() {
            self.ops.push(Op::Fill { d, color });
        }
    }
    pub fn stroke(&mut self, d: impl Into<String>, color: AdaptiveColor, width: f64) {
        self.dash(d, color, width, &[]);
    }
    pub fn dash(&mut self, d: impl Into<String>, color: AdaptiveColor, width: f64, dash: &'static [f32]) {
        let d = d.into();
        if !d.is_empty() {
            self.ops.push(Op::Stroke { d, color, width, dash, round: dash.len() != 2 || dash[0] < 5.0 });
        }
    }
    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, r: f64, color: AdaptiveColor) {
        self.fill(round(x, y, w, h, [r; 4]), color);
    }
    pub fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, color: AdaptiveColor) {
        self.ops.push(Op::Stroke { d: format!("M{x1:.2} {y1:.2}L{x2:.2} {y2:.2}"), color, width: 1.0, dash: &[], round: false });
    }
    pub fn text(&mut self, s: &str, x: f64, y: f64, weight: u16, size: f64, color: AdaptiveColor, side: Side) {
        if !s.is_empty() {
            self.ops.push(Op::Text { s: s.into(), x, y, weight, size, color, side, halo: None });
        }
    }
    /// Angka kecil di atas gambar, dengan tepi sewarna latarnya supaya tetap terbaca.
    pub fn cap(&mut self, s: &str, x: f64, y: f64, side: Side) {
        self.ops.push(Op::Text { s: s.into(), x, y, weight: 600, size: 11.0, color: INK, side, halo: Some(TILE) });
    }
    /// Garis yang ujungnya rata.
    pub fn blunt(&mut self, d: impl Into<String>, color: AdaptiveColor, width: f64) {
        self.ops.push(Op::Stroke { d: d.into(), color, width, dash: &[], round: false });
    }
    /// Tulisan besar dengan jarak antar huruf yang sedikit dirapatkan. gap: bagian dari ukuran hurufnya. Hasilnya lebar tulisan.
    pub fn tight(&mut self, s: &str, x: f64, y: f64, size: f64, gap: f64, color: AdaptiveColor) -> f64 {
        if !s.is_empty() {
            self.ops.push(Op::Tight { s: s.into(), x, y, size, gap, color });
        }
        tight_wide(s, size, gap)
    }
    /// Titik dengan tepi sewarna latarnya.
    pub fn dot(&mut self, x: f64, y: f64, r: f64, color: AdaptiveColor) {
        self.fill(circle(x, y, r + 1.0), TILE);
        self.fill(circle(x, y, r - 1.0), color);
    }
    pub fn place(&mut self, other: Sketch, x: f64, y: f64) {
        self.ops.push(Op::Turn { x, y, angle: 0.0 });
        self.ops.extend(other.ops);
        self.ops.push(Op::Back);
    }
    /// Pasang gambar lain di dalam sebuah kotak. Yang keluar dari kotaknya tidak tampil. by: geseran isinya.
    pub fn inside(&mut self, other: Sketch, (x, y, w, h): (f64, f64, f64, f64), by: (f64, f64)) {
        self.ops.push(Op::Clip { x, y, w, h });
        self.place(other, x + by.0, y + by.1);
        self.ops.push(Op::Back);
    }
    pub fn word(&mut self, s: &str, x: f64, y: f64, font: String, color: AdaptiveColor) {
        self.ops.push(Op::Word { s: s.into(), x, y, font, color });
    }
    /// Ikon yang sama dengan ikon di layar.
    pub fn mark(&mut self, name: &str, x: f64, y: f64, size: f64, thick: f64, color: AdaptiveColor) {
        self.ops.push(Op::Grow { x, y, by: size / 24.0 });
        for d in crate::ui::outline(name) {
            self.stroke(d, color, thick);
        }
        self.ops.push(Op::Back);
    }
    pub fn painter(&self, dark: bool) -> Painter {
        let of = |c: &AdaptiveColor| if dark { c.dark } else { c.light };
        let mut p = Painter::new();
        // Kabur dan jauhnya bayangan tidak ikut mengecil bersama gambarnya, jadi perbesarannya diingat di sini.
        let mut zoom = vec![1.0];
        for op in &self.ops {
            match op {
                Op::Grow { by, .. } => zoom.push(zoom[zoom.len() - 1] * by),
                Op::Turn { .. } | Op::Clip { .. } | Op::Cut { .. } | Op::Dim { .. } | Op::Lift => zoom.push(zoom[zoom.len() - 1]),
                Op::Back => _ = zoom.pop(),
                _ => {}
            }
            p = match op {
                Op::Fill { d, color } => p.fill_style(of(color)).fill_svg(d),
                Op::Stroke { d, color, width, dash, round } => {
                    let dash: Vec<Points> = dash.iter().map(|v| px(*v)).collect();
                    let (cap, join) = if *round { (LineCap::Round, LineJoin::Round) } else { (LineCap::Butt, LineJoin::Miter) };
                    p.stroke_style(of(color)).line_width(*width as f32).line_cap(cap).line_join(join).line_dash(&dash).stroke_svg(d)
                }
                Op::Text { s, x, y, weight, size, color, side, halo } => {
                    let align = match side {
                        Side::Left => CanvasTextAlign::Left,
                        Side::Middle => CanvasTextAlign::Center,
                        Side::Right => CanvasTextAlign::Right,
                    };
                    p = p.font(&font(*weight, *size)).text_align(align);
                    if let Some(c) = halo {
                        p = p.stroke_style(of(c)).line_width(4.0f32).line_join(LineJoin::Round).line_dash(&[]).stroke_text(s, *x as f32, *y as f32);
                    }
                    p.fill_style(of(color)).fill_text(s, *x as f32, *y as f32)
                }
                Op::Tight { s, x, y, size, gap, color } => {
                    p = p.font(&font(700, *size)).text_align(CanvasTextAlign::Left).fill_style(of(color));
                    // Kanvas tidak mengenal jarak antar huruf, jadi hurufnya ditulis satu per satu.
                    let ends: Vec<usize> = s.char_indices().map(|(i, _)| i).chain([s.len()]).collect();
                    for (n, w) in ends.windows(2).enumerate() {
                        let at = if n == 0 { 0.0 } else { wide(&s[..w[1]], 700, *size) - wide(&s[w[0]..w[1]], 700, *size) };
                        p = p.fill_text(s[w[0]..w[1]].trim(), (x + at + n as f64 * gap * size) as f32, *y as f32);
                    }
                    p
                }
                Op::Turn { x, y, angle } => p.save().translate(*x as f32, *y as f32).rotate(angle.to_radians() as f32),
                Op::Word { s, x, y, font, color } => p.font(font).text_align(CanvasTextAlign::Left).fill_style(of(color)).fill_text(s, *x as f32, *y as f32),
                Op::Grow { x, y, by } => p.save().translate(*x as f32, *y as f32).scale(*by as f32, *by as f32),
                Op::Clip { x, y, w, h } => p.save().begin_path().rect(Bounds::new(point(px(*x as f32), px(*y as f32)), size(px(*w as f32), px(*h as f32)))).clip(),
                Op::Cut { d } => p.save().clip_path(&nsh_core::canvas::svg_path(d), nsh_core::canvas::FillRule::NonZero),
                Op::Blend { d, from, to, area: (x, y, w, h) } => {
                    // Sama dengan linear-gradient(135deg) di CSS: panjangnya pas dari sudut ke sudut.
                    let (cx, cy, half) = (x + w / 2.0, y + h / 2.0, (w + h) / 4.0);
                    let at = |s: f64| point(px((cx + s * half) as f32), px((cy + s * half) as f32));
                    let fade = nsh_core::canvas::CanvasGradient::linear(at(-1.0), at(1.0)).add_color_stop(Percentage(0.0), of(from)).add_color_stop(Percentage(1.0), of(to));
                    p.fill_style(fade).fill_svg(d)
                }
                Op::Image { id, x, y, w, h } => p.draw_image(&crate::data::address(&format!("/api/pictures/{id}")), Bounds::new(point(px(*x as f32), px(*y as f32)), size(px(*w as f32), px(*h as f32)))),
                Op::Dim { by } => p.save().global_alpha(*by as f32),
                Op::Lift => {
                    let z = zoom[zoom.len() - 1] as f32;
                    p.save().shadow(Hsla::from(Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.28 }), px(34.0 * z), point(px(0.0), px(14.0 * z)))
                }
                Op::Back => p.restore(),
            };
        }
        p
    }
}

pub fn tight_wide(s: &str, size: f64, gap: f64) -> f64 {
    wide(s, 700, size) + s.chars().count() as f64 * gap * size
}
pub fn circle(x: f64, y: f64, r: f64) -> String {
    format!("M{:.2} {y:.2}A{r:.2} {r:.2} 0 1 1 {:.2} {y:.2}A{r:.2} {r:.2} 0 1 1 {:.2} {y:.2}Z", x - r, x + r, x - r)
}
/// Kotak dengan sudut bulat: kiri atas, kanan atas, kanan bawah, kiri bawah.
pub fn round(x: f64, y: f64, w: f64, h: f64, r: [f64; 4]) -> String {
    if w <= 0.0 || h <= 0.0 {
        return String::new();
    }
    let [a, b, c, d] = r.map(|r| r.min(w / 2.0).min(h / 2.0).max(0.0));
    let (x1, y1) = (x + w, y + h);
    let mut s = format!("M{:.2} {y:.2}H{:.2}", x + a, x1 - b);
    let mut turn = |r: f64, to: (f64, f64), line: String| {
        if r > 0.0 {
            let _ = write!(s, "A{r:.2} {r:.2} 0 0 1 {:.2} {:.2}", to.0, to.1);
        }
        s += &line;
    };
    turn(b, (x1, y + b), format!("V{:.2}", y1 - c));
    turn(c, (x1 - c, y1), format!("H{:.2}", x + d));
    turn(d, (x, y1 - d), format!("V{:.2}", y + a));
    turn(a, (x + a, y), "Z".into());
    s
}
/// Garis patah lewat semua titik.
pub fn through(pts: &[(f64, f64)]) -> String {
    let mut d = String::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        let _ = write!(d, "{}{x:.1} {y:.1}", if i == 0 { "M" } else { "L" });
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_never_overlap() {
        assert_eq!(round(0.0, 0.0, 10.0, 4.0, [0.0; 4]), "M0.00 0.00H10.00V4.00H0.00V0.00Z");
        assert_eq!(round(0.0, 0.0, 4.0, 2.0, [9.0, 0.0, 0.0, 0.0]), "M1.00 0.00H4.00V2.00H0.00V1.00A1.00 1.00 0 0 1 1.00 0.00Z");
        assert!(round(0.0, 0.0, 0.0, 4.0, [1.0; 4]).is_empty());
    }
}
