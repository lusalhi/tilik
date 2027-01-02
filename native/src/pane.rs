//! Panel di kanan slide: pilihan untuk yang sedang dipilih, atau untuk slidenya kalau tidak ada yang dipilih.
use crate::app::Page;
use crate::bind::wanted;
use crate::board::{lay as put_filter, told};
use crate::data::Card;
use crate::deck::{El, From, H, Run, Sign, T, W, align, blend, nine, spread, units};
use crate::display::SHAPES;
use crate::edit::{shared_columns, slug};
use crate::frame::guest;
use crate::graph::native;
use crate::hue::{HEADS, NAMED, Rgb, Typeface, ends, face_name, flip_blend, read, solid, with_end};
use crate::hunt::{columns, link, tap};
use crate::look::*;
use crate::model::{Chart, blocked, shape_of};
use crate::over::{Row, item, select};
use crate::picks;
use crate::query::Pick;
use crate::quill::Wear;
use crate::slides::{Show, stroke, viz_of};
use crate::soft::*;
use crate::stage::Got;
use crate::ui::*;
use crate::vars::{fill, param};
use crate::wire::guess;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::rc::Rc;

/// Garis tepi contoh warna, supaya warna yang sama dengan latarnya tetap kelihatan.
const RIM: AdaptiveColor = AdaptiveColor::rgb(0xc9ced2, 0x4a5157);

pub fn sec(name: &'static str) -> View {
    view().px(p(16.0)).py(p(14.0)).gap(p(9.0)).flex_none().border_t(p(1.0)).border_t_color(LINE2).when(!name.is_empty(), |v| v.child(label(name)))
}
fn label(name: &'static str) -> Text {
    say(name, 600, 12.5, 19.0).text_color(INK2)
}
pub fn about(t: impl Into<String>) -> Text {
    say(t.into(), 450, 13.0, 19.0).text_color(INK2)
}
/// Saklar selebar panel, dengan namanya di kiri.
pub fn flag(name: &'static str, on: impl Fn() -> bool + Clone + 'static, set: impl Fn(bool) + 'static) -> View {
    switch(name, on, set).h(p(28.0)).flex_row_reverse().justify_between()
}

/// Isian angka. Panah atas dan bawah mengubahnya sedikit demi sedikit.
pub fn num(name: &'static str, now: impl Fn() -> f64 + 'static, (low, high): (f64, f64), set: impl Fn(f64) + 'static) -> View {
    let now = computed(now);
    // Bukan angka: yang dipilih berbeda-beda, jadi kotaknya kosong.
    let shown = move || now.with_untracked(|v| if v.is_nan() { String::new() } else { v.to_string() });
    let text = signal(shown());
    let read = move || text.with_untracked(|t| t.trim().replace(',', ".").parse::<f64>().ok()).map(|v| v.clamp(low, high));
    // Yang sedang diketik tidak ditimpa selama artinya masih sama.
    effect(move || {
        let v = now.get();
        if read() != Some(v) {
            text.set(shown());
        }
    });
    let set = Rc::new(set);
    let (type_, step) = (set.clone(), set);
    let me = element_ref();
    me.on_focus_out(move || text.set(shown()));
    row().element_ref(&me).flex_1().min_w(p(0.0)).h(p(34.0)).px(p(10.0)).rounded(p(8.0)).border(p(1.0)).border_color(EDGE).bg(CARD).soft().hover(|s| s.border_color(INK3)).focus_within(|s| s.border_color(FOCUS))
        .child(bound(text, "", false).label(name).on_change(move |t: &str| {
            text.set(t.into());
            if let Some(v) = read().filter(|v| *v != now.get_untracked()) {
                type_(v);
            }
        }).on_key_down(move |e: &KeyEvent| {
            let by = match &*e.key {
                "ArrowUp" => 1.0,
                "ArrowDown" => -1.0,
                _ => return,
            } * if e.modifiers.shift { 10.0 } else { 1.0 };
            if !now.get_untracked().is_nan() {
                step((now.get_untracked() + by).clamp(low, high));
            }
        }))
}
/// Penggeser untuk satu angka.
pub fn slide_bar(name: &'static str, now: impl Fn() -> f64 + 'static, (low, high): (f64, f64), set: impl Fn(&str, f64) + 'static) -> View {
    let (now, wide, tag) = (computed(now), signal(1.0f64), signal(String::new()));
    let part = move || ((now.get() - low) / (high - low)).clamp(0.0, 1.0);
    let set = Rc::new(set);
    let to = move |x: f64| (low + (high - low) * (x / wide.get_untracked()).clamp(0.0, 1.0)).round();
    let (a, b, c) = (set.clone(), set.clone(), set);
    let start = std::cell::Cell::new(0.0);
    let start = Rc::new(start);
    let from = start.clone();
    let step = move |by: f64| c("", (now.get_untracked() + by).clamp(low, high));
    row().gap(p(12.0)).child(label(name).w(p(56.0)))
        .child(arrows(row().flex_1().h(p(24.0)).cursor_pointer(), move |x, y| step(x + y)).label(name).on_layout(move |b: &Bounds<Points>| wide.set((b.size.width.0 as f64).max(1.0)))
            .claim_touches(TouchClaim::on_start()).keep_touches(true)
            .on_responder_grant(move |e: &ResponderEvent| {
                tag.set(stroke());
                start.set(e.location.x.0 as f64);
                a(&tag.get_untracked(), to(e.location.x.0 as f64));
            })
            .on_responder_move(move |e: &ResponderEvent| b(&tag.get_untracked(), to(from.get() + e.gesture.delta.x.0 as f64)))
            .child(view().absolute().left(p(0.0)).right(p(0.0)).h(p(4.0)).rounded(p(2.0)).bg(WASH))
            .child(view().absolute().left(p(0.0)).w(move || p(wide.get() * part())).h(p(4.0)).rounded(p(2.0)).bg(ACTION))
            .child(view().absolute().left(move || p((wide.get() - 16.0) * part())).w(p(16.0)).h(p(16.0)).rounded(p(8.0)).bg(ACTION).pointer_events(PointerEvents::None)))
        .child(say(move || SharedString::from(now.get().to_string()), 500, 13.0, 19.5).text_color(INK2).w(p(26.0)).text_right())
}

