//! Presentasi yang sedang disusun: isinya, langkah yang bisa diurungkan, dan hasil kuerinya.
//! Halamannya di reel.rs, kanvasnya di easel.rs, pilihannya di pane.rs, dan kotak pilihnya di picks.rs.
use crate::app::{Page, Shell};
use crate::ask::{book_of, db_of};
use crate::data::{Card, Fail, Item, Last, Picked, Res, Tile, asked, filled, get, last, post, put, run};
use crate::deck::{Deck, Dress, El, From, Guide, H, Kind, Link, Par, Rect, Run, Slide, T, Template, Told, W, Worn, cards_of, around, bundle, layers, mates, nudge_order, split, tint, told, trim};
use crate::facts::tell;
use crate::frame::guest;
use crate::live::{Dyes, Hues, Line, Person, Save};
use crate::model::{Chart, Held, chart_with};
use crate::past::Step;
use crate::quill::{Mood, Quill, Wear};
use crate::saves::{Meta, save_form, work};
use crate::sketch::Sketch;
use crate::stage::{Got, Stage, lay, slide};
use crate::wire::{Books, guess};
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

/// Yang disimpan: nama, keterangan, folder, dan isinya.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct File {
    pub name: String,
    pub about: Option<String>,
    pub folder: Option<i64>,
    pub deck: Deck,
}
impl File {
    pub fn read(v: &Value) -> File {
        let text = |k: &str| v[k].as_str().map(String::from);
        File { name: text("name").unwrap_or_default(), about: text("description"), folder: v["folder_id"].as_i64(), deck: serde_json::from_value(v["body"].clone()).unwrap_or_default() }
    }
}

/// Jawaban sebuah permintaan.
#[derive(Clone, Default)]
pub struct Answer {
    pub res: Option<Rc<Res>>,
    /// Kapan dihitung, kalau bukan baru saja.
    pub at: Option<String>,
    pub error: Option<Fail>,
    pub busy: bool,
    turn: u32,
}
/// Yang sedang digeser, diubah ukurannya, atau diketik.
#[derive(Clone, PartialEq)]
pub struct Typing {
    pub id: String,
    pub was: Vec<Run>,
    pub quill: Quill,
    /// Nama gerakannya. Seluruh ketikannya diurungkan sekaligus.
    tag: String,
}
/// Bagian halaman yang terakhir dipakai. Menentukan arti tombol Tab dan Delete.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Zone {
    #[default]
    Other,
    Canvas,
    Rail,
}
pub struct Old {
    pub at: String,
    /// Isinya saat dibuka, untuk tahu apakah sudah diubah.
    pub seen: Rc<File>,
}
/// Hasil kueri menurut permintaannya.
type Pool = HashMap<String, Answer>;
/// Yang menentukan permintaan sebuah kartu: filternya, dan kolom yang disaring.
type Rules = (Vec<Value>, BTreeMap<String, Value>);
type Made = RefCell<HashMap<(String, String), (usize, Rc<Chart>)>>;

#[derive(Clone, Copy)]
pub struct Show {
    pub sh: Shell,
    /// Kosong: belum pernah disimpan.
    pub id: Option<i64>,
    /// Yang disusun adalah template, bukan presentasi. Tiap slidenya satu jenis slide.
    pub tpl: bool,
    pub saved: Signal<Rc<File>>,
    pub now: Signal<Rc<File>>,
    /// Langkah halaman ini sendiri. Yang dikerjakan orang lain tidak ikut diurungkan.
    pub past: Signal<Vec<(Step, String)>>,
    pub next: Signal<Vec<Step>>,
    pub line: Signal<Rc<RefCell<Line>>>,
    pub saving: Signal<Save>,
    /// Halaman lain yang membuka presentasi ini.
    pub people: Signal<Rc<Vec<Person>>>,
    /// Untuk tamu: boleh memasang peek pemiliknya.
    pub peeks: Signal<bool>,
    /// Untuk tamu: boleh mengekspor presentasi ini.
    pub exports: Signal<bool>,
    /// Untuk tamu: filter yang boleh digantinya, dan kartu-kartu yang mengikutinya. Aturan aslinya menyebut kolom, jadi tidak dikirim.
    pub filters: Signal<Rc<Vec<Value>>>,
    /// Slide yang terbuka, dan elemen yang dipilih.
    pub at: Signal<String>,
    pub sel: Signal<Rc<Vec<String>>>,
    pub typing: Signal<Option<Typing>>,
    pub typed: Signal<Rc<(Told, Vec<Par>)>>,
    /// Gaya dan tanda paragraf di tempat kursornya.
    pub mood: Signal<Mood>,
    /// Letak kursor terakhir di tulisan yang dipilih, dalam satuan UTF-16.
    pub caret: Signal<Option<(String, u32)>>,
    pub guides: Signal<Rc<Vec<Guide>>>,
    /// Besar kanvasnya, dan perbesaran slidenya. 0: selebar yang muat.
    pub area: Signal<(f64, f64)>,
    pub zoom: Signal<f64>,
    pub own: Signal<Rc<Vec<Template>>>,
    pub old: Signal<Option<Rc<Old>>>,
    pub dress: Memo<Rc<Dress>>,
    pub here: Memo<Rc<Slide>>,
    pub every: Memo<Rc<Vec<El>>>,
    pub rules: Memo<Rc<Rules>>,
    pub changed: Memo<bool>,
    pub cards: Signal<Rc<HashMap<i64, Option<Rc<Card>>>>>,
    pool: Signal<Rc<Pool>>,
    made: Signal<Rc<Made>>,
    /// Warna yang dicatat bersama presentasinya, menurut nomor kartu.
    pub hues: Signal<Rc<Hues>>,
    pub dyes: Signal<Rc<RefCell<Dyes>>>,
    pub books: Signal<Rc<Books>>,
    pub tick: Signal<u32>,
    /// Kapan datanya terakhir selesai dibaca, dalam milidetik.
    pub read: Signal<Option<f64>>,
    pub busy: Signal<bool>,
    pub playing: Signal<bool>,
    pub zone: Signal<Zone>,
    pub home: Owner,
}

thread_local! {
    static LAST: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Kapan elemen terakhir digeser dengan panah, dan nama gerakannya.
    static NUDGED: RefCell<(f64, String)> = RefCell::default();
}
/// Nama untuk satu gerakan, supaya seluruhnya diurungkan sekaligus.
pub fn stroke() -> String {
    LAST.set(LAST.get() + 1);
    format!("stroke {}", LAST.get())
}

/// Jeda yang memisahkan dua kali geser dengan panah, dalam milidetik.
const PAUSE: f64 = 1000.0;
/// Nama gerakan untuk geseran dengan panah pada saat ini. Yang beruntun tanpa jeda diurungkan sekaligus.
fn nudged(now: f64) -> String {
    NUDGED.with_borrow_mut(|(at, tag)| {
        if tag.is_empty() || !(0.0..PAUSE).contains(&(now - *at)) {
            *tag = stroke();
        }
        *at = now;
        tag.clone()
    })
}

