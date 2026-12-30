//! Huruf untuk berkas yang diekspor. Huruf bawaan Tilik ikut dibawa, dan tulisan yang tidak dikenalnya, misalnya
//! aksara Jepang, memakai huruf yang ada di komputer ini.
use super::Added;
use crate::fonts::called;
use krilla::text::{Font, GlyphId, KrillaGlyph, Tag};
use resvg::usvg::fontdb::{Database, ID, Style};
use rustybuzz::{Direction, UnicodeBuffer, ttf_parser};
use std::collections::HashMap;
use std::sync::Arc;
use unicode_bidi::{BidiInfo, Level};

macro_rules! font {
    ($f:literal) => {
        include_bytes!(concat!("../../assets/fonts/", $f, ".ttf"))
    };
}
/// Huruf badan slide, yang tebalnya bisa diatur.
const BODY: &[u8] = font!("hanken-grotesk");
/// Huruf yang ikut dibawa di berkas PowerPoint: namanya, tebal atau tidak, dan isinya.
pub const CARRIED: [(&str, bool, &[u8]); 8] = [
    ("Hanken Grotesk Medium", false, font!("hanken-grotesk-medium")),
    ("Hanken Grotesk Medium", true, font!("hanken-grotesk-bold")),
    ("Hanken Grotesk ExtraBold", false, font!("hanken-grotesk-extrabold")),
    ("Familjen Grotesk", true, font!("familjen-grotesk")),
    ("Young Serif", false, font!("young-serif")),
    ("Archivo Black", false, font!("archivo-black")),
    ("Sora", true, font!("sora")),
    ("Newsreader SemiBold", false, font!("newsreader")),
];

/// Paling banyak aksara yang dicari di komputer ini tanpa hasil. Tiap pencariannya membuka semua huruf yang terpasang.
const LOST: usize = 500;

type Bytes = Arc<dyn AsRef<[u8]> + Send + Sync>;
/// Satu huruf dengan ketebalan tertentu.
#[derive(Clone)]
struct Face {
    data: Bytes,
    index: u32,
    weight: Option<f32>,
    font: Font,
}
impl Face {
    fn new(data: Bytes, index: u32, weight: Option<f32>) -> Option<Face> {
        let axes: Vec<(Tag, f32)> = weight.iter().map(|w| (Tag::new(b"wght"), *w)).collect();
        let font = Font::new_variable(data.clone().into(), index, &axes)?;
        Some(Face { data, index, weight, font })
    }
    fn knows(&self, c: char) -> bool {
        ttf_parser::Face::parse((*self.data).as_ref(), self.index).is_ok_and(|f| f.glyph_index(c).is_some())
    }
}
/// Sepotong tulisan yang seluruhnya memakai satu huruf, dan lebarnya.
pub struct Piece {
    pub font: Font,
    pub text: String,
    pub glyphs: Vec<KrillaGlyph>,
    pub wide: f64,
}

