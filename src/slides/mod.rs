//! Presentasi jadi berkas PowerPoint atau PDF. Antarmuka mengirim slide yang isinya sudah pasti: angkanya sudah
//! ditulis, warnanya sudah dihitung, dan letaknya sudah tetap. Di sini tinggal ditulis ke bentuk berkasnya.
mod draw;
mod faces;
mod graph;
mod heft;
mod pdf;
mod pptx;
pub mod theirs;

pub use heft::{HEFT, PARTS};

use crate::fonts::{Typeface, id_of};
use crate::types::Res;
use crate::store::Store;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;

/// Ukuran slide. Satu satuan sama dengan satu poin.
const W: f64 = 960.0;
const H: f64 = 540.0;

/// Warna dan kepekatannya.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Ink(pub [u8; 4]);
impl Ink {
    fn hex(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.0[0], self.0[1], self.0[2])
    }
    fn alpha(self) -> f64 {
        self.0[3] as f64 / 255.0
    }
    fn dim(self, by: f64) -> Ink {
        let [r, g, b, a] = self.0;
        Ink([r, g, b, (a as f64 * by).round().clamp(0.0, 255.0) as u8])
    }
}
impl<'de> Deserialize<'de> for Ink {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Ink, D::Error> {
        let s = String::deserialize(d)?;
        let hex = s.strip_prefix('#').filter(|h| h.len() == 6 || h.len() == 8);
        let n = hex.and_then(|h| u32::from_str_radix(h, 16).ok()).ok_or_else(|| serde::de::Error::custom("bukan warna"))?;
        Ok(Ink(if s.len() == 7 { (n << 8 | 0xff).to_be_bytes() } else { n.to_be_bytes() }))
    }
}

/// Satu coretan, dengan urutan dan arti yang sama dengan di antarmukanya.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "k", rename_all = "lowercase")]
pub enum Op {
    Fill { d: String, c: Ink },
    Stroke { d: String, c: Ink, w: f64, dash: Vec<f64>, round: bool },
    Text(Word),
    Turn { x: f64, y: f64, a: f64 },
    Grow { x: f64, y: f64, by: f64 },
    Clip { x: f64, y: f64, w: f64, h: f64 },
    Cut { d: String },
    Blend { d: String, a: Ink, b: Ink, area: [f64; 4] },
    Image { id: i64, x: f64, y: f64, w: f64, h: f64 },
    Dim { by: f64 },
    Lift,
    Back,
}
/// Sebaris tulisan. x: tepi kirinya. y: garis tempat hurufnya berdiri.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Word {
    pub s: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    /// Rata: 0 kiri, 1 tengah, 2 kanan.
    pub a: u8,
    pub b: u16,
    /// Miring.
    pub i: bool,
    pub z: f64,
    pub c: Ink,
    pub font: String,
    /// Tambahan jarak antar huruf.
    pub gap: f64,
    pub halo: Option<Ink>,
}

/// Warna sebuah bidang: satu warna, atau dua yang menyatu miring.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Paint {
    pub a: Ink,
    pub b: Option<Ink>,
}

