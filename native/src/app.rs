//! Kerangka jendela: bilah atas, pilihan halaman, dan lapisan keterangan.
use crate::ask::{Draft, ask};
use crate::board::{board, new_board};
use crate::copies::Renewed;
use crate::data::{Boot, Copied, Fail, Item, Origin, Picked, Source, get, post, put};
use crate::find::finder;
use crate::format::set_prefs;
use crate::home::home;
use crate::settings::{Section, settings};
use crate::source::{data, source, table};
use crate::look::*;
use crate::folder::{folder, trash};
use crate::over::{Dialog, Menu, Panel, Row, Toast, item, overlay, toasts};
use crate::ui::*;
use crate::frame::{close, framed, guest, obey, veil, zoom};
use crate::route::{page_of, path_of};
use crate::soft::*;
use nsh_core::desktop::WindowAttributes;
use nsh_core::element::desktop::{current_window, window as app_window};
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Home,
    /// Dashboard, dan isi filter yang dibawa dari dashboard sebelumnya.
    Board(i64, Rc<Picked>),
    /// Dashboard atau presentasi yang dibuka penerima tautannya. Isinya kunci dari tautan itu.
    Shared(String),
    /// Dashboard baru yang belum disimpan.
    NewBoard,
    Summary(i64),
    /// Presentasi yang tersimpan.
    Slides(i64),
    /// Presentasi baru. Isinya dashboard yang langsung dijadikan slide.
    NewSlides(Option<i64>),
    /// Template slide buatan sendiri. Kosong: yang baru.
    Template(Option<i64>),
    /// Pertanyaan: nomornya kalau sudah tersimpan, dan isi yang belum disimpan. Halamannya terus memperbarui catatan ini,
    /// jadi tombol kembali membukanya persis seperti saat ditinggalkan.
    Ask(Draft),
    Folder(Option<i64>),
    Trash,
    Data,
    Source(i64),
    Table(i64),
    Settings,
}

impl Page {
    pub fn card(id: i64) -> Page {
        Page::Ask(Rc::new(RefCell::new(json!({ "id": id }))))
    }
    /// Pertanyaan sementara. Kosong: pilih datanya dulu.
    pub fn query(ask: Value, viz: Value) -> Page {
        Page::draft(if ask.is_null() { json!({}) } else { json!({ "ask": ask, "viz": viz }) })
    }
    /// SQL baru. Tanpa database: yang terakhir dipakai.
    pub fn sql(db: Option<i64>) -> Page {
        Page::draft(json!({ "sql": true, "db": db }))
    }
    /// Pertanyaan dengan catatan yang sudah terisi.
    pub fn draft(v: Value) -> Page {
        Page::Ask(Rc::new(RefCell::new(v)))
    }
}

