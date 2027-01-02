//! Halaman pertanyaan: susun di kiri, hasilnya langsung terlihat di kanan.
use crate::app::{Page, Shell, slim};
use crate::bind::wanted;
use crate::shot;
use crate::tile::{Hover, Seen, downloads, plotted};
use crate::copies::own;
use crate::data::{Card, Cited, Col, Fail, Res, Schema, Target, Wire, get, post, put, run_on};
use crate::display::display;
use crate::drill::{pin, pinned, same_ref, ways};
use crate::files::used_copies;
use crate::filter::editor;
use crate::folder::sheet;
use crate::format::{Fmt, count, num, number, show, when as clock};
use crate::hunt::{columns, link, top};
use crate::look::*;
use crate::model::{Chart, aimed, chart, forget, is_kpi};
use crate::over::{Go, Row, away, groups, item, risky};
use crate::pivot::{kept, pivot_panel};
use crate::plot::Dot;
use crate::query::list;
use crate::query::*;
use crate::recipe::{recipe, sources};
use crate::saves::*;
use crate::soft::*;
use crate::sql;
use crate::table::{Acts, Hooks, pivot, table};
use crate::ui::*;
use crate::vars;
use nsh_core::keymap::{OverFocused, When};
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// Catatan halaman ini di jejak: {id, ask, viz, vars}. Yang sama dengan simpanannya cukup nomornya.
/// sql: SQL baru, di database `db` kalau ada. run: hasil terjemahan yang langsung dijalankan. again: tadi sudah dijalankan.
pub type Draft = Rc<RefCell<Value>>;

/// Versi lama yang sedang dilihat.
pub struct Old {
    pub at: String,
    pub name: String,
    pub about: Option<String>,
    pub ask: Value,
    pub viz: Value,
    pub cols: Vec<Col>,
    /// Isi halaman sebelum versi ini dibuka.
    back: Kept,
}
/// Pertanyaan, pilihan tampilan, dan isian variabelnya.
type Kept = (Value, Value, Value);

/// Semua keadaan satu halaman pertanyaan.
#[derive(Clone, Copy)]
pub struct Desk {
    pub sh: Shell,
    pub ask: Signal<Value>,
    pub viz: Signal<Value>,
    /// Isian variabel SQL, menurut namanya.
    pub vars: Signal<Value>,
    /// Ditulis dengan SQL.
    pub hand: Memo<bool>,
    pub pen: sql::Pen,
    /// Pertanyaan tersimpan yang dipakai di dalam SQL-nya.
    pub used: Signal<Rc<Vec<Cited>>>,
    /// Isi database asalnya.
    pub book: Signal<Option<Rc<Book>>>,
    pub groups: Memo<Rc<Vec<Group>>>,
    pub card: Signal<Option<Rc<Card>>>,
    pub old: Signal<Option<Rc<Old>>>,
    past: Signal<Vec<(Value, Value)>>,
    pub res: Signal<Option<Rc<Res>>>,
    /// Pertanyaan yang menghasilkan `res`.
    ran: Signal<Value>,
    /// Yang sedang tergambar.
    shown: Signal<Option<Rc<Chart>>>,
    /// Pertanyaan yang diminta jadi garis target, dan jawaban terakhirnya.
    want: Memo<Option<Value>>,
    pub target: Signal<Option<(Value, Rc<Target>)>>,
    /// Permintaan target yang terakhir. Jawaban dari permintaan sebelumnya diabaikan.
    asks: Signal<u32>,
    fail: Signal<Option<Fail>>,
    pub busy: Signal<bool>,
    turn: Signal<u32>,
    wire: Signal<Rc<RefCell<Wire>>>,
    pub panel: Signal<bool>,
    /// Panel kiri terbuka, dan sedang menampilkan baris, kolom, dan nilainya.
    pub side: Signal<bool>,
    pub cross: Signal<bool>,
    pub seen: Seen,
    /// Tempat hasilnya di layar.
    room: Signal<(f64, f64)>,
    peek: Signal<bool>,
    changed: Memo<bool>,
    /// Pekerjaan yang dimulai dari sebuah tombol tetap jalan selama halamannya terbuka.
    own: Owner,
}

pub fn plain(v: &Value) -> Value {
    if v.is_object() { v.clone() } else { json!({}) }
}
/// Nomor database yang dipakai sebuah pertanyaan.
pub fn db_of(ask: &Value) -> i64 {
    ask["query"]["db"].as_i64().or(ask["native"]["db"].as_i64()).unwrap_or(0)
}
/// Isi database, beserta pertanyaan tersimpan yang dipakai sebagai sumber. had: yang sudah terbaca sebelumnya.
pub async fn book_of(had: Option<Rc<Book>>, ask: &Value) -> Result<Rc<Book>, Fail> {
    let (q, db) = (&ask["query"], db_of(ask));
    let ids: Vec<i64> = std::iter::once(&q["source"]).chain(list(q, "joins").iter().map(|j| &j["source"])).filter_map(|s| s["card"].as_i64()).collect();
    let had = had.filter(|b| b.source.id == db);
    if let Some(b) = had.as_ref().filter(|b| ids.iter().all(|c| b.cards.contains_key(c))) {
        return Ok(b.clone());
    }
    let mut b = match had {
        Some(b) => (*b).clone(),
        None => Book::new(get::<Schema>(format!("/api/sources/{db}/schema")).await?),
    };
    for id in ids {
        if !b.cards.contains_key(&id) {
            b.cards.insert(id, get(format!("/api/cards/{id}")).await?);
        }
    }
    Ok(Rc::new(b))
}
/// Kedua pertanyaan memakai tabel yang sama.
fn from_same(a: &Value, b: &Value) -> bool {
    db_of(a) == db_of(b) && ["source", "joins"].iter().all(|k| a["query"][*k] == b["query"][*k])
}
/// Isi tabel di server baru dikenali Tilik saat tabelnya dipakai. Benar kalau ada yang baru dikenali, jadi kolomnya perlu
/// dibaca lagi. Kegagalannya diabaikan, karena tabelnya tetap bisa dipakai.
async fn study(ask: &Value) -> bool {
    let q = &ask["query"];
    let ids: Vec<i64> = std::iter::once(&q["source"]).chain(list(q, "joins").iter().map(|j| &j["source"])).filter_map(|s| s["table"].as_i64()).collect();
    !ids.is_empty() && post::<Value>("/api/tables/study", json!({ "tables": ids })).await.is_ok_and(|v| v["new"] == true)
}
/// Jenis isi tiap kolom rumus.
pub async fn types_of(ask: &Value) -> Types {
    let q = &ask["query"];
    let names: Vec<&str> = list(q, "custom").iter().filter_map(|c| c["name"].as_str()).collect();
    if names.is_empty() {
        return Types::new();
    }
    let cols: Vec<Value> = names.iter().map(|n| json!({ "custom": n })).collect();
    let body = json!({ "ask": tidy(&json!({ "query": { "db": q["db"], "source": q["source"], "joins": q["joins"], "custom": q["custom"], "columns": cols } })) });
    let got: Value = post("/api/check", body).await.unwrap_or_default();
    names.iter().enumerate().filter_map(|(i, n)| Some((n.to_string(), got["cols"][i]["ty"].as_str()?.to_string()))).collect()
}

