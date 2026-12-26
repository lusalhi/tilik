//! Warna dan huruf.
use nsh_core::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;

macro_rules! tones { ($($name:ident $light:literal $dark:literal)*) => { $(pub const $name: AdaptiveColor = AdaptiveColor::rgb($light, $dark);)* } }

tones! {
    PAGE 0xffffff 0x141618
    TILE 0xffffff 0x1e2225
    WELL 0xf3f5f6 0x1e2225
    NOOK 0xf3f5f6 0x3a4147
    CARD 0xffffff 0x252a2e
    RAISE 0xffffff 0x23272b
    WASH 0xe6eaed 0x2c3136
    SEA 0xf5f7f8 0x1a1d20
    SUM 0xf3f5f6 0x282d31
    LIFT 0xffffff 0x3a4147
    INK 0x17191c 0xeef0f2
    INK2 0x5d6268 0xa9b0b6
    INK3 0x696f75 0x939aa1
    LINE 0xdfe3e6 0x30353a
    LINE2 0xe6eaed 0x2c3135
    EDGE 0x858c92 0x737b82
    ACTION 0x4355c9 0x566be4
    ACTION2 0x3646ae 0x4a5ed6
    ON_ACTION 0xffffff 0xffffff
    LINK 0x3b4cb8 0xa0b1ff
    DANGER 0xac1a3e 0xff93a4
    ON_DANGER 0xffffff 0x2b050e
    FOCUS 0x3b4cb8 0xa0b1ff
    DANGER_WASH 0xfddfe5 0x452128
    GOOD 0x0a6b5f 0x62d0be
    GOOD_WASH 0xd0f0e8 0x153730
    WARN 0x7d5400 0xe9bb58
    WARN_WASH 0xfeedc9 0x3b2e14
    NOTE_WASH 0xe1e7ff 0x272d4e
    NILA 0x4355c9 0x637af0
    KUNYIT 0xd99a12 0xe2a730
    BATA 0xd2512e 0xe4653f
    SPOT 0xcb4621 0xe4653f
    REST 0x868d94 0x7a828a
    GHOST 0x8b9299 0x858d94
    GHOST_BAR 0xcdd3d8 0x4b5359
}

/// Warna deret, urutannya menempel ke nama deret.
pub const SERIES: [AdaptiveColor; 6] = [
    AdaptiveColor::rgb(0x4355c9, 0x4d64e1),
    AdaptiveColor::rgb(0xcb4621, 0xd14821),
    AdaptiveColor::rgb(0x09846f, 0x0f9f82),
    AdaptiveColor::rgb(0xd99a12, 0xc3940e),
    AdaptiveColor::rgb(0x8e1f69, 0xa8469b),
    AdaptiveColor::rgb(0x3493dc, 0x5ca2e7),
];
/// Tulisan di atas warna deret.
const ON: [AdaptiveColor; 6] = [
    AdaptiveColor::rgb(0xffffff, 0xffffff),
    AdaptiveColor::rgb(0xffffff, 0xffffff),
    AdaptiveColor::rgb(0xffffff, 0x0c0d0f),
    AdaptiveColor::rgb(0x0c0d0f, 0x0c0d0f),
    AdaptiveColor::rgb(0xffffff, 0xffffff),
    AdaptiveColor::rgb(0x0c0d0f, 0x0c0d0f),
];
/// Tingkat peta panas, dari yang paling kecil.
const RAMP: [AdaptiveColor; 5] = [
    AdaptiveColor::rgb(0xced6fa, 0x2b3563),
    AdaptiveColor::rgb(0xa0aef3, 0x4356b4),
    AdaptiveColor::rgb(0x7081e1, 0x6178e4),
    AdaptiveColor::rgb(0x4355c9, 0x8a9ff7),
    AdaptiveColor::rgb(0x2a3894, 0xb6c4ff),
];

pub const COLORS: usize = SERIES.len();
pub fn series(slot: Option<usize>) -> AdaptiveColor {
    slot.and_then(|s| SERIES.get(s)).copied().unwrap_or(REST)
}
pub fn on_series(slot: Option<usize>) -> AdaptiveColor {
    slot.and_then(|s| ON.get(s)).copied().unwrap_or(CARD)
}

