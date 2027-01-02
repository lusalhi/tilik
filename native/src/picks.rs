//! Kotak pilih di editor slide: jenis slide, data, angka, gambar, bentuk, warna, dan template.
use crate::app::{Page, Shell};
use crate::data::{Board, Card, Fail, Handed, Item, Tile, choose, escape, file_name, get, send_file};
use crate::deck::{Deck, Dress, El, H, Link, Run, Slide, T, W, Worn, fitted};
use crate::edit::{shared_columns, slug};
use crate::facts::{Fact, facts};
use crate::frame::guest;
use crate::filter::load_values;
use crate::home::sign;
use crate::hue::{ends, from_hsv, hex, read, solid, to_hsv, used};
use crate::hunt::{Entry, Section, columns, hunt, link, tap, top};
use crate::kinds::THEMES;
use crate::look::*;
use crate::over::{Go, Row, choice, item};
use crate::pane::{about, swatch};
use crate::query::Pick;
use crate::reel::{LINE_BOX, sample};
use crate::sketch::{Op, Sketch};
use crate::slides::{Show, stroke};
use crate::soft::*;
use crate::stage::{Got, outline, sized};
use crate::ui::*;
use crate::wire::guess;
use nsh_core::prelude::*;
use nsh_core::AccessibilityValue;
use serde_json::{Value, json};
use std::rc::Rc;

pub const PICTURES: [&str; 7] = ["png", "jpg", "jpeg", "svg", "webp", "gif", "bmp"];

/// Slide contoh dari satu jenis.
pub fn sample_of(d: &Dress, i: usize) -> Slide {
    d.kinds.get(i).map_or(Slide::default(), |k| Deck::default().slide(k))
}
/// Galeri jenis slide. adding: membuat slide baru, bukan mengganti jenis slide yang terbuka.
pub fn kinds(s: Show, me: &ElementRef, adding: bool) {
    let sh = s.sh;
    s.finish();
    sh.panel_by(me, 638.0, move || {
        let (dress, now) = (s.dress.get_untracked(), s.here.with_untracked(|h| h.kind.clone()));
        let one = |i: usize| {
            let k = dress.kinds[i].clone();
            let on = !adding && k.id == now;
            view().w(p(142.0)).gap(p(4.0)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label(k.name.clone())
                .child(view().child(sample(&dress, sample_of(&dress, i), 142.0)).when(on, |v| v.child(view().absolute().inset(p(-3.0)).rounded(p(8.0)).border(p(2.5)).border_color(NILA).pointer_events(PointerEvents::None))))
                .child(say(k.name.clone(), 600, 13.0, 19.0).truncate())
                .on_press(move || {
                    sh.shut();
                    if adding { s.new_slide(&k) } else { s.turn_into(&k) }
                })
        };
        let all: Vec<View> = (0..dress.kinds.len()).map(one).collect();
        view().child(vertical_scroll().max_h(p(560.0)).child(view().px(p(16.0)).pt(p(14.0)).pb(p(if adding { 12.0 } else { 16.0 }))
            .child(say(if adding { "New slide" } else { "Change the kind of slide" }, 700, 15.0, 22.0).mb(p(10.0)))
            .child(view().flex_row().flex_wrap().gap(p(12.0)).children(all))))
            .when(adding && !guest(), |v| v.child(row().flex_none().px(p(10.0)).py(p(8.0)).gap(p(6.0)).border_t(p(1.0)).border_t_color(LINE2)
                .child(button(Kind::Bare, "board", "From a dashboard card").on_press(move || boards(s)))
                .child(button(Kind::Bare, "copy", "One slide for each\u{2026}").on_press(move || {
                    sh.shut();
                    repeat(s);
                }))))
    });
}
/// Pilih satu kartu dari sebuah dashboard untuk dijadikan slide.
fn boards(s: Show) {
    let sh = s.sh;
    let at = sh.panel.with_untracked(|m| m.as_ref().map(|m| (m.x, m.low))).unwrap_or((200.0, 200.0));
    sh.panel_at(at.0, at.1, 340.0, move || {
        let open: Signal<Option<(i64, String)>> = signal(None);
        let got: Signal<Option<Rc<Result<Board, Fail>>>> = signal_with(None, SignalEquals::Never);
        view().child(dynamic(move || {
            let Some((id, name)) = open.get() else {
                let all = library(sh, "board").into_iter().map(|x| {
                    let one = (x.id, x.name.clone());
                    Entry::new("board", x.name.clone(), move || {
                        open.set(Some(one.clone()));
                        got.set(None);
                        s.home.run(|| spawn(async move {
                            let b = get::<Board>(format!("/api/boards/{}", one.0)).await;
                            _ = got.try_set(Some(Rc::new(b)));
                        }));
                    })
                }).collect();
                return view().child(hunt(plain(all), "Find a dashboard", "No dashboards yet.", 340.0, None));
            };
            _ = id;
            let head = top(Some(("Dashboards", Rc::new(move || open.set(None)))), name);
            view().child(head).child(match got.get().as_deref() {
                None => loading().h(p(120.0)),
                Some(Err(e)) => view().px(p(10.0)).child(problem(e, None)),
                Some(Ok(b)) => {
                    let all = b.tiles.iter().filter(|t| t.kind == "card" && t.card.as_ref().is_some_and(|c| !c.trashed)).map(|t| {
                        let (t, params) = (t.clone(), b.params.clone());
                        let c = t.card.clone().unwrap_or_default();
                        Entry::new(shape_sign(&c.viz), title_of(&t), move || {
                            sh.shut();
                            place_tile(s, t.clone(), params.clone());
                        })
                    }).collect();
                    hunt(plain(all), "Find a card", "This dashboard has no cards.", 300.0, None)
                }
            })
        }))
    });
}
fn title_of(t: &Tile) -> String {
    t.opts["title"].as_str().filter(|t| !t.is_empty()).map(String::from).or_else(|| t.card.as_ref().map(|c| c.name.clone())).unwrap_or_default()
}
fn shape_sign(viz: &Value) -> &'static str {
    sign(&Item { kind: "card".into(), shape: viz["type"].as_str().map(String::from), ..Item::default() })
}
/// Slide baru berisi satu kartu dashboard, lengkap dengan filternya.
fn place_tile(s: Show, t: Tile, params: Vec<Value>) {
    if let (Some(id), Some(c)) = (t.card_id, t.card.clone()) {
        s.cards.update(|all| _ = Rc::make_mut(all).insert(id, Some(Rc::new(c))));
    }
    let dress = s.dress.get_untracked();
    s.insert_slides(|d| {
        crate::begin::bring(d, &params);
        crate::begin::slide_of(d, &dress, &[t]).into_iter().collect()
    });
}
fn plain(items: Vec<Entry>) -> Vec<Section> {
    vec![Section { title: String::new(), sub: String::new(), items }]
}
/// Yang tersimpan dari satu jenis, yang terakhir dibuka lebih dulu.
fn library(sh: Shell, kind: &str) -> Vec<Item> {
    let mut all: Vec<Item> = sh.library.with(|l| l.iter().flat_map(|l| l.iter()).filter(|x| x.kind == kind && x.trashed_at.is_none()).cloned().collect());
    all.sort_by(|a, b| b.seen_at.cmp(&a.seen_at));
    all
}
fn counts(x: &Item) -> bool {
    matches!(x.shape.as_deref(), Some("number" | "trend" | "gauge"))
}
fn flat(x: &Item) -> bool {
    matches!(x.shape.as_deref(), None | Some("table" | "pivot"))
}

