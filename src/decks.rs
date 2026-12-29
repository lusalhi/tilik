//! Presentasi, templatenya, dan gambar yang dipasang di dalamnya. Isi slide disusun antarmuka, di sini hanya disimpan.
use crate::history;
use crate::ops::Doc;
use crate::store::{Store, clean, js};
use crate::types::{Fail, Res};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use resvg::usvg::fontdb::Database;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;

/// Tabel ini ditambahkan belakangan tanpa menaikkan versi penyimpanan, karena Tilik lama tetap bisa membuka datanya.
/// Nomor template tidak pernah dipakai lagi: presentasi yang templatenya sudah dihapus tidak boleh mendadak berganti rupa.
pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS deck(
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, description TEXT, folder_id INTEGER REFERENCES folder(id) ON DELETE SET NULL,
  body TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL DEFAULT (datetime('now')), updated_at TEXT NOT NULL DEFAULT (datetime('now')), trashed_at TEXT);
CREATE TABLE IF NOT EXISTS template(
  id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, body TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (datetime('now')), updated_at TEXT NOT NULL DEFAULT (datetime('now')));
CREATE TABLE IF NOT EXISTS picture(
  id INTEGER PRIMARY KEY AUTOINCREMENT, sum TEXT NOT NULL UNIQUE, name TEXT NOT NULL, mime TEXT NOT NULL,
  w INTEGER NOT NULL, h INTEGER NOT NULL, data BLOB NOT NULL, created_at TEXT NOT NULL DEFAULT (datetime('now')));
";
/// Sisi terpanjang gambar yang disimpan. Slide paling besar ditampilkan selebar layar, jadi yang lebih rinci hanya memberatkan berkasnya.
const SIDE: u32 = 2400;
/// Gambar yang isinya lebih besar dari ini tidak dibuka, karena bisa menghabiskan memori. Cukup untuk foto 170 megapiksel.
const ROOM: u64 = 512 << 20;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Deck {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub folder_id: Option<i64>,
    #[serde(default)]
    pub body: Value,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub trashed_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Template {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub body: Value,
}

pub struct Picture {
    pub name: String,
    pub mime: String,
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

/// Paling banyak warna yang dicatat untuk satu kolom sebuah kartu.
const MOST_DYES: usize = 300;
/// Warna untuk satu isi data di sebuah kartu. `by`: kolom yang menentukan warnanya.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Dye {
    pub card: i64,
    pub by: String,
    pub key: String,
    pub slot: usize,
}

/// Semua nomor yang disebut dengan nama itu di sebuah isi, misalnya "card" untuk pertanyaan dan "pic" untuk gambar.
pub fn named(v: &Value, key: &str, out: &mut BTreeSet<i64>) {
    match v {
        Value::Array(l) => l.iter().for_each(|x| named(x, key, out)),
        Value::Object(m) => {
            out.extend(m.get(key).and_then(Value::as_i64));
            m.values().for_each(|x| named(x, key, out));
        }
        _ => {}
    }
}

/// Siapkan gambar dari pengguna: arah fotonya diluruskan, yang terlalu besar dikecilkan, dan jenis yang tidak dikenal PowerPoint diubah.
pub fn picture(name: &str, data: &[u8]) -> Res<Picture> {
    let bad = |e: &dyn std::fmt::Display| Fail::with("This picture can't be opened. Try a PNG, JPEG, or SVG file.", e);
    let name = {
        let n = name.trim();
        if n.is_empty() { "Picture".to_string() } else { n.chars().take(200).collect() }
    };
    let kind = image::guess_format(data).ok();
    let Some(kind) = kind else {
        let (w, h, data) = drawn(data, 1600.0, Some(crate::fonts::system())).map_err(|e| bad(&e))?;
        return Ok(Picture { name, mime: "image/png".into(), w, h, data });
    };
    let mut reader = ImageReader::with_format(Cursor::new(data), kind).into_decoder().map_err(|e| bad(&e))?;
    if reader.total_bytes() > ROOM {
        return Err(Fail::new("This picture has too many pixels to open. Make it smaller first."));
    }
    let turn = reader.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(reader).map_err(|e| bad(&e))?;
    let same = turn == image::metadata::Orientation::NoTransforms;
    img.apply_orientation(turn);
    let small = img.width().max(img.height()) <= SIDE;
    if !small {
        img = img.resize(SIDE, SIDE, image::imageops::FilterType::CatmullRom);
    }
    let (w, h) = (img.width(), img.height());
    let (mime, kept) = match kind {
        ImageFormat::Jpeg => ("image/jpeg", same && small),
        ImageFormat::Png => ("image/png", small),
        _ => ("image/png", false),
    };
    if kept {
        return Ok(Picture { name, mime: mime.into(), w, h, data: data.to_vec() });
    }
    let mut out = Cursor::new(Vec::new());
    if mime == "image/jpeg" {
        img.to_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88)).map_err(|e| bad(&e))?;
    } else {
        img.write_to(&mut out, ImageFormat::Png).map_err(|e| bad(&e))?;
    }
    Ok(Picture { name, mime: mime.into(), w, h, data: out.into_inner() })
}