fn blend(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b, u) = (a.to_rgb(), b.to_rgb(), 1.0 - t);
    Rgba { r: a.r * t + b.r * u, g: a.g * t + b.g * u, b: a.b * t + b.b * u, a: a.a * t + b.a * u }.into()
}
/// Sama dengan `color-mix(in srgb, a t, b)`. Bagiannya boleh beda di mode terang dan gelap.
fn mix(a: AdaptiveColor, b: AdaptiveColor, light: f32, dark: f32) -> AdaptiveColor {
    AdaptiveColor::new(blend(a.light, b.light, light), blend(a.dark, b.dark, dark))
}
/// Warna yang dilunakkan untuk latar batang dan sambungan, tetap satu keluarga dengan warna datanya.
pub fn tint(c: AdaptiveColor) -> AdaptiveColor {
    mix(c, TILE, 0.17, 0.30)
}
/// Warna di antara dua tingkat ikut dicampur, supaya jaraknya rata berapa pun banyaknya tingkat. at: 0 sampai 4.
pub fn shade(at: f32) -> AdaptiveColor {
    let i = (at.max(0.0) as usize).min(RAMP.len() - 1);
    match RAMP.get(i + 1) {
        Some(next) if at > i as f32 => mix(*next, RAMP[i], at - i as f32, at - i as f32),
        _ => RAMP[i],
    }
}

/// Tulisan di atas tingkat warna yang sudah jauh dari latarnya, yaitu yang terakhir-terakhir.
pub const ON_SHADE: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0x0c0d0f);

/// Transparansinya boleh beda di mode terang dan gelap.
pub fn fade(c: AdaptiveColor, light: f32, dark: f32) -> AdaptiveColor {
    AdaptiveColor::new(c.light.opacity(light), c.dark.opacity(dark))
}
/// Sedikit lebih terang, untuk yang sedang ditunjuk.
pub fn bright(c: AdaptiveColor) -> AdaptiveColor {
    let up = |c: Hsla| {
        let c = c.to_rgb();
        let f = |v: f32| (v * 1.09).min(1.0);
        Hsla::from(Rgba { r: f(c.r), g: f(c.g), b: f(c.b), a: c.a })
    };
    AdaptiveColor::new(up(c.light), up(c.dark))
}

pub const SANS: &str = "Hanken Grotesk";
pub const MONO: &str = "Geist Mono";

type Key = (u16, u32);
thread_local! { static WIDTHS: RefCell<HashMap<Key, HashMap<String, f64>>> = RefCell::default(); }
/// Lebar tulisan. Diingat, karena satu grafik mengukur tulisan yang sama berkali-kali.
pub fn wide(text: &str, weight: u16, size: f64) -> f64 {
    let key = (weight, (size * 100.0).round() as u32);
    if let Some(w) = WIDTHS.with(|m| m.borrow().get(&key).and_then(|m| m.get(text)).copied()) {
        return w;
    }
    let w = measure(text, weight, size);
    WIDTHS.with(|m| {
        let mut m = m.borrow_mut();
        let m = m.entry(key).or_default();
        if m.len() > 5000 {
            m.clear();
        }
        m.insert(text.into(), w);
    });
    w
}
#[cfg(not(test))]
fn measure(text: &str, weight: u16, size: f64) -> f64 {
    measure_text(&font(weight, size), text).0 as f64
}
#[cfg(test)]
fn measure(text: &str, _: u16, size: f64) -> f64 {
    text.chars().count() as f64 * size * 0.55
}
/// Lebar tulisan dengan huruf apa pun.
#[cfg(not(test))]
pub fn span(text: &str, font: &str) -> f64 {
    measure_text(font, text).0 as f64
}
#[cfg(test)]
pub fn span(text: &str, _: &str) -> f64 {
    text.chars().count() as f64 * 7.0
}
pub fn font(weight: u16, size: f64) -> String {
    format!("{weight} {size:.2}px '{SANS}'")
}
/// Garis dasar tulisan di dalam satu baris setinggi `line` yang mulai di `top`.
pub fn base(top: f64, line: f64, size: f64) -> f64 {
    top + (line - 1.303 * size) / 2.0 + size
}