// Menambah isi

pub fn fresh(s: Show, e: El) -> El {
    // Di pembuat template, yang ditambahkan sendiri terkunci di tempatnya.
    El { fix: s.tpl, ..e }
}
pub fn add_text(s: Show) {
    let e = fresh(s, El { t: T::Text, x: 330.0, y: 240.0, w: 300.0, h: 38.0, s: 28.0, ..El::default() });
    s.add(vec![e]);
    if let Some(id) = untracked(|| s.one()) {
        s.start(&id);
    }
}
/// Pasang grafik atau tabel dari sebuah pertanyaan. spot: tempat kosong yang diisi.
fn put_card(s: Show, id: i64, spot: Option<El>) {
    // Slide yang terbuka bisa berganti selama kartunya dibaca.
    let at = s.at.get_untracked();
    s.home.run(|| spawn(async move {
        let card = match s.learn(id).await {
            Ok(c) => c,
            Err(e) => return s.sh.failed(&e),
        };
        let flat = matches!(card.viz["type"].as_str(), None | Some("table" | "pivot"));
        match spot {
            Some(e) => {
                // Tempat tabel yang diisi grafik tetap menampilkan tabel.
                let viz = if e.want == "table" && !flat { json!({ "type": "table" }) } else if flat { json!({ "type": card.viz["type"].as_str().unwrap_or("table") }) } else { Value::Null };
                let name = card.name.clone();
                s.edit("", |d| if let Some(l) = d.slides.iter_mut().find(|l| l.id == at) {
                    title(l, &name);
                    if let Some(x) = l.els.iter_mut().find(|x| x.id == e.id) {
                        (x.t, x.card, x.viz, x.want, x.c) = (T::Chart, Some(id), viz, String::new(), String::new());
                    }
                });
                s.pick_on(&at, vec![e.id]);
            }
            None => {
                let (w, h) = if flat { (600.0, 320.0) } else { (520.0, 300.0) };
                let viz = if flat { json!({ "type": card.viz["type"].as_str().unwrap_or("table") }) } else { Value::Null };
                s.add_to(&at, vec![El { t: T::Chart, card: Some(id), viz, x: (960.0 - w) / 2.0, y: (540.0 - h) / 2.0, w, h, ..El::default() }]);
            }
        }
        s.wire(id).await;
    }));
}
/// Judul slide yang masih kosong memakai nama datanya.
fn title(l: &mut Slide, name: &str) {
    if let Some(e) = l.els.iter_mut().find(|e| e.t == T::Text && e.f && !e.num && e.ph) {
        e.fill(vec![Run::word(name)]);
    }
}
/// Daftar pertanyaan tersimpan.
fn asked(s: Show, want: &str, go: Rc<dyn Fn(i64)>, foot: Option<View>) -> View {
    let mut all = library(s.sh, "card");
    // Yang jenisnya cocok didahulukan.
    all.sort_by_key(|x| match want {
        "table" => !flat(x),
        _ => flat(x) || counts(x),
    });
    let items = all.iter().map(|x| {
        let (go, id) = (go.clone(), x.id);
        Entry { more: x.description.clone().unwrap_or_default(), ..Entry::new(sign(x), x.name.clone(), move || go(id)) }
    }).collect();
    hunt(plain(items), "Find a peek", "No peeks yet. Save a peek first, then use it here.", 340.0, foot)
}
pub fn questions(s: Show, me: &ElementRef, on: impl Fn(i64) + Clone + 'static) {
    s.sh.panel_by(me, 316.0, move || {
        let on = on.clone();
        asked(s, "chart", Rc::new(move |id| {
            s.sh.shut();
            let on = on.clone();
            s.home.run(|| spawn(async move {
                match s.learn(id).await {
                    Ok(_) => {
                        on(id);
                        s.wire(id).await;
                    }
                    Err(e) => s.sh.failed(&e),
                }
            }));
        }), None)
    });
}
/// Pilihan data di bilah atas: grafik dan tabel, lalu angka.
pub fn data(s: Show, me: &ElementRef) {
    let sh = s.sh;
    s.finish();
    sh.panel_by(me, 340.0, move || {
        let lone: Signal<Option<(i64, String)>> = signal(None);
        view().child(dynamic(move || {
            let take: TakeFact = Rc::new(move |l, f, name| {
                sh.shut();
                put_number(s, l, &f, &name);
            });
            if let Some((id, name)) = lone.get() {
                return one_card(s, id, name, Rc::new(move || lone.set(None)), take);
            }
            let all = library(sh, "card");
            let charts = all.iter().filter(|x| !counts(x)).map(|x| {
                let id = x.id;
                Entry { more: x.description.clone().unwrap_or_default(), ..Entry::new(sign(x), x.name.clone(), move || {
                    sh.shut();
                    put_card(s, id, None);
                }) }
            }).collect();
            let nums = all.iter().filter(|x| counts(x) && !in_deck(s, x.id)).map(|x| {
                let (id, name) = (x.id, x.name.clone());
                Entry::new("number", x.name.clone(), move || lone.set(Some((id, name.clone()))))
            }).collect();
            let parts = [Section { title: "Charts and tables".into(), sub: String::new(), items: charts }, Section { title: "Numbers".into(), sub: String::new(), items: nums }];
            view().child(hunt(parts.into_iter().chain(known(s, &take)).collect(), "Find a peek", "No peeks yet. Save a peek first, then use it here.", 400.0, None))
        }))
    });
}