/// SVG digambar jadi PNG yang besar, karena tidak semua PowerPoint bisa membukanya.
fn drawn(data: &[u8], side: f64, fonts: Option<Arc<Database>>) -> Result<(u32, u32, Vec<u8>), String> {
    use resvg::{tiny_skia, usvg};
    let mut o = usvg::Options::default();
    // Berkas SVG dari luar tidak boleh membaca berkas lain di komputer ini.
    o.image_href_resolver.resolve_string = Box::new(|_, _| None);
    if let Some(all) = fonts {
        o.fontdb = all;
    }
    let tree = usvg::Tree::from_data(data, &o).map_err(|e| e.to_string())?;
    let size = tree.size();
    let k = side as f32 / size.width().max(size.height());
    let (w, h) = ((size.width() * k).ceil().max(1.0) as u32, (size.height() * k).ceil().max(1.0) as u32);
    let mut map = tiny_skia::Pixmap::new(w, h).ok_or("The picture has no size.")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(k, k), &mut map.as_mut());
    Ok((w, h, map.encode_png().map_err(|e| e.to_string())?))
}

/// Gambar dari bentuk yang disusun Tilik sendiri. side: sisi terpanjangnya. fonts: huruf untuk tulisan di dalamnya, kalau ada.
pub fn sketched(name: &str, svg: &[u8], side: f64, fonts: Option<Arc<Database>>) -> Res<Picture> {
    let (w, h, data) = drawn(svg, side, fonts).map_err(|e| Fail::with("This picture can't be drawn.", e))?;
    Ok(Picture { name: name.chars().take(200).collect(), mime: "image/png".into(), w, h, data })
}
impl Picture {
    /// Potongan gambar ini, sebagai bagian dari lebar dan tingginya, lalu dibalik mendatar atau tegak, lalu diputar
    /// searah jarum jam sekian perempat putaran.
    pub fn cut(self, [x, y, w, h]: [f64; 4], (across, down): (bool, bool), quarter: u8) -> Res<Picture> {
        let bad = |e: image::ImageError| Fail::with("This picture can't be cut.", e);
        let img = image::load_from_memory(&self.data).map_err(bad)?;
        let (iw, ih) = (img.width() as f64, img.height() as f64);
        let mut img = img.crop_imm((x * iw).round() as u32, (y * ih).round() as u32, (w * iw).round().max(1.0) as u32, (h * ih).round().max(1.0) as u32);
        if across {
            img = img.fliph();
        }
        if down {
            img = img.flipv();
        }
        img = match quarter % 4 {
            1 => img.rotate90(),
            2 => img.rotate180(),
            3 => img.rotate270(),
            _ => img,
        };
        let mut out = Cursor::new(Vec::new());
        if self.mime == "image/jpeg" {
            img.to_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)).map_err(bad)?;
        } else {
            img.write_to(&mut out, ImageFormat::Png).map_err(bad)?;
        }
        Ok(Picture { w: img.width(), h: img.height(), data: out.into_inner(), ..self })
    }
    /// Gambar ini memenuhi sebuah bentuk selebar w dan setinggi h, lalu diputar sekian derajat. Sudut yang kosong jadi bening.
    pub fn turned(self, (w, h): (f64, f64), angle: f64, form: &str) -> Res<Picture> {
        use resvg::tiny_skia::{FillRule, FilterQuality, Paint, PathBuilder, Pattern, Pixmap, PremultipliedColorU8, Rect, SpreadMode, Transform};
        let bad = |e: &dyn std::fmt::Display| Fail::with("This picture can't be turned.", e);
        let img = image::load_from_memory(&self.data).map_err(|e| bad(&e))?.to_rgba8();
        let (iw, ih) = img.dimensions();
        let mut from = Pixmap::new(iw, ih).ok_or_else(|| bad(&"It is empty."))?;
        for (to, p) in from.pixels_mut().iter_mut().zip(img.pixels()) {
            let [r, g, b, a] = p.0;
            let soft = |v: u8| ((v as u16 * a as u16 + 127) / 255) as u8;
            *to = PremultipliedColorU8::from_rgba(soft(r), soft(g), soft(b), a).unwrap_or(PremultipliedColorU8::TRANSPARENT);
        }
        let (s, c) = angle.to_radians().sin_cos();
        let (bw, bh) = ((w * c).abs() + (h * s).abs(), (w * s).abs() + (h * c).abs());
        // Serinci gambar aslinya, tapi tidak lebih besar dari yang berguna di slide.
        let k = (iw as f64 / w).max(ih as f64 / h).min(1600.0 / bw.max(bh));
        let (pw, ph) = ((bw * k).round().max(1.0) as u32, (bh * k).round().max(1.0) as u32);
        let mut to = Pixmap::new(pw, ph).ok_or_else(|| bad(&"It is empty."))?;
        let area = Rect::from_xywh(0.0, 0.0, w as f32, h as f32).ok_or_else(|| bad(&"It is empty."))?;
        let path = match form {
            "ellipse" => PathBuilder::from_oval(area).ok_or_else(|| bad(&"It is empty."))?,
            _ => PathBuilder::from_rect(area),
        };
        let fit = Transform::from_scale(w as f32 / iw as f32, h as f32 / ih as f32);
        let paint = Paint { shader: Pattern::new(from.as_ref(), SpreadMode::Pad, FilterQuality::Bicubic, 1.0, fit), anti_alias: true, ..Paint::default() };
        let place = Transform::from_translate(-w as f32 / 2.0, -h as f32 / 2.0).post_rotate(angle as f32).post_scale(k as f32, k as f32).post_translate(pw as f32 / 2.0, ph as f32 / 2.0);
        to.fill_path(&path, &paint, FillRule::Winding, place, None);
        Ok(Picture { mime: "image/png".into(), w: pw, h: ph, data: to.encode_png().map_err(|e| bad(&e))?, ..self })
    }
}

