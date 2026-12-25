//! Kerangka jendela: bilah atas, pilihan halaman, dan lapisan keterangan.
use crate::ask::{Draft, ask};
use crate::board::{board, new_board};
use crate::Order;
use crate::copies::Renewed;
use crate::data::{Boot, Copied, Fail, Item, Origin, Picked, Source, get, put};
use crate::find::finder;
use crate::format::set_prefs;
use crate::home::home;
use crate::settings::settings;
use crate::source::{data, source, table};
use crate::look::*;
use crate::folder::{folder, trash};
use crate::over::{Dialog, Menu, Panel, Toast, item, overlay, toasts};
use crate::ui::*;
use crate::frame::{close, zoom};
use crate::soft::*;
use nsh_core::desktop::{WindowAttributes, WindowMode};
use nsh_core::element::desktop::{WindowRef, current_window, window as app_window};
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{LazyLock, Mutex};

#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Home,
    /// Dashboard, dan isi filter yang dibawa dari dashboard sebelumnya.
    Board(i64, Rc<Picked>),
    /// Dashboard baru yang belum disimpan.
    NewBoard,
    Summary(i64),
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
    pub tab: Option<String>,
    pub down: f64,
}
type Trail = Vec<(Page, Rc<RefCell<Stay>>)>;

/// Keadaan yang dipakai semua halaman.
#[derive(Clone, Copy)]
pub struct Shell {
    /// Halaman yang pernah dibuka, dan yang sedang tampil.
    trail: Signal<(Trail, usize)>,
    pub library: Signal<Option<Rc<Vec<Item>>>>,
    pub sources: Signal<Option<Rc<Vec<Source>>>>,
    /// Salinan pertanyaan dan asal berkas di "My files". Kosong sebelum pertama kali dibaca.
    pub copies: Signal<Option<Rc<Vec<Copied>>>>,
    pub origins: Signal<Option<Rc<Vec<Origin>>>>,
    /// Yang isinya baru saja diganti, dan apakah semuanya sedang diperbarui sekaligus.
    pub renewed: Signal<Rc<Renewed>>,
    pub renewing: Signal<bool>,
    pub boot: Signal<Rc<Boot>>,
    pub hint: Signal<Option<Hint>>,
    pub full: Signal<bool>,
    pub over: Signal<Option<Menu>>,
    pub panel: Signal<Option<Panel>>,
    pub dialog: Signal<Option<Dialog>>,
    pub toast: Signal<Option<Toast>>,
    find: Signal<bool>,
    /// Diisi halaman yang bisa punya perubahan belum disimpan.
    pub guard: Signal<Option<Rc<dyn Fn() -> bool>>>,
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
    fn leave(&self, then: impl Fn(Shell) + 'static) {
        let me = *self;
        self.find.set(false);
        if untracked(|| self.unsaved()) {
            self.confirm("Discard changes?", "This page has unsaved changes.", "Discard changes", move || then(me));
        } else {
            then(me);
        }
    }
    fn unsaved(&self) -> bool {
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
                all.push((to, Rc::default()));
                *at += 1;
            });
        }
    }
    fn turn(&self, by: isize) {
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
        self.trail.update(|(all, at)| all[*at] = (to, Rc::default()));
    }
    /// Halaman yang belum ada di jendela ini dibuka di browser, dengan mesin yang sama.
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
            _ = blocking(|| std::thread::sleep(std::time::Duration::from_millis(1200))).await;
        }
    }
    fn start(&self) {
        let me = *self;
        me.ready.set(None);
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
                _ = blocking(|| std::thread::sleep(std::time::Duration::from_secs(1))).await;
                wait = get::<Boot>("/api/boot").await.is_ok_and(|b| b.preparing);
                me.load_library();
            }
            if let Some(to) = FIRST.take() {
                me.go(match to.strip_prefix("ask/").map(str::parse) {
                    _ if to == "sql" => Page::sql(None),
                    Some(Ok(id)) => Page::card(id),
                    Some(_) => Page::query(Value::Null, Value::Null),
                    None => Page::Board(to.parse().unwrap_or(1), Rc::default()),
                });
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
        sh.menu_under(e, wide("New", 600, 13.5) + 51.0, 34.0, true, vec![item("search", "Question", move || sh.go(Page::query(Value::Null, Value::Null))), item("sql", "SQL", move || sh.go(Page::sql(None))), item("board", "Dashboard", move || sh.go(Page::NewBoard))]);
    };
    row().h(p(56.0)).flex_none().px(move || p(if slim() { 10.0 } else { 18.0 })).gap(move || p(if slim() { 2.0 } else { 6.0 })).bg(PAGE).border_b(p(1.0)).border_b_color(LINE)
        .child(row().mr(p(4.0)).ml(p(-8.0)).child(small("chevLeft", "Back", -1)).child(small("chevRight", "Forward", 1)))
        .child(row().mr(move || p(if slim() { 2.0 } else { 14.0 })).cursor_pointer().accessible(true).label("Tilik, go to home").on_press(move || sh.go(Page::Home)).child(logo()))
        .child(row().gap(p(2.0)).child(link("home", "Home", Page::Home)).child(link("database", "Data", Page::Data)).child(link("folder", "Collection", Page::Folder(None))))
        .child(row().h(p(34.0)).min_w(move || p(if slim() { 36.0 } else { 210.0 })).ml(move || p(if slim() { 2.0 } else { 10.0 })).pl(move || p(if slim() { 10.0 } else { 12.0 })).pr(move || p(if slim() { 10.0 } else { 7.0 })).gap(p(8.0)).rounded(p(8.0)).bg(WELL).text_color(INK2).soft().hover(|s| s.bg(WASH)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label("Search").on_press(move || sh.find.set(true))
            .child(icon("search", 16.0)).child(when(move || !slim(), || row().flex_1().gap(p(8.0)).child(say("Search", 450, 14.0, 21.0).flex_1()).child(view().px(p(6.0)).py(p(2.0)).rounded(p(5.0)).bg(WASH).child(say("Ctrl K", 450, 11.0, 16.5).font_family(MONO))))))
        .child(view().flex_1())
        .child(button(Kind::Main, "plus", "New").on_press(move |e: &PressEvent| fresh(e)))
        .child(tool("Settings", 34.0, icon("settings", 16.0)).on_press(move || sh.go(Page::Settings)))
}

