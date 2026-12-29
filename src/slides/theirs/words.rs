//! Tulisan di slide PowerPoint: gayanya yang diwarisi dari jenis slide dan induknya, lalu letaknya di dalam kotaknya.
use super::super::faces::CARRIED;
use super::*;
use crate::fonts::Typeface;
use resvg::usvg::fontdb::Database;
use rustybuzz::ttf_parser::{Face, Tag};

/// Tinggi baris tulisan dan judul di slide Tilik, sebagai kelipatan ukuran hurufnya.
const LINE: f64 = 1.35;
const HEAD: f64 = 1.06;

/// Mengukur tulisan dengan huruf yang akan dipakai Tilik.
pub struct Ruler {
    head: Vec<u8>,
    /// Ketebalan huruf judulnya, kalau bisa diatur.
    axis: Option<f32>,
    wide: HashMap<(char, u8), f64>,
    all: Option<Arc<Database>>,
}
#[derive(Clone, Copy, PartialEq)]
enum Cut {
    Plain,
    Bold,
    Head,
}
fn carried(family: &str, bold: bool) -> &'static [u8] {
    CARRIED.iter().filter(|f| f.0.starts_with(family)).min_by_key(|f| f.1 != bold).map_or(CARRIED[0].2, |f| f.2)
}
impl Ruler {
    /// ours: huruf judulnya, kalau bawaan Tilik.
    pub fn new(ours: Option<&str>) -> Ruler {
        let head = ours.filter(|f| *f != "Hanken Grotesk").unwrap_or("Hanken Grotesk ExtraBold");
        Ruler { head: carried(head, true).to_vec(), axis: None, wide: HashMap::new(), all: None }
    }
    pub fn head(&mut self, f: Typeface) {
        (self.axis, self.head) = (f.axis.then_some(f.weight as f32), f.data);
        self.wide.clear();
    }
    /// Huruf untuk tulisan yang menjadi gambar.
    pub fn fonts(&mut self) -> Arc<Database> {
        self.all.get_or_insert_with(|| {
            let mut all = crate::fonts::system();
            let db = Arc::make_mut(&mut all);
            for (_, _, data) in &CARRIED[..2] {
                db.load_font_data(data.to_vec());
            }
            all
        }).clone()
    }
    /// Lebar satu huruf berukuran 1.
    fn wide(&mut self, c: char, cut: Cut) -> f64 {
        let (head, axis) = (&self.head, self.axis);
        *self.wide.entry((c, cut as u8)).or_insert_with(|| {
            let data = match cut {
                Cut::Plain => CARRIED[0].2,
                Cut::Bold => CARRIED[1].2,
                Cut::Head => head.as_slice(),
            };
            let known = Face::parse(data, 0).ok().and_then(|mut f| {
                if let (Cut::Head, Some(w)) = (cut, axis) {
                    f.set_variation(Tag::from_bytes(b"wght"), w);
                }
                Some(f.glyph_hor_advance(f.glyph_index(c)?)? as f64 / f.units_per_em() as f64)
            });
            // Aksara Cina, Jepang, dan Korea selebar tingginya.
            known.unwrap_or(if c as u32 >= 0x2e80 { 1.0 } else { 0.6 })
        })
    }
    fn long(&mut self, s: &str, cut: Cut) -> f64 {
        s.chars().map(|c| self.wide(c, cut)).sum()
    }
    /// Lebar tulisan biasa.
    pub fn span(&mut self, s: &str, size: f64) -> f64 {
        self.long(s, Cut::Plain) * size
    }
    /// Pecah satu paragraf menjadi baris-baris selebar w, kalau hurufnya berukuran 1.
    fn fold(&mut self, p: &Para, w: f64, head: bool) -> Vec<Vec<Bit>> {
        let mut rows = vec![Vec::new()];
        let mut left = w;
        let put = |row: &mut Vec<Bit>, b: &Bit, s: &str| match row.last_mut().filter(|l: &&mut Bit| l.like(b)) {
            Some(l) => l.s += s,
            None => row.push(Bit { s: s.into(), ..b.clone() }),
        };
        for b in &p.bits {
            let cut = if head { Cut::Head } else if b.b { Cut::Bold } else { Cut::Plain };
            for word in b.s.split_inclusive(' ') {
                // Spasi di ujung baris tidak dihitung.
                let need = self.long(word.trim_end_matches(' '), cut);
                if need > left + 0.02 && left < w {
                    rows.push(Vec::new());
                    left = w;
                }
                if need <= w + 0.02 {
                    put(rows.last_mut().expect("selalu ada satu baris"), b, word);
                    left -= self.long(word, cut);
                    continue;
                }
                // Satu kata yang lebih lebar dari kotaknya dipotong di tengah.
                for c in word.chars() {
                    let one = self.wide(c, cut);
                    if one > left && left < w {
                        rows.push(Vec::new());
                        left = w;
                    }
                    put(rows.last_mut().expect("selalu ada satu baris"), b, c.encode_utf8(&mut [0; 4]));
                    left -= one;
                }
            }
        }
        rows
    }
    /// Tinggi sekumpulan paragraf di kotak selebar w.
    fn tall(&mut self, b: &Block, w: f64, k: f64, head: bool) -> f64 {
        let size = b.size * k;
        b.pars.iter().map(|p| self.fold(p, (w - p.pad(size)).max(size) / size, head).len() as f64).sum::<f64>() * size * if head { HEAD } else { LINE }
    }
}

