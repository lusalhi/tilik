//! Orang yang ikut menyunting presentasi lewat tautan. Pintunya ada di share.rs. Tautannya saja belum cukup: tiap orang menyebut namanya dan
//! menunggu disetujui pemiliknya, lalu mendapat kunci sendiri. Yang bisa mereka ubah hanya tulisan, tata letak, catatan, dan slidenya. Peek
//! yang belum ada di presentasi itu hanya bisa mereka pasang, dan filternya hanya bisa mereka ganti, kalau pemiliknya mengizinkan. Gambar yang bisa mereka tambahkan hanya
//! dari komputer mereka sendiri, dan presentasinya hanya bisa mereka ekspor kalau pemiliknya mengizinkan. Database serta kuerinya tidak pernah dikirim ke mereka.
use crate::app::App;
use crate::decks::named;
use crate::ops::{Doc, Op, id_of, list};
use crate::slides;
use crate::store::Card;
use crate::types::{Fail, Res};
use axum::body::Body;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::OwnedSemaphorePermit;

/// Yang masih menunggu dianggap batal kalau halamannya tidak bertanya lagi selama ini. Browser
/// hanya membangunkan halaman yang tidak sedang dilihat sekali semenit.
const PATIENT: Duration = Duration::from_secs(75);
/// Paling banyak orang yang menunggu, dan yang diingat, sekaligus.
const QUEUE: usize = 12;
const MOST: usize = 60;
/// Paling banyak gambar yang bisa dikirim satu orang.
const PICTURES: usize = 50;
/// Ekspor tamu yang dibuat bersamaan, berapa lama seseorang menunggu gilirannya, dan berapa lama kirimannya ditunggu.
pub const EXPORTS: usize = 2;
const QUEUED: Duration = Duration::from_secs(60);
const SLOW: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Asking,
    In,
    Out,
}
/// Satu orang. Kuncinya hanya berlaku untuk satu presentasi dan selama Tilik menyala.
#[derive(Clone, Debug)]
pub struct Visitor {
    pub id: u64,
    pub deck: i64,
    pub name: String,
    pub state: State,
    /// Gambar yang dikirimnya.
    pub pics: HashSet<i64>,
    /// Tanda isi data yang sudah dikirim kepadanya.
    seen: HashSet<u64>,
    key: String,
    last: Instant,
}
#[derive(Default)]
pub struct Book {
    last: u64,
    all: Vec<Visitor>,
}
pub type Guests = Mutex<Book>;

fn book(a: &App) -> std::sync::MutexGuard<'_, Book> {
    let mut b = a.share.guests.lock().unwrap_or_else(|e| e.into_inner());
    b.all.retain(|v| v.state != State::Asking || v.last.elapsed() < PATIENT);
    b
}
impl App {
    /// Minta ikut menyunting. Jawabannya kunci untuk orang itu, yang baru berlaku setelah disetujui.
    pub fn guest_ask(&self, deck: i64, name: &str) -> Res<String> {
        let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(40).collect();
        if name.is_empty() {
            return Err(Fail::new("Enter your name first."));
        }
        let key = crate::door::random()?;
        let mut b = book(self);
        if b.all.iter().filter(|v| v.state == State::Asking).count() >= QUEUE {
            return Err(Fail::new("Too many people are waiting to join. Try again in a moment."));
        }
        if b.all.len() >= MOST {
            // Yang ditolak dilupakan lebih dulu, lalu yang paling lama tidak terdengar.
            let i = b.all.iter().position(|v| v.state == State::Out).or_else(|| (0..b.all.len()).min_by_key(|i| b.all[*i].last));
            i.map(|i| b.all.remove(i));
        }
        b.last += 1;
        let id = b.last;
        b.all.push(Visitor { id, deck, name, state: State::Asking, pics: HashSet::new(), seen: HashSet::new(), key: key.clone(), last: Instant::now() });
        Ok(key)
    }
    /// Pemegang kunci ini, kalau kuncinya untuk presentasi itu.
    pub fn guest(&self, deck: i64, key: &str) -> Option<Visitor> {
        let mut b = book(self);
        let v = b.all.iter_mut().find(|v| v.deck == deck && v.key == key)?;
        v.last = Instant::now();
        Some(v.clone())
    }
    /// Jawaban pemiliknya. Yang dikeluarkan langsung kehilangan sambungannya.
    pub fn guest_let(&self, id: u64, on: bool) -> Res<()> {
        let deck = {
            let mut b = book(self);
            let v = b.all.iter_mut().find(|v| v.id == id).ok_or_else(|| Fail::new("This person is no longer waiting."))?;
            v.state = if on { State::In } else { State::Out };
            v.deck
        };
        if !on {
            self.deck_part(deck, Some(id));
        }
        Ok(())
    }
    /// Simpan gambar dari komputer seorang tamu.
    pub async fn guest_picture(&self, who: &Visitor, name: String, data: axum::body::Bytes) -> Res<Value> {
        let full = |n: usize| if n < PICTURES { Ok(()) } else { Err(Fail::new("You added too many pictures. Ask the person who shared these slides to add the rest.")) };
        // Membuka gambar butuh banyak memori, jadi satu per satu.
        let _turn = self.share.drawing.lock().await;
        full(book(self).all.iter().find(|v| v.id == who.id).map_or(0, |v| v.pics.len()))?;
        let p = tokio::task::spawn_blocking(move || crate::decks::picture(&name, &data)).await.map_err(|e| Fail::with("This picture can't be opened.", e))??;
        let v = self.store.save_picture(&p)?;
        if let (Some(id), Some(x)) = (v["id"].as_i64(), book(self).all.iter_mut().find(|v| v.id == who.id)) {
            x.pics.insert(id);
        }
        Ok(v)
    }
    /// Tautannya dimatikan, jadi semua yang masuk lewat situ keluar.
    pub fn guests_drop(&self, deck: i64) {
        book(self).all.retain(|v| v.deck != deck);
        self.deck_part(deck, None);
    }
    /// Yang menunggu dan yang sudah masuk, untuk pemiliknya.
    pub fn guests(&self) -> Vec<Value> {
        book(self).all.iter().filter(|v| v.state != State::Out).map(|v| json!({ "id": v.id, "deck": v.deck, "name": v.name, "asking": v.state == State::Asking })).collect()
    }

