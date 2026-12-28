//! Presentasi yang sedang disunting. Halamannya mengirim suntingan kecil, dan mesin ini yang menentukan urutannya, menyimpannya, lalu
//! meneruskannya. Yang tersimpan di database selalu yang terbaru. Di sini hanya dicatat suntingan terakhir, untuk halaman yang tertinggal.
use crate::app::App;
use crate::ops::{self, Doc, Op};
use crate::types::Res;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Suntingan yang diingat untuk tiap presentasi. Halaman yang tertinggal lebih jauh membaca seluruh isinya lagi.
const KEPT: usize = 400;
/// Selama disunting terus, versi lamanya dicatat paling sering sekali dalam waktu ini.
const PACE: Duration = Duration::from_secs(600);

/// Nomor suntingannya hanya berlaku selama Tilik menyala, jadi tiap kali menyala punya tanda sendiri.
pub struct Rooms {
    run: String,
    all: Mutex<HashMap<i64, Arc<Mutex<Room>>>>,
}
#[derive(Default)]
struct Room {
    rev: u64,
    log: VecDeque<Said>,
    /// Kapan versi lamanya terakhir dicatat.
    kept: Option<Instant>,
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
    fn room(&self, id: i64) -> Arc<Mutex<Room>> {
        hold(&self.all).entry(id).or_default().clone()
    }
}
impl Room {
    /// Suntingan sesudah `since`. None: halamannya tertinggal terlalu jauh.
    fn after(&self, since: u64) -> Option<Vec<&Said>> {
        let first = self.log.front().map_or(self.rev + 1, |s| s.rev);
        (since <= self.rev && since + 1 >= first).then(|| self.log.iter().filter(|s| s.rev > since).collect())
    }
}