/// Isi kotak dengan satu warna, atau gradasi dua warna.
pub fn washed(v: View, (a, b): (Rgb, Option<Rgb>)) -> View {
    match b {
        Some(b) => v.bg_linear(deg(135.0)).gradient_from(solid(a)).gradient_to(solid(b)),
        None => v.bg(solid(a)),
    }
}
/// Satu contoh warna yang bisa dipilih.
pub fn swatch(name: impl Into<String>, (w, h): (f64, f64), c: (Rgb, Option<Rgb>), on: bool, go: impl Fn() + 'static) -> View {
    let name = name.into();
    let r = if h > 28.0 { 8.0 } else { 6.0 };
    washed(view().w(p(w)).h(p(h)).rounded(p(r)).border(p(1.0)).border_color(RIM), c).flex_none().cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Radio).tooltip(hint(&name)).label(name).on_press(go)
        .when(on, |v| v.child(view().absolute().inset(p(-4.0)).rounded(p(r + 3.0)).border(p(2.0)).border_color(ACTION).pointer_events(PointerEvents::None)))
}
/// Lingkaran warna di tombol pilihan warna lengkap.
fn wheel() -> View {
    const HUES: [u32; 5] = [0xe5484d, 0xf5a524, 0x46a758, 0x0091ff, 0x8e4ec6];
    view().w(p(30.0)).h(p(30.0)).rounded(p(8.0)).overflow_hidden().child(canvas(move || {
        let mut g = crate::sketch::Sketch::default();
        for (i, c) in HUES.iter().enumerate() {
            let at = |k: usize| (k as f64 / 5.0 * std::f64::consts::TAU).sin_cos();
            let ((sa, ca), (sb, cb)) = (at(i), at(i + 1));
            g.fill(format!("M15 15L{:.2} {:.2}L{:.2} {:.2}Z", 15.0 + 40.0 * sa, 15.0 - 40.0 * ca, 15.0 + 40.0 * sb, 15.0 - 40.0 * cb), AdaptiveColor::rgb(*c, *c));
        }
        g.painter(false)
    }).w(p(30.0)).h(p(30.0)).pointer_events(PointerEvents::None))
        .child(view().absolute().inset(p(0.0)).items_center().justify_center().pointer_events(PointerEvents::None).child(row().w(p(18.0)).h(p(18.0)).rounded(p(5.0)).bg(CARD).justify_center().child(icon("plus", 13.0))))
}
/// Baris warna template dan tombol untuk warna lainnya. end: ujung gradasi yang diatur.
pub fn wells(s: Show, now: impl Fn() -> String + Clone + 'static, end: usize, set: impl Fn(&str, String) + Clone + 'static) -> View {
    let see = now.clone();
    let mine = move || {
        let c = see();
        let (a, b) = ends(&c);
        if end == 1 { b.unwrap_or(a).to_string() } else { a.to_string() }
    };
    let me = element_ref();
    let to = {
        let set = set.clone();
        move |tag: &str, c: &str| set(tag, with_end(&now_of(&now), end, c))
    };
    fn now_of(f: &impl Fn() -> String) -> String {
        untracked(f)
    }
    let (pick, open, see) = (to.clone(), to, mine.clone());
    let more = move || {
        let (open, see) = (open.clone(), see.clone());
        picks::colors(s, &me, see, move |tag, c| open(tag, c));
    };
    let edit = more.clone();
    row().flex_wrap().gap(p(8.0)).py(p(3.0)).child(dynamic(move || {
        let (theme, now) = (s.dress.get().theme.clone(), mine());
        // Kosong: warna yang dipilih berbeda-beda, jadi tidak ada yang ditandai.
        let mixed = now.is_empty();
        // Warna tulisan yang menyesuaikan sendiri ditandai di warna yang sama rupanya.
        let now = if mixed || NAMED.iter().any(|(k, _)| *k == now) || read(&now).is_some() { now } else { NAMED.iter().find(|(k, _)| theme.paint(k) == theme.paint(&now)).map_or(now, |x| x.0.to_string()) };
        let other = !mixed && !NAMED.iter().any(|(k, _)| *k == now);
        let mut out: Vec<View> = NAMED.iter().map(|(k, name)| {
            let pick = pick.clone();
            swatch(*name, (30.0, 30.0), theme.paint(k), now == *k, move || pick("", k))
        }).collect();
        if other {
            out.push(swatch("Your color", (30.0, 30.0), theme.paint(&now), true, edit.clone()));
        }
        out
    }))
        .child(row().element_ref(&me).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label("More colors").tooltip(hint("More colors")).child(wheel()).on_press(more))
}

pub fn pane(s: Show) -> View {
    // Panelnya disusun ulang hanya kalau yang dipilih berganti, bukan setiap kali isinya berubah.
    let what = computed(move || {
        let ids = s.sel.get();
        match &ids[..] {
            [] => Vec::new(),
            [one] => s.find_now(one).map(|(from, e)| (one.clone(), name_of(&e), from, e.blank())).into_iter().collect(),
            many => many.iter().filter_map(|id| s.find_now(id).map(|(from, e)| (id.clone(), name_of(&e), from, false))).collect(),
        }
    });
    // Dihitung di luar panelnya, supaya panelnya tidak disusun ulang selama ukurannya diketik.
    let tied = computed(move || s.ties() == (false, true));
    let act = move |name: &'static str, sign: &'static str, go: fn(Show)| tool(name, 32.0, icon(sign, 15.0)).on_press(move || go(s));
    view().w(move || p(if crate::app::slim() { 256.0 } else { 296.0 })).flex_none().border_l(p(1.0)).border_l_color(LINE).child(vertical_scroll().flex_1().child(dynamic(move || {
        let all = what.get();
        let title = match &all[..] {
            [] if s.tpl => "Look".to_string(),
            [] => "Slide".into(),
            [(_, name, ..)] => name.to_string(),
            many if tied.get() => format!("Group of {}", many.len()),
            many => format!("{} items", many.len()),
        };
        let head = row().h(p(52.0)).pl(p(16.0)).pr(p(10.0)).child(say(title, 700, 15.0, 22.0).flex_1().truncate())
            .when(!all.is_empty(), |v| v.child(act("Bring to front", "front", |s| s.stack(true))).child(act("Send to back", "back", |s| s.stack(false))).child(act("Duplicate", "copy", |s| s.twin())).child(act("Delete", "trash", |s| s.remove())));
        let body = untracked(|| match &all[..] {
            [] if s.tpl => crate::maker::look(s),
            [] => slide(s),
            [(id, _, from, _)] => one(s, id.clone(), *from),
            _ => many(s),
        });
        view().child(head).children(body)
    })))
}
fn name_of(e: &El) -> &'static str {
    match e.t {
        T::Text if e.num => "Number",
        T::Text => "Text",
        T::Box if e.form == "line" => "Line",
        T::Box => "Shape",
        T::Pic => "Picture",
        T::Chart if e.table() => "Table",
        T::Chart => "Chart",
        T::Hole => "Empty spot",
        T::Art => "Drawing",
    }
}