/// Yang perlu diingat saat sebuah dashboard ditinggalkan, supaya tombol kembali membukanya persis seperti tadi.
#[derive(Clone, Default)]
pub struct Stay {
    pub picked: Option<Picked>,
    /// Isi filter yang berbeda dari bawaannya. Null: dikosongkan.
    pub odd: Picked,
    pub tab: Option<String>,
    /// Tab yang terbuka, kalau bukan yang pertama.
    pub turned: Option<String>,
    pub down: f64,
}
type Trail = Vec<Step>;
/// Satu halaman di jejak, catatannya, dan nomornya. Nomor yang sama tidak pernah dipakai dua kali.
type Step = (Page, Rc<RefCell<Stay>>, u64);
fn step(page: Page, stay: Stay) -> Step {
    thread_local! { static LAST: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
    LAST.set(LAST.get() + 1);
    (page, Rc::new(RefCell::new(stay)), LAST.get())
}

/// Keadaan yang dipakai semua halaman.
#[derive(Clone, Copy)]
pub struct Shell {
    /// Halaman yang pernah dibuka, dan yang sedang tampil.
    trail: Signal<(Trail, usize)>,
    /// Naik setiap kali isi halaman yang ikut di alamatnya berubah.
    moved: Signal<u32>,
    pub library: Signal<Option<Rc<Vec<Item>>>>,
    pub sources: Signal<Option<Rc<Vec<Source>>>>,
    /// Salinan pertanyaan dan asal berkas di "My files". Kosong sebelum pertama kali dibaca.
    pub copies: Signal<Option<Rc<Vec<Copied>>>>,
    pub origins: Signal<Option<Rc<Vec<Origin>>>>,
    /// Yang isinya baru saja diganti, dan apakah semuanya sedang diperbarui sekaligus.
    pub renewed: Signal<Rc<Renewed>>,
    pub renewing: Signal<bool>,
    pub boot: Signal<Rc<Boot>>,
    /// Bagian Settings yang terbuka.
    pub section: Signal<Section>,
    /// Yang sedang dibagikan lewat tautan.
    pub shares: Signal<Rc<crate::share::Shares>>,
    /// Pembaruan Tilik sendiri.
    pub news: Signal<Rc<crate::update::News>>,
    pub hint: Signal<Option<Hint>>,
    pub full: Signal<bool>,
    pub over: Signal<Option<Menu>>,
    pub panel: Signal<Option<Panel>>,
    pub dialog: Signal<Option<Dialog>>,
    pub toast: Signal<Option<Toast>>,
    find: Signal<bool>,
    /// Diisi halaman yang bisa punya perubahan belum disimpan.
    pub guard: Signal<Option<Rc<dyn Fn() -> bool>>>,
    /// Jendela ini dibuka dari sebuah tautan, dan alamatnya belum disetujui. Selama itu tidak ada yang dihubungi.
    pub meeting: Signal<bool>,
    ready: Signal<Option<Result<(), Fail>>>,
}
impl Shell {
    pub fn page(&self) -> Page {
        self.trail.with(|(all, at)| all[*at].0.clone())
    }
    pub fn stay(&self) -> Rc<RefCell<Stay>> {
        self.trail.with_untracked(|(all, at)| all[*at].1.clone())
    }
    /// Pindah halaman. Perubahan yang belum disimpan ditanyakan dulu.
    pub fn go(&self, to: Page) {
        self.leave(move |me| me.hop(to.clone()));
    }
    /// Catatan halaman yang terbuka berubah.
    pub fn mark(&self) {
        self.moved.update(|n| *n = n.wrapping_add(1));
    }
    /// Nomor halaman yang terbuka, urutannya di jejak, alamatnya, dan judulnya. Dibaca ulang setiap kali salah satunya berubah.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub fn place(&self) -> (u64, usize, String, String) {
        self.moved.get();
        let (page, stay, id, at) = self.trail.with(|(all, at)| (all[*at].0.clone(), all[*at].1.clone(), all[*at].2, *at));
        let named = |kind: &str, id: i64| self.library.with(|l| l.iter().flat_map(|l| l.iter()).find(|x| x.kind == kind && x.id == id).map(|x| x.name.clone()));
        let name = match &page {
            Page::Home => None,
            Page::Board(id, _) => named("board", *id),
            Page::Shared(_) => self.boot.with(|b| b.name.clone()),
            Page::Ask(d) => match d.borrow()["id"].as_i64() {
                Some(id) => named("card", id),
                None => Some("New peek".into()),
            },
            Page::Folder(Some(id)) => named("folder", *id),
            Page::NewBoard => Some("New dashboard".into()),
            Page::Slides(id) => named("deck", *id),
            Page::NewSlides(_) => Some("New slides".into()),
            Page::Template(_) => Some("Slide template".into()),
            Page::Folder(None) => Some("Library".into()),
            Page::Trash => Some("Trash".into()),
            Page::Settings => Some("Settings".into()),
            Page::Summary(_) => Some("Summary".into()),
            Page::Data | Page::Source(_) | Page::Table(_) => Some("Data".into()),
        };
        let path = path_of(&page, &stay.borrow());
        (id, at, path, name.map_or("Tilik".into(), |n| format!("{n} \u{b7} Tilik")))
    }
    /// Browser pindah ke halaman bernomor ini, atau ke alamat yang belum pernah dibuka di sini.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub fn arrive(&self, id: u64, path: &str) {
        let (now, at) = self.trail.with_untracked(|(all, at)| (all[*at].2, all.iter().position(|s| s.2 == id)));
        if id == now {
            return;
        }
        self.find.set(false);
        self.clear();
        if let Some(to) = at {
            return self.trail.update(|t| t.1 = to);
        }
        let to = page_of(path);
        if to.is_none() {
            self.toast("This page doesn't exist.", true, None);
        }
        let (page, stay) = to.unwrap_or((Page::Home, Stay::default()));
        self.trail.set((vec![step(page, stay)], 0));
    }
    pub fn leave(&self, then: impl Fn(Shell) + 'static) {
        let me = *self;
        self.find.set(false);
        if untracked(|| self.unsaved()) {
            self.confirm("Discard changes?", "This page has unsaved changes.", "Discard changes", move || then(me));
        } else {
            then(me);
        }
    }
    pub fn unsaved(&self) -> bool {
        self.guard.get().is_some_and(|g| g())
    }
    fn clear(&self) {
        self.hint.set(None);
        self.shut();
        self.dialog.set(None);
        self.guard.set(None);
    }
    /// Pindah tanpa bertanya, misalnya ke data di balik sebuah titik. Tombol kembali mengembalikan isinya.
    pub fn hop(&self, to: Page) {
        self.clear();
        if untracked(|| self.page()) != to {
            self.trail.update(|(all, at)| {
                all.truncate(*at + 1);
                all.push(step(to, Stay::default()));
                *at += 1;
            });
        }
    }
    fn turn(&self, by: isize) {
        if !crate::frame::OWN {
            return crate::frame::turn(by);
        }
        let (all, at) = untracked(|| self.trail.with(|(all, at)| (all.len(), *at)));
        let to = at.saturating_add_signed(by).min(all - 1);
        if to != at {
            self.leave(move |me| {
                me.clear();
                me.trail.update(|t| t.1 = to);
            });
        }
    }
    /// Ganti halaman yang sedang tampil, tanpa menambah jejak.
    pub fn swap(&self, to: Page) {
        self.clear();
        self.trail.update(|(all, at)| all[*at] = step(to, Stay::default()));
    }
    /// Buka halaman ini di browser. Browsernya belum memegang kunci, jadi mesinnya yang membukakan.
    pub fn browse(self, path: String) {
        spawn(async move {
            if let Err(e) = post::<Value>("/api/window", json!({ "do": "browser", "path": path })).await {
                self.failed(&e);
            }
        });
    }
    /// Berkas yang ikut Tilik, dibuka di browser. Isinya sama untuk semua orang, jadi tidak butuh kunci.
    pub fn web(&self, path: &str) {
        drop(open_url(crate::data::address(path)));
    }
    pub fn load_library(&self) {
        spawn(self.read_library());
    }
    pub async fn read_library(self) {
        if let Ok(all) = get::<Vec<Item>>("/api/library").await {
            self.library.set(Some(Rc::new(all)));
        }
        // Tautan ke dashboard di tempat sampah tidak berlaku.
        if !guest() {
            self.read_shares().await;
        }
    }
    pub fn starred(&self, kind: &str, id: i64) -> bool {
        self.library.with(|l| l.iter().flat_map(|l| l.iter()).any(|x| x.kind == kind && x.id == id && x.starred))
    }
    pub fn star(&self, kind: &'static str, id: i64) {
        let (me, on) = (*self, !untracked(|| self.starred(kind, id)));
        spawn(async move {
            if put(format!("/api/library/{kind}/{id}"), json!({ "starred": on })).await.is_ok() {
                me.load_library();
            }
        });
    }
    /// Pasang pengaturan yang baru dibaca.
    fn booted(&self, b: Boot) {
        set_prefs(&b.now, &b.settings);
        set_color_scheme(match b.settings.get("theme").and_then(|t| t.as_str()) {
            Some("dark") => Appearance::Dark,
            Some("light") => Appearance::Light,
            _ => Appearance::default(),
        });
        self.boot.set(Rc::new(b));
    }
    pub fn set(&self, name: &str, v: Value) {
        let (me, body) = (*self, json!({ name: v }));
        spawn(async move {
            match crate::data::set(body).await {
                Ok(b) => me.booted(b),
                Err(e) => me.failed(&e),
            }
        });
    }
    /// Baca daftar sumber data. Benar kalau masih ada yang tabelnya sedang dibaca.
    pub async fn read_sources(self) -> Result<bool, Fail> {
        let all = get::<Vec<Source>>("/api/sources").await?;
        let busy = all.iter().any(|s| s.status == "syncing");
        self.sources.set(Some(Rc::new(all)));
        Ok(busy)
    }
    /// Baca daftar sumber data, dan ulangi selama masih ada yang tabelnya sedang dibaca.
    pub async fn watch_sources(self) {
        loop {
            match self.read_sources().await {
                Ok(false) => return,
                Ok(true) => {}
                Err(e) => return self.failed(&e),
            }
            timer(std::time::Duration::from_millis(1200)).await;
        }
    }
    pub fn start(&self) {
        let me = *self;
        me.ready.set(None);
        if guest() {
            return drop(spawn(async move {
                let got = get::<Boot>("/api/boot").await;
                if let Ok(b) = &got {
                    me.booted(b.clone());
                    me.mark();
                }
                me.ready.set(Some(got.map(|_| ())));
            }));
        }
        spawn(async move {
            let got = get::<Boot>("/api/boot").await;
            if let Ok(b) = &got {
                me.booted(b.clone());
            }
            let mut wait = got.as_ref().is_ok_and(|b| b.preparing);
            me.ready.set(Some(got.map(|_| ())));
            // Pembukaan pertama: tunggu data contohnya selesai dibuat, lalu segarkan daftarnya.
            let fresh = wait;
            while wait {
                timer(std::time::Duration::from_secs(1)).await;
                wait = get::<Boot>("/api/boot").await.is_ok_and(|b| b.preparing);
                me.load_library();
            }
            if fresh {
                me.boot.update(|b| Rc::make_mut(b).preparing = false);
            }
            if let Some(to) = FIRST.take() {
                me.go(match to.strip_prefix("ask/").map(str::parse) {
                    _ if to == "sql" => Page::sql(None),
                    Some(Ok(id)) => Page::card(id),
                    Some(_) => Page::query(Value::Null, Value::Null),
                    None => Page::Board(to.parse().unwrap_or(1), Rc::default()),
                });
            }
            if untracked(|| me.boot.with(|b| b.unseen)) {
                me.whats_new(true);
            }
            if fresh {
                me.watch_sources().await;
            }
        });
        me.load_library();
    }
}