/// Kartu yang dipakai sebagai kotak dashboard, supaya filternya dihitung dengan cara yang sama.
fn as_tile(card: &Card, id: i64, r: &Rules) -> Tile {
    let mut card = card.clone();
    // Jenis grafiknya bisa diganti di slide, jadi target dari peek lain dibaca apa pun jenis asalnya.
    crate::query::unset(&mut card.viz, "type");
    Tile { card: Some(card), card_id: Some(id), kind: "card".into(), opts: json!({ "maps": r.1.get(&id.to_string()).cloned().unwrap_or(json!({})) }), ..Tile::default() }
}
/// Pengenal tiap kartu dan filternya di seluruh slide, masing-masing sekali. Yang di slide `at` lebih dulu.
fn wanted(d: &Deck, at: &str) -> Vec<(i64, Picked)> {
    let mut out: Vec<(i64, Picked)> = Vec::new();
    let (first, rest): (Vec<&Slide>, Vec<&Slide>) = d.slides.iter().partition(|s| s.id == at);
    for s in first.into_iter().chain(rest) {
        for c in cards_of(s) {
            let one = (c, s.picked.clone());
            if !out.contains(&one) {
                out.push(one);
            }
        }
    }
    out
}
/// Pilihan tampilan kartu yang sudah ditimpa pilihan di slidenya. Judul angkanya ditulis di slide, bukan di grafiknya.
pub fn viz_of(card: &Value, over: &Value) -> Value {
    let mut v = if card.is_object() { card.clone() } else { json!({}) };
    v["head"] = json!(false);
    for (k, x) in over.as_object().into_iter().flatten() {
        v[k] = x.clone();
    }
    v
}
/// Template yang dipakai sebuah presentasi. Yang buatan sendiri dibaca dari yang terbaru, dan kalau sudah dihapus dari salinannya.
pub fn dress_of(d: &Deck, own: &[Template]) -> Dress {
    match &d.template {
        Worn::Tilik(id) => Dress::tilik(id),
        Worn::Own(id) => match (own.iter().find(|t| t.id == *id), &d.look) {
            (Some(t), _) => Dress::own(*id, &t.name, &t.body),
            (None, Some(s)) => Dress::own(*id, "Your template", s),
            _ => Dress::tilik("nila"),
        },
    }
}

/// Judul yang tertulis di sebuah slide. Kosong kalau belum ditulis.
pub fn heading(s: &Slide) -> String {
    s.els.iter().find(|e| e.t == T::Text && e.f && !e.num && !e.ph).map(|e| told(&e.runs, |_| None).s.trim().to_string()).unwrap_or_default()
}
impl Show {
    pub fn new(sh: Shell, mut file: File, id: Option<i64>, tpl: bool, cards: Vec<Card>, own: Vec<Template>, line: Line) -> Show {
        if !line.page().is_empty() {
            file.deck.mark = format!("{}.", line.page());
        }
        let kept = sh.stay().borrow().tab.clone();
        let first = file.deck.slides.iter().find(|s| Some(&s.id) == kept.as_ref()).or(file.deck.slides.first()).map(|s| s.id.clone()).unwrap_or_default();
        let (file, hues, peeks, exports, filters) = (Rc::new(file), Rc::new(line.hues.clone()), signal(line.peeks), signal(line.exports), signal(Rc::new(line.filters.clone())));
        let (saved, now) = (signal_with(file.clone(), SignalEquals::Never), signal_with(file.clone(), SignalEquals::Never));
        let (at, own, old) = (signal(first), signal_with(Rc::new(own), SignalEquals::Never), signal_with(None::<Rc<Old>>, SignalEquals::Never));
        let mut all: HashMap<i64, Option<Rc<Card>>> = file.deck.cards().into_iter().map(|c| (c, None)).collect();
        all.extend(cards.into_iter().filter_map(|c| Some((c.id?, Some(Rc::new(c))))));
        Show {
            sh, id, tpl, saved, now, at, own, old,
            past: signal_with(Vec::new(), SignalEquals::Never),
            next: signal_with(Vec::new(), SignalEquals::Never),
            line: signal_with(Rc::new(RefCell::new(line)), SignalEquals::Never), saving: signal(Save::Done), people: signal(Rc::default()), peeks, exports, filters,
            sel: signal(Rc::default()),
            typing: signal(None), typed: signal(Rc::default()), mood: signal(Mood::default()), caret: signal(None),
            guides: signal(Rc::default()), area: signal((0.0, 0.0)), zoom: signal(0.0),
            dress: computed(move || Rc::new(now.with(|f| if tpl {
                let look = f.deck.look.clone().unwrap_or_default();
                Dress { kinds: Rc::default(), every: Vec::new(), ..Dress::own(id.unwrap_or(0), &f.name, &look) }
            } else {
                own.with(|o| dress_of(&f.deck, o))
            }))),
            here: computed(move || at.with(|at| now.with(|f| Rc::new(f.deck.slides.iter().find(|s| s.id == *at).or(f.deck.slides.first()).cloned().unwrap_or_default())))),
            every: computed(move || now.with(|f| Rc::new(f.deck.every.clone()))),
            rules: computed(move || now.with(|f| Rc::new((f.deck.params.clone(), f.deck.maps.clone())))),
            changed: computed(move || now.with(|n| saved.with(|s| !Rc::ptr_eq(n, s) && n != s))),
            cards: signal_with(Rc::new(all), SignalEquals::Never),
            pool: signal_with(Rc::default(), SignalEquals::Never),
            made: signal_with(Rc::default(), SignalEquals::Never),
            hues: signal(hues), dyes: signal_with(Rc::default(), SignalEquals::Never),
            books: signal_with(Rc::default(), SignalEquals::Never),
            tick: signal(0), read: signal(None), busy: signal(false), playing: signal(false), zone: signal(Zone::default()),
            home: Owner::current(),
        }
    }

    // Menyunting

