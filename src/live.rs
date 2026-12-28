//! Presentasi yang sedang disunting. Halamannya mengirim suntingan kecil, dan mesin ini yang menentukan urutannya, menyimpannya, lalu
//! meneruskannya. Yang tersimpan di database selalu yang terbaru. Di sini hanya dicatat suntingan terakhir, untuk halaman yang tertinggal,
//! dan siapa saja yang sedang membukanya.
use crate::app::App;
use crate::ops::{self, Op};
use crate::types::Res;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

/// Suntingan yang diingat untuk tiap presentasi. Halaman yang tertinggal lebih jauh membaca seluruh isinya lagi.
const KEPT: usize = 400;
/// Selama disunting terus, versi lamanya dicatat paling sering sekali dalam waktu ini.
const PACE: Duration = Duration::from_secs(600);

/// Halaman yang menunggu kabar dijawab paling lambat setelah ini, lalu bertanya lagi.
const WAIT: Duration = Duration::from_secs(25);
/// Selama menunggu, yang sudah pergi diperiksa sekali dalam waktu ini.
const LOOK: Duration = Duration::from_secs(2);
/// Halaman yang tidak lagi bertanya selama ini dianggap ditutup. Di antara dua pertanyaan selalu ada jeda sesaat.
const AWAY: Duration = Duration::from_secs(6);
/// Tulisan yang sedang diketik terkunci untuk orang lain selama ini sejak ketikan terakhirnya.
const LOCK: Duration = Duration::from_secs(20);

/// Nomor suntingannya hanya berlaku selama Tilik menyala, jadi tiap kali menyala punya tanda sendiri.
pub struct Rooms {
    run: String,
    all: Mutex<HashMap<i64, Arc<Desk>>>,
}
#[derive(Default)]
struct Desk {
    room: Mutex<Room>,
    /// Membangunkan halaman yang menunggu kabar.
    bell: Notify,
}
#[derive(Default)]
struct Room {
    rev: u64,
    log: VecDeque<Said>,
    /// Kapan versi lamanya terakhir dicatat.
    kept: Option<Instant>,
    people: HashMap<String, Person>,
    /// Naik setiap kali yang tampil tentang orang-orangnya berubah.
    crowd: u64,
}
/// Satu halaman yang membuka presentasi ini.
struct Person {
    /// Nomor warnanya.
    hue: usize,
    here: Here,
    typed: Instant,
    /// Banyaknya pertanyaannya yang sedang menunggu, dan kapan terakhir ada kabar darinya.
    waits: usize,
    last: Instant,
}
/// Yang sedang dilihat sebuah halaman: slidenya, elemen yang dipilih, dan tulisan yang sedang diketik.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Here {
    at: String,
    sel: Vec<String>,
    typing: Option<String>,
}
impl Person {
    fn gone(&self) -> bool {
        self.waits == 0 && self.last.elapsed() > AWAY
    }
    fn typing(&self) -> Option<&str> {
        self.here.typing.as_deref().filter(|_| self.typed.elapsed() < LOCK)
    }
}
/// Suntingan yang sudah berlaku, dari halaman `page` pada kirimannya yang ke-`n`.
#[derive(Clone, Serialize)]
struct Said {
    rev: u64,
    page: String,
    n: u64,
    ops: Arc<Vec<Op>>,
}
/// Kiriman sebuah halaman.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Word {
    run: String,
    page: String,
    /// Suntingan terakhir yang sudah diketahui halamannya.
    since: u64,
    n: u64,
    ops: Vec<Op>,
    /// Catat keadaan sebelumnya sebagai versi, walau yang terakhir baru saja dicatat.
    keep: bool,
    here: Option<Here>,
    /// Tunggu sampai ada kabar baru. `crowd`: kabar terakhir tentang orang-orangnya yang sudah diketahui.
    wait: bool,
    crowd: u64,
}