#[derive(Default)]
pub struct Faces {
    added: Added,
    own: HashMap<(String, u16), Option<Face>>,
    system: Option<Database>,
    /// Huruf komputer yang sudah pernah terpakai.
    spare: HashMap<(ID, bool), Option<Face>>,
    /// Huruf yang dipilih untuk sebuah aksara, tebal atau tidak.
    found: HashMap<(char, bool), Option<ID>>,
    lost: usize,
}
impl Faces {
    pub fn with(added: Added) -> Faces {
        Faces { added, ..Faces::default() }
    }
    fn own(&mut self, family: &str, weight: u16) -> Option<Face> {
        let added = &self.added;
        self.own.entry((family.into(), weight)).or_insert_with(|| {
            if let Some(f) = added.get(family) {
                return Face::new(Arc::new(f.data.clone()), 0, f.axis.then_some(weight as f32));
            }
            let fixed = CARRIED.iter().filter(|f| f.0 == family).min_by_key(|f| f.1 != (weight >= 600));
            match fixed {
                Some((_, _, data)) => Face::new(Arc::new(*data), 0, None),
                None => Face::new(Arc::new(BODY), 0, Some(weight.clamp(100, 900) as f32)),
            }
        }).clone()
    }
    /// Huruf di komputer ini yang punya aksara itu. Yang tegak dan ketebalannya dekat didahulukan.
    fn spare(&mut self, c: char, bold: bool) -> Option<Face> {
        let db = self.system.get_or_insert_with(|| {
            let mut db = Database::new();
            db.load_system_fonts();
            db
        });
        let id = *self.found.entry((c, bold)).or_insert_with(|| {
            if self.lost >= LOST {
                return None;
            }
            let has = |id: ID| db.with_face_data(id, |data, i| ttf_parser::Face::parse(data, i).is_ok_and(|f| f.glyph_index(c).is_some())).unwrap_or(false);
            let want = if bold { 700 } else { 400 };
            let mut all: Vec<_> = db.faces().filter(|f| f.style == Style::Normal).map(|f| (f.monospaced, f.weight.0.abs_diff(want), f.id)).collect();
            // Yang sudah terpakai dicoba dulu, supaya satu kalimat tidak bercampur huruf.
            let used = |id: ID| !self.spare.contains_key(&(id, bold));
            all.sort_by_key(|(mono, far, id)| (used(*id), *mono, *far));
            let id = all.into_iter().map(|a| a.2).find(|id| has(*id));
            self.lost += id.is_none() as usize;
            id
        });
        let id = id?;
        let db = self.system.as_ref()?;
        self.spare.entry((id, bold)).or_insert_with(|| {
            let (data, index) = db.with_face_data(id, |data, i| (data.to_vec(), i))?;
            Face::new(Arc::new(data), index, None)
        }).clone()
    }
    /// Susun tulisan dari kiri. gap: tambahan jarak antar huruf.
    pub fn set(&mut self, s: &str, family: &str, weight: u16, size: f64, gap: f64) -> Vec<Piece> {
        let Some(own) = self.own(family, weight) else { return Vec::new() };
        // Tulisan Arab dan Ibrani dibaca dari kanan. Yang bercampur dengan huruf Latin dipotong dan diurutkan dulu.
        let info = BidiInfo::new(s, Some(Level::ltr()));
        let mut out = Vec::new();
        for p in &info.paragraphs {
            let (levels, runs) = info.visual_runs(p, p.range.clone());
            for r in runs {
                let back = levels[r.start].is_rtl();
                let mut all = self.pieces(&s[r], &own, weight, size, gap, back);
                if back {
                    all.reverse();
                }
                out.extend(all);
            }
        }
        out
    }
    /// Tulisan yang searah, dipotong menurut huruf yang mengenalnya.
    fn pieces(&mut self, s: &str, own: &Face, weight: u16, size: f64, gap: f64, back: bool) -> Vec<Piece> {
        let mut runs: Vec<(Face, String)> = Vec::new();
        for c in s.chars() {
            let fits = |f: &Face| c.is_whitespace() || c.is_control() || matches!(c, '\u{200d}' | '\u{fe0f}' | '\u{fe0e}') || f.knows(c);
            if let Some((_, text)) = runs.last_mut().filter(|(f, _)| fits(f) && (!own.knows(c) || f.font == own.font)) {
                text.push(c);
                continue;
            }
            let face = if fits(own) { own.clone() } else { self.spare(c, weight >= 600).unwrap_or_else(|| own.clone()) };
            match runs.last_mut().filter(|(f, _)| f.font == face.font) {
                Some((_, text)) => text.push(c),
                None => runs.push((face, c.into())),
            }
        }
        runs.into_iter().map(|(f, text)| shape(&f, text, size, gap, back)).collect()
    }
}

fn shape(f: &Face, text: String, size: f64, gap: f64, back: bool) -> Piece {
    let blank = |text| Piece { font: f.font.clone(), text, glyphs: Vec::new(), wide: 0.0 };
    let Some(mut face) = rustybuzz::Face::from_slice((*f.data).as_ref(), f.index) else { return blank(text) };
    if let Some(w) = f.weight {
        face.set_variation(ttf_parser::Tag::from_bytes(b"wght"), w);
    }
    let em = face.units_per_em() as f32;
    let mut b = UnicodeBuffer::new();
    b.push_str(&text);
    b.guess_segment_properties();
    b.set_direction(if back { Direction::RightToLeft } else { Direction::LeftToRight });
    let out = rustybuzz::shape(&face, &[], b);
    let more = if size > 0.0 { (gap / size) as f32 } else { 0.0 };
    // Awal tiap gugus huruf, untuk tahu huruf mana mewakili tulisan yang mana.
    let mut starts: Vec<usize> = out.glyph_infos().iter().map(|i| i.cluster as usize).chain([text.len()]).collect();
    starts.sort_unstable();
    starts.dedup();
    let mut wide = 0.0;
    let mut last = usize::MAX;
    let glyphs = out.glyph_infos().iter().zip(out.glyph_positions()).map(|(i, at)| {
        let from = i.cluster as usize;
        let to = starts[starts.partition_point(|s| *s <= from).min(starts.len() - 1)];
        let more = if from != last && !back { more } else { 0.0 };
        last = from;
        let step = at.x_advance as f32 / em + more;
        wide += step;
        KrillaGlyph::new(GlyphId::new(i.glyph_id), step, at.x_offset as f32 / em, at.y_offset as f32 / em, 0.0, from..to, None)
    }).collect();
    Piece { font: f.font.clone(), text, glyphs, wide: wide as f64 * size }
}

