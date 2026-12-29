//! Menggambar satu slide. Layar, daftar slide, presentasi, dan ekspor memakai gambar yang sama.
use crate::deck::{Dress, El, Flair, From, H, Layer, Link, Par, Sign, Slide, T, Told, W, labels, layers, told};
use crate::format::num;
use crate::hue::{Over, Rgb, Theme, blend, contrast, solid};
use crate::kinds::art;
use crate::look::*;
use crate::model::{Chart, blocked, is_kpi};
use crate::sketch::{Op, Side, Sketch, through};
use crate::table::{Grid, grid};
use nsh_core::prelude::AdaptiveColor;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::rc::Rc;

/// Grafik digambar sekecil di dashboard lalu diperbesar, supaya angkanya terbaca dari jauh.
pub const ZOOM: f64 = 1.4;

/// Isi sebuah grafik di slide.
#[derive(Clone, Default)]
pub enum Got {
    #[default]
    Wait,
    Chart(Rc<Chart>),
    Fail(String),
}

pub struct Stage<'a> {
    pub dress: &'a Dress,
    pub every: &'a [El],
    pub chart: &'a dyn Fn(&El) -> Got,
    pub live: &'a dyn Fn(&Link) -> Option<String>,
    /// Di editor: tempat kosong ikut tampil, dan angka yang mengikuti data digarisbawahi.
    pub edit: bool,
    /// Elemen yang sedang diketik, jadi tidak ikut digambar.
    pub hide: Option<&'a str>,
}

/// Huruf sebuah tulisan di slide.
#[derive(Clone, Debug, PartialEq)]
pub struct Type {
    pub family: String,
    pub weight: u16,
    pub size: f64,
    /// Tinggi baris, sebagai kelipatan ukurannya.
    pub line: f64,
    pub rise: (f64, f64),
    pub slant: bool,
}
/// Tebal huruf sebagian kata yang ditebalkan, dan yang tidak ditebalkan di tulisan yang tebal.
pub const BOLD: u16 = 700;
pub const EVEN: u16 = 500;
impl Type {
    pub fn css(&self) -> String {
        format!("{}{} {:.2}px '{}'", if self.slant { "italic " } else { "" }, self.weight, self.size, self.family)
    }
    /// Huruf yang sama dengan gaya sebagian katanya. Huruf judul hanya punya satu ketebalan.
    pub fn with(&self, look: &Flair, head: bool) -> Type {
        let weight = match look.b.filter(|_| !head) {
            Some(true) => self.weight.max(BOLD),
            Some(false) => EVEN,
            None => self.weight,
        };
        Type { weight, slant: look.i, ..self.clone() }
    }
    pub fn of(e: &El, t: &Theme) -> Type {
        if e.f {
            Type { family: t.font.clone(), weight: t.weight, size: e.s * t.by, line: 1.06, rise: t.rise, slant: false }
        } else {
            Type { family: t.body.clone(), weight: if e.b == 0 { 500 } else { e.b }, size: e.s, line: 1.35, rise: t.sits, slant: false }
        }
    }
    fn wide(&self, s: &str) -> f64 {
        long(s, &self.family, self.weight, self.slant) * self.size / 100.0
    }
}
type Face = (String, u16, bool);
thread_local! { static WIDTHS: RefCell<HashMap<Face, HashMap<String, f64>>> = RefCell::default(); }
/// Lebar tulisan berukuran 100. Diingat, karena slide digambar ulang tiap kali ada yang digeser.
fn long(s: &str, family: &str, weight: u16, slant: bool) -> f64 {
    let key = (family.to_string(), weight, slant);
    if let Some(w) = WIDTHS.with(|m| m.borrow().get(&key).and_then(|m| m.get(s)).copied()) {
        return w;
    }
    #[cfg(not(test))]
    let w = span(s, &format!("{}{weight} 100px '{family}'", if slant { "italic " } else { "" }));
    #[cfg(test)]
    let w = s.chars().count() as f64 * if weight >= 700 { 60.0 } else { 55.0 };
    WIDTHS.with(|m| {
        let mut m = m.borrow_mut();
        let m = m.entry(key).or_default();
        if m.len() > 4000 {
            m.clear();
        }
        m.insert(s.into(), w);
    });
    w
}
/// Lupakan lebar tulisan, karena ada huruf yang baru dipasang.
pub fn forget() {
    WIDTHS.with(|m| m.borrow_mut().clear());
}