    /// Ubah isinya. Perubahan berturut-turut dengan nama yang sama diurungkan sekaligus.
    pub fn edit(&self, tag: &str, f: impl FnOnce(&mut Deck)) {
        self.edit_file(tag, |x| f(&mut x.deck));
    }
    pub fn edit_file(&self, tag: &str, f: impl FnOnce(&mut File)) {
        let was = self.now.get_untracked();
        let mut to = (*was).clone();
        f(&mut to);
        if to == *was {
            return;
        }
        let step = self.step_of(&was, &to);
        batch(|| {
            if !step.is_empty() {
                let same = !tag.is_empty() && self.next.with_untracked(Vec::is_empty);
                self.past.update(|p| match p.last_mut().filter(|x| same && x.1 == tag) {
                    Some(x) => x.0.join(step),
                    None => {
                        p.push((step, tag.into()));
                        if p.len() > 200 {
                            p.remove(0);
                        }
                    }
                });
                self.next.set(Vec::new());
            }
            self.now.set(Rc::new(to));
        });
    }
    pub fn can_undo(&self) -> bool {
        self.past.with(|p| !p.is_empty())
    }
    /// Tanda langkah terakhir yang bisa diurungkan.
    pub fn latest(&self) -> Option<u64> {
        self.past.with_untracked(|p| p.last().map(|x| x.0.turn()))
    }
    pub fn undo(&self) {
        self.finish();
        // Langkah yang hasilnya sudah diubah orang lain dilewati.
        while let Some((step, _)) = self.past.with_untracked(|p| p.last().cloned()) {
            self.past.update(|p| _ = p.pop());
            if let Some(back) = self.turn(&step) {
                return self.next.update(|n| n.push(back));
            }
        }
    }
    pub fn redo(&self) {
        while let Some(step) = self.next.with_untracked(|p| p.last().cloned()) {
            self.next.update(|p| _ = p.pop());
            if let Some(back) = self.turn(&step) {
                return self.past.update(|p| p.push((back, String::new())));
            }
        }
    }
    /// Urungkan satu langkah. Jawabannya langkah kebalikannya.
    fn turn(&self, step: &Step) -> Option<Step> {
        let (was, to) = (self.now.get_untracked(), self.undone(step)?);
        let back = self.step_of(&was, &to);
        self.put(Rc::new(to));
        Some(back)
    }
    /// Ganti seluruh isinya. Slide yang terbuka dan yang dipilih dilepas kalau sudah tidak ada.
    pub fn put(&self, to: Rc<File>) {
        let at = self.at.get_untracked();
        if to.deck.slides.iter().all(|s| s.id != at) {
            // Slide yang hilang digantikan tetangganya.
            let i = self.now.with_untracked(|f| f.deck.slides.iter().position(|s| s.id == at)).unwrap_or(0);
            self.at.set(to.deck.slides.get(i.min(to.deck.slides.len().saturating_sub(1))).map(|s| s.id.clone()).unwrap_or_default());
        }
        self.now.set(to);
        // Tulisan yang sedang diketik bisa ikut terhapus bersama slidenya.
        if self.typing.with_untracked(|t| t.as_ref().is_some_and(|t| self.find(&t.id).is_none())) {
            self.typing.set(None);
        }
        self.sel.update(|l| {
            let left: Vec<String> = l.iter().filter(|id| self.find(id).is_some()).cloned().collect();
            if left.len() != l.len() {
                *l = Rc::new(left);
            }
        });
    }
    pub fn spot(&self) -> usize {
        let at = self.at.get_untracked();
        self.now.with_untracked(|f| f.deck.slides.iter().position(|s| s.id == at)).unwrap_or(0)
    }
    /// Buka satu slide.
    pub fn go(&self, id: &str) {
        self.finish();
        batch(|| {
            self.sel.set(Rc::default());
            self.at.set(id.into());
        });
        self.sh.stay().borrow_mut().tab = Some(id.into());
    }
    pub fn step(&self, by: isize) {
        let i = self.spot().saturating_add_signed(by);
        if let Some(id) = self.now.with_untracked(|f| f.deck.slides.get(i).map(|s| s.id.clone())) {
            self.go(&id);
        }
    }
    pub fn find(&self, id: &str) -> Option<(From, El)> {
        let at = self.at.get_untracked();
        self.now.with_untracked(|f| {
            let own = f.deck.slides.iter().find(|s| s.id == at).and_then(|s| s.els.iter().find(|e| e.id == id)).map(|e| (From::Slide, e.clone()));
            own.or_else(|| f.deck.every.iter().find(|e| e.id == id).map(|e| (From::Every, e.clone())))
        })
    }
    /// Sama seperti `find`, tapi ikut berubah bersama isinya.
    pub fn find_now(&self, id: &str) -> Option<(From, El)> {
        let own = self.here.with(|s| s.els.iter().find(|e| e.id == id).map(|e| (From::Slide, e.clone())));
        own.or_else(|| self.every.with(|l| l.iter().find(|e| e.id == id).map(|e| (From::Every, e.clone()))))
    }
    pub fn pick(&self, ids: Vec<String>) {
        if self.sel.with_untracked(|s| **s != ids) {
            self.sel.set(Rc::new(ids));
        }
    }
    /// Pilih elemen di slide ini, kalau slidenya masih terbuka.
    pub fn pick_on(&self, at: &str, ids: Vec<String>) {
        if self.at.with_untracked(|a| a == at) {
            self.pick(ids);
        }
    }
    /// Satu-satunya elemen yang dipilih.
    pub fn one(&self) -> Option<String> {
        self.sel.with(|s| if let [one] = &s[..] { Some(one.clone()) } else { None })
    }
    /// Ubah elemen-elemen ini di slide yang terbuka, atau di yang tampil di semua slide.
    pub fn change(&self, tag: &str, ids: &[String], f: impl Fn(&mut El)) {
        let at = self.at.get_untracked();
        let (dress, live) = (self.dress.get_untracked(), self.here.get_untracked().picked.clone());
        // Yang sedang diketik orang lain dibiarkan.
        let ids: Vec<&String> = ids.iter().filter(|id| self.held(id).is_none()).collect();
        self.edit(tag, |d| {
            let own = d.slides.iter_mut().filter(|s| s.id == at).flat_map(|s| &mut s.els);
            for e in own.chain(&mut d.every).filter(|e| ids.contains(&&e.id)) {
                let was = e.kit.then(|| e.clone());
                f(e);
                if was.is_some_and(|w| w != *e) {
                    e.mine = true;
                }
                self.fit(e, &dress, &live);
            }
        });
    }
    pub fn change_sel(&self, tag: &str, f: impl Fn(&mut El)) {
        let ids = self.sel.get_untracked();
        self.change(&if tag.is_empty() { String::new() } else { format!("{tag} {}", ids.join(" ")) }, &ids, f);
    }
    /// Geser yang dipilih dengan tombol panah.
    pub fn nudge(&self, x: f64, y: f64) {
        self.change_sel(&nudged(nsh_core::time::unix_ms()), |e| (e.x, e.y) = (e.x + x, e.y + y));
    }
    /// Tinggi tulisan buatan sendiri mengikuti isinya.
    fn fit(&self, e: &mut El, d: &Dress, picked: &Picked) {
        if e.t == T::Text && e.hint.is_empty() {
            let said = untracked(|| told(&e.runs, |l| self.tell(l, picked)));
            e.h = lay(e, &said, &d.theme).tall.ceil();
        }
    }
    pub fn change_slide(&self, tag: &str, f: impl FnOnce(&mut Slide)) {
        let at = self.at.get_untracked();
        self.edit(&if tag.is_empty() { String::new() } else { format!("{tag} {at}") }, |d| if let Some(s) = d.slides.iter_mut().find(|s| s.id == at) {
            f(s);
        });
    }
    /// Taruh elemen baru di slide yang terbuka, lalu pilih.
    pub fn add(&self, all: Vec<El>) {
        self.add_to(&self.at.get_untracked(), all);
    }
    /// Tambahkan ke slide ini, walau yang terbuka sudah slide lain. Yang slidenya sudah dihapus tidak jadi ditambahkan.
    pub fn add_to(&self, at: &str, all: Vec<El>) {
        self.finish();
        let (dress, slide) = (self.dress.get_untracked(), self.now.with_untracked(|f| f.deck.slides.iter().find(|s| s.id == at).map(|s| s.picked.clone())));
        let Some(picked) = slide else { return };
        let mut ids = Vec::new();
        self.edit("", |d| {
            let mut new: Vec<El> = all.into_iter().map(|e| {
                let mut e = El { id: d.next(), ..e };
                self.fit(&mut e, &dress, &picked);
                e
            }).collect();
            d.regroup(&mut new);
            ids = new.iter().map(|e| e.id.clone()).collect();
            if let Some(s) = d.slides.iter_mut().find(|s| s.id == at) {
                s.els.extend(new);
            }
        });
        self.pick_on(at, ids);
    }
    pub fn remove(&self) {
        let (ids, at) = (self.sel.get_untracked(), self.at.get_untracked());
        if ids.is_empty() {
            return;
        }
        if let Some(p) = ids.iter().find_map(|id| self.held(id)) {
            return self.say_held(&p);
        }
        self.typing.set(None);
        self.edit("", |d| {
            for s in d.slides.iter_mut().filter(|s| s.id == at) {
                s.els.retain(|e| !ids.contains(&e.id));
            }
            d.every.retain(|e| !ids.contains(&e.id));
        });
        self.pick(Vec::new());
    }
    /// Semua yang dipilih, dari yang paling bawah. Yang tampil di semua slide di belakang.
    pub fn chosen(&self) -> Vec<El> {
        let ids = self.sel.get_untracked();
        let mut all: Vec<El> = self.here.with_untracked(|s| s.els.clone());
        all.extend(self.every.with_untracked(|e| (**e).clone()));
        all.retain(|e| ids.contains(&e.id));
        all
    }
    pub fn twin(&self) {
        let all = self.chosen();
        if !all.is_empty() {
            self.add(all.into_iter().map(|e| {
                let (x, y) = ((e.x + 16.0).min(W - 24.0), (e.y + 16.0).min(H - 24.0));
                e.twin(x, y)
            }).collect());
        }
    }
    /// Elemen-elemen ini beserta semua yang sekelompok.
    pub fn whole(&self, ids: &[String]) -> Vec<String> {
        self.here.with_untracked(|h| {
            let mut out: Vec<String> = Vec::new();
            for id in ids.iter().flat_map(|id| mates(&h.els, id)) {
                if !out.contains(&id) {
                    out.push(id);
                }
            }
            out
        })
    }
    /// Jadikan yang dipilih satu kelompok. Yang tampil di semua slide tidak bisa ikut.
    pub fn group(&self) {
        let (ids, at) = (self.sel.get_untracked(), self.at.get_untracked());
        if !untracked(|| self.ties()).0 {
            return;
        }
        self.edit("", |d| {
            let name = d.next();
            if let Some(s) = d.slides.iter_mut().find(|s| s.id == at) {
                bundle(&mut s.els, &ids, &name);
                // Bagian jenis slide yang dikelompokkan sendiri ikut tetap ada saat jenisnya diganti.
                s.els.iter_mut().filter(|e| e.kit && ids.contains(&e.id)).for_each(|e| e.mine = true);
            }
        });
    }
    /// Lepas semua kelompok yang dipilih.
    pub fn ungroup(&self) {
        if untracked(|| self.ties()).1 {
            let ids = self.whole(&self.sel.get_untracked());
            let at = self.at.get_untracked();
            self.edit("", |d| for e in d.slides.iter_mut().filter(|s| s.id == at).flat_map(|s| &mut s.els).filter(|e| ids.contains(&e.id)) {
                e.g.clear();
            });
        }
    }
    /// Apakah yang dipilih bisa dikelompokkan, dan apakah ada kelompok yang bisa dilepas.
    pub fn ties(&self) -> (bool, bool) {
        let ids = self.sel.get();
        self.here.with(|h| {
            let mine: Vec<&El> = h.els.iter().filter(|e| ids.contains(&e.id)).collect();
            let tied = |e: &&El| mates(&h.els, &e.id).len() > 1;
            let one = mine.first().is_some_and(|f| tied(f) && mine.iter().all(|e| e.g == f.g) && mates(&h.els, &f.id).len() == mine.len());
            (ids.len() > 1 && mine.len() == ids.len() && !one, mine.iter().any(tied))
        })
    }
    /// Pindahkan yang dipilih ke letak yang dihitung dari semuanya sekaligus.
    pub fn arrange(&self, f: impl Fn(&[El]) -> Vec<crate::deck::Put>) {
        let to = f(&self.chosen());
        let ids: Vec<String> = to.iter().map(|p| p.0.clone()).collect();
        self.change("", &ids, |e| if let Some(p) = to.iter().find(|p| p.0 == e.id) {
            (e.x, e.y) = (p.1, p.2);
        });
    }
    /// Pindahkan yang dipilih ke paling depan atau paling belakang.
    pub fn stack(&self, front: bool) {
        let (ids, at) = (self.sel.get_untracked(), self.at.get_untracked());
        let turn = |l: &mut Vec<El>| {
            let (mine, rest): (Vec<El>, Vec<El>) = l.drain(..).partition(|e| ids.contains(&e.id));
            l.extend(if front { rest.into_iter().chain(mine).collect::<Vec<_>>() } else { mine.into_iter().chain(rest).collect() });
        };
        self.edit("", |d| {
            for e in d.every.iter_mut().filter(|e| ids.contains(&e.id)) {
                e.under = !front;
            }
            turn(&mut d.every);
            if let Some(s) = d.slides.iter_mut().find(|s| s.id == at) {
                turn(&mut s.els);
            }
        });
    }
    /// Naikkan atau turunkan yang dipilih satu tingkat.
    pub fn shift(&self, up: bool) {
        let (ids, at) = (self.sel.get_untracked(), self.at.get_untracked());
        self.edit("", |d| {
            if d.every.iter().any(|e| ids.contains(&e.id)) {
                nudge_order(&mut d.every, &ids, up, true);
            }
            if let Some(s) = d.slides.iter_mut().find(|s| s.id == at) {
                nudge_order(&mut s.els, &ids, up, false);
            }
        });
    }
    /// Elemen sesudah atau sebelum yang dipilih, dari yang paling bawah. Kosong di ujungnya.
    pub fn beside(&self, by: isize) -> Option<String> {
        let ids = self.sel.get();
        self.here.with(|h| {
            let on = |e: &El| ids.contains(&e.id);
            let i = match by {
                1.. => h.els.iter().rposition(on).map_or(0, |i| i + 1),
                _ => h.els.iter().position(on).unwrap_or(h.els.len()).checked_sub(1)?,
            };
            h.els.get(i).map(|e| e.id.clone())
        })
    }
    /// Kotak yang mengelilingi semua yang dipilih.
    pub fn frame(&self) -> Option<Rect> {
        let ids = self.sel.get();
        let (here, every) = (self.here.get(), self.every.get());
        around(here.els.iter().chain(every.iter()).filter(|e| ids.contains(&e.id)))
    }

