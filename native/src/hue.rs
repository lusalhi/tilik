//! Warna slide. Sebuah warna ditulis dengan nama dari template ("p"), nama beserta terang atau gelapnya ("p~40"),
//! kode bebas ("#0f6b5f"), atau dua warna untuk gradasi ("p>x").
use crate::look::SANS;
use nsh_core::prelude::AdaptiveColor;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Merah, hijau, dan biru.
pub type Rgb = [u8; 3];

const WHITE: Rgb = [255; 3];
const DARK: Rgb = [0x17, 0x19, 0x1c];

pub fn read(s: &str) -> Option<Rgb> {
    let h = s.strip_prefix('#').filter(|h| h.len() == 6)?;
    let n = u32::from_str_radix(h, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}
pub fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}
pub fn solid(c: Rgb) -> AdaptiveColor {
    let n = (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32;
    AdaptiveColor::rgb(n, n)
}
/// Terang menurut mata, 0 sampai 1.
pub fn light(c: Rgb) -> f64 {
    let f = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}
/// Seberapa jelas satu warna di atas warna lain. 1 berarti sama, dan 21 berarti hitam di atas putih.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (light(a), light(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}
/// Campuran a dan b. t: bagian b.
pub fn blend(a: Rgb, b: Rgb, t: f64) -> Rgb {
    std::array::from_fn(|i| (a[i] as f64 * (1.0 - t) + b[i] as f64 * t).round() as u8)
}
/// Lebih terang kalau n positif, lebih gelap kalau negatif. n: persen.
fn tone(c: Rgb, n: f64) -> Rgb {
    blend(c, if n > 0.0 { WHITE } else { [0; 3] }, (n.abs() / 100.0).min(1.0))
}
/// Tulisan putih atau gelap, mana yang lebih jelas di atas warna itu.
fn on(c: Rgb, dark: Rgb) -> Rgb {
    if contrast(WHITE, c) >= 4.5 || contrast(WHITE, c) > contrast(dark, c) { WHITE } else { dark }
}

/// Huruf judul yang ikut dibawa Tilik: namanya, tebalnya, penyesuaian ukurannya supaya semuanya tampak sama besar,
/// lalu tinggi di atas dan di bawah garis dasarnya.
pub const HEADS: [(&str, u16, f64, f64, f64); 6] = [
    ("Hanken Grotesk", 800, 1.0, 1.0, 0.303),
    ("Familjen Grotesk", 700, 1.0, 1.025, 0.225),
    ("Young Serif", 400, 0.92, 1.046, 0.366),
    ("Archivo Black", 400, 0.82, 0.878, 0.21),
    ("Sora", 700, 0.84, 0.97, 0.29),
    ("Newsreader SemiBold", 600, 1.0, 0.735, 0.265),
];
/// Nama huruf untuk dibaca orang.
pub fn face_name(f: &str) -> &str {
    if f == "Newsreader SemiBold" { "Newsreader" } else { f }
}

/// Huruf judul dari berkas milik pengguna: ukurannya, dan apakah bisa ikut dibawa di berkas PowerPoint.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Typeface {
    pub face: i64,
    pub name: String,
    pub weight: u16,
    pub bold: bool,
    pub by: f64,
    pub up: f64,
    pub down: f64,
    pub sent: bool,
}
impl Typeface {
    /// Namanya di layar, sama dengan yang diberikan mesin.
    pub fn named(face: i64) -> String {
        format!("Tilik face {face}")
    }
}

/// Rupa sebuah template: warna dan hurufnya. Yang disimpan hanya yang dipilih, sisanya dihitung.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub p: String,
    pub s: String,
    pub x: String,
    pub bg: String,
    pub ink: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extra: Vec<String>,
    pub font: String,
    /// Diisi kalau huruf judulnya dari berkas milik pengguna.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<Typeface>,
}
impl Look {
    /// Huruf judulnya, seperti yang disebut di pilihannya.
    pub fn face(&self) -> String {
        self.file.as_ref().map_or_else(|| self.font.clone(), |f| Typeface::named(f.face))
    }
}
impl Default for Look {
    fn default() -> Look {
        Look { p: "#6d1f45".into(), s: "#ffb37a".into(), x: "#0f6b5f".into(), bg: "#ffffff".into(), ink: "#2a0f1c".into(), extra: Vec::new(), font: "Young Serif".into(), file: None }
    }
}