/// Sepotong baris yang gayanya sama.
#[derive(Clone, Debug, PartialEq)]
pub struct Bit {
    pub s: String,
    pub x: f64,
    pub w: f64,
    pub face: Type,
    pub look: Flair,
}
/// Tanda di depan sebuah paragraf: titik, atau nomornya.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub k: Sign,
    pub s: String,
    pub x: f64,
}
/// Satu baris tulisan: isinya, letaknya di dalam elemennya, dan bagian yang mengikuti data.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub s: String,
    /// Awalnya di seluruh tulisannya, dalam byte.
    pub at: usize,
    pub x: f64,
    pub y: f64,
    pub marks: Vec<(f64, f64, usize)>,
    pub bits: Vec<Bit>,
    pub sign: Option<Mark>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Lines {
    pub face: Type,
    pub rows: Vec<Row>,
    pub tall: f64,
    /// Lebar satu tingkat poin.
    pub step: f64,
    /// Jarak tiap paragraf dari tepi kirinya.
    pub pads: Vec<f64>,
}
impl Lines {
    /// Letak kursor di titik ini, dalam byte dari awal tulisannya.
    pub fn caret(&self, x: f64, y: f64) -> usize {
        let i = ((y / (self.face.size * self.face.line)).floor().max(0.0) as usize).min(self.rows.len().saturating_sub(1));
        let Some(r) = self.rows.get(i) else { return 0 };
        let mut best = ((r.x - x).abs(), 0);
        let mut from = 0;
        for b in &r.bits {
            for k in b.s.char_indices().map(|c| c.0).chain([b.s.len()]) {
                let d = (b.x + b.face.wide(&b.s[..k]) - x).abs();
                if d < best.0 {
                    best = (d, from + k);
                }
            }
            from += b.s.len();
        }
        r.at + best.1
    }
}
/// Pecah tulisan jadi baris-baris selebar w. Hasilnya awal dan akhir tiap baris, dan urutan paragrafnya.
fn folds(s: &str, w: impl Fn(usize) -> f64, wide: impl Fn(usize, usize) -> f64) -> Vec<(usize, usize, usize)> {
    let mut out = Vec::new();
    let mut at = 0;
    for (n, para) in s.split('\n').enumerate() {
        let w = w(n);
        let (from, end) = (at, at + para.len());
        at = end + 1;
        let (mut start, mut last) = (from, from);
        let stops = para.match_indices(' ').map(|(i, _)| from + i).chain([end]);
        for stop in stops {
            if wide(start, stop) <= w {
                last = stop;
                continue;
            }
            if last > start {
                out.push((start, last, n));
                start = (last + 1).min(stop);
            }
            // Satu kata yang lebih lebar dari kotaknya dipotong di tengah.
            while wide(start, stop) > w {
                let mut cut = start;
                for (i, c) in s[start..stop].char_indices() {
                    let next = start + i + c.len_utf8();
                    if wide(start, next) > w && cut > start {
                        break;
                    }
                    cut = next;
                }
                if cut >= stop {
                    break;
                }
                out.push((start, cut, n));
                start = cut;
            }
            last = stop;
        }
        out.push((start, end.max(start), n));
    }
    out
}
/// Susun tulisan di dalam elemennya. Tulisan di tempat bawaan jenis slide mengecil kalau tidak muat, seperti di PowerPoint.
pub fn lay(e: &El, said: &Told, t: &Theme) -> Lines {
    let s = said.s.as_str();
    let mut face = Type::of(e, t);
    let first = face.size;
    let shrinks = !e.hint.is_empty();
    let par = |n: usize| e.li.get(n).copied().unwrap_or_default();
    let names = if e.li.is_empty() { Vec::new() } else { labels(&e.li, s.split('\n')) };
    let wide = |face: &Type, a: usize, b: usize| if said.looks.is_empty() { face.wide(&s[a..b]) } else { said.cut(a, b).iter().map(|(p, q, l)| face.with(l, e.f).wide(&s[*p..*q])).sum() };
    // Nomor yang panjang, misalnya 10, tetap muat di depan tulisannya.
    let step = |face: &Type| names.iter().enumerate().filter(|(i, _)| par(*i).k == Sign::Num).map(|(_, n)| face.wide(n) + face.size * 0.35).fold(face.size * 1.3, f64::max);
    let pad = |step: f64, n: usize| match par(n) {
        Par { k: Sign::None, .. } => 0.0,
        Par { lv, .. } => step * (lv as f64 + 1.0),
    };
    let (lines, step) = loop {
        let step = step(&face);
        // Sedikit kelonggaran supaya tulisan yang pas tidak turun baris karena pembulatan.
        let lines = folds(s, |n| (e.w - pad(step, n)).max(face.size) + 0.5, |a, b| wide(&face, a, b));
        let broken = shrinks && face.size > first * 0.5 && {
            let tall = lines.len() as f64 * face.size * face.line;
            // Kata yang terpotong di tengah juga berarti hurufnya terlalu besar.
            tall > e.h.max(first * face.line) + 2.0 || lines.windows(2).any(|l| l[0].1 == l[1].0)
        };
        if !broken {
            break (lines, step);
        }
        face.size = (face.size * 0.94).max(first * 0.5);
    };
    let line = face.size * face.line;
    let up = (line - (face.rise.0 + face.rise.1) * face.size) / 2.0 + face.rise.0 * face.size;
    let mut last = usize::MAX;
    let rows = lines.iter().enumerate().map(|(i, &(a, b, n))| {
        let pad = pad(step, n);
        let free = e.w - pad - wide(&face, a, b);
        let x = pad + match e.a.as_str() {
            "mid" => free / 2.0,
            "end" => free,
            _ => 0.0,
        };
        let marks = said.nums.iter().enumerate().filter(|(_, (p, q))| *p < b && *q > a).map(|(n, (p, q))| (x + wide(&face, a, (*p).max(a)), x + wide(&face, a, (*q).min(b)), n)).collect();
        let mut at = x;
        let bits = said.cut(a, b).into_iter().map(|(p, q, look)| {
            let face = face.with(&look, e.f);
            let w = face.wide(&s[p..q]);
            at += w;
            Bit { s: s[p..q].into(), x: at - w, w, face, look }
        }).collect();
        let new = std::mem::replace(&mut last, n) != n;
        let sign = Some(par(n).k).filter(|k| new && *k != Sign::None).map(|k| Mark { k, s: names[n].clone(), x: x - step });
        Row { s: s[a..b].into(), at: a, x, y: i as f64 * line + up, marks, bits, sign }
    }).collect();
    Lines { tall: lines.len() as f64 * line, face, rows, step, pads: (0..s.split('\n').count()).map(|n| pad(step, n)).collect() }
}
/// Gambar tanda sebuah paragraf. Gayanya mengikuti kata pertamanya, seperti di PowerPoint.
pub fn draw_sign(g: &mut Sketch, r: &Row, face: &Type, head: bool, ink: impl Fn(&str) -> AdaptiveColor) {
    let Some(m) = &r.sign else { return };
    let look = r.bits.first().map(|b| b.look.clone()).unwrap_or_default();
    let color = ink(&look.c);
    if m.k == Sign::Dot {
        let u = face.size;
        g.fill(crate::sketch::circle(m.x + u * 0.18, r.y - u * 0.3, u * 0.13), color);
    } else {
        g.word(&m.s, m.x, r.y, face.with(&look, head).css(), color);
    }
}

/// Bentuk kotak dengan lengkung sudut yang boleh lonjong.
pub fn outline(x: f64, y: f64, w: f64, h: f64, r: [(f64, f64); 4]) -> String {
    if w <= 0.0 || h <= 0.0 {
        return String::new();
    }
    // Lengkung dua sudut di sisi yang sama tidak boleh saling melewati.
    let k = [(r[0].0 + r[1].0, w), (r[3].0 + r[2].0, w), (r[0].1 + r[3].1, h), (r[1].1 + r[2].1, h)].iter().map(|(a, b)| if *a > *b { b / a } else { 1.0 }).fold(1.0, f64::min);
    let [a, b, c, d] = r.map(|(x, y)| (x * k, y * k));
    let (x1, y1) = (x + w, y + h);
    let mut s = format!("M{:.2} {y:.2}H{:.2}", x + a.0, x1 - b.0);
    let mut turn = |r: (f64, f64), to: (f64, f64), line: String| {
        if r.0 > 0.0 && r.1 > 0.0 {
            let _ = write!(s, "A{:.2} {:.2} 0 0 1 {:.2} {:.2}", r.0, r.1, to.0, to.1);
        }
        s += &line;
    };
    turn(b, (x1, y + b.1), format!("V{:.2}", y1 - c.1));
    turn(c, (x1 - c.0, y1), format!("H{:.2}", x + d.0));
    turn(d, (x, y1 - d.1), format!("V{:.2}", y + a.1));
    turn(a, (x + a.0, y), "Z".into());
    s
}
fn wash(g: &mut Sketch, d: String, (a, b): (Rgb, Option<Rgb>), area: (f64, f64, f64, f64)) {
    match b {
        Some(b) if !d.is_empty() => g.ops.push(Op::Blend { d, from: solid(a), to: solid(b), area }),
        _ => g.fill(d, solid(a)),
    }
}