/// Letak dan sifat yang dimiliki semua isi slide.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct At {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Seberapa pekat. Kosong: penuh.
    pub dim: Option<f64>,
    pub name: String,
    pub alt: String,
}
/// Bentuk tepinya: "" untuk kotak dengan lengkung r, atau nama bentuk lain.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Edge {
    pub form: String,
    pub r: f64,
    pub shadow: bool,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Text {
    pub s: String,
    pub size: f64,
    pub bold: bool,
    /// Memakai huruf judul.
    pub head: bool,
    pub c: Ink,
    pub a: u8,
    /// Tinggi baris, sebagai kelipatan ukuran hurufnya.
    pub line: f64,
    /// Ikut mengecil kalau tidak muat.
    pub fit: bool,
    /// Tempatnya di jenis slidenya: 0 untuk judul, selain itu nomornya.
    pub spot: Option<u32>,
    /// Isinya per paragraf, kalau ada poin atau kata yang bergaya sendiri. Kosong: semuanya sama, seperti di `s`.
    pub pars: Vec<Par>,
    /// Lebar satu tingkat poin.
    pub step: f64,
}
/// Satu paragraf. li: "" biasa, "dot" poin, "num" bernomor.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Par {
    pub li: String,
    pub lv: u8,
    pub runs: Vec<Bit>,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Bit {
    pub s: String,
    pub b: bool,
    pub i: bool,
    pub u: bool,
    pub c: Ink,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Cell {
    pub s: String,
    pub bold: bool,
    pub c: Ink,
    pub bg: Option<Ink>,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Table {
    pub cols: Vec<f64>,
    /// Jarak tulisan dari sisi kiri dan kanan tiap kolom.
    pub pads: Vec<(f64, f64)>,
    pub right: Vec<bool>,
    /// Kepalanya, dari atas ke bawah. Yang terakhir judul kolomnya, di atasnya nama kelompok.
    pub head: Vec<Vec<Cell>>,
    pub rows: Vec<Vec<Cell>>,
    /// Baris terakhir adalah jumlahnya.
    pub total: bool,
    pub size: f64,
    /// Tinggi seluruh kepalanya, dan tinggi tiap baris nama kelompok di dalamnya.
    pub top: f64,
    pub level: f64,
    pub line: f64,
    pub ink: Ink,
    pub edge: Ink,
    pub thin: Ink,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Series {
    pub name: String,
    pub c: Ink,
    /// "bar", "line", "area", "pie", atau "dots".
    pub form: String,
    pub v: Vec<Option<f64>>,
    /// Letak mendatar tiap titik, untuk sebaran.
    pub at: Vec<f64>,
    /// Format angkanya di Excel.
    pub code: String,
    pub w: f64,
    pub dash: bool,
    /// Tidak disebut di keterangan warnanya.
    pub hush: bool,
    /// Memakai angka deret lain.
    pub of: Option<usize>,
    pub spots: Vec<Spot>,
    /// Letak angkanya, kalau bukan yang biasa untuk bentuk itu.
    pub pos: String,
}
/// Yang berbeda di satu titik: warnanya, atau angka yang ditulis di dekatnya.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Spot {
    pub i: usize,
    pub c: Option<Ink>,
    pub dash: bool,
    pub code: Option<String>,
    pub say: Option<String>,
    pub ink: Option<Ink>,
    /// Lanjutan tulisannya, dengan warnanya sendiri.
    pub more: String,
    pub tone: Option<Ink>,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Axis {
    pub lo: Option<f64>,
    pub hi: Option<f64>,
    pub step: Option<f64>,
    pub code: String,
    pub title: String,
    pub hide: bool,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Graph {
    /// "up" untuk batang tegak, garis, dan area. "side" untuk batang mendatar. "pie" dan "dots".
    pub form: String,
    pub cats: Vec<String>,
    pub label: String,
    pub series: Vec<Series>,
    /// "", "stack", atau "full".
    pub stack: String,
    pub y: Axis,
    pub x: Axis,
    pub lines: bool,
    pub legend: bool,
    /// Tiap berapa kategori namanya ditulis.
    pub skip: usize,
    /// Nama kategorinya boleh miring kalau sempit.
    pub slant: bool,
    pub gap: f64,
    /// Titik yang kosong disambung garisnya.
    pub span: bool,
    /// Letak lingkarannya dan keterangan warnanya, sebagai bagian dari kotaknya: kiri, atas, lebar, tinggi.
    pub area: Option<[f64; 4]>,
    pub key: Option<[f64; 4]>,
    pub size: f64,
    pub ink: Ink,
    pub sub: Ink,
    pub line: Ink,
    pub page: Ink,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Item {
    Text { #[serde(flatten)] at: At, #[serde(flatten)] text: Text },
    Shape { #[serde(flatten)] at: At, #[serde(flatten)] edge: Edge, paint: Paint },
    Pic { #[serde(flatten)] at: At, #[serde(flatten)] edge: Edge, id: i64 },
    Table { #[serde(flatten)] at: At, table: Table },
    Chart { #[serde(flatten)] at: At, graph: Box<Graph> },
    Draw { #[serde(flatten)] at: At, ops: Vec<Op> },
    /// Tempat kosong di jenis slide: "chart", "table", atau "picture".
    Hole { #[serde(flatten)] at: At, want: String, spot: u32 },
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Page {
    pub name: String,
    pub back: Paint,
    pub items: Vec<Item>,
    /// Jenis slidenya.
    pub kind: usize,
    /// Gambar dari induknya tidak ikut tampil.
    pub bare: bool,
    pub notes: String,
}
/// Warna dan huruf templatenya.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Look {
    pub name: String,
    pub bg: Ink,
    pub ink: Ink,
    pub soft: Ink,
    pub sub: Ink,
    pub link: Ink,
    pub accents: Vec<Ink>,
    pub head: String,
    pub body: String,
    /// Huruf judulnya memang tebal.
    pub bold: bool,
}

/// Permintaan ekspor.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Ask {
    pub name: String,
    /// "pptx" atau "pdf".
    pub form: String,
    // PowerPoint.
    pub look: Look,
    pub master: Page,
    pub kinds: Vec<Page>,
    pub slides: Vec<Page>,
    // PDF.
    pub sheets: Vec<Sheet>,
    /// Catatannya ditulis di bawah tiap slide.
    pub notes: bool,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Sheet {
    pub ops: Vec<Op>,
    pub title: String,
    /// Catatan yang sudah dipecah jadi baris-baris.
    pub notes: Vec<String>,
}

/// Gambar yang dipakai, supaya gambar yang sama hanya dibaca sekali.
#[derive(Default)]
pub struct Photos(HashMap<i64, Arc<Photo>>);
pub struct Photo {
    pub jpeg: bool,
    pub w: f64,
    pub h: f64,
    pub data: Vec<u8>,
}
impl Photos {
    fn read(s: &Store, ids: impl Iterator<Item = i64>) -> Photos {
        let mut all = HashMap::new();
        for id in ids {
            // Gambar yang sudah hilang dilewati, seperti di layar.
            if let std::collections::hash_map::Entry::Vacant(e) = all.entry(id)
                && let Ok(p) = s.load_picture(id)
            {
                e.insert(Arc::new(Photo { jpeg: p.mime == "image/jpeg", w: p.w as f64, h: p.h as f64, data: p.data }));
            }
        }
        Photos(all)
    }
    fn get(&self, id: i64) -> Option<&Arc<Photo>> {
        self.0.get(&id)
    }
    #[cfg(test)]
    fn one(id: i64, p: Photo) -> Photos {
        Photos([(id, Arc::new(p))].into())
    }
}

/// Huruf dari berkas pengguna yang dipakai, menurut namanya di layar.
#[derive(Default)]
pub struct Added(HashMap<String, Arc<Typeface>>);
impl Added {
    fn read<'a>(s: &Store, names: impl Iterator<Item = &'a str>) -> Added {
        let mut all = HashMap::new();
        for name in names {
            if let Some(id) = id_of(name)
                && !all.contains_key(name)
                && let Ok(f) = s.load_font(id)
            {
                all.insert(name.to_string(), Arc::new(f));
            }
        }
        Added(all)
    }
    fn get(&self, name: &str) -> Option<&Arc<Typeface>> {
        self.0.get(name)
    }
}

impl Ask {
    fn ops(&self) -> impl Iterator<Item = &Op> {
        self.sheets.iter().flat_map(|p| &p.ops)
    }
    fn items(&self) -> impl Iterator<Item = &Item> {
        self.kinds.iter().chain(&self.slides).chain([&self.master]).flat_map(|p| &p.items)
    }
    /// Gambar yang dibaca untuk berkasnya.
    pub fn pictures(&self) -> Box<dyn Iterator<Item = i64> + '_> {
        if self.form == "pdf" {
            return Box::new(self.ops().filter_map(|o| if let Op::Image { id, .. } = o { Some(*id) } else { None }));
        }
        Box::new(self.items().filter_map(|i| if let Item::Pic { id, .. } = i { Some(*id) } else { None }))
    }
    /// Nama huruf yang dibaca untuk berkasnya.
    fn families(&self) -> Box<dyn Iterator<Item = &str> + '_> {
        if self.form == "pdf" {
            return Box::new(self.ops().filter_map(|o| if let Op::Text(t) = o { Some(t.font.as_str()) } else { None }));
        }
        Box::new([self.look.head.as_str()].into_iter())
    }
    /// Huruf dari berkas pengguna yang dibaca untuk berkasnya.
    pub fn faces(&self) -> impl Iterator<Item = i64> {
        self.families().filter_map(id_of)
    }
}

/// Buat berkasnya. Hasilnya nama akhiran dan isinya.
pub fn file(s: &Store, ask: &Ask) -> Res<(&'static str, Vec<u8>)> {
    let (photos, added) = (Photos::read(s, ask.pictures()), Added::read(s, ask.families()));
    Ok(if ask.form == "pdf" { ("pdf", pdf::write(ask, &photos, added)?) } else { ("pptx", pptx::write(ask, &photos, &added)?) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::{family, typeface};
    use serde_json::json;
    use std::io::{Cursor, Read};

    fn inside(data: Vec<u8>, path: &str) -> Option<Vec<u8>> {
        let mut z = zip::ZipArchive::new(Cursor::new(data)).unwrap();
        let mut out = Vec::new();
        z.by_name(path).ok()?.read_to_end(&mut out).unwrap();
        Some(out)
    }

    #[test]
    fn an_added_font_goes_into_both_files() {
        let s = Store::memory().unwrap();
        let add = |data: &[u8]| s.save_font(&typeface("a.ttf", data).unwrap()).unwrap()["face"].as_i64().unwrap();
        let (sora, loose) = (add(include_bytes!("../../assets/fonts/sora.ttf")), add(include_bytes!("../../assets/fonts/hanken-grotesk.ttf")));
        let ppt = |id: i64| {
            let ask: Ask = serde_json::from_value(json!({ "form": "pptx", "look": { "head": family(id), "body": "Arial", "accents": [] }, "kinds": [{ "name": "Empty" }], "slides": [{}] })).unwrap();
            let data = file(&s, &ask).unwrap().1;
            let theme = String::from_utf8(inside(data.clone(), "ppt/theme/theme1.xml").unwrap()).unwrap();
            (theme, inside(data, "ppt/fonts/font1.fntdata"))
        };
        let (theme, font) = ppt(sora);
        assert!(theme.contains(r#"<a:majorFont><a:latin typeface="Sora"/>"#));
        assert!(font.unwrap().ends_with(include_bytes!("../../assets/fonts/sora.ttf")));
        // Yang ketebalannya bisa diatur hanya disebut namanya.
        let (theme, font) = ppt(loose);
        assert!(theme.contains(r#"<a:latin typeface="Hanken Grotesk"/>"#) && font.is_none());

        let pdf = |font: String| {
            let word = json!({ "k": "text", "s": "Omzet", "x": 40, "y": 90, "w": 300, "a": 0, "b": 700, "z": 40, "c": "#111111", "font": font });
            let ask: Ask = serde_json::from_value(json!({ "form": "pdf", "sheets": [{ "ops": [word] }] })).unwrap();
            file(&s, &ask).unwrap().1
        };
        let has = |data: &[u8], name: &str| data.windows(name.len()).any(|w| w == name.as_bytes());
        assert!(has(&pdf(family(sora)), "Sora") && !has(&pdf("Young Serif".into()), "Sora"));
    }
}