impl Desk {
    fn new(sh: Shell, card: Option<Card>, draft: Draft) -> Desk {
        let start = draft.borrow().clone();
        let first = |k: &str, saved: fn(&Card) -> &Value| if start["ask"].is_object() { start[k].clone() } else { card.as_ref().map(|c| saved(c).clone()).unwrap_or_default() };
        let (ask, viz, vars) = (signal(first("ask", |c| &c.ask)), signal(plain(&first("viz", |c| &c.viz))), signal(plain(&start["vars"])));
        let hand = computed(move || ask.with(|a| a["native"].is_object()));
        let card = signal_with(card.map(Rc::new), SignalEquals::Never);
        let old = signal_with(None::<Rc<Old>>, SignalEquals::Never);
        let (book, types) = (signal_with(None::<Rc<Book>>, SignalEquals::Never), signal(Types::new()));
        let groups = computed(move || Rc::new(ask.with(|a| book.with(|b| b.as_ref().filter(|b| a["query"]["db"] == b.source.id).map_or(Vec::new(), |b| types.with(|t| columns_of(&a["query"], b, t)))))));
        let same = move |c: &Card| ask.with(|a| tidy(a) == tidy(&c.ask)) && viz.with(|v| *v == plain(&c.viz));
        let changed = computed(move || old.with(|o| o.is_some()) || card.with(|c| c.as_ref().is_none_or(|c| !same(c))));
        let wire = Rc::new(RefCell::new(Wire::default()));
        let d = Desk {
            sh, ask, viz, vars, hand, pen: component_ref(), used: signal(Rc::default()), book, groups, card, old, changed,
            past: signal(Vec::new()), res: signal_with(None, SignalEquals::Never), ran: signal(Value::Null), shown: signal_with(None, SignalEquals::Never), want: computed(move || viz.with(wanted)), target: signal_with(None, SignalEquals::Never), asks: signal(0), fail: signal(None), busy: signal(false), turn: signal(0),
            wire: signal_with(wire.clone(), SignalEquals::Never), panel: signal(false), side: signal(SIDE.get() && !untracked(slim)), cross: signal(CROSS.get()), seen: Seen::new(), room: signal((0.0, 0.0)), peek: signal(false), own: Owner::current(),
        };
        spawn(sh.read_copies());
        sh.on_renewed(move |r| d.res.with(|x| x.as_ref().is_some_and(|x| r.has(&x.copies))), move |_| d.run());
        // Kolom tabel di "My files" bisa ikut berubah.
        sh.on_renewed(move |_| sh.files() == Some(d.db()), move |_| {
            let a = ask.get();
            spawn(async move {
                if let Ok(b) = book_of(None, &a).await && ask.with_untracked(|n| db_of(n) == db_of(&a)) {
                    book.set(Some(b));
                }
            });
        });
        // Yang menentukan isi database yang dibutuhkan, dan jenis kolom rumusnya.
        let part = move |keys: &'static [&'static str]| computed(move || ask.with(|a| (db_of(a), keys.iter().map(|k| a["query"][*k].clone()).collect::<Vec<_>>())));
        let (from, made) = (part(&["source", "joins"]), part(&["source", "joins", "custom"]));
        effect(move || {
            from.get();
            let a = ask.get_untracked();
            spawn(async move {
                let had = book.get_untracked();
                match book_of(had.clone(), &a).await {
                    Ok(b) if had.is_none_or(|h| !Rc::ptr_eq(&h, &b)) && ask.with_untracked(|n| db_of(n) == db_of(&a)) => book.set(Some(b)),
                    Ok(_) => {}
                    Err(e) => return d.fail.set(Some(e)),
                }
                if study(&a).await
                    && let Ok(b) = book_of(None, &a).await
                    && ask.with_untracked(|n| from_same(n, &a))
                {
                    book.set(Some(b));
                    // Hasil yang sudah tampil dibaca sebelum jenis kolomnya pasti. Di Oracle, tanggalnya masih ditulis dengan jam.
                    d.run();
                }
            });
        });
        effect(move || {
            made.get();
            let a = ask.get_untracked();
            spawn(async move { types.set(types_of(&a).await) });
        });
        // Jalan sendiri setiap kali pertanyaannya berubah. SQL hanya jalan kalau diminta.
        let key = computed(move || ask.with(tidy));
        effect(move || {
            if hand.get() {
                return;
            }
            let a = key.get();
            spawn(async move {
                if d.ran.with_untracked(|r| !r.is_null()) {
                    timer(Duration::from_millis(90)).await;
                }
                if key.with_untracked(|k| *k == a) {
                    d.run();
                }
            });
        });
        // Sinyalnya sudah tidak ada saat halamannya dibersihkan, jadi sambungannya dipegang langsung.
        cleanup(move || wire.borrow().cut());
        effect(move || {
            let want = d.want.get();
            // Target yang dibuang tidak disimpan, supaya angkanya dibaca lagi kalau dipasang lagi.
            if want.is_none() && d.target.with_untracked(|t| t.is_some()) {
                d.target.set(None);
            }
            if want.is_some() && d.target.with_untracked(|t| t.as_ref().map(|t| &t.0) != want.as_ref()) {
                d.aim();
            }
        });
        // Gambarnya baru diganti kalau hasilnya memang milik pertanyaan yang sekarang, supaya bentuk lama tidak berkedip.
        effect(move || {
            let (res, viz, peek) = (d.res.get(), viz.get(), d.peek.get());
            // Hasil SQL tetap terlihat selama SQL-nya diketik.
            let now = if hand.get() { d.ran.get_untracked() } else { key.get() };
            let Some(res) = res.filter(|_| d.ran.with_untracked(|r| *r == now)) else {
                return if hand.get_untracked() { d.shown.set(None) };
            };
            let viz = if peek { json!({ "type": "table", "formats": viz["formats"], "widths": viz["widths"], "rules": viz["rules"] }) } else { viz };
            let viz = d.target.with(|t| aimed(&viz, t.as_ref().filter(|t| d.want.with(|w| w.as_ref() == Some(&t.0))).map(|t| &*t.1)));
            // Lebar kolom sudah berubah di layar saat digeser.
            let bare = |v: &Value| {
                let mut v = v.clone();
                unset(&mut v, "widths");
                v
            };
            if d.shown.with_untracked(|s| s.as_ref().is_some_and(|c| Rc::ptr_eq(&c.res, &res) && c.viz != viz && bare(&c.viz) == bare(&viz))) {
                return;
            }
            d.shown.set(Some(Rc::new(chart(res, &Card { viz, ask: now, ..Card::default() }, &d.name()))));
        });
        let free = start["run"] == true;
        if hand.get_untracked() {
            d.follow_vars();
            if (d.card.with_untracked(|c| c.is_some()) || free || start["again"] == true) && untracked(|| d.written()) {
                d.run();
            }
        }
        effect(move || {
            let back = old.with(|o| o.as_ref().filter(|o| d.intact(o)).map(|o| d.home(o)));
            let (ask, viz, vars) = back.unwrap_or_else(|| (ask.get(), viz.get(), vars.get()));
            let mut v = json!({});
            let saved = card.with(|c| c.as_ref().is_some_and(|c| {
                v["id"] = c.id.into();
                tidy(&ask) == tidy(&c.ask) && viz == plain(&c.viz)
            }));
            if !saved {
                (v["ask"], v["viz"]) = (tidy(&ask), viz);
            }
            if vars.as_object().is_some_and(|o| !o.is_empty()) {
                v["vars"] = vars;
            }
            if free {
                v["run"] = true.into();
            } else if hand.get() && d.ran.with(|r| *r == v["ask"]) {
                v["again"] = true.into();
            }
            *draft.borrow_mut() = v;
            sh.mark();
        });
        // Versi lama yang hanya dilihat boleh ditinggalkan tanpa ditanya.
        sh.guard.set(Some(Rc::new(move || card.with(|c| c.as_ref().map_or_else(|| hand.get() && !free && d.sql().trim().chars().count() > 40, |c| old.with(|o| match o {
            Some(o) if d.intact(o) => tidy(&o.back.0) != tidy(&c.ask) || o.back.1 != plain(&c.viz),
            Some(_) => true,
            None => !same(c),
        }))))));
        d
    }
    fn intact(&self, o: &Old) -> bool {
        self.ask.with(|a| tidy(a) == tidy(&o.ask)) && self.viz.with(|v| *v == o.viz)
    }
    /// Isi halaman sebelum sebuah versi lama dibuka. Isian yang diubah selama melihatnya ikut dibawa kembali.
    fn home(&self, o: &Old) -> Kept {
        let (ask, viz, mut vars) = o.back.clone();
        let (now, came) = (self.vars.get(), vars::carried(&ask, &o.ask, &vars));
        for (k, def) in ask["native"]["vars"].as_object().into_iter().flatten() {
            if o.ask["native"]["vars"][k]["type"] == def["type"] && now.get(k) != came.get(k) {
                match now.get(k) {
                    Some(v) => vars[k] = v.clone(),
                    None => unset(&mut vars, k),
                }
            }
        }
        (ask, viz, vars)
    }
    /// Nama untuk mengingat warnanya.
    pub fn name(&self) -> String {
        self.card.with_untracked(|c| c.as_ref().and_then(|c| c.id)).map_or("draft".into(), |id| id.to_string())
    }
    pub fn book(&self) -> Option<Rc<Book>> {
        self.book.get_untracked()
    }
    pub fn query(&self) -> Value {
        self.ask.with_untracked(|a| a["query"].clone())
    }
    pub fn columns(&self) -> Rc<Vec<Group>> {
        self.groups.get_untracked()
    }
    /// Kerjakan sesuatu yang tidak ikut berhenti saat tombolnya hilang dari layar.
    pub fn work(&self, f: impl Future<Output = ()> + 'static) {
        self.own.run(|| _ = spawn(f));
    }
    /// Baca kolom sebuah pertanyaan tersimpan yang baru dipilih sebagai sumber.
    pub async fn learn(&self, id: i64) -> Result<(), Fail> {
        let card = crate::recipe::card(id).await?;
        self.book.update(|b| if let Some(b) = b {
            Rc::make_mut(b).cards.insert(id, card);
        });
        Ok(())
    }

    // Mengubah

    fn remember(&self) {
        let now = (self.ask.get_untracked(), self.viz.get_untracked());
        self.past.update(|l| {
            l.push(now);
            if l.len() > 60 {
                l.remove(0);
            }
        });
    }
    /// fresh: sumber datanya berganti, jadi pilihan tampilannya dimulai dari awal.
    pub fn set_query(&self, q: Value, fresh: bool) {
        // Bentuk yang dipilih hanya bertahan kalau kelompok dan banyaknya hitungan masih sama.
        let form = |q: &Value| (list(q, "aggs").len(), list(q, "groups").iter().map(|g| (g["col"].clone(), g["bucket"].as_str().is_some_and(|b| b.contains("_of_")))).collect::<Vec<_>>());
        let swap = fresh || form(&q) != form(&self.query());
        self.remember();
        batch(|| {
            if swap {
                let old = self.query();
                self.viz.update(|v| {
                    if fresh {
                        return *v = json!({});
                    }
                    // Tabel silang yang disusun sendiri tetap tabel silang selama masih ada kelompoknya.
                    let mine = v["across"].as_u64().map(|k| kept(&old, &q, k as usize)).filter(|_| list(&q, "groups").iter().any(|g| list(&old, "groups").iter().any(|o| same_ref(&o["col"], &g["col"]))));
                    let stay = mine.is_some() && v["type"] == "pivot";
                    ["type", "x", "y", "by", "colors"].iter().filter(|k| **k != "type" || !stay).for_each(|k| unset(v, k));
                    match mine {
                        Some(k) => v["across"] = k.into(),
                        None => unset(v, "across"),
                    }
                });
            }
            self.ask.set(json!({ "query": q }));
        });
    }
    /// Susunan tabel silang yang baru. across: banyaknya kelompok terakhir yang jadi kolom.
    pub fn set_cross(&self, q: Value, across: usize) {
        self.remember();
        batch(|| {
            self.peek.set(false);
            self.viz.update(|v| {
                ["type", "x", "y", "by", "colors", "pivotCol", "across"].iter().for_each(|k| unset(v, k));
                if !list(&q, "groups").is_empty() {
                    (v["type"], v["across"]) = ("pivot".into(), across.into());
                }
            });
            self.ask.set(json!({ "query": q }));
        });
    }
    pub fn set_viz(&self, viz: Value) {
        self.remember();
        batch(|| {
            self.peek.set(false);
            self.viz.set(viz);
        });
    }
    fn undo(&self) {
        let mut had = None;
        self.past.update(|l| had = l.pop());
        if let Some((mut ask, viz)) = had {
            // Ketikan SQL dibatalkan di penyuntingnya sendiri, jadi yang kembali di sini hanya pengaturannya.
            if self.hand.get_untracked() {
                ask["native"]["sql"] = self.ask.with_untracked(|a| a["native"]["sql"].clone());
            }
            self.put_back(ask, viz);
        }
    }
    fn put_back(&self, ask: Value, viz: Value) {
        batch(|| {
            self.ask.set(ask);
            self.viz.set(viz);
        });
    }
    fn add_filter(&self, f: Value) {
        let mut q = self.query();
        q["filters"] = list(&q, "filters").iter().cloned().chain([f]).collect();
        self.set_query(q, false);
    }

    // SQL

    pub fn sql(&self) -> String {
        self.ask.with(|a| a["native"]["sql"].as_str().unwrap_or_default().into())
    }
    fn written(&self) -> bool {
        self.ask.with(|a| a["native"]["sql"].as_str().is_some_and(|s| !s.trim().is_empty()))
    }
    pub fn write(&self, t: String) {
        self.ask.update(|a| a["native"]["sql"] = t.into());
    }
    /// Sisipkan sebuah nama di tempat kursornya.
    pub fn put_in(&self, t: &str) {
        if let Some(api) = self.pen.api::<nsh_base::editor::EditorApi>() {
            api.insert(t.to_string());
            api.focus();
        }
    }
    pub fn db(&self) -> i64 {
        self.ask.with(db_of)
    }
    pub fn set_db(&self, db: i64) {
        self.ask.update(|a| a["native"]["db"] = db.into());
    }
    /// Pengaturan semua variabelnya, menurut urutan kemunculannya.
    pub fn vars_of(&self) -> Vec<(String, Value)> {
        self.ask.with(|a| {
            let sql = a["native"]["sql"].as_str().unwrap_or_default();
            let mut all: Vec<_> = a["native"]["vars"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), v.clone())).collect();
            all.sort_by_cached_key(|(k, _)| sql.split("{{").skip(1).position(|t| t.trim_start().strip_prefix(k.as_str()).is_some_and(|t| t.trim_start().starts_with("}}"))));
            all
        })
    }
    /// Ganti satu pengaturan sebuah variabel. Null menghapusnya.
    pub fn set_var(&self, name: &str, k: &str, v: Value) {
        self.remember();
        batch(|| {
            self.ask.update(|a| {
                let of = &mut a["native"]["vars"][name];
                if k == "type" {
                    unset(of, "default");
                }
                if v.is_null() { unset(of, k) } else { of[k] = v }
            });
            // Isian lama belum tentu cocok dengan jenis yang baru.
            if k == "type" {
                self.fill(name, None);
            }
        });
    }
    /// Isi sebuah variabel di atas hasilnya. Hasilnya langsung ikut.
    pub fn fill(&self, name: &str, v: Option<Value>) {
        if self.vars.with_untracked(|o| o.get(name) == v.as_ref()) {
            return;
        }
        self.vars.update(|o| match v {
            Some(v) => o[name] = v,
            None => unset(o, name),
        });
    }
    /// Cocokkan daftar variabel dengan yang tertulis di SQL-nya, dan jalankan lagi setiap kali isiannya berubah.
    fn follow_vars(&self) {
        let d = *self;
        let text = computed(move || d.ask.with(|a| (a["native"]["db"].clone(), a["native"]["sql"].clone())));
        effect(move || {
            let (db, sql) = text.get();
            set_timeout(Duration::from_millis(300), move || {
                let (db, sql) = (db.clone(), sql.clone());
                d.work(async move {
                    let Ok(got) = post::<Value>("/api/check", json!({ "ask": { "native": { "db": db, "sql": sql } } })).await else { return };
                    // Jawaban untuk SQL yang sudah diubah lagi tidak dipakai.
                    if !d.ask.with_untracked(|a| a["native"]["sql"] == sql && a["native"]["db"] == db) {
                        return;
                    }
                    d.used.set(Rc::new(serde_json::from_value(got["cards"].clone()).unwrap_or_default()));
                    let names: Vec<&str> = list(&got, "vars").iter().filter_map(Value::as_str).collect();
                    let had = d.ask.with_untracked(|a| plain(&a["native"]["vars"]));
                    if had.as_object().is_none_or(|h| h.len() != names.len()) || names.iter().any(|n| had[*n].is_null()) {
                        let all: serde_json::Map<String, Value> = names.iter().map(|n| (n.to_string(), if had[*n].is_null() { json!({ "type": "text" }) } else { had[*n].clone() })).collect();
                        d.ask.update(|a| a["native"]["vars"] = all.into());
                    }
                });
            });
        });
        let first = Cell::new(true);
        effect(move || {
            d.vars.with(|_| ());
            if !first.replace(false) {
                d.run();
            }
        });
    }

    // Menjalankan

    pub fn run(&self) {
        let (d, a, vars, n) = (*self, self.ask.with_untracked(tidy), self.vars.get_untracked(), self.turn.get_untracked() + 1);
        self.wire.with_untracked(|w| w.borrow().cut());
        let wire = Wire::default();
        // Pertanyaan yang sama dijalankan lagi untuk mengambil angka terbaru, jadi targetnya ikut dibaca lagi.
        // SQL hanya jalan kalau diminta, jadi targetnya selalu ikut.
        if self.ran.with_untracked(|r| *r == a || !r.is_null() && self.hand.get_untracked()) {
            self.aim();
        }
        batch(|| {
            d.turn.set(n);
            d.wire.with_untracked(|w| *w.borrow_mut() = wire.clone());
            d.busy.set(true);
            d.fail.set(None);
        });
        self.work(async move {
            let got = run_on(&wire, json!({ "ask": a, "vars": vars })).await;
            if d.turn.get_untracked() != n {
                return;
            }
            batch(|| {
                d.busy.set(false);
                match got {
                    Ok(r) => {
                        d.ran.set(a);
                        d.res.set(Some(Rc::new(r)));
                    }
                    Err(e) => {
                        // Hasil SQL yang lama tidak lagi menjelaskan SQL yang sekarang.
                        if d.hand.get_untracked() {
                            d.res.set(None);
                        }
                        d.fail.set(Some(e));
                    }
                }
            });
        });
    }
    /// Baca angka untuk garis target dari pertanyaannya.
    fn aim(&self) {
        let (d, n, Some(want)) = (*self, self.asks.get_untracked() + 1, self.want.get_untracked()) else { return };
        d.asks.set(n);
        self.work(async move {
            let got = post::<Target>("/api/goal", want.clone()).await.unwrap_or_else(|e| Target { error: Some(e.message), ..Target::default() });
            if d.asks.get_untracked() == n && d.want.with_untracked(|w| w.as_ref() == Some(&want)) {
                d.target.set(Some((want, Rc::new(got))));
            }
        });
    }
    pub fn stop(&self) {
        self.turn.update(|n| *n += 1);
        self.wire.with_untracked(|w| w.borrow().cut());
        self.busy.set(false);
    }

    // Menyimpan

    fn title(&self) -> String {
        if let Some(c) = self.card.get() {
            return c.name.clone();
        }
        self.book.with(|b| b.as_ref().map_or("\u{2026}".into(), |b| self.ask.with(|a| self.groups.with(|g| auto_title(a, b, g)))))
    }
    /// meta: nama, keterangan, dan foldernya. id: simpan ke pertanyaan yang ini, bukan sebagai yang baru.
    pub async fn store(self, meta: Value, id: Option<i64>) -> Result<(), Fail> {
        let (ask, mut viz) = (self.ask.with_untracked(tidy), self.viz.get_untracked());
        let (card, old) = (self.card.get_untracked(), self.old.get_untracked());
        let mut res = self.res.get_untracked().filter(|_| self.ran.with_untracked(|r| *r == ask));
        let same = |a: &Value| tidy(a) == ask;
        // SQL yang belum dijalankan dijalankan dulu, supaya nama dan jenis kolomnya ikut tersimpan.
        if res.is_none() && self.hand.get_untracked() && !old.as_ref().is_some_and(|o| same(&o.ask)) && !card.as_ref().is_some_and(|c| same(&c.ask)) {
            res = run_on(&Wire::default(), json!({ "ask": ask, "vars": self.vars.get_untracked() })).await.ok().map(Rc::new);
        }
        if let Some(r) = &res {
            let made = chart(r.clone(), &Card { viz: viz.clone(), ask: ask.clone(), ..Card::default() }, &self.name());
            if viz["type"].is_null() {
                viz["type"] = made.opts.kind.clone().into();
            }
            if let Some(c) = made.colors() {
                viz["colors"] = c;
            }
        }
        let cols: Vec<Value> = match (&res, &old, &card) {
            (Some(r), ..) => r.cols.iter().map(Col::saved).collect(),
            (_, Some(o), _) if tidy(&o.ask) == ask => o.cols.iter().map(Col::saved).collect(),
            (_, _, Some(c)) if tidy(&c.ask) == ask => c.cols.iter().map(Col::saved).collect(),
            _ => Vec::new(),
        };
        let mut body = card.as_ref().map_or_else(|| json!({}), |c| json!({ "name": c.name, "description": c.description, "folder_id": c.folder_id }));
        for (k, v) in meta.as_object().into_iter().flatten() {
            body[k] = v.clone();
        }
        (body["ask"], body["viz"], body["cols"]) = (ask, viz, cols.into());
        let at = match id {
            Some(id) => put(format!("/api/cards/{id}"), body).await?,
            None => post("/api/cards", body).await?,
        }["id"].as_i64().or(id).unwrap_or(0);
        let fresh: Card = get(format!("/api/cards/{at}")).await?;
        self.sh.load_library();
        if id.is_none() {
            forget("draft");
        }
        let name = fresh.name.clone();
        batch(|| {
            self.put_back(fresh.ask.clone(), plain(&fresh.viz));
            self.card.set(Some(Rc::new(fresh)));
            self.old.set(None);
            self.past.set(Vec::new());
        });
        match id {
            Some(_) => self.sh.toast(if old.is_some() { "Version restored." } else { "Changes saved." }, false, None),
            None => self.sh.toast(format!("\"{name}\" saved."), false, Some(("Add to dashboard", Rc::new(move || self.to_board())))),
        }
        Ok(())
    }
    /// Ada yang bisa disimpan.
    fn ready(&self) -> bool {
        self.changed.get() && !(self.hand.get() && !self.written())
    }
    /// Tombol Save dan Ctrl+S.
    fn save(&self) {
        let d = *self;
        if self.book().is_none() || self.sh.dialog.with_untracked(|x| x.is_some()) || !untracked(|| self.ready()) {
            return;
        }
        match self.card.get_untracked().and_then(|c| c.id) {
            None => self.save_new(),
            Some(id) if untracked(|| self.changed.get()) => {
                let meta = self.old.with_untracked(|o| o.as_ref().map_or(Value::Null, |o| json!({ "name": o.name, "description": o.about })));
                self.work(async move {
                    if let Err(e) = d.store(meta, Some(id)).await {
                        d.sh.failed(&e);
                    }
                });
            }
            _ => {}
        }
    }
    fn save_new(&self) {
        let (d, card) = (*self, self.card.get_untracked());
        let name = card.as_ref().map_or_else(|| untracked(|| self.title()), |c| format!("{} (copy)", c.name));
        let keep = (!self.local()).then_some(false);
        save_form(self.sh, "Save peek", Meta { what: "peek", name, about: card.as_ref().and_then(|c| c.description.clone()), folder: card.map(|c| c.folder_id), keep }, move |m, keep| {
            d.work(async move {
                match d.store(m, None).await {
                    Ok(()) => {
                        d.sh.dialog.set(None);
                        d.keep(keep);
                    }
                    Err(e) => d.sh.failed(&e),
                }
            });
        });
    }
    /// Pertanyaannya membaca "My files", jadi tidak perlu disalin ke sana.
    fn local(&self) -> bool {
        self.book.with_untracked(|b| b.as_ref().is_some_and(|b| b.source.kind == "uploads"))
    }
    /// Buat atau hapus salinan pertanyaan ini. None: biarkan seperti sekarang.
    fn keep(&self, on: Option<bool>) {
        let sh = self.sh;
        let (Some(on), Some((id, name))) = (on, self.card.with_untracked(|c| c.as_ref().and_then(|c| Some((c.id?, c.name.clone()))))) else { return };
        sh.keep_on(async move { if on { sh.keep_copy(id, name).await } else { _ = sh.drop_copy(id, name).await } });
    }
    /// Ganti nama, keterangan, atau foldernya saja. Isi yang belum disimpan tidak ikut.
    fn meta(&self, patch: Value, keep: Option<bool>) {
        let (d, Some(c)) = (*self, self.card.get_untracked()) else { return };
        let mut next = (*c).clone();
        let mut body = json!({ "name": c.name, "description": c.description, "folder_id": c.folder_id, "ask": c.ask, "viz": c.viz, "cols": c.cols.iter().map(Col::saved).collect::<Vec<_>>() });
        for (k, v) in patch.as_object().into_iter().flatten() {
            body[k] = v.clone();
        }
        (next.name, next.description, next.folder_id) = (body["name"].as_str().unwrap_or_default().into(), body["description"].as_str().map(String::from), body["folder_id"].as_i64());
        self.work(async move {
            match put(format!("/api/cards/{}", c.id.unwrap_or(0)), body).await {
                Ok(_) => {
                    d.card.set(Some(Rc::new(next)));
                    d.sh.dialog.set(None);
                    d.sh.load_library();
                    d.keep(keep);
                }
                Err(e) => d.sh.failed(&e),
            }
        });
    }
    fn to_board(&self) {
        if let Some(c) = self.card.get_untracked() {
            add_to_board(self.sh, c);
        }
    }

    // Versi lama

    fn look_at(&self, v: Value) {
        let d = *self;
        self.work(async move {
            // Versi yang sumber datanya sudah dihapus gagal di sini, sebelum halamannya diganti.
            if let Err(mut e) = book_of(d.book(), &v["ask"]).await {
                if e.code == 404 {
                    e = Fail { message: "This version can't be opened because the data it uses was deleted.".into(), detail: None, code: 404 };
                }
                return d.sh.failed(&e);
            }
            d.leave_old(move || {
                forget(&d.name());
                let text = |k: &str| v[k].as_str().map(String::from);
                let back = d.old.with_untracked(|o| o.as_ref().map(|o| o.back.clone())).unwrap_or_else(|| (d.ask.get_untracked(), d.viz.get_untracked(), d.vars.get_untracked()));
                let o = Old { at: text("at").unwrap_or_default(), name: text("name").unwrap_or_default(), about: text("description"), ask: v["ask"].clone(), viz: plain(&v["viz"]), cols: serde_json::from_value(v["cols"].clone()).unwrap_or_default(), back };
                let vars = vars::carried(&d.ask.get_untracked(), &o.ask, &d.vars.get_untracked());
                batch(|| {
                    d.put_back(o.ask.clone(), o.viz.clone());
                    d.vars.set(vars);
                    d.past.set(Vec::new());
                    d.old.set(Some(Rc::new(o)));
                });
                d.rerun();
                d.sh.dialog.set(None);
            });
        });
    }
    /// Versi lama yang sudah diubah ditanyakan dulu sebelum ditinggalkan.
    fn leave_old(&self, then: impl Fn() + 'static) {
        if untracked(|| self.old.with(|o| o.as_ref().is_none_or(|o| self.intact(o)))) {
            then();
        } else {
            self.sh.confirm("Discard changes?", "Your changes to this version will be lost.", "Discard changes", then);
        }
    }
    fn back_to_now(&self) {
        let d = *self;
        self.leave_old(move || {
            let Some(o) = d.old.get_untracked() else { return };
            forget(&d.name());
            let (ask, viz, vars) = untracked(|| d.home(&o));
            batch(|| {
                d.old.set(None);
                d.put_back(ask, viz);
                d.vars.set(vars);
                d.past.set(Vec::new());
            });
            d.rerun();
        });
    }

    /// SQL yang diganti seluruhnya langsung dijalankan.
    fn rerun(&self) {
        if self.hand.get_untracked() && untracked(|| self.written()) {
            self.run();
        }
    }

    // Menu

    fn view_sql(&self) {
        let d = *self;
        self.work(async move {
            match post::<Value>("/api/sql", json!({ "ask": d.ask.with_untracked(tidy), "vars": d.vars.get_untracked() })).await {
                Ok(v) => {
                    let sql = v["sql"].as_str().unwrap_or_default().to_string();
                    if d.hand.get_untracked() {
                        return d.sh.sql("SQL that runs", sql);
                    }
                    let mut viz = d.viz.get_untracked();
                    ["x", "y", "by"].iter().for_each(|k| unset(&mut viz, k));
                    let (to, saved) = (json!({ "ask": { "native": { "db": d.query()["db"], "sql": sql, "vars": {} } }, "viz": viz, "run": true }), d.card.with_untracked(|c| c.is_some()));
                    d.sh.sql_with("SQL that runs", sql, Some(("Convert to SQL", Rc::new(move || {
                        let to = Page::draft(to.clone());
                        // Pertanyaan yang belum disimpan bisa dibuka lagi dengan tombol kembali.
                        if saved { d.sh.go(to) } else { d.sh.hop(to) }
                    }))));
                }
                Err(e) => d.sh.failed(&e),
            }
        });
    }
    fn more(&self, e: &PressEvent) {
        let d = *self;
        let (card, old, changed) = (self.card.get_untracked(), self.old.with_untracked(|o| o.is_some()), untracked(|| self.changed.get()));
        // SQL yang ditulis sendiri baru berbeda dari yang dijalankan kalau memakai pertanyaan lain.
        let sql = if !self.hand.get_untracked() { Some("View SQL") } else { self.used.with_untracked(|u| !u.is_empty()).then_some("View full SQL") }.map(|name| item("sql", name, move || d.view_sql()));
        let (mut out, mut own, mut gone) = (Vec::new(), Vec::new(), Vec::new());
        if let Some(c) = card {
            let id = c.id.unwrap_or(0);
            let mine = crate::data::Item { kind: "card".into(), id, name: c.name.clone(), folder_id: c.folder_id, ..Default::default() };
            let (m, t) = (mine.clone(), mine);
            let (kept, local) = (untracked(|| d.sh.copy_of(id)).is_some(), self.local());
            out.push(item("board", "Add to dashboard", move || d.to_board()));
            if !old && !local && !kept {
                let name = c.name.clone();
                out.push(item("database", "Keep a copy on this computer", move || d.sh.keep_on(d.sh.offer_copy(id, name.clone()))));
            }
            if changed && !old {
                let c = c.clone();
                own.push(item("restore", "Revert to saved", move || {
                    d.put_back(c.ask.clone(), plain(&c.viz));
                    d.past.set(Vec::new());
                    d.rerun();
                }));
            }
            if !old {
                let keep = (kept || !local).then_some(kept);
                own.push(item("pencil", "Name and description", move || save_form(d.sh, "Name and description", Meta { what: "peek", name: c.name.clone(), about: c.description.clone(), folder: Some(c.folder_id), keep }, move |m, keep| d.meta(m, keep))));
            }
            own.extend([item("copy", "Save as new", move || d.save_new()), item("folder", "Move to folder", move || d.sh.move_to(&m)), item("history", "Version history", move || history(d.sh, "card", id, move |v| d.look_at(v)))]);
            gone.push(risky("trash", "Move to trash", move || d.sh.trash(&t, move || {
                d.sh.guard.set(None);
                d.sh.go(Page::Folder(None));
            })));
        }
        out.extend(sql);
        self.sh.menu_under(e, 34.0, 34.0, true, groups([out, own, gone]));
    }
    /// Salin hasilnya sebagai gambar, beserta filter atau isi variabelnya.
    fn shoot(&self) {
        let (d, Some(c)) = (*self, self.shown.get_untracked()) else { return };
        if d.busy.get_untracked() {
            return shot::wait(d.sh, 0);
        }
        let note = untracked(|| if d.hand.get() { vars::said(d) } else {
            d.ask.with(|a| d.groups.with(|g| list(&a["query"], "filters").iter().map(|f| filter_text(f, g)).collect::<Vec<_>>()))
        });
        shot::copy(d.sh, shot::Words { title: untracked(|| d.title()), note: note.join("  \u{b7}  "), page: false }, shot::answer(&c, d.room.get_untracked(), d.seen));
    }
    fn download(&self, e: &PressEvent, w: f64) {
        let d = *self;
        let mut rows = vec![Row::Title("Download all rows".into())];
        rows.extend(downloads(d.sh, json!({ "ask": d.ask.with_untracked(tidy), "vars": d.vars.get_untracked(), "name": untracked(|| d.title()) })));
        self.sh.menu_under(e, w, 28.0, true, rows);
    }
    /// Menu untuk titik di grafik atau sel tabel yang dikelompokkan.
    fn drill(&self, dot: &Dot, (x, y): (f64, f64)) {
        let (d, Some(c)) = (*self, self.shown.get_untracked()) else { return };
        let mut rows = paths(d.sh, c.ask.clone(), &c, dot, (x, y));
        if rows.is_empty() {
            return;
        }
        // Satu lintang atau bujur saja tidak menunjuk ke tempat mana pun, kecuali kalau dikelompokkan jadi rentang.
        // Peta juga memakai kolom yang hanya namanya yang menyebut lintang dan bujur.
        let used = c.map.as_ref().and_then(|_| crate::atlas::spots(&c.res, &c.viz));
        let spot = |i: usize| {
            let col = &c.res.cols[i];
            col.bin_width.is_none() && (col.means("latitude") || col.means("longitude") || used.is_some_and(|u| u.0 == i || u.1 == i))
        };
        let dims: Vec<&(usize, Value)> = dot.dims.iter().filter(|(i, _)| c.res.cols[*i].r.is_object() && !spot(*i)).collect();
        if !dims.is_empty() {
            rows.push(Row::Line);
        }
        for (i, v) in dims {
            let (t, f) = (told(&c.res.cols[*i], v), pin(&c.res.cols[*i], v));
            let mut not = f.clone();
            not["op"] = "!=".into();
            let same = f["op"] == "=";
            rows.push(item("filter", format!("Only {t}"), move || d.add_filter(f.clone())));
            if same {
                rows.push(item("eyeOff", format!("Exclude {t}"), move || d.add_filter(not.clone())));
            }
        }
        self.sh.pop(x, y, false, rows);
    }
    fn cell_menu(&self, i: usize, row: &[Value], (x, y): (f64, f64)) {
        let (d, Some(res), Some(b)) = (*self, self.res.get_untracked(), self.book()) else { return };
        let (c, v) = (res.cols[i].clone(), row[i].clone());
        let (r, id) = (c.r.clone(), c.field_id.and_then(|f| b.field(f)));
        let full = if v.is_null() { "empty".to_string() } else { show(&v, &c, &Fmt::default()) };
        let cut = if full.chars().count() > 28 { full.chars().take(27).collect::<String>() + "\u{2026}" } else { full };
        let on = |sign: &str, name: String, op: &str, args: Value| {
            let f = json!({ "col": r, "op": op, "args": args });
            item(sign, name, move || d.add_filter(f.clone()))
        };
        let key = c.means("pk") || c.means("fk");
        let mut rows = vec![Row::Head(c.label.clone(), cut.clone())];
        let to = id.and_then(|(_, f)| f.fk_field).and_then(|f| b.field(f)).map(|(t, _)| (t.id, t.label.clone())).filter(|_| !v.is_null());
        if let Some((t, name)) = to {
            let (b, v) = (b.clone(), v.clone());
            rows.push(item("expand", format!("Open in {name}"), move || record(d.sh, b.clone(), At { table: t, pk: v.clone(), known: None })));
        }
        if id.is_some_and(|(_, f)| f.semantic.as_deref() == Some("pk")) && r["via"].is_null() && r["join"].is_null() {
            let row = row.to_vec();
            rows.push(item("expand", "View row details", move || d.open_row(&row)));
        }
        if rows.len() > 1 {
            rows.push(Row::Line);
        }
        if v.is_null() {
            rows.extend([on("filter", "Only empty".into(), "is_null", json!([])), on("filter", "Only filled".into(), "not_null", json!([]))]);
        } else if c.is_time() {
            let day: String = v.as_str().unwrap_or_default().chars().take(10).collect();
            let name = crate::format::date(&day, None, false);
            rows.extend([on("filter", format!("Only {name}"), "on", json!([day])), on("arrowUp", "After this date".into(), "after", json!([day])), on("arrowDown", "Before this date".into(), "before", json!([day]))]);
        } else {
            let f = pin(&c, &v);
            rows.push(item("filter", format!("Only {cut}"), move || d.add_filter(f.clone())));
            rows.push(on("eyeOff", format!("Exclude {cut}"), "!=", json!([v])));
            if c.is_num() && !key {
                rows.extend([on("arrowUp", format!("{cut} or more"), ">=", json!([v])), on("arrowDown", format!("{cut} or less"), "<=", json!([v]))]);
            }
        }
        rows.extend([Row::Line, item("copy", "Copy value", move || {
            drop(set_clipboard_text(match &v {
                Value::Null => String::new(),
                Value::String(s) => s.clone(),
                v => v.to_string(),
            }));
            d.sh.toast("Copied.", false, None);
        })]);
        self.sh.pop(x, y, false, rows);
    }
    fn head_menu(&self, i: usize, (x, y): (f64, f64)) {
        let (d, Some(res)) = (*self, self.res.get_untracked()) else { return };
        let (c, q, all) = (res.cols[i].clone(), self.query(), self.columns());
        let (agg, item_) = (grouped(&q), find_col(&all, &c.r).map(|f| f.1.clone()));
        let (up, down) = if c.is_time() { ("Oldest first", "Newest first") } else if c.is_num() { ("Smallest first", "Largest first") } else { ("A to Z", "Z to A") };
        let mut rows = vec![Row::Title(c.label.clone()), item("arrowUp", up, move || d.sort_by(i, false)), item("arrowDown", down, move || d.sort_by(i, true))];
        if let Some(f) = item_.clone() {
            let (r, name) = (c.r.clone(), c.label.clone());
            rows.push(item("filter", "Filter this column\u{2026}", move || {
                let (f, r, name) = (f.clone(), r.clone(), name.clone());
                d.sh.panel_at(x, y, 320.0, move || {
                    let r = r.clone();
                    view().child(top(None, name.clone())).child(editor(d.sh, f.clone(), Value::Null, Rc::new(move |mut v| {
                        v["col"] = r.clone();
                        d.sh.shut();
                        d.add_filter(v);
                    }), None))
                });
            }));
        }
        if !agg && c.r.is_object() {
            let sum = |sign: &str, name: &str, aggs: Value, groups: Value, sort: Value| {
                let mut n = q.clone();
                ["columns", "limit"].iter().for_each(|k| unset(&mut n, k));
                (n["aggs"], n["groups"], n["sort"]) = (aggs, groups, sort);
                item(sign, name, move || d.set_query(n.clone(), false))
            };
            let g = group_for(&item_.unwrap_or_else(|| Pick { r: c.r.clone(), ty: c.ty.clone(), ..Pick::default() }));
            let sort = if g["bucket"].is_null() && g["bin"].is_null() { json!([{ "agg": 0, "desc": true }]) } else { json!([]) };
            let one = |f: &str| json!([{ "fn": f, "col": c.r }]);
            rows.extend([Row::Line, sum("group", "Count rows per value", json!([{ "fn": "count" }]), json!([g]), sort)]);
            if c.is_num() && !c.means("pk") && !c.means("fk") {
                rows.extend([sum("sigma", "Sum", one("sum"), json!([]), json!([])), sum("trend", "Average", one("avg"), json!([]), json!([]))]);
            }
            rows.push(sum("layers", "Count distinct values", one("distinct"), json!([]), json!([])));
        }
        let name = c.name.clone();
        rows.extend([Row::Line, item("eyeOff", "Hide column", move || {
            let mut v = d.viz.get_untracked();
            v["hide"] = list(&v, "hide").iter().cloned().chain([name.clone().into()]).collect();
            d.set_viz(v);
        })]);
        self.sh.pop(x, y, false, rows);
    }
    fn sort_by(&self, i: usize, desc: bool) {
        let Some(res) = self.res.get_untracked() else { return };
        let (mut q, c) = (self.query(), &res.cols[i]);
        let groups = list(&q, "groups").len();
        // Kolom pembanding diurutkan lewat hitungan pemiliknya.
        let own = c.of.as_ref().and_then(|of| res.cols.iter().position(|o| o.name == *of)).and_then(|o| o.checked_sub(groups));
        q["sort"] = json!([match own {
            Some(a) => json!({ "agg": a, "part": c.role, "desc": desc }),
            None if !grouped(&q) => json!({ "col": c.r, "desc": desc }),
            None if i < groups => json!({ "group": i, "desc": desc }),
            None => json!({ "agg": i - groups, "desc": desc }),
        }]);
        self.set_query(q, false);
    }
    fn open_row(&self, row: &[Value]) {
        let (Some(res), Some(b)) = (self.res.get_untracked(), self.book()) else { return };
        let key = res.cols.iter().position(|c| c.means("pk") && c.r["join"].is_null() && c.r["via"].is_null());
        record(self.sh, b, At { table: self.query()["source"]["table"].as_i64().unwrap_or(0), pk: key.map_or(Value::Null, |i| row[i].clone()), known: Some((res.cols.clone(), row.to_vec())) });
    }
}