fn one(s: Show, id: String, from: From) -> Vec<View> {
    let mine = id.clone();
    let el = computed(move || s.find_now(&mine).map(|x| x.1).unwrap_or_default());
    let set = {
        let ids = Rc::new([id.clone()]);
        move |tag: &str, f: &dyn Fn(&mut El)| s.change(tag, &ids[..], f)
    };
    let e = el.get_untracked();
    let mut out = Vec::new();
    if s.tpl && (e.blank() || e.t == T::Hole) {
        out.push(sec("").child(about(match (e.t, e.num) {
            (T::Hole, _) => "People fill this in when they use this kind of slide.",
            (_, true) => "A number goes here. It follows the data.",
            _ => "People click here and type.",
        })));
    } else if e.t == T::Hole && !s.fills(&e) {
        out.push(sec("").child(about("Nothing here yet. Only the person who shared these slides can fill this in.")));
    } else if e.t == T::Hole || e.num && e.ph && s.fills(&e) {
        let name = match e.want.as_str() {
            "table" => "Choose a table",
            "picture" => "Choose a picture",
            "chart" => "Choose a chart",
            _ => "Choose a number",
        };
        let me = element_ref();
        let at = me;
        out.push(sec("").child(about("Nothing here yet. It is not shown when you present or export.")).child(button(Kind::Soft, "", name).element_ref(&me).justify_center().on_press(move || picks::fill_by(s, &el.get_untracked(), &at))));
    }
    if e.t == T::Chart && !guest() {
        out.extend(data(s, el, set.clone()));
    }
    if e.t == T::Text {
        out.extend(text(s, id.clone(), el, set.clone()));
        out.push(sec("Color").child(ink_wells(s, el)));
    }
    let still = matches!(e.t, T::Pic | T::Box) || e.t == T::Text && !e.ph && !e.runs.iter().any(|r| matches!(r, Run::Live { .. }));
    if still && (e.t != T::Text || from == From::Every) || still && s.tpl && e.fix {
        out.push(shown(s, id.clone(), from, el));
    }
    if matches!(e.t, T::Pic | T::Box) {
        out.push(corner(el, set.clone()));
    }
    if matches!(e.t, T::Box | T::Chart | T::Hole) && !(e.t == T::Hole && !s.tpl) {
        let paint = set.clone();
        let now = move || el.with(|e| if e.c.is_empty() { "p".to_string() } else { e.c.clone() });
        let put = move |tag: &str, c: String| paint(&if tag.is_empty() { String::new() } else { format!("color {tag}") }, &|e| e.c = c.clone());
        let flip = put.clone();
        let (a, b) = (now, put.clone());
        out.push(sec("Color").child(wells(s, now, 0, put))
            .child(when(move || el.with(|e| ends(&e.c).1.is_some()), move || wells(s, a, 1, b.clone())))
            .when(e.t == T::Box && e.form != "line", |v| v.child(flag("Gradient", move || el.with(|e| ends(&e.c).1.is_some()), move |_| flip("", flip_blend(&untracked(now))))))
            .when(e.t == T::Chart && !e.table(), |v| v.child(about("Template colors change along when you pick another template. Your own colors stay."))));
    }
    if matches!(e.t, T::Pic | T::Box | T::Art) {
        out.push(surface(el, set.clone(), rounds(&e), casts(&e)));
    }
    if e.t == T::Pic && !s.tpl && !guest() {
        let me = element_ref();
        let at = me;
        out.push(sec("").child(button(Kind::Soft, "palette", "Save to a template").element_ref(&me).justify_center().on_press(move || crate::maker::stash(s, el.get_untracked(), &at))));
    }
    // Tinggi tulisan mengikuti isinya.
    let flat = e.t == T::Text && e.hint.is_empty();
    let place = |name: &'static str, get: fn(&El) -> f64, range: (f64, f64), put: fn(&mut El, f64)| {
        let set = set.clone();
        row().flex_1().gap(p(8.0)).child(label(name).w(p(14.0))).child(num(name, move || el.with(get), range, move |v| set(&format!("place {name}"), &|e| put(e, v))))
    };
    out.push(sec("Position and size")
        .child(row().gap(p(8.0)).child(place("X", |e| e.x, (-W, W * 2.0), |e, v| e.x = v)).child(place("Y", |e| e.y, (-H, H * 2.0), |e, v| e.y = v)))
        .child(row().gap(p(8.0)).child(place("W", |e| e.w, (24.0, W * 2.0), |e, v| {
            // Gambar tetap utuh: tingginya ikut.
            if e.t == T::Pic || e.t == T::Art {
                e.h = (e.h * v / e.w).round();
            }
            e.w = v;
        })).child(if flat { view().flex_1() } else {
            place("H", |e| e.h, (1.0, H * 2.0), |e, v| {
                if e.t == T::Pic || e.t == T::Art {
                    e.w = (e.w * v / e.h).round();
                }
                e.h = v;
            })
        })));
    if !s.tpl && !guest() && !matches!(e.t, T::Hole) {
        // Tergantung grafik yang sekarang tampil: sebuah tabel, grafik yang dikenal PowerPoint, atau yang lain.
        let kept = move |e: &El| match e.card.map(|c| s.chart(c, &s.here.with(|h| h.picked.clone()), &e.viz)) {
            Some(Got::Chart(c)) if matches!(c.opts.kind.as_str(), "table" | "pivot") => "In PowerPoint this stays a table that can be edited.",
            Some(Got::Chart(c)) if !native(&c) => "In PowerPoint this is drawn with shapes, so its data can't be edited there.",
            _ => "In PowerPoint this stays a chart with its data, so the reader can edit it.",
        };
        let said = move || el.with(|e| match e.t {
            T::Pic if from == From::Every => "In PowerPoint this sits on the slide master, so you change it in one place.",
            T::Pic => "In PowerPoint this stays a picture.",
            T::Chart => kept(e),
            T::Text => "In PowerPoint this stays text. Its numbers are written as they are on the day you export.",
            T::Art => "In PowerPoint these stay shapes, in one group.",
            _ => "In PowerPoint this stays a shape that can be edited.",
        });
        out.push(view().flex_row().items_start().gap(p(8.0)).px(p(16.0)).py(p(14.0)).border_t(p(1.0)).border_t_color(LINE2).text_color(INK2).child(icon("info", 15.0).mt(p(2.0))).child(say(move || SharedString::from(said()), 450, 13.0, 19.0).flex_1()));
    }
    out
}