/// Bungkus huruf seperti yang dibaca PowerPoint: kepala EOT, lalu isi hurufnya apa adanya.
pub fn eot(font: &[u8]) -> Option<Vec<u8>> {
    let face = ttf_parser::Face::parse(font, 0).ok()?;
    let table = |t: &[u8; 4]| face.raw_face().table(ttf_parser::Tag::from_bytes(t));
    let (os2, head) = (table(b"OS/2")?, table(b"head")?);
    let word = |b: &[u8], at: usize| b.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    let long = |b: &[u8], at: usize| b.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    let name = |id: u16| -> Vec<u8> { called(&face, id).unwrap_or_default().encode_utf16().flat_map(u16::to_le_bytes).collect() };
    let mut out: Vec<u8> = Vec::new();
    let put = |out: &mut Vec<u8>, n: u32| out.extend(n.to_le_bytes());
    put(&mut out, 0);
    put(&mut out, font.len() as u32);
    put(&mut out, 0x0002_0001);
    put(&mut out, 0);
    out.extend(os2.get(32..42)?);
    // DEFAULT_CHARSET, lalu huruf miring atau tidak.
    out.extend([1, (word(os2, 62)? & 1) as u8]);
    put(&mut out, word(os2, 4)? as u32);
    out.extend(word(os2, 8)?.to_le_bytes());
    out.extend(0x504cu16.to_le_bytes());
    for at in [42, 46, 50, 54, 78, 82] {
        put(&mut out, long(os2, at).unwrap_or(0));
    }
    put(&mut out, long(head, 8)?);
    out.extend([0; 16]);
    out.extend([0; 2]);
    for id in [1, 2, 5, 4] {
        let n = name(id);
        out.extend((n.len() as u16).to_le_bytes());
        out.extend(n);
        out.extend([0; 2]);
    }
    // Tidak dibatasi ke alamat mana pun.
    out.extend([0; 2]);
    out.extend(font);
    let all = out.len() as u32;
    out[..4].copy_from_slice(&all.to_le_bytes());
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_get_wider_with_weight_and_space() {
        let mut f = Faces::default();
        let mut wide = |s: &str, w: u16, gap: f64| f.set(s, "Hanken Grotesk", w, 100.0, gap).iter().map(|p| p.wide).sum::<f64>();
        let (thin, bold) = (wide("Revenue", 400, 0.0), wide("Revenue", 800, 0.0));
        assert!(thin > 300.0 && bold > thin, "{thin} {bold}");
        assert!((wide("Revenue", 800, -2.0) - (bold - 14.0)).abs() < 0.1);
    }

    #[test]
    fn every_letter_keeps_its_place_in_the_text() {
        let mut f = Faces::default();
        for (family, weight) in [("Hanken Grotesk", 500), ("Young Serif", 400), ("Sora", 700)] {
            let p = f.set("Café 12.4%", family, weight, 20.0, 0.0);
            assert_eq!((p.len(), p[0].text.as_str()), (1, "Café 12.4%"));
            assert_eq!(p[0].glyphs.len(), 10);
        }
    }

    #[test]
    fn a_family_with_two_weights_uses_the_right_one() {
        let mut f = Faces::default();
        let mut wide = |w: u16| f.set("Revenue", "Hanken Grotesk Medium", w, 100.0, 0.0).iter().map(|p| p.wide).sum::<f64>();
        assert!(wide(700) > wide(500) + 3.0);
    }

    #[test]
    fn words_read_from_the_right_keep_their_order() {
        let mut f = Faces::default();
        // Hurufnya boleh tidak ada di komputer ini. Yang dilihat urutannya dari kiri.
        let mut order = |s: &str| f.set(s, "Hanken Grotesk", 500, 20.0, 0.0).iter().flat_map(|p| p.glyphs.iter().map(|g| p.text[g.text_range.clone()].to_string()).collect::<Vec<_>>()).collect::<String>();
        assert_eq!(order("Q1 12%"), "Q1 12%");
        assert_eq!(order("a \u{5d0}\u{5d1}\u{5d2} b"), "a \u{5d2}\u{5d1}\u{5d0} b");
        assert_eq!(order("\u{5d0}\u{5d1} 12"), "12 \u{5d1}\u{5d0}");
    }

    #[test]
    fn carried_fonts_are_wrapped_with_their_names() {
        for (name, _, data) in CARRIED {
            let e = eot(data).unwrap();
            assert_eq!(u32::from_le_bytes(e[..4].try_into().unwrap()) as usize, e.len());
            assert_eq!(&e[34..36], [0x4c, 0x50]);
            let wide: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            assert!(e.windows(wide.len()).any(|w| w == wide), "{name}");
            assert!(e.ends_with(data));
        }
    }
}
