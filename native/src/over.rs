//! Yang melayang di atas halaman: menu, dialog, dan pemberitahuan singkat.
use crate::app::Shell;
use crate::look::*;
use crate::soft::*;
use crate::ui::*;
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::task::{Poll, Waker};
use std::time::Duration;

pub type Go = Rc<dyn Fn()>;
/// Yang terjadi saat sebuah item dipilih.
#[derive(Clone)]
enum Act {
    Go(Go),
    /// Ganti isi menunya dengan daftar ini. Baris pertamanya jalan kembali.
    Open(Rc<Vec<Row>>),
    Back,
}
#[derive(Clone)]
pub struct Item {
    icon: String,
    name: String,
    /// Keadaannya sekarang, di ujung kanan.
    note: String,
    /// Some: item yang bisa dicentang.
    tick: Option<bool>,
    danger: bool,
    act: Act,
}
#[derive(Clone)]
pub enum Row {
    Line,
    Title(String),
    /// Nama yang diklik, dan nilainya.
    Head(String, String),
    Item(Item),
}
fn entry(icon: &str, name: impl Into<String>, act: Act) -> Item {
    Item { icon: icon.into(), name: name.into(), note: String::new(), tick: None, danger: false, act }
}
pub fn item(icon: &str, name: impl Into<String>, go: impl Fn() + 'static) -> Row {
    Row::Item(entry(icon, name, Act::Go(Rc::new(go))))
}
/// Item yang membuka daftar pilihannya sendiri.
pub fn nest(icon: &str, name: &str, note: &str, rows: Vec<Row>) -> Row {
    let rows = [Row::Item(entry("chevLeft", name, Act::Back)), Row::Line].into_iter().chain(rows).collect();
    Row::Item(Item { note: note.into(), ..entry(icon, name, Act::Open(Rc::new(rows))) })
}
/// Beberapa kelompok, dipisah garis. Yang kosong dilewati.
pub fn groups(all: impl IntoIterator<Item = Vec<Row>>) -> Vec<Row> {
    let mut out = Vec::new();
    for rows in all.into_iter().filter(|r| !r.is_empty()) {
        if !out.is_empty() {
            out.push(Row::Line);
        }
        out.extend(rows);
    }
    out
}
/// Yang menghapus atau membuang.
pub fn risky(icon: &str, name: impl Into<String>, go: impl Fn() + 'static) -> Row {
    Row::Item(Item { danger: true, ..entry(icon, name, Act::Go(Rc::new(go))) })
}
/// Pilihan yang sedang dipakai diberi centang.
pub fn choice(name: impl Into<String>, on: bool, go: impl Fn() + 'static) -> Row {
    Row::Item(Item { tick: Some(on), ..entry("", name, Act::Go(Rc::new(go))) })
}