// Angka yang mengikuti data

type TakeFact = Rc<dyn Fn(Link, Fact, String)>;
fn in_deck(s: Show, id: i64) -> bool {
    s.now.with_untracked(|f| f.deck.cards().contains(&id))
}
fn facts_of(s: Show, id: i64) -> Option<Vec<Fact>> {
    let picked = s.here.with(|h| h.picked.clone());
    match s.chart(id, &picked, &Value::Null) {
        Got::Chart(c) => Some(facts(&c)),
        _ => None,
    }
}
fn listed(id: i64, name: &str, all: Vec<Fact>, take: &TakeFact) -> Vec<Entry> {
    all.into_iter().map(|f| {
        let (take, name) = (take.clone(), name.to_string());
        Entry { hint: f.short.clone(), more: name.clone(), ..Entry::new("number", f.name.clone(), move || take(Link { card: id, what: f.id.clone(), how: "short".into() }, f.clone(), name.clone())) }
    }).collect()
}
/// Angka dari pertanyaan yang sudah dipakai di presentasi ini.
fn known(s: Show, take: &TakeFact) -> Vec<Section> {
    s.now.with_untracked(|f| f.deck.cards()).into_iter().filter_map(|id| {
        let name = s.card(id)?.name.clone();
        let items = listed(id, &name, facts_of(s, id).unwrap_or_default(), take);
        Some(Section { title: name, sub: String::new(), items }).filter(|x| !x.items.is_empty())
    }).collect()
}
/// Semua angka dari satu pertanyaan.
fn one_card(s: Show, id: i64, name: String, back: Go, take: TakeFact) -> View {
    let bad: Signal<Option<Fail>> = signal(None);
    let me = Owner::current();
    s.home.run(|| spawn(async move {
        match s.learn(id).await {
            Ok(_) => {
                s.wire(id).await;
                untracked(|| s.want(&[(id, s.here.get().picked.clone())]));
            }
            Err(e) => if me.is_live() {
                bad.set(Some(e));
            },
        }
    }));
    let head = top(Some(("Back", back)), name.clone());
    view().child(head).child(dynamic(move || {
        if let Some(e) = bad.get() {
            return view().px(p(10.0)).child(problem(&e, None));
        }
        let picked = s.here.with(|h| h.picked.clone());
        match s.chart(id, &picked, &Value::Null) {
            Got::Chart(c) => hunt(plain(listed(id, &name, facts(&c), &take)), "Find a number", "This peek has no numbers.", 300.0, None),
            Got::Wait => loading().h(p(120.0)),
            Got::Fail(e) => view().px(p(14.0)).py(p(12.0)).child(note("alert", e, false)),
        }
    }))
}
/// Kotak untuk mencari satu angka. Setelah dipilih kotaknya tertutup.
fn numbers(s: Show, take: TakeFact) -> View {
    let open: Signal<Option<(i64, String)>> = signal(None);
    view().child(dynamic(move || {
        if let Some((id, name)) = open.get() {
            return one_card(s, id, name, Rc::new(move || open.set(None)), take.clone());
        }
        let mut all = known(s, &take);
        let more = library(s.sh, "card").into_iter().map(|x| {
            let one = (x.id, x.name.clone());
            Entry::new(sign(&x), x.name.clone(), move || open.set(Some(one.clone())))
        }).collect();
        all.push(Section { title: "From a peek".into(), sub: String::new(), items: more });
        view().child(hunt(all, "Find a number", "No matches.", 340.0, Some(view().px(p(9.0)).py(p(6.0)).child(about("The number follows your data. Click it later to change how it is written.")))))
    }))
}
/// Angka baru sebagai tulisan besar, dengan namanya di bawah.
fn put_number(s: Show, l: Link, f: &Fact, _: &str) {
    let big = El { t: T::Text, f: true, s: 96.0, x: 240.0, y: 190.0, w: 480.0, h: 100.0, a: "mid".into(), runs: vec![Run::live(l, f.short.clone())], ..El::default() };
    let name = El { t: T::Text, s: 24.0, b: 600, x: 240.0, y: 300.0, w: 480.0, h: 33.0, a: "mid".into(), runs: vec![Run::word(&f.name)], ..El::default() };
    s.add(vec![big, name]);
}
pub fn insert(s: Show, id: String, me: &ElementRef) {
    s.sh.panel_by(me, 356.0, move || {
        let id = id.clone();
        numbers(s, Rc::new(move |l, f, _| {
            s.sh.shut();
            s.insert(&id, l, f.short.clone());
        }))
    });
}
/// Isi sebuah tempat kosong.
pub fn fill(s: Show, e: &El, (x, y): (f64, f64)) {
    let (sh, e) = (s.sh, e.clone());
    s.pick(vec![e.id.clone()]);
    let w = if e.num { 356.0 } else if e.want == "picture" { 236.0 } else { 316.0 };
    sh.panel_at(x, y, w, move || filler(s, &e));
}
pub fn fill_by(s: Show, e: &El, me: &ElementRef) {
    let e = e.clone();
    s.sh.panel_by(me, if e.num { 356.0 } else { 264.0 }, move || filler(s, &e));
}
/// Isi tempat kosong untuk gambar di slide ini.
pub fn hang(s: Show, at: &str, id: &str, x: &Picture) {
    s.edit("", |d| for o in d.slides.iter_mut().flat_map(|l| &mut l.els).filter(|o| o.id == id) {
        (o.t, o.want) = (T::Pic, String::new());
        wear(o, x);
    });
    s.pick_on(at, vec![id.into()]);
}
fn filler(s: Show, e: &El) -> View {
    let (sh, e) = (s.sh, e.clone());
    if e.num {
        return numbers(s, Rc::new(move |l, f, _| {
            sh.shut();
            let at = s.at.get_untracked();
            s.edit("", |d| if let Some(one) = d.slides.iter_mut().find(|x| x.id == at) {
                for x in &mut one.els {
                    if x.id == e.id {
                        (x.ph, x.runs) = (false, vec![Run::live(l.clone(), f.short.clone())]);
                    } else if x.tag == e.tag && e.tag > 0 && x.ph && !x.num {
                        // Namanya ikut terisi.
                        x.fill(vec![Run::word(&f.name)]);
                    }
                }
            });
        }));
    }
    if e.want == "picture" {
        let at = s.at.get_untracked();
        return album(s, Rc::new(move |x| hang(s, &at, &e.id, &x)));
    }
    let want = e.want.clone();
    asked(s, &want, Rc::new(move |id| {
        sh.shut();
        put_card(s, id, Some(e.clone()));
    }), None)
}
/// Cara menulis satu angka yang mengikuti data, atau ganti angkanya.
pub fn number(s: Show, id: &str, nth: usize, (x, y): (f64, f64)) {
    let Some((_, e)) = s.find(id) else { return };
    let Some(Run::Live { live, s: was, .. }) = e.runs.get(nth).cloned() else { return };
    let fact = untracked(|| facts_of(s, live.card)).and_then(|all| all.into_iter().find(|f| f.id == live.what || live.what.is_empty()));
    let put = {
        let id = id.to_string();
        move |r: Run| s.change("", std::slice::from_ref(&id), |e| if let Some(x) = e.runs.get_mut(nth) {
            // Gayanya tetap.
            *x = r.clone().dressed(x.look());
        })
    };
    let mut rows = Vec::new();
    if let Some(f) = &fact {
        rows.push(Row::Title(f.name.clone()));
        if f.short != f.full {
            for (how, t) in [("short", f.short.clone()), ("", f.full.clone())] {
                let (put, l) = (put.clone(), Link { how: how.into(), ..live.clone() });
                let shown = t.clone();
                rows.push(choice(t, live.how == how, move || put(Run::live(l.clone(), shown.clone()))));
            }
            rows.push(Row::Line);
        }
    }
    let (sh, card, one) = (s.sh, live.card, id.to_string());
    let (again, plain, was) = (put.clone(), put, untracked(|| s.tell(&live, &s.here.get().picked)).unwrap_or(was));
    rows.extend([
        item("number", "Choose another number", move || {
            let again = again.clone();
            sh.panel_at(x, y, 356.0, move || {
                let again = again.clone();
                numbers(s, Rc::new(move |l, f, _| {
                    sh.shut();
                    again(Run::live(l, f.short.clone()));
                }))
            });
        }),
        item("text", "Edit the text", move || s.start(&one)),
        item("lock", "Keep this number as it is", move || plain(Run::word(&was))),
    ]);
    if !guest() {
        rows.push(item("external", "Open the peek", move || sh.go(Page::card(card))));
    }
    sh.pop(x, y, false, rows);
}