/// Bisa dilengkungkan sudutnya.
fn rounds(e: &El) -> bool {
    e.t == T::Pic || e.t == T::Box && e.form.is_empty()
}
/// Bisa diberi bayangan.
fn casts(e: &El) -> bool {
    e.t == T::Pic || e.t == T::Box && e.form != "line"
}
fn surface(el: Memo<El>, set: impl Fn(&str, &dyn Fn(&mut El)) + Clone + 'static, round: bool, shade: bool) -> View {
    let (a, b, c) = (set.clone(), set.clone(), set);
    sec("")
        .when(round, |v| v.child(slide_bar("Corners", move || el.with(|e| e.r), (0.0, 120.0), move |tag, v| a(tag, &|e| if rounds(e) {
            e.r = v;
        }))))
        .child(slide_bar("Opacity", move || el.with(|e| e.o.map_or(100.0, f64::from)), (10.0, 100.0), move |tag, v| b(tag, &|e| e.o = (v < 100.0).then_some(v as u8))))
        .when(shade, |v| v.child(flag("Shadow", move || el.with(|e| e.shadow), move |on| c("", &|e| if casts(e) {
            e.shadow = on;
        }))))
}

/// Pilihan untuk banyak elemen sekaligus.
fn many(s: Show) -> Vec<View> {
    let mut out = vec![arrange(s)];
    let all = s.chosen();
    // Elemen yang jenisnya cocok, dan satu elemen yang mewakilinya.
    let part = |fits: fn(&El) -> bool| {
        let ids: Rc<Vec<String>> = Rc::new(all.iter().filter(|e| fits(e)).map(|e| e.id.clone()).collect());
        let seen = ids.clone();
        let el = computed(move || blend(&seen.iter().filter_map(|id| s.find_now(id).map(|x| x.1)).collect::<Vec<_>>()));
        let any = !ids.is_empty();
        (any, el, move |tag: &str, f: &dyn Fn(&mut El)| s.change(&if tag.is_empty() { String::new() } else { format!("{tag} {}", ids.join(" ")) }, &ids, f))
    };
    let (words, el, set) = part(|e| e.t == T::Text);
    if words {
        out.push(letters(s, el, set));
        out.push(sec("Text color").child(ink_wells(s, el)));
    }
    let (fills, el, set) = part(|e| matches!(e.t, T::Box | T::Chart));
    if fills {
        let name = if all.iter().any(|e| e.t == T::Chart) { "Shape and chart color" } else { "Shape color" };
        out.push(sec(name).child(wells(s, move || el.with(|e| e.c.clone()), 0, move |tag, c| set(&if tag.is_empty() { String::new() } else { format!("fill {tag}") }, &|e| e.c = c.clone()))));
    }
    let (solids, el, set) = part(|e| matches!(e.t, T::Pic | T::Box | T::Art));
    if solids {
        out.push(surface(el, set, all.iter().any(rounds), all.iter().any(casts)));
    }
    out
}
/// Warna tulisan: bagian yang ditandai saat mengetik, atau semuanya.
fn ink_wells(s: Show, el: Memo<El>) -> View {
    let now = move || {
        let own = el.with(|e| if partly(s) { if e.c.is_empty() { "ink".into() } else { e.c.clone() } } else { e.tone() });
        if partly(s) { s.mood.with(|m| m.color()).map_or(String::new(), |c| if c.is_empty() { own } else { c }) } else { own }
    };
    wells(s, now, 0, move |tag, c| s.wear(&if tag.is_empty() { String::new() } else { format!("color {tag}") }, &Wear::Color(c)))
}
/// Ratakan, samakan jaraknya, dan kelompokkan.
fn arrange(s: Show) -> View {
    let line = |name: &'static str, sign: &'static str, tall: bool, at: i8| tool(name, 32.0, icon(sign, 16.0)).on_press(move || s.arrange(|l| align(l, tall, at)));
    let apart = |name: &'static str, sign: &'static str, tall: bool| view().child(dynamic(move || {
        // Jaraknya baru ada artinya mulai dari tiga.
        s.now.with(|_| ());
        let on = untracked(|| units(&s.chosen()).len() > 2);
        tool(name, 32.0, icon(sign, 16.0)).opacity(if on { 1.0f32 } else { 0.35 }).on_press(move || s.arrange(|l| spread(l, tall)))
    }));
    let ties = computed(move || s.ties());
    sec("Arrange")
        .child(row().flex_wrap().gap(p(1.0)).ml(p(-7.0))
            .child(line("Align left edges", "edgeLeft", true, -1)).child(line("Align centers", "edgeMid", true, 0)).child(line("Align right edges", "edgeRight", true, 1))
            .child(line("Align top edges", "edgeTop", false, -1)).child(line("Align middles", "edgeMiddle", false, 0)).child(line("Align bottom edges", "edgeBottom", false, 1))
            .child(apart("Space evenly across", "gapAcross", true)).child(apart("Space evenly down", "gapDown", false)))
        .child(dynamic(move || {
            let (tie, tied) = ties.get();
            let mut out = Vec::new();
            if tie {
                out.push(button(Kind::Soft, "group", "Group").flex_1().justify_center().on_press(move || s.group()));
            }
            if tied {
                out.push(button(Kind::Soft, "ungroup", "Ungroup").flex_1().justify_center().on_press(move || s.ungroup()));
            }
            (!out.is_empty()).then(|| row().gap(p(8.0)).children(out))
        }))
}