/// Urutan sebuah kolom di pertanyaannya.
fn sorted(q: &Value, cols: &[Col], i: usize) -> Option<bool> {
    let (c, groups) = (&cols[i], list(q, "groups").len());
    let s = list(q, "sort").iter().find(|s| match (grouped(q), s["group"].as_u64(), s["agg"].as_u64()) {
        (false, ..) => same_ref(&s["col"], &c.r),
        (_, Some(g), _) => g as usize == i,
        (_, _, Some(a)) => match &c.of {
            Some(of) => s["part"].as_str() == c.role.as_deref() && cols.get(a as usize + groups).is_some_and(|o| o.name == *of),
            None => s["part"].is_null() && a as usize + groups == i,
        },
        _ => false,
    })?;
    Some(s["desc"] == true)
}
fn told(c: &Col, v: &Value) -> String {
    if v.is_null() { "(empty)".into() } else { show(v, c, &Fmt::default()) }
}
/// Baris menu untuk melihat data di balik sebuah titik. Kosong kalau tidak ada yang bisa ditelusuri.
pub fn paths(sh: Shell, ask: Value, c: &Chart, dot: &Dot, (x, y): (f64, f64)) -> Vec<Row> {
    let res = &c.res;
    let all = ways(&ask, res, dot);
    if all.is_empty() {
        return Vec::new();
    }
    let name = dot.dims.iter().map(|(i, v)| told(&res.cols[*i], v)).collect::<Vec<_>>().join(", ");
    let value = dot.metric.and_then(|(i, v)| Some(format!("{}: {}", res.cols[i].label, show(&Value::from(v?), &res.cols[i], c.opts.fmt(&res.cols[i])))));
    let mut rows = vec![match value {
        Some(v) if name.is_empty() => Row::Title(v),
        Some(v) => Row::Head(name, v),
        None => Row::Title(name),
    }];
    rows.extend(all.into_iter().map(|w| item(w.icon, w.name, move || sh.hop(Page::query(w.ask.clone(), w.viz.clone())))));
    if !list(&ask["query"], "aggs").is_empty() {
        let base = pinned(&ask, res, dot);
        let done: Vec<Value> = dot.dims.iter().map(|(i, _)| res.cols[*i].r.clone()).collect();
        rows.push(item("split", "Split by\u{2026}", move || split(sh, base.clone(), done.clone(), (x, y))));
    }
    rows
}
/// Pecah satu titik menurut kolom lain. done: kelompok yang nilainya sudah dikunci, jadi tidak perlu ikut lagi.
fn split(sh: Shell, q: Value, done: Vec<Value>, (x, y): (f64, f64)) {
    away(&(Rc::new(move || {
        let (q, done) = (q.clone(), done.clone());
        spawn(async move {
            let ask = json!({ "query": q });
            let b = match book_of(None, &ask).await {
                Ok(b) => b,
                Err(e) => return sh.failed(&e),
            };
            let all = columns_of(&ask["query"], &b, &types_of(&ask).await);
            let q = ask["query"].clone();
            sh.panel_at(x, y, 320.0, move || {
                let (q, done) = (q.clone(), done.clone());
                view().child(top(None, "Split by")).child(columns(&all, |_| true, move |_, c| {
                    let mut n = q.clone();
                    n["groups"] = std::iter::once(group_for(c)).chain(list(&q, "groups").iter().filter(|g| !done.iter().any(|d| same_ref(d, &g["col"]))).cloned()).collect();
                    n["sort"] = if c.ty == "text" || c.ty == "bool" { json!([{ "agg": 0, "desc": true }]) } else { json!([]) };
                    sh.hop(Page::query(json!({ "query": n }), Value::Null));
                }, None))
            });
        });
    }) as Go));
}