// Gambar dan bentuk

pub struct Picture {
    pub id: i64,
    pub name: String,
    pub w: f64,
    pub h: f64,
}
impl Picture {
    pub fn read(v: &Value) -> Picture {
        Picture { id: v["id"].as_i64().unwrap_or(0), name: v["name"].as_str().unwrap_or_default().into(), w: v["w"].as_f64().unwrap_or(1.0).max(1.0), h: v["h"].as_f64().unwrap_or(1.0).max(1.0) }
    }
}
/// Pasang gambar ini di sebuah elemen, tanpa mengubah kotaknya.
pub fn wear(e: &mut El, x: &Picture) {
    (e.pic, e.pw, e.tall, e.alt) = (Some(x.id), x.w, x.h, x.name.clone());
}
/// Letak ini, atau sedikit di sampingnya kalau sudah ada elemen yang persis di sana.
pub fn beside(s: Show, on: &str, (mut x, mut y): (f64, f64)) -> (f64, f64) {
    s.now.with_untracked(|f| if let Some(l) = f.deck.slides.iter().find(|l| l.id == on) {
        while x < W - 40.0 && y < H - 40.0 && l.els.iter().any(|e| (e.x, e.y) == (x, y)) {
            (x, y) = (x + 16.0, y + 16.0);
        }
    });
    (x, y)
}
/// on: slide tempat gambarnya ditaruh, karena yang terbuka bisa berganti selama gambarnya dikirim.
pub fn put_picture(s: Show, on: &str, x: &Picture, at: Option<(f64, f64)>) {
    let (mut left, mut top, w, h) = fitted(x.w, x.h);
    if let Some((x, y)) = at.filter(|(x, y)| (0.0..=W).contains(x) && (0.0..=H).contains(y)) {
        // Tengahnya di titik itu, tapi tidak keluar dari slidenya.
        (left, top) = ((x - w / 2.0).clamp(0.0, W - w).round(), (y - h / 2.0).clamp(0.0, H - h).round());
    }
    (left, top) = beside(s, on, (left, top));
    let mut e = fresh(s, El { t: T::Pic, x: left, y: top, w, h, ..El::default() });
    wear(&mut e, x);
    s.add_to(on, vec![e]);
}
/// Kirim berkas gambar, lalu pakai.
pub fn send(s: Show, file: Handed, on: Rc<dyn Fn(Picture)>) {
    s.home.run(|| spawn(async move {
        let name = file_name(&file);
        match send_file::<Value>(format!("/api/pictures?name={}", escape(&name)), file).await {
            Ok(v) => on(Picture::read(&v)),
            Err(e) => s.sh.failed(&e),
        }
    }));
}
/// Gambar yang dijatuhkan ke kanvas.
pub fn take(s: Show, file: Handed, at: Option<(f64, f64)>) {
    s.finish();
    let on = s.at.get_untracked();
    send(s, file, Rc::new(move |x| put_picture(s, &on, &x, at)));
}
pub fn thumb(x: &Picture, w: f64, h: f64) -> View {
    let k = (w / x.w).min(h / x.h);
    let (id, pw, ph) = (x.id, x.w * k, x.h * k);
    row().w(p(w)).h(p(h)).flex_none().child(canvas(move || {
        let mut g = Sketch::default();
        g.ops.push(Op::Image { id, x: (w - pw) / 2.0, y: (h - ph) / 2.0, w: pw, h: ph });
        g.painter(false)
    }).w(p(w)).h(p(h)).pointer_events(PointerEvents::None))
}
/// Gambar dari komputer ini, atau yang pernah dipakai.
fn album(s: Show, on: Rc<dyn Fn(Picture)>) -> View {
    let all: Signal<Rc<Vec<Value>>> = signal(Rc::default());
    // Tamu tidak melihat gambar lain milik pemiliknya.
    if !guest() {
        spawn(async move { all.set(Rc::new(get("/api/pictures").await.unwrap_or_default())) });
    }
    let pick = on.clone();
    view().p(p(6.0)).child(tap("upload", "From your computer", None, move || {
        s.sh.shut();
        let pick = pick.clone();
        s.home.run(|| spawn(async move {
            match choose("Pictures", &PICTURES).await {
                Ok(Some(f)) => send(s, f, pick),
                Ok(None) => {}
                Err(e) => s.sh.toast(e, true, None),
            }
        }));
    })).child(dynamic(move || {
        let list = all.get();
        if list.is_empty() {
            return None;
        }
        let on = on.clone();
        Some(view().child(say("Used before", 600, 12.5, 19.0).text_color(INK2).px(p(10.0)).pt(p(8.0)).pb(p(4.0))).child(vertical_scroll().max_h(p(300.0)).children(list.iter().map(|v| {
            let (x, on) = (Picture::read(v), on.clone());
            row().min_h(p(44.0)).px(p(10.0)).gap(p(10.0)).rounded(p(8.0)).cursor_pointer().soft().hover(|s| s.bg(WASH)).focusable(true).accessible(true).role(AccessibilityRole::Menuitem).label(x.name.clone())
                .child(thumb(&x, 40.0, 32.0)).child(say(x.name.clone(), 550, 13.5, 20.0).flex_1().truncate()).on_press({
                    let v = v.clone();
                    move || {
                        s.sh.shut();
                        on(Picture::read(&v));
                    }
                })
        }))))
    }))
}
pub fn pictures(s: Show, me: &ElementRef) {
    s.finish();
    let on = s.at.get_untracked();
    s.sh.panel_by(me, 264.0, move || {
        let on = on.clone();
        album(s, Rc::new(move |x| put_picture(s, &on, &x, None)))
    });
}
/// Pilih gambar untuk dipakai di tempat lain, misalnya logo template.
pub fn picture_for(s: Show, me: &ElementRef, on: Rc<dyn Fn(Picture)>) {
    s.sh.panel_by(me, 264.0, move || album(s, on.clone()));
}

