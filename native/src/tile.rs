//! Isi satu kotak dashboard: judul bagian, catatan, atau kartu, dan gambar yang menanggapi tetikus.
use crate::app::{Page, Shell};
use crate::ask::paths;
use crate::board::{Bench, Cell, roomy, shoot_one};
use crate::data::{Card, Tile, asked, post};
use crate::drill::{fills, leap, merged};
use crate::edit::title_panel;
use crate::files::card_age;
use crate::format::ago;
use crate::frame::guest;
use crate::look::*;
use crate::maps::Zoom;
use crate::model::{Chart, blocked, is_kpi};
use crate::over::{Row, item, nest};
use crate::plot::{Act, Dot, Find, Hit, Off, Part, draw};
use crate::shot::flat;
use crate::soft::*;
use crate::table::{pivot, table};
use crate::ui::*;
use nsh_core::element::input;
use nsh_core::keymap::OverFocused;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cell::{Cell as Slot, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

/// Jadikan sebuah bagian sebagai pegangan untuk menggeser kotak k, atau mengubah ukurannya.
pub fn grab(b: Bench, k: u32, size: bool, v: View) -> View {
    v.cursor(if size { Cursor::NwseResize } else { Cursor::Grab }).claim_touches(TouchClaim::on_start()).keep_touches(true)
        .on_responder_grant(move |_: &ResponderEvent| if untracked(roomy) {
            b.lift(k, size);
        })
        .on_responder_move(move |e: &ResponderEvent| b.carry(Some((e.gesture.delta.x.0 as f64, e.gesture.delta.y.0 as f64, e.page.y.0 as f64))))
        .on_responder_release(move |_: &ResponderEvent| b.land(true))
        .on_responder_terminate(move |_: &ResponderEvent| b.land(true))
}
/// Tombol di ujung kotak saat menyusun: pindah tab, geser, dan hapus.
fn tools(b: Bench, k: u32) -> View {
    let to = move |e: &PressEvent| {
        let at = b.tab.get_untracked();
        let mut rows = vec![Row::Title("Move to tab".into())];
        rows.extend(b.now.with_untracked(|b| b.tabs.iter().filter(|x| Some(&x.id) != at.as_ref()).cloned().collect::<Vec<_>>()).into_iter().map(|x| {
            let id = x.id.clone();
            item("", x.text, move || crate::edit::to_tab(b, k, &id))
        }));
        b.sh.menu_under(e, 28.0, 28.0, true, rows);
    };
    // Tombol panah berlaku selama pegangannya sedang dipilih, yaitu setelah diklik atau dituju dengan Tab.
    // Kartu yang diubah ukurannya digambar ulang, jadi pegangan barunya dipilih lagi.
    let (on, me) = (signal(false), element_ref());
    effect(move || if b.pick.get() == Some(k) {
        b.pick.set(None);
        b.home().run(|| set_timeout(Duration::from_millis(20), move || me.focus()));
    });
    effect(move || if on.get() {
        for (key, x, y) in [("left", -1, 0), ("right", 1, 0), ("up", 0, -1), ("down", 0, 1)] {
            let how = || KeyOptions { over_focused: OverFocused::Always, repeat: true, ..KeyOptions::default() };
            on_key_with(key, how(), move |_| b.step(k, false, x, y));
            on_key_with(&format!("shift+{key}"), how(), move |_| b.step(k, true, x, y));
        }
    });
    let grip = move || grab(b, k, false, tool("Drag to move. Arrow keys also move it, and Shift with arrow keys resizes it.", 28.0, icon("grip", 14.0)).text_color(INK3)).element_ref(&me).on_focus(move || on.set(true)).on_blur(move || on.set(false));
    row().flex_none().child(when(roomy, grip))
        .child(when(move || b.now.with(|b| b.tabs.len() > 1), move || tool("Move to another tab", 28.0, icon("tabs", 14.0)).on_press(move |e: &PressEvent| to(e))))
        .child(tool("Remove from dashboard", 28.0, icon("x", 14.0)).on_press(move || crate::edit::remove(b, k)))
}

/// Satu kotak: judul bagian, catatan, atau kartu. size: lebar dan tingginya.
pub fn tile(b: Bench, c: Cell, size: Memo<(f64, f64)>, edit: bool) -> AnyElement {
    let (k, t) = (c.k, c.tile);
    let words = move || t.with(|t| t.opts["text"].as_str().unwrap_or_default().to_string());
    let write = move |s: String| b.change_tile(k, |t| t.opts["text"] = s.into());
    match (t.with_untracked(|t| t.kind.clone()).as_str(), edit) {
        ("heading", true) => row().size_full().gap(p(8.0)).pr(p(26.0)).child(rename(words, "Section heading", (700, 17.0, 23.0), write).ml(p(-9.0))).child(grab(b, k, false, view().flex_1().h(p(32.0)))).child(tools(b, k)).into_element(),
        ("heading", _) => row().size_full().child(say(move || SharedString::from(words()), 700, 17.0, 23.0).letter_spacing(p(-0.17)).truncate()).into_element(),
        ("text", true) => frame().child(row().h(p(37.0)).pt(p(9.0)).pl(p(15.0)).pr(p(9.0)).flex_none().child(grab(b, k, false, row().flex_1().h(p(28.0)).child(say("Note", 450, 14.0, 21.0).text_color(INK2)))).child(tools(b, k)))
            .child(view().flex_1().mt(p(6.0)).mx(p(12.0)).mb(p(12.0)).px(p(11.0)).py(p(7.0)).rounded(p(8.0)).border(p(1.0)).border_color(EDGE).bg(CARD).soft().hover(|s| s.border_color(INK3)).focus_within(|s| s.border_color(FOCUS))
                .child(input().multiline(true).flex_1().font_family(SANS).font_weight(FontWeight(450)).text_size(p(14.0)).line_height(p(21.0)).text_color(INK).placeholder("Write a note. You can use **bold**, *italic*, - lists, and [links](https://...).").placeholder_color(move || if dark() { INK3.dark } else { INK3.light }).default_value(untracked(words)).on_change(move |s: &str| write(s.to_string())))).into_element(),
        ("text", _) => frame().child(vertical_scroll().flex_1().child(dynamic(move || view().px(p(16.0)).py(p(14.0)).gap(p(7.0)).children(note(&words()))))).into_element(),
        _ => card(b, c, size, edit),
    }
}

/// Bagian satu baris catatan: tulisannya, tandanya (b, i, c untuk kode, a untuk tautan), dan alamat tautannya.
pub fn marks(line: &str) -> Vec<(char, String, String)> {
    let (mut out, mut plain, mut rest) = (Vec::new(), String::new(), line);
    // Yang di antara dua tanda, dan sisa setelahnya.
    let between = |s: &str, a: &str, z: &str| {
        let inside = s.strip_prefix(a)?;
        let end = inside.find(z).filter(|n| *n > 0)?;
        Some((inside[..end].to_string(), end + a.len() + z.len()))
    };
    while let Some(c) = rest.chars().next() {
        let link = || {
            let (name, n) = between(rest, "[", "]")?;
            let (to, m) = between(&rest[n..], "(", ")")?;
            ((to.starts_with("http://") || to.starts_with("https://")) && !to.contains(char::is_whitespace)).then_some(('a', name, to, n + m))
        };
        let hit = between(rest, "**", "**").map(|(t, n)| ('b', t, String::new(), n)).or_else(|| between(rest, "*", "*").map(|(t, n)| ('i', t, String::new(), n))).or_else(|| between(rest, "`", "`").map(|(t, n)| ('c', t, String::new(), n))).or_else(link);
        match hit {
            Some((kind, t, to, n)) => {
                if !plain.is_empty() {
                    out.push((' ', std::mem::take(&mut plain), String::new()));
                }
                out.push((kind, t, to));
                rest = &rest[n..];
            }
            None => {
                plain.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    if !plain.is_empty() {
        out.push((' ', plain, String::new()));
    }
    out
}
/// Satu baris atau paragraf dengan tandanya.
pub fn marked(t: &str, weight: u16, size: f64) -> Text {
    marks(t).into_iter().fold(say("", weight, size, size * 1.5), |v, (kind, t, to)| v.child(match kind {
        'b' => text(t).font_weight(FontWeight(700)),
        'i' => text(t).italic(),
        'c' => text(t).font_family(MONO).bg(WASH),
        'a' => text(t).text_color(LINK).underline().cursor_pointer().on_press(move || drop(open_url(to.clone()))),
        _ => text(t),
    }))
}
/// Satu isi daftar, dengan bulatan di depannya.
pub fn dotted(t: &str) -> View {
    view().flex_row().items_start().pl(p(5.0)).gap(p(9.0)).child(say("\u{2022}", 450, 14.0, 21.0)).child(marked(t, 450, 14.0).flex_1())
}
/// Catatan sederhana: tebal, miring, kode, tautan, daftar, dan judul kecil.
fn note(words: &str) -> Vec<View> {
    words.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| {
        let head = l.trim_start_matches('#');
        match (head.strip_prefix(' ').filter(|_| (1..=3).contains(&(l.len() - head.len()))), l.strip_prefix("- ").or(l.strip_prefix("* "))) {
            (Some(rest), _) => view().child(marked(rest.trim(), 700, 14.5)),
            (_, Some(rest)) => dotted(rest),
            _ => view().child(marked(l, 450, 14.0)),
        }
    }).collect()
}
fn frame() -> View {
    view().size_full().bg(TILE).border(p(1.0)).border_color(LINE).rounded(p(12.0)).overflow_hidden()
}
fn titled(t: &Tile, card: &Card) -> String {
    t.opts["title"].as_str().filter(|s| !s.is_empty()).unwrap_or(&card.name).to_string()
}

// Filter dashboard hanya masuk ke salinan. Variabel SQL bisa dibawa tanpa mengubah pertanyaan tersimpan.
fn peek_page(card: &Card, body: &Value) -> Page {
    match card.id {
        Some(id) if card.ask["native"].is_object() && body["vars"].as_object().is_some_and(|v| !v.is_empty()) => {
            Page::draft(json!({ "id": id, "vars": body["vars"] }))
        }
        Some(id) => Page::card(id),
        None => Page::query(merged(card, body), card.viz.clone()),
    }
}

fn filtered_copy(card: &Card, body: &Value) -> Option<Page> {
    let filtered = body["filters"].as_array().is_some_and(|f| !f.is_empty()) || !body["unit"].is_null();
    (card.id.is_some() && card.ask["query"].is_object() && filtered).then(|| Page::query(merged(card, body), card.viz.clone()))
}

fn card(b: Bench, c: Cell, size: Memo<(f64, f64)>, edit: bool) -> AnyElement {
    let (sh, k, t, state) = (b.sh, c.k, c.tile, c.state);
    let Some(card) = t.with_untracked(|t| t.card.clone()).map(Rc::new) else { return frame().into_element() };
    let title = {
        let card = card.clone();
        computed(move || t.with(|t| titled(t, &card)))
    };
    let body = move || untracked(|| t.with(|t| b.params.with(|p| b.picked.with(|m| asked(t, p, m).0))));
    let open = {
        let card = card.clone();
        move || sh.hop(peek_page(&card, &body()))
    };
    // Kartu yang diatur membuka dashboard lain langsung pindah ke sana, tanpa menu.
    let goal = computed(move || {
        let to = t.with(|t| t.opts["jump"]["board"].as_i64())?;
        sh.library.with(|l| match l {
            None => Some((to, "the linked dashboard".to_string())),
            Some(l) => l.iter().find(|x| x.kind == "board" && x.id == to && x.trashed_at.is_none()).map(|x| (to, x.name.clone())),
        })
    });
    let go: Rc<dyn Fn(&Dot, Option<&[Value]>)> = Rc::new(move |dot, row| {
        let jump = t.with_untracked(|t| t.opts["jump"].clone());
        if let (Some(to), Some(chart)) = (jump["board"].as_i64(), state.with_untracked(|s| s.chart.clone())) {
            let from = b.params.with_untracked(|p| b.picked.with_untracked(|m| leap(&jump, dot, row, &chart.res, p, m)));
            sh.go(Page::Board(to, Rc::new(from)));
        }
    });
    let click: Click = {
        let (card, go) = (card.clone(), go.clone());
        Rc::new(move |dot, row, (x, y)| {
            if goal.with_untracked(Option::is_some) {
                return go(dot, row);
            }
            let Some(chart) = state.with_untracked(|s| s.chart.clone()) else { return };
            let (res, ask) = (&chart.res, merged(&card, &body()));
            let mut rows = paths(sh, ask, &chart, dot, (x, y));
            if rows.is_empty() || dot.dims.is_empty() && row.is_none() {
                return;
            }
            // Titik yang diklik bisa langsung jadi saringan seluruh dashboard.
            let all = b.params.with_untracked(|p| t.with_untracked(|t| fills(p, &t.opts["maps"], res, dot)));
            let mut own: Vec<Row> = all.into_iter().map(|(id, name, v)| item("filter", format!("Filter dashboard: {name}"), move || b.picked.update(|m| _ = m.insert(id.clone(), v.clone())))).collect();
            if !own.is_empty() {
                own.push(Row::Line);
                rows.splice(1..1, own);
            }
            sh.pop(x, y, false, rows);
        })
    };
    // Tabel hasil SQL atau baris mentah tidak punya kelompok yang bisa ditelusuri.
    let query = &card.ask["query"];
    let some = |k: &str| query[k].as_array().is_some_and(|a| !a.is_empty());
    let (drills, groups) = (!edit && !guest() && query.is_object(), !edit && !guest() && (some("aggs") || some("groups")));
    let leaps = move || !edit && goal.with(Option::is_some);
    let menu: Rc<dyn Fn(&PressEvent, bool)> = {
        let (card, open, go, own) = (card.clone(), open.clone(), go.clone(), c.clone());
        Rc::new(move |e, kpi| {
            let mut rows = state.with_untracked(|s| s.chart.as_ref().map_or(Vec::new(), |c| sh.age_menu(&c.res.copies)));
            if let (true, Some((_, name))) = (kpi, goal.get_untracked()) {
                let go = go.clone();
                rows.push(item("board", format!("Open \u{201c}{name}\u{201d}"), move || go(&Dot::default(), None)));
            }
            rows.push(item("expand", if card.id.is_none() || b.id.is_none() { "Open as peek" } else { "Open peek" }, open.clone()));
            let mut all = body();
            if let Some(copy) = filtered_copy(&card, &all) {
                rows.push(item("filter", "Open filtered copy", move || sh.hop(copy.clone())));
            }
            if !card.trashed && state.with_untracked(|s| s.chart.is_some()) {
                let c = own.clone();
                rows.push(item("image", "Copy as image", move || shoot_one(b, &c, title.get_untracked(), size.get_untracked())));
            }
            all["name"] = title.get_untracked().into();
            rows.push(nest("download", "Download all rows", "", downloads(sh, all)));
            if card.ask["query"].is_object() {
                let ask = merged(&card, &body());
                rows.push(item("sql", "View SQL", move || {
                    let ask = ask.clone();
                    spawn(async move {
                        match post::<Value>("/api/sql", json!({ "ask": ask })).await {
                            Ok(v) => sh.sql("SQL that runs", v["sql"].as_str().unwrap_or_default().into()),
                            Err(e) => sh.failed(&e),
                        }
                    });
                }));
            }
            sh.menu_under(e, 28.0, 28.0, true, rows);
        })
    };
    let info = card.description.clone().unwrap_or_default();
    let (look, room) = (signal(false), signal(None::<ElementRef>));
    // Hasil yang tidak bisa diperbarui: kapan dihitung, alasannya, dan tombol untuk mencoba lagi.
    let aged = {
        let c = c.clone();
        move |tiny: bool| {
            let (at, e) = state.with(|s| s.at.clone().zip(s.error.clone().filter(|_| !s.busy && s.chart.is_some())))?;
            let (me, c, when) = (element_ref(), c.clone(), crate::format::when(&at));
            Some(row().element_ref(&me).h(p(24.0)).px(p(6.0)).gap(p(4.0)).flex_none().rounded(p(6.0)).text_color(WARN).cursor_pointer().soft().hover(|s| s.bg(WASH)).focusable(true).accessible(true).role(AccessibilityRole::Button).label("Could not update")
                .on_press(move || {
                    let (c, e, when) = (c.clone(), e.clone(), when.clone());
                    sh.panel_by(&me, 300.0, move || {
                        let c = c.clone();
                        view().px(p(14.0)).pt(p(12.0)).pb(p(4.0)).child(say(format!("These results are from {when}. Tilik could not update them."), 450, 14.0, 21.0)).child(problem(&e, Some(Box::new(move || {
                            sh.shut();
                            c.again(&b);
                        }))))
                    });
                })
                .child(icon("alert", 14.0)).when(!tiny, |v| v.child(say(ago(&at), 500, 12.0, 18.0).whitespace_nowrap())))
        }
    };
    let bar = {
        let open = open.clone();
        move |w: Option<f64>, tiny: bool| {
            let missed = state.with(|s| s.missed.join(", "));
            let aim = state.with(|s| s.chart.as_ref().and_then(|c| c.res.goal.as_ref()?.error.clone())).unwrap_or_default();
            let kpi = w.is_none();
            let (menu, open) = (menu.clone(), open.clone());
            let more = move |e: &PressEvent| menu(e, kpi);
            let to = goal.get().filter(|_| !kpi && !edit).map(|g| g.1);
            let name = title.get();
            let name = if tiny { say(name, 650, 12.5, 14.0).number_of_lines(2u32) } else { say(name, 650, 14.0, if kpi { 22.0 } else { 21.0 }).truncate() }.flex_shrink(1.0);
            // Di kartu angka, tombolnya baru mengambil tempat saat kartunya ditunjuk.
            let seen = move || look.get();
            let line = row().flex_grow(1.0).flex_shrink(1.0).min_w(p(0.0)).gap(p(if kpi { 6.0 } else { 7.0 })).when_some(w, |v, w| v.max_w(p(w)));
            let about = |v: View| v.when(!info.is_empty(), |v| v.child(view().text_color(INK3).tooltip(hint(&info)).child(icon("info", 14.0))))
                .when(!missed.is_empty(), |v| v.child(view().text_color(WARN).tooltip(hint(&format!("Not affected by: {missed}"))).child(icon("eyeOff", 14.0))))
                .when(!aim.is_empty(), |v| v.child(view().accessible(true).label(format!("No goal: {aim}")).text_color(WARN).tooltip(hint(&format!("No goal: {aim}"))).child(icon("target", 14.0))));
            if edit {
                let me = element_ref();
                let pen = tool("Title and click", 28.0, icon("pencil", 14.0)).element_ref(&me).on_press(move || title_panel(b, k, &me));
                return line.child(grab(b, k, false, about(row().flex_1().min_w(p(0.0)).h(p(28.0)).gap(p(7.0)).child(name)))).child(row().flex_none().child(pen).child(tools(b, k)));
            }
            // Tombolnya mendorong judul kartu angka, jadi keduanya meluncur bersama.
            let spot = element_ref();
            if kpi {
                room.set(Some(spot));
            }
            let tight = tiny || kpi && size.with(|s| s.0 <= 380.0);
            if guest() {
                return about(line.child(name)).child(view().flex_grow(1.0)).children(aged(tight));
            }
            about(line.child(name.cursor_pointer().soft().hover(|s| s.text_color(LINK)).on_press(open)))
                .when_some(to, |v, to| v.child(view().soft().opacity(move || if seen() { 1.0f32 } else { 0.0 }).text_color(INK3).tooltip(hint(&format!("Click a value to open \u{201c}{to}\u{201d}"))).child(icon("link", 14.0))))
                .child(view().flex_grow(1.0)).children(aged(tight).or_else(|| card_age(sh, &state.with(|s| s.chart.as_ref().map(|c| c.res.copies.clone()))?, tight)))
                .child(view().element_ref(&spot).soft().w(move || p(if kpi && !seen() { 0.0 } else { 28.0 })).ml(p(if kpi { -4.0 } else { 0.0 })).h(p(28.0)).flex_none().overflow_hidden().opacity(move || if seen() { 1.0f32 } else { 0.0f32 }).focus_within(|s| s.w(p(28.0)).opacity(1.0)).child(tool("More", 28.0, icon("more", 16.0)).on_press(move |e: &PressEvent| more(e))))
        }
    };
    let hover = Hover::new(sh, c.seen);
    let point = move |on: bool| {
        if let Some(r) = room.get_untracked() {
            nudge(&r);
        }
        look.set(on);
    };
    let (full, m) = (Slot::new(state.with_untracked(|s| s.chart.is_some())), motion());
    frame().on_mouse_enter(move |_: &MouseEvent| point(true)).on_mouse_leave(move |_: &MouseEvent| point(false)).child(dynamic(move || {
        let s = state.get();
        // Isi yang baru datang memudar masuk. Isi yang hanya diperbarui langsung berganti.
        if s.chart.is_some() && !full.replace(s.chart.is_some()) {
            let _ = m.entering(FADE.spec());
        }
        let (w, h) = size.get();
        let jumps = leaps();
        hover.click.set(Some(click.clone()).filter(|_| jumps || drills));
        let tiny = w <= 210.0;
        let kpi = s.chart.as_ref().filter(|c| !card.trashed && is_kpi(&c.opts.kind) && !c.res.rows.is_empty()).cloned();
        if let Some(c) = kpi {
            let go = go.clone();
            return figure(c, (w, h), tiny, edit, hover, &bar, jumps.then(|| Rc::new(move || go(&Dot::default(), None)) as Rc<dyn Fn()>)).bind_motion(&m);
        }
        let flat = !card.trashed && s.chart.as_deref().is_some_and(flat);
        let body = match (&s.chart, &s.error) {
            _ if card.trashed && guest() => empty("", "This card was removed", ""),
            _ if card.trashed => empty("", "This peek is in the trash", "").child(button(Kind::Bare, "", "Open trash").on_press(move || sh.go(Page::Trash))),
            (None, Some(e)) => empty("", "This card could not be loaded", &e.message).p(p(10.0)),
            (None, None) => loading(),
            // Tabel memakai seluruh lebar kartunya.
            (Some(c), _) if flat => if c.opts.kind == "table" { table(sh, c, w - 2.0, h - 45.0, Some(click.clone()).filter(|_| jumps || groups), None, hover.seen) } else { pivot(sh, c, w - 2.0, h - 45.0, Some(click.clone()).filter(|_| jumps || drills), hover.seen) },
            (Some(c), _) => plotted(c, w - 32.0, h - 56.0, hover),
        };
        view().size_full()
            .child(row().h(p(37.0)).pt(p(9.0)).pl(p(15.0)).pr(p(9.0)).flex_none().child(bar(Some(w - 26.0), tiny)))
            .child(view().flex_1().pt(p(if flat { 6.0 } else { 4.0 })).pl(p(if flat { 0.0 } else { 15.0 })).bind_motion(&m).child(body))
    })).into_element()
}

/// Pilihan bentuk berkas untuk semua baris sebuah hasil.
pub fn downloads(sh: Shell, ask: Value) -> Vec<Row> {
    [("sheet", "xlsx", "Excel (.xlsx)"), ("text", "csv", "CSV"), ("json", "json", "JSON")].into_iter().map(|(sign, format, name)| {
        let mut ask = ask.clone();
        ask["format"] = format.into();
        item(sign, name, move || save(sh, ask.clone()))
    }).collect()
}
/// Simpan semua barisnya ke folder Downloads.
pub fn save(sh: Shell, ask: Value) {
    spawn(async move {
        match post::<Value>("/api/export/save", ask).await {
            Ok(v) => done(sh, "", &v),
            Err(e) => sh.failed(&e),
        }
    });
}

/// Beri tahu di mana berkasnya tersimpan. why: kalimat pembukanya.
pub fn done(sh: Shell, why: &str, v: &Value) {
    let (text, id) = (format!("{why}Saved to {}: {}", v["folder"].as_str().unwrap_or("Downloads"), v["name"].as_str().unwrap_or_default()), v["id"].clone());
    sh.toast(text, false, Some(("Show in folder", Rc::new(move || {
        let id = id.clone();
        spawn(async move {
            if let Err(e) = post::<Value>("/api/export/reveal", json!({ "id": id })).await {
                sh.failed(&e);
            }
        });
    }))));
}

/// Yang diklik, baris tabelnya kalau ada, dan letaknya di jendela.
pub type Click = Rc<dyn Fn(&Dot, Option<&[Value]>, (f64, f64))>;
/// Yang diatur langsung di atas sebuah hasil. Dipisah dari tampilannya, supaya gambar yang disalin sama dengan yang terlihat.
#[derive(Clone, Copy)]
pub struct Seen {
    /// Deret yang disembunyikan.
    pub off: Signal<Rc<Off>>,
    /// Urutan tabel yang diklik di judul kolomnya.
    pub sort: Signal<Option<(usize, bool)>>,
    /// Sejauh apa isinya digulir: ke kanan dan ke bawah.
    pub at: Signal<(f64, f64)>,
    /// Perbesaran petanya, kalau sudah diubah.
    pub zoom: Signal<Option<Zoom>>,
}
impl Seen {
    pub fn new() -> Seen {
        Seen { off: signal(Rc::new(Off::new())), sort: signal(None), at: signal((0.0, 0.0)), zoom: signal(None) }
    }
}
/// Apa yang sedang ditunjuk di satu kartu.
#[derive(Clone, Copy)]
pub struct Hover {
    sh: Shell,
    pub act: Signal<Option<Act>>,
    pub seen: Seen,
    pub click: Signal<Option<Click>>,
    /// Halamannya tidak bisa digulir, jadi roda tetikus boleh memperbesar peta.
    pub wheel: bool,
}
impl Hover {
    pub fn new(sh: Shell, seen: Seen) -> Hover {
        Hover { sh, act: signal(None), seen, click: signal_with(None, SignalEquals::Never), wheel: false }
    }
    fn over(&self, find: Option<Find>, e: &MouseEvent) {
        let hit = find.as_ref().and_then(|f| f(e.position.x.0 as f64, e.position.y.0 as f64));
        let (x, y) = (e.page_position.x.0 as f64, e.page_position.y.0 as f64);
        self.act.set(hit.as_ref().map(|h| h.act));
        self.sh.hint.set(hit.and_then(|h: Hit| h.tip).map(|t| Hint { x, y, tip: Rc::new(t) }));
    }
    fn leave(&self) {
        self.act.set(None);
        self.sh.hint.set(None);
    }
    fn press(&self, find: Option<Find>, e: &PressEvent) {
        let Some(hit) = find.as_ref().and_then(|f| f(e.position.x.0 as f64, e.position.y.0 as f64)) else { return };
        if let (Some(dot), Some(click)) = (&hit.dot, self.click.get_untracked()) {
            self.leave();
            click(dot, None, (e.page_position.x.0 as f64, e.page_position.y.0 as f64 + 4.0));
        }
        if let Some(key) = hit.toggle {
            self.seen.off.update(|o| {
                let mut next: HashSet<String> = (**o).clone();
                if !next.remove(&key) {
                    next.insert(key);
                }
                *o = Rc::new(next);
            });
        }
    }
    /// Gambar yang menanggapi tetikus.
    pub fn area(self, find: Option<Find>, w: f64, h: f64, paint: impl Fn(bool) -> Painter + 'static) -> View {
        let b = self;
        b.sheet(move || find.clone(), move |f, e| b.press(f, e), w, h, paint)
    }
    /// Sama, tapi letak isinya bisa berubah selama elemennya masih sama.
    fn sheet(self, find: impl Fn() -> Option<Find> + 'static, press: impl Fn(Option<Find>, &PressEvent) + 'static, w: f64, h: f64, paint: impl Fn(bool) -> Painter + 'static) -> View {
        let (a, b) = (Rc::new(find), self);
        let c = a.clone();
        view().w(p(w)).h(p(h)).flex_none().on_mouse_move(move |e: &MouseEvent| b.over(a(), e)).on_mouse_leave(move |_: &MouseEvent| b.leave()).on_press(move |e: &PressEvent| press(c(), e))
            .child(canvas(move || paint(dark())).w(p(w)).h(p(h)).pointer_events(PointerEvents::None))
    }
}

/// Peta yang bisa digeser dan diperbesar. i: letaknya di antara bagian grafiknya.
fn roam(sheet: Rc<Sheet>, i: usize, w: f64, h: f64, on: Hover) -> View {
    let zoom = on.seen.zoom;
    let now = { let sheet = sheet.clone(); move || sheet.at(on.act.get_untracked(), zoom.get_untracked()) };
    let pan = { let now = now.clone(); move || now().get(i).and_then(|p| p.pan) };
    // Setelah digeser, tetikus yang dilepas bukan klik.
    let (moved, from, near) = (Rc::new(Slot::new(false)), Rc::new(Slot::new(None)), signal(false));
    let was = moved.clone();
    let area = on.sheet(move || now().get(i).and_then(|p| p.find.clone()), move |f, e| if !was.replace(false) { on.press(f, e) }, w, h, move |dark| sheet.at(on.act.get(), zoom.get()).get(i).map_or(Painter::new(), |p| p.sketch.painter(dark)));
    let (grant, moves, wheel, grow) = (pan.clone(), pan.clone(), pan.clone(), pan.clone());
    let (m1, m2, f1) = (moved.clone(), moved, from.clone());
    let area = area
        // Di layar sentuh yang sempit, geseran jari baru dipakai petanya setelah diperbesar. Sebelum itu halamannya yang bergulir.
        .claim_touches(TouchClaim::on_start().ask(move |r: &ClaimRequest| if untracked(roomy) || zoom.with_untracked(Option::is_some) { r.claim() })).keep_touches(true)
        .on_responder_grant(move |_: &ResponderEvent| {
            m1.set(false);
            // Tablet cukup lebar untuk menggeser, tapi juga tidak punya tetikus.
            near.set(true);
            f1.set(grant().map(|p| p.now));
        })
        .on_responder_move(move |e: &ResponderEvent| {
            let (dx, dy) = (e.gesture.delta.x.0 as f64, e.gesture.delta.y.0 as f64);
            if m2.get() || dx.hypot(dy) > 4.0 {
                m2.set(true);
                on.leave();
                if let (Some(p), Some(from)) = (moves(), from.get()) {
                    zoom.set(Some(p.drag(from, dx, dy)));
                }
            }
        })
        .when(on.wheel, |v| v.on_wheel(move |e: &WheelEvent| if let Some(pan) = wheel() {
            let by = (-e.delta.points(p(34.0)).y.0 as f64 / 240.0).clamp(-0.7, 0.7).exp();
            on.leave();
            zoom.set(Some(pan.grow_at(by, (e.position.x.0 as f64, e.position.y.0 as f64))));
        }));
    let step = move |name: &'static str, sign: &str, by: f64| {
        let (a, b) = (grow.clone(), grow.clone());
        tool(name, 28.0, icon(sign, 14.0)).opacity(move || {
            zoom.get();
            if a().is_some_and(|p| p.can(by)) { 1.0f32 } else { 0.36 }
        }).on_press(move || if let Some(p) = b().filter(|p| p.can(by)) {
            on.leave();
            zoom.set(Some(p.grow(by)));
        })
    };
    // Di layar yang sempit biasanya tidak ada tetikus yang memunculkannya.
    let seen = move || near.get() || zoom.with(Option::is_some) || !roomy();
    view().size_full().on_mouse_enter(move |_: &MouseEvent| near.set(true)).on_mouse_leave(move |_: &MouseEvent| near.set(false)).child(area)
        .when(w >= 240.0 && h >= 130.0, |v| v.child(view().absolute().right(p(0.0)).top(p(0.0)).rounded(p(8.0)).bg(CARD).border(p(1.0)).border_color(LINE).soft().opacity(move || if seen() { 1.0f32 } else { 0.0 }).pointer_events(move || if seen() { PointerEvents::Auto } else { PointerEvents::None }).focus_within(|s| s.opacity(1.0))
            .child(step("Zoom in", "plus", 1.6)).child(step("Zoom out", "minus", 1.0 / 1.6))
            .child(when(move || zoom.with(Option::is_some), move || tool("Back to the first view", 28.0, icon("undo", 14.0)).on_press(move || {
                on.leave();
                zoom.set(None);
            })))))
}

/// Gambar terakhir satu kartu. Dihitung sekali untuk semua bagiannya setiap kali yang ditunjuk berganti.
struct Sheet {
    chart: Rc<Chart>,
    w: f64,
    h: f64,
    off: Rc<Off>,
    last: RefCell<Option<(Pointed, Rc<Vec<Part>>)>>,
}
type Pointed = (Option<Act>, Option<Zoom>);
impl Sheet {
    fn at(&self, act: Option<Act>, zoom: Option<Zoom>) -> Rc<Vec<Part>> {
        let mut last = self.last.borrow_mut();
        match &*last {
            Some((a, parts)) if *a == (act, zoom) => parts.clone(),
            _ => {
                let parts = Rc::new(draw(&self.chart, self.w, self.h, act, &self.off, zoom));
                *last = Some(((act, zoom), parts.clone()));
                parts
            }
        }
    }
}

pub fn plotted(c: &Rc<Chart>, w: f64, h: f64, on: Hover) -> View {
    let kind = c.opts.kind.clone();
    if c.res.rows.is_empty() && kind != "table" {
        return empty("filter", "No data", "");
    }
    if let Some(why) = blocked(&kind, &c.res) {
        return empty("", "This chart can't be drawn", why);
    }
    let chart = c.clone();
    view().w(p(w)).h(p(h)).child(dynamic(move || {
        let sheet = Rc::new(Sheet { chart: chart.clone(), w, h, off: on.seen.off.get(), last: RefCell::default() });
        let (parts, zoom) = (sheet.at(None, None), on.seen.zoom);
        on.seen.at.set((0.0, 0.0));
        parts.iter().enumerate().map(|(i, part)| {
            let sheet = sheet.clone();
            let tall = part.tall.max(part.h);
            let spot = view().absolute().left(p(0.0)).top(p(part.y)).w(p(w)).h(p(part.h));
            if part.pan.is_some() {
                return spot.child(roam(sheet, i, w, tall, on));
            }
            let area = on.area(part.find.clone(), w, tall, move |dark| sheet.at(on.act.get(), zoom.get()).get(i).map_or(Painter::new(), |p| p.sketch.painter(dark)));
            if tall > part.h + 0.5 { spot.child(vertical_scroll().size_full().on_scroll(move |e: &ScrollEvent| {
                on.seen.at.set((0.0, e.offset.y.0 as f64));
                on.leave();
            }).child(area)) } else { spot.child(area) }
        }).collect::<Vec<View>>()
    }))
}

/// Kartu yang isinya satu angka. Ikon dan garis kecilnya sejajar dengan judul.
fn figure(c: Rc<Chart>, (w, h): (f64, f64), tiny: bool, edit: bool, on: Hover, bar: &impl Fn(Option<f64>, bool) -> View, go: Option<Rc<dyn Fn()>>) -> View {
    let (iw, ih) = (w - 32.0, h - 30.0);
    let k = crate::kpi::draw(&c, iw, ih, None);
    let (box_, gap) = (if k.low || iw <= 210.0 { 28.0 } else { 32.0 }, if iw <= 210.0 { 8.0 } else { 10.0 });
    let find = k.find.clone();
    let moves = find.is_some();
    let chart = c.clone();
    let area = on.area(find, iw, ih, move |dark| {
        let act = if moves { on.act.get() } else { None };
        crate::kpi::draw(&chart, iw, ih, act).sketch.painter(dark)
    });
    let mark = iw > 180.0;
    let spark = k.spark.filter(|_| iw > 210.0 && !edit);
    view().size_full().when_some(go, |v, go| v.cursor_pointer().on_press(move || go()))
        .child(view().absolute().left(p(15.0)).top(p(15.0)).child(area))
        .child(row().absolute().left(p(15.0)).top(p(15.0)).w(p(iw)).h(p(if k.low { 28.0 } else { 32.0 })).gap(p(gap))
            .when(mark, |v| v.child(row().w(p(box_)).h(p(box_)).flex_none().justify_center().rounded(p(8.0)).bg(NOOK).child(icon(&k.icon, 17.0))))
            .child(bar(None, tiny))
            .when_some(spark, |v, s| v.child(view().w(p(93.0)).min_w(p(40.0)).h(p(32.0)).flex_shrink(10000.0).overflow_hidden().child(canvas(move || s.painter(dark())).absolute().right(p(0.0)).top(p(0.0)).w(p(93.0)).h(p(32.0))))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashboard_filters_only_go_into_the_copy() {
        let mut card = Card {
            id: Some(7),
            ask: json!({ "query": { "groups": [{ "bucket": "month" }] } }),
            viz: json!({ "type": "bar" }),
            ..Card::default()
        };
        let city = json!({ "col": { "field": 3 }, "op": "=", "args": ["Bali"] });
        let body = json!({ "filters": [city] });
        assert_eq!(peek_page(&card, &body), Page::card(7));
        let copy = Page::query(json!({ "query": { "groups": [{ "bucket": "month" }], "filters": [city] } }), card.viz.clone());
        assert_eq!(filtered_copy(&card, &body), Some(copy.clone()));
        let unit = json!({ "unit": "week" });
        assert_eq!(peek_page(&card, &unit), Page::card(7));
        assert_eq!(filtered_copy(&card, &unit), Some(Page::query(json!({ "query": { "groups": [{ "bucket": "week" }] } }), card.viz.clone())));
        assert!(filtered_copy(&card, &json!({ "filters": [] })).is_none());

        card.id = None;
        assert_eq!(peek_page(&card, &body), copy);
        assert!(filtered_copy(&card, &body).is_none());
    }

    #[test]
    fn sql_peeks_keep_their_id_and_dashboard_variables() {
        let card = Card { id: Some(7), ask: json!({ "native": {} }), ..Card::default() };
        let body = json!({ "vars": { "city": "Bali" } });
        assert_eq!(peek_page(&card, &body), Page::draft(json!({ "id": 7, "vars": { "city": "Bali" } })));
        assert!(filtered_copy(&card, &body).is_none());
    }

    #[test]
    fn notes_understand_a_few_marks() {
        let s = |t: &str| marks(t).into_iter().map(|(k, t, to)| format!("{k}{t}{to}")).collect::<Vec<_>>();
        assert_eq!(s("a **b** c"), [" a ", "bb", "  c"]);
        assert_eq!(s("*x* and `y`"), ["ix", "  and ", "cy"]);
        assert_eq!(s("[Tilik](https://a.co/x)!"), ["aTilikhttps://a.co/x", " !"]);
        // Tanda yang tidak ditutup, dan tautan selain web, ditulis apa adanya.
        assert_eq!(s("2 * 3 [a](file:///x)"), [" 2 * 3 [a](file:///x)"]);
    }
}