/// Sepotong tulisan yang gayanya sama.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bit {
    pub s: String,
    pub b: bool,
    pub i: bool,
    pub u: bool,
    pub c: Option<Dye>,
}
impl Bit {
    fn like(&self, o: &Bit) -> bool {
        (self.b, self.i, self.u, &self.c) == (o.b, o.i, o.u, &o.c)
    }
}
/// Tanda di depan paragraf.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Sign {
    #[default]
    None,
    Dot,
    /// Bernomor, dimulai dari angka ini.
    Num(usize),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Para {
    pub bits: Vec<Bit>,
    pub size: f64,
    /// "" kiri, "mid" tengah, "end" kanan.
    pub side: &'static str,
    pub sign: Sign,
    pub lv: u8,
}
impl Para {
    pub fn plain(&self) -> String {
        self.bits.iter().map(|b| b.s.as_str()).collect()
    }
    fn blank(&self) -> bool {
        self.bits.iter().all(|b| b.s.trim().is_empty())
    }
    /// Jarak dari tepi kirinya, seperti yang dihitung Tilik.
    fn pad(&self, size: f64) -> f64 {
        if self.sign == Sign::None { 0.0 } else { size * 1.3 * (self.lv as f64 + 1.0) }
    }
}
/// Paragraf berurutan yang bisa menjadi satu elemen, karena ukuran dan ratanya sama.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Block {
    pub pars: Vec<Para>,
    pub size: f64,
    pub side: &'static str,
}