const SHAPES: [(&str, &str, f64, f64, f64); 8] = [("Rectangle", "", 240.0, 160.0, 0.0), ("Rounded rectangle", "", 240.0, 160.0, 24.0), ("Circle", "circle", 180.0, 180.0, 0.0), ("Pill", "pill", 240.0, 80.0, 0.0), ("Half circle", "half", 240.0, 120.0, 0.0), ("Quarter circle", "quarter", 180.0, 180.0, 0.0), ("Leaf", "leaf", 180.0, 180.0, 0.0), ("Line", "line", 320.0, 4.0, 0.0)];
pub fn shapes(s: Show, me: &ElementRef) {
    s.finish();
    s.sh.panel_by(me, 212.0, move || view().flex_row().flex_wrap().p(p(10.0)).gap(p(6.0)).children(SHAPES.map(|(name, form, w, h, r)| {
        let e = El { t: T::Box, form: form.into(), x: (960.0 - w) / 2.0, y: (540.0 - h) / 2.0, w, h, r, ..El::default() };
        let small = e.clone();
        row().w(p(43.0)).h(p(44.0)).justify_center().rounded(p(8.0)).cursor_pointer().soft().hover(|s| s.bg(WASH)).focusable(true).accessible(true).role(AccessibilityRole::Button).label(name).tooltip(hint(name))
            .child(canvas(move || {
                let k = (28.0 / small.w).min(24.0 / small.h);
                let mut g = Sketch::default();
                let (w, h) = (small.w * k, (small.h * k).max(3.0));
                g.fill(outline((28.0 - w) / 2.0, (24.0 - h) / 2.0, w, h, El { w, h, r: small.r * k, ..small.clone() }.corners()), solid(s.dress.get().theme.p));
                g.painter(false)
            }).w(p(28.0)).h(p(24.0)).pointer_events(PointerEvents::None))
            .on_press(move || {
                s.sh.shut();
                s.add(vec![fresh(s, e.clone())]);
            })
    })));
}

// Warna