// Halamannya

pub fn ask(sh: Shell, draft: Draft) -> View {
    let id = draft.borrow()["id"].as_i64();
    let got = signal_with(None::<Result<Option<Card>, Fail>>, SignalEquals::Never);
    let page = draft.clone();
    let load = move || match id {
        None if page.borrow()["sql"] == true && !page.borrow()["ask"].is_object() => {
            got.set(None);
            let page = page.clone();
            _ = spawn(async move {
                let all = match get::<Vec<crate::data::Source>>("/api/sources").await {
                    Ok(all) => all,
                    Err(e) => return got.set(Some(Err(e))),
                };
                let want = page.borrow()["db"].as_i64().unwrap_or(LAST.get());
                if let Some(s) = all.iter().find(|s| s.id == want).or(all.first()) {
                    page.borrow_mut()["ask"] = json!({ "native": { "db": s.id, "sql": "", "vars": {} } });
                }
                got.set(Some(Ok(None)));
            });
        }
        None => got.set(Some(Ok(None))),
        Some(id) => {
            got.set(None);
            _ = spawn(async move { got.set(Some(get::<Card>(format!("/api/cards/{id}")).await.map(Some))) });
        }
    };
    load();
    let load = Rc::new(load);
    view().flex_1().min_h(p(0.0)).child(dynamic(move || match got.get() {
        None => loading(),
        Some(Err(e)) if e.code == 404 => empty("search", "Peek not found", "It may have been deleted.").child(button(Kind::Soft, "", "Open Library").mt(p(9.0)).on_press(move || sh.go(Page::Folder(None)))),
        Some(Err(e)) => sheet().child(problem(&e, Some({
            let load = load.clone();
            Box::new(move || load())
        }))),
        Some(Ok(None)) if !draft.borrow()["ask"].is_object() && draft.borrow()["sql"] == true => empty("database", "No database yet", "Connect a database or upload a file first.").child(button(Kind::Main, "", "Open Data").mt(p(9.0)).on_press(move || sh.go(Page::Data))),
        Some(Ok(None)) if !draft.borrow()["ask"].is_object() => start(sh),
        Some(Ok(card)) => desk(Desk::new(sh, card, draft.clone())),
    }))
}
/// Pertanyaan baru: pilih datanya dulu.
fn start(sh: Shell) -> View {
    view().w(move || p((window().width.0 as f64 - 48.0).min(672.0))).self_center().pt(p(28.0)).flex_1().min_h(p(0.0))
        .child(say("New peek", 700, 23.0, 28.75).letter_spacing(p(-0.46)))
        .child(say("Pick the data you want to look at. It can be a table or the result of another peek.", 450, 14.0, 21.0).text_color(INK2).mt(p(4.0)).mb(p(16.0)))
        .child(view().bg(TILE).border(p(1.0)).border_color(LINE).rounded(p(12.0)).overflow_hidden().child(sources(sh, None, None, (untracked(|| window().height.0 as f64) - 270.0).max(240.0), move |db, source| sh.swap(Page::query(json!({ "query": { "db": db, "source": source } }), json!({}))))))
        .child(row().justify_center().mt(p(16.0)).child(link("sql", "Write SQL instead", move || sh.swap(Page::sql(None)))))
}