fn page(sh: Shell) -> impl IntoElement {
    obey(current_window());
    crate::sql::learn();
    on_key("mod+k", move |_| {
        // Dialog yang sedang diisi tidak ditimpa, sedangkan menu yang terbuka ditutup supaya Enter sampai ke pencarian.
        if sh.dialog.with_untracked(|d| d.is_some()) {
            return;
        }
        sh.hint.set(None);
        sh.shut();
        sh.find.set(true);
    });
    on_key("alt+left", move |_| sh.turn(-1));
    on_key("alt+right", move |_| sh.turn(1));
    // Shift ikut diterima, karena di banyak papan ketik tanda plus baru muncul bersamanya.
    for (key, by) in [("mod+plus", 1), ("mod+shift+plus", 1), ("mod+minus", -1), ("mod+shift+minus", -1), ("mod+0", 0)] {
        on_key_with(key, KeyOptions { when: When::Always, repeat: true, ..KeyOptions::default() }, move |_| {
            sh.hint.set(None);
            zoom(by);
        });
    }
    view().flex_1().bg(PAGE).text_color(INK).font_family(SANS).text_size(p(14.0))
        .child(when(move || !sh.full.get(), move || bar(sh)))
        .child(dynamic(move || match sh.ready.get() {
            None => loading(),
            Some(Err(e)) => empty("power", "Tilik's engine is not answering", &e.message).child(button(Kind::Soft, "refresh", "Try again").mt(p(9.0)).on_press(move || sh.start())),
            Some(Ok(())) => view().flex_1().child(dynamic(move || match sh.page() {
                Page::Home => home(sh),
                Page::Board(id, from) => board(sh, format!("/api/boards/{id}"), Some(id), from),
                Page::Folder(id) => folder(sh, id),
                Page::Trash => trash(sh),
                Page::Data => data(sh),
                Page::Source(id) => source(sh, id),
                Page::Table(id) => table(sh, id),
                Page::Settings => settings(sh),
                Page::Ask(draft) => ask(sh, draft),
                Page::NewBoard => new_board(sh),
                Page::Summary(id) => board(sh, format!("/api/tables/{id}/insight"), None, Rc::default()),
            }.enter(RISE))),
        }))
        .child(finder(sh, sh.find))
        .child(hints(sh.hint))
        .child(overlay(sh))
        .child(toasts(sh))
}

/// Perintah dari mesin dan dari jendelanya. Ditunggu di utas lain, jadi jendela yang diam tidak bekerja apa-apa.
static ORDERS: LazyLock<(Sender<Order>, Mutex<Receiver<Order>>)> = LazyLock::new(|| {
    let (to, from) = channel();
    (to, Mutex::new(from))
});
pub fn tell(o: Order) {
    let _ = ORDERS.0.send(o);
}
fn next() -> Option<Order> {
    ORDERS.1.lock().unwrap_or_else(|e| e.into_inner()).recv().ok()
}
fn obey(me: WindowRef) {
    spawn(async move {
        while let Ok(Some(o)) = blocking(next).await {
            match o {
                Order::Focus => me.focus(),
                Order::Dark(on) => set_color_scheme(on.map_or(Appearance::default(), |d| if d { Appearance::Dark } else { Appearance::Light })),
                Order::Full => {
                    let full = untracked(|| me.state()).is_some_and(|s| s.mode == WindowMode::FullScreen);
                    me.set_mode(if full { WindowMode::Normal } else { WindowMode::FullScreen });
                }
                Order::Exit => close(),
            }
        }
    });
}

#[component]
pub fn App() -> impl IntoElement {
    let sh = Shell { trail: signal_with((vec![(Page::Home, Rc::default())], 0), SignalEquals::Never), library: signal(None), sources: signal(None), copies: signal(None), origins: signal(None), renewed: signal_with(Rc::default(), SignalEquals::Never), renewing: signal(false), boot: signal(Rc::default()), hint: signal(None), full: signal(false), over: signal_with(None, SignalEquals::Never), panel: signal_with(None, SignalEquals::Never), dialog: signal_with(None, SignalEquals::Never), toast: signal_with(None, SignalEquals::Never), find: signal(false), guard: signal_with(None, SignalEquals::Never), ready: signal(None) };
    sh.start();
    sh.watch_files();
    app_window().id("main").title("Tilik").default_size(size(px(1280.0), px(840.0))).restore_bounds(true)
        // Selama ada yang belum disimpan, tombol tutup bertanya dulu. Selain itu jendelanya langsung tertutup, walaupun sedang sibuk.
        .attributes(move || {
            let mut a = WindowAttributes::default();
            a.close_on_press = Some(!sh.unsaved());
            a
        })
        .on_close_press(move |_| if untracked(|| sh.unsaved()) { sh.leave(|_| close()) })
        .content(move || page(sh))
}
// Dashboard atau pertanyaan yang langsung dibuka: "3" atau "ask/3". Hanya dipakai saat menguji.
thread_local! { static FIRST: std::cell::Cell<Option<String>> = std::cell::Cell::new(std::env::var("TILIK_BOARD").ok()); }