    // Mengetik

    pub fn start(&self, id: &str) {
        let Some((_, e)) = self.find(id).filter(|x| x.1.t == T::Text) else { return };
        if self.typing.with_untracked(|t| t.as_ref().is_some_and(|t| t.id == id)) {
            return;
        }
        self.finish();
        if let Some(p) = self.held(id) {
            return self.say_held(&p);
        }
        let picked = self.here.get_untracked().picked.clone();
        let said = if e.ph { Told::default() } else { untracked(|| told(&e.runs, |l| self.tell(l, &picked))) };
        let at = self.caret.get_untracked().filter(|c| c.0 == id).map_or(usize::MAX, |c| c.1 as usize);
        let quill = Quill::new(&said, &e.li, at, (e.b >= 600 && !e.f, e.f));
        batch(|| {
            self.pick(vec![id.into()]);
            self.typed.set(Rc::new(quill.read()));
            self.mood.set(quill.mood());
            self.typing.set(Some(Typing { id: id.into(), was: e.runs, quill, tag: stroke() }));
        });
    }
    /// Selesai mengetik. Tulisan bawaan yang dikosongkan kembali jadi tempat kosong, dan buatan sendiri yang kosong dihapus.
    pub fn finish(&self) {
        self.settle(false);
    }
    /// keep: tulisan yang kosong dibiarkan, karena akan langsung diisi.
    fn settle(&self, keep: bool) {
        let Some(t) = self.typing.get_untracked() else { return };
        let (said, pars) = (*self.typed.get_untracked()).clone();
        let text = &said.s;
        self.typing.set(None);
        let Some((_, e)) = self.find(&t.id) else { return };
        if text.is_empty() && e.hint.is_empty() && !keep {
            let sel = self.sel.get_untracked();
            self.pick(vec![t.id.clone()]);
            self.remove();
            if **sel != [t.id] {
                self.pick(sel.to_vec());
            }
            return;
        }
        let picked = self.here.get_untracked().picked.clone();
        self.write(&t, &e, &picked, &said, &pars);
    }
    /// Pasang yang sudah diketik sampai sekarang, dan tetap mengetik.
    pub fn draft(&self) {
        let Some(t) = self.typing.get_untracked() else { return };
        let Some((_, e)) = self.find(&t.id) else { return };
        let now = self.typed.get_untracked();
        self.write(&t, &e, &self.here.get_untracked().picked.clone(), &now.0, &now.1);
    }
    /// Pasang tulisan yang diketik. Yang isinya kembali seperti semula tidak jadi langkah baru.
    fn write(&self, t: &Typing, e: &El, picked: &Picked, said: &Told, pars: &[Par]) {
        let same = untracked(|| told(&t.was, |l| self.tell(l, picked))).same(said);
        let runs = if same { t.was.clone() } else { untracked(|| tint(split(&t.was, |l| self.tell(l, picked), &said.s), said)) };
        let blank = said.s.is_empty();
        if (e.ph, &e.runs, &trim(e.li.clone())[..]) != (blank, &runs, pars) {
            self.change(&t.tag, std::slice::from_ref(&t.id), |e| (e.ph, e.runs, e.li) = (blank, runs.clone(), pars.to_vec()));
        }
    }
    /// Isi tulisan yang sedang diketik berubah, atau kursornya berpindah.
    pub fn heard(&self) {
        let Some(t) = self.typing.get_untracked() else { return };
        batch(|| {
            let now = t.quill.read();
            if self.typed.with_untracked(|x| **x != now) {
                self.typed.set(Rc::new(now));
            }
            let mood = t.quill.mood();
            if self.mood.with_untracked(|m| *m != mood) {
                self.mood.set(mood);
            }
            self.caret.set(Some((t.id.clone(), t.quill.caret())));
        });
    }
    /// Tulisan yang sedang diketik, kalau yang diubah hanya bagian yang ditandai. Yang masih kosong diubah seluruhnya.
    fn part(&self) -> Option<Quill> {
        self.typing.get_untracked().filter(|_| self.mood.with_untracked(|m| !m.blank)).map(|t| t.quill)
    }
    fn words(&self) -> Vec<String> {
        self.chosen().into_iter().filter(|e| e.t == T::Text).map(|e| e.id).collect()
    }
    /// Ubah gaya yang ditandai saat mengetik, atau seluruh tulisan yang dipilih. tag: langkah yang menyatu, misalnya selama warnanya digeser.
    pub fn wear(&self, tag: &str, w: &Wear) {
        if let Some(q) = self.part() {
            q.wear(w, false);
            // Kotak isian warna tetap memegang kursornya.
            if tag.is_empty() {
                q.pad.focus();
            }
            return;
        }
        let ids = self.words();
        self.change(&if tag.is_empty() { String::new() } else { format!("{tag} {}", ids.join(" ")) }, &ids, |e| {
            match w {
                Wear::Bold(_) if e.f => return,
                Wear::Bold(on) => e.b = if *on { 700 } else { 0 },
                Wear::Color(c) => e.c = c.clone(),
                _ => {}
            }
            let (base, all) = (e.b >= 600, w.clone());
            e.wear(|l| match &all {
                Wear::Color(_) => l.c.clear(),
                all => all.on(l, base),
            });
        });
        self.resume(w);
    }
    /// Setelah seluruh tulisannya diubah, yang diketik berikutnya ikut.
    fn resume(&self, w: &Wear) {
        let Some(t) = self.typing.get_untracked() else { return };
        match w {
            Wear::Bold(on) => t.quill.rebase(*on),
            Wear::Color(_) => {}
            _ => t.quill.wear(w, false),
        }
        t.quill.pad.focus();
    }
    /// Ubah tanda paragraf yang ditandai saat mengetik, atau semua paragraf yang dipilih.
    pub fn mark(&self, f: impl Fn(Par) -> Par) {
        if let Some(t) = self.typing.get_untracked() {
            t.quill.mark(f);
            t.quill.pad.focus();
        } else {
            self.change("", &self.words(), |e| e.mark(&f));
        }
    }
    /// Pasang angka yang mengikuti data di dalam tulisan yang dipilih, di tempat kursor terakhirnya.
    pub fn insert(&self, id: &str, live: Link, s: String) {
        self.settle(true);
        let Some((_, e)) = self.find(id) else { return };
        let picked = self.here.get_untracked().picked.clone();
        let at = self.caret.get_untracked().filter(|c| c.0 == id).map(|c| c.1);
        let runs = if e.ph { Vec::new() } else { e.runs.clone() };
        let runs = untracked(|| place(&runs, |l| self.tell(l, &picked), at, Run::live(live, s)));
        self.change("", &[id.to_string()], |e| e.fill(runs.clone()));
    }