/// Tampil di slide ini saja, atau di semua slide.
fn shown(s: Show, id: String, from: From, el: Memo<El>) -> View {
    let all = from == From::Every;
    let move_to = move |every: bool| {
        let at = s.at.get_untracked();
        let id = id.clone();
        s.edit("", |d| {
            let opens = d.slides.iter().find(|x| x.id == at).is_some_and(|x| crate::deck::opens(&x.kind));
            if every {
                let Some(l) = d.slides.iter_mut().find(|x| x.id == at) else { return };
                if let Some(i) = l.els.iter().position(|e| e.id == id) {
                    let e = l.els.remove(i);
                    // Yang dipasang dari slide pembuka jelas ingin kelihatan di sana juga.
                    d.every.push(El { cover: opens, kit: false, g: String::new(), ..e });
                }
            } else if let Some(i) = d.every.iter().position(|e| e.id == id) {
                let e = d.every.remove(i);
                if let Some(l) = d.slides.iter_mut().find(|x| x.id == at) {
                    l.els.push(El { cover: false, under: false, ..e });
                }
            }
        });
    };
    let (this, every) = if s.tpl { ("This kind", "Every kind") } else { ("This slide", "Every slide") };
    let mine = el.with_untracked(|e| e.id.clone());
    sec("Show on").child(seg("Show on", move || all, vec![(false, this, ""), (true, every, "")], move_to))
        .when(all, |v| v.child(flag("Also on the cover", move || el.with(|e| e.cover), move |on| s.change("", std::slice::from_ref(&mine), |e| e.cover = on))))
        .when(s.tpl, |v| v.child(about("It stays in place on your slides, so nobody moves it by accident.")))
}
/// Pindahkan ke salah satu dari sembilan titik di slide.
fn corner(el: Memo<El>, set: impl Fn(&str, &dyn Fn(&mut El)) + Clone + 'static) -> View {
    const NAMES: [[&str; 3]; 3] = [["Top left", "Top", "Top right"], ["Left", "Center", "Right"], ["Bottom left", "Bottom", "Bottom right"]];
    let line = |j: usize| {
        let set = set.clone();
        row().gap(p(2.0)).children((0..3).map(move |i| {
            let (at, set) = ((i as i8 - 1, j as i8 - 1), set.clone());
            let on = computed(move || el.with(|e| nine(e, at.0, at.1) == (e.x, e.y)));
            row().flex_1().h(p(22.0)).rounded(p(5.0)).justify_center().cursor_pointer().soft().bg(move || if on.get() { CARD } else { WASH }).hover(|s| s.bg(CARD)).focusable(true).accessible(true).role(AccessibilityRole::Radio).label(NAMES[j][i]).tooltip(hint(NAMES[j][i]))
                .on_press(move || set("", &|e| (e.x, e.y) = nine(e, at.0, at.1)))
                .child(view().w(p(6.0)).h(p(6.0)).rounded(p(2.0)).bg(move || if on.get() { INK } else { EDGE }))
        }))
    };
    sec("").child(view().flex_row().items_start().child(label("Move to").flex_1().pt(p(2.0))).child(view().w(p(126.0)).gap(p(2.0)).p(p(3.0)).rounded(p(8.0)).bg(WASH).child(line(0)).child(line(1)).child(line(2))))
}

fn text(s: Show, id: String, el: Memo<El>, set: impl Fn(&str, &dyn Fn(&mut El)) + Clone + 'static) -> Vec<View> {
    let me = element_ref();
    let at = me;
    let mut out = Vec::new();
    if !s.tpl && s.feeds() {
        out.push(sec("").child(button(Kind::Soft, "number", "Insert a number").element_ref(&me).justify_center().on_press(move || picks::insert(s, id.clone(), &at))));
    }
    out.push(letters(s, el, set));
    out
}
/// Pilihan hurufnya.
fn letters(s: Show, el: Memo<El>, set: impl Fn(&str, &dyn Fn(&mut El)) + Clone + 'static) -> View {
    let (a, b, c) = (set.clone(), set.clone(), set);
    let head = s.dress.with_untracked(|d| d.theme.called().to_string());
    let fonts = select(s.sh, "Font", move || el.with(|e| e.f), vec![(true, format!("Headings ({head})")), (false, format!("Text ({SANS})"))], move |f| a("", &|e| e.f = f));
    sec("Font").child(fonts)
        .child(row().gap(p(10.0))
            .child(row().flex_1().gap(p(8.0)).child(label("Size")).child(num("Size", move || el.with(|e| e.s), (6.0, 400.0), move |v| b("size", &|e| e.s = v))))
            .child(seg_icons("Align", move || el.with(|e| e.a.clone()), &[("", "Align left", "alignLeft"), ("mid", "Align center", "alignMid"), ("end", "Align right", "alignRight")], move |v| c("", &|e| e.a = v.into()))))
        .child(row().gap(p(8.0)).child(styles(s, el)).child(points(s, el)))
}
/// Yang sedang diketik diatur menurut bagian yang ditandai. Selain itu seluruh tulisannya.
fn partly(s: Show) -> bool {
    s.typing.with(Option::is_some) && s.mood.with(|m| !m.blank)
}
/// Tebal, miring, dan garis bawah. Huruf judul hanya punya satu ketebalan.
fn styles(s: Show, el: Memo<El>) -> View {
    let bold = move || if partly(s) { s.mood.with(|m| m.bold(el.with(|e| e.b >= 600))) } else { el.with(El::bold) };
    let slant = move || if partly(s) { s.mood.with(|m| m.looks.iter().all(|l| l.i)) } else { el.with(El::slant) };
    let line = move || if partly(s) { s.mood.with(|m| m.looks.iter().all(|l| l.u)) } else { el.with(El::line) };
    strip("Style").child(when(move || el.with(|e| !e.f), move || press("Bold", "mod+b", "bold", bold, move |on| s.wear("", &Wear::Bold(on)))))
        .child(press("Italic", "mod+i", "italic", slant, move |on| s.wear("", &Wear::Italic(on))))
        .child(press("Underline", "mod+u", "underline", line, move |on| s.wear("", &Wear::Line(on))))
}
/// Poin dan nomor, dan tingkatnya.
fn points(s: Show, el: Memo<El>) -> View {
    let sign = computed(move || if s.typing.with(Option::is_some) { s.mood.with(|m| m.sign()) } else { el.with(El::sign) });
    let list = move |name: &'static str, keys: &'static str, art: &'static str, k: Sign| press(name, keys, art, move || sign.get() == Some(k), move |on| s.mark(|p| p.sign(if on { k } else { Sign::None })));
    let step = move |name: &'static str, keys: &'static str, art: &'static str, by: i8| press(name, keys, art, || false, move |_| s.mark(|p| p.step(by)));
    strip("List").child(list("Bullets", "mod+shift+8", "list", Sign::Dot)).child(list("Numbers", "mod+shift+7", "listNumbers", Sign::Num))
        .child(when(move || sign.get() != Some(Sign::None), move || row().flex_grow(2.0).gap(p(2.0)).child(step("Move out", "shift+tab", "outdent", -1)).child(step("Move in", "tab", "indent", 1))))
}
fn strip(name: &'static str) -> View {
    row().accessible(true).label(name).flex_1().gap(p(2.0)).p(p(3.0)).rounded(p(8.0)).bg(WASH)
}
/// Nama tombol papan ketiknya, seperti yang ditulis di keyboardnya.
fn caps(keys: &str) -> String {
    keys.split('+').map(|k| match k {
        "mod" if apple() => "\u{2318}".into(),
        "mod" => "Ctrl".into(),
        "shift" => "Shift".into(),
        "tab" => "Tab".into(),
        k => k.to_uppercase(),
    }).collect::<Vec<String>>().join(" ")
}
/// Satu tombol yang menyala atau mati.
fn press(name: &'static str, keys: &'static str, art: &'static str, on: impl Fn() -> bool + 'static, go: impl Fn(bool) + 'static) -> View {
    let is = computed(on);
    row().flex_grow(1.0).min_w(p(26.0)).h(p(28.0)).justify_center().rounded(p(6.0)).soft().bg(move || if is.get() { CARD } else { WASH }).text_color(move || if is.get() { INK } else { INK2 }).cursor_pointer()
        .focusable(true).accessible(true).role(AccessibilityRole::Button).accessibility_state(move || AccessibilityState { selected: is.get(), ..AccessibilityState::default() })
        .label(name).tooltip(hint(&format!("{name} ({keys})", keys = caps(keys)))).on_press(move || go(!is.get_untracked())).child(icon(art, 15.0))
}
/// Pilihan yang hanya bergambar.
fn seg_icons(name: &'static str, now: impl Fn() -> String + Clone + 'static, all: &'static [(&'static str, &'static str, &'static str)], on: impl Fn(&'static str) + Clone + 'static) -> View {
    row().accessible(true).label(name).gap(p(2.0)).p(p(3.0)).rounded(p(8.0)).bg(WASH).children(all.iter().map(|(k, t, sign)| {
        let (now, go) = (now.clone(), on.clone());
        let is = computed(move || now() == *k);
        row().flex_grow(1.0).min_w(p(32.0)).h(p(28.0)).justify_center().rounded(p(6.0)).soft().bg(move || if is.get() { CARD } else { WASH }).text_color(move || if is.get() { INK } else { INK2 }).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Radio).label(*t).tooltip(hint(t)).on_press(move || go(k)).child(icon(sign, 15.0))
    }))
}