/// Penerjemah warna: dari warna grafik Tilik ke warna template.
pub struct Skin {
    map: Vec<(Rgb, Rgb)>,
    page: Rgb,
    good: Rgb,
    /// Warna tulisan di dalam batang.
    inside: Rgb,
}
fn plain(c: AdaptiveColor) -> Rgb {
    let c = c.light.to_rgb();
    [c.r, c.g, c.b].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
}
/// Warna deret, dimulai dari yang dipilih pengguna.
pub fn rows_of(o: &Over, c: &str) -> [Rgb; COLORS] {
    let main = o.bar(c);
    let mut all = vec![main];
    for next in [o.x, o.p, o.s, o.bar("p~40"), o.bar("x~40"), o.bar("s~-30"), o.bar("p~-40"), o.bar("ink~40")] {
        if !all.contains(&next) {
            all.push(next);
        }
    }
    std::array::from_fn(|i| all.get(i).copied().unwrap_or(main))
}
impl Skin {
    pub fn new(o: &Over, c: &str) -> Skin {
        let all = rows_of(o, c);
        let page = o.page;
        // Warna sorotan Tilik sama dengan warna deret keduanya, jadi di sini juga satu warna: aksennya, atau warna lain
        // kalau batangnya sendiri sudah sewarna itu.
        let glow = all[1];
        let mut map = vec![
            (plain(INK), o.t.ink), (plain(INK2), o.t.sub), (plain(INK3), o.t.sub), (plain(EDGE), o.t.sub),
            (plain(LINE), o.t.line), (plain(LINE2), o.t.line), (plain(WASH), o.t.line), (plain(SEA), blend(page, o.t.line, 0.35)), (plain(WELL), blend(page, o.t.line, 0.5)),
            (plain(TILE), page), (plain(SUM), blend(page, o.t.line, 0.5)), (plain(SPOT), glow),
            (plain(GHOST_BAR), o.soft), (plain(GHOST), blend(o.t.sub, page, 0.35)), (plain(REST), blend(o.t.sub, page, 0.35)),
        ];
        for (i, c) in all.iter().enumerate() {
            map.push((plain(SERIES[i]), *c));
            map.push((plain(tint(SERIES[i])), blend(page, *c, 0.2)));
        }
        // Tanda naik dan turun memakai rona terangnya di latar yang gelap.
        for c in [GOOD, DANGER, WARN] {
            let night = plain(AdaptiveColor { light: c.dark, dark: c.dark });
            if contrast(night, page) > contrast(plain(c), page) {
                map.push((plain(c), night));
            }
        }
        for i in 0..=40 {
            let at = i as f32 / 10.0;
            map.push((plain(shade(at)), if at <= 3.0 { blend(page, all[0], 0.24 + 0.76 * at as f64 / 3.0) } else { blend(all[0], o.good, (at as f64 - 3.0) * 0.35) }));
        }
        let dark = if o.good == [255; 3] { [0x17, 0x19, 0x1c] } else { o.good };
        let inside = if contrast([255; 3], all[0]) >= contrast(dark, all[0]) { [255; 3] } else { dark };
        Skin { map, page, good: o.good, inside }
    }
    pub fn dye(&self, c: AdaptiveColor, text: bool) -> AdaptiveColor {
        let was = plain(c);
        let far = |a: Rgb| (0..3).map(|i| (a[i] as i32 - was[i] as i32).abs()).max().unwrap_or(0);
        let near = self.map.iter().map(|(a, b)| (far(*a), *b)).min_by_key(|m| m.0).filter(|m| m.0 <= 5);
        let to = match near {
            _ if text && (was == [255; 3] || was == [0x0c, 0x0d, 0x0f]) => self.inside,
            Some((_, b)) => b,
            None if text && contrast(was, self.page) < 3.0 => self.good,
            None => was,
        };
        let a = c.light.to_rgb().a;
        fade(solid(to), a, a)
    }
    pub fn over(&self, g: &mut Sketch) {
        for op in &mut g.ops {
            match op {
                Op::Fill { color, .. } | Op::Stroke { color, .. } => *color = self.dye(*color, false),
                Op::Text { color, halo, .. } => {
                    *color = self.dye(*color, true);
                    if let Some(h) = halo {
                        *h = self.dye(*h, false);
                    }
                }
                Op::Word { color, .. } | Op::Tight { color, .. } => *color = self.dye(*color, true),
                Op::Blend { from, to, .. } => (*from, *to) = (self.dye(*from, false), self.dye(*to, false)),
                _ => {}
            }
        }
    }
}