    /// Presentasi seperti yang dibaca tamu.
    pub fn deck_for_guest(&self, id: i64, who: &Visitor) -> Res<Value> {
        let mut v = self.deck_open(id, Some(who))?;
        self.veil(&mut v);
        let mut ids = BTreeSet::new();
        named(&v["body"], "card", &mut ids);
        v["cards"] = ids.into_iter().filter_map(|id| self.store.card(id).ok()).map(|c| card_view(&c)).collect();
        v["peeks"] = json!(self.peeks_shared(id));
        v["exports"] = json!(self.exports_shared(id));
        v["filters"] = json!(self.deck_filters(id)?);
        Ok(v)
    }
    /// Buang yang tidak boleh dilihat tamu dari sebuah presentasi: kolom filternya, dan letaknya di perpustakaan.
    pub fn veil(&self, v: &mut Value) {
        if let Some(m) = v.as_object_mut() {
            ["folder_id", "created_at", "updated_at", "trashed_at"].iter().for_each(|k| drop(m.shift_remove(*k)));
        }
        if let Some(b) = v["body"].as_object_mut() {
            HIDDEN.iter().for_each(|k| drop(b.shift_remove(*k)));
            // Tamu tidak bisa membaca daftar template, jadi salinannya harus yang terbaru.
            if let Some(t) = b.get("template").and_then(Value::as_i64).and_then(|t| self.store.templates().ok()?.into_iter().find(|x| x.id == t)) {
                b.insert("look".into(), t.body);
            }
        }
    }
    /// Pastikan nomor ini memang dipakai di presentasinya: "card" untuk kartu, "pic" untuk gambar, dan "face" untuk huruf templatenya.
    pub fn deck_uses(&self, id: i64, key: &str, n: i64) -> Res<()> {
        let (mut v, mut ids) = (json!(self.store.deck(id)?), BTreeSet::new());
        self.veil(&mut v);
        named(&v["body"], key, &mut ids);
        if ids.contains(&n) { Ok(()) } else { Err(Fail::not_found("This item")) }
    }
    pub fn deck_card(&self, id: i64, card: i64) -> Res<Card> {
        if self.deck_uses(id, "card", card).is_err() && !(self.peeks_shared(id) && self.peek_open(card)) {
            return Err(Fail::not_found("This item"));
        }
        self.store.card(card)
    }
    /// Filter yang boleh diganti tamu, dengan kartu-kartu yang mengikutinya. Yang disebut hanya nama dan jenis kolomnya.
    pub fn deck_filters(&self, id: i64) -> Res<Vec<Value>> {
        if !self.peeks_shared(id) {
            return Ok(Vec::new());
        }
        let d = self.store.deck(id)?.body;
        let params = d["params"].as_array().cloned().unwrap_or_default();
        if params.is_empty() {
            return Ok(params);
        }
        let mut cards = BTreeSet::new();
        named(&d["slides"], "card", &mut cards);
        let asks: Vec<(i64, Value)> = cards.into_iter().filter_map(|c| Some((c, json!(self.store.card(c).ok()?.ask)))).collect();
        let mut out = crate::share::filters(self, &params);
        for (v, p) in out.iter_mut().zip(&params) {
            v["on"] = asks.iter().filter(|(c, ask)| crate::bind::reach(ask, &d["maps"][c.to_string()], p).is_some()).map(|(c, _)| json!(c)).collect();
        }
        Ok(out)
    }
    /// Warna yang dicatat untuk tiap kartunya. Tamu hanya mendapat warna untuk isi data yang memang sudah dikirim kepadanya, karena
    /// catatannya bisa menyebut isi yang tidak lolos filternya.
    pub fn deck_colors(&self, id: i64, who: Option<&Visitor>) -> Res<Value> {
        let mut all = self.store.deck(id)?.body["colors"].take();
        if let (Some(m), Some(v)) = (all.as_object_mut(), who) {
            let seen = self.guest_seen(v);
            m.retain(|card, bys| {
                let (Ok(card), Some(bys)) = (card.parse(), bys.as_object_mut()) else { return false };
                bys.retain(|_, set| set.as_object_mut().is_some_and(|s| {
                    s.retain(|k, _| seen.contains(&trace(card, k)));
                    !s.is_empty()
                }));
                !bys.is_empty()
            });
        }
        Ok(if all.is_object() { all } else { json!({}) })
    }
    /// Catat isi data yang dikirim ke seorang tamu.
    pub fn guest_saw(&self, who: &Visitor, card: i64, out: &str) {
        let v: Value = serde_json::from_str(out).unwrap_or_default();
        let new: HashSet<u64> = v["rows"].as_array().into_iter().flatten().filter_map(Value::as_array).flatten().map(|c| trace(card, &tilik_native::key_of(c))).collect();
        if let Some(x) = book(self).all.iter_mut().find(|v| v.id == who.id) {
            let left = SEEN.saturating_sub(x.seen.len());
            x.seen.extend(new.into_iter().take(left));
        }
    }
    pub fn guest_seen(&self, who: &Visitor) -> HashSet<u64> {
        book(self).all.iter().find(|v| v.id == who.id).map(|v| v.seen.clone()).unwrap_or_default()
    }
    /// Presentasi jadi berkas untuk seorang tamu: namanya dan isinya. Tidak ada yang ditulis di komputer ini.
    pub async fn guest_export(self: &Arc<App>, who: Visitor, body: Body) -> Res<(String, Vec<u8>)> {
        let deck = who.deck;
        let open = || if self.exports_shared(deck) { Ok(()) } else { Err(Fail { status: 403, ..Fail::new("The person who shared these slides turned off exporting.") }) };
        open()?;
        let mut turn = Turn::take(self, who.id)?;
        let permit = tokio::time::timeout(QUEUED, self.share.exports.clone().acquire_owned()).await;
        turn.permit = permit.map_err(|_| Fail::new("Other exports are still being made. Try again in a moment."))?.ok();
        // Baru dibaca setelah gilirannya tiba, supaya kiriman yang menunggu tidak menumpuk di memori.
        let body = tokio::time::timeout(SLOW, axum::body::to_bytes(body, tilik_native::SENT)).await;
        let body = body.map_err(|_| Fail::new("These slides took too long to arrive. Try again."))?.map_err(|_| too_big())?;
        let app = self.clone();
        let made = tokio::task::spawn_blocking(move || {
            // Gilirannya dipegang sampai berkasnya jadi, juga kalau tamunya sudah pergi.
            let _turn = turn;
            app.guest_file(&who, &body)
        });
        // Yang macet pun tidak menyebut apa-apa tentang komputer ini.
        let file = made.await.unwrap_or_else(|_| Err(Fail::new("These slides can't be exported.")))?;
        // Izinnya bisa saja dicabut selama berkasnya dibuat.
        open()?;
        Ok(file)
    }
    /// Slidenya disusun halaman tamu itu sendiri, jadi diperiksa dulu. Angka dan tulisannya hanya bisa berasal dari yang sudah dibacanya. Yang
    /// diambil dari komputer ini hanya gambar dan huruf, dan keduanya harus memang dipakai di presentasi ini.
    fn guest_file(&self, who: &Visitor, body: &[u8]) -> Res<(String, Vec<u8>)> {
        // Dihitung sebelum dibaca, karena bagian yang kosong pun makan tempat setelah dibaca.
        if body.iter().filter(|b| matches!(b, b'{' | b'[')).count() > slides::PARTS {
            return Err(too_big());
        }
        let ask: slides::Ask = serde_json::from_slice(body).map_err(|_| Fail::new("These slides can't be exported."))?;
        if ask.heft() > slides::HEFT {
            return Err(too_big());
        }
        let mut v = json!(self.store.deck(who.deck).map_err(crate::share::vague)?);
        self.veil(&mut v);
        let uses = |key: &str| {
            let mut ids = BTreeSet::new();
            named(&v["body"], key, &mut ids);
            ids
        };
        let (pics, faces) = (uses("pic"), uses("face"));
        if !ask.pictures().all(|id| pics.contains(&id) || who.pics.contains(&id)) || !ask.faces().all(|id| faces.contains(&id)) {
            return Err(Fail { status: 409, ..Fail::new("These slides were just changed. Reload the page and export them again.") });
        }
        let (end, data) = slides::file(&self.store, &ask).map_err(crate::share::vague)?;
        Ok((self.file_name(&ask.name, end), data))
    }
    /// Yang boleh ditambahkan tamu ini lewat suntingannya.
    pub fn deck_offer(&self, id: i64, who: &Visitor, ops: &[Op]) -> Res<Offer> {
        let mut out = Offer { pics: who.pics.clone(), ..Offer::default() };
        if self.peeks_shared(id) {
            let mut all = BTreeSet::new();
            named(&json!(ops), "card", &mut all);
            out.peeks = all.into_iter().filter(|c| self.peek_open(*c)).collect();
            out.filters = filter_ids(&self.store.deck(id)?.body);
        }
        Ok(out)
    }
}
fn too_big() -> Fail {
    Fail::new("These slides are too big to export here. Ask the person who shared them for the file.")
}
/// Giliran satu tamu untuk mengekspor. Satu orang satu, dan dilepas begitu dibuang.
struct Turn {
    app: Arc<App>,
    who: u64,
    permit: Option<OwnedSemaphorePermit>,
}
impl Turn {
    fn take(app: &Arc<App>, who: u64) -> Res<Turn> {
        if !app.share.making.lock().unwrap_or_else(|e| e.into_inner()).insert(who) {
            return Err(Fail::new("Your last export is still being made. Try again in a moment."));
        }
        Ok(Turn { app: app.clone(), who, permit: None })
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        self.app.share.making.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.who);
    }
}
pub fn filter_ids(body: &Value) -> HashSet<String> {
    body["params"].as_array().into_iter().flatten().filter_map(|p| p["id"].as_str().map(String::from)).collect()
}
/// Isi filter sebuah slide yang bentuknya benar, dan hanya memakai filter yang ada.
pub fn fair(picked: &Value, ids: &HashSet<String>) -> bool {
    let plain = |v: &Value| !v.is_array() && v.as_object().is_none_or(|m| m.len() <= 8 && m.values().all(|x| !x.is_array() && !x.is_object()));
    let one = |v: &Value| v.as_object().is_some_and(|m| m.len() == 2) && v["op"].is_string() && v["args"].as_array().is_some_and(|l| l.len() <= 1000 && l.iter().all(plain));
    picked.as_object().is_some_and(|m| m.iter().all(|(k, v)| ids.contains(k) && one(v)))
}
/// Bagian presentasi yang menyebut kolom atau isi database.
const HIDDEN: [&str; 3] = ["maps", "params", "colors"];
/// Paling banyak isi data yang diingat untuk satu tamu.
const SEEN: usize = 50_000;
/// Tanda satu isi data di sebuah kartu, supaya isinya sendiri tidak perlu disimpan.
pub fn trace(card: i64, key: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    (card, key).hash(&mut h);
    h.finish()
}
/// Kartu tanpa keterangan tentang asal datanya.
pub fn card_view(c: &Card) -> Value {
    json!({ "id": c.id, "name": c.name, "description": c.description, "viz": c.viz, "ask": crate::share::gist(&c.ask), "trashed": c.trashed_at.is_some() })
}
/// Suntingan yang diteruskan ke tamu, tanpa yang tidak boleh dilihatnya.
pub fn heard(op: &Op) -> Option<Op> {
    let Op::Set { on, id, to } = op else { return Some(op.clone()) };
    if !on.is_empty() || !id.is_empty() {
        return Some(op.clone());
    }
    let to: Doc = to.iter().filter(|(k, _)| !HIDDEN.contains(&k.as_str()) && !k.starts_with(crate::ops::MAPS)).map(|(k, v)| (k.clone(), v.clone())).collect();
    (!to.is_empty()).then(|| Op::Set { on: String::new(), id: String::new(), to })
}
/// Kartu yang sambungan filternya diubah suntingan ini.
pub fn rewired(op: &Op) -> Vec<i64> {
    match op {
        Op::Set { on, id, to } if on.is_empty() && id.is_empty() => to.keys().filter_map(|k| k.strip_prefix(crate::ops::MAPS)?.parse().ok()).collect(),
        _ => Vec::new(),
    }
}