/// Jendela yang sempit: menu tinggal ikonnya.
pub fn slim() -> bool {
    window().width.0 <= 860.0
}

fn bar(sh: Shell) -> View {
    let small = |sign, name, by: isize| tool(name, 28.0, icon(sign, 16.0)).on_press(move || sh.turn(by));
    let link = move |sign: &str, name: &'static str, to: Page| {
        let mine = to.clone();
        let here = move || match (&mine, sh.page()) {
            (Page::Folder(_), Page::Folder(_) | Page::Trash) | (Page::Data, Page::Data | Page::Source(_) | Page::Table(_)) => true,
            (m, now) => *m == now,
        };
        let lit = here.clone();
        row().h(p(34.0)).px(move || p(if slim() { 10.0 } else { 12.0 })).gap(p(7.0)).rounded(p(8.0)).flex_none().cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Link).label(name)
            .bg(move || if here() { WASH } else { fade(PAGE, 0.0, 0.0) })
            .text_color(move || if lit() { INK } else { INK2 })
            .soft().hover(|s| s.text_color(INK))
            .on_press(move || sh.go(to.clone()))
            .child(icon(sign, 16.0)).child(when(move || !slim(), move || say(name, 600, 14.0, 21.0)))
    };
    let fresh = move |e: &PressEvent| {
        sh.menu_under(e, wide("New", 600, 13.5) + 51.0, 34.0, true, vec![item("search", "Peek", move || sh.go(Page::query(Value::Null, Value::Null))), item("sql", "SQL", move || sh.go(Page::sql(None))), item("board", "Dashboard", move || sh.go(Page::NewBoard)), item("layers", "Slides", move || sh.go(Page::NewSlides(None))), Row::Line, item("folderPlus", "Folder", move || sh.name_folder(None, None)), item("upload", "Upload file", move || crate::upload::pick(sh))]);
    };
    row().h(p(56.0)).flex_none().px(move || p(if slim() { 10.0 } else { 18.0 })).gap(move || p(if slim() { 2.0 } else { 6.0 })).bg(PAGE).border_b(p(1.0)).border_b_color(LINE)
        .when(framed(), |v| v.child(row().mr(p(4.0)).ml(p(-8.0)).child(small("chevLeft", "Back", -1)).child(small("chevRight", "Forward", 1))))
        .child(row().mr(move || p(if slim() { 2.0 } else { 14.0 })).cursor_pointer().accessible(true).label("Tilik, go to home").on_press(move || sh.go(Page::Home)).child(logo()))
        .child(row().gap(p(2.0)).child(link("home", "Home", Page::Home)).child(link("database", "Data", Page::Data)).child(link("folder", "Library", Page::Folder(None))))
        .child(row().h(p(34.0)).min_w(move || p(if slim() { 36.0 } else { 210.0 })).ml(move || p(if slim() { 2.0 } else { 10.0 })).pl(move || p(if slim() { 10.0 } else { 12.0 })).pr(move || p(if slim() { 10.0 } else { 7.0 })).gap(p(8.0)).rounded(p(8.0)).bg(WELL).text_color(INK2).soft().hover(|s| s.bg(WASH)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label("Search").on_press(move || sh.find.set(true))
            .child(icon("search", 16.0)).child(when(move || !slim(), || row().flex_1().gap(p(8.0)).child(say("Search", 450, 14.0, 21.0).flex_1()).child(view().px(p(6.0)).py(p(2.0)).rounded(p(5.0)).bg(WASH).child(say(if apple() { "\u{2318}K" } else { "Ctrl K" }, 450, 11.0, 16.5).font_family(MONO))))))
        .child(view().flex_1())
        .child(crate::update::badge(sh))
        .child(button(Kind::Main, "plus", "New").on_press(move |e: &PressEvent| fresh(e)))
        .child(tool("Settings", 34.0, icon("settings", 16.0)).on_press(move || sh.go(Page::Settings)))
}