/// Tabel yang sudah disusun di dalam elemennya. Ekspor memakai susunan yang sama.
pub struct Sheet {
    pub grid: Grid,
    pub size: Vec<f64>,
    /// Jarak tulisan dari sisi kiri dan kanan tiap kolom.
    pub pads: Vec<(f64, f64)>,
    /// Ukuran huruf, tinggi seluruh kepalanya, tinggi tiap tingkat di atas judul kolomnya, dan tinggi tiap baris.
    pub font: f64,
    pub head: f64,
    pub level: f64,
    pub line: f64,
    /// Banyaknya baris yang muat, dan keterangan kalau ada yang tidak ikut.
    pub rows: usize,
    pub note: String,
}
pub const NOTE: f64 = 24.0;
/// Jarak tulisan dari sisi kolomnya.
const GAP: f64 = 8.0;
/// Jarak di tepi tabel. Tulisannya rata dengan tepi elemen, tapi tidak boleh menempel di tepi sel yang berwarna.
fn edge(tint: bool) -> f64 {
    if tint { GAP } else { 0.0 }
}
/// Lebar kolom yang ikut di tempat selebar w. Kalau tidak semuanya muat, tulisan boleh terpotong tapi angka tidak,
/// karena "Rp 22…" bisa salah dibaca. Kolom paling kanan yang tidak muat ditinggalkan.
fn spread(g: &Grid, font: f64, w: f64, tint: &[bool]) -> Vec<f64> {
    let mut size: Vec<f64> = g.size.iter().map(|s| s * font / 13.0).collect();
    if size.iter().sum::<f64>() > w {
        // Jarak antar kolom di slide lebih sempit daripada di tabel, dan kedua tepinya tanpa jarak kecuali kalau berwarna.
        let spare = |k: usize| GAP - edge(tint[k]);
        size.iter_mut().for_each(|s| *s -= 4.0);
        size[0] -= spare(0);
        let least: Vec<f64> = size.iter().zip(&g.right).map(|(s, right)| if *right { *s } else { s.min(110.0) }).collect();
        let mut used = 0.0;
        let n = least.iter().enumerate().take_while(|(k, s)| {
            used += **s;
            used <= w + spare(*k)
        }).count().max(1);
        size.truncate(n);
        let (had, more) = (least[..n].iter().sum::<f64>() - spare(n - 1), size.iter().zip(&least).map(|(s, l)| s - l).sum::<f64>());
        let by = if more > 0.0 { ((w - had) / more).clamp(0.0, 1.0) } else { 0.0 };
        size.iter_mut().zip(&least).for_each(|(s, l)| *s = l + (*s - l) * by);
        size[n - 1] -= spare(n - 1);
    }
    let all = size.iter().sum::<f64>().max(1.0);
    size.iter().map(|s| s / all * w).collect()
}
pub fn sheet(c: &Rc<Chart>, w: f64, h: f64) -> Sheet {
    // Rentang disimpan di elemen slide. Nomor, peringkat, dan total tetap memakai seluruh hasil.
    let page = &c.viz["slideRows"];
    let paged = c.opts.kind == "table" && page["count"].as_u64().is_some_and(|n| n > 0);
    let (start, limit) = if paged {
        (page["start"].as_u64().unwrap_or(0).min(c.res.rows.len() as u64) as usize,
            page["count"].as_u64().unwrap_or(60).min(60) as usize)
    } else { (0, 60) };
    let mut g = grid(c, start, limit);
    let natural: f64 = g.size.iter().sum::<f64>().max(1.0);
    let foot = !g.foot.is_empty() as usize;
    let above = g.titles.first().map_or(1, Vec::len).max(1) as f64 - 1.0;
    let tall = |f: f64| f * 1.3 + 10.0 + above * (f * 1.3 + 4.0);
    // Sebesar mungkin sampai 18. Mengecil sampai 12 kalau baris atau kolomnya banyak.
    let fits = |f: f64| natural * f / 13.0 <= w && tall(f) + (g.all.min(g.rows.len()) + foot) as f64 * (f * 1.3 + 9.0) <= h;
    let font = if paged { 12.0 } else { (0..=12).map(|i| 18.0 - i as f64 * 0.5).find(|f| fits(*f)).unwrap_or(12.0) };
    let (head, level, least) = (tall(font), font * 1.3 + 4.0, font * 1.3 + 9.0);
    let room = |extra: f64| (((h - head - extra) / least).floor() - foot as f64).max(1.0) as usize;
    let tint: Vec<bool> = (0..g.size.len()).map(|k| g.header.bg.is_some() || g.total.bg.is_some() && foot > 0 || g.rows.iter().any(|r| r[k].bg.is_some())).collect();
    let (size, across) = (spread(&g, font, w, &tint), g.size.len());
    let n = size.len();
    let pads = (0..n).map(|k| (if k == 0 { edge(tint[k]) } else { GAP }, if k + 1 == n { edge(tint[k]) } else { GAP })).collect();
    let narrow = size.len() < across;
    let rows = if !paged && g.all <= room(if narrow || g.first.is_some() { NOTE } else { 0.0 }) { g.rows.len() } else { room(NOTE).min(g.rows.len()) };
    let real = g.sums[..rows].iter().filter(|s| !**s).count();
    let one = |n: usize| num(n as f64, 0, 0);
    // Hasil yang sudah dipotong tidak boleh tampak seperti seluruh datanya. Tabel silang meringkasnya, jadi disebut terpisah.
    let (short, plain) = (rows < g.all, g.first == Some(g.data));
    let said = if paged && rows > 0 {
        Some(format!("Rows {}–{} of {}{}", one(start + 1), one(start + rows), if plain { "the first " } else { "" }, one(g.data)))
    } else {
        short.then(|| format!("{} of {}{} rows", one(real), if plain { "the first " } else { "" }, one(g.data)))
    };
    if paged && (rows == 0 || start + rows < g.all) {
        g.foot.clear();
    }
    let foot = usize::from(!g.foot.is_empty());
    let based = g.first.filter(|_| !(short && plain)).map(|n| if plain { format!("Only the first {} rows", one(n)) } else { format!("From the first {} rows of data", one(n)) });
    let note = [said, narrow.then(|| format!("{} of {} columns", one(size.len()), one(across))), based].into_iter().flatten().collect::<Vec<_>>().join("  \u{b7}  ");
    let line = ((h - head - if note.is_empty() { 0.0 } else { NOTE }) / (rows + foot).max(1) as f64).clamp(least, font * 1.3 + 17.0);
    g.titles.truncate(size.len());
    g.foot.truncate(size.len());
    g.rows.iter_mut().for_each(|r| r.truncate(size.len()));
    Sheet { grid: g, size, pads, font, head, level, line, rows, note }
}
fn draw_sheet(s: &Sheet, w: f64, skin: &Skin) -> Sketch {
    let mut g = Sketch::default();
    let (n, f) = (s.size.len(), s.font);
    let mut x = 0.0;
    let put = |g: &mut Sketch, k: usize, x: f64, (y, h): (f64, f64), t: &str, weight: u16, ink: AdaptiveColor, sign: &str, right: bool| {
        let (l, r) = s.pads[k];
        let room = s.size[k] - l - r - if sign.is_empty() { 0.0 } else { f };
        let t = clip(t, room.max(1.0) / 1.0, weight, f);
        let (at, side) = if right { (x + s.size[k] - r, Side::Right) } else { (x + l, Side::Left) };
        g.text(&t, at, base(y, h, f), weight, f, ink, side);
        if !sign.is_empty() {
            g.mark(sign, at - wide(&t, weight, f) - f, y + h / 2.0 - f * 0.44, f * 0.88, 2.6, ink);
        }
    };
    for k in 0..n {
        let end = s.grid.titles[k].len() - 1;
        let header = s.grid.header;
        if let Some(bg) = header.bg {
            g.rect(x, 0.0, s.size[k], s.head, 0.0, bg);
        }
        for (l, t) in s.grid.titles[k].iter().enumerate() {
            // Nama kelompok berdiri di kiri kolom-kolomnya.
            let y = l as f64 * s.level;
            put(&mut g, k, x, (y, if l < end { s.level } else { s.head - 4.0 - y }), t, 600, if header.bg.is_some() { header.ink } else { skin.dye(header.ink, true) }, "", s.grid.right[k] && l == end);
        }
        for (i, r) in s.grid.rows.iter().take(s.rows).enumerate() {
            let (c, y) = (&r[k], s.head + i as f64 * s.line);
            if let Some(bg) = c.bg {
                g.rect(x, y, s.size[k], s.line, 0.0, if c.custom { bg } else { skin.dye(bg, false) });
            }
            put(&mut g, k, x, (y, s.line), &c.text, if k == 0 { c.weight.max(650) } else { c.weight.max(500) }, if c.custom { c.ink } else { skin.dye(c.ink, true) }, c.sign, s.grid.right[k]);
        }
        if let Some(t) = s.grid.foot.get(k) {
            let total = s.grid.total;
            let y = s.head + s.rows as f64 * s.line;
            if let Some(bg) = total.bg {
                g.rect(x, y, s.size[k], s.line, 0.0, bg);
            }
            put(&mut g, k, x, (y, s.line), t, 700, if total.bg.is_some() { total.ink } else { skin.dye(total.ink, true) }, "", s.grid.right[k]);
        }
        x += s.size[k];
    }
    g.rect(0.0, s.head - 2.0, w, 2.0, 0.0, skin.dye(INK, false));
    for i in 1..=s.rows {
        g.rect(0.0, s.head + i as f64 * s.line - 1.0, w, 1.0, 0.0, skin.dye(if i == s.rows && !s.grid.foot.is_empty() { EDGE } else { LINE }, false));
    }
    if !s.note.is_empty() {
        let y = s.head + (s.rows + !s.grid.foot.is_empty() as usize) as f64 * s.line;
        g.text(&s.note, 0.0, base(y + 4.0, NOTE - 4.0, 13.0), 500, 13.0, skin.dye(INK2, true), Side::Left);
    }
    g
}

