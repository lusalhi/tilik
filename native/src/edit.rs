//! Alat untuk menyusun dashboard: tab, kotak baru, pengaturan filter, dan tautan ke dashboard lain.
use crate::app::{Page, Shell};
use crate::board::{Bench, UNITS, key, value_chip};
use crate::data::{Board, Card, Tile, filled, get};
use crate::grid::{room, settle};
use crate::home::sign;
use crate::hunt::{Entry, Section, columns, hunt, link, tap};
use crate::look::*;
use crate::model::is_kpi;
use crate::over::{Go, Row, away, item, risky, select};
use crate::query::{Group, Pick, columns_of, ref_label, unset};
use crate::saves::flush;
use crate::soft::*;
use crate::tabs::{Tab, next};
use crate::ui::*;
use crate::wire::{carry, guess, kin, like, same_from, sources, unlink};
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cell::Cell;
use std::rc::Rc;
use nsh_core::time::Instant;
use std::time::Duration;

// Kotak

/// Taruh kotak baru di tempat kosong pertama di tab yang terbuka.
fn add(b: Bench, t: Tile, w: i32, h: i32) {
    let (k, at) = (key(), b.tab.get_untracked());
    let books = b.books.get_untracked();
    b.change(|d| {
        // Tabnya bisa saja sudah dihapus selama kartunya dimuat.
        let tab = d.tabs.iter().find(|x| Some(&x.id) == at.as_ref()).or(d.tabs.first()).map(|x| x.id.clone());
        let near: Vec<Tile> = d.tiles.iter().filter(|x| x.tab == tab).cloned().collect();
        let (x, y) = room(&near, w, h);
        let mut t = Tile { k, x, y, w, h, tab, ..t };
        if let Some((c, s)) = t.card.as_ref().and_then(|c| Some((c, books.get(&crate::ask::db_of(&c.ask))?))) {
            let maps: serde_json::Map<String, Value> = d.params.iter().filter_map(|p| Some((p["id"].as_str()?.to_string(), guess(p, c, s)?))).collect();
            if !maps.is_empty() {
                t.opts["maps"] = maps.into();
            }
        }
        d.tiles.push(t);
    });
    b.show_tile(k);
}
fn add_card(b: Bench, id: i64) {
    spawn_in(b, async move {
        let got = async {
            let c: Card = get(format!("/api/cards/{id}")).await?;
            b.book_for(&c.ask).await?;
            Ok(c)
        }.await;
        match got {
            Ok(c) => {
                let (w, h) = if is_kpi(c.viz["type"].as_str().unwrap_or_default()) { (6, 4) } else { (12, 8) };
                add(b, Tile { kind: "card".into(), card_id: Some(id), opts: json!({}), card: Some(c), ..Tile::default() }, w, h);
            }
            Err(e) => b.sh.failed(&e),
        }
    });
}
/// Pekerjaan yang berhenti kalau halamannya ditinggalkan, tapi tidak kalau kotak melayangnya ditutup.
fn spawn_in(b: Bench, f: impl Future<Output = ()> + 'static) {
    b.home().run(|| _ = spawn(f));
}
/// Keluarkan satu kotak dari tabnya, lalu rapikan yang tersisa di sana.
fn close_gap(d: &mut Board, tab: &Option<String>, k: u32) {
    let mut left: Vec<Tile> = d.tiles.iter().filter(|t| t.tab == *tab && t.k != k).cloned().collect();
    settle(&mut left, None);
    for t in &mut d.tiles {
        if let Some(n) = left.iter().find(|n| n.k == t.k) {
            (t.x, t.y) = (n.x, n.y);
        }
    }
}
pub fn remove(b: Bench, k: u32) {
    glide();
    b.change(|d| {
        let Some(tab) = d.tiles.iter().find(|t| t.k == k).map(|t| t.tab.clone()) else { return };
        d.tiles.retain(|t| t.k != k);
        close_gap(d, &tab, k);
    });
}
pub fn to_tab(b: Bench, k: u32, to: &str) {
    glide();
    b.change(|d| {
        let Some(i) = d.tiles.iter().position(|t| t.k == k) else { return };
        let was = d.tiles[i].tab.clone();
        let there: Vec<Tile> = d.tiles.iter().filter(|t| t.tab.as_deref() == Some(to)).cloned().collect();
        let (x, y) = room(&there, d.tiles[i].w, d.tiles[i].h);
        let t = &mut d.tiles[i];
        (t.x, t.y, t.tab) = (x, y, Some(to.to_string()));
        close_gap(d, &was, k);
    });
    let (id, name) = (to.to_string(), b.now.with_untracked(|b| b.tabs.iter().find(|x| x.id == to).map_or(String::new(), |x| x.text.clone())));
    b.sh.toast(format!("Moved to \"{name}\"."), false, Some(("Open tab", Rc::new(move || b.tab.set(Some(id.clone()))))));
}