fn page(sh: Shell) -> impl IntoElement {
    obey(sh, current_window());
    crate::sql::learn();
    crate::letters::start();
    let bare = guest();
    on_key("mod+k", move |_| if !bare {
        // Dialog yang sedang diisi tidak ditimpa, sedangkan menu yang terbuka ditutup supaya Enter sampai ke pencarian.
        if sh.dialog.with_untracked(|d| d.is_some()) {
            return;
        }
        sh.hint.set(None);
        sh.shut();
        sh.find.set(true);
    });
    // Di browser, tombol mundur dan perbesarannya diatur browser sendiri.
    let (back, next) = if apple() { ("meta+[", "meta+]") } else { ("alt+left", "alt+right") };
    for (key, by) in [(back, -1), (next, 1)].into_iter().filter(|_| framed()) {
        on_key(key, move |_| sh.turn(by));
    }
    // Shift ikut diterima, karena di banyak papan ketik tanda plus baru muncul bersamanya.
    let zooms = [("mod+plus", 1), ("mod+shift+plus", 1), ("mod+minus", -1), ("mod+shift+minus", -1), ("mod+0", 0)];
    for (key, by) in zooms.into_iter().filter(|_| framed()) {
        on_key_with(key, KeyOptions { when: When::Always, repeat: true, ..KeyOptions::default() }, move |_| {
            sh.hint.set(None);
            zoom(by);
        });
    }
    view().flex_1().bg(PAGE).text_color(INK).font_family(SANS).text_size(p(14.0))
        .child(when(move || !bare && !sh.full.get(), move || bar(sh)))
        .child(dynamic(move || match sh.ready.get() {
            None if sh.meeting.get() => crate::join::meet(sh),
            None => loading(),
            Some(Err(e)) => empty("power", "Tilik's engine is not answering", &e.message).child(button(Kind::Soft, "refresh", "Try again").mt(p(9.0)).on_press(move || sh.start())),
            Some(Ok(())) => view().flex_1().child(dynamic(move || match sh.page() {
                Page::Home => home(sh),
                Page::Board(id, from) => board(sh, format!("/api/boards/{id}"), Some(id), from),
                // Jendela Tilik hanya membuka presentasi. Dashboard dari komputer lain tetap dibuka di browser.
                Page::Shared(_) if crate::frame::OWN || untracked(|| sh.boot.with(|b| b.joined.is_some())) => crate::join::door(sh),
                Page::Shared(_) => board(sh, "/api/board".into(), Some(0), Rc::default()),
                Page::Folder(id) => folder(sh, id),
                Page::Trash => trash(sh),
                Page::Data => data(sh),
                Page::Source(id) => source(sh, id),
                Page::Table(id) => table(sh, id),
                Page::Settings => settings(sh),
                Page::Ask(draft) => ask(sh, draft),
                Page::NewBoard => new_board(sh),
                Page::Slides(id) => crate::reel::slides(sh, id),
                Page::NewSlides(board) => crate::begin::begin(sh, board),
                Page::Template(id) => crate::reel::template(sh, id),
                Page::Summary(id) => board(sh, format!("/api/tables/{id}/insight"), None, Rc::default()),
            }.enter(RISE))),
        }))
        .child(when(move || !bare, move || crate::join::knock(sh)))
        .child(finder(sh, sh.find))
        .child(hints(sh.hint))
        .child(overlay(sh))
        .child(toasts(sh))
        .child(veil(sh))
}