impl Store {
    pub fn deck(&self, id: i64) -> Res<Deck> {
        self.conn()
            .query_row("SELECT * FROM deck WHERE id = ?1", [id], |r| {
                Ok(Deck {
                    id: r.get("id")?,
                    name: r.get("name")?,
                    description: r.get("description")?,
                    folder_id: r.get("folder_id")?,
                    body: js(r.get("body")?),
                    created_at: r.get("created_at")?,
                    updated_at: r.get("updated_at")?,
                    trashed_at: r.get("trashed_at")?,
                })
            })
            .optional()?
            .ok_or_else(|| Fail::not_found("The presentation"))
    }

    /// Simpan presentasi baru.
    pub fn add_deck(&self, d: &Deck) -> Res<i64> {
        let c = self.conn();
        let body = if d.body.is_object() { d.body.to_string() } else { "{}".into() };
        c.execute("INSERT INTO deck(name, description, folder_id, body) VALUES(?1, ?2, ?3, ?4)", params![clean(&d.name, "presentation")?, d.description, d.folder_id, body])?;
        Ok(c.last_insert_rowid())
    }

    /// Ubah presentasi di tempatnya. `change` menerima isinya, lengkap dengan nama dan keterangannya, dan menjawab apakah ada yang berubah.
    /// keep: keadaan sebelumnya dicatat sebagai versi. Benar kalau versinya jadi dicatat.
    pub fn edit_deck(&self, id: i64, keep: bool, change: impl FnOnce(&mut Doc) -> Res<bool>) -> Res<bool> {
        let mut c = self.conn();
        let t = c.transaction()?;
        let old = history::body(&t, "deck", id)?.ok_or_else(|| Fail::not_found("The presentation"))?;
        let mut d: Doc = old.v["body"].as_object().cloned().unwrap_or_default();
        for k in ["name", "description"] {
            d.insert(k.into(), old.v[k].clone());
        }
        if !change(&mut d)? {
            return Ok(false);
        }
        let name = clean(d.shift_remove("name").as_ref().and_then(Value::as_str).unwrap_or_default(), "presentation")?;
        let about = d.shift_remove("description").and_then(|v| v.as_str().map(String::from));
        t.execute("UPDATE deck SET name = ?2, description = ?3, body = ?4, updated_at = datetime('now') WHERE id = ?1", params![id, name, about, Value::Object(d).to_string()])?;
        let kept = keep && history::record(&t, "deck", id, &old)?;
        t.commit()?;
        Ok(kept)
    }