fn word() -> Res<String> {
    Ok(crate::door::random()?[..8].into())
}
fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
impl Default for Rooms {
    fn default() -> Rooms {
        Rooms { run: word().unwrap_or_default(), all: Mutex::default() }
    }
}
impl Rooms {
    fn desk(&self, id: i64) -> Arc<Desk> {
        hold(&self.all).entry(id).or_default().clone()
    }
}
impl Room {
    /// Suntingan sesudah `since`. None: halamannya tertinggal terlalu jauh.
    fn after(&self, since: u64) -> Option<Vec<&Said>> {
        let first = self.log.front().map_or(self.rev + 1, |s| s.rev);
        (since <= self.rev && since + 1 >= first).then(|| self.log.iter().filter(|s| s.rev > since).collect())
    }
    /// Ada kabar dari halaman ini.
    fn meet(&mut self, page: &str, here: Option<Here>) -> &mut Person {
        if !self.people.contains_key(page) {
            // Warnanya yang belum dipakai orang lain.
            let hue = (0..).find(|h| self.people.values().all(|p| p.hue != *h)).unwrap_or(0);
            self.people.insert(page.into(), Person { hue, here: Here::default(), typed: Instant::now(), waits: 0, last: Instant::now() });
            self.crowd += 1;
        }
        let p = self.people.get_mut(page).expect("baru saja ditaruh");
        p.last = Instant::now();
        if let Some(h) = here {
            p.typed = Instant::now();
            if p.here != h {
                p.here = h;
                self.crowd += 1;
            }
        }
        p
    }
    /// Lupakan yang sudah pergi.
    fn sweep(&mut self) {
        let had = self.people.len();
        self.people.retain(|_, p| !p.gone());
        if self.people.len() != had {
            self.crowd += 1;
        }
    }
    /// Suntingan ini mengenai tulisan yang sedang diketik orang lain, atau membuang slidenya.
    fn locked(&self, page: &str, op: &Op) -> bool {
        let (on, id) = op.target();
        self.people.iter().filter(|(p, _)| *p != page).any(|(_, p)| p.typing().is_some_and(|t| match op {
            Op::Set { .. } => t == id,
            Op::Drop { .. } => t == id || on.is_empty() && p.here.at == id,
            _ => false,
        }))
    }
}

/// Satu pertanyaan yang sedang menunggu. Kalau sambungannya diputus halamannya, tempatnya ikut dilepas.
struct Seat(Arc<Desk>, String);
impl Drop for Seat {
    fn drop(&mut self) {
        if let Some(p) = hold(&self.0.room).people.get_mut(&self.1) {
            (p.waits, p.last) = (p.waits.saturating_sub(1), Instant::now());
        }
    }
}