/// Warna dan huruf yang siap dipakai menggambar.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub bg: Rgb,
    pub ink: Rgb,
    pub sub: Rgb,
    pub line: Rgb,
    pub p: Rgb,
    pub onp: Rgb,
    pub s: Rgb,
    pub ons: Rgb,
    pub x: Rgb,
    pub onx: Rgb,
    pub xt: Rgb,
    pub soft: Rgb,
    pub onsoft: Rgb,
    pub extra: Vec<Rgb>,
    pub font: String,
    /// Berkas huruf judulnya, kalau milik pengguna, dan sudah ada berapa huruf yang selesai dipasang.
    pub file: Option<Typeface>,
    pub turn: u32,
    pub weight: u16,
    /// Penyesuaian ukuran judul.
    pub by: f64,
    /// Tinggi huruf judul di atas dan di bawah garis dasarnya.
    pub rise: (f64, f64),
    /// Huruf badannya, dengan naik dan turunnya.
    pub body: String,
    pub sits: (f64, f64),
}

/// Warna template yang bisa dipilih, beserta namanya.
pub const NAMED: [(&str, &str); 6] = [("p", "Main"), ("s", "Second"), ("x", "Accent"), ("soft", "Soft"), ("ink", "Ink"), ("bg", "Page")];

impl Theme {
    pub fn of(l: &Look) -> Theme {
        let base = Look::default();
        let get = |a: &str, b: &str| read(a).or_else(|| read(b)).unwrap_or(DARK);
        let (p, s, x) = (get(&l.p, &base.p), get(&l.s, &base.s), get(&l.x, &base.x));
        let (bg, ink) = (get(&l.bg, &base.bg), get(&l.ink, &base.ink));
        let dark = if light(ink) < 0.18 { ink } else { DARK };
        let soft = blend(p, bg, 0.8);
        // Warna aksen untuk tulisan dibuat lebih gelap atau lebih terang sampai jelas di atas latarnya.
        let toward = if light(bg) > 0.4 { [0; 3] } else { WHITE };
        let xt = (0..=20).map(|i| blend(x, toward, i as f64 * 0.05)).find(|c| contrast(*c, bg) >= 4.5).unwrap_or(ink);
        let (_, weight, by, up, down) = match &l.file {
            Some(f) => ("", f.weight, f.by, f.up, f.down),
            None => HEADS.into_iter().find(|h| h.0 == l.font).unwrap_or(("", 700, 1.0, 1.0, 0.3)),
        };
        Theme {
            bg, ink, p, s, x, soft, xt, weight, by, rise: (up, down),
            sub: blend(ink, bg, 0.3), line: blend(ink, bg, 0.86),
            onp: on(p, dark), ons: on(s, dark), onx: on(x, dark), onsoft: on(soft, dark),
            extra: l.extra.iter().filter_map(|c| read(c)).collect(),
            font: l.face(),
            turn: l.file.as_ref().map_or(0, crate::letters::need),
            file: l.file.clone(),
            body: SANS.into(),
            sits: (1.0, 0.303),
        }
    }
    /// Nama huruf judulnya untuk dibaca orang.
    pub fn called(&self) -> &str {
        self.file.as_ref().map_or_else(|| face_name(&self.font), |f| &f.name)
    }
    /// Template yang sama dengan huruf Arial, yang ada di semua komputer.
    pub fn arial(&self) -> Theme {
        let sits = (0.905, 0.212);
        Theme { font: "Arial".into(), file: None, weight: 700, by: 0.94, rise: sits, body: "Arial".into(), sits, ..self.clone() }
    }
    fn named(&self, k: &str) -> Option<Rgb> {
        Some(match k {
            "bg" => self.bg,
            "ink" => self.ink,
            "sub" => self.sub,
            "line" => self.line,
            "p" => self.p,
            "onp" => self.onp,
            "s" => self.s,
            "ons" => self.ons,
            "x" => self.x,
            "onx" => self.onx,
            "xt" => self.xt,
            "soft" => self.soft,
            "onsoft" => self.onsoft,
            _ => *self.extra.get(k.strip_prefix('e')?.parse::<usize>().ok()?)?,
        })
    }
    /// Satu warna. Yang tidak dikenal, misalnya warna tambahan dari template lain, menjadi warna utama.
    pub fn one(&self, c: &str) -> Rgb {
        if let Some(c) = read(c) {
            return c;
        }
        let (k, n) = c.split_once('~').map_or((c, 0.0), |(k, n)| (k, n.parse().unwrap_or(0.0)));
        tone(self.named(k).unwrap_or(self.p), n)
    }
    /// Satu warna, atau dua untuk gradasi.
    pub fn paint(&self, c: &str) -> (Rgb, Option<Rgb>) {
        match c.split_once('>') {
            Some((a, b)) => (self.one(a), Some(self.one(b))),
            None => (self.one(c), None),
        }
    }
    /// Warna yang bisa dipilih, dengan nama dan terang gelapnya: enam dari template, ditambah yang dibuat sendiri.
    pub fn tones(&self) -> Vec<Vec<(String, String, Rgb)>> {
        let more = (0..self.extra.len()).map(|i| (format!("e{i}"), format!("Extra {}", i + 1)));
        NAMED.iter().map(|(k, n)| (k.to_string(), n.to_string())).chain(more).map(|(k, name)| {
            let c = self.one(&k);
            // Warna yang sudah terang atau gelap sekali hanya punya satu arah.
            let steps: [i32; 5] = match light(c) {
                l if l > 0.9 => [-6, -14, -28, -45, -65],
                l if l < 0.03 => [85, 68, 50, 32, 16],
                _ => [70, 45, 20, -25, -50],
            };
            let mut out = vec![(k.clone(), name.clone(), c)];
            out.extend(steps.iter().map(|n| {
                let v = format!("{k}~{n}");
                let c = self.one(&v);
                (v, format!("{name}, {}% {}", n.abs(), if *n > 0 { "lighter" } else { "darker" }), c)
            }));
            out
        }).collect()
    }
    /// Rupa yang sama untuk sesuatu di atas warna itu. Tulisan, garis, dan batang yang tidak terbaca di sana diganti terang atau gelap.
    pub fn over(&self, under: &str) -> Over {
        let (a, b) = self.paint(under);
        let below: Vec<Rgb> = match b {
            Some(b) => vec![a, b, blend(a, b, 0.5)],
            None => vec![a],
        };
        let worst = |c: Rgb| below.iter().map(|b| contrast(c, *b)).fold(f64::INFINITY, f64::min);
        let dark = if light(self.ink) < 0.18 { self.ink } else { DARK };
        let good = if worst(WHITE) > worst(dark) { WHITE } else { dark };
        let mid = below[below.len() - 1];
        let mut t = self.clone();
        t.sub = if worst(self.sub) >= 3.0 { self.sub } else { blend(good, mid, 0.15) };
        t.line = if worst(self.ink) >= 3.0 { self.line } else { blend(mid, good, 0.28) };
        t.ink = if worst(self.ink) >= 3.0 { self.ink } else { good };
        let bar = |c: Rgb, soft: bool| if worst(c) >= 1.06 { c } else if soft { blend(mid, good, 0.3) } else { good };
        Over { p: bar(self.p, false), s: bar(self.s, false), x: bar(self.x, false), soft: bar(self.soft, true), good, page: mid, below, t }
    }
}