/// Deretan tombol untuk menambah isi.
pub fn toolbar(b: Bench) -> View {
    let none = computed(move || b.now.with(|b| b.tiles.iter().all(|t| t.kind != "card")));
    let (pick, field_) = (element_ref(), element_ref());
    let word = |kind: &str, opts: Value| Tile { kind: kind.into(), opts, ..Tile::default() };
    row().flex_wrap().gap(p(8.0)).px(p(10.0)).py(p(8.0)).mb(p(12.0)).rounded(p(12.0)).bg(WASH)
        .child(small("plus", "Card").element_ref(&pick).on_press(move || b.sh.panel_by(&pick, 340.0, move || cards(b))))
        .child(small("heading", "Heading").on_press(move || add(b, word("heading", json!({ "text": "Section heading" })), 24, 1)))
        .child(small("text", "Text").on_press(move || add(b, word("text", json!({ "text": "" })), 8, 4)))
        .child(wait(small("filter", "Filter"), move || !none.get()).element_ref(&field_).on_press(move || if !none.get_untracked() {
            b.sh.panel_by(&field_, 320.0, move || new_param(b));
        }))
        .child(small("tabs", "Tab").on_press(move || add_tab(b)))
        .child(when(crate::board::roomy, || say("Drag a card's title to move it, or its corner to resize it.", 450, 13.0, 19.5).ml(p(4.0))))
}
/// Pertanyaan tersimpan yang bisa ditaruh di dashboard.
fn cards(b: Bench) -> View {
    saved(b.sh, None, Some(tap("plus", "Create a new peek", None, move || b.sh.go(Page::query(Value::Null, Value::Null)))), move |id| add_card(b, id))
}
/// Pilih satu pertanyaan tersimpan. but: yang tidak ikut ditawarkan.
pub fn saved(sh: Shell, but: Option<i64>, foot: Option<View>, go: impl Fn(i64) + Clone + 'static) -> View {
    let lib = sh.library.get_untracked().unwrap_or_default();
    let folder = |id: Option<i64>| lib.iter().find(|x| x.kind == "folder" && Some(x.id) == id).map_or(String::new(), |f| f.name.clone());
    let items = lib.iter().filter(|x| x.kind == "card" && x.trashed_at.is_none() && Some(x.id) != but).map(|x| {
        let (id, go) = (x.id, go.clone());
        Entry { sub: folder(x.folder_id), ..Entry::new(sign(x), x.name.clone(), move || {
            sh.shut();
            go(id);
        }) }
    }).collect::<Vec<_>>();
    let none = if !lib.iter().any(|x| x.kind == "card" && x.trashed_at.is_none()) { "No saved peeks yet." } else { "No matching peeks." };
    hunt(vec![Section { title: String::new(), sub: String::new(), items }], "Search saved peeks", none, 340.0, foot)
}

// Tab