    /// Catat warna yang baru dibagikan. Yang lebih dulu tercatat tidak pernah berubah. Ini bukan suntingan, jadi tidak masuk riwayat versi dan
    /// tidak mengubah kapan presentasinya terakhir diubah.
    pub fn dye_deck(&self, id: i64, new: Vec<Dye>) -> Res<()> {
        let mut looks = HashMap::new();
        for c in new.iter().map(|d| d.card).take(MOST_DYES) {
            looks.entry(c).or_insert_with(|| self.card(c).map_or(Value::Null, |c| c.viz));
        }
        let mut c = self.conn();
        let t = c.transaction()?;
        let text: Option<String> = t.query_row("SELECT body FROM deck WHERE id = ?1", [id], |r| r.get(0)).optional()?.ok_or_else(|| Fail::not_found("The presentation"))?;
        let mut body: Value = js(text);
        let mut used = BTreeSet::new();
        named(&body["slides"], "card", &mut used);
        let mut did = false;
        for d in new.into_iter().take(MOST_DYES).filter(|d| used.contains(&d.card) && d.slot < tilik_native::COLORS && d.by.len() <= 200 && d.key.len() <= 500) {
            let all = &mut body["colors"][d.card.to_string()];
            if all.as_object().is_some_and(|m| m.len() >= 8 && !m.contains_key(&d.by)) {
                continue;
            }
            let set = &mut all[&d.by];
            if set.as_object().is_some_and(|m| m.len() >= MOST_DYES || m.contains_key(&d.key)) {
                continue;
            }
            // Dua halaman bisa bersamaan memilih warna yang sama untuk isi yang berbeda.
            let look = &looks[&d.card];
            let saved = if look["colors"]["by"].as_str().unwrap_or_default() == d.by { &look["colors"]["set"] } else { &Value::Null };
            let taken: HashSet<u64> = [&*set, saved, &look["paint"]].into_iter().filter_map(Value::as_object).flat_map(|m| m.values().filter_map(Value::as_u64)).collect();
            let slot = if taken.contains(&(d.slot as u64)) { (0..tilik_native::COLORS).find(|n| !taken.contains(&(*n as u64))).unwrap_or(d.slot) } else { d.slot };
            set[&d.key] = json!(slot);
            did = true;
        }
        if did {
            t.execute("UPDATE deck SET body = ?2 WHERE id = ?1", params![id, body.to_string()])?;
            t.commit()?;
        }
        Ok(())
    }