    // Slidenya

    pub fn insert_slides(&self, make: impl FnOnce(&mut Deck) -> Vec<Slide>) {
        self.finish();
        let i = self.spot() + 1;
        let mut to = None;
        self.edit("", |d| {
            let new = make(d);
            to = new.first().map(|s| s.id.clone());
            let i = i.min(d.slides.len());
            d.slides.splice(i..i, new);
        });
        if let Some(id) = to {
            self.go(&id);
        }
    }
    pub fn new_slide(&self, k: &Kind) {
        self.insert_slides(|d| vec![d.slide(k)]);
    }
    pub fn turn_into(&self, k: &Kind) {
        self.finish();
        let at = self.at.get_untracked();
        if let Some(p) = self.busy_on(&at) {
            return self.say_held(&p);
        }
        self.edit("", |d| if let Some(i) = d.slides.iter().position(|s| s.id == at) {
            let was = d.slides[i].clone();
            d.slides[i] = d.change(&was, k);
        });
        self.pick(Vec::new());
    }
    pub fn split_table(&self, id: &str, rows: usize, count: usize) {
        self.finish();
        let at = self.at.get_untracked();
        if let Some(p) = self.busy_on(&at) {
            return self.say_held(&p);
        }
        self.edit("", |d| d.split_table(&at, id, rows, count));
    }
    pub fn copy_slide(&self, id: &str) {
        self.finish();
        let Some(s) = self.now.with_untracked(|f| f.deck.slides.iter().find(|s| s.id == id).cloned()) else { return };
        self.go(id);
        self.insert_slides(|d| vec![d.copy(&s)]);
    }
    pub fn drop_slide(&self, id: &str) {
        self.finish();
        let all: Vec<String> = self.now.with_untracked(|f| f.deck.slides.iter().map(|s| s.id.clone()).collect());
        let Some(i) = all.iter().position(|s| s == id).filter(|_| all.len() > 1) else { return };
        if let Some(p) = self.busy_on(id) {
            return self.say_held(&p);
        }
        batch(|| {
            if self.at.with_untracked(|at| at == id) {
                // Slide yang hilang digantikan tetangganya.
                self.go(&all[if i + 1 < all.len() { i + 1 } else { i - 1 }]);
            }
            self.edit("", |d| d.slides.retain(|s| s.id != id));
        });
    }
    /// Pindahkan satu slide sebelum slide di urutan `to`, dihitung sebelum dipindahkan.
    pub fn move_slide(&self, id: &str, to: usize) {
        self.finish();
        self.edit("", |d| if let Some(i) = d.slides.iter().position(|s| s.id == id) {
            let s = d.slides.remove(i);
            d.slides.insert(if to > i { to - 1 } else { to }.min(d.slides.len()), s);
        });
    }

    // Datanya