/// Grafik, tabel, atau angka yang mengisi sebuah elemen, dengan warna templatenya.
pub fn figure(c: &Rc<Chart>, w: f64, h: f64, skin: &Skin) -> Sketch {
    let kind = c.opts.kind.as_str();
    let mut g = Sketch::default();
    let why = if c.res.rows.is_empty() { Some("No data") } else if kind == "table" { None } else { blocked(kind, &c.res) };
    if let Some(t) = why {
        for (i, l) in wrap(t, w, 3, 600, 18.0).iter().enumerate() {
            g.text(l, w / 2.0, h / 2.0 + 6.0 + i as f64 * 24.0, 600, 18.0, INK2, Side::Middle);
        }
    } else if matches!(kind, "table" | "pivot") {
        return draw_sheet(&sheet(c, w, h), w, skin);
    } else {
        let (vw, vh) = (w / ZOOM, h / ZOOM);
        g.ops.push(Op::Grow { x: 0.0, y: 0.0, by: ZOOM });
        if is_kpi(kind) {
            g.ops.extend(crate::kpi::large(c, vw, vh, None).sketch.ops);
        } else {
            for part in crate::plot::draw(c, vw, vh, None, &HashSet::new(), None) {
                g.inside(part.sketch, (0.0, part.y, vw, part.h), (0.0, 0.0));
            }
        }
        g.ops.push(Op::Back);
    }
    skin.over(&mut g);
    g
}

/// Tempat kosong: alas samar, gambar kecil jenis isinya, dan ajakan memilih.
fn hole(g: &mut Sketch, e: &El, ink: Rgb) {
    let c = solid(ink);
    g.rect(0.0, 0.0, e.w, e.h, if e.x > 0.0 { 10.0 } else { 0.0 }, fade(c, 0.09, 0.09));
    let (u, cx, cy) = (e.w.min(e.h) / 10.0, e.w / 2.0, e.h / 2.0 - 16.0);
    let soft = fade(c, 0.32, 0.32);
    let mut bar = |x: f64, y: f64, w: f64, h: f64| g.rect(cx + x * u, cy + y * u, w * u, h * u, 3.0, soft);
    match e.want.as_str() {
        "table" => (0..4).for_each(|r| (0..3).for_each(|c| bar(-2.4 + c as f64 * 1.65, -1.6 + r as f64 * 0.8, 1.5, if r > 0 { 0.3 } else { 0.5 }))),
        "picture" => {
            g.fill(crate::sketch::circle(cx - 1.15 * u, cy - 0.65 * u, 0.45 * u), soft);
            let at = |x: f64, y: f64| (cx - 2.1 * u + x * 4.2 * u, cy - 1.1 * u + y * 2.4 * u);
            g.fill(through(&[at(0.0, 1.0), at(0.28, 0.52), at(0.44, 0.76), at(0.68, 0.2), at(1.0, 1.0)]) + "Z", soft);
        }
        _ => [(-2.1, 0.1, 1.4), (-1.0, -0.7, 2.2), (0.1, -0.2, 1.7), (1.2, -1.5, 3.0)].iter().for_each(|(x, y, h)| bar(*x, *y, 0.8, *h)),
    }
    let t = match e.want.as_str() {
        // Yang tidak terbaca dari berkas PowerPoint menyebutkan apa yang seharusnya di sini.
        _ if !e.hint.is_empty() => e.hint.as_str(),
        "table" => "Choose a table",
        "picture" => "Choose a picture",
        _ => "Choose a chart",
    };
    if e.w > 170.0 && e.h > 110.0 {
        g.text(t, cx, cy + 1.5 * u + 34.0, 600, 18.0, fade(c, 0.8, 0.8), Side::Middle);
    }
}

/// Satu elemen, digambar dari sudut kiri atasnya sendiri.
pub fn element(g: &mut Sketch, l: &Layer, s: &Stage) {
    let (e, t) = (l.el, &s.dress.theme);
    let shape = || outline(0.0, 0.0, e.w, e.h, e.corners());
    let area = (0.0, 0.0, e.w, e.h);
    match e.t {
        T::Text => {
            let said = if e.ph { Told::from(e.hint.as_str()) } else { told(&e.runs, s.live) };
            let (over, lines) = (t.over(l.below), lay(e, &said, t));
            let ink = |c: &str| {
                let ink = solid(over.text(if c.is_empty() { &e.c } else { c }));
                if e.ph { fade(ink, 0.74, 0.74) } else { ink }
            };
            let size = lines.face.size;
            for r in &lines.rows {
                if !r.s.is_empty() {
                    draw_sign(g, r, &lines.face, e.f, ink);
                }
                for b in &r.bits {
                    g.word(&b.s, b.x, r.y, b.face.css(), ink(&b.look.c));
                    if b.look.u {
                        g.rect(b.x, r.y + size * 0.1, b.w, (size * 0.055).max(1.0), 0.0, ink(&b.look.c));
                    }
                }
                let ink = ink("");
                for (a, b, _) in r.marks.iter().filter(|_| s.edit) {
                    let y = r.y + lines.face.size * 0.14 + 1.0;
                    g.ops.push(Op::Stroke { d: format!("M{a:.1} {y:.1}H{b:.1}"), color: ink, width: 2.0, dash: &[0.1, 5.0], round: true });
                }
            }
        }
        T::Box => {
            if e.shadow {
                g.ops.push(Op::Lift);
            }
            wash(g, shape(), t.paint(if e.c.is_empty() { "p" } else { &e.c }), area);
            if e.shadow {
                g.ops.push(Op::Back);
            }
        }
        T::Pic => {
            let Some(id) = e.pic else { return };
            if e.shadow {
                g.ops.push(Op::Lift);
                g.fill(shape(), TILE);
                g.ops.push(Op::Back);
            }
            // Gambarnya memenuhi kotaknya, dan yang lebih dipotong rata dari kedua sisi.
            let k = (e.w / e.pw.max(1.0)).max(e.h / e.tall.max(1.0));
            let (w, h) = if e.pw > 0.0 { (e.pw * k, e.tall * k) } else { (e.w, e.h) };
            g.ops.push(Op::Cut { d: shape() });
            g.ops.push(Op::Image { id, x: (e.w - w) / 2.0, y: (e.h - h) / 2.0, w, h });
            g.ops.push(Op::Back);
        }
        T::Chart => {
            let over = t.over(l.below);
            match (s.chart)(e) {
                Got::Chart(c) => g.ops.extend(figure(&c, e.w, e.h, &Skin::new(&over, &e.c)).ops),
                Got::Wait => g.rect(0.0, 0.0, e.w, e.h, 10.0, fade(solid(over.t.ink), 0.05, 0.05)),
                Got::Fail(why) => {
                    g.rect(0.0, 0.0, e.w, e.h, 10.0, fade(solid(over.t.ink), 0.05, 0.05));
                    for (i, line) in wrap(&why, e.w - 32.0, 3, 500, 16.0).iter().enumerate() {
                        g.text(line, e.w / 2.0, e.h / 2.0 + i as f64 * 22.0, 500, 16.0, solid(over.t.sub), Side::Middle);
                    }
                }
            }
        }
        T::Hole => hole(g, e, t.over(l.below).text(&e.c)),
        T::Art => {
            let (size, parts) = art(&e.art);
            let (kx, ky) = (e.w / size, e.h / size);
            for (x, y, w, h, c, r) in parts {
                let (w, h) = (w * kx, h * ky);
                g.fill(outline(x * kx, y * ky, w, h, r.map(|r| (w * r / 100.0, h * r / 100.0))), solid(t.one(c)));
            }
        }
    }
}

