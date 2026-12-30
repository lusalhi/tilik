//! Sambungan halaman slide dengan mesinnya. Setiap perubahan dikirim sebagai suntingan kecil begitu dibuat, jadi tidak ada tombol simpan.
//! Sebaliknya, perubahan dari halaman lain datang ke sini lewat pertanyaan yang baru dijawab mesinnya setelah ada kabar.
use crate::data::{Fail, Wire, post, post_on};
use crate::frame::guest;
use crate::deck::{Deck, Run, Slide, Worn};
use crate::ops::{Doc, Op, apply};
use crate::past::{Step, Theirs, between};
use crate::saves::work;
use crate::slides::{File, Show};
use crate::model::{Chart, Held};
use nsh_core::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

/// Jarak antara dua kiriman, dalam milidetik. Selama digeser, yang dikirim hanya letak terakhirnya.
const GAP: f64 = 250.0;
/// Selama mengetik, tulisannya dipasang setiap kali sekian lama.
const DRAFT: Duration = Duration::from_millis(400);
/// Jeda sebelum kiriman yang gagal diulang.
const AGAIN: Duration = Duration::from_secs(2);

/// Isi berkasnya sebagai satu catatan, seperti yang disimpan mesin.
fn doc_of(name: &str, about: &Option<String>, d: &Deck) -> Doc {
    let mut out = match serde_json::to_value(d) {
        Ok(Value::Object(m)) => m,
        _ => Doc::new(),
    };
    out.insert("name".into(), name.into());
    out.insert("description".into(), about.clone().into());
    out
}
/// Pengenal baru tetap memakai awalan dan hitungan halaman ini.
fn file_of(d: Doc, was: &File) -> File {
    let text = |k: &str| d.get(k).and_then(Value::as_str).map(String::from);
    let (name, about) = (text("name").unwrap_or_default(), text("description"));
    let deck: Deck = serde_json::from_value(d.into()).unwrap_or_default();
    File { name, about, folder: was.folder, deck: Deck { mark: was.deck.mark.clone(), seq: was.deck.seq, ..deck } }
}
/// Dua berkas untuk dibandingkan. Slide dan template yang sama di keduanya tidak usah ikut diuraikan.
fn pair(a: &File, b: &File) -> (Doc, Doc) {
    let thin = |x: &File, y: &File| {
        let slides = x.deck.slides.iter().map(|s| if y.deck.slides.iter().any(|t| t.id == s.id && t == s) { Slide { id: s.id.clone(), ..Slide::default() } } else { s.clone() });
        let look = x.deck.look.clone().filter(|_| x.deck.look != y.deck.look);
        doc_of(&x.name, &x.about, &Deck { slides: slides.collect(), look, template: x.deck.template.clone(), params: x.deck.params.clone(), maps: x.deck.maps.clone(), every: x.deck.every.clone(), ..Deck::default() })
    };
    (thin(a, b), thin(b, a))
}

/// Satu halaman lain yang membuka presentasi ini.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Person {
    page: String,
    /// Nama yang disebut tamunya. Kosong: halaman pemiliknya.
    name: Option<String>,
    /// Nomor warnanya.
    pub hue: usize,
    pub here: Here,
}
/// Slide yang terbuka, elemen yang dipilih, dan tulisan yang sedang diketik.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Here {
    pub at: String,
    pub sel: Vec<String>,
    pub typing: Option<String>,
}
impl Person {
    /// Sebutannya di dalam kalimat, dan di awal kalimat.
    pub fn name(&self) -> &str {
        self.name.as_deref().unwrap_or(if guest() { "The owner" } else { "Another window" })
    }
}

/// Warna yang dicatat bersama presentasinya, menurut nomor kartu.
pub type Hues = BTreeMap<String, Held>;
/// Warna yang baru dibagikan halaman ini, menurut kartu, kolom, dan isinya, dan apakah sudah dikirim.
pub type Dyes = BTreeMap<(i64, String, String), (usize, bool)>;