    pub fn card(&self, id: i64) -> Option<Rc<Card>> {
        self.cards.with(|c| c.get(&id).cloned().flatten())
    }
    /// Peek bisa dipasang dari halaman ini.
    pub fn feeds(&self) -> bool {
        !guest() || self.peeks.get()
    }
    /// Presentasinya bisa diekspor dari halaman ini.
    pub fn leaves(&self) -> bool {
        !guest() || self.exports.get()
    }
    /// Tempat kosong ini bisa diisi dari sini. Gambar selalu bisa.
    pub fn fills(&self, e: &El) -> bool {
        !guest() || e.want == "picture" || self.peeks.get()
    }
    /// Baca kartu yang belum pernah dipakai di presentasi ini.
    pub async fn learn(self, id: i64) -> Result<Rc<Card>, Fail> {
        if let Some(c) = untracked(|| self.card(id)) {
            return Ok(c);
        }
        let c: Rc<Card> = Rc::new(get(format!("/api/cards/{id}")).await?);
        let new = c.clone();
        self.cards.update(|all| _ = Rc::make_mut(all).insert(id, Some(new)));
        Ok(c)
    }
    fn body(&self, id: i64, picked: &Picked) -> Option<Value> {
        let card = self.card(id).filter(|c| !c.trashed)?;
        if guest() {
            // Tamu tidak mengenal kolomnya. Kuerinya disusun mesin dari nomor kartu dan filter slidenya.
            return Some(json!({ "card": id, "picked": picked }));
        }
        self.rules.with(|r| Some(asked(&as_tile(&card, id, r), &r.0, picked).0))
    }
    /// Filter slide ini yang tidak berpengaruh ke sebuah kartu.
    pub fn missed(&self, id: i64, picked: &Picked) -> Vec<String> {
        let Some(card) = self.card(id) else { return Vec::new() };
        if guest() {
            let on = |x: &&Value| picked.get(crate::bind::text(x, "id")).is_some_and(filled) && !x["on"].as_array().is_some_and(|l| l.contains(&id.into()));
            return self.filters.with(|all| all.iter().filter(on).map(|x| crate::bind::text(x, "name").to_string()).collect());
        }
        self.rules.with(|r| asked(&as_tile(&card, id, r), &r.0, picked).1)
    }
    /// Hasil kartu ini dengan filter slidenya.
    pub fn answer(&self, id: i64, picked: &Picked) -> Option<Answer> {
        let key = self.body(id, picked)?.to_string();
        self.pool.with(|p| p.get(&key).cloned())
    }
    /// Grafik sebuah kartu dengan tampilan ini. Yang sudah pernah dibuat dipakai lagi selama hasilnya sama.
    pub fn chart(&self, id: i64, picked: &Picked, over: &Value) -> Got {
        let Some(card) = self.card(id) else {
            return Got::Fail("This peek no longer exists.".into());
        };
        let Some(key) = self.body(id, picked).map(|b| b.to_string()) else {
            return Got::Fail(format!("\"{}\" is in the trash.", card.name));
        };
        let Some(a) = self.pool.with(|p| p.get(&key).cloned()) else { return Got::Wait };
        let Some(res) = a.res else {
            return a.error.map_or(Got::Wait, |e| Got::Fail(e.message));
        };
        let viz = viz_of(&card.viz, over);
        let none = Held::new();
        let hues = self.hues.get();
        let held = self.live().then(|| hues.get(&id.to_string()).unwrap_or(&none));
        let (made, name) = (self.made.get_untracked(), (key, format!("{viz}{held:?}")));
        let mark = Rc::as_ptr(&res) as usize;
        if let Some((_, c)) = made.borrow().get(&name).filter(|m| m.0 == mark) {
            return Got::Chart(c.clone());
        }
        let c = Rc::new(chart_with(res, &Card { viz, ..(*card).clone() }, &id.to_string(), held));
        if let Some(h) = held {
            self.dye(id, &c, h);
        }
        made.borrow_mut().insert(name, (mark, c.clone()));
        Got::Chart(c)
    }
    /// Tulisan sebuah angka yang mengikuti data.
    pub fn tell(&self, l: &Link, picked: &Picked) -> Option<String> {
        match self.chart(l.card, picked, &Value::Null) {
            Got::Chart(c) => tell(&c, l),
            _ => None,
        }
    }
    /// Tanda hasil yang dipakai sebuah slide. Gambarnya cukup dibuat lagi kalau tanda ini berubah.
    pub fn marks(&self, s: &Slide) -> Vec<(i64, usize, bool, Option<Held>)> {
        cards_of(s).into_iter().map(|c| {
            let a = self.answer(c, &s.picked).unwrap_or_default();
            (c, a.res.map_or(0, |r| Rc::as_ptr(&r) as usize), a.error.is_some() || self.card(c).is_none_or(|c| c.trashed), self.hues.with(|h| h.get(&c.to_string()).cloned()))
        }).collect()
    }
    pub fn draw(&self, s: &Slide, edit: bool, hide: Option<&str>) -> Sketch {
        let (dress, every) = (self.dress.get(), self.every.get());
        slide(s, &Stage { dress: &dress, every: &every, chart: &|e| e.card.map_or(Got::Wait, |c| self.chart(c, &s.picked, &e.viz)), live: &|l| self.tell(l, &s.picked), edit, hide })
    }
    /// Baca hasil semua kartu yang dipakai, dan baca lagi begitu ada yang berubah.
    pub fn watch(&self) {
        let me = *self;
        let wants = computed(move || me.now.with(|f| wanted(&f.deck, &me.at.get_untracked())));
        let ran = std::cell::Cell::new(self.tick.get_untracked());
        effect(move || {
            let (tick, wants) = (me.tick.get(), wants.get());
            me.cards.with(|_| ());
            me.rules.with(|_| ());
            let again = ran.replace(tick) != tick;
            untracked(|| me.ask(&wants, again));
        });
        self.sh.on_renewed(|_| true, move |r| {
            // Yang memakai berkas atau salinan yang baru diganti dibaca lagi.
            let stale: Vec<String> = me.pool.with_untracked(|p| p.iter().filter(|(_, a)| a.res.as_ref().is_some_and(|x| r.has(&x.copies))).map(|(k, _)| k.clone()).collect());
            if !stale.is_empty() {
                me.send(stale);
            }
        });
    }
    /// Presentasi yang sama, tetapi datanya dibaca dengan aturan filter lain.
    pub fn ruled(self, rules: Memo<Rc<Rules>>) -> Show {
        Show { rules, ..self }
    }
    /// Presentasi yang sama dengan rupa template lain.
    pub fn dressed(self, dress: Memo<Rc<Dress>>) -> Show {
        Show { dress, ..self }
    }
    /// Hasil kartu-kartu ini dibaca ulang, karena filternya disambungkan berbeda.
    pub fn reread(&self, cards: &[i64]) {
        if !cards.is_empty() {
            let all = untracked(|| self.now.with(|f| wanted(&f.deck, &self.at.get())));
            self.ask(&all.into_iter().filter(|w| cards.contains(&w.0)).collect::<Vec<_>>(), true);
        }
    }
    /// Baca hasil kartu-kartu ini juga, kalau belum.
    pub fn want(&self, wants: &[(i64, Picked)]) {
        self.ask(wants, false);
    }
    fn ask(&self, wants: &[(i64, Picked)], again: bool) {
        let mut keys: Vec<String> = Vec::new();
        for k in wants.iter().filter_map(|(c, picked)| Some(self.body(*c, picked)?.to_string())) {
            if !keys.contains(&k) && (again || self.pool.with_untracked(|p| !p.contains_key(&k))) {
                keys.push(k);
            }
        }
        if !keys.is_empty() {
            self.send(keys);
        }
    }
    /// Jalankan permintaan-permintaan ini. Hasil terakhirnya tampil dulu selama menunggu.
    fn send(&self, keys: Vec<String>) {
        let me = *self;
        let mut turns = Vec::new();
        self.pool.update(|p| {
            let p = Rc::make_mut(p);
            for k in &keys {
                let a = p.entry(k.clone()).or_default();
                (a.busy, a.turn) = (true, a.turn + 1);
                turns.push((k.clone(), a.turn, a.res.is_none()));
            }
        });
        let land = move |k: &str, turn: u32, f: &dyn Fn(&mut Answer)| me.pool.update(|p| if let Some(a) = Rc::make_mut(p).get_mut(k).filter(|a| a.turn == turn) {
            f(a);
        });
        for (k, turn, _) in turns.clone() {
            self.home.run(|| spawn(async move {
                let got = run(serde_json::from_str(&k).unwrap_or_default()).await;
                let got = got.map(Rc::new);
                batch(|| {
                    land(&k, turn, &|a| {
                        a.busy = false;
                        match &got {
                            Ok(r) => (a.res, a.at, a.error) = (Some(r.clone()), None, None),
                            Err(e) => a.error = Some(e.clone()),
                        }
                    });
                    if untracked(|| !me.state().0 && !me.stale()) {
                        me.read.set(Some(nsh_core::time::unix_ms()));
                    }
                });
            }));
        }
        let fresh: Vec<(String, u32)> = turns.into_iter().filter(|t| t.2).map(|t| (t.0, t.1)).collect();
        if fresh.is_empty() {
            return;
        }
        self.home.run(|| spawn(async move {
            let got = last(fresh.iter().map(|(k, _)| serde_json::from_str(k).unwrap_or_default()).collect()).await;
            for ((k, turn), had) in fresh.into_iter().zip(got) {
                if let Some(Last { res, at }) = had {
                    let res = Rc::new(res);
                    land(&k, turn, &|a| if a.res.is_none() {
                        (a.res, a.at) = (Some(res.clone()), Some(at.clone()));
                    });
                }
            }
        }));
    }
    /// Sedang membaca, waktu tertua dari hasil yang masih lama, dan galat pertamanya.
    pub fn state(&self) -> (bool, Option<String>, Option<Fail>) {
        let all: Vec<Answer> = self.now.with(|f| wanted(&f.deck, "")).iter().filter_map(|(c, p)| self.answer(*c, p)).collect();
        (all.iter().any(|a| a.busy), all.iter().filter_map(|a| a.at.clone()).min(), all.iter().filter(|a| !a.busy).find_map(|a| a.error.clone()))
    }
    /// Ada hasil lama yang masih tampil karena datanya gagal dibaca lagi.
    pub fn stale(&self) -> bool {
        self.now.with(|f| wanted(&f.deck, "")).iter().filter_map(|(c, p)| self.answer(*c, p)).any(|a| !a.busy && a.error.is_some() && a.res.is_some())
    }
    pub async fn book_for(self, ask: &Value) -> Result<(), Fail> {
        let db = db_of(ask);
        let had = self.books.with_untracked(|b| b.get(&db).cloned());
        let got = book_of(had.clone(), ask).await?;
        if !had.is_some_and(|h| Rc::ptr_eq(&h, &got)) {
            self.books.update(|b| _ = Rc::make_mut(b).insert(db, got));
        }
        Ok(())
    }
    /// Baca isi database semua kartu yang dipakai di slide ini. Hasilnya ditaruh di `done`: masih dibaca, selesai, atau galatnya.
    pub fn read_books(&self, done: Signal<Option<Result<(), Fail>>>) {
        let me = *self;
        let asks: Vec<Value> = untracked(|| cards_of(&self.here.get()).into_iter().filter_map(|c| self.card(c)).map(|c| c.ask.clone()).collect());
        self.home.run(|| spawn(async move {
            let mut out = Ok(());
            for ask in asks {
                if let Err(e) = me.book_for(&ask).await {
                    out = Err(e);
                }
            }
            // Kotaknya bisa sudah ditutup.
            _ = done.try_set(Some(out));
        }));
    }
    /// Hubungkan semua filter ke kolom sebuah kartu, kalau belum.
    pub async fn wire(self, id: i64) {
        let params = self.now.with_untracked(|f| f.deck.params.clone());
        let Some(card) = untracked(|| self.card(id)).filter(|_| !params.is_empty()) else { return };
        if self.book_for(&card.ask).await.is_err() {
            return;
        }
        let Some(book) = self.books.with_untracked(|b| b.get(&db_of(&card.ask)).cloned()) else { return };
        let had = self.now.with_untracked(|f| f.deck.maps.get(&id.to_string()).cloned()).unwrap_or(json!({}));
        let mut maps = had.clone();
        for x in &params {
            let name = x["id"].as_str().unwrap_or_default();
            if maps[name].is_null() && let Some(m) = guess(x, &card, &book) {
                maps[name] = m;
            }
        }
        if maps != had {
            // Menyambung filter bukan suntingan pengguna, jadi tidak jadi langkah yang bisa diurungkan.
            let mut to = (*self.now.get_untracked()).clone();
            to.deck.maps.insert(id.to_string(), maps);
            self.now.set(Rc::new(to));
        }
    }