/// Gaya yang dipakai kalau tulisannya tidak menyebutkannya.
#[derive(Clone, Default)]
pub struct Base<'a> {
    /// Gaya per tingkat, dari yang paling dekat: kotaknya sendiri, jenis slidenya, lalu induknya.
    pub lists: Vec<N<'a>>,
    pub c: Option<Dye>,
    pub b: Option<bool>,
    pub size: f64,
}
impl Reader<'_> {
    /// Semua paragraf di sebuah kotak tulisan.
    pub fn pars(&self, p: &Palette, tb: N, base: &Base) -> Vec<Para> {
        // Tulisan yang pernah dikecilkan PowerPoint supaya muat.
        let fit = at(tb, "bodyPr/normAutofit").and_then(|f| num(f, "fontScale")).unwrap_or(100_000.0) / 100_000.0;
        let mut out = Vec::new();
        for para in tb.children().filter(|c| c.tag_name().name() == "p") {
            let own = kid(para, "pPr");
            let lv = own.and_then(|o| num(o, "lvl")).unwrap_or(0.0).clamp(0.0, 8.0) as u8;
            let name = format!("lvl{}pPr", lv + 1);
            let levels: Vec<N> = own.into_iter().chain(base.lists.iter().filter_map(|l| kid(*l, &name))).collect();
            let marks: Vec<N> = levels.iter().filter_map(|l| kid(*l, "defRPr")).collect();
            let side = match levels.iter().find_map(|l| attr(*l, "algn")) {
                Some("ctr") => "mid",
                Some("r") => "end",
                _ => "",
            };
            let sign = levels.iter().flat_map(|l| l.children()).find_map(|c| match c.tag_name().name() {
                "buNone" => Some(Sign::None),
                "buChar" | "buBlip" => Some(Sign::Dot),
                "buAutoNum" => Some(Sign::Num(num(c, "startAt").unwrap_or(1.0).clamp(1.0, 30_000.0) as usize)),
                _ => None,
            }).unwrap_or_default();
            let mut now = Para { side, sign, lv: lv.min(4), ..Para::default() };
            let size = |run: Option<N>| run.into_iter().chain(marks.iter().copied()).find_map(|m| num(m, "sz")).map_or(base.size, |v| v / 100.0) * fit * self.pt;
            // Ukuran yang dipakai huruf terbanyak menjadi ukuran paragrafnya, karena di Tilik satu elemen punya satu ukuran.
            let mut sizes: Vec<(f64, usize)> = Vec::new();
            let mut done = |now: &mut Para, sizes: &mut Vec<(f64, usize)>, or: f64| {
                now.size = sizes.iter().rev().max_by_key(|s| s.1).map_or(or, |s| s.0).clamp(1.0, 800.0);
                sizes.clear();
                if now.blank() && now.sign == Sign::Dot {
                    now.sign = Sign::None;
                }
                let next = Para { bits: Vec::new(), sign: Sign::None, ..now.clone() };
                out.push(std::mem::replace(now, next));
            };
            for c in para.children().filter(|c| c.is_element()) {
                let run = kid(c, "rPr");
                match c.tag_name().name() {
                    "r" | "fld" => {}
                    "br" => {
                        done(&mut now, &mut sizes, size(run));
                        continue;
                    }
                    _ => continue,
                }
                let text = kid(c, "t").and_then(|t| t.text()).unwrap_or_default().replace('\t', "    ").replace(['\n', '\r', '\u{b}'], " ");
                if text.is_empty() {
                    continue;
                }
                let has = |k: &str| run.into_iter().chain(marks.iter().copied()).find_map(|m| attr(m, k));
                let link = run.is_some_and(|r| kid(r, "hlinkClick").is_some_and(|l| link(l).is_some_and(|id| !id.is_empty())));
                let dye = |m: N| match fill(p, m, None)? {
                    Fill::Flat(d) => Some(d),
                    Fill::Blend(all, _) | Fill::Glow(all, _) => all.into_iter().next().map(|x| x.1),
                    _ => None,
                };
                let near = || base.lists.first().and_then(|l| dye(kid(kid(*l, &name)?, "defRPr")?));
                let color = if link { p.slots.get(p.slot("hlink")).map(|c| Dye { c: *c, name: None, a: 1.0 }) } else { run.and_then(dye) };
                let bit = Bit {
                    s: if matches!(has("cap"), Some("all")) { text.to_uppercase() } else { text },
                    b: has("b").map_or(base.b.unwrap_or(false), |b| matches!(b, "1" | "true")),
                    i: matches!(has("i"), Some("1" | "true")),
                    u: link || has("u").is_some_and(|u| u != "none"),
                    c: color.or_else(near).or_else(|| base.c.clone()).or_else(|| marks.iter().find_map(|m| dye(*m))),
                };
                let (s, n) = (size(run), bit.s.trim().chars().count());
                match sizes.iter_mut().find(|x| x.0 == s) {
                    Some(x) => x.1 += n,
                    None => sizes.push((s, n)),
                }
                match now.bits.last_mut().filter(|l| l.like(&bit)) {
                    Some(l) => l.s += &bit.s,
                    None => now.bits.push(bit),
                }
            }
            done(&mut now, &mut sizes, size(kid(para, "endParaRPr")));
        }
        // Paragraf kosong di ujungnya tidak terlihat.
        while out.last().is_some_and(Para::blank) {
            out.pop();
        }
        out
    }

    /// Tulisan yang ukuran atau ratanya berbeda menjadi elemen sendiri-sendiri. Daftar tetap satu, walau tingkat di dalamnya lebih kecil.
    pub fn blocks(pars: Vec<Para>, one: bool) -> Vec<Block> {
        let mut out: Vec<Block> = Vec::new();
        for p in pars {
            let same = |b: &Block| {
                let last = b.pars.iter().rev().find(|x| !x.blank()).unwrap_or(&b.pars[0]);
                let listed = |x: &Para| x.sign != Sign::None || x.lv > 0;
                one || p.blank() || last.blank() || p.side == last.side && ((p.size / last.size).ln().abs() < 0.2 || listed(&p) && listed(last))
            };
            match out.last_mut().filter(|b| same(b)) {
                Some(b) => b.pars.push(p),
                None => out.push(Block { pars: vec![p], ..Block::default() }),
            }
        }
        if out.len() > 8 {
            out = vec![Block { pars: out.into_iter().flat_map(|b| b.pars).collect(), ..Block::default() }];
        }
        for b in &mut out {
            let long = |b: &Block, f: &dyn Fn(&Para) -> bool| b.pars.iter().filter(|p| f(p)).map(|p| p.plain().trim().chars().count()).sum::<usize>();
            let all: Vec<f64> = b.pars.iter().filter(|p| !p.blank()).map(|p| p.size).collect();
            b.size = all.iter().copied().max_by_key(|s| long(b, &|p| p.size == *s)).unwrap_or(b.pars[0].size);
            b.side = ["", "mid", "end"].into_iter().max_by_key(|s| long(b, &|p| p.side == *s)).unwrap_or_default();
        }
        out
    }

    /// Letak tiap kumpulan paragraf di dalam kotaknya, dan berapa kali ukuran hurufnya dikecilkan supaya muat.
    /// lean: bersandar ke atas, tengah ("ctr"), atau bawah ("b").
    pub fn seat(&mut self, all: &[Block], [x, y, w, h]: Rect, lean: &str, head: bool) -> (Vec<Rect>, f64) {
        let sum = |r: &mut Ruler, w: f64, k: f64| all.iter().map(|b| r.tall(b, w, k, head)).sum::<f64>();
        // Huruf di berkasnya sering lebih ramping dari huruf Tilik. Yang memang sudah tumpah di PowerPoint tidak dikecilkan.
        let theirs = sum(&mut self.ruler, w * 1.1, 1.0) * 0.89;
        let room = if theirs > h * 1.1 { sum(&mut self.ruler, w, 1.0) } else { h };
        let (mut k, mut tall) = (1.0, sum(&mut self.ruler, w, 1.0));
        while tall > room + 1.0 && k > 0.5 {
            k *= 0.96;
            tall = sum(&mut self.ruler, w, k);
        }
        let mut top = y + match lean {
            "ctr" => (h - tall) / 2.0,
            "b" => h - tall,
            _ => 0.0,
        };
        let alone = all.len() == 1 && !matches!(lean, "ctr" | "b");
        let rects = all.iter().map(|b| {
            let mine = self.ruler.tall(b, w, k, head);
            top += mine;
            [x, top - mine, w, if alone { room.max(mine) } else { mine } + 1.0]
        }).collect();
        (rects, k)
    }
    /// Kotak yang lebarnya mengikuti tulisannya, untuk tulisan yang tidak turun baris.
    pub fn loose(&mut self, all: &[Block], [x, y, w, h]: Rect, head: bool) -> Rect {
        let need = all.iter().flat_map(|b| b.pars.iter().map(|p| (p, b.size))).map(|(p, size)| {
            p.bits.iter().map(|b| self.ruler.long(&b.s, if head { Cut::Head } else if b.b { Cut::Bold } else { Cut::Plain })).sum::<f64>() * size + p.pad(size) + 2.0
        }).fold(w, f64::max);
        let x = match all.first().map_or("", |b| b.side) {
            "mid" => x - (need - w) / 2.0,
            "end" => x - (need - w),
            _ => x,
        };
        [x, y, need, h]
    }

    /// Tulisan sebagai SVG, untuk isi yang menjadi gambar. or: warna tulisan yang tidak menyebutkannya.
    pub fn typeset(&mut self, all: &[Block], area: Rect, lean: &str, or: Rgb) -> String {
        let (spots, k) = self.seat(all, area, lean, false);
        let mut out = String::new();
        for (b, [x, y, w, _]) in all.iter().zip(spots) {
            let size = b.size * k;
            let mut row = 0.0;
            let mut n = 0;
            for p in &b.pars {
                let pad = p.pad(size);
                n = match p.sign {
                    Sign::Num(from) => if n == 0 { from } else { n + 1 },
                    _ => 0,
                };
                let mark = match p.sign {
                    Sign::None => String::new(),
                    Sign::Dot => "\u{2022}".into(),
                    Sign::Num(_) => format!("{n}."),
                };
                for (i, line) in self.ruler.fold(p, (w - pad).max(size) / size, false).into_iter().enumerate() {
                    let base = y + row * size * LINE + size * (LINE / 2.0 + 0.35);
                    row += 1.0;
                    let (at, end) = match b.side {
                        "mid" => (x + pad + (w - pad) / 2.0, "middle"),
                        "end" => (x + w, "end"),
                        _ => (x + pad, "start"),
                    };
                    let paint = |b: &Bit| {
                        let (c, a) = b.c.as_ref().map_or((or, 1.0), |d| (d.c, d.a));
                        format!(r#"fill="{}" fill-opacity="{a:.2}" font-weight="{}"{}{}"#, hex(c), if b.b { 700 } else { 500 }, if b.i { r#" font-style="italic""# } else { "" }, if b.u { r#" text-decoration="underline""# } else { "" })
                    };
                    if let (0, false, Some(first)) = (i, mark.is_empty(), line.first()) {
                        out += &written(&mark, at - size * 1.15, base, size, "start", &paint(first));
                    }
                    let spans: String = line.iter().map(|b| format!("<tspan {}>{}</tspan>", paint(b), safe(&b.s))).collect();
                    if !spans.is_empty() {
                        out += &raw(&spans, at, base, size, end, "");
                    }
                }
            }
        }
        out
    }
}
/// Satu baris tulisan SVG dengan huruf Tilik.
pub fn written(s: &str, x: f64, y: f64, size: f64, end: &str, more: &str) -> String {
    raw(&safe(s), x, y, size, end, more)
}
fn raw(inside: &str, x: f64, y: f64, size: f64, end: &str, more: &str) -> String {
    format!(r#"<text x="{x:.2}" y="{y:.2}" font-size="{size:.2}" font-family="Hanken Grotesk Medium" text-anchor="{end}" xml:space="preserve" {more}>{inside}</text>"#)
}
pub fn safe(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect::<String>().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