pub fn tabs(b: Bench) -> View {
    let all = computed(move || b.now.with(|b| b.tabs.clone()));
    view().w_full().border_b(p(1.0)).border_b_color(LINE).child(scroll().horizontal().child(row().gap(p(4.0)).mb(p(-1.0)).child(dynamic(move || {
        let (all, edit) = (all.get(), b.edit.get());
        let n = all.len();
        let spots: Vec<(String, ElementRef)> = all.iter().map(|t| (t.id.clone(), element_ref())).collect();
        let mut out: Vec<View> = all.into_iter().zip(&spots).enumerate().map(|(i, (t, s))| one_tab(b, t, i, n, edit).element_ref(&s.1)).collect();
        out.push(underline(move || b.tab.with(|a| spots.iter().find(|s| a.as_ref() == Some(&s.0)).map(|s| s.1))));
        out
    }))))
}
fn one_tab(b: Bench, t: Tab, i: usize, n: usize, edit: bool) -> View {
    let id = Some(t.id.clone());
    let (mine, name, last) = (id.clone(), id.clone(), Rc::new(Cell::new(None::<Instant>)));
    let on = computed(move || b.tab.with(|a| *a == mine));
    let naming = computed(move || edit && b.naming.with(|a| *a == name));
    view().flex_none().h(p(38.0)).child(dynamic(move || {
        if naming.get() {
            return tab_name(b, &t);
        }
        let (to, twice, last) = (t.id.clone(), t.id.clone(), last.clone());
        let press = move || {
            // Klik dua kali untuk mengganti namanya.
            let quick = last.replace(Some(Instant::now())).is_some_and(|t| t.elapsed() < Duration::from_millis(400));
            if edit && quick { b.naming.set(Some(twice.clone())) } else { b.tab.set(Some(to.clone())) }
        };
        let t2 = t.clone();
        row().h(p(36.0)).soft().text_color(move || if on.get() { INK } else { INK2 })
            .child(row().h(p(36.0)).px(p(12.0)).max_w(p(280.0)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Tab).label(t.text.clone()).soft().hover(|s| s.text_color(INK)).on_press(press)
                .child(say(t.text.clone(), 600, 14.0, 21.0).truncate()))
            .child(when(move || edit && on.get(), move || {
                let t = t2.clone();
                tool("Tab options", 28.0, icon("chevDown", 14.0)).ml(p(-8.0)).on_press(move |e: &PressEvent| b.sh.menu_under(e, 28.0, 28.0, false, tab_menu(b, &t, i, n)))
            }))
    }))
}
fn tab_menu(b: Bench, t: &Tab, i: usize, n: usize) -> Vec<Row> {
    let (a, x) = (t.id.clone(), t.clone());
    let mut out = vec![item("pencil", "Rename", move || b.naming.set(Some(a.clone())))];
    let shift = |name: &str, sign: &str, by: isize| item(sign, name, move || b.change(|d| d.tabs.swap(i, i.saturating_add_signed(by))));
    if i > 0 {
        out.push(shift("Move left", "chevLeft", -1));
    }
    if i + 1 < n {
        out.push(shift("Move right", "chevRight", 1));
    }
    out.push(Row::Line);
    out.push(risky("trash", "Delete tab", move || {
        let id = x.id.clone();
        let go = move || drop_tab(b, &id);
        if b.now.with_untracked(|b| b.tiles.iter().any(|t| t.tab.as_ref() == Some(&x.id))) {
            b.sh.confirm(format!("Delete \"{}\"?", x.text), "Everything on this tab is removed from the dashboard. The peeks themselves stay in your library.", "Delete tab", go);
        } else {
            go();
        }
    }));
    out
}
fn add_tab(b: Bench) {
    let mut id = String::new();
    batch(|| {
        b.change(|d| {
            if d.tabs.is_empty() {
                // Kartu yang sudah ada jadi isi tab pertama.
                d.tabs.push(Tab { id: "t1".into(), text: "Tab 1".into() });
                d.tiles.iter_mut().for_each(|t| t.tab = Some("t1".into()));
            }
            id = next(&d.tabs);
            d.tabs.push(Tab { id: id.clone(), text: format!("Tab {}", d.tabs.len() + 1) });
        });
        b.tab.set(Some(id.clone()));
        b.naming.set(Some(id.clone()));
    });
}
fn drop_tab(b: Bench, id: &str) {
    batch(|| {
        let at = b.now.with_untracked(|b| {
            let i = b.tabs.iter().position(|x| x.id == id)?;
            b.tabs.get(i + 1).or(b.tabs.get(i.checked_sub(1)?)).map(|x| x.id.clone())
        });
        if at.is_some() {
            b.tab.set(at);
        }
        b.change(|d| {
            d.tabs.retain(|x| x.id != id);
            d.tiles.retain(|t| t.tab.as_deref() != Some(id));
            // Tab yang tinggal satu tidak ada gunanya, jadi dashboard kembali jadi satu halaman.
            if d.tabs.len() < 2 {
                d.tabs.clear();
                d.tiles.iter_mut().for_each(|t| t.tab = None);
            }
        });
    });
}
/// Nama tab yang sedang diketik. Kosong atau Escape: namanya tetap.
fn tab_name(b: Bench, t: &Tab) -> View {
    let (text, over, me, id) = (signal(t.text.clone()), Rc::new(Cell::new(false)), element_ref(), t.id.clone());
    // Isian yang dilepas dari halaman juga kehilangan fokus, jadi hanya jawaban pertama yang dipakai.
    let done: Rc<dyn Fn(bool)> = Rc::new(move |keep| if !over.replace(true) {
        let name = text.get_untracked().trim().to_string();
        let id = id.clone();
        away(&(Rc::new(move || batch(|| {
            b.naming.set(None);
            if keep && !name.is_empty() {
                b.change(|d| if let Some(x) = d.tabs.iter_mut().find(|x| x.id == id) {
                    x.text = name.clone();
                });
            }
        })) as Go));
    });
    let (enter, left, stop, inside) = (done.clone(), done.clone(), done, element_ref());
    // Nama lamanya terpilih, jadi bisa langsung diganti.
    let (all, end) = (inside, t.text.encode_utf16().count() as u32);
    set_timeout(Duration::from_millis(60), move || all.set_selection(0, end));
    me.on_focus_out(move || left(true));
    on_key_with("escape", KeyOptions { when: When::Always, ..KeyOptions::default() }, move |_| stop(false));
    row().element_ref(&me).h(p(28.0)).mx(p(4.0)).mt(p(4.0)).px(p(8.0)).rounded(p(8.0)).border(p(1.0)).border_color(FOCUS).bg(CARD).w(move || p((text.with(|t| wide(t, 600, 14.0)) + 24.0).clamp(60.0, 280.0)))
        .child(line(text, "Name", true).h(p(26.0)).font_weight(FontWeight(600)).element_ref(&inside).on_submit(move |_: &str| enter(true)))
}