/// Yang diketahui halaman ini tentang isi di mesin.
#[derive(Default)]
pub struct Line {
    run: String,
    rev: u64,
    page: String,
    n: u64,
    /// Isi menurut mesin, sampai suntingan ke-`rev`.
    base: Doc,
    /// Yang sudah dikirim dan belum dijawab.
    sent: Option<Vec<Op>>,
    /// Kiriman berikutnya mencatat keadaan sebelumnya sebagai versi.
    keep: bool,
    theirs: Theirs,
    turn: u64,
    last: f64,
    queued: bool,
    /// Kabar terakhir tentang orang-orangnya, dan yang terakhir diberitahukan halaman ini.
    crowd: u64,
    told: Option<Here>,
    /// Tamu boleh memasang peek pemiliknya, saat halaman ini dibuka.
    pub peeks: bool,
    /// Tamu boleh mengekspornya, saat halaman ini dibuka.
    pub exports: bool,
    /// Filter yang boleh diganti tamu.
    pub filters: Vec<Value>,
    /// Warna yang sudah dicatat, dan nomor catatannya.
    pub hues: Hues,
    dyed: u64,
}
impl Line {
    /// Dari jawaban mesin saat presentasinya dibuka.
    pub fn read(v: &Value) -> Line {
        let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        Line { run: text("run"), rev: v["rev"].as_u64().unwrap_or(0), page: text("page"), base: doc_in(v), peeks: v["peeks"] == true, exports: v["exports"] == true, filters: v["filters"].as_array().cloned().unwrap_or_default(), hues: hues_in(v), dyed: v["dyed"].as_u64().unwrap_or(0), ..Line::default() }
    }
    pub fn page(&self) -> &str {
        &self.page
    }
}
fn hues_in(v: &Value) -> Hues {
    serde_json::from_value(v["colors"].clone()).unwrap_or_default()
}
fn doc_in(v: &Value) -> Doc {
    let mut d = v["body"].as_object().cloned().unwrap_or_default();
    for k in ["name", "description"] {
        d.insert(k.into(), v[k].clone());
    }
    d
}

/// Keadaan simpanannya, untuk ditampilkan di bilah atas.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Save {
    #[default]
    Done,
    Busy,
    /// Gagal, dan sedang dicoba lagi.
    Bad(Fail),
}

impl Show {
    /// Alamat presentasi ini di mesinnya. Tamu hanya mengenal satu.
    fn path(&self) -> String {
        if guest() { "/api/deck".into() } else { format!("/api/decks/{}", self.id.unwrap_or(0)) }
    }
    /// Tersimpan sendiri setiap kali berubah. Presentasi baru dan template disimpan dengan tombol.
    pub fn live(&self) -> bool {
        self.id.is_some() && !self.tpl
    }
    /// Satu langkah yang bisa diurungkan.
    pub fn step_of(&self, was: &File, now: &File) -> Step {
        let line = self.line.get_untracked();
        let mut l = line.borrow_mut();
        l.turn += 1;
        let (a, b) = pair(was, now);
        Step::new(&a, &b, l.turn)
    }
    /// Isi setelah sebuah langkah diurungkan. None: semuanya sudah diubah orang lain.
    pub fn undone(&self, step: &Step) -> Option<File> {
        let (line, now) = (self.line.get_untracked(), self.now.get_untracked());
        let mut d = doc_of(&now.name, &now.about, &now.deck);
        let did = step.undo(&mut d, &line.borrow().theirs);
        did.then(|| file_of(d, &now))
    }
    /// Ada yang belum sampai ke mesin, dan bisa hilang kalau halamannya ditutup.
    pub fn unsaved(&self) -> bool {
        if let Some(seen) = self.old.with(|o| o.as_ref().map(|o| o.seen.clone())) {
            return self.now.with(|n| *n != seen);
        }
        if self.live() { matches!(self.saving.get(), Save::Bad(_)) } else { self.changed.get() }
    }

