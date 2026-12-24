//! Yang melayang di atas halaman: menu, dialog, dan pemberitahuan singkat.
use crate::app::Shell;
use crate::look::*;
use crate::ui::*;
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use std::rc::Rc;
use std::time::Duration;

pub type Go = Rc<dyn Fn()>;
#[derive(Clone)]
pub struct Item {
    icon: String,
    name: String,
    /// Some: item yang bisa dicentang.
    tick: Option<bool>,
    danger: bool,
    go: Go,
}
#[derive(Clone)]
pub enum Row {
    Line,
    Title(String),
    /// Nama yang diklik, dan nilainya.
    Head(String, String),
    Item(Item),
}
pub fn item(icon: &str, name: impl Into<String>, go: impl Fn() + 'static) -> Row {
    Row::Item(Item { icon: icon.into(), name: name.into(), tick: None, danger: false, go: Rc::new(go) })
}
/// Pilihan yang sedang dipakai diberi centang.
pub fn choice(name: impl Into<String>, on: bool, go: impl Fn() + 'static) -> Row {
    Row::Item(Item { icon: String::new(), name: name.into(), tick: Some(on), danger: false, go: Rc::new(go) })
}

#[derive(Clone)]
pub enum Over {
    /// Titik sudut atas, dan apakah titik itu tepi kanan menunya.
    Menu { x: f64, y: f64, end: bool, rows: Rc<Vec<Row>> },
    Code { title: String, text: String },
}
#[derive(Clone)]
pub struct Toast {
    text: String,
    bad: bool,
    act: Option<(&'static str, Go)>,
    n: u64,
}

impl Shell {
    /// Menu di bawah tombol selebar `w` dan setinggi `h`. end: rata dengan tepi kanan tombolnya.
    pub fn menu_under(&self, e: &PressEvent, w: f64, h: f64, end: bool, rows: Vec<Row>) {
        let (at, on) = (e.page_position, e.position);
        let (x, y) = ((at.x.0 - on.x.0) as f64, (at.y.0 - on.y.0) as f64);
        self.pop(if end { x + w } else { x }, y + h + 6.0, end, rows);
    }
    pub fn pop(&self, x: f64, y: f64, end: bool, rows: Vec<Row>) {
        self.hint.set(None);
        self.over.set(Some(Over::Menu { x, y, end, rows: Rc::new(rows) }));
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
        self.toast(e.detail.as_ref().map_or(e.message.clone(), |d| format!("{} {d}", e.message)), true, None);
    }
}

/// Yang dikerjakan setelah menunya ditutup tidak boleh ikut berhenti bersama menunya.
fn away(go: &Go) {
    Owner::detached().run(|| go());
}

const LINE_H: f64 = 11.0;
const TITLE_H: f64 = 31.0;
const HEAD_H: f64 = 52.0;
const ITEM_H: f64 = 33.0;

pub fn overlay(sh: Shell) -> AnyElement {
    dynamic(move || Some(match sh.over.get()? {
        Over::Menu { x, y, end, rows } => menu(sh, x, y, end, rows),
        Over::Code { title, text } => code(sh, title, text),
    }))
}

fn menu(sh: Shell, x: f64, y: f64, end: bool, rows: Rc<Vec<Row>>) -> View {
    let wide_of = |r: &Row| match r {
        Row::Line => 0.0,
        Row::Title(t) => wide(t, 650, 12.0) + 20.0,
        Row::Head(a, b) => wide(a, 650, 13.5).max(wide(b, 450, 12.5)) + 20.0,
        Row::Item(i) => wide(&i.name, 550, 13.5) + 20.0 + if i.icon.is_empty() { 0.0 } else { 26.0 } + if i.tick.is_some() { 26.0 } else { 0.0 },
    };
    let w = (rows.iter().map(wide_of).fold(0.0, f64::max) + 13.0).ceil().clamp(190.0, 360.0);
    let tall: f64 = rows.iter().map(|r| match r {
        Row::Line => LINE_H,
        Row::Title(_) => TITLE_H,
        Row::Head(..) => HEAD_H,
        Row::Item(_) => ITEM_H,
    }).sum::<f64>() + 12.0;
    let (ww, wh) = untracked(|| (window().width.0 as f64, window().height.0 as f64));
    let h = tall.min(wh - 16.0);
    let left = if end { x - w } else { x }.min(ww - w - 8.0).max(8.0);
    let top = y.min(wh - h - 8.0).max(8.0);

    let shut = move || sh.over.set(None);
    let items: Rc<Vec<usize>> = Rc::new(rows.iter().enumerate().filter(|(_, r)| matches!(r, Row::Item(_))).map(|(i, _)| i).collect());
    let at: Signal<Option<usize>> = signal(None);
    let always = || KeyOptions { when: When::Always, ..KeyOptions::default() };
    let step = move |items: Rc<Vec<usize>>, by: isize| {
        let n = items.len().max(1) as isize;
        at.update(|a| *a = Some(match a {
            Some(i) => (*i as isize + by).rem_euclid(n) as usize,
            None if by > 0 => 0,
            None => n as usize - 1,
        }));
    };
    let (up, down, rows2, items2) = (items.clone(), items.clone(), rows.clone(), items.clone());
    on_key_with("escape", always(), move |_| shut());
    on_key_with("up", always(), move |_| step(up.clone(), -1));
    on_key_with("down", always(), move |_| step(down.clone(), 1));
    on_key_with("enter", always(), move |_| {
        if let Some(Row::Item(i)) = at.get_untracked().and_then(|a| rows2.get(items2[a])) {
            shut();
            away(&i.go);
        }
    });
    let draw = |(k, r): (usize, &Row)| match r {
        Row::Line => view().h(p(1.0)).mx(p(4.0)).my(p(5.0)).flex_none().bg(LINE2),
        Row::Title(t) => view().h(p(TITLE_H)).px(p(10.0)).pt(p(9.0)).flex_none().child(say(t.clone(), 650, 12.0, 18.0).text_color(INK2).truncate()),
        Row::Head(a, b) => view().h(p(HEAD_H)).px(p(9.0)).pt(p(6.0)).flex_none().child(say(a.clone(), 650, 13.5, 20.0).truncate()).child(say(b.clone(), 450, 12.5, 18.75).text_color(INK2).truncate()),
        Row::Item(i) => {
            let me = items.iter().position(|n| *n == k);
            let (go, ink) = (i.go.clone(), if i.danger { DANGER } else { INK });
            row().h(p(ITEM_H)).px(p(10.0)).gap(p(10.0)).rounded(p(8.0)).flex_none().cursor_pointer().accessible(true).role(AccessibilityRole::Menuitem).label(i.name.clone())
                .bg(move || if at.get() == me { WASH } else { fade(RAISE, 0.0, 0.0) }).on_mouse_enter(move |_: &MouseEvent| at.set(me))
                .on_press(move || {
                    shut();
                    away(&go);
                })
                .when(!i.icon.is_empty(), |v| v.child(icon(&i.icon, 16.0).text_color(if i.danger { DANGER } else { INK3 })))
                .child(say(i.name.clone(), 550, 13.5, 20.0).text_color(ink).truncate().flex_1())
                .when_some(i.tick, |v, on| v.child(view().w(p(16.0)).flex_none().when(on, |v| v.child(icon("check", 16.0)))))
        }
    };
    view().absolute().left(p(0.0)).top(p(0.0)).size_full()
        .child(view().absolute().left(p(0.0)).top(p(0.0)).size_full().on_press(shut).on_wheel(move |_: &WheelEvent| shut()))
        .child(view().absolute().left(p(left)).top(p(top)).w(p(w)).h(p(h)).bg(RAISE).border(p(1.0)).border_color(LINE).rounded(p(12.0)).shadow(float()).overflow_hidden().accessible(true).role(AccessibilityRole::Menu)
            .child(scroll().flex_1().child(view().p(p(5.0)).children(rows.iter().enumerate().map(draw)))))
}

fn code(sh: Shell, title: String, words: String) -> View {
    let shut = move || sh.over.set(None);
    on_key_with("escape", KeyOptions { when: When::Always, ..KeyOptions::default() }, move |_| shut());
    let copy = words.clone();
    let foot = row().h(p(61.0)).flex_none().px(p(22.0)).justify_end().border_t(p(1.0)).border_t_color(LINE2).child(button(Kind::Soft, "copy", "Copy").on_press(move || {
        drop(set_clipboard_text(copy.clone()));
        sh.toast("SQL copied.", false, None);
    }));
    view().absolute().left(p(0.0)).top(p(0.0)).size_full().items_center().justify_center()
        .child(view().absolute().left(p(0.0)).top(p(0.0)).size_full().bg(rgba(0x09141275)).on_press(shut))
        .child(view().w(move || p((window().width.0 as f64 - 24.0).min(720.0))).max_h(move || p(window().height.0 as f64 - 40.0)).bg(RAISE).border(p(1.0)).border_color(LINE).rounded(p(16.0)).shadow(float()).overflow_hidden()
            .child(row().flex_none().pl(p(22.0)).pr(p(14.0)).pt(p(17.0)).pb(p(10.0)).child(say(title, 700, 18.0, 27.0).flex_1()).child(tool("Close", 34.0, icon("x", 16.0)).on_press(shut)))
            .child(scroll().max_h(move || p(window().height.0 as f64 - 170.0)).child(view().px(p(22.0)).pt(p(4.0)).pb(p(20.0)).child(view().bg(WASH).rounded(p(8.0)).px(p(16.0)).py(p(14.0)).child(say(words, 500, 12.8, 21.12).font_family(MONO).selectable(true)))))
            .child(foot))
}

/// Pemberitahuan singkat di bawah tengah jendela.
pub fn toasts(sh: Shell) -> AnyElement {
    dynamic(move || {
        let t = sh.toast.get()?;
        let shut = move || sh.toast.set(None);
        let (back, ink, mark, link) = if t.bad { (0x4a1715, 0xeef6f4, 0xffaaa5, 0xffc9c5) } else { (0x14312c, 0xeef6f4, 0x6fd3c3, 0x8fe3d5) };
        let small = || row().rounded(p(6.0)).px(p(8.0)).py(p(3.0)).flex_none().cursor_pointer().hover(|s| s.bg(rgba(0xffffff1f)));
        Some(row().absolute().left(p(0.0)).bottom(p(22.0)).w_full().justify_center().pointer_events(PointerEvents::BoxNone)
            .child(row().gap(p(10.0)).pl(p(14.0)).pr(p(10.0)).py(p(10.0)).max_w(move || p((window().width.0 as f64 - 24.0).min(620.0))).rounded(p(12.0)).bg(rgb(back)).shadow(float()).accessible(true).role(AccessibilityRole::Alert)
                .child(icon(if t.bad { "alert" } else { "ok" }, 16.0).text_color(rgb(mark)))
                .child(say(t.text.clone(), 550, 14.0, 21.0).text_color(rgb(ink)).flex_shrink(1.0))
                .when_some(t.act.clone(), |v, (name, go)| v.child(small().child(say(name, 700, 14.0, 21.0).text_color(rgb(link))).on_press(move || {
                    shut();
                    away(&go);
                })))
                .child(small().px(p(5.0)).py(p(5.0)).child(icon("x", 14.0).text_color(rgb(link))).on_press(shut))))
    })
}