// Judul kartu, dan yang terjadi saat diklik

/// Judul kartu di dashboard ini, dan yang terjadi saat isinya diklik.
pub fn title_panel(b: Bench, k: u32, me: &ElementRef) {
    let Some((name, now, jump)) = b.now.with_untracked(|b| b.tiles.iter().find(|t| t.k == k).and_then(|t| Some((t.card.as_ref()?.name.clone(), t.opts["title"].as_str().unwrap_or_default().to_string(), t.opts["jump"].clone())))) else { return };
    b.sh.panel_by(me, 280.0, move || {
        let text = signal(now.clone());
        let save: Go = Rc::new(move || {
            let t = text.get_untracked().trim().to_string();
            b.sh.shut();
            b.change_tile(k, |x| if t.is_empty() { unset(&mut x.opts, "title") } else { x.opts["title"] = t.into() });
        });
        let enter = save.clone();
        let (sign, does) = match (jump["board"].as_i64(), goal(b.sh, &jump)) {
            (None, _) => ("list", "Show a menu".to_string()),
            (_, Some(g)) => ("board", format!("Open \u{201c}{g}\u{201d}")),
            _ => ("board", "Linked dashboard is gone".into()),
        };
        view()
            .child(view().p(p(14.0)).gap(p(13.0)).child(field("Title on this dashboard", boxed(line(text, "", true).placeholder(name.clone()).on_submit(move |_: &str| away(&enter))))).child(row().child(view().flex_1()).child(button(Kind::Main, "", "Save").on_press(move || away(&save)))))
            .child(view().border_t(p(1.0)).border_t_color(LINE).px(p(14.0)).pt(p(11.0)).pb(p(9.0)).child(say("When clicked", 600, 12.5, 18.75).text_color(INK2)).child(tap(sign, does, None, move || {
                b.sh.shut();
                jump_dialog(b, k, false);
            }).mt(p(4.0)).mx(p(-9.0)).child(icon("chevRight", 14.0).text_color(INK3))))
    });
}
/// Nama dashboard tujuan. None: tidak ada, atau sudah dibuang.
fn goal(sh: Shell, jump: &Value) -> Option<String> {
    let to = jump["board"].as_i64()?;
    sh.library.with_untracked(|l| l.as_ref().map_or(Some("the linked dashboard".into()), |l| l.iter().find(|x| x.kind == "board" && x.id == to && x.trashed_at.is_none()).map(|x| x.name.clone())))
}
fn set_jump(b: Bench, k: u32, v: Value) {
    b.change_tile(k, |t| if v.is_null() { unset(&mut t.opts, "jump") } else { t.opts["jump"] = v });
}
/// again: pilih dashboard lain, walau sudah ada yang dipilih.
fn jump_dialog(b: Bench, k: u32, again: bool) {
    let sh = b.sh;
    let Some((title, jump)) = b.now.with_untracked(|b| b.tiles.iter().find(|t| t.k == k).and_then(|t| Some((t.opts["title"].as_str().unwrap_or(&t.card.as_ref()?.name).to_string(), t.opts["jump"].clone())))) else { return };
    let sub = move |t: &str| say(t.to_string(), 450, 13.5, 20.25).text_color(INK2).mt(p(-6.0)).mb(p(12.0));
    let to = goal(sh, &jump);
    let Some(to) = to.filter(|_| !again) else {
        let gone = !jump.is_null() && !again;
        return sh.dialog("Open a dashboard on click", 460.0, move || {
            let lib = sh.library.get_untracked().unwrap_or_default();
            let items: Vec<Entry> = lib.iter().filter(|x| x.kind == "board" && x.trashed_at.is_none() && Some(x.id) != b.id).map(|x| {
                let id = x.id;
                Entry::new("board", x.name.clone(), move || pick_goal(b, k, id))
            }).collect();
            let none = if items.is_empty() { "There is no other dashboard yet." } else { "No matches." };
            (view().child(sub(&title)).when(gone, |v| v.child(view().flex_row().items_start().gap(p(8.0)).mb(p(12.0)).child(icon("alert", 15.0).text_color(WARN).mt(p(2.0))).child(view().flex_1().items_start().child(say("The dashboard this card opened is gone. Pick another one, or remove the link.", 450, 14.0, 21.0).text_color(INK2)).child(link("", "Remove link", move || {
                set_jump(b, k, Value::Null);
                sh.dialog.set(None);
            })))))
                .child(flush(hunt(vec![Section { title: String::new(), sub: String::new(), items }], "Search dashboards", none, 360.0, None))), vec![])
        });
    };
    let id = jump["board"].as_i64().unwrap_or(0);
    sh.dialog("Open a dashboard on click", 540.0, move || {
        let there: Signal<Option<Result<Vec<Value>, crate::data::Fail>>> = signal(None);
        spawn(async move { there.set(Some(get::<Board>(format!("/api/boards/{id}")).await.map(|b| b.params))) });
        let res = b.result(k);
        let body = view().child(sub(&title)).gap(p(13.0))
            .child(view().gap(p(5.0)).items_start().child(say("Dashboard to open", 600, 12.5, 18.75).text_color(INK2)).child(press_name("board", &to, move || jump_dialog(b, k, true))))
            .child(dynamic(move || match there.get() {
                None => loading(),
                Some(Err(e)) => problem(&e, None),
                Some(Ok(l)) if l.is_empty() => view().child(say("That dashboard has no filters yet. Add one there to carry over what was clicked.", 450, 14.0, 21.0).text_color(INK2)),
                Some(Ok(l)) => {
                    let rows = l.iter().enumerate().map(|(i, x)| {
                        let (pid, name) = (x["id"].as_str().unwrap_or_default().to_string(), x["name"].as_str().unwrap_or_default().to_string());
                        let list = b.params.with_untracked(|p| sources(x, res.as_deref(), p));
                        let of = {
                            let pid = pid.clone();
                            move || b.now.with(|b| b.tiles.iter().find(|t| t.k == k).map(|t| t.opts["jump"]["set"][&pid].clone()).unwrap_or_default())
                        };
                        let was = untracked(&of);
                        let mut all = vec![(Value::Null, if list.is_empty() { "Nothing fits" } else { "Not set" }.to_string())];
                        if !was.is_null() && !list.iter().any(|s| same_from(&s.from, &was)) {
                            all.push((was, if res.is_some() { "No longer on this card" } else { "Set" }.into()));
                        }
                        all.extend(list.into_iter().map(|s| (s.from, s.label)));
                        // Pilihan yang sama tetap dikenali walau urutan tulisannya berbeda.
                        let known: Vec<Value> = all.iter().map(|a| a.0.clone()).collect();
                        let now = move || {
                            let v = of();
                            known.iter().find(|a| same_from(a, &v)).cloned().unwrap_or(v)
                        };
                        let see = now.clone();
                        map_row(i, name, String::new(), move || !see().is_null(), view().w(p(262.0)).child(select(sh, "Source", now, all, move |v: Value| b.change_tile(k, |t| if v.is_null() { unset(&mut t.opts["jump"]["set"], &pid) } else { t.opts["jump"]["set"][&pid] = v }))))
                    });
                    view().gap(p(5.0)).child(say("Filters to set there", 600, 12.5, 18.75).text_color(INK2)).child(view().rounded(p(8.0)).border(p(1.0)).border_color(LINE).children(rows))
                }
            }));
        let done = move || sh.dialog.set(None);
        (body, vec![button(Kind::Bare, "trash", "Remove link").on_press(move || {
            set_jump(b, k, Value::Null);
            done();
        }), view().flex_1(), button(Kind::Main, "", "Done").on_press(done)])
    });
}
fn pick_goal(b: Bench, k: u32, id: i64) {
    set_jump(b, k, json!({ "board": id, "set": {} }));
    jump_dialog(b, k, false);
    spawn_in(b, async move {
        let Ok(there) = get::<Board>(format!("/api/boards/{id}")).await else { return };
        // Selama ditunggu, dashboardnya bisa sudah diganti lagi atau tautannya dilepas.
        let still = b.now.with_untracked(|b| b.tiles.iter().any(|t| t.k == k && t.opts["jump"] == json!({ "board": id, "set": {} })));
        if still {
            let set = b.params.with_untracked(|p| carry(&there.params, b.result(k).as_deref(), p));
            set_jump(b, k, json!({ "board": id, "set": set }));
        }
    });
}
/// Tombol bertuliskan nama yang tidak tetap.
fn press_name(sign: &str, name: &str, go: impl Fn() + 'static) -> View {
    row().h(p(34.0)).max_w(p(420.0)).px(p(13.0)).gap(p(7.0)).rounded(p(8.0)).border(p(1.0)).border_color(EDGE).bg(CARD).soft().hover(|s| s.bg(WASH)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label(name.to_string()).on_press(go)
        .when(!sign.is_empty(), |v| v.child(icon(sign, 16.0))).child(say(name.to_string(), 600, 13.5, 20.0).truncate().flex_shrink(1.0))
}
/// Satu baris nama dan pilihannya. on: pilihannya sudah diisi.
fn map_row(i: usize, name: String, sub: String, on: impl Fn() -> bool + 'static, pick: View) -> View {
    row().gap(p(12.0)).pl(p(13.0)).pr(p(8.0)).py(p(7.0)).when(i > 0, |v| v.border_t(p(1.0)).border_t_color(LINE2))
        .child(row().flex_1().min_w(p(0.0)).gap(p(6.0)).child(say(name, 450, 14.0, 21.0).truncate().flex_shrink(1.0).text_color(move || if on() { INK } else { INK3 })).when(!sub.is_empty(), |v| v.child(say(sub, 450, 12.0, 18.0).text_color(INK2).truncate().flex_none().max_w(p(140.0)))))
        .child(pick.flex_none())
}

// Filter

/// Nama menjadi pengenal yang belum dipakai filter lain.
pub fn slug(name: &str, used: &[Value]) -> String {
    let words: Vec<String> = name.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
    let base = if words.is_empty() { "filter".to_string() } else { words.join("_") };
    let (mut id, mut n) = (base.clone(), 2);
    while used.iter().any(|x| x["id"] == id.as_str()) {
        id = format!("{base}_{n}");
        n += 1;
    }
    id
}
fn add_param(b: Bench, mut x: Value) {
    let id = b.params.with_untracked(|p| slug(x["name"].as_str().unwrap_or_default(), p));
    x["id"] = id.as_str().into();
    let books = b.books.get_untracked();
    b.change(|d| {
        for t in &mut d.tiles {
            if let Some(m) = t.card.as_ref().and_then(|c| guess(&x, c, books.get(&crate::ask::db_of(&c.ask))?)) {
                map(t, &id, m);
            }
        }
        d.params.push(x);
    });
    gear(b, id);
}
/// Hubungkan satu filter ke sebuah kolom di kartu ini. Kosong: lepaskan.
fn map(t: &mut Tile, id: &str, m: Value) {
    if m.is_null() {
        unset(&mut t.opts["maps"], id);
    } else {
        t.opts["maps"][id] = m;
    }
}
/// Pilih jenis filter baru.
fn new_param(b: Bench) -> View {
    let pick = signal(false);
    let go = move |x: Value| {
        b.sh.shut();
        add_param(b, x);
    };
    view().child(dynamic(move || {
        if pick.get() {
            return b.books.with(|s| if s.is_empty() { loading().h(p(120.0)) } else {
                let all = b.now.with_untracked(|n| shared_columns(n.tiles.iter().filter_map(|t| t.card.as_ref()), s));
                columns(&all, |c| !c.is_time(), move |_, c| {
                    let ty = if c.is_num() && !c.means(&["category", "score"]) { "number" } else { "text" };
                    go(json!({ "name": c.label, "type": ty, "field": c.r["field"] }));
                }, None)
            });
        }
        let one = |sign: &str, name: &str, tip: &str, go: Go| tap(sign, name, None, move || go()).child(say(tip.to_string(), 500, 12.0, 18.0).text_color(INK3).flex_none());
        view().p(p(5.0))
            .child(one("calendar", "Time", "all cards", Rc::new(move || go(json!({ "name": "Time", "type": "date" })))))
            .child(one("text", "Column value", "city, category\u{2026}", Rc::new(move || pick.set(true))))
            .child(one("clock", "Chart time unit", "day, month\u{2026}", Rc::new(move || go(json!({ "name": "Time unit", "type": "unit" })))))
    }))
}
/// Kolom dari semua tabel yang dipakai kartu-kartu ini, masing-masing sekali.
pub fn shared_columns<'a>(cards: impl Iterator<Item = &'a Card>, books: &crate::wire::Books) -> Vec<Group> {
    let mut out: Vec<(i64, Group)> = Vec::new();
    for c in cards {
        let Some(s) = books.get(&crate::ask::db_of(&c.ask)) else { continue };
        let ids: Vec<i64> = match c.ask["native"]["vars"].as_object() {
            Some(vars) => vars.values().filter_map(|v| v["field"].as_i64()).collect(),
            None => columns_of(&c.ask["query"], s, &Default::default()).iter().flat_map(|g| &g.items).filter_map(|i| i.r["field"].as_i64()).collect(),
        };
        for (t, f) in ids.iter().filter_map(|id| s.field(*id)) {
            let one = Pick::of(json!({ "field": f.id }), f);
            if f.hidden || one.means(&["pk", "fk", "long_text"]) {
                continue;
            }
            let i = out.iter().position(|g| g.0 == t.id).unwrap_or_else(|| {
                out.push((t.id, Group { title: t.label.clone(), ..Group::default() }));
                out.len() - 1
            });
            if out[i].1.items.iter().all(|x| x.r != one.r) {
                out[i].1.items.push(one);
            }
        }
    }
    out.into_iter().map(|g| g.1).collect()
}