    /// Presentasi yang memakai sebuah pertanyaan, untuk peringatan sebelum dihapus.
    pub fn decks_with(&self, card: i64) -> Res<Vec<Value>> {
        let c = self.conn();
        let mut st = c.prepare("SELECT DISTINCT d.id, d.name FROM deck d, json_tree(d.body) j WHERE j.key = 'card' AND j.atom = ?1 AND d.trashed_at IS NULL ORDER BY d.name")?;
        Ok(st.query_map([card], |r| Ok(json!({ "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)? })))?.collect::<Result<_, _>>()?)
    }

    pub fn templates(&self) -> Res<Vec<Template>> {
        let c = self.conn();
        let mut st = c.prepare("SELECT id, name, body FROM template ORDER BY name COLLATE NOCASE, id")?;
        Ok(st.query_map([], |r| Ok(Template { id: r.get(0)?, name: r.get(1)?, body: js(r.get(2)?) }))?.collect::<Result<_, _>>()?)
    }

    pub fn save_template(&self, x: &Template) -> Res<i64> {
        let c = self.conn();
        let name = clean(&x.name, "template")?;
        if !x.body.is_object() {
            return Err(Fail::new("This template is empty."));
        }
        if x.id == 0 {
            c.execute("INSERT INTO template(name, body) VALUES(?1, ?2)", params![name, x.body.to_string()])?;
            return Ok(c.last_insert_rowid());
        }
        let n = c.execute("UPDATE template SET name = ?2, body = ?3, updated_at = datetime('now') WHERE id = ?1", params![x.id, name, x.body.to_string()])?;
        if n == 0 { Err(Fail::not_found("The template")) } else { Ok(x.id) }
    }

    /// Presentasi yang memakainya tidak ikut berubah, karena masing-masing menyimpan salinan templatenya.
    pub fn drop_template(&self, id: i64) -> Res<()> {
        self.conn().execute("DELETE FROM template WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Simpan gambar. Berkas yang sama cukup disimpan sekali.
    pub fn save_picture(&self, p: &Picture) -> Res<Value> {
        let sum: String = ring::digest::digest(&ring::digest::SHA256, &p.data).as_ref().iter().map(|b| format!("{b:02x}")).collect();
        let c = self.conn();
        // Yang dipasang lagi ikut naik ke depan daftar gambar yang pernah dipakai.
        let id: i64 = c.query_row(
            "INSERT INTO picture(sum, name, mime, w, h, data) VALUES(?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(sum) DO UPDATE SET created_at = datetime('now') RETURNING id",
            params![sum, p.name, p.mime, p.w, p.h, p.data],
            |r| r.get(0),
        )?;
        Ok(json!({ "id": id, "name": p.name, "w": p.w, "h": p.h }))
    }

    pub fn load_picture(&self, id: i64) -> Res<Picture> {
        self.conn()
            .query_row("SELECT name, mime, w, h, data FROM picture WHERE id = ?1", [id], |r| Ok(Picture { name: r.get(0)?, mime: r.get(1)?, w: r.get(2)?, h: r.get(3)?, data: r.get(4)? }))
            .optional()?
            .ok_or_else(|| Fail::not_found("The picture"))
    }

    pub fn pictures(&self) -> Res<Vec<Value>> {
        let c = self.conn();
        let mut st = c.prepare("SELECT id, name, w, h FROM picture ORDER BY created_at DESC, id DESC LIMIT 60")?;
        Ok(st
            .query_map([], |r| Ok(json!({ "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "w": r.get::<_, i64>(2)?, "h": r.get::<_, i64>(3)? })))?
            .collect::<Result<_, _>>()?)
    }

    /// Buang gambar yang tidak dipakai presentasi, template, atau versi lama mana pun. Yang baru dibiarkan, karena
    /// bisa jadi sedang dipasang di presentasi yang belum disimpan.
    pub fn tidy_pictures(&self) -> Res<usize> {
        Ok(self.conn().execute(
            "DELETE FROM picture WHERE created_at < datetime('now', '-1 day') AND id NOT IN (
               SELECT j.atom FROM deck x, json_tree(x.body) j WHERE j.key = 'pic' AND j.type = 'integer'
               UNION SELECT j.atom FROM template x, json_tree(x.body) j WHERE j.key = 'pic' AND j.type = 'integer'
               UNION SELECT j.atom FROM version x, json_tree(x.body) j WHERE x.kind = 'deck' AND j.key = 'pic' AND j.type = 'integer')",
            [],
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck(body: Value) -> Deck {
        Deck { id: 0, name: "Rapat".into(), description: None, folder_id: None, body, created_at: String::new(), updated_at: String::new(), trashed_at: None }
    }
    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        DynamicImage::new_rgba8(w, h).write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn slides_live_in_the_library_like_everything_else() {
        let s = Store::memory().unwrap();
        let folder = s.save_folder(0, "Laporan", None).unwrap();
        let id = s.add_deck(&deck(json!({ "slides": [] }))).unwrap();
        s.move_item("deck", id, Some(folder)).unwrap();
        s.star("deck", id, true).unwrap();
        let l = s.library().unwrap();
        let x = l.iter().find(|x| x["kind"] == "deck").unwrap();
        assert_eq!((&x["name"], &x["folder_id"], &x["starred"]), (&json!("Rapat"), &json!(folder), &json!(true)));
        s.trash("deck", id, true).unwrap();
        s.purge("deck", id).unwrap();
        assert!(s.deck(id).is_err());
        assert_eq!(s.add_deck(&deck(json!({}))).unwrap(), id);
        assert_eq!(s.library().unwrap().iter().find(|x| x["kind"] == "deck").unwrap()["starred"], json!(false));
    }

    #[test]
    fn slides_know_which_questions_they_use() {
        let s = Store::memory().unwrap();
        let body = json!({ "slides": [{ "els": [{ "t": "chart", "card": 7 }, { "t": "text", "runs": [{ "live": { "card": 12 } }] }] }] });
        let id = s.add_deck(&deck(body.clone())).unwrap();
        let mut got = BTreeSet::new();
        named(&body, "card", &mut got);
        assert_eq!(got.into_iter().collect::<Vec<_>>(), [7, 12]);
        assert_eq!(s.decks_with(12).unwrap(), [json!({ "id": id, "name": "Rapat" })]);
        assert!(s.decks_with(1).unwrap().is_empty());
    }

    #[test]
    fn a_saved_picture_stays_as_long_as_something_shows_it() {
        let s = Store::memory().unwrap();
        let one = s.save_picture(&picture("a.png", &png(4, 2)).unwrap()).unwrap();
        let two = s.save_picture(&picture("b.png", &png(8, 2)).unwrap()).unwrap();
        assert_eq!(s.save_picture(&picture("a.png", &png(4, 2)).unwrap()).unwrap()["id"], one["id"]);
        assert_eq!((&one["w"], &one["h"], s.pictures().unwrap().len()), (&json!(4), &json!(2), 2));
        let id = s.add_deck(&deck(json!({ "slides": [{ "els": [{ "t": "pic", "pic": one["id"] }] }] }))).unwrap();
        s.conn().execute("UPDATE picture SET created_at = '2020-01-01 00:00:00'", []).unwrap();
        assert_eq!(s.tidy_pictures().unwrap(), 1);
        assert!(s.load_picture(two["id"].as_i64().unwrap()).is_err());
        // Versi lama masih memakainya.
        s.edit_deck(id, true, |d| Ok(d.insert("slides".into(), json!([])).is_some())).unwrap();
        assert_eq!((s.tidy_pictures().unwrap(), s.versions("deck", id).unwrap().len()), (0, 2));
        s.trash("deck", id, true).unwrap();
        s.purge("deck", id).unwrap();
        assert_eq!(s.tidy_pictures().unwrap(), 1);
    }

    #[test]
    fn a_picture_can_be_turned() {
        // Kiri merah, kanan biru.
        let two = image::RgbaImage::from_fn(40, 20, |x, _| image::Rgba(if x < 20 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }));
        let mut out = Cursor::new(Vec::new());
        two.write_to(&mut out, ImageFormat::Png).unwrap();
        let data = out.into_inner();
        let dot = |p: &Picture, x: u32, y: u32| image::load_from_memory(&p.data).unwrap().to_rgba8().get_pixel(x, y).0;
        let q = picture("a", &data).unwrap().cut([0.0, 0.0, 1.0, 1.0], (false, false), 1).unwrap();
        assert_eq!((q.w, q.h, dot(&q, 10, 2), dot(&q, 10, 38)), (20, 40, [255, 0, 0, 255], [0, 0, 255, 255]));
        let t = picture("a", &data).unwrap().turned((40.0, 20.0), 45.0, "").unwrap();
        assert_eq!((t.w, t.h), (42, 42));
        // Searah jarum jam: yang tadinya kiri naik ke kiri atas, dan sudut kotaknya bening.
        assert_eq!((dot(&t, 13, 13), dot(&t, 28, 28), dot(&t, 1, 1)[3], dot(&t, 40, 2)[3]), ([255, 0, 0, 255], [0, 0, 255, 255], 0, 0));
    }
    #[test]
    fn a_picture_that_needs_too_much_memory_is_refused() {
        // Hanya kepala berkasnya yang perlu benar.
        let mut huge = png(1, 1);
        huge[16..24].copy_from_slice(&[0, 0, 200, 0, 0, 0, 200, 0]);
        let sum = {
            let mut c = !0u32;
            for b in &huge[12..29] {
                c ^= *b as u32;
                for _ in 0..8 {
                    c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
                }
            }
            !c
        };
        huge[29..33].copy_from_slice(&sum.to_be_bytes());
        assert!(picture("a.png", &huge).err().unwrap().message.contains("too many pixels"));
    }
    #[test]
    fn pictures_are_made_fit_for_slides() {
        let small = png(10, 20);
        let p = picture("  ", &small).unwrap();
        assert_eq!((p.name.as_str(), p.mime.as_str(), p.data == small), ("Picture", "image/png", true));
        let p = picture("besar.png", &png(4800, 1200)).unwrap();
        assert_eq!((p.w, p.h), (2400, 600));
        let mut gif = Cursor::new(Vec::new());
        DynamicImage::new_rgba8(3, 3).write_to(&mut gif, ImageFormat::Gif).unwrap();
        assert_eq!(picture("a.gif", &gif.into_inner()).unwrap().mime, "image/png");
        let p = picture("logo.svg", br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#f00"/></svg>"##).unwrap();
        assert_eq!((p.w, p.h, p.mime.as_str()), (1600, 800, "image/png"));
        assert!(picture("a.txt", b"bukan gambar").is_err());
    }

    #[test]
    fn a_template_number_is_never_used_twice() {
        let s = Store::memory().unwrap();
        let one = s.save_template(&Template { id: 0, name: "Kantor".into(), body: json!({ "p": "#112233" }) }).unwrap();
        s.save_template(&Template { id: one, name: "Kantor baru".into(), body: json!({ "p": "#445566" }) }).unwrap();
        assert_eq!((s.templates().unwrap()[0].name.as_str(), &s.templates().unwrap()[0].body["p"]), ("Kantor baru", &json!("#445566")));
        s.drop_template(one).unwrap();
        assert!(s.save_template(&Template { id: one, name: "X".into(), body: json!({}) }).is_err());
        assert!(s.save_template(&Template { id: 0, name: "Lain".into(), body: json!({}) }).unwrap() > one);
    }
}