/// Semua warna: dari template, warna bebas, dan yang sudah dipakai. set: nama gerakannya, lalu warnanya.
pub fn colors(s: Show, me: &ElementRef, now: impl Fn() -> String + Clone + 'static, set: impl Fn(&str, &str) + Clone + 'static) {
    let theme = s.dress.with_untracked(|d| d.theme.clone());
    let tones = theme.tones();
    let w = tones.len().max(6) as f64 * 37.0 - 5.0 + 28.0;
    s.sh.panel_by(me, w, move || {
        let (now, set, tones, theme) = (computed(now.clone()), set.clone(), tones.clone(), theme.clone());
        let pick = set.clone();
        let chip = move |name: String, v: String, c| {
            let (pick, mine) = (pick.clone(), v.clone());
            let on = computed(move || now.with(|n| *n == mine));
            view().child(dynamic(move || {
                let (pick, v) = (pick.clone(), v.clone());
                swatch(name.clone(), (32.0, 26.0), (c, None), on.get(), move || pick("", &v))
            }))
        };
        let table = row().items_start().gap(p(5.0)).children(tones.iter().map(|col| view().gap(p(5.0)).children(col.iter().map(|(v, name, c)| chip(name.clone(), v.clone(), *c)))));
        let mut had = Vec::new();
        s.now.with_untracked(|f| used(&json!(f.deck), &mut had));
        let had: Vec<View> = had.iter().take(24).filter_map(|c| Some(chip(c.clone(), c.clone(), read(c)?))).collect();
        let lab = |t: &'static str| say(t, 600, 12.5, 19.0).text_color(INK2).pb(p(7.0));
        view().p(p(14.0)).gap(p(12.0)).child(view().child(lab("Template colors")).child(table))
            .child(view().child(lab("Any color")).child(any(w - 28.0, move || theme.one(ends(&now.get()).0), set)))
            .when(!had.is_empty(), |v| v.child(view().child(lab("Used on these slides")).child(row().flex_wrap().gap(p(5.0)).children(had))))
    });
}
/// Pemilih warna bebas: bidang kepekatan dan terangnya, garis rona, dan kode warnanya.
pub fn any(w: f64, now: impl Fn() -> crate::hue::Rgb + 'static, set: impl Fn(&str, &str) + Clone + 'static) -> View {
    const TALL: f64 = 124.0;
    let now = computed(now);
    let at = signal(to_hsv(now.get_untracked()));
    let (text, tag) = (signal(hex(now.get_untracked())), signal(String::new()));
    effect(move || {
        let c = now.get();
        untracked(|| {
            // Abu-abu dan hitam tidak punya rona, jadi letak penunjuknya dipertahankan.
            let (h, s, v) = at.get();
            if from_hsv(h, s, v) != c {
                at.set(to_hsv(c));
            }
            if read(&text.get()) != Some(c) {
                text.set(hex(c));
            }
        });
    });
    let go = {
        let set = set.clone();
        move |x: (f64, f64, f64)| {
            at.set(x);
            set(&tag.get_untracked(), &hex(from_hsv(x.0, x.1, x.2)));
        }
    };
    // Tarik penunjuk di dalam sebuah bidang.
    let drag = move |v: View, on: Rc<dyn Fn(f64, f64)>| {
        let from = Rc::new(std::cell::Cell::new((0.0, 0.0)));
        let (a, b, start) = (on.clone(), on, from.clone());
        v.cursor(Cursor::Crosshair).claim_touches(TouchClaim::on_start()).keep_touches(true)
            .on_responder_grant(move |e: &ResponderEvent| {
                tag.set(stroke());
                start.set((e.location.x.0 as f64, e.location.y.0 as f64));
                a(e.location.x.0 as f64, e.location.y.0 as f64);
            })
            .on_responder_move(move |e: &ResponderEvent| b(from.get().0 + e.gesture.delta.x.0 as f64, from.get().1 + e.gesture.delta.y.0 as f64))
    };
    let nudge = move |v: View, to: Rc<dyn Fn(f64, f64)>| arrows(v, move |x, y| {
        tag.set("typed".into());
        to(x / 100.0, y / 100.0);
    }).focus_visible(|s| s.border_color(FOCUS));
    let said = move |t: String| Some(AccessibilityValue { text: Some(t.into()), ..AccessibilityValue::default() });
    let dot = || view().absolute().w(p(14.0)).h(p(14.0)).rounded(p(7.0)).border(p(2.0)).border_color(AdaptiveColor::rgb(0xffffff, 0xffffff)).shadow(vec![shadow(0.0, 2.0, 1.0, 0x00000066)]).pointer_events(PointerEvents::None);
    let (g1, g2, g3, g4) = (go.clone(), go.clone(), go.clone(), go);
    // Dari abu-abu atau hitam, memilih rona berarti ingin warnanya kelihatan.
    let tinted = |h: f64, (_, s, v): (f64, f64, f64)| (h, if s < 0.05 { 0.7 } else { s }, if v < 0.1 { 0.8 } else { v });
    let square = drag(nudge(view().w(p(w)).h(p(TALL)).rounded(p(8.0)).border(p(1.0)).border_color(LINE_BOX).overflow_hidden(), Rc::new(move |x, y| {
        let (h, s, v) = at.get_untracked();
        g3((h, (s + x).clamp(0.0, 1.0), (v + y).clamp(0.0, 1.0)));
    })).label("Saturation and brightness").accessibility_value(move || said(format!("Saturation {:.0}%, brightness {:.0}%", at.get().1 * 100.0, at.get().2 * 100.0)))
        .bg(move || solid(from_hsv(at.get().0, 1.0, 1.0)))
        .child(view().absolute().inset(p(0.0)).pointer_events(PointerEvents::None).bg_linear_to_r().gradient_from(rgba(0xffffffff)).gradient_to(rgba(0xffffff00)))
        .child(view().absolute().inset(p(0.0)).pointer_events(PointerEvents::None).bg_linear_to_b().gradient_from(rgba(0x00000000)).gradient_to(rgba(0x000000ff)))
        .child(dot().left(move || p(at.get().1 * w - 7.0)).top(move || p((1.0 - at.get().2) * TALL - 7.0))),
        Rc::new(move |x, y| g1((at.get_untracked().0, (x / w).clamp(0.0, 1.0), (1.0 - y / TALL).clamp(0.0, 1.0)))));
    let rainbow = canvas(move || {
        let mut g = Sketch::default();
        for i in 0..60 {
            g.rect(i as f64 * w / 60.0, 0.0, w / 60.0 + 0.6, 14.0, 0.0, solid(from_hsv(i as f64 * 6.0 + 3.0, 1.0, 1.0)));
        }
        g.painter(false)
    }).w(p(w)).h(p(14.0)).pointer_events(PointerEvents::None);
    let hue = drag(nudge(view().w(p(w)).h(p(16.0)).rounded(p(8.0)).border(p(1.0)).border_color(LINE_BOX), Rc::new(move |x, y| {
        let c = at.get_untracked();
        g4(tinted((c.0 + (x + y) * 359.9).clamp(0.0, 359.9), c));
    })).label("Hue").accessibility_value(move || said(format!("{:.0} degrees", at.get().0))).child(view().rounded(p(7.0)).overflow_hidden().pointer_events(PointerEvents::None).child(rainbow)).child(dot().top(p(0.0)).left(move || p(at.get().0 / 360.0 * w - 7.0))),
        Rc::new(move |x, _| {
            g2(tinted((x / w).clamp(0.0, 1.0) * 359.9, at.get_untracked()));
        }));
    let code = boxed(bound(text, "#4355c9", false).label("Color code").font_family(MONO).text_size(p(13.0)).on_change(move |t: &str| {
        text.set(t.into());
        let t = t.trim();
        let t = if t.starts_with('#') { t.to_string() } else { format!("#{t}") };
        if let Some(c) = read(&t).filter(|c| *c != now.get_untracked()) {
            set("typed", &hex(c));
        }
    })).w(p(116.0)).flex_none();
    view().gap(p(10.0)).child(square).child(hue).child(row().gap(p(9.0)).child(view().w(p(44.0)).h(p(36.0)).rounded(p(8.0)).border(p(1.0)).border_color(LINE_BOX).bg(move || solid(now.get()))).child(code))
}