/// Warna di atas alas tertentu. `p`, `s`, `x`, dan `soft` untuk batang dan garis grafik.
#[derive(Clone, Debug, PartialEq)]
pub struct Over {
    pub t: Theme,
    pub p: Rgb,
    pub s: Rgb,
    pub x: Rgb,
    pub soft: Rgb,
    pub good: Rgb,
    pub page: Rgb,
    below: Vec<Rgb>,
}
impl Over {
    /// Seberapa jelas sebuah warna di atas alasnya. Kalau alasnya gradasi, yang dihitung bagian yang paling tidak jelas.
    fn worst(&self, c: Rgb) -> f64 {
        self.below.iter().map(|b| contrast(c, *b)).fold(f64::INFINITY, f64::min)
    }
    /// Warna tulisan. Warna yang diatur sendiri terangnya tidak diganti, karena itu memang kemauan pengguna.
    pub fn text(&self, c: &str) -> Rgb {
        let v = self.t.one(if c.is_empty() { "ink" } else { c });
        if c.contains(['~', '#']) || self.worst(v) >= 3.0 { v } else { self.good }
    }
    /// Warna deret pertama grafik yang dipilih pengguna.
    pub fn bar(&self, c: &str) -> Rgb {
        match c {
            "" | "p" => self.p,
            "s" => self.s,
            "x" => self.x,
            "soft" => self.soft,
            _ => {
                let c = self.t.one(c);
                if self.worst(c) >= 1.06 { c } else { self.good }
            }
        }
    }
}