thread_local! {
    static SIDE: Cell<bool> = const { Cell::new(true) };
    static CROSS: Cell<bool> = const { Cell::new(false) };
    /// Database yang terakhir dipakai.
    static LAST: Cell<i64> = const { Cell::new(0) };
}

fn desk(d: Desk) -> View {
    let side = d.side;
    effect(move || CROSS.set(d.cross.get()));
    // Di jendela sempit panelnya melayang di atas grafik, jadi mulai dari tertutup dan tidak mengubah kebiasaan di jendela lebar.
    let small = computed(slim);
    effect(move || side.set(SIDE.get() && !small.get()));
    let flip = move || {
        let on = !side.get_untracked();
        if !small.get_untracked() {
            SIDE.set(on);
        }
        glide();
        side.set(on);
    };
    on_key_with("mod+s", KeyOptions { when: When::Always, ..KeyOptions::default() }, move |_| d.save());
    on_key("mod+z", move |_| d.undo());
    effect(move || LAST.set(d.db()));
    // Penyuntingnya sendiri memakai tombol ini untuk baris baru.
    on_key_with("mod+enter", KeyOptions { when: When::Always, over_focused: OverFocused::Always, ..KeyOptions::default() }, move |_| if d.hand.get_untracked() && d.sh.dialog.with_untracked(|x| x.is_none()) {
        d.run();
    });
    let frame = || view().bg(TILE).border(p(1.0)).border_color(LINE).rounded(p(12.0)).overflow_hidden();
    let tab = signal(Side::Tables);
    let left = move || frame().fade(160.0).w(p(318.0)).flex_none().child(dynamic(move || if d.hand.get() {
        let count = computed(move || d.vars_of().len());
        view().flex_1().min_h(p(0.0))
            .child(dynamic(move || {
                let n = count.get();
                let all = vec![(Side::Tables, "Tables".to_string()), (Side::Peeks, "Peeks".into()), (Side::Vars, if n > 0 { format!("Variables ({n})") } else { "Variables".into() })];
                view().px(p(12.0)).py(p(11.0)).flex_none().border_b(p(1.0)).border_b_color(LINE2).child(sides(tab, all))
            }))
            .child(dynamic(move || match tab.get() {
                Side::Tables => sql::tree(d),
                Side::Peeks => sql::peeks(d),
                Side::Vars => vars::panel(d),
            }))
    } else {
        view().flex_1().min_h(p(0.0))
            .child(view().px(p(12.0)).py(p(11.0)).flex_none().border_b(p(1.0)).border_b_color(LINE2).child(sides(d.cross, vec![(false, "Steps".to_string()), (true, "Pivot table".into())])))
            .child(dynamic(move || if d.cross.get() { pivot_panel(d).into_element() } else { vertical_scroll().flex_1().child(recipe(d, d.card.with_untracked(|c| c.as_ref().and_then(|c| c.id)))).into_element() }))
    }));
    let right = move || frame().fade(160.0).w(p(312.0)).flex_none()
        .child(row().justify_between().pl(p(16.0)).pr(p(10.0)).pt(p(12.0)).pb(p(4.0)).flex_none().child(head2("Display")).child(tool("Close", 34.0, icon("x", 16.0)).on_press(move || {
            glide();
            d.panel.set(false);
        })))
        .child(vertical_scroll().flex_1().child(display(d)));
    // Di jendela yang sempit panelnya menutupi hasilnya, bukan mendesaknya.
    let narrow = move || (window().width.0 as f64) < if side.get() { 1180.0 } else { 861.0 };
    let open = move || d.panel.get() && d.res.with(|r| r.is_some());
    let above = |v: View| v.absolute().top(p(0.0)).h_full().shadow(float());
    view().flex_1().min_h(p(0.0)).px(p(18.0)).pt(p(14.0)).pb(p(16.0)).gap(p(12.0))
        .child(head(d, flip))
        .child(dynamic(move || Some(old_bar(&d.old.get()?.at, "", move || d.back_to_now()))))
        .child(view().flex_row().flex_1().min_h(p(0.0)).gap(p(12.0))
            .child(when(move || side.get() && !slim(), left))
            .child(frame().flex_1().min_w(p(0.0)).child(when(move || d.hand.get(), move || sql::pane(d))).child(when(move || d.hand.get(), move || vars::chips(d))).child(result(d)).child(foot(d)))
            .child(when(move || open() && !narrow(), right))
            .child(when(move || side.get() && slim(), move || above(left()).left(p(0.0))))
            .child(when(move || open() && narrow(), move || above(right()).right(p(0.0)))))
}