    // Menyimpan

    pub fn packed(&self, f: &File) -> Value {
        let mut deck = f.deck.clone();
        // Salinan templatenya ikut disimpan, supaya slidenya tidak berubah kalau templatenya dihapus.
        deck.look = match &deck.template {
            Worn::Own(id) => self.own.with_untracked(|o| o.iter().find(|t| t.id == *id).map(|t| t.body.clone())).or(deck.look),
            Worn::Tilik(_) => None,
        };
        // Angka terakhirnya ikut dicatat, untuk ditampilkan selama datanya belum terbaca.
        for x in &mut deck.slides {
            let picked = x.picked.clone();
            for r in x.els.iter_mut().flat_map(|e| &mut e.runs) {
                if let Run::Live { live, s, .. } = r && let Some(t) = untracked(|| self.tell(live, &picked)) {
                    *s = t;
                }
            }
        }
        // Kolom filter untuk kartu yang sudah tidak dipakai ikut dibuang.
        let used = deck.cards();
        deck.maps.retain(|k, _| used.iter().any(|c| c.to_string() == *k));
        json!({ "name": f.name, "description": f.about, "folder_id": f.folder, "body": deck })
    }
    pub fn item(&self) -> Option<Item> {
        let id = self.id?;
        self.sh.library.with_untracked(|l| l.iter().flat_map(|l| l.iter()).find(|x| x.kind == "deck" && x.id == id).cloned())
    }
    pub fn save(&self) {
        self.finish();
        let me = *self;
        if self.busy.get_untracked() {
            return;
        }
        if self.id.is_some() {
            if self.old.with_untracked(Option::is_some) {
                return self.restore();
            }
            self.push();
            return self.sh.toast("Tilik saves every change right away.", false, None);
        }
        let f = self.now.get_untracked();
        // Judul sampulnya diusulkan sebagai nama.
        let name = if f.name.is_empty() { f.deck.slides.first().map(heading).unwrap_or_default() } else { f.name.clone() };
        save_form(self.sh, "Save slides", Meta { what: "presentation", name, about: f.about.clone(), folder: f.folder.map(Some), keep: None }, move |m, _| me.create(m));
    }
    /// Simpan presentasi baru. meta: nama, keterangan, dan foldernya.
    fn create(&self, m: Value) {
        let me = *self;
        let f = self.now.get_untracked();
        let f = File { name: m["name"].as_str().unwrap_or_default().into(), about: m["description"].as_str().map(String::from), folder: m["folder_id"].as_i64(), deck: f.deck.clone() };
        self.busy.set(true);
        work(async move {
            let got = post::<Value>("/api/decks", me.packed(&f)).await;
            let here = me.home.is_live();
            if here {
                me.busy.set(false);
            }
            let id = match got {
                Ok(v) => v["id"].as_i64().unwrap_or(0),
                Err(e) => return me.sh.failed(&e),
            };
            me.sh.load_library();
            if !here {
                return;
            }
            let at = me.at.get_untracked();
            batch(|| {
                me.sh.swap(Page::Slides(id));
                // Slide yang terbuka tetap terbuka.
                me.sh.stay().borrow_mut().tab = Some(at);
            });
            me.sh.toast("Slides saved. From now on Tilik saves every change right away.", false, None);
        });
    }
    /// Ganti nama, keterangan, dan folder presentasi yang sudah tersimpan.
    pub fn describe(&self, m: &Value) {
        self.edit_file("", |f| (f.name, f.about) = (m["name"].as_str().unwrap_or_default().into(), m["description"].as_str().map(String::from)));
        let (sh, folder) = (self.sh, m["folder_id"].as_i64());
        sh.dialog.set(None);
        if let Some(x) = self.item().filter(|x| x.folder_id != folder) {
            work(async move {
                match put(format!("/api/library/deck/{}", x.id), json!({ "folder_id": folder })).await {
                    Ok(_) => sh.load_library(),
                    Err(e) => sh.failed(&e),
                }
            });
        }
    }
    /// Lihat satu versi lama.
    pub fn visit(&self, v: &Value) {
        self.finish();
        self.push();
        let was = self.now.get_untracked();
        let mut f = File { folder: was.folder, ..File::read(v) };
        (f.deck.mark, f.deck.seq) = (was.deck.mark.clone(), was.deck.seq);
        let f = Rc::new(f);
        let cards: Vec<Card> = serde_json::from_value(v["cards"].clone()).unwrap_or_default();
        batch(|| {
            self.cards.update(|all| {
                let all = Rc::make_mut(all);
                for c in f.deck.cards() {
                    all.entry(c).or_default();
                }
                all.extend(cards.into_iter().filter_map(|c| Some((c.id?, Some(Rc::new(c))))));
            });
            self.old.set(Some(Rc::new(Old { at: v["at"].as_str().unwrap_or_default().into(), seen: f.clone() })));
            self.sel.set(Rc::default());
            self.past.set(Vec::new());
            self.next.set(Vec::new());
            self.put(f);
        });
        self.sh.dialog.set(None);
    }
    /// Tinggalkan versi lama yang sedang dilihat.
    pub fn leave_old(&self) {
        if self.old.with_untracked(Option::is_none) {
            return;
        }
        batch(|| {
            self.old.set(None);
            self.past.set(Vec::new());
            self.next.set(Vec::new());
            self.put(self.saved.get_untracked());
        });
    }
    /// Semua yang tampil di slide yang terbuka, untuk mencari apa yang ditunjuk.
    pub fn hit(&self, x: f64, y: f64) -> Option<(From, El)> {
        let (dress, every, here) = (self.dress.get_untracked(), self.every.get_untracked(), self.here.get_untracked());
        let all = layers(&dress, &every, &here);
        crate::stage::at(&all, x, y).map(|l| (l.from, l.el.clone()))
    }
}

