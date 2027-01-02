//! Halaman dashboard: melihat, menyaring, dan menyimpan. Isi kotaknya di tile.rs, dan alat menyusunnya di edit.rs.
use crate::app::{Page, Shell, slim};
use crate::ask::{book_of, db_of, old_bar};
use crate::data::{Board, Card, Fail, Item, Picked, Res, Tile, asked, filled, get, last, post, put, run};
use crate::edit::{gear, tabs, toolbar};
use crate::files::aged;
use crate::filter::load_values;
use crate::format::{ago, count};
use crate::frame::guest;
use crate::grid::{GAP, COLS, NARROW, ROW, Spot, drag, nudge, place};
use crate::hunt::{link, tap};
use crate::look::*;
use crate::model::{Chart, chart};
use crate::over::{Row, choice, groups, item, nest, risky};
use crate::query::{Pick, both, cond_text};
use crate::saves::{Meta, history, save_form, work};
use crate::tabs::{join, split};
use crate::shot;
use crate::sketch::Sketch;
use crate::soft::*;
use crate::tile::{Seen, grab, tile};
use crate::ui::*;
use crate::vars::{fill, is_set, param};
use crate::wire::{Books, Within, like, within};
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cell::{Cell as Slot, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

/// Jarak isi halaman dari tepi jendela.
const SIDE: f64 = 24.0;
const WIDEST: f64 = 1680.0;

#[derive(Clone, Default)]
pub struct State {
    pub busy: bool,
    pub chart: Option<Rc<Chart>>,
    /// Kapan hasil yang tampil dihitung, kalau bukan baru saja.
    pub at: Option<String>,
    pub error: Option<Fail>,
    pub missed: Vec<String>,
}
/// Satu kotak dan keadaannya. Disimpan di luar tampilannya, supaya memindahkan kotak tidak menjalankan kuerinya lagi.
#[derive(Clone)]
pub struct Cell {
    pub k: u32,
    pub tile: Signal<Rc<Tile>>,
    pub state: Signal<State>,
    pub seen: Seen,
    turn: Signal<u32>,
    /// Permintaan yang terakhir dijalankan, dan putaran penyegarannya.
    ran: Rc<RefCell<Option<(u32, Value)>>>,
}
impl PartialEq for Cell {
    fn eq(&self, o: &Cell) -> bool {
        self.k == o.k
    }
}
impl Cell {
    fn new(t: &Tile) -> Cell {
        Cell { k: t.k, tile: signal(Rc::new(t.clone())), state: signal_with(State { busy: t.card.is_some(), ..State::default() }, SignalEquals::Never), seen: Seen::new(), turn: signal(0), ran: Rc::default() }
    }
    /// Hitung lagi kartu ini.
    pub fn again(&self, b: &Bench) {
        *self.ran.borrow_mut() = None;
        untracked(|| refresh(b.home, std::iter::once(self), b.tick.get(), &b.params.get(), &b.picked.get()));
    }
}

/// Kotak yang sedang digeser atau diubah ukurannya.
#[derive(Clone)]
pub struct Hold {
    pub k: u32,
    pub size: bool,
    /// Letak kotaknya, gulungan halamannya, dan letak semua kotak saat mulai digeser.
    spot: Spot,
    from: f64,
    base: Rc<Vec<Tile>>,
    /// Sejauh apa tetikusnya bergerak, dan tingginya di jendela sekarang.
    by: (f64, f64),
    y: f64,
    /// Susunan kalau dilepas sekarang.
    to: Rc<Vec<Tile>>,
    /// Sudah dilepas dan tinggal ditaruh. Salah kalau geserannya dibatalkan.
    done: Option<bool>,
}
/// Versi lama yang sedang dilihat. Isinya jadi suntingan yang belum disimpan.
struct Old {
    at: String,
    lost: Vec<String>,
    body: Value,
    /// Filter dan tab sebelum versinya dibuka, dan filter tepat setelahnya.
    back: (Picked, Option<String>),
    start: Picked,
}

/// Satu dashboard yang sedang terbuka, dan suntingannya.
#[derive(Clone, Copy)]
pub struct Bench {
    pub sh: Shell,
    /// Kosong: belum pernah disimpan.
    pub id: Option<i64>,
    /// Ringkasan otomatis sebuah tabel.
    pub auto: bool,
    saved: Signal<Rc<Board>>,
    draft: Signal<Option<Rc<Board>>>,
    old: Signal<Option<Rc<Old>>>,
    pub now: Memo<Rc<Board>>,
    pub params: Memo<Vec<Value>>,
    pub edit: Memo<bool>,
    changed: Memo<bool>,
    cells: Signal<Rc<Vec<Cell>>>,
    /// Isi database yang dipakai kartunya. Baru dibaca saat menyusun, atau kalau ada filter yang saling menyempitkan.
    pub books: Signal<Rc<Books>>,
    within: Memo<HashMap<String, Rc<Within>>>,
    pub picked: Signal<Picked>,
    pub tab: Signal<Option<String>>,
    /// Tab yang namanya sedang diketik.
    pub naming: Signal<Option<String>>,
    pub hold: Signal<Option<Rc<Hold>>>,
    /// Kotak yang pegangannya perlu dipilih.
    pub pick: Signal<Option<u32>>,
    /// Halaman yang bergulir, sejauh apa, dan tingginya.
    list: ElementRef,
    down: Signal<f64>,
    tall: Signal<f64>,
    pub tick: Signal<u32>,
    every: Signal<u64>,
    busy: Signal<bool>,
    home: Owner,
}

thread_local! { static LAST: Slot<u32> = const { Slot::new(0) }; }
/// Pengenal untuk kotak baru.
pub fn key() -> u32 {
    LAST.set(LAST.get() + 1);
    LAST.get()
}
/// Siapkan isi yang baru dibaca: tabnya dipisahkan, dan tiap kotak diberi pengenal.
fn opened(mut b: Board) -> Board {
    b.tabs = split(&mut b);
    for t in &mut b.tiles {
        t.k = key();
        if !t.opts.is_object() {
            t.opts = json!({});
        }
    }
    b
}
/// Isi yang dikirim saat disimpan. Kartu yang pertanyaannya belum tersimpan dikirim lengkap.
fn body(b: &Board) -> Value {
    let tiles: Vec<Value> = join(b).iter().map(|t| {
        let mut v = json!({ "kind": t.kind, "card_id": t.card_id, "x": t.x, "y": t.y, "w": t.w, "h": t.h, "opts": t.opts });
        if let (None, Some(c)) = (t.card_id, &t.card) {
            v["card"] = json!({ "name": c.name, "description": c.description, "ask": c.ask, "viz": c.viz });
        }
        v
    }).collect();
    json!({ "name": b.name, "description": b.description, "folder_id": b.folder_id, "params": b.params, "tiles": tiles })
}
/// Yang dibutuhkan untuk menghitung letak, tanpa isi kartunya.
fn slight(t: &Tile) -> Tile {
    let card = t.card.as_ref().map(|c| Card { viz: json!({ "type": c.viz["type"] }), ..Card::default() });
    Tile { k: t.k, kind: t.kind.clone(), x: t.x, y: t.y, w: t.w, h: t.h, card, ..Tile::default() }
}
/// Isi filter saat dashboardnya baru dibuka.
fn defaults(params: &[Value]) -> Picked {
    params.iter().filter(|p| filled(&p["default"])).map(|p| (p["id"].as_str().unwrap_or_default().to_string(), p["default"].clone())).collect()
}
pub fn lay(m: &mut Picked, id: &str, v: &Value) {
    if filled(v) { _ = m.insert(id.into(), v.clone()) } else { _ = m.remove(id) }
}

impl Bench {
    fn first_tab(&self) -> Option<String> {
        self.now.with(|b| b.tabs.first().map(|t| t.id.clone()))
    }
    fn new(sh: Shell, b: Board, id: Option<i64>, auto: bool, from: &Picked) -> Bench {
        let fresh = id.is_none() && !auto;
        let b = Rc::new(b);
        let picked = signal(defaults(&b.params));
        // Yang dibawa dari dashboard sebelumnya menggantikan nilai bawaan. Yang dibawa kosong berarti memang kosong.
        picked.update(|m| from.iter().for_each(|(k, v)| lay(m, k, v)));
        // Dashboard yang dibuka lagi lewat tombol kembali memakai filter dan tab yang tadi.
        let stay = sh.stay();
        if let Some(m) = stay.borrow().picked.clone() {
            picked.set(m);
        } else {
            picked.update(|m| stay.borrow().odd.iter().for_each(|(k, v)| lay(m, k, v)));
        }
        let tab = signal(stay.borrow().tab.clone().filter(|t| b.tabs.iter().any(|x| x.id == *t)).or_else(|| b.tabs.first().map(|t| t.id.clone())));
        let (saved, draft) = (signal_with(b.clone(), SignalEquals::Never), signal_with(fresh.then(|| b.clone()), SignalEquals::Never));
        let now = computed(move || draft.get().unwrap_or_else(|| saved.get()));
        let params = computed(move || now.with(|b| b.params.clone()));
        let books = signal_with(Rc::new(Books::new()), SignalEquals::Never);
        Bench {
            sh, id, auto, saved, draft, now, params, books, picked, tab,
            old: signal_with(None, SignalEquals::Never),
            edit: computed(move || draft.with(Option::is_some)),
            changed: computed(move || draft.with(|d| d.as_ref().is_some_and(|d| saved.with(|s| body(d) != body(s))))),
            cells: signal(Rc::new(b.tiles.iter().map(Cell::new).collect())),
            within: computed(move || {
                let all = params.get();
                if guest() { crate::guest::within(&all, &picked.get()) } else if all.iter().all(|p| p["by"].is_null()) { HashMap::new() } else { now.with(|b| books.with(|s| within(&all, &picked.get(), s, &like(&b.tiles)))) }
            }),
            naming: signal(None),
            hold: signal_with(None, SignalEquals::Never),
            pick: signal(None),
            list: element_ref(),
            down: signal(0.0), tall: signal(0.0), tick: signal(0), every: signal(0), busy: signal(false),
            home: Owner::current(),
        }
    }
    /// Ganti suntingannya. Kosong: kembali ke yang tersimpan. Kotak yang tetap ada mempertahankan hasilnya.
    fn put(&self, draft: Option<Rc<Board>>) {
        batch(|| {
            let b = draft.clone().unwrap_or_else(|| self.saved.get_untracked());
            let was = self.cells.get_untracked();
            let next: Vec<Cell> = b.tiles.iter().map(|t| match was.iter().find(|c| c.k == t.k) {
                Some(c) => {
                    if c.tile.with_untracked(|o| **o != *t) {
                        c.tile.set(Rc::new(t.clone()));
                    }
                    c.clone()
                }
                None => self.home.run(|| Cell::new(t)),
            }).collect();
            let at = self.tab.get_untracked();
            if b.tabs.iter().all(|x| Some(&x.id) != at.as_ref()) {
                self.tab.set(b.tabs.first().map(|x| x.id.clone()));
            }
            self.draft.set(draft);
            if next != *was {
                self.cells.set(Rc::new(next));
            }
        });
    }
    /// Ubah isi yang sedang disunting.
    pub fn change(&self, f: impl FnOnce(&mut Board)) {
        let mut b = (*self.now.get_untracked()).clone();
        f(&mut b);
        self.put(Some(Rc::new(b)));
    }
    pub fn change_tile(&self, k: u32, f: impl FnOnce(&mut Tile)) {
        self.change(|b| if let Some(t) = b.tiles.iter_mut().find(|t| t.k == k) {
            f(t);
        });
    }
    pub fn home(&self) -> Owner {
        self.home
    }
    /// Hasil terakhir satu kartu.
    pub fn result(&self, k: u32) -> Option<Rc<Res>> {
        self.cells.with_untracked(|l| l.iter().find(|c| c.k == k)?.state.with_untracked(|s| s.chart.as_ref().map(|c| c.res.clone())))
    }
    /// Kotak di tab yang terbuka.
    pub fn here(&self) -> Vec<Tile> {
        let at = self.tab.get_untracked();
        self.now.with_untracked(|b| b.tiles.iter().filter(|t| at.is_none() || t.tab == at).cloned().collect())
    }
    fn start(&self) {
        self.put(Some(self.saved.get_untracked()));
        self.read_books();
    }
    /// Baca isi database yang dipakai kartunya, kalau belum.
    pub fn read_books(&self) {
        let me = *self;
        let asks: Vec<Value> = self.now.with_untracked(|b| b.tiles.iter().filter_map(|t| t.card.as_ref().map(|c| c.ask.clone())).collect());
        self.home.run(|| spawn(async move {
            for ask in asks {
                if let Err(e) = me.book_for(&ask).await {
                    return me.sh.failed(&e);
                }
            }
        }));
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
    /// Versi lama yang belum diubah.
    fn looking(&self) -> bool {
        self.old.with(|o| o.as_ref().is_some_and(|o| self.now.with(|b| body(b) == o.body)))
    }
    pub fn cancel(&self) {
        let me = *self;
        let go = move || match me.old.get_untracked() {
            Some(o) => {
                // Filter yang diubah selama melihat versi lama ikut dibawa kembali. Yang lain tetap seperti sebelumnya.
                let (mut to, now) = (o.back.0.clone(), me.picked.get_untracked());
                for id in me.params.get_untracked().iter().filter_map(|p| p["id"].as_str()) {
                    if now.get(id) != o.start.get(id) {
                        lay(&mut to, id, now.get(id).unwrap_or(&Value::Null));
                    }
                }
                batch(|| {
                    me.old.set(None);
                    me.put(None);
                    me.picked.set(to);
                    me.tab.set(o.back.1.clone().filter(|t| me.saved.with_untracked(|b| b.tabs.iter().any(|x| x.id == *t))).or_else(|| me.saved.with_untracked(|b| b.tabs.first().map(|t| t.id.clone()))));
                });
            }
            None if me.id.is_none() && !me.auto => me.sh.swap(Page::Home),
            None => me.put(None),
        };
        if untracked(|| self.changed.get() && !self.looking()) {
            self.sh.confirm("Discard changes?", "Your recent layout and settings changes will be lost.", "Discard changes", go);
        } else {
            go();
        }
    }
    fn save(&self) {
        let me = *self;
        if self.busy.get_untracked() || !untracked(|| self.edit.get() || self.auto) {
            return;
        }
        if self.id.is_some() {
            if untracked(|| self.changed.get()) {
                self.send(Value::Null);
            }
            return;
        }
        let (name, about) = self.now.with_untracked(|b| (b.name.clone(), b.description.clone()));
        save_form(self.sh, "Save dashboard", Meta { what: "dashboard", name, about: about.filter(|_| !self.auto), folder: None, keep: None }, move |m, _| me.send(m));
    }
    /// Simpan. meta: nama, keterangan, dan folder yang baru.
    fn send(&self, meta: Value) {
        let (me, now) = (*self, self.now.get_untracked());
        let mut b = (*now).clone();
        if let Some(m) = meta.as_object() {
            b.name = m["name"].as_str().unwrap_or_default().into();
            b.description = m["description"].as_str().map(String::from);
            b.folder_id = m["folder_id"].as_i64();
        } else if let Some(x) = self.item() {
            // Dashboardnya bisa saja sudah dipindah sejak halaman ini dibuka.
            b.folder_id = x.folder_id;
        }
        self.busy.set(true);
        work(async move {
            let mut out = body(&b);
            let got = async {
                if me.auto {
                    out["folder_id"] = post::<Value>("/api/folders", json!({ "name": b.name, "parent_id": b.folder_id })).await?["id"].clone();
                }
                match me.id {
                    Some(id) => put(format!("/api/boards/{id}"), out).await,
                    None => post::<Value>("/api/boards", out).await,
                }
            }.await;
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
            if me.id.is_none() {
                me.sh.swap(Page::Board(id, Rc::default()));
                return me.sh.toast("Dashboard saved.", false, None);
            }
            // Pertanyaan yang baru dibuatkan mesin perlu dibaca nomornya.
            if b.tiles.iter().any(|t| t.kind == "card" && t.card_id.is_none())
                && let Ok(new) = get::<Board>(format!("/api/boards/{id}")).await {
                b = opened(new);
            }
            let old = me.old.with_untracked(Option::is_some);
            batch(|| {
                me.saved.set(Rc::new(b));
                me.old.set(None);
                me.put(None);
            });
            me.sh.dialog.set(None);
            me.sh.toast(if old { "Version restored." } else { "Changes saved." }, false, None);
        });
    }
    /// Catatan dashboard ini di koleksi.
    fn item(&self) -> Option<Item> {
        let id = self.id?;
        self.sh.library.with_untracked(|l| l.iter().flat_map(|l| l.iter()).find(|x| x.kind == "board" && x.id == id).cloned())
    }
    /// Lihat satu versi lama.
    fn visit(&self, v: Value) {
        let text = |k: &str| v[k].as_str().map(String::from);
        let Ok(b) = serde_json::from_value::<Board>(json!({ "params": v["params"], "tiles": v["tiles"] })) else { return };
        let was = self.saved.get_untracked();
        let b = opened(Board { id: was.id, name: text("name").unwrap_or_default(), description: text("description"), folder_id: was.folder_id, ..b });
        let (now, mut start) = (self.picked.get_untracked(), defaults(&b.params));
        for id in b.params.iter().filter(|p| was.params.iter().any(|x| x["id"] == p["id"])).filter_map(|p| p["id"].as_str()) {
            lay(&mut start, id, now.get(id).unwrap_or(&Value::Null));
        }
        let lost = v["lost"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
        let old = Old { at: text("at").unwrap_or_default(), lost, body: body(&b), back: (now, self.tab.get_untracked()), start: start.clone() };
        batch(|| {
            self.old.set(Some(Rc::new(old)));
            self.picked.set(start);
            self.put(Some(Rc::new(b)));
        });
        self.sh.dialog.set(None);
        self.read_books();
    }

    // Menggeser kotak

    fn column(&self) -> f64 {
        (untracked(broad) + GAP) / COLS as f64
    }
    pub fn lift(&self, k: u32, size: bool) {
        self.settle();
        let base: Vec<Tile> = self.here().iter().map(slight).collect();
        let Some(i) = base.iter().position(|t| t.k == k) else { return };
        let (spot, base) = (place(&base, untracked(broad)).0[i], Rc::new(base));
        self.sh.shut();
        if !size {
            self.pick.set(Some(k));
        }
        self.hold.set(Some(Rc::new(Hold { k, size, spot, from: self.down.get_untracked(), to: base.clone(), base, by: (0.0, 0.0), y: 0.0, done: None })));
    }
    /// at: sejauh apa tetikusnya bergerak, dan tingginya di jendela. Kosong: hanya halamannya yang bergulir.
    pub fn carry(&self, at: Option<(f64, f64, f64)>) {
        let Some(h) = self.hold.get_untracked().filter(|h| h.done.is_none()) else { return };
        let ((x, y), high) = at.map_or((h.by, h.y), |a| ((a.0, a.1), a.2));
        let (cols, rows) = ((x / self.column()).round() as i32, ((y + self.down.get_untracked() - h.from) / ROW).round() as i32);
        let to = Rc::new(drag(&h.base, h.k, h.size, cols, rows));
        if at_of(&to) != at_of(&h.to) {
            glide();
        }
        self.hold.set(Some(Rc::new(Hold { by: (x, y), y: high, to, ..(*h).clone() })));
    }
    pub fn land(&self, keep: bool) {
        let Some(h) = self.hold.get_untracked().filter(|h| h.done.is_none()) else { return };
        // Kotaknya ditaruh dulu di tempat ia dilepas, baru meluncur ke tempatnya.
        self.hold.set(Some(Rc::new(Hold { done: Some(keep), ..(*h).clone() })));
        let me = *self;
        self.home.run(|| set_timeout(Duration::from_millis(20), move || me.settle()));
    }
    fn settle(&self) {
        let Some((h, keep)) = self.hold.get_untracked().and_then(|h| h.done.map(|d| (h, d))) else { return };
        glide();
        batch(|| {
            self.hold.set(None);
            if keep {
                self.arrange(&h.to);
            }
        });
    }
    pub fn step(&self, k: u32, size: bool, x: i32, y: i32) {
        if size {
            self.pick.set(Some(k));
        }
        self.arrange(&nudge(&self.here().iter().map(slight).collect::<Vec<_>>(), k, size, x, y));
    }
    fn arrange(&self, to: &[Tile]) {
        glide();
        self.change(|b| for t in &mut b.tiles {
            if let Some(n) = to.iter().find(|n| n.k == t.k) {
                (t.x, t.y, t.w, t.h) = (n.x, n.y, n.w, n.h);
            }
        });
    }
    /// Gulirkan halamannya sampai sebuah kotak terlihat.
    pub fn show_tile(&self, k: u32) {
        let me = *self;
        self.home.run(|| set_timeout(Duration::from_millis(60), move || {
            let here = me.here();
            let Some(i) = here.iter().position(|t| t.k == k) else { return };
            let (_, y, _, h) = place(&here, untracked(broad)).0[i];
            let (down, tall) = (me.down.get_untracked(), me.tall.get_untracked());
            if y < down || y + h + 90.0 > down + tall {
                me.list.scroll_to(point(px(0.0), p((y + h / 2.0 - tall / 2.0).max(0.0))), true);
            }
        }));
    }
}
fn at_of(all: &[Tile]) -> Vec<(i32, i32, i32, i32)> {
    all.iter().map(|t| (t.x, t.y, t.w, t.h)).collect()
}
/// Tinggi baris tombol saat menyunting, beserta jaraknya.
const TOOLS: f32 = 56.0;
/// Lebar tempat kotak-kotaknya.
fn broad() -> f64 {
    (window().width.0 as f64).min(WIDEST) - SIDE * 2.0
}
/// Halamannya cukup lebar untuk menggeser kotak.
pub fn roomy() -> bool {
    broad() >= NARROW
}

/// path: asal isinya. id kosong: ringkasan otomatis sebuah tabel, belum disimpan.
pub fn board(sh: Shell, path: String, id: Option<i64>, from: Rc<Picked>) -> View {
    let got: Signal<Option<Result<Rc<Board>, Fail>>> = signal(None);
    let load = move || {
        let path = path.clone();
        got.set(None);
        spawn(async move {
            let read = get::<Value>(path).await.and_then(|mut v| {
                crate::guest::drawn(&v);
                // Ringkasan otomatis menyebut kolom waktunya sekali saja, untuk semua kartu.
                if let (Some(when), Some(id)) = (v["when"].as_i64(), v["params"][0]["id"].as_str().map(String::from)) {
                    for t in v["tiles"].as_array_mut().into_iter().flatten().filter(|t| t["kind"] == "card") {
                        t["opts"]["maps"][&id] = json!({ "col": { "field": when } });
                    }
                }
                serde_json::from_value::<Board>(v).map_err(|e| Fail { message: "This dashboard could not be read.".into(), detail: Some(e.to_string()), code: 0 })
            });
            got.set(Some(read.map(|b| Rc::new(opened(b)))));
        });
    };
    load();
    view().flex_1().child(dynamic(move || match got.get() {
        None => loading(),
        Some(Err(e)) if e.code == 404 => empty(if id.is_some() { "board" } else { "table" }, if id.is_some() { "Dashboard not found" } else { "Table not found" }, "It may have been deleted, or the address is wrong."),
        Some(Err(e)) => {
            let load = load.clone();
            view().p(p(24.0)).child(problem(&e, Some(Box::new(load))))
        }
        Some(Ok(b)) => show(sh, (*b).clone(), id, id.is_none(), &from),
    }))
}
pub fn new_board(sh: Shell) -> View {
    show(sh, Board { name: "New dashboard".into(), ..Board::default() }, None, false, &Picked::new())
}

fn show(sh: Shell, b: Board, id: Option<i64>, auto: bool, from: &Picked) -> View {
    let b = Bench::new(sh, b, id, auto, from);
    let (kept, back) = (sh.stay(), sh.stay().borrow().down);
    let moved = kept.clone();
    effect(move || {
        let mut s = kept.borrow_mut();
        let (now, usual) = (b.picked.get(), b.params.with(|p| defaults(p)));
        // Null berarti filter yang punya nilai bawaan sedang dikosongkan.
        s.odd = b.params.with(|all| all.iter().filter_map(|p| p["id"].as_str()).filter(|k| now.get(*k) != usual.get(*k)).map(|k| (k.to_string(), now.get(k).cloned().unwrap_or_default())).collect());
        (s.picked, s.tab) = (Some(now), b.tab.get());
        s.turned = s.tab.clone().filter(|t| b.first_tab().as_ref() != Some(t));
        drop(s);
        sh.mark();
    });
    sh.guard.set(Some(Rc::new(move || b.changed.get() && !b.looking())));
    cleanup(move || sh.full.set(false));
    on_key_with("mod+s", KeyOptions { when: When::Always, ..KeyOptions::default() }, move |_| if b.edit.get_untracked() && sh.dialog.with_untracked(Option::is_none) {
        b.save();
    });
    on_key("escape", move |_| if b.hold.with_untracked(Option::is_some) { b.land(false) } else { sh.full.set(false) });
    effect(move || {
        // Kartu di tab lain baru dihitung saat tabnya dibuka.
        let (at, all, params, picked) = (b.tab.get(), b.cells.get(), b.params.get(), b.picked.get());
        refresh(b.home, all.iter().filter(|c| at.is_none() || c.tile.with(|t| t.tab == at)), b.tick.get(), &params, &picked);
    });
    effect(move || {
        if b.every.get() > 0 {
            set_interval(Duration::from_secs(b.every.get() * 60), move || b.tick.update(|n| *n += 1));
        }
    });
    if !guest() {
        spawn(sh.read_origins());
    }
    // Yang di tab lain cukup ditandai, lalu dihitung saat tabnya dibuka.
    sh.on_renewed(|_| true, move |r| for c in b.cells.get().iter().filter(|c| c.state.with(|s| s.chart.as_ref().is_some_and(|x| r.has(&x.res.copies)))) {
        let at = b.tab.get();
        if at.is_none() || c.tile.with(|t| t.tab == at) { c.again(&b) } else { *c.ran.borrow_mut() = None }
    });
    let related = computed(move || b.params.with(|p| p.iter().any(|p| !p["by"].is_null())));
    effect(move || if related.get() && !guest() {
        b.read_books();
    });
    prune(b);
    // Halaman ikut bergulir kalau kotaknya didekatkan ke tepinya.
    let held = computed(move || b.hold.with(Option::is_some));
    effect(move || if held.get() {
        set_interval(Duration::from_millis(16), move || {
            let (Some(h), low) = (b.hold.get_untracked(), untracked(|| window().height.0 as f64)) else { return };
            let by = if h.y == 0.0 { 0.0 } else if h.y > low - 56.0 { 12.0 } else if h.y < low - b.tall.get_untracked() + 40.0 { -12.0 } else { 0.0 };
            if by != 0.0 {
                b.list.scroll_by(point(px(0.0), p(by)));
            }
        });
    });
    let (list, first) = (b.list, Slot::new(true));
    let about = computed(move || b.now.with(|b| b.description.clone().filter(|d| !d.is_empty())));
    let old = move || b.old.with(Option::is_some);
    let scrolls = vertical_scroll().element_ref(&list).flex_1().on_scroll(move |e: &ScrollEvent| {
        sh.hint.set(None);
        let down = e.offset.y.0 as f64;
        moved.borrow_mut().down = down;
        b.down.set(down);
        b.carry(None);
    }).on_layout(move |r: &Bounds<Points>| b.tall.set(r.size.height.0 as f64)).child(
        view().on_layout(move |_: &Bounds<Points>| if first.replace(false) && back > 0.0 {
            list.scroll_to(point(px(0.0), p(back)), false);
        }).w_full().px(p(SIDE)).pb(p(70.0)).items_center().pt(move || p(if about.with(Option::is_some) && !old() { 0.0 } else { 8.0 }))
            .child(view().w(move || p(broad()))
                .child(dynamic(move || {
                    let o = b.old.get()?;
                    let lost = match &o.lost[..] {
                        [] => String::new(),
                        l => format!(" {} {} deleted, so {} can't come back.", if l.len() > 3 { format!("{} cards", l.len()) } else { both(&l.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>()) }, if l.len() > 1 { "were" } else { "was" }, if l.len() > 1 { "they" } else { "it" }),
                    };
                    Some(old_bar(&o.at, &lost, move || b.cancel()).mb(p(12.0)))
                }))
                .child(dynamic(move || Some(say(about.get()?, 450, 14.0, 21.0).text_color(INK2).max_w(p(640.0)).mt(p(if untracked(old) { 0.0 } else { -6.0 })).mb(p(14.0)))))
                .child(when(move || b.edit.get(), move || toolbar(b).fade(160.0)))
                .child(cards(b))),
    );
    view().flex_1().child(head(b)).child(scrolls)
}

/// Kotak-kotaknya.
fn cards(b: Bench) -> View {
    let here = computed(move || {
        let (at, edit) = (b.tab.get(), b.edit.get());
        b.cells.get().iter().filter(|c| at.is_none() || c.tile.with(|t| t.tab == at)).map(|c| (c.clone(), edit)).collect::<Vec<_>>()
    });
    let spots = computed(move || {
        let tiles: Vec<Tile> = match b.hold.get() {
            Some(h) => h.to.to_vec(),
            None => here.get().iter().map(|(c, _)| c.tile.with(|t| slight(t))).collect(),
        };
        let (spots, tall) = place(&tiles, broad());
        (tiles.iter().map(|t| t.k).zip(spots).collect::<HashMap<u32, Spot>>(), tall)
    });
    let of = move |k: u32| spots.with(|s| s.0.get(&k).copied().unwrap_or_default());
    let none = computed(move || here.with(Vec::is_empty));
    let ghost = move || {
        let at = move || b.hold.with(|h| h.as_ref().map_or((0.0, 0.0, 0.0, 0.0), |h| of(h.k)));
        view().absolute().left(move || p(at().0)).top(move || p(at().1)).w(move || p(at().2)).h(move || p(at().3)).rounded(p(12.0)).bg(fade(LINK, 0.17, 0.17))
    };
    // Pindah tab mengganti semua kotaknya, jadi isinya memudar masuk seperti halaman baru.
    let (m, last) = (motion(), RefCell::new(b.tab.get_untracked()));
    effect(move || {
        let now = b.tab.get();
        if last.replace(now.clone()) != now {
            drop(m.play(FADE.spec()));
        }
    });
    // Kotaknya digeser setinggi baris tombol yang muncul atau hilang di atasnya.
    let mode = Slot::new(b.edit.get_untracked());
    effect(move || {
        let now = b.edit.get();
        if mode.replace(now) != now {
            drop(m.play(from(if now { -TOOLS } else { TOOLS })));
        }
    });
    view().bind_motion(&m).child(dynamic(move || none.get().then(|| {
        let note = if guest() { "" } else if b.edit.get() { "Add cards from saved peeks, headings, or notes with the buttons above." } else { "Press Edit to start adding cards." };
        empty("board", if b.tab.with(Option::is_none) { "This dashboard is empty" } else { "This tab is empty" }, note)
    })))
        .child(view().h(move || p(if none.get() { 0.0 } else { spots.with(|s| s.1) + if b.edit.get() { ROW * 2.0 } else { 0.0 } }))
            .child(when(move || b.hold.with(Option::is_some), ghost))
            .child(each(here, |x| (x.0.k, x.1), move |x, _| {
                let (c, edit) = x.get_untracked();
                let k = c.k;
                let lifted = computed(move || b.hold.with(|h| h.as_ref().is_some_and(|h| h.k == k)));
                // Selama digeser letaknya tetap, dan yang bergerak hanya gambarnya. Jadi ia selalu tepat di bawah tetikus.
                let mine = move || b.hold.get().filter(|h| h.k == k && !h.size);
                let by = computed(move || mine().map_or((0.0, 0.0), |h| (h.by.0, h.by.1 + b.down.get() - h.from)));
                let let_go = computed(move || mine().is_some_and(|h| h.done.is_some()));
                let at = computed(move || match mine() {
                    Some(h) if let_go.get() => (h.spot.0 + by.get().0, h.spot.1 + by.get().1, h.spot.2, h.spot.3),
                    Some(h) => h.spot,
                    None => of(k),
                });
                let away = move || if let_go.get() { (0.0, 0.0) } else { by.get() };
                let size = computed(move || {
                    let s = at.get();
                    (s.2, s.3)
                });
                view().absolute().left(move || p(at.get().0)).top(move || p(at.get().1)).w(move || p(at.get().2)).h(move || p(at.get().3))
                    .z_index(move || if lifted.get() { 5 } else { 0 }).transition_opacity().duration(120.0).opacity(move || if lifted.get() { 0.94f32 } else { 1.0 })
                    .translate_x(move || p(away().0)).translate_y(move || p(away().1))
                    .child(when(move || lifted.get(), || view().absolute().inset(p(0.0)).rounded(p(12.0)).shadow(float()).fade(120.0)))
                    .child(tile(b, c, size, edit))
                    .when(edit, |v| v.child(when(roomy, move || grab(b, k, true, row().absolute().right(p(2.0)).bottom(p(2.0)).w(p(22.0)).h(p(22.0)).justify_center().rounded(p(5.0)).text_color(INK3).soft().hover(|s| s.text_color(LINK)).tooltip(hint("Drag to resize")).child(icon("grip", 12.0))))))
            })))
}

/// Pilihan filter yang tidak cocok lagi dilepas begitu filter yang menyempitkannya diganti. Yang dibawa saat dashboard dibuka dibiarkan.
fn prune(b: Bench) {
    let last: RefCell<Option<HashMap<String, Rc<Within>>>> = RefCell::default();
    effect(move || {
        let now = b.within.get();
        if !guest() && b.books.with(|s| s.is_empty()) {
            return;
        }
        let Some(was) = last.replace(Some(now.clone())) else { return };
        let picked = b.picked.get_untracked();
        for x in b.params.get_untracked() {
            let id = x["id"].as_str().unwrap_or_default().to_string();
            let (Some(w), Some(v), Some(field)) = (now.get(&id).cloned(), picked.get(&id).cloned().filter(|v| v["op"] == "="), x["field"].as_i64().or(x["field"]["id"].as_i64())) else { continue };
            if was.get(&id).is_some_and(|o| o.from == w.from) {
                continue;
            }
            let mut from = w.from.clone();
            if guest() {
                from["only"] = v["args"].clone();
            } else {
                let only = json!({ "col": from["col"], "op": "=", "args": v["args"] });
                from["filters"].as_array_mut().into_iter().for_each(|l| l.push(only.clone()));
            }
            let name = x["name"].as_str().unwrap_or_default().to_string();
            spawn(async move {
                let Ok((have, false)) = load_values(field, "", Some(&from)).await else { return };
                // Database yang tidak membedakan huruf besar bisa menjawab dengan tulisan yang sedikit lain dari pilihannya.
                let low = |v: &Value| v.as_str().map_or_else(|| v.to_string(), String::from).to_lowercase();
                let (stay, gone): (Vec<Value>, Vec<Value>) = v["args"].as_array().cloned().unwrap_or_default().into_iter().partition(|a| have.iter().any(|h| low(h) == low(a)));
                // Jawabannya bisa datang setelah pilihannya diganti lagi.
                if gone.is_empty() || b.picked.with_untracked(|m| m.get(&id) != Some(&v)) || b.within.with_untracked(|m| m.get(&id) != Some(&w)) {
                    return;
                }
                let next = if stay.is_empty() { Value::Null } else { json!({ "op": "=", "args": stay }) };
                b.picked.update(|m| lay(m, &id, &next));
                let names = both(&w.names);
                b.sh.toast(match &gone[..] {
                    [one] => format!("Removed \"{}\" from {name} because it doesn't match {names}.", one.as_str().map_or_else(|| one.to_string(), String::from)),
                    l => format!("Removed {} choices from {name} that don't match {names}.", l.len()),
                }, false, None);
            });
        }
    });
}

/// Jalankan lagi semua kartu yang permintaannya berubah. Hasil terakhir tetap tampil selama menunggu.
/// Permintaannya milik halaman, bukan milik perubahan yang memicunya, supaya perubahan berikutnya tidak memutus yang masih berjalan.
fn refresh<'a>(home: Owner, cells: impl Iterator<Item = &'a Cell>, tick: u32, params: &[Value], picked: &Picked) {
    let mut waiting = Vec::new();
    for c in cells {
        let t = c.tile.get();
        let Some(card) = t.card.clone().filter(|c| !c.trashed) else { continue };
        let (body, missed) = asked(&t, params, picked);
        let other = c.state.with_untracked(|s| s.missed != missed);
        // Filter yang tidak berpengaruh ke kartu ini tidak membuatnya dihitung lagi.
        let now = Some((tick, body.clone()));
        if *c.ran.borrow() == now {
            if other {
                c.state.update(|s| s.missed = missed);
            }
            continue;
        }
        *c.ran.borrow_mut() = now;
        let turn = c.turn.get_untracked() + 1;
        c.turn.set(turn);
        let fresh = c.state.with_untracked(|s| s.chart.is_none());
        c.state.update(|s| {
            s.busy = true;
            s.missed = missed;
        });
        let name: Rc<str> = card.id.map_or(format!("t{}", c.k), |id| id.to_string()).into();
        let card = Rc::new(card);
        if fresh {
            waiting.push((c.clone(), card.clone(), name.clone(), body.clone(), turn));
        }
        let cell = c.clone();
        home.run(|| spawn(async move {
            let got = run(body).await;
            if cell.turn.get_untracked() != turn {
                return;
            }
            cell.state.update(|s| {
                s.busy = false;
                match got {
                    Ok(res) => {
                        s.chart = Some(Rc::new(chart(Rc::new(res), &card, &name)));
                        (s.at, s.error) = (None, None);
                    }
                    Err(e) => s.error = Some(e),
                }
            });
        }));
    }
    if waiting.is_empty() || guest() {
        return;
    }
    // Hasil terakhir langsung tampil. Hitungan barunya tetap jalan dan menggantikannya.
    home.run(|| spawn(async move {
        let got = last(waiting.iter().map(|w| w.3.clone()).collect()).await;
        for ((cell, card, name, _, turn), had) in waiting.into_iter().zip(got) {
            let Some(had) = had else { continue };
            if cell.turn.get_untracked() == turn && cell.state.with_untracked(|s| s.chart.is_none()) {
                let made = Rc::new(chart(Rc::new(had.res), &card, &name));
                cell.state.update(|s| (s.chart, s.at) = (Some(made), Some(had.at)));
            }
        }
    }));
}

fn head(b: Bench) -> View {
    let (sh, name) = (b.sh, move || b.now.with(|b| b.name.clone()));
    let title = move || match b.edit.get() {
        true => rename(name, "Untitled", (700, 23.0, 28.75), move |t| b.change(|b| b.name = t)).ml(p(-9.0)).into_element(),
        false => say(move || SharedString::from(name()), 700, 23.0, 28.75).letter_spacing(p(-0.46)).truncate().flex_shrink(1.0).role(AccessibilityRole::Header).into_element(),
    };
    let chips = move || {
        let edit = b.edit.get();
        b.params.get().into_iter().map(|x| chip(b, x, edit)).collect::<Vec<View>>()
    };
    let plain = computed(move || b.params.with(|p| defaults(p)));
    let any = computed(move || b.params.with(|p| !p.is_empty()));
    row().flex_wrap().px(p(SIDE)).pt(move || p(if slim() { 14.0 } else { 22.0 })).pb(p(8.0)).gap(p(8.0)).flex_none().bg(PAGE).w_full().max_w(p(WIDEST)).self_center()
        .child(row().flex_grow(1.0).flex_shrink(1.0).basis(move || p(if slim() { window().width.0 as f64 - SIDE * 2.0 } else { 0.0 })).min_w(p(0.0)).gap(p(10.0)).child(dynamic(title)).child(crate::share::badge(sh, "board", b.id)).child(progress(b)))
        .child(row().flex_wrap().gap(p(8.0)).child(dynamic(chips)).child(when(move || !b.edit.get() && b.picked.with(|m| plain.with(|p| m != p)), move || link("", "Reset", move || b.picked.set(plain.get_untracked())))))
        .child(row().gap(p(4.0)).flex_none()
            .child(when(move || any.get() && !slim(), || view().w(p(1.0)).h(p(20.0)).mx(p(6.0)).bg(LINE)))
            .child(dynamic(move || if b.edit.get() { editing(b) } else { viewing(b, sh) })))
        .child(dynamic(move || b.now.with(|b| !b.tabs.is_empty()).then(|| tabs(b))))
}
fn editing(b: Bench) -> Vec<View> {
    let old = b.old.with(Option::is_some);
    let ready = move || b.id.is_none() || b.changed.get();
    let mut out = Vec::new();
    if !old {
        out.push(button(Kind::Bare, "", "Cancel").on_press(move || b.cancel()));
    }
    out.push(wait(button(Kind::Main, "save", if old { "Restore" } else { "Save" }), move || ready() && !b.busy.get()).on_press(move || b.save()));
    out
}
fn viewing(b: Bench, sh: Shell) -> Vec<View> {
    let again = tool("Refresh all", 34.0, icon("refresh", 16.0)).on_press(move || b.tick.update(|n| *n += 1));
    if guest() {
        return vec![again, tool("Auto-refresh", 34.0, icon("clock", 16.0)).on_press(move |e: &PressEvent| sh.menu_under(e, 34.0, 34.0, true, std::iter::once(Row::Title("Auto-refresh".into())).chain(paces(b)).collect()))];
    }
    let edit = button(Kind::Soft, "pencil", "Edit").ml(p(4.0)).on_press(move || b.start());
    let some = b.cells.with(|l| !l.is_empty());
    let Some(id) = b.id else {
        return vec![again, wait(tool("Copy as image", 34.0, icon("image", 16.0)), move || some).on_press(move || if some { shoot(b) }), edit, button(Kind::Main, "save", "Save dashboard").ml(p(4.0)).on_press(move || b.save())];
    };
    let star = view().child(dynamic(move || {
        let on = sh.starred("board", id);
        let mark = if on { icon_full("star", 16.0).text_color(KUNYIT) } else { icon("star", 16.0) };
        tool(if on { "Remove star" } else { "Star" }, 34.0, mark).w(p(44.0)).on_press(move || sh.star("board", id))
    }));
    let full = view().child(dynamic(move || {
        let on = sh.full.get();
        tool(if on { "Exit full screen" } else { "Full screen" }, 34.0, icon(if on { "shrink" } else { "expand" }, 16.0)).on_press(move || sh.full.set(!on))
    }));
    vec![again, star, full, tool("More", 34.0, icon("more", 16.0)).on_press(move |e: &PressEvent| sh.menu_under(e, 34.0, 34.0, true, more(b, id))), edit]
}
/// Jeda dalam menit, namanya di daftar, dan sebutan singkatnya.
const PACES: [(u64, &str, &str); 5] = [(0, "Off", "Off"), (1, "Every minute", "1 min"), (5, "Every 5 minutes", "5 min"), (15, "Every 15 minutes", "15 min"), (60, "Every hour", "1 hour")];
fn paces(b: Bench) -> Vec<Row> {
    PACES.iter().map(|&(n, name, _)| choice(name, b.every.get_untracked() == n, move || b.every.set(n))).collect()
}
fn more(b: Bench, id: i64) -> Vec<Row> {
    let sh = b.sh;
    let here = b.tab.with_untracked(|at| b.cells.with_untracked(|l| l.iter().any(|c| at.is_none() || c.tile.with_untracked(|t| t.tab == *at))));
    let mut out = vec![item("link", "Share link", move || sh.share("board", id)).note(if sh.shares.with_untracked(|s| s.has("board", id)) { "On" } else { "" })];
    if here {
        out.push(item("image", "Copy as image", move || shoot(b)));
    }
    out.push(item("layers", "Make slides", move || sh.go(Page::NewSlides(Some(id)))));
    if crate::frame::framed() {
        out.push(item("external", "Open in browser", move || sh.browse(format!("/dashboard/{id}"))));
    }
    let pace = PACES.iter().find(|x| x.0 == b.every.get_untracked()).map_or("", |x| x.2);
    let own = vec![
        item("pencil", "Name and description", move || {
            let s = b.saved.get_untracked();
            let folder = b.item().map_or(s.folder_id, |x| x.folder_id);
            save_form(sh, "Name and description", Meta { what: "dashboard", name: s.name.clone(), about: s.description.clone(), folder: Some(folder), keep: None }, move |m, _| b.send(m));
        }),
        item("copy", "Duplicate", move || {
            let mut copy = body(&b.saved.get_untracked());
            copy["name"] = format!("{} (copy)", copy["name"].as_str().unwrap_or_default()).into();
            copy["folder_id"] = b.item().map_or(copy["folder_id"].clone(), |x| x.folder_id.into());
            work(async move {
                match post::<Value>("/api/boards", copy).await {
                    Ok(v) => {
                        sh.load_library();
                        sh.go(Page::Board(v["id"].as_i64().unwrap_or(0), Rc::default()));
                        sh.toast("Copy created.", false, None);
                    }
                    Err(e) => sh.failed(&e),
                }
            });
        }),
        item("folder", "Move to folder", move || if let Some(x) = b.item() {
            sh.move_to(&x);
        }),
        item("history", "Version history", move || history(sh, "board", id, move |v| b.visit(v))),
    ];
    let gone = risky("trash", "Move to trash", move || if let Some(x) = b.item() {
        sh.trash(&x, move || sh.swap(Page::Folder(None)));
    });
    groups([out, vec![nest("clock", "Auto-refresh", pace, paces(b))], own, vec![gone]])
}

/// Keadaan semua kartu di tab yang terbuka: nama, sedang dihitung, dan kegagalannya.
struct Note {
    k: u32,
    name: String,
    busy: bool,
    had: bool,
    at: Option<String>,
    error: Option<String>,
}
fn notes(b: Bench) -> Vec<Note> {
    let at = b.tab.get();
    let mut all: Vec<(i32, i32, Note)> = b.cells.get().iter().filter_map(|c| {
        let t = c.tile.get();
        let card = t.card.as_ref().filter(|c| !c.trashed && (at.is_none() || t.tab == at))?;
        let name = t.opts["title"].as_str().filter(|s| !s.is_empty()).unwrap_or(&card.name).to_string();
        Some((t.y, t.x, c.state.with(|s| Note { k: c.k, name, busy: s.busy, had: s.chart.is_some(), at: s.at.clone(), error: s.error.as_ref().filter(|_| !s.busy).map(|e| e.message.clone()) })))
    }).collect();
    all.sort_by_key(|x| (x.0, x.1));
    all.into_iter().map(|x| x.2).collect()
}
/// Tanda bahwa ada kartu yang sedang diperbarui atau yang gagal. Rinciannya terbuka saat diklik.
fn progress(b: Bench) -> AnyElement {
    let now = computed(move || {
        let all = notes(b);
        let busy: Vec<&Note> = all.iter().filter(|n| n.busy).collect();
        let bad: Vec<&Note> = all.iter().filter(|n| n.error.is_some()).collect();
        if busy.is_empty() && !bad.is_empty() {
            return Some((false, format!("{} could not be {}", count(bad.len() as i64, "card"), if bad.iter().any(|n| n.had) { "updated" } else { "loaded" })));
        }
        // Kartu yang belum punya isi sudah menampilkan tanda memuatnya sendiri.
        if !busy.iter().any(|n| n.had) {
            return None;
        }
        let age = busy.iter().filter_map(|n| n.at.as_ref()).min().map(|t| ago(t)).filter(|a| !a.is_empty() && a != "just now");
        Some((true, age.map_or("Updating".into(), |a| format!("Updating results from {a}"))))
    });
    // Yang selesai dengan cepat tidak perlu disebut.
    let late = signal(false);
    effect(move || {
        late.set(false);
        if now.with(Option::is_some) {
            set_timeout(Duration::from_millis(400), move || late.set(true));
        }
    });
    dynamic(move || {
        let (busy, t) = now.get().filter(|_| late.get())?;
        let me = element_ref();
        Some(row().element_ref(&me).h(p(28.0)).px(p(8.0)).gap(p(7.0)).flex_none().rounded(p(8.0)).cursor_pointer().soft().hover(|s| s.bg(WASH)).focusable(true).accessible(true).role(AccessibilityRole::Button).label(t.clone()).text_color(if busy { INK2 } else { WARN })
            .on_press(move || b.sh.panel_by(&me, 330.0, move || view().p(p(5.0)).child(dynamic(move || listed(b)))))
            .child(if busy { spinner(12.0).into_element() } else { icon("alert", 14.0).into_element() }).child(say(t, 550, 12.5, 18.75)))
    })
}
fn listed(b: Bench) -> Vec<AnyElement> {
    let all = notes(b);
    let title = |t: &'static str, warn: bool| row().h(p(31.0)).px(p(10.0)).child(say(t, 650, 12.0, 18.0).text_color(if warn { WARN } else { INK2 })).into_element();
    let why = |t: String| say(t, 450, 12.5, 18.75).text_color(INK2).px(p(10.0)).pb(p(8.0)).into_element();
    let one = |n: &Note| {
        let (k, tip) = (n.k, n.at.as_ref().map_or(if n.had { String::new() } else { "No results yet".into() }, |t| ago(t)));
        tap("", n.name.clone(), None, move || {
            b.sh.shut();
            b.show_tile(k);
        }).child(say(tip, 500, 12.0, 18.0).text_color(INK3).flex_none()).into_element()
    };
    let (busy, bad): (Vec<&Note>, Vec<&Note>) = (all.iter().filter(|n| n.busy).collect(), all.iter().filter(|n| n.error.is_some()).collect());
    let mut out = Vec::new();
    if !busy.is_empty() {
        out.push(title("Updating now", false));
        out.extend(busy.iter().map(|n| one(n)));
    }
    if !bad.is_empty() {
        out.push(title("Could not update", true));
        let mut told: Vec<&String> = Vec::new();
        for m in bad.iter().filter_map(|n| n.error.as_ref()) {
            if !told.contains(&m) {
                told.push(m);
                out.push(why(m.clone()));
                out.extend(bad.iter().filter(|n| n.error.as_ref() == Some(m)).map(|n| one(n)));
            }
        }
    }
    if out.is_empty() {
        out.push(say("All cards are up to date.", 450, 13.0, 19.5).text_color(INK2).p(p(10.0)).into_element());
    }
    out
}

pub const UNITS: [(&str, &str); 6] = [("", "Card default"), ("day", "Day"), ("week", "Week"), ("month", "Month"), ("quarter", "Quarter"), ("year", "Year")];

/// Satu saringan dashboard.
fn chip(b: Bench, x: Value, edit: bool) -> View {
    let id = x["id"].as_str().unwrap_or_default().to_string();
    let (mine, set) = (id.clone(), id.clone());
    let now = computed(move || b.picked.with(|m| m.get(&mine).cloned().unwrap_or_default()));
    let put: Rc<dyn Fn(Value)> = Rc::new(move |v| b.picked.update(|m| lay(m, &set, &v)));
    let clear = put.clone();
    let shown = value_chip(b, &x, (x["name"].as_str().unwrap_or_default().to_string(), true), now, put, move || clear(Value::Null));
    shown.when(edit, |v| v.child(tool("Edit filter", 26.0, icon("sliders", 13.0)).mr(p(3.0)).on_press(move || gear(b, id.clone()))))
}
/// Isi sebuah saringan dalam beberapa kata.
pub fn told(v: &Value, numeric: bool) -> String {
    match v.as_str() {
        Some(u) => UNITS.iter().find(|x| x.0 == u).map_or(u.into(), |x| x.1.to_lowercase()),
        None => cond_text(v["op"].as_str().unwrap_or_default(), v["args"].as_array().map_or(&[], Vec::as_slice), numeric),
    }
}
/// Filter yang sedang dipakai, untuk ditulis di gambarnya supaya tidak menyesatkan. keep: filter mana saja yang ikut.
fn chosen(b: Bench, keep: impl Fn(&Value) -> bool) -> String {
    b.params.with_untracked(|all| b.picked.with_untracked(|m| all.iter().filter(|x| keep(x)).filter_map(|x| {
        let v = m.get(x["id"].as_str()?).filter(|v| is_set(v))?;
        Some(format!("{}: {}", x["name"].as_str().unwrap_or_default(), told(v, x["type"] == "number")))
    }).collect::<Vec<_>>().join("  \u{b7}  ")))
}
/// Salin satu kartu, hanya dengan filter yang memang memengaruhinya.
pub fn shoot_one(b: Bench, c: &Cell, title: String, room: (f64, f64)) {
    let state = c.state.get_untracked();
    let Some(chart) = state.chart.filter(|_| !state.busy) else { return shot::wait(b.sh, 1) };
    let unit = c.tile.with_untracked(|t| b.params.with_untracked(|p| b.picked.with_untracked(|m| !asked(t, p, m).0["unit"].is_null())));
    let note = chosen(b, |x| if x["type"] == "unit" { unit } else { !state.missed.iter().any(|n| x["name"] == n.as_str()) });
    shot::copy(b.sh, shot::Words { title, note, page: false }, shot::lone(&chart, room, c.seen));
}
/// Salin tab yang terbuka sebagai gambar.
fn shoot(b: Bench) {
    let (at, wide) = untracked(|| (b.tab.get(), broad()));
    let cells: Vec<Cell> = b.cells.with_untracked(|l| l.iter().filter(|c| at.is_none() || c.tile.with_untracked(|t| t.tab == at)).cloned().collect());
    let left = cells.iter().filter(|c| c.state.with_untracked(|s| s.busy)).count();
    if left > 0 {
        return shot::wait(b.sh, left);
    }
    let (spots, tall) = place(&cells.iter().map(|c| c.tile.with_untracked(|t| slight(t))).collect::<Vec<_>>(), wide);
    let mut g = Sketch::default();
    for (c, (x, y, w, h)) in cells.iter().zip(spots) {
        let (tile, state) = (c.tile.get_untracked(), c.state.get_untracked());
        let late = state.at.as_ref().filter(|_| state.error.is_some()).map(|at| ("alert", ago(at), WARN));
        let age = late.or_else(|| untracked(|| aged(b.sh, &state.chart.as_ref()?.res.copies)).map(|(sign, t)| (sign, t, INK2)));
        g.place(shot::tile(&tile, state.chart.as_ref(), state.error.as_ref().map(|e| e.message.as_str()), &age, (w, h), c.seen), x, y);
    }
    let now = b.now.get_untracked();
    let tab = now.tabs.iter().find(|t| Some(&t.id) == at.as_ref()).map(|t| format!(" \u{b7} {}", t.text)).unwrap_or_default();
    shot::copy(b.sh, shot::Words { title: format!("{}{tab}", now.name), note: chosen(b, |_| true), page: true }, shot::Shot { sketch: g, w: wide, h: tall, foot: String::new() });
}
/// Isian untuk satu saringan, dengan penyunting yang sesuai jenisnya. calm: tanpa bingkai.
pub fn value_chip(b: Bench, x: &Value, (name, calm): (String, bool), now: Memo<Value>, save: Rc<dyn Fn(Value)>, clear: impl Fn() + 'static) -> View {
    let (sh, x) = (b.sh, Rc::new(x.clone()));
    let kind = x["type"].as_str().unwrap_or_default().to_string();
    let (unit, numeric) = (kind == "unit", kind == "number");
    param(name, calm, now, move |v| told(v, numeric), move |me| {
        let was = now.get_untracked();
        if unit {
            let one = |(k, l): (&'static str, &str)| {
                let save = save.clone();
                choice(l, was.as_str().unwrap_or_default() == k, move || save(k.into()))
            };
            return sh.menu_by(&me, UNITS.map(one).into());
        }
        let save = save.clone();
        let apply: Rc<dyn Fn(Value)> = Rc::new(move |v| {
            sh.shut();
            save(v);
        });
        let col = column(b, &x);
        sh.panel_by(&me, 320.0, move || {
            let (was, apply) = (was.clone(), apply.clone());
            view().child(dynamic(move || col.get().map_or_else(|| loading().h(p(160.0)), |c| fill(sh, c, was.clone(), apply.clone()))))
        });
    }, clear)
}
/// Kolom asal pilihan sebuah saringan. Baru dicari saat isiannya dibuka.
fn column(b: Bench, x: &Value) -> Signal<Option<Pick>> {
    let plain = |ty: &str| Pick { ty: ty.into(), ..Pick::default() };
    let within = b.within.with_untracked(|w| w.get(x["id"].as_str().unwrap_or_default()).cloned());
    if let Some(f) = x["field"].as_object().and_then(|f| serde_json::from_value(f.clone().into()).ok()) {
        return signal(Some(Pick { within, ..Pick::of(Value::Null, &f) }));
    }
    let field = match (x["type"].as_str(), x["field"].as_i64()) {
        (Some("text"), Some(f)) => f,
        (Some("date"), _) => return signal(Some(plain("datetime"))),
        (Some("number"), _) => return signal(Some(plain("float"))),
        _ => return signal(Some(plain("text"))),
    };
    let col = signal(None);
    spawn(async move {
        let asks: Vec<Value> = b.now.with_untracked(|b| b.tiles.iter().filter_map(|t| t.card.as_ref().map(|c| c.ask.clone())).collect());
        let mut seen = Vec::new();
        for ask in asks {
            let db = db_of(&ask);
            if seen.contains(&db) {
                continue;
            }
            seen.push(db);
            _ = b.book_for(&json!({ "query": { "db": db } })).await;
            if let Some(f) = b.books.with_untracked(|s| s.get(&db)?.field(field).map(|(_, f)| Pick::of(Value::Null, f))) {
                return col.set(Some(Pick { within, ..f }));
            }
        }
        col.set(Some(Pick { ty: "text".into(), ..Pick::default() }));
    });
    col
}