/// Bagian panel kiri halaman SQL.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Tables,
    Peeks,
    Vars,
}
fn sides<T: Copy + PartialEq + 'static>(now: Signal<T>, all: Vec<(T, String)>) -> View {
    let spots: Vec<(T, ElementRef)> = all.iter().map(|x| (x.0, element_ref())).collect();
    let refs = spots.clone();
    row().bg(WASH).rounded(p(8.0)).p(p(3.0)).gap(p(2.0)).accessible(true).label("Panel").child(pill(move || refs.iter().find(|s| s.0 == now.get()).map(|s| s.1))).children(all.into_iter().zip(spots).map(|((v, name), spot)| {
        row().element_ref(&spot.1).h(p(28.0)).px(p(8.0)).rounded(p(6.0)).flex_grow(1.0).justify_center().cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Tab).label(name.clone())
            .text_color(move || if now.get() == v { INK } else { INK2 }).soft().hover(|s| s.text_color(INK)).on_press(move || now.set(v)).child(say(name, 600, 12.5, 18.75).whitespace_nowrap())
    }))
}
fn head(d: Desk, flip: impl Fn() + 'static) -> View {
    let id = move || d.card.with(|c| c.as_ref().and_then(|c| c.id));
    row().gap(p(6.0)).flex_none()
        .child(tool("Show or hide the left panel", 34.0, icon("panel", 16.0)).on_press(flip))
        .child(row().flex_1().min_w(p(0.0)).gap(p(12.0)).px(p(6.0))
            .child(dynamic(move || {
                let (card, old) = (d.card.get(), d.old.get());
                match (card, old) {
                    (_, Some(o)) => big(o.name.clone()).into_element(),
                    (Some(c), _) => rename(&c.name, move |t| d.meta(json!({ "name": t }), None)).into_element(),
                    _ => big(move || SharedString::from(d.title())).into_element(),
                }
            }))
            .child(when(move || d.changed.get() && id().is_some() && d.old.with(|o| o.is_none()), || tag("Edited")))
            .child(dynamic(move || {
                let about = d.old.with(|o| o.as_ref().map(|o| o.about.clone())).unwrap_or_else(|| d.card.with(|c| c.as_ref().and_then(|c| c.description.clone())));
                about.filter(|t| !t.is_empty()).map(|t| say(t, 450, 13.0, 19.5).text_color(INK2).truncate().flex_shrink(1.0))
            })))
        .child(when(move || d.past.with(|l| !l.is_empty()), move || tool("Undo", 34.0, icon("undo", 16.0)).on_press(move || d.undo())))
        .child(dynamic(move || {
            let id = id()?;
            let on = d.sh.starred("card", id);
            let mark = if on { icon_full("star", 16.0).text_color(KUNYIT) } else { icon("star", 16.0) };
            Some(tool(if on { "Remove star" } else { "Star" }, 34.0, mark).on_press(move || d.sh.star("card", id)))
        }))
        // SQL yang belum disimpan tidak punya isi menu, kecuali kalau memakai pertanyaan lain.
        .child(when(move || !d.hand.get() || d.card.with(|c| c.is_some()) || d.used.with(|u| !u.is_empty()), move || tool("More", 34.0, icon("more", 16.0)).on_press(move |e: &PressEvent| d.more(e))))
        .child(dynamic(move || {
            let on = d.ready();
            wait(button(if on { Kind::Main } else { Kind::Soft }, "save", if d.old.with(|o| o.is_some()) { "Restore" } else { "Save" }), move || on).on_press(move || d.save())
        }))
}
fn big(t: impl IntoReactive<SharedString>) -> Text {
    say(t, 700, 20.0, 27.0).letter_spacing(p(-0.4)).truncate().flex_shrink(1.0).role(AccessibilityRole::Header)
}
/// Judul yang bisa langsung diganti.
fn rename(name: &str, save: impl Fn(String) + 'static) -> View {
    let (text, was, me) = (signal(name.to_string()), name.to_string(), element_ref());
    me.on_focus_out(move || {
        let t = text.get_untracked().trim().to_string();
        if t.is_empty() { text.set(was.clone()) } else if t != was { save(t) }
    });
    let size = move || text.with(|t| wide(t, 700, 20.0) - t.chars().count() as f64 * 0.4) + 16.0;
    row().element_ref(&me).h(p(34.0)).pt(p(4.0)).w(move || p(size().clamp(60.0, 620.0))).flex_shrink(1.0).px(p(6.0)).ml(p(-6.0)).rounded(p(8.0)).soft().hover(|s| s.bg(WASH)).focus_within(|s| s.bg(CARD))
        .child(bound(text, "Untitled", false).font_weight(FontWeight(700)).text_size(p(20.0)).letter_spacing(p(-0.4)))
}

