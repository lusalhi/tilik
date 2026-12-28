//! Sambungan halaman slide dengan mesinnya. Setiap perubahan dikirim sebagai suntingan kecil begitu dibuat, jadi tidak ada tombol simpan.
use crate::data::{Fail, post};
use crate::deck::{Deck, Run, Slide, Worn};
use crate::ops::{Doc, Op, Step, Theirs, apply, between};
use crate::saves::work;
use crate::slides::{File, Show};
use nsh_core::prelude::*;
use serde_json::{Value, json};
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
}
impl Line {
    /// Dari jawaban mesin saat presentasinya dibuka.
    pub fn read(v: &Value) -> Line {
        let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        Line { run: text("run"), rev: v["rev"].as_u64().unwrap_or(0), page: text("page"), base: doc_in(v), ..Line::default() }
    }
    pub fn page(&self) -> &str {
        &self.page
    }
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
            untracked(|| me.soon());
        });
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
        let line = self.line.get_untracked();
        cleanup(move || {
            me.finish();
            if me.old.with_untracked(Option::is_some) {
                return;
            }
            // Halamannya ditinggalkan. Perubahan terakhirnya tetap dikirim, setelah kiriman yang sedang berjalan.
            let (a, b) = pair(&me.saved.get_untracked(), &me.now.get_untracked());
            let ops = between(&a, &b);
            if ops.is_empty() {
                return;
            }
            let id = me.id.unwrap_or(0);
            work(async move {
                while line.borrow().sent.is_some() {
                    timer(Duration::from_millis(40)).await;
                }
                let body = me.wrap(&mut line.borrow_mut(), &ops, false);
                if let Err(e) = post::<Value>(format!("/api/decks/{id}"), body).await {
                    me.sh.failed(&e);
                }
            });
        });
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
    fn wrap(&self, l: &mut Line, ops: &[Op], keep: bool) -> Value {
        l.n += 1;
        json!({ "run": l.run, "page": l.page, "since": l.rev, "n": l.n, "ops": ops, "keep": keep })
    }
    /// Kirim semua perubahan yang belum dikirim.
    pub fn push(&self) {
        let line = self.line.get_untracked();
        if !self.live() || self.old.with_untracked(Option::is_some) || line.borrow().sent.is_some() {
            return;
        }
        let (was, now) = (self.saved.get_untracked(), self.now.get_untracked());
        if Rc::ptr_eq(&was, &now) {
            return;
        }
        let diff = |f: &File| {
            let (a, b) = pair(&was, f);
            between(&a, &b)
        };
        let (mut now, mut ops) = (now, diff(&self.now.get_untracked()));
        let mut full = (*now).clone();
        self.complete(&ops, &mut full);
        if full != *now {
            (now, ops) = (Rc::new(full.clone()), diff(&full));
            self.now.set(now.clone());
        }
        self.saved.set(now);
        if ops.is_empty() {
            return;
        }
        let named = ops.iter().any(|o| matches!(o, Op::Set { id, to, .. } if id.is_empty() && to.contains_key("name")));
        let body = {
            let mut l = line.borrow_mut();
            let keep = std::mem::take(&mut l.keep);
            l.last = nsh_core::time::unix_ms();
            let body = self.wrap(&mut l, &ops, keep);
            l.sent = Some(ops);
            body
        };
        if self.saving.with_untracked(|s| *s == Save::Done) {
            self.saving.set(Save::Busy);
        }
        let (me, id) = (*self, self.id.unwrap_or(0));
        // Kirimannya tetap diselesaikan walau halamannya sudah ditinggalkan.
        work(async move {
            loop {
                let got = post::<Value>(format!("/api/decks/{id}"), body.clone()).await;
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
        let mut l = line.borrow_mut();
        let l = &mut *l;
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
        if !fresh {
            return;
        }
        // Isi yang baru, lalu perubahan di sini yang belum sampai ke mesin.
        let (saved, now) = (self.saved.get_untracked(), self.now.get_untracked());
        let old = self.old.with_untracked(Option::is_some);
        let mut d = l.base.clone();
        apply(&mut d, l.sent.as_deref().unwrap_or_default());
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