/// Menu yang sedang terbuka: titik sudut atasnya, apakah titik itu tepi kanannya, dan lebar terkecilnya.
#[derive(Clone)]
pub struct Menu {
    x: f64,
    y: f64,
    end: bool,
    least: f64,
    /// Kotak cari di atasnya, untuk daftar yang panjang.
    find: Option<&'static str>,
    rows: Rc<Vec<Row>>,
}
/// Dialog yang sedang terbuka. Isi dan tombolnya dibuat saat dialognya tampil, jadi keadaannya ikut hilang saat ditutup.
#[derive(Clone)]
pub struct Dialog {
    title: String,
    w: f64,
    make: Rc<dyn Fn() -> (View, Vec<View>)>,
}
/// Kotak melayang yang isinya bebas, misalnya penyunting filter. Menu tetap bisa dibuka di atasnya.
#[derive(Clone)]
pub struct Panel {
    pub x: f64,
    /// Tepi atas dan bawah tombol yang membukanya.
    top: f64,
    pub low: f64,
    w: f64,
    make: Rc<dyn Fn() -> View>,
}
#[derive(Clone)]
pub struct Toast {
    text: String,
    bad: bool,
    act: Option<(&'static str, Go)>,
    n: u64,
}

/// Tempat jawaban sebuah pertanyaan, dan siapa yang menunggunya.
type Slot = Rc<RefCell<(Option<bool>, Option<Waker>)>>;
/// Pemberi jawaban. Dialog yang hilang tanpa dijawab berarti tidak.
struct Reply(Slot);
impl Reply {
    fn give(&self, yes: bool) {
        let wake = {
            let mut s = self.0.borrow_mut();
            s.0.get_or_insert(yes);
            s.1.take()
        };
        if let Some(w) = wake {
            w.wake();
        }
    }
}
impl Drop for Reply {
    fn drop(&mut self) {
        self.give(false);
    }
}

impl Shell {
    /// Menu di bawah tombol selebar `w` dan setinggi `h`. end: rata dengan tepi kanan tombolnya.
    pub fn menu_under(&self, e: &PressEvent, w: f64, h: f64, end: bool, rows: Vec<Row>) {
        let (at, on) = (e.page_position, e.position);
        let (x, y) = ((at.x.0 - on.x.0) as f64, (at.y.0 - on.y.0) as f64);
        self.pop(if end { x + w } else { x }, y + h + 6.0, end, rows);
    }
    /// Menu tepat di bawah sebuah tombol, saat letak kliknya tidak diketahui.
    pub fn menu_by(&self, me: &ElementRef, rows: Vec<Row>) {
        let (sh, me) = (*self, me.clone());
        spawn(async move {
            if let Some(m) = me.measure().await {
                sh.pop(m.page.x.0 as f64, m.page.y.0 as f64 + m.frame.size.height.0 as f64 + 6.0, false, rows);
            }
        });
    }
    /// Buka kotak melayang tepat di bawah sebuah tombol.
    pub fn panel_by(&self, me: &ElementRef, w: f64, make: impl Fn() -> View + 'static) {
        let (sh, me, make) = (*self, me.clone(), Rc::new(make));
        sh.hint.set(None);
        spawn(async move {
            if let Some(m) = me.measure().await {
                let (x, y) = (m.page.x.0 as f64, m.page.y.0 as f64);
                sh.panel.set(Some(Panel { x, top: y - 6.0, low: y + m.frame.size.height.0 as f64 + 6.0, w, make }));
            }
        });
    }
    /// Buka kotak melayang di sebuah titik.
    pub fn panel_at(&self, x: f64, y: f64, w: f64, make: impl Fn() -> View + 'static) {
        self.hint.set(None);
        self.panel.set(Some(Panel { x, top: y - 2.0, low: y + 2.0, w, make: Rc::new(make) }));
    }
    /// Tutup menu dan kotak melayangnya.
    pub fn shut(&self) {
        self.over.set(None);
        self.panel.set(None);
    }
    pub fn dialog(&self, title: impl Into<String>, w: f64, make: impl Fn() -> (View, Vec<View>) + 'static) {
        self.hint.set(None);
        self.shut();
        self.dialog.set(Some(Dialog { title: title.into(), w, make: Rc::new(make) }));
    }
    /// Tanya dulu sebelum mengerjakan yang tidak bisa dibatalkan.
    pub fn confirm(&self, title: impl Into<String>, text: impl Into<String>, yes: &'static str, go: impl Fn() + 'static) {
        let (me, go, text) = (*self, Rc::new(go) as Go, text.into());
        self.dialog(title, 420.0, move || {
            let (go, enter) = (go.clone(), go.clone());
            let shut = move || me.dialog.set(None);
            on_key_with("enter", KeyOptions { when: When::Always, ..KeyOptions::default() }, move |_| {
                shut();
                away(&enter);
            });
            (view().child(say(text.clone(), 450, 14.0, 21.0)), vec![button(Kind::Bare, "", "Cancel").on_press(shut), button(Kind::Danger, "", yes).on_press(move || {
                shut();
                away(&go);
            })])
        });
    }
    /// Tanya, lalu tunggu jawabannya. Pertanyaan yang datang belakangan menunggu dialog yang sedang terbuka ditutup dulu.
    pub async fn sure(self, title: impl Into<String>, (yes, no): (&'static str, &'static str), kind: Kind, body: impl Fn() -> View + 'static) -> bool {
        while self.dialog.with_untracked(|d| d.is_some()) {
            timer(Duration::from_millis(300)).await;
        }
        let slot = Slot::default();
        let reply = Rc::new(Reply(slot.clone()));
        self.dialog(title, 460.0, move || {
            let give = {
                let reply = reply.clone();
                move |yes| {
                    reply.give(yes);
                    self.dialog.set(None);
                }
            };
            let (enter, a, b, end) = (give.clone(), give.clone(), give, reply.clone());
            on_key_with("enter", KeyOptions { when: When::Always, ..KeyOptions::default() }, move |_| enter(true));
            cleanup(move || end.give(false));
            (body(), vec![button(Kind::Bare, "", no).on_press(move || a(false)), button(kind, "", yes).on_press(move || b(true))])
        });
        std::future::poll_fn(move |cx| {
            let mut s = slot.borrow_mut();
            match s.0 {
                Some(yes) => Poll::Ready(yes),
                None => {
                    s.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        }).await
    }
    pub fn sql(&self, title: &'static str, text: String) {
        self.sql_with(title, text, None);
    }
    /// more: tombol tambahan di sebelah kanan.
    pub fn sql_with(&self, title: &'static str, text: String, more: Option<(&'static str, Go)>) {
        let me = *self;
        self.dialog(title, 720.0, move || {
            let (copy, more) = (text.clone(), more.clone());
            let body = view().bg(WASH).rounded(p(8.0)).px(p(16.0)).py(p(14.0)).child(say(text.clone(), 500, 12.8, 21.12).font_family(MONO).selectable(true));
            let first = button(Kind::Soft, "copy", "Copy").on_press(move || {
                drop(set_clipboard_text(copy.clone()));
                me.toast("SQL copied.", false, None);
            });
            (body, std::iter::once(first).chain(more.map(|(name, go)| button(Kind::Main, "sql", name).on_press(move || away(&go)))).collect())
        });
    }
    pub fn pop(&self, x: f64, y: f64, end: bool, rows: Vec<Row>) {
        self.hint.set(None);
        self.over.set(Some(Menu { x, y, end, least: 190.0, find: None, rows: Rc::new(rows) }));
    }
    pub fn toast(&self, text: impl Into<String>, bad: bool, act: Option<(&'static str, Go)>) {
        let (toast, n) = (self.toast, untracked(|| self.toast.with(|t| t.as_ref().map_or(0, |t| t.n))) + 1);
        toast.set(Some(Toast { text: text.into(), bad, act, n }));
        Owner::detached().run(|| set_timeout(Duration::from_millis(if bad { 9000 } else { 4500 }), move || {
            if untracked(|| toast.with(|t| t.as_ref().is_some_and(|t| t.n == n))) {
                toast.set(None);
            }
        }));
    }
    pub fn failed(&self, e: &crate::data::Fail) {
        self.toast(e.whole(), true, None);
    }
}

/// Yang dikerjakan setelah menunya ditutup tidak boleh ikut berhenti bersama menunya.
pub fn away(go: &Go) {
    Owner::detached().run(|| go());
}

const LINE_H: f64 = 11.0;
const TITLE_H: f64 = 31.0;
const HEAD_H: f64 = 52.0;
const ITEM_H: f64 = 33.0;

pub fn overlay(sh: Shell) -> AnyElement {
    fade_when_shut(move || sh.dialog.with(Option::is_some));
    fade_when_shut(move || sh.panel.with(Option::is_some));
    fade_when_shut(move || sh.over.with(Option::is_some));
    view().absolute().left(p(0.0)).top(p(0.0)).size_full().pointer_events(PointerEvents::BoxNone)
        .child(dynamic(move || Some(frame(sh, sh.dialog.get()?))))
        .child(dynamic(move || Some(sheet(sh, sh.panel.get()?))))
        .child(dynamic(move || Some(menu(sh, sh.over.get()?))))
        .into_element()
}

/// Tombol yang membuka daftar tepat di bawahnya, selebar tombolnya. find: tulisan di kotak carinya.
pub fn dropdown(sh: Shell, name: &'static str, shown: impl Fn() -> String + 'static, find: Option<&'static str>, rows: impl Fn() -> Vec<Row> + 'static) -> View {
    let me = element_ref();
    let rows = Rc::new(rows);
    row().element_ref(&me).h(p(36.0)).pl(p(11.0)).pr(p(10.0)).gap(p(8.0)).rounded(p(8.0)).border(p(1.0)).border_color(EDGE).bg(CARD).soft().hover(|s| s.border_color(INK3)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Combobox).label(name)
        .child(say(move || SharedString::from(shown()), 550, 14.0, 21.0).text_color(INK).truncate().flex_1()).child(icon("chevDown", 14.0).text_color(INK3))
        .on_press(move || {
            let (me, rows) = (me.clone(), rows.clone());
            sh.hint.set(None);
            spawn(async move {
                if let Some(m) = me.measure().await {
                    let (w, h) = (m.frame.size.width.0 as f64, m.frame.size.height.0 as f64);
                    sh.over.set(Some(Menu { x: m.page.x.0 as f64, y: m.page.y.0 as f64 + h + 6.0, end: false, least: w, find, rows: Rc::new(untracked(|| rows())) }));
                }
            });
        })
}
/// Satu dari beberapa pilihan. Daftar yang panjang bisa dicari.
pub fn select<T: Clone + PartialEq + 'static>(sh: Shell, name: &'static str, now: impl Fn() -> T + Clone + 'static, all: Vec<(T, String)>, on: impl Fn(T) + Clone + 'static) -> View {
    let (all, see) = (Rc::new(all), now.clone());
    let (mine, find) = (all.clone(), (all.len() > 14).then_some("Search"));
    let shown = move || {
        let v = see();
        mine.iter().find(|(x, _)| *x == v).map_or(String::new(), |(_, t)| t.trim_start().to_string())
    };
    dropdown(sh, name, shown, find, move || {
        let v = now();
        all.iter().map(|(x, t)| {
            let (x, on) = (x.clone(), on.clone());
            choice(t.clone(), x == v, move || on(x.clone()))
        }).collect()
    })
}

impl Row {
    pub fn note(self, note: &str) -> Row {
        match self {
            Row::Item(i) => Row::Item(Item { note: note.into(), ..i }),
            r => r,
        }
    }
    /// Daftar yang dibukanya.
    fn inner(&self) -> Option<&Rc<Vec<Row>>> {
        match self {
            Row::Item(Item { act: Act::Open(rows), .. }) => Some(rows),
            _ => None,
        }
    }
    fn wide(&self) -> f64 {
        match self {
            Row::Line => 0.0,
            Row::Title(t) => wide(t, 650, 12.0) + 20.0,
            Row::Head(a, b) => wide(a, 650, 13.5).max(wide(b, 450, 12.5)) + 20.0,
            Row::Item(i) => {
                let note = if i.note.is_empty() { 0.0 } else { wide(&i.note, 450, 13.0) + 24.0 };
                wide(&i.name, i.weight(), 13.5) + 20.0 + if i.icon.is_empty() { 0.0 } else { 26.0 } + note + if i.tick.is_some() || self.inner().is_some() { 26.0 } else { 0.0 }
            }
        }
    }
    fn tall(&self) -> f64 {
        match self {
            Row::Line => LINE_H,
            Row::Title(_) => TITLE_H,
            Row::Head(..) => HEAD_H,
            Row::Item(_) => ITEM_H,
        }
    }
}
impl Item {
    fn weight(&self) -> u16 {
        if matches!(self.act, Act::Back) { 650 } else { 550 }
    }
}
/// Yang cocok dengan semua kata yang diketik, beserta judul kelompoknya. Paling banyak 200, supaya tetap ringan.
fn sift(rows: &[Row], q: &str) -> Vec<Row> {
    let words: Vec<String> = q.to_lowercase().split_whitespace().map(str::to_string).collect();
    let mut out: Vec<Row> = Vec::new();
    let mut group: Option<&Row> = None;
    for r in rows {
        match r {
            Row::Title(_) => group = Some(r),
            Row::Item(i) => {
                let t = format!("{} {}", i.name, match group {
                    Some(Row::Title(g)) => g.as_str(),
                    _ => "",
                }).to_lowercase();
                if words.iter().all(|w| t.contains(w)) {
                    out.extend(group.take().cloned());
                    out.push(r.clone());
                }
            }
            _ if words.is_empty() => out.push(r.clone()),
            _ => {}
        }
        if out.len() >= 200 {
            break;
        }
    }
    out
}

const FIND_H: f64 = 43.0;
fn menu(sh: Shell, m: Menu) -> View {
    let Menu { x, y, end, least, find, rows } = m;
    // Lebarnya dihitung dari semua daftar di dalamnya, supaya tidak berubah saat salah satunya dibuka.
    let w = (rows.iter().chain(rows.iter().filter_map(Row::inner).flat_map(|l| l.iter())).map(Row::wide).fold(0.0, f64::max) + 13.0).ceil().clamp(least, least.max(360.0));
    let (extra, low) = if find.is_some() { (FIND_H, 43.0) } else { (0.0, 0.0) };
    let (ww, wh) = untracked(|| (window().width.0 as f64, window().height.0 as f64));
    let most = (wh - 16.0).min(if find.is_some() { 380.0 } else { f64::MAX });
    let high = move |rows: &[Row]| (rows.iter().map(Row::tall).sum::<f64>().max(low) + 12.0 + extra).min(most);
    let h = high(&rows);
    let left = if end { x - w } else { x }.min(ww - w - 8.0).max(8.0);
    let top = move |h: f64| y.min(wh - h - 8.0).max(8.0);

    let shut = move || sh.over.set(None);
    let q = signal(String::new());
    let all = rows.clone();
    let shown: Signal<Rc<Vec<Row>>> = signal_with(Rc::new(if find.is_some() { sift(&all, "") } else { all.to_vec() }), SignalEquals::Never);
    // Yang sedang dipilih, dihitung dari baris yang tampil. Daftar yang bisa dicari mulai dari pilihan yang sekarang dipakai.
    let ticked = |rows: &[Row]| rows.iter().position(|r| matches!(r, Row::Item(i) if i.tick == Some(true)));
    let at: Signal<Option<usize>> = signal(if find.is_some() { untracked(|| shown.with(|r| ticked(r))) } else { None });
    let list = element_ref();
    let bring = {
        let list = list.clone();
        move |i: usize| {
            let y: f64 = untracked(|| shown.with(|r| r[..i].iter().map(Row::tall).sum()));
            list.scroll_to(point(px(0.0), p((y - h / 2.0 + extra).max(0.0))), false);
        }
    };
    let always = || KeyOptions { when: When::Always, ..KeyOptions::default() };
    let step = {
        let bring = bring.clone();
        move |by: isize| {
            let rows = untracked(|| shown.get());
            let items: Vec<usize> = rows.iter().enumerate().filter(|(_, r)| matches!(r, Row::Item(_))).map(|(i, _)| i).collect();
            if items.is_empty() {
                return;
            }
            let n = items.len() as isize;
            let here = untracked(|| at.get()).and_then(|a| items.iter().position(|i| *i == a));
            let to = match here {
                Some(i) => (i as isize + by).rem_euclid(n),
                None if by > 0 => 0,
                None => n - 1,
            };
            at.set(Some(items[to as usize]));
            bring(items[to as usize]);
        }
    };
    // keys: dipilih dengan tombol, jadi harus ada yang terpilih juga di daftar berikutnya.
    let run: Rc<dyn Fn(&Act, bool)> = {
        let (main, list) = (rows.clone(), list.clone());
        Rc::new(move |act, keys| {
            let next = match act {
                Act::Go(go) => {
                    shut();
                    return away(go);
                }
                Act::Open(rows) => rows.clone(),
                Act::Back => main.clone(),
            };
            let was = shown.get_untracked();
            let from = next.iter().position(|r| r.inner().is_some_and(|l| Rc::ptr_eq(l, &was)));
            at.set(from.or_else(|| ticked(&next)).or(Some(0)).filter(|_| keys));
            shown.set(next);
            list.scroll_to(point(px(0.0), px(0.0)), false);
        })
    };
    let picked = move |want: fn(&Act) -> bool| shown.with_untracked(|r| match r.get(at.get_untracked()?) {
        Some(Row::Item(i)) if want(&i.act) => Some(i.act.clone()),
        _ => None,
    });
    let inside = move || shown.with_untracked(|r| matches!(r.first(), Some(Row::Item(Item { act: Act::Back, .. }))));
    let down = step.clone();
    on_key_with("up", always(), move |_| step(-1));
    on_key_with("down", always(), move |_| down(1));
    {
        let go = run.clone();
        on_key_with("escape", always(), move |_| if inside() { go(&Act::Back, true) } else { shut() });
        let go = run.clone();
        on_key_with("enter", always(), move |_| if let Some(a) = picked(|_| true) {
            go(&a, true);
        });
    }
    // Di kotak cari, panah kiri dan kanan memindahkan kursornya.
    if find.is_none() {
        let go = run.clone();
        on_key_with("right", always(), move |_| if let Some(a) = picked(|a| matches!(a, Act::Open(_))) {
            go(&a, true);
        });
        let go = run.clone();
        on_key_with("left", always(), move |_| if inside() {
            go(&Act::Back, true);
        });
    }
    if let Some(i) = untracked(|| at.get()) {
        set_timeout(Duration::from_millis(30), move || bring(i));
    }
    let mouse = Rc::new(std::cell::Cell::new(None::<(f32, f32)>));
    let draw = move |k: usize, r: &Row| match r {
        Row::Line => view().h(p(1.0)).mx(p(4.0)).my(p(5.0)).flex_none().bg(LINE2),
        Row::Title(t) => view().h(p(TITLE_H)).px(p(10.0)).pt(p(9.0)).flex_none().child(say(t.clone(), 650, 12.0, 18.0).text_color(INK2).truncate()),
        Row::Head(a, b) => view().h(p(HEAD_H)).px(p(9.0)).pt(p(6.0)).flex_none().child(say(a.clone(), 650, 13.5, 20.0).truncate()).child(say(b.clone(), 450, 12.5, 18.75).text_color(INK2).truncate()),
        Row::Item(i) => {
            let (go, act, ink, mouse) = (run.clone(), i.act.clone(), if i.danger { DANGER } else { INK }, mouse.clone());
            row().h(p(ITEM_H)).px(p(10.0)).gap(p(10.0)).rounded(p(8.0)).flex_none().cursor_pointer().accessible(true).role(AccessibilityRole::Menuitem).label(if i.note.is_empty() { i.name.clone() } else { format!("{}, {}", i.name, i.note) })
                .bg(move || if at.get() == Some(k) { WASH } else { fade(RAISE, 0.0, 0.0) })
                .on_mouse_move(move |e: &MouseEvent| {
                    // Daftar yang bergeser di bawah tetikus yang diam tidak mengubah pilihan.
                    let now = (e.page_position.x.0, e.page_position.y.0);
                    if mouse.replace(Some(now)) != Some(now) && untracked(|| at.get()) != Some(k) {
                        at.set(Some(k));
                    }
                })
                .on_press(move || go(&act, false))
                .when(!i.icon.is_empty(), |v| v.child(icon(&i.icon, 16.0).text_color(if i.danger { DANGER } else { INK3 })))
                .child(say(i.name.clone(), i.weight(), 13.5, 20.0).text_color(ink).truncate().flex_1())
                .when(!i.note.is_empty(), |v| v.child(say(i.note.clone(), 450, 13.0, 19.5).text_color(INK2).flex_none()))
                .when(r.inner().is_some(), |v| v.child(icon("chevRight", 14.0).text_color(INK3).mx(p(1.0))))
                .when_some(i.tick, |v, on| v.child(view().w(p(16.0)).flex_none().when(on, |v| v.child(icon("check", 16.0)))))
        }
    };
    let body = dynamic(move || {
        let rows = shown.get();
        if rows.is_empty() {
            return vec![say("No matches.", 450, 13.0, 19.5).text_color(INK2).p(p(12.0)).into_element()];
        }
        rows.iter().enumerate().map(|(k, r)| draw(k, r).into_element()).collect()
    });
    view().absolute().left(p(0.0)).top(p(0.0)).size_full()
        .child(view().absolute().left(p(0.0)).top(p(0.0)).size_full().on_press(shut).on_wheel(move |_: &WheelEvent| shut()))
        .child(view().enter(DROP).absolute().left(p(left)).top(move || p(top(if find.is_some() { h } else { shown.with(|r| high(r)) }))).w(p(w)).h(move || p(shown.with(|r| high(r)))).bg(RAISE).border(p(1.0)).border_color(LINE).rounded(p(12.0)).shadow(float()).overflow_hidden().accessible(true).role(AccessibilityRole::Menu)
            .when_some(find, |v, hold| v.child(row().h(p(FIND_H - 1.0)).flex_none().px(p(13.0)).gap(p(9.0)).border_b(p(1.0)).border_b_color(LINE2).text_color(INK3).child(icon("search", 15.0))
                .child(line(q, hold, true).on_change(move |t: &str| {
                    let rows = sift(&all, t);
                    at.set(rows.iter().position(|r| matches!(r, Row::Item(_))));
                    shown.set(Rc::new(rows));
                }))))
            .child(vertical_scroll().element_ref(&list).flex_1().child(view().p(p(5.0)).child(body))))
}

fn sheet(sh: Shell, m: Panel) -> View {
    on_key_with("escape", KeyOptions { when: When::Always, ..KeyOptions::default() }, move |_| {
        if untracked(|| sh.over.with(|o| o.is_none())) {
            sh.shut();
        }
    });
    // Tingginya baru diketahui setelah dipasang, jadi baru muncul setelah letaknya benar.
    let (tall, show) = (signal(0.0f64), motion());
    show.value(MotionChannel::Opacity).set(0.0);
    let Panel { x, top, low, w, make } = m;
    let size = move || (window().width.0 as f64, window().height.0 as f64);
    // Di bawah tombolnya. Kalau tidak muat, di atasnya. Kalau tidak muat juga, digeser sampai muat.
    let y = move || {
        let (h, wh) = (tall.get(), size().1);
        if low + h > wh - 8.0 && top - h > 8.0 { top - h } else { low.min(wh - h - 8.0).max(8.0) }
    };
    view().absolute().left(p(0.0)).top(p(0.0)).size_full()
        .child(view().absolute().left(p(0.0)).top(p(0.0)).size_full().on_press(move || sh.shut()))
        .child(view().absolute().left(move || p(x.min(size().0 - w - 8.0).max(8.0))).top(move || p(y())).w(p(w)).max_h(move || p(size().1 - 16.0)).bind_motion(&show)
            .bg(RAISE).border(p(1.0)).border_color(LINE).rounded(p(12.0)).shadow(float()).overflow_hidden().accessible(true).role(AccessibilityRole::Dialog).label("Options")
            .on_layout(move |b: &Bounds<Points>| {
                if tall.get_untracked() == 0.0 {
                    drop(show.play(DROP.spec()));
                }
                tall.set(b.size.height.0 as f64);
            })
            .child(vertical_scroll().max_h(move || p(size().1 - 18.0)).child(make())))
}

fn frame(sh: Shell, d: Dialog) -> View {
    let shut = move || sh.dialog.set(None);
    on_key_with("escape", KeyOptions { when: When::Always, ..KeyOptions::default() }, move |_| {
        // Menu yang terbuka di atas dialog ditutup lebih dulu.
        if untracked(|| sh.over.with(|o| o.is_none()) && sh.panel.with(|o| o.is_none())) {
            shut();
        }
    });
    let (body, foot) = (d.make)();
    let w = d.w;
    view().absolute().left(p(0.0)).top(p(0.0)).size_full().items_center().justify_center()
        .child(view().absolute().left(p(0.0)).top(p(0.0)).size_full().bg(rgba(0x09141275)).fade(140.0).on_press(shut))
        .child(view().enter(GROW).w(move || p((window().width.0 as f64 - 24.0).min(w))).max_h(move || p(window().height.0 as f64 - 40.0)).bg(RAISE).border(p(1.0)).border_color(LINE).rounded(p(16.0)).shadow(float()).overflow_hidden().accessible(true).role(AccessibilityRole::Dialog).label(d.title.clone())
            .child(view().flex_row().items_start().gap(p(12.0)).flex_none().pl(p(22.0)).pr(p(14.0)).pt(p(17.0)).pb(p(10.0)).child(say(d.title, 700, 18.0, 27.0).pt(p(3.0)).flex_1()).child(tool("Close", 34.0, icon("x", 16.0)).on_press(shut)))
            .child(vertical_scroll().max_h(move || p(window().height.0 as f64 - 170.0)).child(view().px(p(22.0)).pt(p(4.0)).pb(p(20.0)).child(body)))
            .when(!foot.is_empty(), |v| v.child(row().h(p(61.0)).flex_none().px(p(22.0)).gap(p(8.0)).justify_end().border_t(p(1.0)).border_t_color(LINE2).children(foot))))
}

/// Pemberitahuan singkat di bawah tengah jendela.
pub fn toasts(sh: Shell) -> AnyElement {
    fade_when_shut(move || sh.toast.with(Option::is_some));
    dynamic(move || {
        let t = sh.toast.get()?;
        let shut = move || sh.toast.set(None);
        let (back, ink, mark, link) = if t.bad { (0x4a1715, 0xeef6f4, 0xffaaa5, 0xffc9c5) } else { (0x14312c, 0xeef6f4, 0x6fd3c3, 0x8fe3d5) };
        let small = || row().rounded(p(6.0)).px(p(8.0)).py(p(3.0)).flex_none().cursor_pointer().soft().hover(|s| s.bg(rgba(0xffffff1f)));
        Some(row().absolute().left(p(0.0)).bottom(p(22.0)).w_full().justify_center().pointer_events(PointerEvents::BoxNone)
            .child(row().enter(RISE).gap(p(10.0)).pl(p(14.0)).pr(p(10.0)).py(p(10.0)).max_w(move || p((window().width.0 as f64 - 24.0).min(620.0))).rounded(p(12.0)).bg(rgb(back)).shadow(float()).accessible(true).role(AccessibilityRole::Alert)
                .child(icon(if t.bad { "alert" } else { "ok" }, 16.0).text_color(rgb(mark)))
                .child(say(t.text.clone(), 550, 14.0, 21.0).text_color(rgb(ink)).flex_shrink(1.0))
                .when_some(t.act.clone(), |v, (name, go)| v.child(small().child(say(name, 700, 14.0, 21.0).text_color(rgb(link))).on_press(move || {
                    shut();
                    away(&go);
                })))
                .child(small().px(p(5.0)).py(p(5.0)).child(icon("x", 14.0).text_color(rgb(link))).on_press(shut))))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_without_rows_leave_no_line() {
        let rows = groups([vec![], vec![item("", "A", || ())], vec![], vec![item("", "B", || ()), item("", "C", || ())], vec![]]);
        assert_eq!(rows.iter().map(|r| matches!(r, Row::Line)).collect::<Vec<_>>(), [false, true, false, false]);
    }
    #[test]
    fn a_list_inside_a_menu_starts_with_the_way_back() {
        let r = nest("clock", "Auto-refresh", "Off", vec![choice("Off", true, || ())]);
        let inner = r.inner().unwrap();
        assert!(matches!(&inner[0], Row::Item(Item { act: Act::Back, name, .. }) if name == "Auto-refresh"));
        assert!(inner[2].inner().is_none() && item("", "A", || ()).inner().is_none());
    }
    #[test]
    fn searching_a_menu_keeps_only_groups_with_a_match() {
        let rows = [Row::Title("Orders".into()), item("", "ID", || ()), item("", "City", || ()), Row::Title("Members".into()), item("", "ID", || ())];
        let names = |q: &str| sift(&rows, q).iter().map(|r| match r {
            Row::Title(t) => format!("# {t}"),
            Row::Item(i) => i.name.clone(),
            _ => String::new(),
        }).collect::<Vec<_>>();
        assert_eq!(names("id"), ["# Orders", "ID", "# Members", "ID"]);
        assert_eq!(names("members id"), ["# Members", "ID"]);
        assert_eq!(names("").len(), 5);
        assert!(names("zzz").is_empty());
    }
}