fn foot(d: Desk) -> View {
    let kind = computed(move || d.shown.with(|s| s.as_ref().map(|c| c.opts.kind.clone())));
    row().gap(p(8.0)).px(p(12.0)).h(p(53.0)).flex_none().border_t(p(1.0)).border_t_color(LINE2)
        .child(when(move || d.peek.get() || kind.with(|k| k.as_ref().is_some_and(|k| k != "table")), move || choices("Result view", move || d.peek.get(), vec![(false, "Chart", "bar"), (true, "Table", "table")], move |on| d.peek.set(on), true)))
        .child(dynamic(move || {
            let on = d.panel.get();
            let b = small("sliders", "Display").on_press(move || if d.res.with_untracked(|r| r.is_some()) {
                glide();
                d.panel.update(|on| *on = !*on);
            });
            wait(if on { b.bg(ACTION).border_color(ACTION).text_color(ON_ACTION).soft().hover(|s| s.bg(ACTION2)) } else { b }, move || d.res.with(|r| r.is_some()))
        }))
        .child(view().flex_1())
        .child(dynamic(move || {
            // Pertanyaan yang punya salinan menyebut keadaan salinannya, yang lain umur data yang dibacanya.
            if let Some(c) = d.card.with(|c| c.as_ref().filter(|_| d.old.with(|o| o.is_none())).and_then(|c| Some((c.id?, c.name.clone())))).and_then(|(id, name)| Some((d.sh.copy_of(id)?, name))) {
                return Some(own(d.sh, &c.0, c.1, d.book.with(|b| b.as_ref().map_or(String::new(), |b| b.source.name.clone()))));
            }
            let r = d.res.get().filter(|r| !r.copies.is_empty() && d.fail.with(|f| f.is_none()))?;
            Some(used_copies(d.sh, &r.copies))
        }))
        .child(dynamic(move || {
            let r = d.res.get().filter(|_| d.fail.with(|f| f.is_none()))?;
            let rows = if r.truncated { format!("First {} rows", num(r.limit.unwrap_or(0) as f64, 0, 0)) } else { count(r.rows.len() as i64, "row") };
            let time = r.ms.map(|ms| if ms < 1000.0 { format!("{} ms", ms.round()) } else { format!("{} s", num(ms / 1000.0, 0, 1)) });
            Some(row().gap(p(8.0)).child(say(std::iter::once(rows).chain(time).collect::<Vec<_>>().join("  \u{b7}  "), 450, 12.5, 18.75).text_color(INK2).tabular_nums().whitespace_nowrap())
                .child(tool("Copy as image", 28.0, icon("image", 15.0)).on_press(move || d.shoot()))
                .child(tool("Download", 28.0, icon("download", 15.0)).on_press(move |e: &PressEvent| d.download(e, 28.0))))
        }))
}