/// Gambar semua lapisan di atas latarnya. Ukurannya 960 kali 540.
pub fn paint(back: &str, all: &[Layer], s: &Stage) -> Sketch {
    let mut g = Sketch::default();
    let page = (0.0, 0.0, W, H);
    wash(&mut g, outline(0.0, 0.0, W, H, [(0.0, 0.0); 4]), s.dress.theme.paint(if back.is_empty() { "bg" } else { back }), page);
    for l in all {
        let e = l.el;
        if s.hide == Some(e.id.as_str()) || !s.edit && e.blank() {
            continue;
        }
        let dim = e.solid();
        if dim <= 0.0 {
            continue;
        }
        g.ops.push(Op::Turn { x: e.x, y: e.y, angle: 0.0 });
        if dim < 1.0 {
            g.ops.push(Op::Dim { by: dim });
        }
        element(&mut g, l, s);
        if dim < 1.0 {
            g.ops.push(Op::Back);
        }
        g.ops.push(Op::Back);
    }
    g
}
pub fn slide(one: &Slide, s: &Stage) -> Sketch {
    paint(&one.back, &layers(s.dress, s.every, one), s)
}
/// Keterangan kapan datanya dibaca, dan letaknya: di pojok kanan bawah, atau di sebelahnya kalau di sana sudah ada isinya, misalnya logo.
pub fn stamp(text: &str, one: &Slide, d: &Dress, every: &[El]) -> (Sketch, [f64; 4]) {
    let all = layers(d, every, one);
    let (w, h, y) = (wide(text, 500, 14.0) + 18.0, 24.0, H - 34.0);
    let whole = |e: &El, x: f64| e.t == T::Box && e.form.is_empty() && e.solid() > 0.6 && e.x <= x && e.x + e.w >= x + w && e.y <= y && e.y + e.h >= y + h;
    let hit = |e: &El, x: f64| !e.blank() && e.solid() > 0.0 && e.x < x + w && x < e.x + e.w && e.y < y + h && y < e.y + e.h;
    let spots = [W - 16.0 - w, 16.0, (W - w) / 2.0];
    // Bidang warna yang memuat seluruh tulisannya jadi alasnya. Yang di atas bidang itu yang menghalangi.
    let under = |x: f64| all.iter().rposition(|l| whole(l.el, x));
    let free = |x: f64, only: Option<T>| !all[under(x).map_or(0, |i| i + 1)..].iter().any(|l| hit(l.el, x) && only.is_none_or(|t| l.el.t == t));
    let x = spots.into_iter().find(|x| free(*x, None)).or_else(|| spots.into_iter().find(|x| free(*x, Some(T::Pic)))).unwrap_or(spots[0]);
    let back = under(x).map(|i| all[i].el.c.as_str()).map(|c| if c.is_empty() { "p" } else { c });
    let o = d.theme.over(back.unwrap_or(if one.back.is_empty() { "bg" } else { &one.back }));
    let mut g = Sketch::default();
    if !free(x, None) {
        g.rect(x, y, w, h, 6.0, solid(o.page));
    }
    g.text(text, x + 9.0, base(y, h, 14.0), 500, 14.0, solid(o.t.ink), Side::Left);
    (g, [x, y, w, h])
}
/// Gambar yang sama dalam ukuran lain.
pub fn sized(g: Sketch, by: f64) -> Sketch {
    let mut out = Sketch::default();
    out.ops.push(Op::Clip { x: 0.0, y: 0.0, w: W * by, h: H * by });
    out.ops.push(Op::Grow { x: 0.0, y: 0.0, by });
    out.ops.extend(g.ops);
    out.ops.extend([Op::Back, Op::Back]);
    out
}
/// Contoh slide sebuah template, tanpa data.
pub fn sample(d: &Dress, s: &Slide, edit: bool) -> Sketch {
    slide(s, &Stage { dress: d, every: &[], chart: &|_| Got::Wait, live: &|_| None, edit, hide: None })
}
/// Apa yang ada di titik ini, dari yang paling atas. Gambar dari template dilewati.
pub fn at<'a>(all: &'a [Layer<'a>], x: f64, y: f64) -> Option<&'a Layer<'a>> {
    // Yang sangat tipis tetap mudah ditunjuk.
    let near = |e: &El| {
        let (px, py) = (((14.0 - e.w) / 2.0).max(0.0), ((14.0 - e.h) / 2.0).max(0.0));
        x >= e.x - px && x <= e.x + e.w + px && y >= e.y - py && y <= e.y + e.h + py
    };
    all.iter().rev().find(|l| l.from != From::Template && near(l.el))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{Card, Res};
    use crate::deck::{Deck, Run};
    use crate::model::chart;
    use serde_json::{Value, json};

    fn dress() -> Dress {
        Dress::tilik("nila")
    }
    fn words(g: &Sketch) -> Vec<String> {
        g.ops.iter().filter_map(|o| match o {
            Op::Text { s, .. } | Op::Word { s, .. } | Op::Tight { s, .. } => Some(s.clone()),
            _ => None,
        }).collect()
    }

    #[test]
    fn text_folds_at_spaces_and_new_lines() {
        // Tiap huruf selebar 11.
        let e = El { s: 20.0, w: 66.0, h: 300.0, runs: vec![Run::word("x")], ..El::default() };
        let rows = |s: &str| lay(&e, &s.into(), &dress().theme).rows.into_iter().map(|r| r.s).collect::<Vec<_>>();
        assert_eq!(rows("one two three"), ["one", "two", "three"]);
        assert_eq!(rows("ab cd ef"), ["ab cd", "ef"]);
        assert_eq!(rows("ab\n\ncd"), ["ab", "", "cd"]);
        assert_eq!(rows("abcdefgh ij"), ["abcdef", "gh ij"]);
        assert_eq!(rows(""), [""]);
        let mid = lay(&El { a: "mid".into(), ..e.clone() }, &Told { nums: vec![(1, 2)], ..Told::from("ab") }, &dress().theme);
        assert_eq!((mid.rows[0].x, &mid.rows[0].marks), (22.0, &vec![(33.0, 44.0, 0)]));
    }

    #[test]
    fn bullets_push_their_text_in_and_styles_stay_on_their_words() {
        let e = El { t: T::Text, w: 200.0, h: 20.0, s: 20.0, li: vec![Par { k: Sign::Dot, lv: 0 }, Par { k: Sign::Num, lv: 1 }], ..El::default() };
        let mut t = Told::from("One two three ");
        t.push("four", Flair { b: Some(true), i: true, ..Flair::default() });
        t.push("\nLast\nPlain", Flair::default());
        let l = lay(&e, &t, &dress().theme);
        assert_eq!((l.step, &l.pads[..]), (29.0, &[29.0, 58.0, 0.0][..]));
        assert_eq!(l.rows.iter().map(|r| r.sign.as_ref().map(|m| (m.s.as_str(), m.x))).collect::<Vec<_>>(), [Some(("\u{2022}", 0.0)), None, Some(("a.", 29.0)), None]);
        assert_eq!(l.rows.iter().map(|r| r.x).collect::<Vec<_>>(), [29.0, 29.0, 58.0, 0.0]);
        let last = l.rows[1].bits.last().unwrap();
        assert_eq!((last.s.as_str(), last.face.css().starts_with("italic 700 ")), ("four", true));
        // Kursor jatuh di huruf yang ditunjuk, juga di baris kedua sebuah poin.
        assert_eq!(l.caret(last.x, 30.0), 14);
        assert_eq!(l.caret(0.0, 60.0), 19);
        assert_eq!(l.caret(900.0, 900.0), t.s.len());
    }

    #[test]
    fn a_long_title_shrinks_to_its_spot() {
        let e = El { s: 40.0, w: 220.0, h: 50.0, hint: "Write a title".into(), ..El::default() };
        let l = lay(&e, &"one two three four".into(), &dress().theme);
        assert!(l.face.size < 30.0 && l.face.size >= 20.0, "{}", l.face.size);
        // Tulisan yang dipasang sendiri tidak mengecil.
        assert_eq!(lay(&El { hint: String::new(), ..e }, &"one two three four".into(), &dress().theme).face.size, 40.0);
    }

    #[test]
    fn empty_spots_only_show_in_the_editor() {
        let (d, mut k) = (dress(), Deck::default());
        let s = k.slide(d.kind("Chart").unwrap());
        assert_eq!(words(&sample(&d, &s, true)), ["Write the main point", "Add a short note", "Choose a chart"]);
        assert!(words(&sample(&d, &s, false)).is_empty());
    }

    fn sales() -> Rc<Chart> {
        let res: Rc<Res> = Rc::new(serde_json::from_value(json!({ "cols": [{ "name": "c", "label": "City", "ty": "text", "role": "dim" }, { "name": "n", "label": "Orders", "ty": "int", "role": "metric" }],
            "rows": [["Solo", 4], ["Bali", 9], ["Medan", 2]] })).unwrap());
        Rc::new(chart(res, &Card { viz: json!({ "type": "bar", "head": false }), ..Card::default() }, "slide"))
    }

    #[test]
    fn charts_wear_the_colors_of_the_template() {
        let d = dress();
        let o = d.theme.over("bg");
        let g = figure(&sales(), 600.0, 300.0, &Skin::new(&o, "s"));
        let fills: Vec<Rgb> = g.ops.iter().filter_map(|o| if let Op::Fill { color, .. } = o { Some(plain(*color)) } else { None }).collect();
        assert!(fills.contains(&d.theme.s) && fills.contains(&d.theme.x) && !fills.contains(&plain(SERIES[0])), "{fills:?}");
        // Di atas warna utamanya sendiri, batangnya tetap terlihat.
        let dark = d.theme.over("p");
        let g = figure(&sales(), 600.0, 300.0, &Skin::new(&dark, "p"));
        assert!(g.ops.iter().all(|o| if let Op::Text { color, .. } = o { contrast(plain(*color), d.theme.p) >= 3.0 || plain(*color) == plain(TILE) } else { true }));
        assert_eq!(rows_of(&o, "x").iter().collect::<HashSet<_>>().len(), COLORS);
    }

    #[test]
    fn a_table_keeps_whole_rows_and_says_what_is_missing() {
        let rows: Vec<Value> = (0..40).map(|i| json!([format!("City {i}"), i])).collect();
        let res: Rc<Res> = Rc::new(serde_json::from_value(json!({ "cols": [{ "name": "c", "label": "City", "ty": "text" }, { "name": "n", "label": "Orders", "ty": "int" }], "rows": rows })).unwrap());
        let c = Rc::new(chart(res, &Card { viz: json!({ "type": "table" }), ..Card::default() }, "tabel"));
        let s = sheet(&c, 600.0, 300.0);
        assert_eq!((s.font, s.rows), (12.0, 10));
        assert_eq!(s.note, "10 of 40 rows");
        assert!(s.head + s.rows as f64 * s.line + NOTE <= 300.5);
        assert!((s.size.iter().sum::<f64>() - 600.0).abs() < 0.01);
        assert_eq!(words(&figure(&c, 600.0, 300.0, &Skin::new(&dress().theme.over("bg"), "")))[0], "City");
    }

    #[test]
    fn a_table_of_a_shortened_result_says_so() {
        let made = |n: usize, viz: Value| {
            let rows: Vec<Value> = (0..n).map(|i| json!([format!("City {i}"), i])).collect();
            let res: Rc<Res> = Rc::new(serde_json::from_value(json!({ "cols": [{ "name": "c", "label": "City", "ty": "text", "role": "dim" }, { "name": "n", "label": "Orders", "ty": "int", "role": "metric" }], "rows": rows, "truncated": true })).unwrap());
            sheet(&Rc::new(chart(res, &Card { viz, ..Card::default() }, "tabel")), 600.0, 300.0)
        };
        assert_eq!(made(2000, json!({ "type": "table" })).note, "10 of the first 2,000 rows");
        let few = made(4, json!({ "type": "table" }));
        assert_eq!(few.note, "Only the first 4 rows");
        assert!(few.head + few.rows as f64 * few.line + NOTE <= 300.5);
    }

    #[test]
    fn a_pivot_table_keeps_its_group_names_and_totals() {
        let dim = |n: &str| json!({ "name": n, "label": n, "ty": "text", "role": "dim" });
        let rows: Vec<Value> = ["Bali", "Solo"].iter().flat_map(|c| ["x", "y"].into_iter().flat_map(move |s| ["2025", "2026"].into_iter().map(move |y| json!([c, s, y, 1, 2])))).collect();
        let sum = |n: &str| json!({ "name": n, "label": n, "ty": "int", "role": "metric" });
        let res: Rc<Res> = Rc::new(serde_json::from_value(json!({ "cols": [dim("City"), dim("Shop"), dim("Year"), sum("Orders"), sum("Items")], "rows": rows })).unwrap());
        let card = Card { viz: json!({ "type": "pivot", "across": 1 }), ask: json!({ "query": { "aggs": [{ "fn": "sum" }, { "fn": "sum" }] } }), ..Card::default() };
        let c = Rc::new(chart(res, &card, "silang"));
        let s = sheet(&c, 800.0, 420.0);
        // Dua tingkat kepala. Dua toko di tiap kota, lalu jumlah kotanya.
        assert_eq!((s.rows, s.grid.sums.clone(), s.grid.data, s.note.as_str()), (6, vec![false, false, true, false, false, true], 4, ""));
        assert!((s.head - s.level - (s.font * 1.3 + 10.0)).abs() < 0.01);
        assert_eq!(s.grid.titles[2..5], [["2025", "Orders"], ["", "Items"], ["2026", "Orders"]].map(|t| t.map(String::from).to_vec()));
        assert!(words(&figure(&c, 800.0, 420.0, &Skin::new(&dress().theme.over("bg"), ""))).contains(&"Bali total".into()));
        // Yang tidak muat dihitung tanpa baris jumlahnya.
        let s = sheet(&c, 800.0, 170.0);
        assert_eq!((s.rows, s.note.as_str()), (3, "2 of 4 rows"));
    }

    #[test]
    fn numbers_keep_away_from_the_edge_of_a_colored_cell() {
        let res: Rc<Res> = Rc::new(serde_json::from_value(json!({ "cols": [{ "name": "c", "label": "City", "ty": "text", "role": "dim" }, { "name": "n", "label": "Orders", "ty": "int", "role": "metric" }], "rows": [["Solo", 4], ["Bali", 9]] })).unwrap());
        let pads = |viz: Value| sheet(&Rc::new(chart(res.clone(), &Card { viz, ..Card::default() }, "isi")), 600.0, 300.0).pads;
        assert_eq!(pads(json!({ "type": "pivot" })), [(0.0, 8.0), (8.0, 8.0)]);
        assert_eq!(pads(json!({ "type": "pivot", "heat": false })), [(0.0, 8.0), (8.0, 0.0)]);
    }
    #[test]
    fn a_wide_table_leaves_out_columns_but_never_cuts_a_number() {
        let grid = |size: &[f64], right: &[bool]| Grid { titles: Vec::new(), size: size.to_vec(), right: right.to_vec(), rows: Vec::new(), foot: Vec::new(), header: crate::table::Band { bg: None, ink: INK2 }, total: crate::table::Band { bg: None, ink: INK }, all: 0, sums: Vec::new(), data: 0, first: None };
        // Semuanya muat: lebarnya dibagi rata menurut isinya.
        assert_eq!(spread(&grid(&[100.0, 50.0], &[false, true]), 13.0, 300.0, &[false; 2]), [200.0, 100.0]);
        // Tulisan panjang menyempit, angkanya tetap utuh.
        assert_eq!(spread(&grid(&[400.0, 84.0, 92.0], &[false, true, true]), 13.0, 300.0, &[false; 3]), [140.0, 80.0, 80.0]);
        // Kolom terakhir yang berwarna tetap punya jarak di tepinya.
        assert_eq!(spread(&grid(&[400.0, 84.0, 92.0], &[false, true, true]), 13.0, 300.0, &[false, false, true]), [132.0, 80.0, 88.0]);
        // Tiga angka tidak muat, jadi yang terakhir tidak ikut.
        let s = spread(&grid(&[120.0, 90.0, 90.0, 90.0], &[false, true, true, true]), 13.0, 300.0, &[false; 4]);
        assert!(s.len() == 3 && s[1] >= 86.0 && (s.iter().sum::<f64>() - 300.0).abs() < 0.01, "{s:?}");
        assert_eq!(spread(&grid(&[500.0, 90.0], &[true, true]), 13.0, 300.0, &[false; 2]), [300.0]);
    }

    #[test]
    fn the_topmost_element_is_picked() {
        let (d, mut k) = (dress(), Deck::default());
        let s = k.slide(d.kind("Four numbers").unwrap());
        let l = layers(&d, &[], &s);
        assert_eq!(at(&l, 100.0, 60.0).unwrap().el.hint, "Name");
        assert_eq!(at(&l, 10.0, 10.0).unwrap().el.t, T::Box);
        assert!(at(&l, 970.0, 10.0).is_none());
    }

    #[test]
    fn the_date_moves_away_from_a_logo() {
        let (d, s) = (dress(), Slide::default());
        let logo = |x: f64, t: T| El { t, pic: Some(1), x, y: 490.0, w: 90.0, h: 40.0, ..El::default() };
        let at = |every: &[El]| stamp("Data read 25 Dec", &s, &d, every);
        let (g, [x, _, w, _]) = at(&[]);
        assert_eq!((x + w, g.ops.len()), (W - 16.0, 1));
        let (g, [x, ..]) = at(&[logo(860.0, T::Pic)]);
        assert_eq!((x, g.ops.len()), (16.0, 1));
        let (_, [x, _, w, _]) = at(&[logo(860.0, T::Pic), logo(10.0, T::Pic)]);
        assert_eq!(x, (W - w) / 2.0);
        // Penuh semua: menutupi bentuk, bukan logonya, dengan alas supaya tetap terbaca.
        let (g, [x, ..]) = at(&[logo(860.0, T::Pic), logo(10.0, T::Box), logo(440.0, T::Box)]);
        assert_eq!((x, g.ops.len()), (16.0, 2));
        // Bidang warna yang memuatnya bukan halangan.
        let (g, [x, _, w, _]) = at(&[El { t: T::Box, c: "p".into(), w: W, h: H, ..El::default() }]);
        assert_eq!((x + w, g.ops.len()), (W - 16.0, 1));
        assert!(matches!(&g.ops[0], Op::Text { color, .. } if plain(*color) == d.theme.over("p").t.ink));
    }

    #[test]
    fn corners_can_be_oval() {
        assert_eq!(outline(0.0, 0.0, 10.0, 4.0, [(5.0, 4.0), (5.0, 4.0), (0.0, 0.0), (0.0, 0.0)]), "M5.00 0.00H5.00A5.00 4.00 0 0 1 10.00 4.00V4.00H0.00V4.00A5.00 4.00 0 0 1 5.00 0.00Z");
        assert!(outline(0.0, 0.0, 0.0, 4.0, [(0.0, 0.0); 4]).is_empty());
    }
}
