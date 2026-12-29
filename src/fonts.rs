//! Huruf judul slide dari berkas milik pengguna. Berkasnya disimpan apa adanya, dan di layar dipasang dengan nama yang
//! pasti berbeda, supaya tidak tertukar dengan huruf lain yang kebetulan bernama sama.
use crate::store::Store;
use crate::types::{Fail, Res};
use resvg::usvg::fontdb::Database;
use rusqlite::{OptionalExtension, Row, params};
use rustybuzz::ttf_parser::{Face, Permissions, PlatformId, Tag};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::sync::Arc;

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS font(
  id INTEGER PRIMARY KEY AUTOINCREMENT, sum TEXT NOT NULL UNIQUE, name TEXT NOT NULL, office TEXT NOT NULL,
  weight INTEGER NOT NULL, bold INTEGER NOT NULL, axis INTEGER NOT NULL, grow REAL NOT NULL, up REAL NOT NULL, down REAL NOT NULL,
  sent INTEGER NOT NULL, data BLOB NOT NULL, created_at TEXT NOT NULL DEFAULT (datetime('now')));
";

pub struct Typeface {
    /// Nama untuk dibaca orang, dan nama yang dikenal PowerPoint.
    pub name: String,
    pub office: String,
    pub weight: u16,
    /// Di PowerPoint tulisannya perlu ditandai tebal.
    pub bold: bool,
    /// Ketebalannya bisa diatur, jadi harus disebut waktu dipakai.
    pub axis: bool,
    /// Penyesuaian ukurannya supaya tampak sama besar dengan huruf bawaan.
    pub grow: f64,
    pub up: f64,
    pub down: f64,
    /// Bisa ikut dibawa di berkas PowerPoint.
    pub sent: bool,
    pub data: Vec<u8>,
}

/// Nama sebuah huruf di layar.
pub fn family(id: i64) -> String {
    format!("Tilik face {id}")
}
pub fn id_of(family: &str) -> Option<i64> {
    family.strip_prefix("Tilik face ")?.parse().ok()
}