// Grafik

const COMMON: [&str; 5] = ["bar", "line", "area", "row", "table"];
fn data(s: Show, el: Memo<El>, set: impl Fn(&str, &dyn Fn(&mut El)) + Clone + 'static) -> Vec<View> {
    let me = element_ref();
    let at = me;
    let card = computed(move || el.with(|e| e.card).and_then(|c| s.card(c)));
    let name = move || card.with(|c| c.as_ref().map_or("This peek no longer exists".to_string(), |c| c.name.clone()));
    let pick = set.clone();
    let source = sec("Data")
        .child(row().element_ref(&me).h(p(36.0)).pl(p(11.0)).pr(p(10.0)).gap(p(8.0)).rounded(p(8.0)).border(p(1.0)).border_color(EDGE).bg(CARD).soft().hover(|s| s.border_color(INK3)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Combobox).label("Data")
            .child(icon("bar", 16.0).text_color(INK2)).child(say(move || SharedString::from(name()), 600, 14.0, 21.0).flex_1().truncate()).child(icon("chevDown", 14.0).text_color(INK3))
            .on_press(move || {
                let pick = pick.clone();
                picks::questions(s, &at, move |id| pick("", &|e| (e.card, e.viz) = (Some(id), Value::Null)));
            }))
        .child(when(move || el.with(|e| e.card.is_some()), move || row().child(link("external", "Open the peek", move || if let Some(id) = el.with_untracked(|e| e.card) {
            s.sh.go(Page::card(id));
        }))));
    let made = computed(move || {
        let (e, here) = (el.get(), s.here.get());
        match e.card.map(|c| s.chart(c, &here.picked, &e.viz)) {
            Some(Got::Chart(c)) => Some(Same(c)),
            _ => None,
        }
    });
    let looks = view().child(dynamic(move || {
        let c = made.get()?.0;
        let (kind, viz) = (shape_of(&c.res, &c.viz), el.with(|e| viz_of(&card.get().map_or(Value::Null, |c| c.viz.clone()), &e.viz)));
        let put = {
            let set = set.clone();
            move |k: &'static str, v: Value| set("", &|e| {
                if !e.viz.is_object() {
                    e.viz = json!({});
                }
                e.viz[k] = v.clone();
            })
        };
        let split = if kind == "table" && !s.tpl {
            let e = el.get();
            let rows = c.res.rows.len();
            if e.viz["slideRows"].is_object() {
                let set = set.clone();
                Some(button(Kind::Soft, "", "Reset row range").justify_center()
                    .on_press(move || set("", &|e| crate::query::unset(&mut e.viz, "slideRows"))))
            } else {
                let sheet = crate::stage::sheet(&c, e.w, e.h);
                let count = sheet.rows;
                let height = sheet.head + sheet.line * (count + usize::from(!sheet.grid.foot.is_empty())) as f64 + crate::stage::NOTE;
                (count > 0 && rows > count && height <= e.h + 0.01).then(|| {
                    view().gap(p(6.0)).child(about(format!("{} slides, up to {count} rows each.", rows.div_ceil(count))))
                        .child(button(Kind::Soft, "copy", "Split across slides").justify_center()
                            .on_press(move || s.split_table(&e.id, rows, count)))
                })
            }
        } else { None };
        Some(sec("Chart").children(split).child(shapes(s, &c, &kind, put.clone())).children(flags(&c, &kind).into_iter().map(|(name, key, or)| {
            let (on, put) = (if key == "labels" { viz["labels"] != "none" } else { viz[key].as_bool().unwrap_or(or) }, put.clone());
            flag(name, move || on, move |on| put(key, if key == "labels" { if on { "auto" } else { "none" }.into() } else { on.into() }))
        })).when_some(c.res.goal.as_ref().filter(|_| wanted(&viz).is_some()).and_then(|g| g.error.clone()), |v, e| v.child(note("alert", format!("No goal: {e}"), false))))
    }));
    vec![source, looks]
}
/// Grafik yang sama tidak perlu dianggap berubah.
#[derive(Clone)]
struct Same(Rc<Chart>);
impl PartialEq for Same {
    fn eq(&self, o: &Same) -> bool {
        Rc::ptr_eq(&self.0, &o.0)
    }
}
fn shapes(s: Show, c: &Chart, kind: &str, put: impl Fn(&'static str, Value) + Clone + 'static) -> View {
    let mut show: Vec<&'static (&str, &str, &str)> = SHAPES.iter().filter(|x| COMMON.contains(&x.0)).collect();
    show.sort_by_key(|x| COMMON.iter().position(|k| *k == x.0));
    if let Some(x) = SHAPES.iter().find(|x| x.0 == kind && !COMMON.contains(&x.0)) {
        // Jenis yang jarang dipakai ikut tampil selama sedang terpakai.
        show.insert(0, x);
    }
    let one = |on: bool, name: &'static str, no: Option<&'static str>, sign: &str| row().flex_1().h(p(28.0)).justify_center().rounded(p(6.0)).when(on, |v| v.bg(CARD)).text_color(if on { INK } else { INK2 }).opacity(if no.is_some() { 0.36f32 } else { 1.0 }).accessible(true).role(AccessibilityRole::Radio).label(name).tooltip(hint(no.unwrap_or(name))).child(icon(sign, 15.0));
    let rest: Vec<_> = SHAPES.iter().filter(|x| show.iter().all(|y| y.0 != x.0) && blocked(x.0, &c.res).is_none()).collect();
    let go = put.clone();
    row().accessible(true).label("Chart type").gap(p(2.0)).p(p(3.0)).rounded(p(8.0)).bg(WASH).children(show.into_iter().map(move |(k, name, sign)| {
        let (no, put) = (blocked(k, &c.res), put.clone());
        one(*k == kind, name, no, sign).when(no.is_none(), |v| v.cursor_pointer().focusable(true).on_press(move || put("type", (*k).into())))
    }))
        .when(!rest.is_empty(), |v| v.child(one(false, "Other charts", None, "more").cursor_pointer().focusable(true).on_press(move |e: &PressEvent| {
            let rows: Vec<Row> = rest.iter().map(|(k, name, sign)| {
                let go = go.clone();
                item(sign, *name, move || go("type", (*k).into()))
            }).collect();
            s.sh.menu_under(e, 40.0, 28.0, true, rows);
        })))
}
/// Pilihan yang berpengaruh di jenis grafik ini: namanya, kuncinya, dan nilai bawaannya.
fn flags(c: &Chart, kind: &str) -> Vec<(&'static str, &'static str, bool)> {
    let is = |l: &[&str]| l.contains(&kind);
    let mut out = Vec::new();
    if kind == "bar" && c.pick.by.is_none() && c.pick.ys.len() == 1 || kind == "heat" {
        out.push(("Highlight the peak", "spot", true));
    }
    if is(&["line", "area", "bar", "combo"]) {
        out.extend([("Values", "values", false), ("Scale and lines", "lines", true)]);
    } else if is(&["row", "share", "pie", "waterfall", "heat", "box"]) {
        out.push(("Values", "labels", true));
    }
    if kind == "map" {
        if c.map.as_ref().is_some_and(|m| !m.is_spots()) {
            out.push(("Highlight the peak", "spot", true));
        }
        out.push(("Names", "labels", true));
    }
    if kind == "map" || c.model.as_ref().is_some_and(|m| m.series.len() > 1) {
        out.push(("Legend", "legend", true));
    }
    out
}

// Slidenya

fn slide(s: Show) -> Vec<View> {
    let me = element_ref();
    let at = me;
    let kind = move || {
        let k = s.here.with(|h| h.kind.clone());
        s.dress.with(|d| d.kind(&k).map(|k| k.name.clone())).unwrap_or(if k.is_empty() { "Your own".into() } else { k })
    };
    let kinds = sec("Kind of slide").child(row().element_ref(&me).h(p(36.0)).pl(p(11.0)).pr(p(10.0)).rounded(p(8.0)).border(p(1.0)).border_color(EDGE).bg(CARD).soft().hover(|s| s.border_color(INK3)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Combobox).label("Kind of slide")
        .child(say(move || SharedString::from(kind()), 550, 14.0, 21.0).flex_1().truncate()).child(icon("chevDown", 14.0).text_color(INK3)).on_press(move || picks::kinds(s, &at, false)));
    let fixed = computed(move || !s.dress.with(|d| s.here.with(|h| d.fixed(&crate::deck::Slide { bare: false, ..(**h).clone() }).is_empty())));
    let own = move || match s.dress.with_untracked(|d| d.worn.clone()) {
        crate::deck::Worn::Own(id) => Some(id),
        _ => None,
    };
    vec![kinds, back(s), filters(s), view().child(when(move || fixed.get(), move || sec("From the template")
        .child(flag("Template pictures", move || s.here.with(|h| !h.bare), move |on| s.change_slide("", |x| x.bare = !on)))
        .when(!guest(), |v| v.child(row().child(link("", "Change them in the template", move || if let Some(id) = own() {
            s.sh.go(Page::Template(Some(id)));
        }))))))]
}
/// Latar slide: satu warna, atau gradasi.
pub fn back(s: Show) -> View {
    let now = move || s.here.with(|h| if h.back.is_empty() { "bg".to_string() } else { h.back.clone() });
    let put = move |tag: &str, c: String| s.change_slide(&if tag.is_empty() { String::new() } else { format!("back {tag}") }, |x| x.back = c);
    let two = move || s.here.with(|h| ends(&h.back).1.is_some());
    sec("Background").child(wells(s, now, 0, put)).child(when(two, move || wells(s, now, 1, put))).child(flag("Gradient", two, move |_| put("", flip_blend(&untracked(now)))))
}

fn filters(s: Show) -> View {
    let any = computed(move || (!guest() || s.filters.with(|f| !f.is_empty())) && !s.here.with(|h| crate::deck::cards_of(h).is_empty()));
    let me = element_ref();
    let at = me;
    let lost = move || {
        let here = s.here.get();
        let mut out: Vec<String> = Vec::new();
        for c in crate::deck::cards_of(&here) {
            for f in s.missed(c, &here.picked) {
                let name = s.card(c).map_or(String::new(), |c| c.name.clone());
                out.push(format!("{f} does not change \"{name}\"."));
            }
        }
        out
    };
    let ids = computed(move || if guest() { s.filters.with(|f| f.to_vec()) } else { s.rules.with(|r| r.0.clone()) });
    let chips = move || dynamic(move || ids.get().into_iter().map(move |x| {
        let id = x["id"].as_str().unwrap_or_default().to_string();
        let (a, b, c) = (id.clone(), id.clone(), id);
        let now = computed(move || s.here.with(|h| h.picked.get(&a).cloned()).unwrap_or_default());
        let numeric = x["type"] == "number";
        param(x["name"].as_str().unwrap_or_default().into(), false, now, move |v| told(v, numeric), move |me| ask(s, x.clone(), now.get_untracked(), &me, b.clone()), move || set_filter(s, &c, &Value::Null)).max_w_full()
    }).collect::<Vec<_>>());
    // Slide tanpa data tidak punya apa-apa untuk disaring.
    view().child(when(move || any.get(), move || sec("Filter for this slide").child(row().flex_wrap().gap(p(6.0)).child(chips())
        .when(!guest(), |v| v.child(row().element_ref(&me).h(p(34.0)).px(p(11.0)).gap(p(6.0)).rounded(p(8.0)).border(p(1.0)).border_dashed().border_color(EDGE).text_color(INK2).cursor_pointer().soft().hover(|s| s.border_color(INK3).text_color(INK)).focusable(true).accessible(true).role(AccessibilityRole::Button).label("Add a filter").child(icon("plus", 14.0)).child(say("Filter", 600, 14.0, 21.0)).on_press(move || add(s, &at)))))
        .child(about("Filters every chart and number on this slide."))
        .child(dynamic(move || lost().into_iter().map(|t| note("alert", t, false)).collect::<Vec<_>>()))))
}
pub fn set_filter(s: Show, id: &str, v: &Value) {
    s.change_slide("", |x| put_filter(&mut x.picked, id, v));
}
/// Kolom asal sebuah filter, untuk menawarkan isinya.
pub async fn column(s: Show, x: Value) -> Option<Pick> {
    let plain = |ty: &str| Some(Pick { ty: ty.into(), ..Pick::default() });
    if let Some(f) = crate::guest::field(&x).filter(|_| guest() && x["type"] == "text") {
        return Some(Pick::of(Value::Null, &f));
    }
    let field = match (x["type"].as_str(), x["field"].as_i64()) {
        (Some("text"), Some(f)) => f,
        (Some("date"), _) => return plain("datetime"),
        (Some("number"), _) => return plain("float"),
        _ => return plain("text"),
    };
    let asks: Vec<Value> = untracked(|| s.now.with(|f| f.deck.cards()).into_iter().filter_map(|c| s.card(c)).map(|c| c.ask.clone()).collect());
    for ask in asks {
        _ = s.book_for(&ask).await;
        if let Some(f) = s.books.with_untracked(|b| b.get(&crate::ask::db_of(&ask))?.field(field).map(|(_, f)| Pick::of(Value::Null, f))) {
            return Some(f);
        }
    }
    plain("text")
}
fn ask(s: Show, x: Value, was: Value, me: &ElementRef, id: String) {
    let col = signal(None);
    spawn(async move { col.set(column(s, x).await) });
    s.sh.panel_by(me, 320.0, move || {
        let (was, id) = (was.clone(), id.clone());
        view().child(dynamic(move || match col.get() {
            None => loading().h(p(120.0)),
            Some(c) => {
                let id = id.clone();
                fill(s.sh, c, was.clone(), Rc::new(move |v| {
                    s.sh.shut();
                    set_filter(s, &id, &v);
                }))
            }
        }))
    });
}
/// Buat filter baru: waktu, atau isi salah satu kolom.
fn add(s: Show, me: &ElementRef) {
    let at = *me;
    s.sh.panel_by(me, 320.0, move || {
        let (pick, books) = (signal(false), signal(None));
        s.read_books(books);
        let go = move |mut x: Value| {
            let id = s.now.with_untracked(|f| slug(x["name"].as_str().unwrap_or_default(), &f.deck.params));
            x["id"] = id.as_str().into();
            s.sh.shut();
            join(s, x.clone());
            ask(s, x, Value::Null, &at, id);
        };
        view().child(dynamic(move || {
            if pick.get() {
                return s.books.with(|b| if b.is_empty() { picks::unread(s, books) } else {
                    let cards: Vec<Rc<Card>> = untracked(|| crate::deck::cards_of(&s.here.get()).into_iter().filter_map(|c| s.card(c)).collect());
                    columns(&shared_columns(cards.iter().map(|c| &**c), b), |c| !c.is_time(), move |_, c| {
                        let ty = if c.is_num() && !c.means(&["category", "score"]) { "number" } else { "text" };
                        go(json!({ "name": c.label, "type": ty, "field": c.r["field"] }));
                    }, None)
                });
            }
            view().p(p(5.0)).child(tap("calendar", "Time", None, move || go(json!({ "name": "Time", "type": "date" })))).child(row().h(p(33.0)).px(p(10.0)).gap(p(10.0)).rounded(p(8.0)).cursor_pointer().soft().hover(|s| s.bg(WASH)).focusable(true).accessible(true).role(AccessibilityRole::Menuitem).label("Column value").on_press(move || pick.set(true))
                .child(icon("text", 16.0).text_color(INK3)).child(say("Column value", 550, 13.5, 20.0).flex_1()).child(say("city, category\u{2026}", 500, 12.0, 18.0).text_color(INK3)))
        }))
    });
}
/// Tambahkan filter ke presentasinya, dan sambungkan ke semua kartu yang punya kolomnya.
pub fn join(s: Show, x: Value) {
    let (cards, books) = (s.cards.get_untracked(), s.books.get_untracked());
    s.edit("", |d| {
        let id = x["id"].as_str().unwrap_or_default().to_string();
        for (c, card) in cards.iter().filter_map(|(k, c)| Some((k, c.as_ref()?))) {
            if let Some(m) = books.get(&crate::ask::db_of(&card.ask)).and_then(|b| guess(&x, card, b)) {
                let e = d.maps.entry(c.to_string()).or_insert_with(|| json!({}));
                e[&id] = m;
            }
        }
        d.params.push(x);
    });
}
/// Huruf judul yang bisa dipilih di template.
pub fn heads(own: &[Typeface]) -> Vec<(String, String)> {
    HEADS.iter().map(|h| (h.0.to_string(), face_name(h.0).to_string())).chain(own.iter().map(|f| (Typeface::named(f.face), f.name.clone()))).collect()
}