// Template

/// Semua template: buatan sendiri dulu, lalu bawaan Tilik.
pub fn all_dresses(s: Show) -> Vec<Dress> {
    s.own.with(|o| o.iter().map(|t| Dress::own(t.id, &t.name, &t.body)).collect::<Vec<_>>()).into_iter().chain(THEMES.map(Dress::tilik)).collect()
}
pub fn templates(s: Show, me: &ElementRef) {
    let sh = s.sh;
    s.finish();
    sh.panel_by(me, 638.0, move || {
        let now = s.dress.with_untracked(|d| d.worn.clone());
        let all = all_dresses(s).into_iter().map(|d| {
            let on = d.worn == now;
            let d = Rc::new(d);
            let worn = d.worn.clone();
            view().w(p(142.0)).gap(p(6.0)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Radio).label(d.name.clone())
                .child(view().child(sample(&d, sample_of(&d, 0), 142.0)).when(on, |v| v.child(view().absolute().inset(p(-3.0)).rounded(p(8.0)).border(p(2.5)).border_color(NILA).pointer_events(PointerEvents::None))))
                .child(say(d.name.clone(), 600, 13.0, 19.0).truncate())
                .on_press(move || {
                    sh.shut();
                    let look = match &worn {
                        Worn::Own(id) => s.own.with_untracked(|o| o.iter().find(|t| t.id == *id).map(|t| t.body.clone())),
                        Worn::Tilik(_) => None,
                    };
                    s.edit("", |d| (d.template, d.look) = (worn.clone(), look));
                })
        }).collect::<Vec<_>>();
        view().child(vertical_scroll().max_h(p(500.0)).child(view().px(p(16.0)).py(p(14.0)).child(view().flex_row().flex_wrap().gap_x(p(12.0)).gap_y(p(14.0)).children(all))))
            .child(row().px(p(16.0)).py(p(10.0)).border_t(p(1.0)).border_t_color(LINE2).child(link("plus", "New template", move || {
                sh.shut();
                sh.go(Page::Template(None));
            })))
    });
}

// Satu slide untuk tiap isi kolom