impl App {
    /// Isi sebuah presentasi, dan tanda untuk mulai menyuntingnya. `page` jadi awalan pengenal buatan halaman itu, supaya dua halaman
    /// tidak pernah membuat pengenal yang sama.
    pub fn deck_open(&self, id: i64) -> Res<Value> {
        let desk = self.live.desk(id);
        let r = hold(&desk.room);
        let mut v = json!(self.store.deck(id)?);
        (v["run"], v["rev"], v["page"]) = (json!(self.live.run), json!(r.rev), json!(word()?));
        Ok(v)
    }
    /// Kerjakan suntingan dari sebuah halaman, dan jawab dengan semua yang belum diketahuinya.
    pub async fn deck_say(&self, id: i64, mut w: Word) -> Res<Value> {
        let desk = self.live.desk(id);
        self.deck_do(id, &desk, &mut w)?;
        if !w.wait || w.run != self.live.run {
            return self.deck_tell(id, &desk, &w, true).map(Option::unwrap_or_default);
        }
        hold(&desk.room).meet(&w.page, None).waits += 1;
        let _seat = Seat(desk.clone(), w.page.clone());
        let end = tokio::time::Instant::now() + WAIT;
        loop {
            // Didaftarkan sebelum memeriksa, supaya kabar yang datang di antaranya tidak terlewat.
            let mut news = std::pin::pin!(desk.bell.notified());
            news.as_mut().enable();
            let late = tokio::time::Instant::now() >= end;
            if let Some(v) = self.deck_tell(id, &desk, &w, late)? {
                return Ok(v);
            }
            _ = tokio::time::timeout(LOOK, news).await;
        }
    }
    fn deck_do(&self, id: i64, desk: &Desk, w: &mut Word) -> Res<()> {
        let mut r = hold(&desk.room);
        let r = &mut *r;
        let was = (r.rev, r.crowd);
        // Kiriman yang diulang karena jawabannya tidak sampai tidak dikerjakan dua kali.
        let again = w.run == self.live.run && r.log.iter().any(|s| s.page == w.page && s.n == w.n);
        if !w.ops.is_empty() && !again {
            let keep = w.keep || r.kept.is_none_or(|t| t.elapsed() >= PACE);
            let mut ops = tidy(std::mem::take(&mut w.ops));
            ops.retain(|o| !r.locked(&w.page, o));
            if self.store.edit_deck(id, keep, |d| Ok(ops::apply(d, &ops)))? {
                r.kept = Some(Instant::now());
            }
            r.rev += 1;
            r.log.push_back(Said { rev: r.rev, page: w.page.clone(), n: w.n, ops: Arc::new(ops) });
            if r.log.len() > KEPT {
                r.log.pop_front();
            }
        }
        if let Some(h) = w.here.take() {
            r.meet(&w.page, Some(h));
        }
        if was != (r.rev, r.crowd) {
            desk.bell.notify_waiters();
        }
        Ok(())
    }
    /// Yang belum diketahui halaman ini. None: belum ada, dan masih boleh menunggu.
    fn deck_tell(&self, id: i64, desk: &Desk, w: &Word, now: bool) -> Res<Option<Value>> {
        let mut r = hold(&desk.room);
        r.sweep();
        let known = w.run == self.live.run;
        if !now && known && r.rev == w.since && r.crowd == w.crowd {
            return Ok(None);
        }
        let mut out = json!({ "run": self.live.run, "rev": r.rev, "crowd": r.crowd });
        match r.after(w.since).filter(|_| known) {
            Some(log) => out["log"] = json!(log),
            None => out["deck"] = json!(self.store.deck(id)?),
        }
        if !known || r.crowd != w.crowd {
            let mut all: Vec<_> = r.people.iter().collect();
            all.sort_by_key(|(_, p)| p.hue);
            out["people"] = all.into_iter().map(|(page, p)| json!({ "page": page, "hue": p.hue, "here": p.here })).collect();
        }
        Ok(Some(out))
    }
}
/// Nama yang dikosongkan tidak berlaku.
fn tidy(mut ops: Vec<Op>) -> Vec<Op> {
    for op in &mut ops {
        if let Op::Set { on, id, to } = op && on.is_empty() && id.is_empty() && to.get("name").is_some_and(|n| n.as_str().is_none_or(|n| n.trim().is_empty())) {
            to.shift_remove("name");
        }
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::last::Last;
    use crate::store::Store;

    /// Presentasi dengan dua slide.
    fn app() -> (App, i64) {
        let app = App::new(Store::memory().unwrap(), Last::none(), std::env::temp_dir());
        let id = app.store.add_deck(&serde_json::from_value(json!({ "name": "Rapat", "body": { "slides": [{ "id": "e1", "els": [{ "id": "e2", "x": 1.0 }] }, { "id": "e3", "els": [] }], "seq": 3 } })).unwrap()).unwrap();
        (app, id)
    }
    /// Halaman yang baru dibuka: tandanya, dan suntingan terakhir yang diketahuinya.
    fn page(a: &App, id: i64) -> (String, u64) {
        let v = a.deck_open(id).unwrap();
        (v["page"].as_str().unwrap().into(), v["rev"].as_u64().unwrap())
    }
    async fn say(a: &App, id: i64, page: &str, since: u64, n: u64, ops: Value) -> Value {
        a.deck_say(id, serde_json::from_value(json!({ "run": a.live.run, "page": page, "since": since, "n": n, "ops": ops })).unwrap()).await.unwrap()
    }
    fn x(n: i64) -> Value {
        json!([{ "do": "set", "on": "e1", "id": "e2", "to": { "x": n } }])
    }

    #[tokio::test]
    async fn two_pages_do_not_undo_each_other() {
        let (a, id) = app();
        let ((p, r), (q, s)) = (page(&a, id), page(&a, id));
        assert_ne!(p, q);
        assert_eq!(say(&a, id, &p, r, 1, x(5)).await["log"].as_array().unwrap().len(), 1);
        // Halaman kedua belum tahu, dan jawabannya memberitahukan keduanya sesuai urutannya.
        let v = say(&a, id, &q, s, 1, json!([{ "do": "add", "on": "e1", "what": { "id": "q1" }, "after": "e2" }])).await;
        assert_eq!((v["rev"].as_u64(), v["log"][0]["page"].as_str(), v["log"][1]["page"].as_str()), (Some(2), Some(&*p), Some(&*q)));
        assert_eq!(a.store.deck(id).unwrap().body["slides"][0]["els"], json!([{ "id": "e2", "x": 5 }, { "id": "q1" }]));
        // Kiriman yang diulang tidak dikerjakan dua kali.
        say(&a, id, &p, 2, 2, x(6)).await;
        assert_eq!(say(&a, id, &p, r, 1, x(5)).await["rev"], 3);
        assert_eq!(a.store.deck(id).unwrap().body["slides"][0]["els"][0]["x"], 6);
    }

    #[tokio::test]
    async fn a_page_that_is_far_behind_reads_everything_again() {
        let (a, id) = app();
        let (p, _) = page(&a, id);
        for i in 0..KEPT as u64 + 2 {
            say(&a, id, &p, i, i + 1, x(i as i64)).await;
        }
        assert_eq!(say(&a, id, &p, 1, 0, json!([])).await["deck"]["body"]["slides"][0]["els"][0]["x"], KEPT + 1);
        assert!(say(&a, id, &p, 2, 0, json!([])).await["deck"].is_null());
        // Tilik yang baru menyala tidak mengenal nomor suntingan dari yang lama, tapi suntingannya tetap diterima.
        let v = a.deck_say(id, serde_json::from_value(json!({ "run": "old", "page": p, "since": 9, "n": 7, "ops": x(1) })).unwrap()).await.unwrap();
        assert_eq!(v["deck"]["body"]["slides"][0]["els"][0]["x"], 1);
    }

    #[tokio::test]
    async fn versions_are_kept_at_a_calm_pace() {
        let (a, id) = app();
        let (p, _) = page(&a, id);
        let count = || a.store.versions("deck", id).unwrap().len();
        for i in 1..20 {
            say(&a, id, &p, 0, i, x(i as i64 + 1)).await;
        }
        assert_eq!(count(), 2);
        let desk = a.live.desk(id);
        hold(&desk.room).kept = Instant::now().checked_sub(PACE);
        if hold(&desk.room).kept.is_some() {
            // Yang tidak mengubah apa-apa tidak memakai jatahnya.
            say(&a, id, &p, 0, 20, x(20)).await;
            assert_eq!(count(), 2);
            say(&a, id, &p, 0, 21, x(21)).await;
            say(&a, id, &p, 0, 22, x(22)).await;
            assert_eq!(count(), 3);
        }
        // Mengembalikan versi lama selalu mencatat yang ditinggalkan.
        let had = count();
        a.deck_say(id, serde_json::from_value(json!({ "run": a.live.run, "page": p, "n": 23, "keep": true, "ops": x(1) })).unwrap()).await.unwrap();
        assert_eq!(count(), had + 1);
    }

    #[tokio::test]
    async fn a_name_is_never_emptied() {
        let (a, id) = app();
        let (p, _) = page(&a, id);
        let v = say(&a, id, &p, 0, 1, json!([{ "do": "set", "to": { "name": " ", "description": "Senin" } }])).await;
        assert_eq!(v["log"][0]["ops"][0]["to"], json!({ "description": "Senin" }));
        let d = a.store.deck(id).unwrap();
        assert_eq!((d.name.as_str(), d.description.as_deref(), d.body.get("name")), ("Rapat", Some("Senin"), None));
        assert!(a.deck_say(99, Word { ops: vec![Op::Drop { on: "".into(), id: "e1".into() }], ..Word::default() }).await.is_err());
    }
}