/// Rona 0 sampai 360, lalu kepekatan dan terangnya 0 sampai 1.
pub fn from_hsv(h: f64, s: f64, v: f64) -> Rgb {
    let f = |n: f64| {
        let k = (n + h / 60.0).rem_euclid(6.0);
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    };
    [f(5.0), f(3.0), f(1.0)]
}
pub fn to_hsv(c: Rgb) -> (f64, f64, f64) {
    let [r, g, b] = c.map(|v| v as f64 / 255.0);
    let (top, low) = (r.max(g).max(b), r.min(g).min(b));
    let d = top - low;
    let h = if d == 0.0 { 0.0 } else if top == r { ((g - b) / d).rem_euclid(6.0) } else if top == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    (h * 60.0, if top == 0.0 { 0.0 } else { d / top }, top)
}
/// Bagian warna yang sedang dipilih: warna tunggal, atau salah satu ujung gradasi.
pub fn ends(c: &str) -> (&str, Option<&str>) {
    c.split_once('>').map_or((c, None), |(a, b)| (a, Some(b)))
}
/// Ganti satu ujungnya.
pub fn with_end(c: &str, end: usize, to: &str) -> String {
    match (ends(c), end) {
        ((a, _), 1) => format!("{a}>{to}"),
        ((_, Some(b)), _) => format!("{to}>{b}"),
        _ => to.into(),
    }
}
/// Nyalakan atau matikan gradasinya.
pub fn flip_blend(c: &str) -> String {
    match ends(c) {
        (a, Some(_)) => a.into(),
        (a, None) if a.contains(['~', '#']) => format!("{a}>x"),
        (a, None) => format!("{a}>{a}~-50"),
    }
}
/// Kode warna bebas yang disebut di sebuah isi, tanpa yang kembar.
pub fn used(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Array(l) => l.iter().for_each(|x| used(x, out)),
        Value::Object(m) => m.iter().for_each(|(k, x)| match x {
            Value::String(s) if k == "c" || k == "back" => {
                for c in s.split('>').filter(|c| read(c).is_some()) {
                    if !out.iter().any(|o| o == c) {
                        out.push(c.into());
                    }
                }
            }
            _ => used(x, out),
        }),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn nila() -> Theme {
        crate::kinds::theme("nila").unwrap()
    }

    #[test]
    fn any_color_survives_the_picker() {
        for c in [[0, 0, 0], [255; 3], [67, 85, 201], [203, 70, 33], [10, 200, 120], [250, 10, 200]] {
            let (h, s, v) = to_hsv(c);
            assert_eq!(from_hsv(h, s, v), c);
        }
        assert_eq!(from_hsv(120.0, 1.0, 1.0), [0, 255, 0]);
    }

    #[test]
    fn colors_are_read_by_name_tone_and_code() {
        let t = nila();
        assert_eq!((hex(t.one("p")), hex(t.one("#0F6b5f"))), ("#4355c9".into(), "#0f6b5f".into()));
        assert_eq!((hex(t.one("p~100")), hex(t.one("p~-100"))), ("#ffffff".into(), "#000000".into()));
        assert_eq!(t.paint("p>#000000"), (t.p, Some([0; 3])));
        assert_eq!((read("#12"), read("#zzzzzz"), t.one("e3")), (None, None, t.p));
        assert_eq!(t.tones().iter().map(Vec::len).sum::<usize>(), 36);
    }

    #[test]
    fn text_that_cannot_be_read_turns_light_or_dark() {
        let t = nila();
        assert_eq!(t.over("bg").text("ink"), t.ink);
        assert_eq!(hex(t.over("p").text("ink")), "#ffffff");
        // Kuning terang: tulisan putih diganti gelap.
        assert_eq!(t.over("s").text("onp"), t.ink);
        // Kode warna sendiri dibiarkan.
        assert_eq!(hex(t.over("p").text("#4355c9")), "#4355c9");
        // Batang sewarna alasnya akan hilang, jadi diganti.
        assert_ne!(t.over("p").bar("p"), t.p);
        assert_eq!(t.over("bg").bar("s"), t.s);
    }

    #[test]
    fn every_template_has_readable_text() {
        for id in crate::kinds::THEMES {
            let t = crate::kinds::theme(id).unwrap();
            for (a, b) in [(t.ink, t.bg), (t.sub, t.bg), (t.onp, t.p), (t.ons, t.s), (t.onsoft, t.soft), (t.xt, t.bg)] {
                assert!(contrast(a, b) >= 4.5, "{id}: {} on {}", hex(a), hex(b));
            }
            assert!(contrast(t.onx, t.x) >= 3.0, "{id}");
        }
        let own = Theme::of(&Look { p: "#ffe45c".into(), ..Look::default() });
        assert_eq!(hex(own.onp), "#2a0f1c");
        assert!(contrast(own.xt, own.bg) >= 4.5);
    }

    #[test]
    fn a_blend_keeps_its_other_end() {
        assert_eq!((with_end("p>x", 0, "s"), with_end("p>x", 1, "s"), with_end("p", 0, "s")), ("s>x".into(), "p>s".into(), "s".into()));
        assert_eq!((flip_blend("p"), flip_blend("p>x"), flip_blend("#112233")), ("p>p~-50".into(), "p".into(), "#112233>x".into()));
        let mut out = Vec::new();
        used(&json!([{ "back": "#aabbcc>p", "els": [{ "c": "#112233", "alt": "#999999" }, { "c": "#aabbcc" }] }]), &mut out);
        assert_eq!(out, ["#aabbcc", "#112233"]);
    }
}