/// Nama yang tertulis di dalam hurufnya. Yang berbahasa Inggris didahulukan, seperti di PowerPoint.
pub fn called(face: &Face, id: u16) -> Option<String> {
    let all = || face.names().into_iter().filter(move |n| n.name_id == id && n.is_unicode());
    let first = all().find(|n| n.platform_id == PlatformId::Windows && n.language_id == 0x409).or_else(|| all().next());
    first.and_then(|n| n.to_string()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Periksa berkas huruf, dan catat yang perlu diketahui untuk memakainya.
pub fn typeface(file: &str, data: &[u8]) -> Res<Typeface> {
    if data.starts_with(b"wOF") || data.starts_with(b"ttcf") {
        return Err(Fail::new("This kind of font file can't be used. Choose a TTF or OTF file."));
    }
    let mut face = Face::parse(data, 0).map_err(|_| Fail::new("This font can't be opened. Choose a TTF or OTF file."))?;
    if face.permissions() == Some(Permissions::Restricted) {
        return Err(Fail::new("The maker of this font doesn't allow it inside other files, so it can't be used on slides."));
    }
    if renamed(data, "x").is_none() {
        return Err(Fail::new("This font file is damaged."));
    }
    let wght = Tag::from_bytes(b"wght");
    let axis = face.variation_axes().into_iter().find(|a| a.tag == wght);
    let weight = axis.map_or(face.weight().to_number(), |a| 700f32.clamp(a.min_value, a.max_value) as u16).clamp(1, 1000);
    if axis.is_some() {
        face.set_variation(wght, weight as f32);
    }
    let loose = face.is_variable();
    let known = called(&face, 1).or_else(|| called(&face, 16)).unwrap_or_else(|| file.rsplit_once('.').map_or(file, |f| f.0).trim().to_string());
    let whole = called(&face, 16).unwrap_or_else(|| known.clone());
    // Huruf yang bisa diatur dikenal dengan nama keluarganya, sedangkan yang lain dengan nama lengkapnya.
    let name = if loose { whole.clone() } else { called(&face, 4).unwrap_or_else(|| known.clone()) };
    let name: String = name.strip_suffix(" Regular").unwrap_or(&name).chars().take(80).collect();
    let em = face.units_per_em() as f64;
    let near = |v: f64| (v * 1000.0).round() / 1000.0;
    let carry = face.tables().glyf.is_some() && !loose && face.is_outline_embedding_allowed() && matches!(face.permissions(), Some(Permissions::Installable | Permissions::Editable));
    Ok(Typeface {
        name: if name.is_empty() { "Font".into() } else { name },
        office: if loose { whole } else { known },
        weight, bold: if loose { weight >= 600 } else { face.is_bold() }, axis: axis.is_some(),
        grow: grown(&face), up: near(face.ascender() as f64 / em), down: near(-face.descender() as f64 / em),
        sent: carry, data: data.to_vec(),
    })
}
/// Huruf yang lebar atau tinggi dikecilkan, supaya judulnya memakan tempat yang kira-kira sama.
fn grown(face: &Face) -> f64 {
    let em = face.units_per_em() as f64;
    let wide: Option<f64> = "The quick brown fox jumps over the lazy dog 0123456789".chars().map(|c| Some(face.glyph_hor_advance(face.glyph_index(c)?)? as f64)).sum();
    let tall = face.capital_height().map_or(0.7, |h| h as f64 / em).max(0.1);
    wide.filter(|w| *w > 0.0).map_or(1.0, |w| ((26.0 / (w / em)).min(0.75 / tall).clamp(0.6, 1.0) * 100.0).round() / 100.0)
}

/// Semua huruf yang terpasang di komputer ini.
pub fn system() -> Arc<Database> {
    let mut db = Database::new();
    db.load_system_fonts();
    Arc::new(db)
}
/// Huruf yang terpasang di komputer ini, menurut namanya di PowerPoint.
pub fn installed(family: &str, bold: bool) -> Option<Typeface> {
    use resvg::usvg::fontdb::Style;
    let db = system();
    let want: u16 = if bold { 700 } else { 400 };
    let same = |s: &str| s.eq_ignore_ascii_case(family);
    let mut all: Vec<_> = db.faces().filter(|f| f.families.iter().any(|(n, _)| same(n))).map(|f| (f.style != Style::Normal, f.weight.0.abs_diff(want), f.id)).collect();
    if all.is_empty() {
        // "Montserrat SemiBold" adalah nama satu ketebalan dari keluarga Montserrat.
        let near = |f: &&resvg::usvg::fontdb::FaceInfo| f.families.iter().any(|(n, _)| family.to_lowercase().starts_with(&n.to_lowercase()));
        let named = |id| db.with_face_data(id, |d, i| Face::parse(d, i).ok().is_some_and(|f| [1, 4].into_iter().any(|k| called(&f, k).is_some_and(|n| same(&n))))).unwrap_or(false);
        all = db.faces().filter(near).filter(|f| named(f.id)).map(|f| (f.style != Style::Normal, f.weight.0.abs_diff(want), f.id)).collect();
    }
    all.sort_by_key(|(tilt, far, _)| (*tilt, *far));
    let data = db.with_face_data(all.first()?.2, |d, i| rebuilt(d, i, None))??;
    typeface(family, &data).ok()
}

/// Huruf yang sama dengan nama lain. Semua yang lain di dalamnya tetap.
pub fn renamed(data: &[u8], family: &str) -> Option<Vec<u8>> {
    rebuilt(data, 0, Some(family))
}
/// Susun ulang satu huruf, juga yang berada di dalam kumpulan. Tanpa nama baru, namanya tetap.
fn rebuilt(data: &[u8], index: u32, family: Option<&str>) -> Option<Vec<u8>> {
    let word = |b: &[u8], at: usize| b.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    let long = |b: &[u8], at: usize| b.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let sum = |b: &[u8]| b.chunks(4).fold(0u32, |n, c| n.wrapping_add(c.iter().enumerate().fold(0, |n, (i, b)| n | (*b as u32) << (24 - 8 * i))));
    let mut all: Vec<(&[u8], Cow<[u8]>)> = Vec::new();
    let mut names = Vec::new();
    let start = if data.starts_with(b"ttcf") { long(data, 12 + 4 * index as usize)? } else { 0 };
    for i in 0..word(data, start + 4)? as usize {
        let r = data.get(start + 12 + 16 * i..start + 28 + 16 * i)?;
        let (from, len) = (long(r, 8)?, long(r, 12)?);
        let body = data.get(from..from.checked_add(len)?)?;
        match &r[..4] {
            b"name" => names = body.to_vec(),
            // Tanda tangannya tidak lagi cocok begitu namanya diganti.
            b"DSIG" => {}
            b"head" => {
                let mut b = body.to_vec();
                b.get_mut(8..12)?.fill(0);
                all.push((&r[..4], b.into()));
            }
            tag => all.push((tag, body.into())),
        }
    }
    // Nama lain, seperti nama pengaturan ketebalannya, masih dirujuk bagian lain hurufnya.
    let mut list: Vec<([u16; 4], Vec<u8>)> = Vec::new();
    let texts = word(&names, 4).unwrap_or(0) as usize;
    for i in 0..word(&names, 2).unwrap_or(0) as usize {
        let at = |k: usize| word(&names, 6 + 12 * i + 2 * k);
        let (Some(id), Some(tongue), Some(len), Some(from)) = (at(3), at(2), at(4), at(5)) else { break };
        if family.is_some() && id <= 25 || tongue >= 0x8000 {
            continue;
        }
        if let Some(s) = names.get(texts + from as usize..texts + from as usize + len as usize) {
            list.push(([at(0)?, at(1)?, tongue, id], s.to_vec()));
        }
    }
    if let Some(family) = family {
        let plain: String = family.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        for (id, s) in [(1, family), (2, "Regular"), (4, family), (6, &plain)] {
            list.push(([3, 1, 0x409, id], s.encode_utf16().flat_map(u16::to_be_bytes).collect()));
        }
    }
    list.sort_by_key(|x| x.0);
    let (mut head, mut texts) = (Vec::new(), Vec::<u8>::new());
    for n in [0, list.len() as u16, 6 + 12 * list.len() as u16] {
        head.extend(n.to_be_bytes());
    }
    for (key, s) in &list {
        for n in key.iter().copied().chain([s.len() as u16, u16::try_from(texts.len()).ok()?]) {
            head.extend(n.to_be_bytes());
        }
        texts.extend(s);
    }
    head.extend(texts);
    all.push((b"name", head.into()));
    all.sort_by_key(|x| x.0);

    let n = all.len() as u16;
    let most = 1u16 << n.ilog2();
    let mut out = data.get(start..start + 4)?.to_vec();
    for x in [n, most * 16, most.ilog2() as u16, n * 16 - most * 16] {
        out.extend(x.to_be_bytes());
    }
    let mut at = 12 + 16 * all.len();
    let mut crown = None;
    for (tag, b) in &all {
        if *tag == b"head" {
            crown = Some(at + 8);
        }
        out.extend(*tag);
        for x in [sum(b), at as u32, b.len() as u32] {
            out.extend(x.to_be_bytes());
        }
        at += b.len().next_multiple_of(4);
    }
    for (_, b) in &all {
        out.extend(b.iter());
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let left = 0xb1b0_afbau32.wrapping_sub(sum(&out));
    out.get_mut(crown?..crown? + 4)?.copy_from_slice(&left.to_be_bytes());
    Some(out)
}

const SHOWN: &str = "id, name, weight, bold, grow, up, down, sent";
fn shown(r: &Row) -> rusqlite::Result<Value> {
    Ok(json!({ "face": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "weight": r.get::<_, i64>(2)?, "bold": r.get::<_, bool>(3)?, "by": r.get::<_, f64>(4)?, "up": r.get::<_, f64>(5)?, "down": r.get::<_, f64>(6)?, "sent": r.get::<_, bool>(7)? }))
}
impl Store {
    /// Simpan huruf. Berkas yang sama cukup disimpan sekali.
    pub fn save_font(&self, f: &Typeface) -> Res<Value> {
        let sum: String = ring::digest::digest(&ring::digest::SHA256, &f.data).as_ref().iter().map(|b| format!("{b:02x}")).collect();
        Ok(self.conn().query_row(
            &format!("INSERT INTO font(sum, name, office, weight, bold, axis, grow, up, down, sent, data) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(sum) DO UPDATE SET created_at = datetime('now') RETURNING {SHOWN}"),
            params![sum, f.name, f.office, f.weight, f.bold, f.axis, f.grow, f.up, f.down, f.sent, f.data],
            shown,
        )?)
    }

    pub fn fonts(&self) -> Res<Vec<Value>> {
        let c = self.conn();
        let mut st = c.prepare(&format!("SELECT {SHOWN} FROM font ORDER BY name COLLATE NOCASE, id"))?;
        Ok(st.query_map([], shown)?.collect::<Result<_, _>>()?)
    }

    pub fn load_font(&self, id: i64) -> Res<Typeface> {
        self.conn()
            .query_row("SELECT name, office, weight, bold, axis, grow, up, down, sent, data FROM font WHERE id = ?1", [id], |r| {
                Ok(Typeface { name: r.get(0)?, office: r.get(1)?, weight: r.get(2)?, bold: r.get(3)?, axis: r.get(4)?, grow: r.get(5)?, up: r.get(6)?, down: r.get(7)?, sent: r.get(8)?, data: r.get(9)? })
            })
            .optional()?
            .ok_or_else(|| Fail::not_found("The font"))
    }

    /// Buang huruf yang tidak dipakai lagi, dengan aturan yang sama dengan gambar.
    pub fn tidy_fonts(&self) -> Res<usize> {
        Ok(self.conn().execute(
            "DELETE FROM font WHERE created_at < datetime('now', '-1 day') AND id NOT IN (
               SELECT j.atom FROM deck x, json_tree(x.body) j WHERE j.key = 'face' AND j.type = 'integer'
               UNION SELECT j.atom FROM template x, json_tree(x.body) j WHERE j.key = 'face' AND j.type = 'integer'
               UNION SELECT j.atom FROM version x, json_tree(x.body) j WHERE x.kind = 'deck' AND j.key = 'face' AND j.type = 'integer')",
            [],
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decks::Template;

    const SORA: &[u8] = include_bytes!("../assets/fonts/sora.ttf");
    const SERIF: &[u8] = include_bytes!("../assets/fonts/young-serif.ttf");
    const LOOSE: &[u8] = include_bytes!("../assets/fonts/hanken-grotesk.ttf");

    #[test]
    fn a_font_tells_how_it_should_be_used() {
        let f = typeface("sora.ttf", SORA).unwrap();
        assert_eq!((f.office.as_str(), f.weight, f.bold, f.axis, f.sent), ("Sora", 700, true, false, true));
        assert_eq!((f.up, f.down), (0.97, 0.29));
        assert!(f.grow < 0.95, "{}", f.grow);
        let f = typeface("young.ttf", SERIF).unwrap();
        assert_eq!((f.name.as_str(), f.weight, f.bold), ("Young Serif", 400, false));
        // Yang ketebalannya bisa diatur dipakai tebal, dan tidak bisa dibawa PowerPoint.
        let f = typeface("hanken.ttf", LOOSE).unwrap();
        assert_eq!((f.name.as_str(), f.weight, f.bold, f.axis, f.sent), ("Hanken Grotesk", 700, true, true, false));
    }

    #[test]
    fn files_that_cannot_be_used_say_why() {
        assert!(typeface("a.ttf", b"bukan huruf").is_err());
        assert!(typeface("a.woff2", b"wOF2 dan seterusnya").err().unwrap().message.contains("TTF or OTF"));
        // Izin menyematkannya dilarang pembuatnya.
        let mut no = SORA.to_vec();
        let n = u16::from_be_bytes([no[4], no[5]]) as usize;
        let at = (0..n).map(|i| 12 + 16 * i).find(|i| &no[*i..i + 4] == b"OS/2").unwrap();
        let os2 = u32::from_be_bytes(no[at + 8..at + 12].try_into().unwrap()) as usize;
        no[os2 + 9] = 2;
        assert!(typeface("a.ttf", &no).err().unwrap().message.contains("doesn't allow"));
        assert!(renamed(&SORA[..SORA.len() / 2], "x").is_none());
    }

    #[test]
    fn a_renamed_font_is_still_whole() {
        for data in [SORA, SERIF, LOOSE] {
            let out = renamed(data, &family(12)).unwrap();
            let (a, b) = (Face::parse(data, 0).unwrap(), Face::parse(&out, 0).unwrap());
            assert_eq!((called(&b, 1).as_deref(), called(&b, 16)), (Some("Tilik face 12"), None));
            assert_eq!((a.number_of_glyphs(), a.glyph_index('g'), a.ascender()), (b.number_of_glyphs(), b.glyph_index('g'), b.ascender()));
            assert_eq!(a.variation_axes().into_iter().filter_map(|x| called(&a, x.name_id)).collect::<Vec<_>>(), b.variation_axes().into_iter().filter_map(|x| called(&b, x.name_id)).collect::<Vec<_>>());
            // Jumlah seluruh isinya selalu sama, begitu aturan berkasnya.
            assert_eq!(out.len() % 4, 0);
            assert_eq!(out.chunks(4).fold(0u32, |n, c| n.wrapping_add(u32::from_be_bytes(c.try_into().unwrap()))), 0xb1b0_afba);
        }
        assert_eq!((id_of(&family(12)), id_of("Sora"), id_of("Tilik face x")), (Some(12), None, None));
    }

    #[test]
    fn a_font_stays_as_long_as_a_template_uses_it() {
        let s = Store::memory().unwrap();
        let one = s.save_font(&typeface("sora.ttf", SORA).unwrap()).unwrap();
        assert_eq!(s.save_font(&typeface("lagi.ttf", SORA).unwrap()).unwrap(), one);
        s.save_font(&typeface("young.ttf", SERIF).unwrap()).unwrap();
        assert_eq!(s.fonts().unwrap().len(), 2);
        s.save_template(&Template { id: 0, name: "Kantor".into(), body: json!({ "look": { "file": one } }) }).unwrap();
        s.conn().execute("UPDATE font SET created_at = '2020-01-01 00:00:00'", []).unwrap();
        assert_eq!(s.tidy_fonts().unwrap(), 1);
        assert_eq!(s.load_font(one["face"].as_i64().unwrap()).unwrap().data, SORA);
    }
}