/// Suntingan yang bisa mengubah filter mana mengikuti kartu mana.
pub fn ruling(op: &Op) -> bool {
    let mut cards = BTreeSet::new();
    named(&json!(op), "card", &mut cards);
    !cards.is_empty() || heard(op).as_ref() != Some(op)
}

// Yang boleh diubah tamu

const ON_SLIDE: [&str; 4] = ["kind", "back", "notes", "bare"];
const ON_ELEMENT: [&str; 26] = ["x", "y", "w", "h", "c", "o", "shadow", "runs", "li", "s", "f", "b", "a", "ph", "hint", "num", "tag", "alt", "form", "r", "kit", "mine", "g", "cover", "under", "want"];
/// Yang ikut berganti saat sebuah tempat kosong diisi peek atau gambar.
const ON_SPOT: [&str; 6] = ["t", "card", "viz", "pic", "pw", "tall"];

/// Yang belum ada di presentasinya tapi boleh ditambahkan seorang tamu: peek, gambar yang dikirimnya sendiri, dan isi filter.
#[derive(Default)]
pub struct Offer {
    pub peeks: HashSet<i64>,
    pub pics: HashSet<i64>,
    pub filters: HashSet<String>,
}

/// Data yang sudah ada di presentasi ini: grafik dengan tampilannya, kartu, gambar, dan filter slidenya. Tamu boleh memindahkan dan
/// menyalinnya, tapi tidak memasang yang lain. Yang baru saja dihapus tetap diingat, supaya penghapusannya bisa diurungkan.
#[derive(Default)]
pub struct Known(HashSet<String>);
impl Known {
    pub fn learn(&mut self, d: &Doc) {
        for k in ["slides", "every"] {
            d.get(k).into_iter().for_each(|v| self.walk(v));
        }
    }
    fn walk(&mut self, v: &Value) {
        let mut all = Vec::new();
        parts(v, &mut all);
        self.0.extend(all);
    }
    fn covers(&self, v: &Value, offer: &Offer) -> bool {
        let mut all = Vec::new();
        parts(v, &mut all);
        all.iter().all(|x| self.0.contains(x) || offer.has(x))
    }
    /// Tempat kosong yang diisi peek atau gambar, atau dikosongkan lagi.
    fn fills(&self, was: &Value, to: &Doc, offer: &Offer) -> bool {
        let mut now = was.clone();
        let Some(m) = now.as_object_mut() else { return false };
        m.extend(to.iter().map(|(k, v)| (k.clone(), v.clone())));
        let spot = |v: &Value| match v["t"].as_str() {
            Some("chart") => v["card"].is_i64() && v["pic"].is_null(),
            Some("pic") => v["pic"].is_i64() && v["card"].is_null(),
            Some("hole") => v["card"].is_null() && v["pic"].is_null(),
            _ => false,
        };
        spot(was) && spot(&now) && self.covers(&now, offer)
    }
    /// Suntingan ini boleh dikerjakan tamu. offer: yang belum ada di sini tapi boleh ditambahkannya.
    pub fn allows(&self, d: &Doc, op: &Op, offer: &Offer) -> bool {
        match op {
            Op::Set { on, id, to } => {
                let ok: &[&str] = match (on.as_str(), id.as_str()) {
                    ("", "") => return false,
                    ("", _) => &ON_SLIDE,
                    _ => &ON_ELEMENT,
                };
                let Some(was) = list(d, on).iter().find(|x| id_of(x) == id) else { return false };
                let spot = |k: &str| !on.is_empty() && ON_SPOT.contains(&k);
                let one = |k: &str, v: &Value| match k {
                    // Isi filternya sendiri tidak menyebut dirinya, jadi diperiksa beserta namanya.
                    "picked" if on.is_empty() && v.is_null() => !offer.filters.is_empty(),
                    "picked" if on.is_empty() => self.covers(&json!({ "picked": v }), offer),
                    k => spot(k) || ok.contains(&k) && self.covers(v, offer),
                };
                to.iter().all(|(k, v)| one(k, v)) && (!to.keys().any(|k| spot(k)) || self.fills(was, to, offer))
            }
            Op::Add { what, .. } => what.is_object() && self.covers(what, offer),
            Op::Drop { .. } | Op::Move { .. } => true,
        }
    }
}
impl Offer {
    /// Bagian ini boleh ditambahkan. Tampilan sebuah peek tetap milik peeknya, kecuali jenisnya.
    fn has(&self, part: &str) -> bool {
        let open = |id: &str| id.parse().is_ok_and(|id| self.peeks.contains(&id));
        match part.split_once(' ') {
            Some(("card", id)) => open(id),
            Some(("viz", rest)) => rest.split_once(' ').is_some_and(|(id, viz)| {
                open(id) && serde_json::from_str::<Doc>(viz).is_ok_and(|m| m.iter().all(|(k, v)| k == "type" && v.is_string()))
            }),
            Some(("pic", id)) => id.parse().is_ok_and(|id| self.pics.contains(&id)),
            Some(("picked", v)) => !self.filters.is_empty() && serde_json::from_str(v).is_ok_and(|v| fair(&v, &self.filters)),
            _ => false,
        }
    }
}
/// Semua yang menyebut data di dalam sebuah isi.
fn parts(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Array(l) => l.iter().for_each(|x| parts(x, out)),
        Value::Object(m) => {
            for k in ["card", "pic"] {
                if let Some(x) = m.get(k).filter(|x| !x.is_null()) {
                    out.push(format!("{k} {x}"));
                }
            }
            // Tampilannya bisa menyebut kartu lain untuk garis targetnya, jadi hanya berlaku bersama kartunya sendiri.
            if let Some(x) = m.get("viz").filter(|x| !x.is_null()) {
                out.push(format!("viz {} {x}", m.get("card").unwrap_or(&Value::Null)));
            }
            if let Some(x) = m.get("picked").filter(|x| !x.is_null()) {
                out.push(format!("picked {x}"));
            }
            m.iter().filter(|(k, _)| !["viz", "picked"].contains(&k.as_str())).for_each(|(_, x)| parts(x, out));
        }
        _ => {}
    }
}
/// Isinya masih presentasi yang utuh. Kiriman tamu tidak boleh membuat pemiliknya melihat slide yang kosong atau rusak.
pub fn sound(d: &Doc) -> bool {
    fn ids<'a>(l: &'a Value, seen: &mut HashSet<&'a str>) -> bool {
        l.as_array().into_iter().flatten().all(|x| x["id"].as_str().is_some_and(|id| !id.is_empty() && id.len() <= 64 && seen.insert(id)) && ids(&x["els"], seen))
    }
    let mut seen = HashSet::new();
    let empty = Value::Null;
    ids(d.get("slides").unwrap_or(&empty), &mut seen) && ids(d.get("every").unwrap_or(&empty), &mut seen) && tilik_native::fits(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Doc {
        let v = json!({
            "name": "Rapat", "maps": { "7": { "city": { "col": { "field": 3 } } } }, "params": [{ "id": "city", "field": 3 }],
            "slides": [
                { "id": "e1", "kind": "Chart", "back": "bg", "picked": { "city": { "op": "=", "args": ["Solo"] } }, "els": [
                    { "id": "e2", "t": "text", "x": 1.0, "y": 1.0, "w": 9.0, "h": 9.0, "runs": ["Sold ", { "live": { "card": 8 }, "s": "5" }] },
                    { "id": "e3", "t": "chart", "x": 1.0, "y": 1.0, "w": 9.0, "h": 9.0, "card": 7, "viz": { "type": "bar" } },
                    { "id": "e4", "t": "pic", "x": 1.0, "y": 1.0, "w": 9.0, "h": 9.0, "pic": 2 }] },
                { "id": "e5", "kind": "Empty", "back": "bg", "els": [] }],
        });
        v.as_object().unwrap().clone()
    }

    #[test]
    fn guests_change_words_and_places_but_not_data() {
        let d = doc();
        let mut k = Known::default();
        k.learn(&d);
        let set = |on: &str, id: &str, to: Value| k.allows(&d, &serde_json::from_value(json!({ "do": "set", "on": on, "id": id, "to": to })).unwrap(), &Offer::default());
        let add = |what: Value| k.allows(&d, &serde_json::from_value(json!({ "do": "add", "on": "e5", "what": what, "after": null })).unwrap(), &Offer::default());
        for (on, id, to) in [
            ("e1", "e2", json!({ "runs": ["Halo ", { "live": { "card": 8, "what": "n" }, "s": "" }], "x": 4, "ph": null })), ("e1", "e3", json!({ "w": 40, "c": "s", "g": "g1-1", "mine": true })),
            ("e1", "e2", json!({ "runs": [{ "w": "tebal", "b": true, "c": "s" }, { "live": { "card": 8 }, "s": "5", "u": true }], "li": [{ "k": "dot", "lv": 1 }] })),
            ("", "e1", json!({ "notes": "Hai", "back": "p", "kind": "Empty" })),
        ] {
            assert!(set(on, id, to.clone()), "{to}");
        }
        for (on, id, to) in [
            ("", "", json!({ "name": "x" })), ("", "", json!({ "maps/7": {} })), ("", "", json!({ "template": 3 })), ("", "e1", json!({ "picked": { "city": { "op": "=", "args": ["Bali"] } } })),
            ("e1", "e3", json!({ "card": 9 })), ("e1", "e3", json!({ "viz": { "type": "bar", "goal": { "card": 9 } } })), ("e1", "e4", json!({ "pic": 3 })), ("e1", "e3", json!({ "t": "text" })),
            ("e1", "e2", json!({ "runs": [{ "live": { "card": 9 }, "s": "" }] })), ("e1", "e2", json!({ "runs": [{ "live": { "card": 9 }, "s": "", "i": true }] })), ("e1", "zz", json!({ "x": 1 })),
        ] {
            assert!(!set(on, id, to.clone()), "{to}");
        }
        assert!(add(json!({ "id": "g1", "t": "chart", "card": 7, "viz": { "type": "bar" } })) && add(json!({ "id": "g1", "t": "pic", "pic": 2 })) && add(json!({ "id": "g1", "t": "text", "runs": ["a"] })));
        assert!(!add(json!({ "id": "g1", "t": "chart", "card": 9 })) && !add(json!({ "id": "g1", "t": "chart", "card": 8, "viz": { "type": "bar" } })) && !add(json!({ "id": "g1", "pic": 9 })) && !add(json!("g1")));
    }

    #[test]
    fn guests_add_only_the_peeks_they_are_offered() {
        let mut d = doc();
        d["slides"][1]["els"] = json!([{ "id": "e6", "t": "hole", "want": "chart", "x": 1.0, "y": 1.0, "w": 9.0, "h": 9.0 }]);
        let mut k = Known::default();
        k.learn(&d);
        let offer = Offer { peeks: HashSet::from([9]), ..Offer::default() };
        let may = |v: Value| k.allows(&d, &serde_json::from_value(v).unwrap(), &offer);
        let set = |on: &str, id: &str, to: Value| may(json!({ "do": "set", "on": on, "id": id, "to": to }));
        let add = |what: Value| may(json!({ "do": "add", "on": "e5", "what": what, "after": null }));
        assert!(add(json!({ "id": "g1", "t": "chart", "card": 9 })) && add(json!({ "id": "g1", "t": "chart", "card": 9, "viz": { "type": "table" } })));
        assert!(set("e5", "e6", json!({ "t": "chart", "card": 9, "want": null })) && set("e1", "e2", json!({ "runs": [{ "live": { "card": 9 }, "s": "" }] })));
        // Mengurungkannya juga boleh.
        assert!(set("e1", "e3", json!({ "t": "hole", "card": null, "viz": null, "want": "chart" })));
        assert!(!add(json!({ "id": "g1", "t": "chart", "card": 10 })) && !add(json!({ "id": "g1", "t": "chart", "card": 9, "viz": { "type": "bar", "goal": { "card": 10 } } })) && !add(json!({ "id": "g1", "t": "pic", "pic": 9 })));
        for (on, id, to) in [
            ("e5", "e6", json!({ "t": "chart", "card": 10 })), ("e5", "e6", json!({ "t": "pic", "pic": 9 })), ("e5", "e6", json!({ "t": "chart" })), ("e5", "e6", json!({ "t": "chart", "card": 9, "viz": { "goal": { "card": 9 } } })),
            ("e1", "e2", json!({ "t": "chart", "card": 9 })), ("e1", "e3", json!({ "viz": { "type": "bar", "goal": { "card": 9 } } })), ("", "e1", json!({ "card": 9 })), ("", "", json!({ "maps/9": {} })),
        ] {
            assert!(!set(on, id, to.clone()), "{to}");
        }
    }

    #[test]
    fn guests_add_their_own_pictures_and_change_filters_that_exist() {
        let mut d = doc();
        d["slides"][1]["els"] = json!([{ "id": "e6", "t": "hole", "want": "picture", "x": 1.0, "y": 1.0, "w": 9.0, "h": 9.0 }]);
        let mut k = Known::default();
        k.learn(&d);
        let offer = Offer { pics: HashSet::from([5]), filters: HashSet::from(["city".into()]), ..Offer::default() };
        let may = |v: Value, o: &Offer| k.allows(&d, &serde_json::from_value(v).unwrap(), o);
        let set = |on: &str, id: &str, to: Value| may(json!({ "do": "set", "on": on, "id": id, "to": to }), &offer);
        let add = |what: Value| may(json!({ "do": "add", "on": "e5", "what": what, "after": null }), &offer);
        assert!(add(json!({ "id": "g1", "t": "pic", "pic": 5 })) && !add(json!({ "id": "g1", "t": "pic", "pic": 6 })) && !add(json!({ "id": "g1", "t": "chart", "card": 5 })));
        assert!(set("e5", "e6", json!({ "t": "pic", "pic": 5, "pw": 40, "tall": 20, "alt": "a", "want": null })) && !set("e5", "e6", json!({ "t": "pic", "pic": 6 })));
        assert!(set("e1", "e4", json!({ "t": "hole", "pic": null, "pw": null, "want": "picture" })) && !set("e1", "e3", json!({ "pic": 5 })) && !set("e1", "e2", json!({ "pic": 5 })));

        let bali = json!({ "city": { "op": "=", "args": ["Bali"] } });
        assert!(set("", "e1", json!({ "picked": bali })) && set("", "e1", json!({ "picked": null })) && set("", "e5", json!({ "picked": { "city": { "op": "rel", "args": [{ "dir": "last", "n": 3, "unit": "month" }] } } })));
        for bad in [json!({ "name": { "op": "=", "args": ["x"] } }), json!({ "city": { "op": "=", "args": [["x"]] } }), json!({ "city": { "op": "=", "args": ["x"], "col": { "field": 9 } } }), json!({ "city": "x" }), json!([1])] {
            assert!(!set("", "e1", json!({ "picked": bad })), "{bad}");
        }
        assert!(!set("e1", "e2", json!({ "picked": bali })));
        // Tanpa izin, filternya tetap seperti yang dipasang pemiliknya.
        let shut = |to: Value| may(json!({ "do": "set", "on": "", "id": "e1", "to": to }), &Offer::default());
        assert!(!shut(json!({ "picked": bali })) && !shut(json!({ "picked": null })));
    }

    #[test]
    fn a_broken_presentation_is_refused() {
        assert!(sound(&doc()));
        for (path, v) in [("/slides/0/els/0/x", json!("far")), ("/slides/0/els/0/x", json!(1e300)), ("/slides/0/els/0/t", json!("video")), ("/slides/1/id", json!("e2")), ("/slides/1/id", json!("")), ("/slides/0/els", json!(5)), ("/slides", json!("none"))] {
            let mut d = Value::Object(doc());
            *d.pointer_mut(path).unwrap() = v.clone();
            assert!(!sound(d.as_object().unwrap()), "{path} {v}");
        }
    }

    #[test]
    fn guests_do_not_hear_about_columns() {
        let op = |v: Value| heard(&serde_json::from_value(v).unwrap());
        assert_eq!(op(json!({ "do": "set", "to": { "maps/7": { "city": 1 }, "params": [] } })), None);
        assert_eq!(json!(op(json!({ "do": "set", "to": { "maps/7": { "city": 1 }, "name": "Baru" } })))["to"], json!({ "name": "Baru" }));
        assert!(op(json!({ "do": "set", "on": "e1", "id": "e2", "to": { "x": 1 } })).is_some());
    }
}