    /// Mulai mengirim perubahan. Dipanggil sekali untuk tiap halaman.
    pub fn connect(&self) {
        if !self.live() {
            return;
        }
        let me = *self;
        effect(move || {
            me.now.with(|_| ());
            me.old.with(|_| ());
            me.at.with(|_| ());
            me.sel.with(|_| ());
            me.typing.with(|_| ());
            untracked(|| me.soon());
        });
        self.listen();
        // Tamu membaca daftar peek begitu diizinkan.
        if guest() {
            effect(move || if me.peeks.get() {
                me.sh.load_library();
            });
        }
        // Tulisan yang sedang diketik ikut tersimpan, tanpa menunggu selesai.
        let due = Rc::new(std::cell::Cell::new(false));
        effect(move || {
            me.typed.with(|_| ());
            if untracked(|| me.typing.with(Option::is_none)) || due.replace(true) {
                return;
            }
            let due = due.clone();
            me.home.run(|| set_timeout(DRAFT, move || {
                due.set(false);
                me.draft();
            }));
        });
        // Dipasang di dalam effect, karena yang di dalam ditutup lebih dulu daripada isi halamannya.
        effect(move || cleanup(move || me.left()));
    }
    /// Halamannya ditinggalkan. Perubahan terakhirnya tetap dikirim, setelah kiriman yang sedang berjalan.
    fn left(&self) {
        self.finish();
        if self.old.with_untracked(Option::is_some) {
            return;
        }
        let (me, line) = (*self, self.line.get_untracked());
        let ops = self.fresh();
        if ops.is_empty() {
            return;
        }
        work(async move {
            while line.borrow().sent.is_some() {
                timer(Duration::from_millis(40)).await;
            }
            let body = Show::wrap(&mut line.borrow_mut(), &ops, false);
            if let Err(e) = post::<Value>(me.path(), body).await {
                me.sh.failed(&e);
            }
        });
    }
    /// Tunggu kabar dari mesinnya, selama halamannya terbuka.
    fn listen(&self) {
        let (me, wire) = (*self, Wire::default());
        let cut = wire.clone();
        cleanup(move || cut.cut());
        spawn(async move {
            loop {
                let ask = {
                    let line = me.line.get_untracked();
                    let l = line.borrow();
                    json!({ "run": l.run, "page": l.page, "since": l.rev, "crowd": l.crowd, "dyed": l.dyed, "wait": true })
                };
                match post_on::<Value>(&wire, me.path(), ask).await {
                    Ok(v) => me.hear(&v, false),
                    // Tamunya dikeluarkan, atau Tilik di sana baru dinyalakan ulang.
                    Err(e) if e.code == 403 && guest() => return work(async move { me.sh.start() }),
                    Err(_) => timer(AGAIN).await,
                }
            }
        });
    }
    /// Yang sedang dilihat halaman ini.
    fn here_now(&self) -> Here {
        // Versi lama yang sedang dilihat tidak ada di halaman orang lain.
        if self.old.with_untracked(Option::is_some) {
            return Here::default();
        }
        Here { at: self.at.get_untracked(), sel: self.sel.get_untracked().to_vec(), typing: self.typing.with_untracked(|t| t.as_ref().map(|t| t.id.clone())) }
    }
    /// Orang lain yang sedang mengetik di tulisan ini.
    pub fn held(&self, id: &str) -> Option<Person> {
        self.people.with_untracked(|l| l.iter().find(|p| p.here.typing.as_deref() == Some(id)).cloned())
    }
    /// Orang lain yang sedang mengetik di slide ini.
    pub fn busy_on(&self, slide: &str) -> Option<Person> {
        self.people.with_untracked(|l| l.iter().find(|p| p.here.at == slide && p.here.typing.is_some()).cloned())
    }
    pub fn say_held(&self, p: &Person) {
        self.sh.toast(format!("{} is writing here. Try again in a moment.", p.name()), false, None);
    }
    /// Kirim sebentar lagi, bersama perubahan lain yang menyusul.
    fn soon(&self) {
        let line = self.line.get_untracked();
        let wait = {
            let mut l = line.borrow_mut();
            if l.queued || l.sent.is_some() {
                return;
            }
            l.queued = true;
            (l.last + GAP - nsh_core::time::unix_ms()).clamp(0.0, GAP)
        };
        let me = *self;
        self.home.run(|| set_timeout(Duration::from_millis(wait as u64), move || {
            line.borrow_mut().queued = false;
            me.push();
        }));
    }
    fn wrap(l: &mut Line, ops: &[Op], keep: bool) -> Value {
        l.n += 1;
        json!({ "run": l.run, "page": l.page, "since": l.rev, "crowd": l.crowd, "dyed": l.dyed, "n": l.n, "ops": ops, "keep": keep })
    }
    /// Kirim semua perubahan yang belum dikirim.
    pub fn push(&self) {
        let line = self.line.get_untracked();
        if !self.live() || line.borrow().sent.is_some() {
            return;
        }
        let ops = if self.old.with_untracked(Option::is_some) { Vec::new() } else { self.fresh() };
        let (here, colors) = (self.here_now(), self.dyes_due());
        // Selama mengetik, kuncinya diperpanjang setiap kali ada yang dikirim.
        if ops.is_empty() && colors.is_empty() && line.borrow().told.as_ref() == Some(&here) {
            return;
        }
        let named = ops.iter().any(|o| matches!(o, Op::Set { id, to, .. } if id.is_empty() && to.contains_key("name")));
        let quiet = ops.is_empty();
        let body = {
            let mut l = line.borrow_mut();
            let keep = !quiet && std::mem::take(&mut l.keep);
            l.last = nsh_core::time::unix_ms();
            let mut body = Show::wrap(&mut l, &ops, keep);
            body["here"] = json!(here);
            body["colors"] = colors.into();
            (l.sent, l.told) = (Some(ops), Some(here));
            body
        };
        if !quiet && self.saving.with_untracked(|s| *s == Save::Done) {
            self.saving.set(Save::Busy);
        }
        let me = *self;
        // Kirimannya tetap diselesaikan walau halamannya sudah ditinggalkan.
        work(async move {
            loop {
                let got = post::<Value>(me.path(), body.clone()).await;
                let here = me.home.is_live();
                match got {
                    Ok(v) if here => {
                        me.hear(&v, true);
                        me.saving.set(Save::Done);
                        if named {
                            me.sh.load_library();
                        }
                        return me.soon();
                    }
                    // Mesinnya sedang mati atau dinyalakan ulang.
                    Err(e) if here && matches!(e.code, 0 | 401) => {
                        me.saving.set(Save::Bad(e));
                        timer(AGAIN).await;
                    }
                    got => {
                        line.borrow_mut().sent = None;
                        if let Err(e) = got {
                            me.sh.failed(&e);
                            if here {
                                me.saving.set(Save::Bad(e));
                            }
                        }
                        return;
                    }
                }
            }
        });
    }
    /// Catat warna yang baru dibagikan di grafik ini, supaya halaman lain memakai warna yang sama. Ini bukan suntingan, jadi tidak ikut
    /// diurungkan.
    pub fn dye(&self, card: i64, c: &Chart, held: &Held) {
        let had = held.get(&c.by);
        let dyes = self.dyes.get_untracked();
        let mut all = dyes.borrow_mut();
        let was = all.len();
        for (k, slot) in c.new_colors().into_iter().filter(|(k, _)| !had.is_some_and(|h| h.contains_key(k))) {
            all.entry((card, c.by.clone(), k)).or_insert((slot, false));
        }
        if all.len() > was {
            self.soon();
        }
    }
    /// Warna yang belum dikirim. Kartu yang baru dilihat di kotak pilih menunggu sampai dipasang.
    fn dyes_due(&self) -> Vec<Value> {
        let dyes = self.dyes.get_untracked();
        if self.old.with_untracked(Option::is_some) || dyes.borrow().values().all(|d| d.1) {
            return Vec::new();
        }
        let used = self.now.with_untracked(|f| f.deck.cards());
        dyes.borrow_mut().iter_mut().filter(|(k, d)| !d.1 && used.contains(&k.0)).map(|((card, by, key), d)| {
            d.1 = true;
            json!({ "card": card, "by": by, "key": key, "slot": d.0 })
        }).collect()
    }
    /// Perubahan yang belum dikirim. Sejak ini dianggap sudah dikirim.
    fn fresh(&self) -> Vec<Op> {
        let (was, now) = (self.saved.get_untracked(), self.now.get_untracked());
        if Rc::ptr_eq(&was, &now) {
            return Vec::new();
        }
        let diff = |f: &File| {
            let (a, b) = pair(&was, f);
            between(&a, &b)
        };
        let ops = diff(&now);
        let mut full = (*now).clone();
        self.complete(&ops, &mut full);
        if full == *now {
            self.saved.set(now);
            return ops;
        }
        let (ops, full) = (diff(&full), Rc::new(full));
        self.now.set(full.clone());
        self.saved.set(full);
        ops
    }
    /// Lengkapi yang baru diubah: angka terakhirnya, untuk ditampilkan selama datanya belum terbaca, dan salinan templatenya,
    /// supaya slidenya tidak berubah kalau templatenya dihapus.
    fn complete(&self, ops: &[Op], f: &mut File) {
        let touched = |on: &str, id: &str| ops.iter().any(|o| match o {
            Op::Set { on: a, id: b, to } => (a.as_str(), b.as_str()) == (on, id) && to.contains_key("runs"),
            Op::Add { .. } => [(on, id), ("", on)].contains(&o.target()),
            _ => false,
        });
        for x in &mut f.deck.slides {
            let picked = x.picked.clone();
            for e in x.els.iter_mut().filter(|e| touched(&x.id, &e.id)) {
                for r in &mut e.runs {
                    if let Run::Live { live, s, .. } = r && let Some(t) = untracked(|| self.tell(live, &picked)) {
                        *s = t;
                    }
                }
            }
        }
        f.deck.look = match &f.deck.template {
            Worn::Own(id) => self.own.with_untracked(|o| o.iter().find(|t| t.id == *id).map(|t| t.body.clone())).or(f.deck.look.take()),
            Worn::Tilik(_) => None,
        };
    }