/// Selipkan satu bagian ke dalam tulisan. at: letaknya dalam satuan UTF-16, kosong berarti di ujung.
fn place(runs: &[Run], live: impl Fn(&Link) -> Option<String>, at: Option<u32>, new: Run) -> Vec<Run> {
    let Some(mut left) = at.map(|a| a as usize) else {
        let mut out = runs.to_vec();
        // Angka tidak boleh menempel ke kata sebelumnya.
        if let Some(Run::Word(w) | Run::Part { w, .. }) = out.last_mut() && !w.ends_with(char::is_whitespace) {
            w.push(' ');
        }
        out.push(new);
        return out;
    };
    let (mut out, mut new) = (Vec::new(), Some(new));
    for r in runs {
        let shown = match r {
            Run::Live { live: l, s, .. } => live(l).unwrap_or_else(|| s.clone()),
            word => word.text().into(),
        };
        let long = shown.encode_utf16().count();
        if new.is_some() && left <= long {
            // Angkanya memakai gaya tulisan di sekitarnya.
            let new = new.take().map(|n| n.dressed(r.look()));
            if let Run::Live { .. } = r {
                // Di dalam angka lain: taruh sesudahnya, kecuali kursornya tepat di depannya.
                let both = [Some(r.clone()), new];
                if left == 0 { out.extend(both.into_iter().rev().flatten()) } else { out.extend(both.into_iter().flatten()) }
            } else {
                let mut units = 0;
                let cut = shown.char_indices().find(|(_, c)| {
                    let here = units >= left;
                    units += c.len_utf16();
                    here
                }).map_or(shown.len(), |(i, _)| i);
                let part = |s: &str| (!s.is_empty()).then(|| Run::part(s, r.look()));
                out.extend([part(&shown[..cut]), new, part(&shown[cut..])].into_iter().flatten());
            }
        } else {
            out.push(r.clone());
        }
        left = left.saturating_sub(long);
    }
    out.extend(new);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deck::Flair;

    #[test]
    fn a_number_lands_where_the_caret_was() {
        let live = |card: i64| Run::live(Link { card, ..Link::default() }, "12");
        let none = |_: &Link| None;
        let runs = [Run::word("Caf\u{e9} \u{1f600} sold"), live(1)];
        assert_eq!(place(&runs, none, Some(8), live(2)), [Run::word("Caf\u{e9} \u{1f600} "), live(2), Run::word("sold"), live(1)]);
        assert_eq!(place(&runs, none, Some(0), live(2))[0], live(2));
        assert_eq!(place(&runs, none, Some(14), live(2))[1..], [live(1), live(2)]);
        assert_eq!(place(&runs, none, Some(99), live(2))[1..], [live(1), live(2)]);
        assert_eq!(place(&[Run::word("Sold")], none, None, live(2)), [Run::word("Sold "), live(2)]);
        assert_eq!(place(&[], none, Some(0), live(2)), [live(2)]);
        // Di tengah kata yang bergaya, angkanya ikut bergaya.
        let red = Flair { c: "#ff0000".into(), ..Flair::default() };
        assert_eq!(place(&[Run::part("Sold", red.clone())], none, Some(2), live(2)), [Run::part("So", red.clone()), live(2).dressed(red.clone()), Run::part("ld", red)]);
    }

    #[test]
    fn a_pause_between_arrow_keys_starts_a_new_step() {
        let one = nudged(5000.0);
        assert_eq!(nudged(5400.0), one);
        assert_eq!(nudged(6300.0), one);
        let two = nudged(7400.0);
        assert_ne!(two, one);
        // Jam yang mundur tidak menyatukan semuanya.
        assert_ne!(nudged(100.0), two);
    }

    #[test]
    fn each_question_is_asked_once_per_filter() {
        let el = |card: i64| El { t: T::Chart, card: Some(card), ..El::default() };
        let picked = Picked::from([("city".to_string(), json!({ "op": "=", "args": ["Bali"] }))]);
        let s = |id: &str, cards: &[i64], picked: &Picked| Slide { id: id.into(), els: cards.iter().map(|c| el(*c)).collect(), picked: picked.clone(), ..Slide::default() };
        let d = Deck { slides: vec![s("a", &[1, 2], &Picked::new()), s("b", &[2, 1], &Picked::new()), s("c", &[1], &picked)], ..Deck::default() };
        assert_eq!(wanted(&d, "c"), [(1, picked), (1, Picked::new()), (2, Picked::new())]);
    }

    #[test]
    fn a_goal_from_another_peek_is_read_for_every_kind_of_chart() {
        let card = Card { viz: json!({ "type": "table", "goal": { "card": 7, "col": "n" } }), ..Card::default() };
        let r: Rules = Rules::default();
        assert_eq!(asked(&as_tile(&card, 1, &r), &r.0, &Picked::new()).0["goal"], json!({ "card": 7, "col": "n" }));
    }

    #[test]
    fn a_slide_changes_only_what_it_says_about_a_chart() {
        let v = viz_of(&json!({ "type": "bar", "spot": true }), &json!({ "type": "line", "lines": false }));
        assert_eq!(v, json!({ "type": "line", "spot": true, "head": false, "lines": false }));
        assert_eq!(viz_of(&Value::Null, &Value::Null), json!({ "head": false }));
    }
}