fn result(d: Desk) -> View {
    let size = d.room;
    let mut hover = Hover::new(d.sh, d.seen);
    hover.wheel = true;
    hover.click.set(Some(Rc::new(move |dot: &Dot, row: Option<&[Value]>, at| if !dot.dims.is_empty() || row.is_some() {
        d.drill(dot, at);
    })));
    let stale = move || d.busy.get() && d.shown.with(|s| s.is_some());
    // Kueri yang cepat tidak membuat gambarnya berkedip.
    let dim = signal(false);
    effect(move || if stale() { _ = set_timeout(Duration::from_millis(200), move || dim.set(true)) } else { dim.set(false) });
    view().flex_1().min_h(p(0.0)).on_layout(move |b: &Bounds<Points>| size.set((b.size.width.0 as f64, b.size.height.0 as f64)))
        .child(view().absolute().left(p(0.0)).top(p(0.0)).size_full().soft().opacity(move || if dim.get() { 0.45f32 } else { 1.0 }).child(dynamic(move || {
            if let Some(e) = d.fail.get() {
                return vertical_scroll().flex_1().child(view().px(p(16.0)).py(p(6.0)).child(problem(&e, Some(Box::new(move || d.run()))))).into_element();
            }
            let ((w, h), Some(c)) = (size.get(), d.shown.get()) else {
                return if d.hand.get() && !d.busy.get() { empty("play", "Not run yet", "Write SQL above, then press Run or Ctrl+Enter.") } else { loading() }.into_element();
            };
            if w < 40.0 || h < 40.0 { view().into_element() } else { drawn(d, c, w, h, hover).into_element() }
        })))
        .child(when(stale, move || slow(d)))
}
/// Baru muncul kalau kuerinya memang lama.
fn slow(d: Desk) -> View {
    let on = signal(false);
    set_timeout(Duration::from_millis(700), move || on.set(true));
    row().absolute().left(p(0.0)).top(p(14.0)).w_full().justify_center().pointer_events(PointerEvents::BoxNone).child(when(move || on.get(), move || {
        row().enter(DROP).gap(p(10.0)).pl(p(14.0)).pr(p(8.0)).py(p(7.0)).rounded(p(8.0)).bg(RAISE).border(p(1.0)).border_color(LINE).shadow(float()).child(spinner(14.0)).child(say("Running\u{2026}", 600, 14.0, 21.0)).child(small("x", "Stop").on_press(move || d.stop()))
    }))
}
fn drawn(d: Desk, c: Rc<Chart>, w: f64, h: f64, hover: Hover) -> View {
    let kind = c.opts.kind.as_str();
    if c.res.rows.is_empty() && kind != "table" {
        return empty("filter", "No data", "No rows match these choices. Try loosening the filters.");
    }
    if is_kpi(kind) {
        // Tren dan meteran tidak melebar tanpa batas, supaya angkanya tetap dekat dengan garisnya.
        let (w, h) = ((w - 36.0).min(if kind == "number" { f64::INFINITY } else { 760.0 }), h - 24.0);
        let (find, chart) = (crate::kpi::large(&c, w, h, None).find, c.clone());
        let moves = find.is_some();
        let area = hover.area(find, w, h, move |dark| crate::kpi::large(&chart, w, h, if moves { hover.act.get() } else { None }).sketch.painter(dark));
        return view().size_full().items_center().pt(p(16.0)).child(area);
    }
    let click = hover.click.get_untracked();
    match kind {
        "table" => table(d.sh, &c, w, h, None, Some(hooks(d, &c)), d.seen),
        "pivot" => pivot(d.sh, &c, w, h, click, d.seen),
        _ => view().px(p(18.0)).pt(p(16.0)).child(plotted(&c, w - 36.0, h - 24.0, hover)),
    }
}
fn hooks(d: Desk, c: &Rc<Chart>) -> Hooks {
    let (agg, q, res) = (grouped(&c.ask["query"]), c.ask["query"].clone(), c.res.clone());
    let (r2, last) = (res.clone(), signal(0u32));
    Hooks {
        acts: q.is_object().then(|| Acts {
            head: Rc::new(move |i, at| d.head_menu(i, at)),
            sort: Rc::new(move |i| sorted(&q, &res.cols, i)),
            cell: Rc::new(move |i, row, at| if agg {
                let dims = (0..r2.cols.len()).filter(|&k| r2.cols[k].role("dim")).map(|k| (k, row[k].clone())).collect();
                d.drill(&Dot { dims, metric: r2.cols[i].role("metric").then(|| (i, number(&row[i]))) }, at);
            } else {
                d.cell_menu(i, row, at);
            }),
            open: if agg { None } else { Some(Rc::new(move |row| d.open_row(row))) },
        }),
        wide: Rc::new(move |name, w| {
            // Disimpan setelah selesai digeser, bukan di tiap langkahnya.
            let (name, n) = (name.to_string(), last.get_untracked() + 1);
            last.set(n);
            set_timeout(Duration::from_millis(350), move || if last.get_untracked() == n {
                d.viz.update(|v| {
                    if !v["widths"].is_object() {
                        v["widths"] = json!({});
                    }
                    v["widths"][&name] = w.round().into();
                });
            });
        }),
    }
}

/// Bilah di atas halaman yang sedang menampilkan versi lama.
/// lost: kalimat tambahan tentang yang tidak bisa dikembalikan.
pub fn old_bar(at: &str, lost: &str, back: impl Fn() + 'static) -> View {
    row().gap(p(10.0)).pl(p(14.0)).pr(p(10.0)).py(p(8.0)).flex_none().rounded(p(12.0)).bg(NOTE_WASH)
        .child(icon("history", 16.0).text_color(LINK)).child(say(format!("Version from {}.{lost}", clock(at)), 600, 13.5, 20.25).flex_1()).child(small("chevLeft", "Back to current").on_press(back))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_shows_how_the_peek_sorts_it() {
        let col = |name: &str, role: &str, of: Option<&str>| Col { name: name.into(), role: Some(role.into()), of: of.map(String::from), r: json!({ "field": 1 }), ..Col::default() };
        let cols = [col("city", "dim", None), col("n", "metric", None), col("n2", "change", Some("n"))];
        let q = |sort: Value| json!({ "groups": [{ "col": { "field": 1 } }], "aggs": [{ "fn": "count" }], "sort": [sort] });
        let all = |sort: Value| [0, 1, 2].map(|i| sorted(&q(sort.clone()), &cols, i));
        assert_eq!(all(json!({ "group": 0 })), [Some(false), None, None]);
        assert_eq!(all(json!({ "agg": 0, "desc": true })), [None, Some(true), None]);
        assert_eq!(all(json!({ "agg": 0, "part": "change", "desc": true })), [None, None, Some(true)]);
        assert_eq!(sorted(&json!({ "sort": [{ "col": { "field": 1 }, "desc": true }] }), &[col("a", "raw", None)], 0), Some(true));
    }
}