/// Yang tampil selama kolom datanya belum ada: masih dibaca, atau kenapa tidak bisa dibaca.
pub fn unread(s: Show, books: Signal<Option<Result<(), Fail>>>) -> View {
    match books.get() {
        Some(Err(e)) => view().px(p(10.0)).child(problem(&e, Some(Box::new(move || {
            books.set(None);
            s.read_books(books);
        })))),
        _ => loading().h(p(120.0)),
    }
}
/// Slide yang disalin untuk satu isi kolom.
fn branch(d: &mut Deck, from: &Slide, id: &str, v: &Value) -> Slide {
    let name = v.as_str().map_or_else(|| v.to_string(), String::from);
    let mut x = d.copy(from);
    x.picked.insert(id.into(), json!({ "op": "=", "args": [v] }));
    if let Some(e) = x.els.iter_mut().find(|e| e.t == T::Text && e.f && !e.num && !e.kit) {
        if e.ph {
            e.fill(vec![Run::word(&name)]);
        } else {
            e.runs.insert(0, Run::word(&format!("{name}: ")));
        }
    }
    x
}
pub fn repeat(s: Show) {
    let sh = s.sh;
    s.finish();
    let from = s.here.get_untracked();
    if crate::deck::cards_of(&from).is_empty() {
        return sh.toast("Add a chart or a number to this slide first. Each copy then shows its own part of the data.", true, None);
    }
    sh.dialog("One slide for each\u{2026}", 900.0, move || {
        let books = signal(None);
        s.read_books(books);
        let from = from.clone();
        let field: Signal<Option<Rc<Pick>>> = signal_with(None, SignalEquals::Never);
        let list: Signal<Option<Rc<Result<(Vec<Value>, bool), Fail>>>> = signal_with(None, SignalEquals::Never);
        let off: Signal<Rc<Vec<Value>>> = signal(Rc::default());
        let take = move |c: Pick| {
            let id = c.r["field"].as_i64().unwrap_or(0);
            batch(|| {
                field.set(Some(Rc::new(c)));
                list.set(None);
                off.set(Rc::default());
            });
            spawn(async move { list.set(Some(Rc::new(load_values(id, "", None).await))) });
        };
        // Filter yang sudah ada dipakai lagi. Kalau belum ada, dibuat saat slidenya ditambahkan.
        let param = computed(move || {
            let c = field.get()?;
            let ty = if c.is_num() && !c.means(&["category", "score"]) { "number" } else { "text" };
            Some(s.rules.with(|r| {
                if let Some(x) = r.0.iter().find(|x| x["type"] == ty && x["field"] == c.r["field"]) {
                    return x.clone();
                }
                json!({ "id": slug(&c.label, &r.0), "name": c.label, "type": ty, "field": c.r["field"] })
            }))
        });
        let ticked = computed(move || match list.get().as_deref() {
            Some(Ok((all, _))) => off.with(|o| all.iter().filter(|v| !o.contains(v)).cloned().collect::<Vec<_>>()),
            _ => Vec::new(),
        });
        // Contohnya memakai data sungguhan, dengan filter yang belum tentu sudah ada di presentasinya.
        let rules = computed(move || {
            let (mut r, x) = ((*s.rules.get()).clone(), param.get());
            if let Some(x) = x.filter(|x| r.0.iter().all(|y| y["id"] != x["id"])) {
                for (id, card) in s.cards.get().iter().filter_map(|(k, c)| Some((k, c.as_ref()?))) {
                    if let Some(m) = s.books.with(|b| guess(&x, card, b.get(&crate::ask::db_of(&card.ask))?)) {
                        r.1.entry(id.to_string()).or_insert_with(|| json!({}))[x["id"].as_str().unwrap_or_default()] = m;
                    }
                }
                r.0.push(x);
            }
            Rc::new(r)
        });
        let look = s.ruled(rules);
        let first = from.clone();
        let one = from.clone();
        let two = from.clone();
        let by_column = move || s.books.with(|b| if b.is_empty() { unread(s, books) } else {
            let cards: Vec<Rc<Card>> = crate::deck::cards_of(&first).into_iter().filter_map(|c| s.card(c)).collect();
            let all = shared_columns(cards.iter().map(|c| &**c), b);
            view().rounded(p(10.0)).border(p(1.0)).border_color(LINE).child(columns(&all, |c| !c.is_time() && !(c.is_num() && !c.means(&["category", "score"])), move |_, c| take(c.clone()), None))
        });
        let ticks = move || match list.get().as_deref() {
            None => vec![loading().h(p(120.0))],
            Some(Err(e)) => vec![problem(e, None)],
            Some(Ok((all, more))) => all.iter().map(|v| {
                let (a, b) = (v.clone(), v.clone());
                check(v.as_str().map_or_else(|| v.to_string(), String::from), move || off.with(|o| !o.contains(&a)), move |on| off.update(|o| {
                    let o = Rc::make_mut(o);
                    if on { o.retain(|x| *x != b) } else { o.push(b.clone()) }
                }))
            }).chain(more.then(|| note("info", "Only the first values are listed here.", false))).collect(),
        };
        let left = view().w(p(300.0)).flex_none().child(dynamic(move || {
            let Some(c) = field.get() else {
                return view().gap(p(8.0)).child(about("Choose what splits the data.")).child(by_column());
            };
            view().gap(p(8.0)).child(row().gap(p(9.0)).child(say(c.label.clone(), 650, 14.0, 21.0).flex_1()).child(link("", "Change", move || field.set(None)))).child(vertical_scroll().max_h(p(390.0)).child(view().children(ticks())))
        }));
        let small = dynamic(move || {
            let (id, all) = (param.get().map(|x| x["id"].as_str().unwrap_or_default().to_string()), ticked.get());
            let Some(id) = id else { return vec![] };
            let slides: Vec<Slide> = all.iter().take(8).map(|v| branch(&mut Deck::default(), &one, &id, v)).collect();
            let wants: Vec<_> = slides.iter().flat_map(|x| crate::deck::cards_of(x).into_iter().map(|c| (c, x.picked.clone()))).collect();
            untracked(|| look.want(&wants));
            slides.into_iter().map(|x| {
                let w = 240.0;
                let h = (w * 540.0 / 960.0f64).round();
                row().w(p(w)).h(p(h)).rounded(p(6.0)).overflow_hidden().child(canvas(move || {
                    look.marks(&x);
                    sized(look.draw(&x, false, None), w / 960.0).painter(false)
                }).w(p(w)).h(p(h)).pointer_events(PointerEvents::None))
            }).collect::<Vec<_>>()
        });
        let add = move || {
            let (Some(x), all) = (param.get_untracked(), ticked.get_untracked()) else { return };
            if all.is_empty() {
                return;
            }
            let rules = rules.get_untracked();
            let id = x["id"].as_str().unwrap_or_default().to_string();
            sh.dialog.set(None);
            s.insert_slides(|d| {
                (d.params, d.maps) = (rules.0.clone(), rules.1.clone());
                all.iter().map(|v| branch(d, &two, &id, v)).collect()
            });
            sh.toast(format!("{} added.", crate::format::count(all.len() as i64, "slide")), false, None);
        };
        let body = view().flex_row().gap(p(22.0)).min_h(p(420.0)).child(left)
            .child(view().flex_1().rounded(p(12.0)).bg(WELL).p(p(16.0)).child(vertical_scroll().max_h(p(440.0)).child(view().flex_row().flex_wrap().gap(p(12.0)).justify_center().child(small))).child(when(move || field.with(Option::is_none), || about("Each slide is filtered to its own value."))));
        (body, vec![button(Kind::Bare, "", "Cancel").on_press(move || sh.dialog.set(None)), wait(button(Kind::Main, "", "Add slides"), move || !ticked.with(Vec::is_empty)).on_press(add)])
    });
}