/// Potong tulisan yang tidak muat, dengan elipsis di ujungnya.
pub fn clip(text: &str, max: f64, weight: u16, size: f64) -> String {
    if wide(text, weight, size) <= max {
        return text.into();
    }
    let all: Vec<char> = text.chars().collect();
    let cut = |n: usize| all[..n].iter().collect::<String>();
    let (mut lo, mut hi) = (0, all.len());
    while lo < hi {
        let m = (lo + hi).div_ceil(2);
        if wide(&(cut(m) + "\u{2026}"), weight, size) <= max { lo = m } else { hi = m - 1 }
    }
    if lo == 0 { String::new() } else { cut(lo).trim_end().to_string() + "\u{2026}" }
}
/// Kata pembuka yang sama di semua nama, misalnya nama tokonya di depan nama cabang.
fn lead(names: &[String]) -> usize {
    let real: Vec<&String> = names.iter().filter(|s| *s != "(empty)" && !(s.starts_with("Other (") && s.ends_with(')'))).collect();
    let [first, _, _, ..] = real.as_slice() else { return 0 };
    let same = |s: &str| first.char_indices().zip(s.chars()).find(|((_, a), b)| a != b).map_or(first.len().min(s.len()), |((i, _), _)| i);
    let n = real.iter().map(|s| same(s)).min().unwrap_or(0);
    let n = first[..n].rfind(' ').map_or(0, |i| i + 1);
    if real.iter().all(|s| s.len() > n) { n } else { 0 }
}
/// Buang kata pembuka yang sama, kalau ada.
pub fn tail(names: &[String]) -> Vec<String> {
    let real = names.iter().find(|s| *s != "(empty)").cloned().unwrap_or_default();
    match lead(names) {
        0 => names.to_vec(),
        n => names.iter().map(|s| s.strip_prefix(&real[..n]).map_or(s.clone(), |r| format!("\u{2026}{r}"))).collect(),
    }
}
/// Pendekkan nama yang tidak muat. Kata pembuka yang sama dibuang dulu, supaya yang tersisa masih bisa dibedakan.
pub fn clip_all(names: &[String], max: impl Fn(usize) -> f64, weight: u16, size: f64) -> Vec<String> {
    if names.iter().enumerate().all(|(i, s)| wide(s, weight, size) <= max(i)) {
        return names.to_vec();
    }
    tail(names).iter().enumerate().map(|(i, s)| clip(s, max(i), weight, size)).collect()
}
/// Pecah tulisan jadi beberapa baris. Baris terakhir dipotong kalau masih ada sisa.
pub fn wrap(text: &str, max: f64, lines: usize, weight: u16, size: f64) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let words: Vec<&str> = text.split(' ').collect();
    let mut line = String::new();
    for (i, w) in words.iter().enumerate() {
        let next = if line.is_empty() { w.to_string() } else { format!("{line} {w}") };
        if line.is_empty() || wide(&next, weight, size) <= max {
            line = next;
        } else if out.len() + 1 >= lines {
            line = clip(&format!("{line} {}", words[i..].join(" ")), max, weight, size);
            break;
        } else {
            out.push(std::mem::replace(&mut line, w.to_string()));
        }
    }
    out.push(clip(&line, max, weight, size));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_names_lose_their_shared_start_first() {
        let names = ["Nusa Kemang", "Nusa Dago", "Nusa Canggu"].map(String::from);
        assert_eq!(tail(&names), ["\u{2026}Kemang", "\u{2026}Dago", "\u{2026}Canggu"]);
        assert_eq!(tail(&["Kopi".into(), "Teh".into(), "Susu".into()]), ["Kopi", "Teh", "Susu"]);
        assert_eq!(clip("Cappuccino", 33.0, 500, 10.0), "Cappu\u{2026}");
        assert_eq!(wrap("one two three four", 56.0, 2, 500, 10.0), ["one two", "three four"]);
        assert_eq!(wrap("one two three four five", 56.0, 2, 500, 10.0), ["one two", "three fou\u{2026}"]);
    }
}
