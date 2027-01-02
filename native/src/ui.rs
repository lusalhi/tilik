//! Bagian tampilan yang dipakai bersama: ikon, tulisan, tombol, dan keterangan yang mengikuti tetikus.
use crate::format::grew_mark;
use crate::look::*;
use crate::model::Mood;
use crate::plot::Tip;
use crate::soft::*;
use nsh_core::element::{ImageSrc, Input, input};
use nsh_core::keymap::OverFocused;
use nsh_core::prelude::*;
use std::collections::HashMap;
use std::rc::Rc;

/// Tiga baris per takik (bawaan Windows) menggeser sekitar 100 piksel.
pub fn vertical_scroll() -> Scroll {
    let area = scroll();
    if cfg!(windows) { area.wheel_line_height(p(100.0 / 3.0)) } else { area }
}

/// Papan ketik Apple memakai tombol Command.
pub fn apple() -> bool {
    #[cfg(target_arch = "wasm32")]
    return crate::frame::apple();
    #[cfg(not(target_arch = "wasm32"))]
    return cfg!(target_os = "macos");
}
pub fn p(v: f64) -> Points {
    px(v as f32)
}

thread_local! { static ICONS: HashMap<&'static str, &'static str> = include_str!("../assets/icons.txt").lines().filter_map(|l| l.split_once(' ')).collect(); }
fn drawn(name: &str, size: f64, fill: bool, thick: f64) -> Svg {
    let shapes = ICONS.with(|m| m.get(name).copied().unwrap_or_default());
    let fill = if fill { "currentColor" } else { "none" };
    svg(ImageSrc::svg_markup(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="{fill}" stroke="currentColor" stroke-width="{thick}" stroke-linecap="round" stroke-linejoin="round">{shapes}</svg>"#)))
        .w(p(size)).h(p(size)).flex_none()
}
/// Garis sebuah ikon di kotak 24 x 24, untuk digambar di dalam gambar lain.
pub fn outline(name: &str) -> Vec<String> {
    let shapes = ICONS.with(|m| m.get(name).copied().unwrap_or_default());
    shapes.split('<').filter_map(|t| {
        let (kind, rest) = t.split_once(' ')?;
        let text = |k: &str| rest.split_once(&format!("{k}=\"")).filter(|(before, _)| before.is_empty() || before.ends_with(' ')).and_then(|(_, r)| r.split_once('"')).map(|(v, _)| v);
        let n = |k: &str| text(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        Some(match kind {
            "path" => text("d")?.to_string(),
            "line" => format!("M{} {}L{} {}", n("x1"), n("y1"), n("x2"), n("y2")),
            "polyline" => format!("M{}", text("points")?),
            "rect" => crate::sketch::round(n("x"), n("y"), n("width"), n("height"), [n("rx"); 4]),
            "circle" => crate::sketch::circle(n("cx"), n("cy"), n("r")),
            "ellipse" => {
                let (x, y, a, b) = (n("cx"), n("cy"), n("rx"), n("ry"));
                format!("M{} {y}A{a} {b} 0 1 1 {} {y}A{a} {b} 0 1 1 {} {y}Z", x - a, x + a, x - a)
            }
            _ => return None,
        })
    }).collect()
}
pub fn icon(name: &str, size: f64) -> Svg {
    drawn(name, size, false, 2.0)
}
pub fn icon_full(name: &str, size: f64) -> Svg {
    drawn(name, size, true, 2.0)
}
pub fn icon_bold(name: &str, size: f64) -> Svg {
    drawn(name, size, false, 2.6)
}
pub fn logo() -> Svg {
    let of = |c: AdaptiveColor| hex(if dark() { c.dark } else { c.light });
    svg(move || {
        let (a, b, c) = (of(NILA), of(KUNYIT), of(BATA));
        ImageSrc::svg_markup(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="25" viewBox="0 0 100 104"><path fill="{a}" d="M0 48h28v56H0z"/><circle fill="{a}" cx="14" cy="26" r="14"/><path fill="{b}" d="M36 0h28v104H36z"/><path fill="{c}" d="M72 48h28v56H72z"/><circle fill="{c}" cx="86" cy="26" r="14"/></svg>"#))
    }).w(p(24.0)).h(p(25.0)).flex_none()
}
fn hex(c: Hsla) -> String {
    let c = c.to_rgb();
    let n = |v: f32| (v * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", n(c.r), n(c.g), n(c.b))
}

/// Tulisan satu baris. line: tinggi barisnya.
pub fn say(s: impl IntoReactive<SharedString>, weight: u16, size: f64, line: f64) -> Text {
    text(s).font_weight(FontWeight(weight)).text_size(p(size)).line_height(p(line))
}
pub fn row() -> View {
    view().flex_row().items_center()
}
fn press(name: impl IntoReactive<SharedString>, h: f64) -> View {
    row().h(p(h)).rounded(p(8.0)).flex_none().cursor_pointer().accessible(true).role(AccessibilityRole::Button).label(name).focusable(true).active(|s| s.scale(0.97))
}
/// Keterangan singkat sebuah tombol atau ikon.
pub fn hint(t: &str) -> AnyElement {
    view().max_w(p(320.0)).px(p(9.0)).py(p(5.0)).rounded(p(8.0)).bg(RAISE).border(p(1.0)).border_color(LINE).child(say(t.to_string(), 550, 12.5, 18.75).text_color(INK)).into_element()
}
/// Tombol yang isinya hanya ikon.
pub fn tool(name: &'static str, size: f64, inside: impl IntoElement) -> View {
    press(name, size).w(p(size)).justify_center().text_color(INK2).soft().hover(|s| s.bg(WASH).text_color(INK)).tooltip(hint(name)).child(inside)
}
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Main,
    Soft,
    Bare,
    Danger,
}
pub fn button(kind: Kind, sign: &str, name: &'static str) -> View {
    let b = press(name, 34.0).px(p(13.0)).gap(p(7.0)).border(p(1.0));
    let b = match kind {
        Kind::Main => b.bg(ACTION).border_color(ACTION).text_color(ON_ACTION).soft().hover(|s| s.bg(ACTION2).border_color(ACTION2)),
        Kind::Soft => b.bg(CARD).border_color(EDGE).text_color(INK).soft().hover(|s| s.bg(WASH)),
        Kind::Bare => b.border_color(fade(CARD, 0.0, 0.0)).text_color(INK2).soft().hover(|s| s.bg(WASH).text_color(INK)),
        Kind::Danger => b.bg(DANGER).border_color(DANGER).text_color(ON_DANGER).soft().hover(|s| s.opacity(0.92)),
    };
    b.when(!sign.is_empty(), |b| b.child(icon(sign, 16.0))).child(say(name, 600, 13.5, 20.0))
}
/// Tombol kecil di dalam daftar.
pub fn small(sign: &str, name: &'static str) -> View {
    press(name, 28.0).px(p(9.0)).gap(p(5.0)).border(p(1.0)).bg(CARD).border_color(EDGE).text_color(INK).soft().hover(|s| s.bg(WASH)).when(!sign.is_empty(), |b| b.child(icon(sign, 14.0))).child(say(name, 600, 12.5, 18.75))
}
/// Tombol untuk pekerjaan yang butuh waktu. Selama berjalan ikonnya berputar dan tombolnya tidak menanggapi.
pub fn job(make: impl Fn(&str) -> View, sign: &str, busy: bool, go: impl Fn() + 'static) -> View {
    if busy { make("").opacity(0.6).child(spinner(13.0)) } else { make(sign).on_press(go) }
}
/// Kotak isian satu baris.
pub fn typed(text: Signal<String>, hold: &'static str, first: bool, done: impl Fn() + 'static) -> View {
    boxed(line(text, hold, first).on_submit(move |_: &str| done()))
}
/// Bingkai sebuah isian.
pub fn boxed(inside: Input) -> View {
    row().h(p(36.0)).px(p(11.0)).rounded(p(8.0)).border(p(1.0)).border_color(EDGE).bg(CARD).soft().hover(|s| s.border_color(INK3)).focus_within(|s| s.border_color(FOCUS)).child(inside)
}
/// Isian yang baru disimpan setelah selesai diketik.
pub fn late(name: &'static str, value: &str, hold: &'static str, save: impl Fn(String) + 'static) -> View {
    let (text, last, me) = (signal(value.to_string()), signal(value.to_string()), element_ref());
    me.on_focus_out(move || {
        let t = untracked(|| text.get()).trim().to_string();
        if t != untracked(|| last.get()) {
            last.set(t.clone());
            save(t);
        }
    });
    field(name, typed(text, hold, false, || ()).element_ref(&me))
}
/// Judul yang bisa langsung diketik. Lebarnya mengikuti tulisannya. look: tebal, ukuran, dan tinggi barisnya.
pub fn rename(now: impl Fn() -> String + 'static, hold: &'static str, look: (u16, f64, f64), save: impl Fn(String) + 'static) -> View {
    let (weight, size, high) = look;
    let now = computed(now);
    let (text, me, inside) = (signal(now.get_untracked()), element_ref(), element_ref());
    effect(move || text.set(now.get()));
    me.on_focus_out(move || {
        let t = text.get_untracked().trim().to_string();
        if t.is_empty() || t == now.get_untracked() { text.set(now.get_untracked()) } else { save(t) }
    });
    row().element_ref(&me).h(p(high + 6.0)).max_w_full().flex_shrink(1.0).px(p(8.0)).rounded(p(8.0)).border(p(1.0)).border_color(fade(CARD, 0.0, 0.0)).soft().hover(|s| s.border_color(EDGE)).focus_within(|s| s.border_color(FOCUS).bg(CARD))
        .w(move || p(text.with(|t| wide(if t.is_empty() { hold } else { t }, weight, size)).ceil() + 24.0))
        .child(bound(text, hold, false).element_ref(&inside).h(p(high + 2.0)).font_weight(FontWeight(weight)).text_size(p(size)).on_submit(move |_: &str| inside.blur()).on_key_down(move |e: &KeyEvent| if &*e.key == "Escape" {
            text.set(now.get_untracked());
            inside.blur();
        }))
}
/// Beberapa pilihan pendek yang berjajar.
pub fn seg<T: Clone + PartialEq + 'static>(name: &'static str, now: impl Fn() -> T + Clone + 'static, all: Vec<(T, &'static str, &'static str)>, on: impl Fn(T) + Clone + 'static) -> View {
    choices(name, now, all, on, false)
}
/// bare: hanya ikonnya. Tulisannya muncul saat ditunjuk.
pub fn choices<T: Clone + PartialEq + 'static>(name: &'static str, now: impl Fn() -> T + Clone + 'static, all: Vec<(T, &'static str, &'static str)>, on: impl Fn(T) + Clone + 'static, bare: bool) -> View {
    let (keys, spots): (Vec<T>, Vec<ElementRef>) = all.iter().map(|x| (x.0.clone(), element_ref())).unzip();
    let (refs, see) = (spots.clone(), now.clone());
    let at = move || {
        let v = see();
        keys.iter().position(|k| *k == v).map(|i| refs[i])
    };
    row().flex_none().bg(WASH).rounded(p(8.0)).p(p(3.0)).gap(p(2.0)).accessible(true).label(name).child(pill(at)).children(all.into_iter().zip(spots).map(move |((v, t, sign), spot)| {
        let (now, on) = (now.clone(), on.clone());
        let me = v.clone();
        let is = computed(move || now() == me);
        row().element_ref(&spot).h(p(if bare { 22.0 } else { 28.0 })).px(p(if bare { 9.0 } else { 10.0 })).gap(p(6.0)).rounded(p(6.0)).flex_grow(1.0).justify_center().cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Radio).label(t)
            .text_color(move || if is.get() { INK } else { INK2 }).soft().hover(|s| s.text_color(INK)).on_press(move || on(v.clone()))
            .when(!sign.is_empty(), |b| b.child(icon(sign, 14.0))).when(!bare, |b| b.child(say(t, 600, 12.5, 18.75).whitespace_nowrap())).when(bare, |b| b.tooltip(hint(t)))
    }))
}
pub fn switch(name: &'static str, on: impl Fn() -> bool + Clone + 'static, set: impl Fn(bool) + 'static) -> View {
    toggle(name, on, set).child(say(name, 550, 14.0, 21.0).whitespace_nowrap())
}
/// Sakelar tanpa tulisan, untuk baris yang sudah menyebut namanya.
pub fn toggle(name: &'static str, on: impl Fn() -> bool + Clone + 'static, set: impl Fn(bool) + 'static) -> View {
    let (a, b, c) = (on.clone(), on.clone(), on.clone());
    row().gap(p(9.0)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Switch).label(name).on_press(move || set(!untracked(&on)))
        .child(view().w(p(34.0)).h(p(20.0)).flex_none().rounded(p(10.0)).soft().bg(move || if a() { ACTION } else { EDGE })
            .child(view().absolute().top(p(3.0)).left(p(3.0)).soft().translate_x(move || p(if b() { 14.0 } else { 0.0 })).w(p(14.0)).h(p(14.0)).rounded(p(7.0)).bg(move || if c() { ON_ACTION } else { CARD })))
}
/// Kotak merah berisi apa yang gagal dan rinciannya.
/// Tombol panah mengubah isi kendali ini selama ia sedang dipilih, bukan menggeser yang ada di halamannya.
/// step: ke kanan dan ke atas bernilai 1, dan sepuluh kali lebih jauh sambil menekan Shift.
pub fn arrows(v: View, step: impl Fn(f64, f64) + 'static) -> View {
    let (on, step) = (signal(false), std::rc::Rc::new(step));
    effect(move || if on.get() {
        for (key, x, y) in [("left", -1.0, 0.0), ("right", 1.0, 0.0), ("up", 0.0, 1.0), ("down", 0.0, -1.0)] {
            for (key, by) in [(key.to_string(), 1.0), (format!("shift+{key}"), 10.0)] {
                let step = step.clone();
                on_key_with(&key, KeyOptions { over_focused: OverFocused::Always, repeat: true, ..KeyOptions::default() }, move |_| step(x * by, y * by));
            }
        }
    });
    v.focusable(true).accessible(true).role(AccessibilityRole::Adjustable).on_focus(move || on.set(true)).on_blur(move || on.set(false))
}
pub fn problem(e: &crate::data::Fail, again: Option<Box<dyn Fn()>>) -> View {
    view().flex_row().items_start().gap(p(11.0)).px(p(15.0)).py(p(13.0)).my(p(10.0)).rounded(p(12.0)).bg(DANGER_WASH).accessible(true).role(AccessibilityRole::Alert)
        .child(icon("alert", 20.0).text_color(DANGER).mt(p(1.0)))
        .child(view().flex_1().min_w(p(0.0)).items_start().child(say(e.message.clone(), 650, 14.0, 21.0))
            .when_some(e.detail.clone(), |v, d| v.child(say(d, 500, 12.5, 18.75).font_family(MONO).text_color(INK2).mt(p(5.0)).selectable(true)))
            .when_some(again, |v, go| v.child(small("refresh", "Try again").mt(p(10.0)).on_press(move || go()))))
}
pub fn note(sign: &str, t: impl Into<String>, good: bool) -> View {
    view().flex_row().items_start().gap(p(8.0)).text_color(if good { GOOD } else { INK2 }).child(icon(sign, 15.0).mt(p(2.0))).child(say(t.into(), if good { 600 } else { 450 }, 13.0, 19.5).flex_1())
}
/// Label kecil di ujung baris.
pub fn tag(t: impl Into<String>) -> View {
    row().px(p(8.0)).py(p(2.0)).rounded(p(5.0)).bg(WASH).flex_none().child(say(t.into(), 600, 11.5, 17.25).text_color(INK2).whitespace_nowrap())
}
pub fn head2(t: &'static str) -> Text {
    say(t, 700, 16.0, 21.6)
}
/// Isian tanpa bingkai.
pub fn line(text: Signal<String>, hold: &'static str, first: bool) -> Input {
    input().flex_1().h(p(34.0)).font_family(SANS).font_weight(FontWeight(450)).text_size(p(14.0)).text_color(INK).placeholder(hold).placeholder_color(move || if dark() { INK3.dark } else { INK3.light }).auto_focus(first).auto_correct(false)
        .default_value(untracked(|| text.get())).on_change(move |t: &str| text.set(t.to_string()))
}
/// Isian satu baris yang isinya juga bisa diganti dari luar.
pub fn bound(text: Signal<String>, hold: impl Into<String>, first: bool) -> Input {
    line(text, "", first).placeholder(hold.into()).value(move || text.get())
}
/// Pilihan yang bisa dicentang.
pub fn check(name: impl Into<String>, on: impl Fn() -> bool + Clone + 'static, set: impl Fn(bool) + 'static) -> View {
    let (name, a, b, c, d) = (name.into(), on.clone(), on.clone(), on.clone(), on);
    row().min_h(p(30.0)).px(p(9.0)).py(p(4.0)).gap(p(9.0)).rounded(p(6.0)).cursor_pointer().soft().hover(|s| s.bg(WASH)).focusable(true).accessible(true).role(AccessibilityRole::Checkbox).label(name.clone()).on_press(move || set(!untracked(&d)))
        .child(row().w(p(15.0)).h(p(15.0)).flex_none().justify_center().soft().rounded(p(3.0)).border(p(1.0)).border_color(move || if a() { ACTION } else { EDGE }).bg(move || if b() { ACTION } else { CARD }).child(when(move || c(), || icon("check", 11.0).text_color(ON_ACTION).fade(120.0))))
        .child(say(name, 450, 14.0, 21.0).flex_1())
}
/// Tombol yang menunggu isiannya lengkap terlihat pudar dan tidak menanggapi.
pub fn wait(b: View, ok: impl Fn() -> bool + 'static) -> View {
    b.soft().opacity(move || if ok() { 1.0f32 } else { 0.5 })
}
/// Satu isian beserta namanya.
pub fn field(name: &'static str, inside: impl IntoElement) -> View {
    view().gap(p(5.0)).child(say(name, 600, 12.5, 18.75).text_color(INK2)).child(inside)
}
pub fn spinner(size: f64) -> View {
    view().w(p(size)).h(p(size)).flex_none().animate_spin().child(svg(ImageSrc::svg_markup(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3"><path d="M12 2.5A9.5 9.5 0 1 1 2.5 12"/></svg>"#)).w(p(size)).h(p(size)))
}
/// Baru muncul kalau memuatnya agak lama, supaya tidak berkedip.
pub fn loading() -> View {
    let late = signal(false);
    set_timeout(std::time::Duration::from_millis(250), move || late.set(true));
    row().flex_1().justify_center().gap(p(10.0)).p(p(30.0)).text_color(INK2)
        .child(when(move || late.get(), || row().fade(300.0).gap(p(10.0)).child(spinner(16.0)).child(say("Loading\u{2026}", 450, 14.0, 21.0))))
}
/// Pesan di tengah tempat kosong.
pub fn empty(sign: &str, title: &str, note: &str) -> View {
    view().flex_1().items_center().justify_center().gap(p(7.0)).p(p(34.0))
        .when(!sign.is_empty(), |v| v.child(row().w(p(46.0)).h(p(46.0)).mb(p(4.0)).rounded(p(12.0)).justify_center().bg(WASH).text_color(INK2).child(icon(sign, 22.0))))
        .child(say(title.to_string(), 700, 15.0, 22.0).text_center())
        .when(!note.is_empty(), |v| v.child(say(note.to_string(), 450, 14.0, 21.0).text_color(INK2).text_center().max_w(p(340.0))))
}

/// Keterangan yang sedang tampil, dan letak tetikusnya di jendela.
#[derive(Clone, PartialEq)]
pub struct Hint {
    pub x: f64,
    pub y: f64,
    pub tip: Rc<Tip>,
}
const ROW: f64 = 20.0;
/// Ukurannya dihitung dulu supaya langsung muncul di tempat yang benar.
fn spread(tip: &Tip) -> (f64, f64) {
    let w = |t: &str, weight: u16| wide(t, weight, 12.5);
    let rows = tip.rows.iter().map(|r| 17.0 + if r.value.is_empty() { 0.0 } else { w(&r.value, 650) + 8.0 } + if r.mood.is_some_and(|m| m.0 != 0.0) { 14.0 } else { 0.0 } + w(&r.name, if r.on { 650 } else { 450 }));
    let long = rows.fold(w(&tip.title, 650), f64::max).max(w(&tip.foot, 450));
    let foot = if tip.foot.is_empty() { 0.0 } else { 5.0 + 18.75 * (w(&tip.foot, 450) / 294.0).ceil() };
    let title = match (tip.title.is_empty(), tip.rows.is_empty()) {
        (true, _) => 0.0,
        (_, true) => 18.75,
        _ => 22.75,
    };
    ((long + 28.0).min(320.0).ceil(), 20.0 + title + ROW * tip.rows.len() as f64 + foot)
}
/// Satu lapis bayangan: turunnya, kaburnya, melebarnya, dan warnanya.
pub fn shadow(y: f32, blur: f32, spread: f32, c: u32) -> BoxShadow {
    BoxShadow { offset_x: px(0.0), offset_y: px(y), blur: px(blur), spread: px(spread), color: rgba(c).into(), inset: false }
}
/// Bayangan untuk yang melayang di atas halaman.
pub fn float() -> Vec<BoxShadow> {
    let one = |y: f32, blur: f32, light: f32, night: f32| BoxShadow { offset_x: px(0.0), offset_y: px(y), blur: px(blur), spread: px(0.0), color: if dark() { Rgba { r: 0.0, g: 0.0, b: 0.0, a: night } } else { Rgba { a: light, ..rgb(0x17191c) } }.into(), inset: false };
    vec![one(2.0, 6.0, 0.07, 0.35), one(if dark() { 16.0 } else { 14.0 }, if dark() { 44.0 } else { 38.0 }, 0.15, 0.55)]
}
/// Lapisan keterangan. Dipasang sekali, di atas semua isi jendela.
pub fn hints(at: Signal<Option<Hint>>) -> AnyElement {
    let on = computed(move || at.with(Option::is_some));
    // Hanya memudar saat baru muncul. Selama tetikusnya bergerak, isinya langsung berganti.
    let shown = move || dynamic(move || {
        let Hint { x, y, tip } = at.get()?;
        let ((w, h), all) = (spread(&tip), window());
        let (ww, wh) = (all.width.0 as f64, all.height.0 as f64);
        let left = if x + 14.0 + w > ww - 8.0 { x - w - 14.0 } else { x + 14.0 }.max(8.0);
        let top = if y - h - 12.0 < 8.0 { y + 16.0 } else { y - h - 12.0 }.min(wh - h - 8.0);
        let line = |r: &crate::plot::TipRow| {
            let (sign, ink) = r.mood.map_or(("", INK), |(d, m)| (grew_mark(d), match m {
                Mood::Good => GOOD,
                Mood::Bad => DANGER,
                Mood::Flat => INK2,
            }));
            let dot = view().w(p(9.0)).h(p(9.0)).rounded(p(3.0)).flex_none();
            row().h(p(ROW)).gap(p(8.0))
                .child(match r.color {
                    Some(c) => dot.bg(c),
                    None => dot,
                })
                .when(!r.value.is_empty(), |v| v.child(row().gap(p(2.0)).flex_none().text_color(ink).when(!sign.is_empty(), |v| v.child(icon(sign, 12.0))).child(say(r.value.clone(), 650, 12.5, ROW).whitespace_nowrap())))
                .child(say(r.name.clone(), if r.on { 650 } else { 450 }, 12.5, ROW).text_color(if r.on { INK } else { INK2 }).truncate().flex_shrink(1.0))
        };
        Some(view().absolute().left(p(left)).top(p(top)).w(p(w)).h(p(h)).px(p(12.0)).py(p(9.0)).bg(RAISE).border(p(1.0)).border_color(LINE).rounded(p(8.0)).shadow(float()).pointer_events(PointerEvents::None)
            .when(!tip.title.is_empty(), |v| v.child(say(tip.title.clone(), 650, 12.5, 18.75).truncate().mb(p(if tip.rows.is_empty() { 0.0 } else { 4.0 }))))
            .children(tip.rows.iter().map(line))
            .when(!tip.foot.is_empty(), |v| v.child(say(tip.foot.clone(), 450, 12.5, 18.75).text_color(INK2).mt(p(5.0)))))
    });
    when(move || on.get(), move || view().absolute().left(p(0.0)).top(p(0.0)).size_full().pointer_events(PointerEvents::None).fade(100.0).child(shown())).into_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_can_be_drawn_in_a_picture() {
        // Bentuk yang tidak dikenal akan hilang dari gambarnya, jadi jumlahnya harus sama.
        ICONS.with(|all| {
            assert!(all.len() > 50);
            for (name, shapes) in all {
                assert_eq!(outline(name).len(), shapes.matches('<').count(), "{name}: {shapes}");
            }
        });
        assert_eq!(outline("plus"), ["M5 12h14", "M12 5v14"]);
        assert!(outline("nothing").is_empty());
    }
}