/// Pengaturan satu filter.
pub fn gear(b: Bench, id: String) {
    let sh = b.sh;
    sh.dialog("Edit filter", 560.0, move || {
        let (mine, id) = (id.clone(), Rc::<str>::from(id.as_str()));
        let x = computed(move || b.params.with(|p| p.iter().find(|p| p["id"] == mine.as_str()).cloned()).unwrap_or_default());
        let set: Rc<dyn Fn(&dyn Fn(&mut Value))> = {
            let id = id.clone();
            Rc::new(move |f| b.change(|d| if let Some(p) = d.params.iter_mut().find(|p| p["id"] == &*id) {
                f(p);
            }))
        };
        let first = x.get_untracked();
        let unit = first["type"] == "unit";
        let name = signal(first["name"].as_str().unwrap_or_default().to_string());
        let (rename, start) = (set.clone(), set.clone());
        let start: Rc<dyn Fn(Value)> = Rc::new(move |v| start(&|p| if filled(&v) { p["default"] = v.clone() } else { unset(p, "default") }));
        let when_opened = if unit {
            view().w(p(220.0)).child(select(sh, "Default value", move || x.with(|x| x["default"].as_str().unwrap_or_default().to_string()), UNITS.iter().map(|(k, l)| (k.to_string(), l.to_string())).collect(), move |v: String| start(v.into())))
        } else {
            let now = computed(move || x.with(|x| x["default"].clone()));
            let (id, first, used) = (id.clone(), first.clone(), start.clone());
            let has = computed(move || now.with(filled));
            row().gap(p(10.0)).child(dynamic(move || {
                let clear = start.clone();
                value_chip(b, &first, (if has.get() { String::new() } else { "All data".into() }, false), now, start.clone(), move || clear(Value::Null))
            })).child(dynamic(move || {
                let v = b.picked.with(|m| m.get(&*id).cloned()).filter(|v| filled(v) && now.with(|n| n != v))?;
                let used = used.clone();
                Some(link("", "Use current value", move || used(v.clone())))
            }))
        };
        let body = view().gap(p(14.0))
            .child(field("Name", boxed(line(name, "", false).on_change(move |t: &str| {
                name.set(t.to_string());
                let t = if t.trim().is_empty() { "Filter" } else { t };
                rename(&|p| p["name"] = t.into());
            }))))
            .child(field("Value when the dashboard opens", when_opened))
            .child(dynamic(move || related(b, x.get(), &set)))
            .when(!unit, |v| v.child(field("Column to filter on each card", view().rounded(p(8.0)).border(p(1.0)).border_color(LINE).child(dynamic({
                let id = id.clone();
                move || maps(b, &id, &x.get())
            })))));
        let gone = move || {
            sh.dialog.set(None);
            let id = id.to_string();
            batch(|| {
                b.picked.update(|m| _ = m.remove(&id));
                b.change(|d| {
                    d.params.retain(|p| p["id"] != id.as_str());
                    d.params.iter_mut().filter(|p| !p["by"].is_null()).for_each(|p| unlink(p, &id.as_str().into()));
                    d.tiles.iter_mut().filter(|t| !t.opts["maps"][&id].is_null()).for_each(|t| map(t, &id, Value::Null));
                });
            });
        };
        (body, vec![button(Kind::Bare, "trash", "Delete filter").on_press(gone), view().flex_1(), button(Kind::Main, "", "Done").on_press(move || sh.dialog.set(None))])
    });
}
/// Filter lain yang bisa menyempitkan pilihan filter ini, kalau kolomnya bertemu di sebuah tabel.
fn related(b: Bench, x: Value, set: &Rc<dyn Fn(&dyn Fn(&mut Value))>) -> Option<View> {
    let params = b.params.get();
    let near: Vec<(Value, bool, bool)> = b.books.with(|s| {
        // Hanya filter yang isinya dipilih dari daftar.
        let list = crate::wire::home_of(s, x["field"].as_i64()?).and_then(|h| h.field(x["field"].as_i64()?)).is_some_and(|(_, f)| crate::filter::has_list(&Pick::of(Value::Null, f)));
        list.then(|| b.now.with_untracked(|n| kin(&x, &params, s, &like(&n.tiles)).into_iter().map(|(p, on, ok)| (p.clone(), on, ok)).collect::<Vec<_>>()))
    }).filter(|l| x["type"] == "text" && !l.is_empty())?;
    let order: Vec<Value> = params.iter().map(|p| p["id"].clone()).collect();
    Some(field("Only offer values that match", view().mx(p(-9.0)).children(near.into_iter().map(|(o, on, ok)| {
        let (id, name, set, order) = (o["id"].clone(), o["name"].as_str().unwrap_or_default(), set.clone(), order.clone());
        let name = if ok { name.to_string() } else { format!("{name} (not linked in the database)") };
        wait(check(name, move || on, move |_| if ok {
            set(&|p| if on { unlink(p, &id) } else {
                let mut by: Vec<Value> = crate::query::list(p, "by").to_vec();
                by.push(id.clone());
                by.sort_by_key(|i| order.iter().position(|o| o == i));
                p["by"] = by.into();
            });
        }), move || ok)
    }))))
}
/// Kolom yang disaring di tiap kartu.
fn maps(b: Bench, id: &Rc<str>, x: &Value) -> Vec<View> {
    let (books, now) = (b.books.get(), b.now.get());
    let kind = x["type"].as_str().unwrap_or_default().to_string();
    let cards: Vec<&Tile> = now.tiles.iter().filter(|t| t.kind == "card").collect();
    cards.into_iter().enumerate().filter_map(|(i, t)| {
        let (c, k, m) = (t.card.as_ref()?, t.k, t.opts["maps"][&**id].clone());
        let put = {
            let id = id.clone();
            move |m: Value| b.change_tile(k, |t| map(t, &id, m))
        };
        let on = !m.is_null();
        let pick = if let Some(native) = c.ask["native"].as_object() {
            let vars: Vec<(String, String)> = native.get("vars").and_then(Value::as_object).into_iter().flatten().filter(|(_, v)| v["type"] != "date" || kind == "date").map(|(k, v)| (k.clone(), v["label"].as_str().filter(|l| !l.is_empty()).unwrap_or(k).to_string())).collect();
            let none = if vars.is_empty() { "Has no variables" } else { "Not linked" };
            let at = m["var"].as_str().unwrap_or_default().to_string();
            view().w(p(200.0)).child(select(b.sh, "Variables", move || at.clone(), std::iter::once((String::new(), none.to_string())).chain(vars).collect(), move |v: String| put(if v.is_empty() { Value::Null } else { json!({ "var": v }) })))
        } else {
            let groups = Rc::new(books.get(&crate::ask::db_of(&c.ask)).map_or(Vec::new(), |s| columns_of(&c.ask["query"], s, &Default::default())));
            let (me, kind, off) = (element_ref(), kind.clone(), put.clone());
            let name = if m["col"].is_object() { ref_label(&m["col"], &groups) } else { "Not linked".into() };
            let at = me.clone();
            row().gap(p(4.0)).child(row().element_ref(&me).h(p(28.0)).max_w(p(250.0)).px(p(9.0)).gap(p(5.0)).rounded(p(8.0)).border(p(1.0)).border_color(EDGE).bg(CARD).soft().hover(|s| s.bg(WASH)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Combobox).label(name.clone())
                .on_press(move || {
                    let (groups, kind, put) = (groups.clone(), kind.clone(), put.clone());
                    b.sh.panel_by(&at, 300.0, move || {
                        let (kind, put) = (kind.clone(), put.clone());
                        columns(&groups, move |c| match kind.as_str() {
                            "date" => c.is_time(),
                            "number" => c.is_num(),
                            _ => !c.is_time(),
                        }, move |_, c| {
                            b.sh.shut();
                            put(json!({ "col": c.r }));
                        }, None)
                    });
                })
                .child(say(name, 600, 12.5, 18.75).truncate().flex_shrink(1.0)).child(icon("chevDown", 13.0)))
                .when(on, |v| v.child(tool("Remove", 28.0, icon("x", 14.0)).on_press(move || off(Value::Null))))
        };
        let tab = now.tabs.iter().find(|x| Some(&x.id) == t.tab.as_ref()).map_or(String::new(), |x| x.text.clone());
        Some(map_row(i, t.opts["title"].as_str().filter(|s| !s.is_empty()).unwrap_or(&c.name).to_string(), tab, move || on, pick))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_names_become_unused_ids() {
        assert_eq!([slug("Kota Asal", &[]), slug(" Harga (Rp) ", &[]), slug("\u{5e74}", &[])], ["kota_asal", "harga_rp", "filter"]);
        assert_eq!(slug("City", &[json!({ "id": "city" }), json!({ "id": "city_2" })]), "city_3");
    }

    #[test]
    fn removing_a_tile_pulls_up_the_ones_below_it() {
        let t = |k: u32, y: i32, tab: &str| Tile { k, y, w: 24, h: 4, tab: Some(tab.into()), ..Tile::default() };
        let mut d = Board { tiles: vec![t(1, 0, "a"), t(2, 4, "a"), t(3, 4, "b")], ..Board::default() };
        close_gap(&mut d, &Some("a".into()), 1);
        assert_eq!(d.tiles.iter().map(|t| t.y).collect::<Vec<_>>(), [0, 0, 4]);
    }
}