    /// Terima jawaban mesin. mine: jawaban untuk kiriman halaman ini, jadi kirimannya sudah dikerjakan.
    fn hear(&self, v: &Value, mine: bool) {
        let line = self.line.get_untracked();
        // Dilepas sebelum ada yang diberi tahu, karena yang diberi tahu bisa langsung mengirim lagi.
        let mut held = line.borrow_mut();
        let l = &mut *held;
        let (run, rev) = (v["run"].as_str().unwrap_or_default(), v["rev"].as_u64().unwrap_or(0));
        let mut fresh = false;
        if v["deck"].is_object() {
            if run != l.run || rev > l.rev {
                let new = doc_in(&v["deck"]);
                l.turn += 1;
                l.theirs.note(&between(&l.base, &new), l.turn);
                (l.base, l.run, l.rev, fresh) = (new, run.into(), rev, true);
            }
        } else {
            for x in v["log"].as_array().into_iter().flatten().filter(|_| run == l.run) {
                if x["rev"].as_u64() != Some(l.rev + 1) {
                    continue;
                }
                let ops: Vec<Op> = serde_json::from_value(x["ops"].clone()).unwrap_or_default();
                apply(&mut l.base, &ops);
                l.rev += 1;
                if x["page"] != l.page.as_str() {
                    l.turn += 1;
                    l.theirs.note(&ops, l.turn);
                    fresh = true;
                } else if x["n"].as_u64() == Some(l.n) && l.sent.as_ref() != Some(&ops) {
                    // Mesinnya menolak sebagian.
                    fresh = true;
                }
            }
        }
        if mine {
            l.sent = None;
        }
        let people = v["people"].is_array().then(|| {
            l.crowd = v["crowd"].as_u64().unwrap_or(0);
            let all: Vec<Person> = serde_json::from_value(v["people"].clone()).unwrap_or_default();
            all.into_iter().filter(|p| p.page != l.page).collect::<Vec<_>>()
        });
        let hues = v["colors"].is_object().then(|| {
            l.dyed = v["dyed"].as_u64().unwrap_or(0);
            hues_in(v)
        });
        let mut d = l.base.clone();
        apply(&mut d, l.sent.as_deref().unwrap_or_default());
        drop(held);
        if let Some(all) = people && self.people.with_untracked(|had| **had != all) {
            self.people.set(Rc::new(all));
        }
        if let Some(h) = hues && self.hues.with_untracked(|had| **had != h) {
            self.hues.set(Rc::new(h));
        }
        if let Some(on) = v["peeks"].as_bool() {
            self.peeks.set(on);
        }
        if let Some(on) = v["exports"].as_bool() {
            self.exports.set(on);
        }
        if let Some(all) = v["filters"].as_array() && self.filters.with_untracked(|had| **had != *all) {
            self.filters.set(Rc::new(all.clone()));
        }
        let again: Vec<i64> = serde_json::from_value(v["again"].clone()).unwrap_or_default();
        self.reread(&again);
        if !fresh {
            return;
        }
        // Isi yang baru, lalu perubahan di sini yang belum sampai ke mesin.
        let (saved, now) = (self.saved.get_untracked(), self.now.get_untracked());
        let old = self.old.with_untracked(Option::is_some);
        let to = Rc::new(file_of(d.clone(), &now));
        let mine = if old { Vec::new() } else {
            let (a, b) = pair(&saved, &now);
            between(&a, &b)
        };
        batch(|| {
            self.saved.set(to.clone());
            if !old {
                self.put(if apply(&mut d, &mine) { Rc::new(file_of(d, &now)) } else { to });
            }
        });
        self.meet_cards();
    }
    /// Baca kartu yang baru dipasang di halaman lain.
    fn meet_cards(&self) {
        let new: Vec<i64> = self.now.with_untracked(|f| f.deck.cards()).into_iter().filter(|c| self.cards.with_untracked(|all| !all.contains_key(c))).collect();
        if new.is_empty() {
            return;
        }
        // Dicatat dulu, supaya tidak dibaca dua kali.
        self.cards.update(|all| Rc::make_mut(all).extend(new.iter().map(|c| (*c, None))));
        let me = *self;
        for c in new {
            self.home.run(|| spawn(async move {
                // Tamu tidak mengenal kolomnya, jadi filter slidenya disambungkan di sini.
                if me.learn(c).await.is_ok() && !guest() {
                    me.wire(c).await;
                }
            }));
        }
    }
    /// Kembalikan versi lama yang sedang dilihat, beserta perubahan yang dibuat di sana.
    pub fn restore(&self) {
        self.finish();
        let (was, now) = (self.saved.get_untracked(), self.now.get_untracked());
        let step = self.step_of(&was, &now);
        self.line.get_untracked().borrow_mut().keep = true;
        batch(|| {
            self.old.set(None);
            self.past.set(vec![(step, String::new())]);
            self.next.set(Vec::new());
        });
        self.push();
        self.sh.toast("Version restored.", false, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deck::{Dress, El, T};

    fn file() -> File {
        let mut deck = Deck { mark: "p1.".into(), ..Deck::default() };
        for k in ["Cover", "Chart"] {
            let s = deck.slide(Dress::tilik("nila").kind(k).unwrap());
            deck.slides.push(s);
        }
        File { name: "Rapat".into(), about: Some("Senin".into()), folder: Some(3), deck }
    }

    #[test]
    fn slides_come_back_the_same() {
        let f = file();
        assert_eq!(file_of(doc_of(&f.name, &f.about, &f.deck), &f), f);
        assert!(f.deck.slides[0].id.starts_with("p1."));
    }

    #[test]
    fn only_the_changed_slide_is_compared() {
        let a = file();
        let mut b = a.clone();
        b.deck.slides[1].els[0].x += 5.0;
        b.deck.seq += 1;
        let (x, y) = pair(&a, &b);
        assert_eq!((&x["slides"][0]["els"], x["slides"][1]["els"].as_array().unwrap().len()), (&json!([]), a.deck.slides[1].els.len()));
        let ops = between(&x, &y);
        assert!(matches!(&ops[..], [Op::Set { on, to, .. }] if *on == a.deck.slides[1].id && to.len() == 1), "{ops:?}");
        // Slide baru dikirim utuh, dan mengurungkannya mengembalikan yang lama.
        let mut c = a.clone();
        let id = c.deck.next();
        c.deck.slides[0].els.push(El { id, t: T::Box, w: 9.0, ..El::default() });
        c.deck.slides.remove(1);
        c.about = None;
        let (x, y) = pair(&a, &c);
        let mut d = doc_of(&a.name, &a.about, &a.deck);
        apply(&mut d, &between(&x, &y));
        assert_eq!(file_of(d.clone(), &c), c);
        assert!(Step::new(&x, &y, 1).undo(&mut d, &Theirs::default()));
        assert_eq!(file_of(d, &a), a);
    }
}