#[component]
pub fn App() -> impl IntoElement {
    let sh = Shell { trail: signal_with((vec![step(if guest() { Page::Shared(crate::net::key().split('.').next().unwrap_or_default().into()) } else { Page::Home }, Stay::default())], 0), SignalEquals::Never), moved: signal(0), library: signal(None), sources: signal(None), copies: signal(None), origins: signal(None), renewed: signal_with(Rc::default(), SignalEquals::Never), renewing: signal(false), boot: signal(Rc::default()), section: signal(Section::General), shares: signal(Rc::default()), news: signal(Rc::default()), hint: signal(None), full: signal(false), over: signal_with(None, SignalEquals::Never), panel: signal_with(None, SignalEquals::Never), dialog: signal_with(None, SignalEquals::Never), toast: signal_with(None, SignalEquals::Never), find: signal(false), guard: signal_with(None, SignalEquals::Never), meeting: signal(crate::frame::OWN && guest()), ready: signal(None) };
    crate::guest::enter(sh);
    if !sh.meeting.get_untracked() {
        sh.start();
    }
    if !guest() {
        sh.watch_files();
        sh.watch_updates();
    }
    app_window().id("main").title(if crate::frame::OWN && guest() { "Shared slides \u{b7} Tilik" } else { "Tilik" }).default_size(size(px(1280.0), px(840.0))).restore_bounds(true)
        // Selama ada yang belum disimpan, tombol tutup bertanya dulu. Selain itu jendelanya langsung tertutup, walaupun sedang sibuk.
        .attributes(move || {
            let mut a = WindowAttributes::default();
            let unsaved = sh.unsaved();
            crate::frame::hold(unsaved);
            a.close_on_press = Some(!unsaved);
            a
        })
        .on_close_press(move |_| if untracked(|| sh.unsaved()) { sh.leave(|_| close()) })
        .content(move || page(sh))
}
// Dashboard atau pertanyaan yang langsung dibuka: "3" atau "ask/3". Hanya dipakai saat menguji.
thread_local! { static FIRST: std::cell::Cell<Option<String>> = std::cell::Cell::new(std::env::var("TILIK_BOARD").ok()); }