impl App {
    /// Isi sebuah presentasi, dan tanda untuk mulai menyuntingnya. `page` jadi awalan pengenal buatan halaman itu, supaya dua halaman
    /// tidak pernah membuat pengenal yang sama.
    pub fn deck_open(&self, id: i64) -> Res<Value> {
        let room = self.live.room(id);
        let r = hold(&room);
        let mut v = json!(self.store.deck(id)?);
        (v["run"], v["rev"], v["page"]) = (json!(self.live.run), json!(r.rev), json!(word()?));
        Ok(v)
    }
    /// Kerjakan suntingan dari sebuah halaman, dan jawab dengan semua yang belum diketahuinya.
    pub fn deck_say(&self, id: i64, w: Word) -> Res<Value> {
        let room = self.live.room(id);
        let mut r = hold(&room);
        let known = w.run == self.live.run;
        // Kiriman yang diulang karena jawabannya tidak sampai tidak dikerjakan dua kali.
        let again = known && r.log.iter().any(|s| s.page == w.page && s.n == w.n);
        if !w.ops.is_empty() && !again {
            let keep = w.keep || r.kept.is_none_or(|t| t.elapsed() >= PACE);
            let ops = tidy(w.ops);
            if self.store.edit_deck(id, keep, |d| Ok(ops::apply(d, &ops)))? {
                r.kept = Some(Instant::now());
            }
            r.rev += 1;
            let said = Said { rev: r.rev, page: w.page, n: w.n, ops: Arc::new(ops) };
            r.log.push_back(said);
            if r.log.len() > KEPT {
                r.log.pop_front();
            }
        }
        let mut out = json!({ "run": self.live.run, "rev": r.rev });
        match r.after(w.since).filter(|_| known) {
            Some(log) => out["log"] = json!(log),
            None => out["deck"] = json!(self.store.deck(id)?),
        }
        Ok(out)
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
    fn say(a: &App, id: i64, page: &str, since: u64, n: u64, ops: Value) -> Value {
        a.deck_say(id, serde_json::from_value(json!({ "run": a.live.run, "page": page, "since": since, "n": n, "ops": ops })).unwrap()).unwrap()
    }
    fn x(n: i64) -> Value {
        json!([{ "do": "set", "on": "e1", "id": "e2", "to": { "x": n } }])
    }

    #[test]
    fn two_pages_do_not_undo_each_other() {
        let (a, id) = app();
        let ((p, r), (q, s)) = (page(&a, id), page(&a, id));
        assert_ne!(p, q);
        assert_eq!(say(&a, id, &p, r, 1, x(5))["log"].as_array().unwrap().len(), 1);
        // Halaman kedua belum tahu, dan jawabannya memberitahukan keduanya sesuai urutannya.
        let v = say(&a, id, &q, s, 1, json!([{ "do": "add", "on": "e1", "what": { "id": "q1" }, "after": "e2" }]));
        assert_eq!((v["rev"].as_u64(), v["log"][0]["page"].as_str(), v["log"][1]["page"].as_str()), (Some(2), Some(&*p), Some(&*q)));
        assert_eq!(a.store.deck(id).unwrap().body["slides"][0]["els"], json!([{ "id": "e2", "x": 5 }, { "id": "q1" }]));
        // Kiriman yang diulang tidak dikerjakan dua kali.
        say(&a, id, &p, 2, 2, x(6));
        assert_eq!(say(&a, id, &p, r, 1, x(5))["rev"], 3);
        assert_eq!(a.store.deck(id).unwrap().body["slides"][0]["els"][0]["x"], 6);
    }

    #[test]
    fn a_page_that_is_far_behind_reads_everything_again() {
        let (a, id) = app();
        let (p, _) = page(&a, id);
        for i in 0..KEPT as u64 + 2 {
            say(&a, id, &p, i, i + 1, x(i as i64));
        }
        assert_eq!(say(&a, id, &p, 1, 0, json!([]))["deck"]["body"]["slides"][0]["els"][0]["x"], KEPT + 1);
        assert!(say(&a, id, &p, 2, 0, json!([]))["deck"].is_null());
        // Tilik yang baru menyala tidak mengenal nomor suntingan dari yang lama, tapi suntingannya tetap diterima.
        let v = a.deck_say(id, serde_json::from_value(json!({ "run": "old", "page": p, "since": 9, "n": 7, "ops": x(1) })).unwrap()).unwrap();
        assert_eq!(v["deck"]["body"]["slides"][0]["els"][0]["x"], 1);
    }

    #[test]
    fn versions_are_kept_at_a_calm_pace() {
        let (a, id) = app();
        let (p, _) = page(&a, id);
        let count = || a.store.versions("deck", id).unwrap().len();
        for i in 1..20 {
            say(&a, id, &p, 0, i, x(i as i64 + 1));
        }
        assert_eq!(count(), 2);
        let room = a.live.room(id);
        hold(&room).kept = Instant::now().checked_sub(PACE);
        if hold(&room).kept.is_some() {
            // Yang tidak mengubah apa-apa tidak memakai jatahnya.
            say(&a, id, &p, 0, 20, x(20));
            assert_eq!(count(), 2);
            say(&a, id, &p, 0, 21, x(21));
            say(&a, id, &p, 0, 22, x(22));
            assert_eq!(count(), 3);
        }
        // Mengembalikan versi lama selalu mencatat yang ditinggalkan.
        let had = count();
        a.deck_say(id, serde_json::from_value(json!({ "run": a.live.run, "page": p, "n": 23, "keep": true, "ops": x(1) })).unwrap()).unwrap();
        assert_eq!(count(), had + 1);
    }

    #[test]
    fn a_name_is_never_emptied() {
        let (a, id) = app();
        let (p, _) = page(&a, id);
        let v = say(&a, id, &p, 0, 1, json!([{ "do": "set", "to": { "name": " ", "description": "Senin" } }]));
        assert_eq!(v["log"][0]["ops"][0]["to"], json!({ "description": "Senin" }));
        let d = a.store.deck(id).unwrap();
        assert_eq!((d.name.as_str(), d.description.as_deref(), d.body.get("name")), ("Rapat", Some("Senin"), None));
        assert!(a.deck_say(99, Word { ops: vec![Op::Drop { on: "".into(), id: "e1".into() }], ..Word::default() }).is_err());
    }
}
