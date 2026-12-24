//! Halaman dashboard: melihat, menyaring, dan memperbarui.
use crate::app::{Page, Shell, slim};
use crate::data::{Board, Fail, Picked, Tile, asked, filled, get, last, post, run};
use crate::ask::paths;
use crate::drill::{fills, leap, merged, pack};
use crate::format::{ago, count, date};
use crate::look::*;
use crate::model::{Chart, blocked, chart, is_kpi};
use crate::over::{Row, choice, item};
use crate::plot::{Act, Dot, Find, Hit, Off, Part, draw};
use crate::table::{pivot, table};
use crate::tabs::{Tab, split};
use crate::ui::*;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

const COLS: i32 = 24;
const ROW: f64 = 44.0;
const GAP: f64 = 12.0;
/// Jarak isi halaman dari tepi jendela.
const SIDE: f64 = 24.0;

type Spot = (f64, f64, f64, f64);
/// Letak tiap kotak di halaman selebar w, dan tinggi semuanya.
fn place(tiles: &[Tile], w: f64) -> (Vec<Spot>, f64) {
    let least = |t: &Tile| match t.kind.as_str() {
        "heading" => 1,
        "text" => 2,
        _ if t.card.as_ref().is_some_and(|c| is_kpi(c.viz["type"].as_str().unwrap_or_default())) => 3,
        _ => 4,
    };
    let foot = |spots: &[Spot]| spots.iter().map(|s| s.1 + s.3).fold(0.0, f64::max);
    if w >= 720.0 {
        let cw = (w + GAP) / COLS as f64;
        let at = |n: i32| (n as f64 * cw).round();
        // Dihitung dari kedua tepi yang sudah dibulatkan, supaya kartu paling kanan pas di tepi dan jaraknya selalu sama.
        let spots: Vec<Spot> = tiles.iter().map(|t| (at(t.x), t.y as f64 * ROW, at(t.x + t.w) - at(t.x) - GAP, t.h as f64 * ROW - GAP)).collect();
        let tall = foot(&spots);
        return (spots, tall);
    }
    // Jendela sempit: dua kolom untuk kartu kecil, yang lain selebar halaman.
    let mut order: Vec<usize> = (0..tiles.len()).collect();
    order.sort_by_key(|i| (tiles[*i].y, tiles[*i].x));
    let half = ((w - GAP) / 2.0).floor();
    let mut spots = vec![(0.0, 0.0, 0.0, 0.0); tiles.len()];
    let (mut y, mut left): (f64, Option<f64>) = (0.0, None);
    for i in order {
        let t = &tiles[i];
        let h = t.h.max(least(t)) as f64 * ROW - GAP;
        if t.kind != "card" || t.w > 8 {
            y += left.take().map_or(0.0, |h| h + GAP);
            spots[i] = (0.0, y, w, h);
            y += h + GAP;
        } else if let Some(other) = left.take() {
            spots[i] = (w - half, y, half, h);
            y += other.max(h) + GAP;
        } else {
            spots[i] = (0.0, y, half, h);
            left = Some(h);
        }
    }
    let tall = foot(&spots);
    (spots, tall)
}

#[derive(Clone, Default)]
struct State {
    busy: bool,
    chart: Option<Rc<Chart>>,
    /// Kapan hasil yang tampil dihitung, kalau bukan baru saja.
    at: Option<String>,
    error: Option<Fail>,
    missed: Vec<String>,
}
/// Satu kotak dan keadaannya. Disimpan di luar tampilannya, supaya mengubah ukuran jendela tidak menjalankan kuerinya lagi.
#[derive(Clone)]
struct Cell {
    tile: Rc<Tile>,
    state: Signal<State>,
    turn: Signal<u32>,
    /// Permintaan yang terakhir dijalankan, dan putaran penyegarannya.
    ran: Rc<RefCell<Option<(u32, Value)>>>,
}

pub fn board(sh: Shell, path: String, id: Option<i64>, from: Rc<Picked>) -> View {
    let got: Signal<Option<Result<Rc<Board>, Fail>>> = signal(None);
    let load = move || {
        let path = path.clone();
        got.set(None);
        spawn(async move { got.set(Some(get::<Board>(path).await.map(|mut b| {
            b.tabs = split(&mut b);
            Rc::new(b)
        }))) });
    };
    load();
    view().flex_1().child(dynamic(move || match got.get() {
        None => loading(),
        Some(Err(e)) => empty("alert", "This dashboard could not be opened", &e.message).child(button(Kind::Soft, "refresh", "Try again").mt(p(9.0)).on_press(load.clone())),
        Some(Ok(b)) => show(sh, b, id, &from),
    }))
}

fn show(sh: Shell, b: Rc<Board>, id: Option<i64>, from: &Picked) -> View {
    let picked = signal(b.params.iter().filter(|p| !p["default"].is_null()).map(|p| (p["id"].as_str().unwrap_or_default().to_string(), p["default"].clone())).collect::<Picked>());
    // Yang dibawa dari dashboard sebelumnya menggantikan nilai bawaan. Yang dibawa kosong berarti memang kosong.
    picked.update(|m| from.iter().for_each(|(k, v)| _ = if filled(v) { m.insert(k.clone(), v.clone()) } else { m.remove(k) }));
    // Dashboard yang dibuka lagi lewat tombol kembali memakai filter dan tab yang tadi.
    let stay = sh.stay();
    if let Some(m) = stay.borrow().picked.clone() {
        picked.set(m);
    }
    let tab = signal(stay.borrow().tab.clone().filter(|t| b.tabs.iter().any(|x| x.id == *t)).or_else(|| b.tabs.first().map(|t| t.id.clone())));
    let (kept, moved, down) = (stay.clone(), stay.clone(), stay.borrow().down);
    effect(move || {
        let mut s = kept.borrow_mut();
        (s.picked, s.tab) = (Some(picked.get()), tab.get());
    });
    let tick = signal(0u32);
    let every = signal(0u64);
    let cells: Rc<Vec<Cell>> = Rc::new(b.tiles.iter().map(|t| Cell { tile: Rc::new(t.clone()), state: signal_with(State { busy: t.card.is_some(), ..State::default() }, SignalEquals::Never), turn: signal(0), ran: Rc::default() }).collect());
    let (all, params) = (cells.clone(), b.clone());
    effect(move || {
        // Kartu di tab lain baru dihitung saat tabnya dibuka.
        let at = tab.get();
        refresh(all.iter().filter(|c| at.is_none() || c.tile.tab == at), tick.get(), &params.params, &picked.get());
    });
    effect(move || {
        if every.get() > 0 {
            set_interval(std::time::Duration::from_secs(every.get() * 60), move || tick.update(|n| *n += 1));
        }
    });
    let page = {
        let (b, cells) = (b.clone(), cells.clone());
        dynamic(move || {
            let at = tab.get();
            let here: Vec<Cell> = cells.iter().filter(|c| at.is_none() || c.tile.tab == at).cloned().collect();
            if here.is_empty() {
                return empty("board", if b.tabs.is_empty() { "This dashboard is empty" } else { "This tab is empty" }, "Press Edit to start adding cards.");
            }
            let tiles: Vec<Tile> = here.iter().map(|c| (*c.tile).clone()).collect();
            let spots = computed(move || place(&tiles, (window().width.0 as f64).min(1680.0) - SIDE * 2.0));
            view().w(move || p(window().width.0 as f64 - SIDE * 2.0)).max_w(p(1680.0 - SIDE * 2.0)).h(move || p(spots.with(|s| s.1)))
                .children(here.iter().enumerate().map(|(i, c)| {
                    let at = computed(move || spots.with(|s| s.0[i]));
                    view().absolute().left(move || p(at.get().0)).top(move || p(at.get().1)).w(move || p(at.get().2)).h(move || p(at.get().3)).child(tile(sh, c.clone(), at, b.clone(), picked, id))
                }))
        })
    };
    let note = b.description.clone().unwrap_or_default();
    let (me, first) = (element_ref(), std::cell::Cell::new(true));
    let list = me.clone();
    view().flex_1()
        .child(head(sh, b.clone(), id, cells.clone(), picked, tick, every, tab))
        .child(scroll().element_ref(&me).flex_1().on_scroll(move |e: &ScrollEvent| {
            sh.hint.set(None);
            moved.borrow_mut().down = e.offset.y.0 as f64;
        }).child(
            view().on_layout(move |_: &Bounds<Points>| if first.replace(false) && down > 0.0 {
                list.scroll_to(point(px(0.0), p(down)), false);
            }).w_full().px(p(SIDE)).pb(p(70.0)).items_center()
                .pt(p(if note.is_empty() { 8.0 } else { 0.0 }))
                .when(!note.is_empty(), |v| v.child(view().w(move || p((window().width.0 as f64).min(1680.0) - SIDE * 2.0)).child(say(note, 450, 14.0, 21.0).text_color(INK2)).mt(p(-6.0)).mb(p(14.0))))
                .child(page),
        ))
}

/// Jalankan lagi semua kartu yang permintaannya berubah. Hasil terakhir tetap tampil selama menunggu.
fn refresh<'a>(cells: impl Iterator<Item = &'a Cell>, tick: u32, params: &[Value], picked: &Picked) {
    let mut waiting = Vec::new();
    for c in cells {
        let Some(card) = c.tile.card.as_ref().filter(|c| !c.trashed) else { continue };
        let (body, missed) = asked(&c.tile, params, picked);
        // Filter yang tidak berpengaruh ke kartu ini tidak membuatnya dihitung lagi.
        let now = Some((tick, body.clone()));
        if *c.ran.borrow() == now {
            c.state.update(|s| s.missed = missed);
            continue;
        }
        *c.ran.borrow_mut() = now;
        let turn = untracked(|| c.turn.get()) + 1;
        c.turn.set(turn);
        let fresh = untracked(|| c.state.with(|s| s.chart.is_none()));
        c.state.update(|s| {
            s.busy = true;
            s.missed = missed;
        });
        if fresh {
            waiting.push((c.clone(), body.clone(), turn));
        }
        let (cell, name) = (c.clone(), card.id.map_or(format!("t{}", c.tile.id), |id| id.to_string()));
        spawn(async move {
            let got = run(body).await;
            if cell.turn.get_untracked() != turn {
                return;
            }
            cell.state.update(|s| {
                s.busy = false;
                match got {
                    Ok(res) => {
                        s.chart = cell.tile.card.as_ref().map(|card| Rc::new(chart(Rc::new(res), card, &name)));
                        (s.at, s.error) = (None, None);
                    }
                    Err(e) => s.error = Some(e),
                }
            });
        });
    }
    if waiting.is_empty() {
        return;
    }
    // Hasil terakhir langsung tampil. Hitungan barunya tetap jalan dan menggantikannya.
    spawn(async move {
        let got = last(waiting.iter().map(|w| w.1.clone()).collect()).await;
        for ((cell, _, turn), had) in waiting.into_iter().zip(got) {
            let (Some(had), Some(card)) = (had, &cell.tile.card) else { continue };
            if cell.turn.get_untracked() == turn && cell.state.with(|s| s.chart.is_none()) {
                let name = card.id.map_or(format!("t{}", cell.tile.id), |id| id.to_string());
                let made = Rc::new(chart(Rc::new(had.res), card, &name));
                cell.state.update(|s| (s.chart, s.at) = (Some(made), Some(had.at)));
            }
        }
    });
}

fn head(sh: Shell, b: Rc<Board>, id: Option<i64>, cells: Rc<Vec<Cell>>, picked: Signal<Picked>, tick: Signal<u32>, every: Signal<u64>, tab: Signal<Option<String>>) -> View {
    let star = move || id.is_some_and(|id| sh.starred("board", id));
    let web = move || sh.web(&id.map_or("/".into(), |id| format!("/dashboard/{id}")));
    let more = move |e: &PressEvent| {
        let pace = |n: u64, name: &str| choice(name, every.get_untracked() == n, move || every.set(n));
        sh.menu_under(e, 34.0, 34.0, true, vec![
            Row::Title("Auto-refresh".into()), pace(0, "Off"), pace(1, "Every minute"), pace(5, "Every 5 minutes"), pace(15, "Every 15 minutes"), pace(60, "Every hour"),
            Row::Line,
            item("link", "Open in browser", web),
        ]);
    };
    let chips: Vec<AnyElement> = b.params.iter().map(|x| filter(sh, x.clone(), picked)).collect();
    let any = !chips.is_empty();
    row().flex_wrap().px(p(SIDE)).pt(move || p(if slim() { 14.0 } else { 22.0 })).pb(p(8.0)).gap(p(8.0)).flex_none().bg(PAGE).w_full().max_w(p(1680.0)).self_center()
        .child(row().flex_grow(1.0).flex_shrink(1.0).basis(move || p(if slim() { window().width.0 as f64 - SIDE * 2.0 } else { 0.0 })).min_w(p(0.0)).gap(p(10.0)).child(say(b.name.clone(), 700, 23.0, 28.75).letter_spacing(p(-0.46)).truncate().flex_shrink(1.0).role(AccessibilityRole::Header)).child(progress(cells)))
        .child(row().gap(p(8.0)).flex_none().children(chips))
        .child(row().gap(p(4.0)).flex_none()
            .when(any, |v| v.child(when(move || !slim(), || view().w(p(1.0)).h(p(20.0)).mx(p(6.0)).bg(LINE))))
            .child(tool("Refresh all", 34.0, icon("refresh", 16.0)).on_press(move || tick.update(|n| *n += 1)))
            .when_some(id, |v, id| v.child(dynamic(move || {
                let on = star();
                let mark = if on { icon_full("star", 16.0).text_color(KUNYIT) } else { icon("star", 16.0) };
                tool(if on { "Remove star" } else { "Star" }, 34.0, mark).w(p(44.0)).on_press(move || sh.star("board", id))
            })))
            .child(dynamic(move || {
                let on = sh.full.get();
                tool(if on { "Exit full screen" } else { "Full screen" }, 34.0, icon(if on { "shrink" } else { "expand" }, 16.0)).on_press(move || sh.full.set(!on))
            }))
            .when(id.is_some(), |v| v.child(tool("More", 34.0, icon("more", 16.0)).on_press(move |e: &PressEvent| more(e))).child(button(Kind::Soft, "pencil", "Edit").ml(p(4.0)).on_press(web))))
        .when(!b.tabs.is_empty(), |v| v.child(tabs(&b.tabs, tab)))
}

fn tabs(all: &[Tab], at: Signal<Option<String>>) -> View {
    let one = |t: &Tab| {
        let id = Some(t.id.clone());
        let (mine, to) = (id.clone(), id);
        let on = move || at.with(|a| *a == mine);
        let (a, b) = (on.clone(), on);
        view().flex_none().h(p(38.0)).border_b(p(2.0)).border_b_color(move || if a() { ACTION } else { fade(PAGE, 0.0, 0.0) }).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Tab).label(t.text.clone())
            .text_color(move || if b() { INK } else { INK2 }).hover(|s| s.text_color(INK)).on_press(move || at.set(to.clone()))
            .child(row().h(p(36.0)).px(p(12.0)).max_w(p(280.0)).child(say(t.text.clone(), 600, 14.0, 21.0).truncate()))
    };
    view().w_full().border_b(p(1.0)).border_b_color(LINE).child(scroll().horizontal().child(row().gap(p(4.0)).mb(p(-1.0)).children(all.iter().map(one))))
}

/// Tanda bahwa ada kartu yang sedang diperbarui atau yang gagal.
fn progress(cells: Rc<Vec<Cell>>) -> AnyElement {
    let now = computed(move || {
        let (mut busy, mut bad, mut kept, mut old) = (0, 0, false, None::<String>);
        for c in cells.iter() {
            c.state.with(|s| {
                if s.busy && s.chart.is_some() {
                    busy += 1;
                    old = old.take().into_iter().chain(s.at.clone()).min();
                }
                if !s.busy && s.error.is_some() {
                    bad += 1;
                    kept |= s.chart.is_some();
                }
            });
        }
        let age = old.map(|t| ago(&t)).filter(|a| !a.is_empty() && a != "just now");
        match (busy, bad) {
            (0, 0) => None,
            (0, n) => Some((false, format!("{} could not be {}", count(n, "card"), if kept { "updated" } else { "loaded" }))),
            _ => Some((true, age.map_or("Updating".into(), |a| format!("Updating results from {a}")))),
        }
    });
    // Yang selesai dengan cepat tidak perlu disebut.
    let late = signal(false);
    effect(move || {
        late.set(false);
        if now.with(|n| n.is_some()) {
            set_timeout(std::time::Duration::from_millis(400), move || late.set(true));
        }
    });
    dynamic(move || {
        let (busy, t) = now.get().filter(|_| late.get())?;
        Some(row().h(p(28.0)).px(p(8.0)).gap(p(7.0)).flex_none().text_color(if busy { INK2 } else { WARN }).child(if busy { spinner(12.0).into_element() } else { icon("alert", 14.0).into_element() }).child(say(t, 550, 12.5, 18.75)))
    })
}

const QUICK: [&[(&str, i64, &str)]; 3] = [&[("this", 1, "day"), ("past", 1, "day"), ("past", 7, "day"), ("past", 30, "day")], &[("this", 1, "week"), ("past", 1, "week"), ("this", 1, "month"), ("past", 1, "month"), ("past", 3, "month"), ("past", 12, "month")], &[("this", 1, "year"), ("past", 1, "year")]];
const UNITS: [(&str, &str); 6] = [("", "Card default"), ("day", "Day"), ("week", "Week"), ("month", "Month"), ("quarter", "Quarter"), ("year", "Year")];

/// "last 3 months" atau "today", dari syarat waktu yang relatif.
fn relative(r: &Value) -> String {
    let (dir, unit, n) = (r["dir"].as_str().unwrap_or("past"), r["unit"].as_str().unwrap_or("day"), r["n"].as_i64().unwrap_or(1));
    let now = if unit == "day" { "today".to_string() } else { format!("this {unit}") };
    let side = if dir == "past" { "last" } else { "next" };
    let with = r["current"] == true;
    match (dir, n) {
        ("this", _) => now,
        ("past", 1) if !with && unit == "day" => "yesterday".into(),
        ("next", 1) if !with && unit == "day" => "tomorrow".into(),
        _ => format!("{side} {}{}", if n == 1 { unit.to_string() } else { format!("{n} {unit}s") }, if with { format!(" + {now}") } else { String::new() }),
    }
}
fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |a| a.to_uppercase().collect::<String>() + c.as_str())
}
/// Isi filter yang sedang dipakai, dalam beberapa kata.
fn spoken(v: &Value) -> String {
    if let Some(s) = v.as_str() {
        return s.into();
    }
    let args = v["args"].as_array().cloned().unwrap_or_default();
    let one = |v: &Value| match v {
        Value::String(s) if s.len() >= 10 && crate::format::pieces(s).is_some() => date(s, None, false),
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "Yes" } else { "No" }.into(),
        Value::Null => "empty".into(),
        v => v.to_string(),
    };
    let first = args.first().map(&one).unwrap_or_default();
    match (v["op"].as_str().unwrap_or_default(), args.len()) {
        ("rel", _) => relative(&args[0]),
        ("=", 0..=2) => args.iter().map(one).collect::<Vec<_>>().join(" or "),
        ("=", n) => format!("{first} and {} more", n - 1),
        ("!=", n) => format!("not {first}{}", if n > 1 { format!(" and {} more", n - 1) } else { String::new() }),
        ("between", 2..) => format!("{first} \u{2013} {}", one(&args[1])),
        ("on", _) => first,
        ("bucket", 2..) => args[1].as_str().map_or(String::new(), |s| date(s, args[0].as_str(), false)),
        ("is_null" | "is_empty", _) => "empty".into(),
        ("not_null" | "not_empty", _) => "not empty".into(),
        (">", _) => format!("greater than {first}"),
        (">=", _) => format!("at least {first}"),
        ("<", _) => format!("less than {first}"),
        ("<=", _) => format!("at most {first}"),
        (op, _) => format!("{} {first}", op.replace('_', " ")),
    }
}

/// Satu saringan dashboard. Pilihannya ditampilkan sebagai menu.
fn filter(sh: Shell, x: Value, picked: Signal<Picked>) -> AnyElement {
    let (id, name) = (x["id"].as_str().unwrap_or_default().to_string(), x["name"].as_str().unwrap_or_default().to_string());
    let x = Rc::new(x);
    let list: Signal<Rc<Vec<Value>>> = signal(Rc::new(Vec::new()));
    let listed = x["type"] != "date" && x["type"] != "unit";
    if let (true, Some(f)) = (listed, x["field"].as_i64()) {
        spawn(async move {
            if let Ok(v) = get::<Value>(format!("/api/fields/{f}/values?q=")).await {
                list.set(Rc::new(v["values"].as_array().cloned().unwrap_or_default()));
            }
        });
    }
    dynamic(move || {
        let (id, x, name) = (id.clone(), x.clone(), name.clone());
        let now = picked.with(|m| m.get(&id).filter(|v| filled(v)).cloned());
        let set = {
            let id = id.clone();
            move |v: Option<Value>| picked.update(|m| match v {
                Some(v) => _ = m.insert(id.clone(), v),
                None => _ = m.remove(&id),
            })
        };
        let open = {
            let (now, set) = (now.clone(), set.clone());
            move |e: &PressEvent| {
                let item = |name: String, on: bool, v: Option<Value>| {
                    let set = set.clone();
                    choice(name, on, move || set(v.clone()))
                };
                let mut items = Vec::new();
                if x["type"] == "unit" {
                    items.extend(UNITS.map(|(k, l)| item(l.into(), now.as_ref().and_then(Value::as_str).unwrap_or_default() == k, Some(k).filter(|k| !k.is_empty()).map(Value::from))));
                } else if x["type"] == "date" {
                    items.push(item("All time".into(), now.is_none(), None));
                    for group in QUICK {
                        items.push(Row::Line);
                        items.extend(group.iter().map(|(dir, n, unit)| {
                            let r = if *dir == "this" { json!({ "dir": dir, "unit": unit }) } else { json!({ "dir": dir, "n": n, "unit": unit }) };
                            let on = now.as_ref().is_some_and(|v| v["op"] == "rel" && relative(&v["args"][0]) == relative(&r));
                            item(cap(&relative(&r)), on, Some(json!({ "op": "rel", "args": [r] })))
                        }));
                    }
                } else {
                    let had: Vec<Value> = now.as_ref().filter(|v| v["op"] == "=").and_then(|v| v["args"].as_array().cloned()).unwrap_or_default();
                    items.push(item("All".into(), now.is_none(), None));
                    items.push(Row::Line);
                    for v in untracked(|| list.get()).iter().take(60) {
                        let on = had.contains(v);
                        let next: Vec<Value> = if on { had.iter().filter(|h| *h != v).cloned().collect() } else { had.iter().cloned().chain([v.clone()]).collect() };
                        items.push(item(v.as_str().map_or(v.to_string(), str::to_string), on, (!next.is_empty()).then(|| json!({ "op": "=", "args": next }))));
                    }
                }
                sh.menu_under(e, 0.0, 34.0, false, items);
            }
        };
        let on = now.is_some();
        row().h(p(34.0)).rounded(p(8.0)).flex_none().bg(if on { CARD } else { WELL }).border(p(1.0)).border_color(if on { ACTION } else { WELL }).hover(|s| s.bg(WASH))
            .child(row().h_full().pl(p(12.0)).pr(p(if on { 6.0 } else { 10.0 })).gap(p(7.0)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label(name.clone()).on_press(move |e: &PressEvent| open(e))
                .child(say(name, 600, 14.0, 21.0).text_color(if on { INK2 } else { INK }))
                .when_some(now, |v, now| v.child(say(spoken(&now), 650, 14.0, 21.0).truncate().max_w(p(300.0))))
                .child(icon("chevDown", 13.0)))
            .when(on, |v| v.child(tool("Clear", 26.0, icon("x", 12.0)).mr(p(3.0)).on_press(move || set(None))))
    })
}

/// Satu kotak: judul bagian, catatan, atau kartu.
fn tile(sh: Shell, c: Cell, at: Memo<Spot>, b: Rc<Board>, picked: Signal<Picked>, board: Option<i64>) -> AnyElement {
    let t = c.tile.clone();
    let words = t.opts["text"].as_str().unwrap_or_default().to_string();
    match t.kind.as_str() {
        "heading" => row().size_full().child(say(words, 700, 17.0, 23.0).letter_spacing(p(-0.17)).truncate()).into_element(),
        "text" => frame().child(scroll().flex_1().child(view().px(p(16.0)).py(p(13.0)).gap(p(8.0)).children(note(&words)))).into_element(),
        _ => card(sh, c, at, b, picked, board),
    }
}
/// Catatan. Yang dikenali hanya judul, daftar, dan paragraf; tanda lainnya dibuang.
fn note(words: &str) -> Vec<Text> {
    words.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| {
        let plain = |s: &str| s.replace("**", "").replace("__", "").replace('`', "");
        match (l.trim_start_matches('#'), l.strip_prefix("- ").or(l.strip_prefix("* "))) {
            (rest, _) if rest.len() < l.len() => say(plain(rest.trim()), 700, 16.0, 22.0),
            (_, Some(rest)) => say(format!("\u{2022} {}", plain(rest)), 450, 14.0, 21.0),
            _ => say(plain(l), 450, 14.0, 21.0),
        }
    }).collect()
}
fn frame() -> View {
    view().size_full().bg(TILE).border(p(1.0)).border_color(LINE).rounded(p(12.0)).overflow_hidden()
}

fn card(sh: Shell, c: Cell, at: Memo<Spot>, b: Rc<Board>, picked: Signal<Picked>, board: Option<i64>) -> AnyElement {
    let Some(card) = c.tile.card.clone() else { return frame().into_element() };
    let title = c.tile.opts["title"].as_str().filter(|s| !s.is_empty()).unwrap_or(&card.name).to_string();
    let state = c.state;
    // Pertanyaannya dibuka dengan saringan yang sama hanya kalau memang tidak ada saringan yang dipakai.
    let body = {
        let (tile, b) = (c.tile.clone(), b.clone());
        move || picked.with_untracked(|m| asked(&tile, &b.params, m).0)
    };
    // Dibuka dengan saringan yang sama seperti yang sedang tampil.
    let open = {
        let (card, body) = (card.clone(), body.clone());
        move || {
            let now = body();
            let plain = now["filters"].as_array().is_none_or(Vec::is_empty) && now["vars"].as_object().is_none_or(|v| v.is_empty()) && now["unit"].is_null();
            // Yang ditulis dengan SQL masih dibuka di browser.
            match card.id {
                Some(id) if card.ask["native"].is_object() && plain => sh.web(&format!("/ask/{id}")),
                Some(id) if card.ask["native"].is_object() => sh.web(&format!("/ask/{id}#{}", pack(&json!({ "ask": card.ask, "viz": card.viz, "vars": now["vars"] })))),
                Some(id) if plain => sh.hop(Page::card(id)),
                _ => sh.hop(Page::query(merged(&card, &now), card.viz.clone())),
            }
        }
    };
    // Kartu yang diatur membuka dashboard lain langsung pindah ke sana, tanpa menu.
    let jump = c.tile.opts["jump"].clone();
    let goal = move || {
        let to = jump["board"].as_i64()?;
        sh.library.with(|l| match l {
            None => Some((to, "the linked dashboard".to_string())),
            Some(l) => l.iter().find(|x| x.kind == "board" && x.id == to && x.trashed_at.is_none()).map(|x| (to, x.name.clone())),
        })
    };
    let go: Rc<dyn Fn(&Dot, Option<&[Value]>)> = {
        let (tile, b) = (c.tile.clone(), b.clone());
        Rc::new(move |dot, row| {
            let jump = &tile.opts["jump"];
            if let (Some(to), Some(chart)) = (jump["board"].as_i64(), state.with_untracked(|s| s.chart.clone())) {
                let from = picked.with_untracked(|m| leap(jump, dot, row, &chart.res, &b.params, m));
                sh.go(Page::Board(to, Rc::new(from)));
            }
        })
    };
    let click: Click = {
        let (card, body, tile, b, goal, go) = (card.clone(), body.clone(), c.tile.clone(), b.clone(), goal.clone(), go.clone());
        Rc::new(move |dot, row, (x, y)| {
            if untracked(&goal).is_some() {
                return go(dot, row);
            }
            let Some(chart) = state.with_untracked(|s| s.chart.clone()) else { return };
            let (res, ask) = (&chart.res, merged(&card, &body()));
            let mut rows = paths(sh, ask, &chart, dot, (x, y));
            if rows.is_empty() || dot.dims.is_empty() && row.is_none() {
                return;
            }
            // Titik yang diklik bisa langsung jadi saringan seluruh dashboard.
            let all = fills(&b.params, &tile.opts["maps"], res, dot);
            let mut own: Vec<Row> = all.into_iter().map(|(id, name, v)| item("filter", format!("Filter dashboard: {name}"), move || picked.update(|m| _ = m.insert(id.clone(), v.clone())))).collect();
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
    let (drills, groups) = (query.is_object(), some("aggs") || some("groups"));
    let menu: Rc<dyn Fn(&PressEvent, bool)> = {
        let (card, body, title, open, goal, go) = (card.clone(), body.clone(), title.clone(), open.clone(), goal.clone(), go.clone());
        Rc::new(move |e, kpi| {
            let mut rows = Vec::new();
            if let (true, Some((_, name))) = (kpi, untracked(&goal)) {
                let go = go.clone();
                rows.push(item("board", format!("Open \u{201c}{name}\u{201d}"), move || go(&Dot::default(), None)));
            }
            rows.push(item("expand", if card.id.is_none() || board.is_none() { "Open as question" } else { "Open question" }, open.clone()));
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
            rows.extend([Row::Line, Row::Title("Download all rows".into())]);
            for (format, name) in [("xlsx", "Excel (.xlsx)"), ("csv", "CSV")] {
                let mut ask = body();
                (ask["format"], ask["name"]) = (format.into(), title.clone().into());
                rows.push(item("download", name, move || save(sh, ask.clone())));
            }
            sh.menu_under(e, 28.0, 28.0, true, rows);
        })
    };
    let info = card.description.clone().unwrap_or_default();
    let look = signal(false);
    let bar = {
        let (title, open, menu, goal) = (title.clone(), open.clone(), menu, goal.clone());
        move |w: Option<f64>, tiny: bool| {
            let missed = state.with(|s| s.missed.join(", "));
            let kpi = w.is_none();
            let (menu, open) = (menu.clone(), open.clone());
            let more = move |e: &PressEvent| menu(e, kpi);
            let to = goal().filter(|_| !kpi).map(|g| g.1);
            let name = if tiny { say(title.clone(), 650, 12.5, 14.0).number_of_lines(2u32) } else { say(title.clone(), 650, 14.0, if kpi { 22.0 } else { 21.0 }).truncate() };
            // Di kartu angka, tombolnya baru mengambil tempat saat kartunya ditunjuk.
            let seen = move || look.get();
            row().flex_grow(1.0).flex_shrink(1.0).min_w(p(0.0)).gap(p(if kpi { 6.0 } else { 7.0 })).when_some(w, |v, w| v.max_w(p(w)))
                .child(name.flex_shrink(1.0).cursor_pointer().hover(|s| s.text_color(LINK)).on_press(open))
                .when(!info.is_empty(), |v| v.child(view().text_color(INK3).tooltip(hint(&info)).child(icon("info", 14.0))))
                .when(!missed.is_empty(), |v| v.child(view().text_color(WARN).tooltip(hint(&format!("Not affected by: {missed}"))).child(icon("eyeOff", 14.0))))
                .when_some(to, |v, to| v.child(view().text_color(INK3).tooltip(hint(&format!("Click a value to open \u{201c}{to}\u{201d}"))).child(icon("link", 14.0))))
                .child(view().flex_grow(1.0))
                .child(view().w(move || p(if kpi && !seen() { 0.0 } else { 28.0 })).ml(p(if kpi { -4.0 } else { 0.0 })).h(p(28.0)).flex_none().overflow_hidden().opacity(move || if seen() { 1.0f32 } else { 0.0f32 }).child(tool("More", 28.0, icon("more", 16.0)).on_press(move |e: &PressEvent| more(e))))
        }
    };
    let hover = Hover::new(sh);
    frame().on_mouse_enter(move |_: &MouseEvent| look.set(true)).on_mouse_leave(move |_: &MouseEvent| look.set(false)).child(dynamic(move || {
        let s = state.get();
        let (_, _, w, h) = at.get();
        let leaps = goal().is_some();
        hover.click.set(Some(click.clone()).filter(|_| leaps || drills));
        let tiny = w <= 210.0;
        let kpi = s.chart.as_ref().filter(|c| is_kpi(&c.opts.kind) && !c.res.rows.is_empty()).cloned();
        if let Some(c) = kpi {
            let go = go.clone();
            return figure(c, w, h, tiny, hover, &bar, leaps.then(|| Rc::new(move || go(&Dot::default(), None)) as Rc<dyn Fn()>));
        }
        let flat = !card.trashed && s.chart.as_ref().is_some_and(|c| c.opts.kind == "table" || c.opts.kind == "pivot" && !c.res.rows.is_empty());
        let body = match (&s.chart, &s.error) {
            _ if card.trashed => empty("", "This question is in the trash", ""),
            (None, Some(e)) => empty("", "This card could not be loaded", &e.message).p(p(10.0)),
            (None, None) => loading(),
            // Tabel memakai seluruh lebar kartunya.
            (Some(c), _) if flat => if c.opts.kind == "table" { table(sh, c, w - 2.0, h - 45.0, Some(click.clone()).filter(|_| leaps || groups), None) } else { pivot(sh, c, w - 2.0, h - 45.0, Some(click.clone()).filter(|_| leaps || drills)) },
            (Some(c), _) => plotted(c, w - 32.0, h - 56.0, hover),
        };
        view().size_full()
            .child(row().h(p(37.0)).pt(p(9.0)).pl(p(15.0)).pr(p(9.0)).flex_none().child(bar(Some(w - 26.0), tiny)))
            .child(view().flex_1().pt(p(if flat { 6.0 } else { 4.0 })).pl(p(if flat { 0.0 } else { 15.0 })).child(body))
    })).into_element()
}

/// Simpan semua barisnya ke folder Downloads.
pub fn save(sh: Shell, ask: Value) {
    spawn(async move {
        match post::<Value>("/api/export/save", ask).await {
            Ok(v) => {
                let (text, id) = (format!("Saved to {}: {}", v["folder"].as_str().unwrap_or("Downloads"), v["name"].as_str().unwrap_or_default()), v["id"].clone());
                sh.toast(text, false, Some(("Show in folder", Rc::new(move || {
                    let id = id.clone();
                    spawn(async move {
                        if let Err(e) = post::<Value>("/api/export/reveal", json!({ "id": id })).await {
                            sh.failed(&e);
                        }
                    });
                }))));
            }
            Err(e) => sh.failed(&e),
        }
    });
}

/// Yang diklik, baris tabelnya kalau ada, dan letaknya di jendela.
pub type Click = Rc<dyn Fn(&Dot, Option<&[Value]>, (f64, f64))>;
/// Apa yang sedang ditunjuk di satu kartu, dan deret mana yang disembunyikan.
#[derive(Clone, Copy)]
pub struct Hover {
    sh: Shell,
    pub act: Signal<Option<Act>>,
    off: Signal<Rc<Off>>,
    pub click: Signal<Option<Click>>,
}
impl Hover {
    pub fn new(sh: Shell) -> Hover {
        Hover { sh, act: signal(None), off: signal(Rc::new(Off::new())), click: signal_with(None, SignalEquals::Never) }
    }
    fn over(&self, find: &Option<Find>, e: &MouseEvent) {
        let hit = find.as_ref().and_then(|f| f(e.position.x.0 as f64, e.position.y.0 as f64));
        let (x, y) = (e.page_position.x.0 as f64, e.page_position.y.0 as f64);
        self.act.set(hit.as_ref().map(|h| h.act));
        self.sh.hint.set(hit.and_then(|h: Hit| h.tip).map(|t| Hint { x, y, tip: Rc::new(t) }));
    }
    fn leave(&self) {
        self.act.set(None);
        self.sh.hint.set(None);
    }
    fn press(&self, find: &Option<Find>, e: &PressEvent) {
        let Some(hit) = find.as_ref().and_then(|f| f(e.position.x.0 as f64, e.position.y.0 as f64)) else { return };
        if let (Some(dot), Some(click)) = (&hit.dot, self.click.get_untracked()) {
            self.leave();
            click(dot, None, (e.page_position.x.0 as f64, e.page_position.y.0 as f64 + 4.0));
        }
        if let Some(key) = hit.toggle {
            self.off.update(|o| {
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
        let (a, b) = (Rc::new(find), self);
        let c = a.clone();
        view().w(p(w)).h(p(h)).flex_none().on_mouse_move(move |e: &MouseEvent| b.over(&a, e)).on_mouse_leave(move |_: &MouseEvent| b.leave()).on_press(move |e: &PressEvent| b.press(&c, e))
            .child(canvas(move || paint(dark())).w(p(w)).h(p(h)).pointer_events(PointerEvents::None))
    }
}

/// Gambar terakhir satu kartu. Dihitung sekali untuk semua bagiannya setiap kali yang ditunjuk berganti.
struct Sheet {
    chart: Rc<Chart>,
    w: f64,
    h: f64,
    off: Rc<Off>,
    last: RefCell<Option<(Option<Act>, Rc<Vec<Part>>)>>,
}
impl Sheet {
    fn at(&self, act: Option<Act>) -> Rc<Vec<Part>> {
        let mut last = self.last.borrow_mut();
        match &*last {
            Some((a, parts)) if *a == act => parts.clone(),
            _ => {
                let parts = Rc::new(draw(&self.chart, self.w, self.h, act, &self.off));
                *last = Some((act, parts.clone()));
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
        let sheet = Rc::new(Sheet { chart: chart.clone(), w, h, off: on.off.get(), last: RefCell::default() });
        let parts = sheet.at(None);
        parts.iter().enumerate().map(|(i, part)| {
            let sheet = sheet.clone();
            let tall = part.tall.max(part.h);
            let area = on.area(part.find.clone(), w, tall, move |dark| sheet.at(on.act.get()).get(i).map_or(Painter::new(), |p| p.sketch.painter(dark)));
            let spot = view().absolute().left(p(0.0)).top(p(part.y)).w(p(w)).h(p(part.h));
            if tall > part.h + 0.5 { spot.child(scroll().size_full().on_scroll(move |_: &ScrollEvent| on.leave()).child(area)) } else { spot.child(area) }
        }).collect::<Vec<View>>()
    }))
}

/// Kartu yang isinya satu angka. Ikon dan garis kecilnya sejajar dengan judul.
fn figure(c: Rc<Chart>, w: f64, h: f64, tiny: bool, on: Hover, bar: &impl Fn(Option<f64>, bool) -> View, go: Option<Rc<dyn Fn()>>) -> View {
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
    let spark = k.spark.filter(|_| iw > 210.0);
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
    fn tiles_fill_the_page_and_stack_when_it_is_narrow() {
        let t = |x, y, w, h| Tile { kind: "card".into(), x, y, w, h, ..Tile::default() };
        let tiles = [t(0, 0, 6, 4), t(6, 0, 18, 4), t(0, 4, 24, 5)];
        let (wide, tall) = place(&tiles, 1232.0);
        assert_eq!(wide[0], (0.0, 0.0, 299.0, 164.0));
        assert_eq!(wide[1].0 + wide[1].2, 1232.0);
        assert_eq!(tall, 9.0 * ROW - GAP);
        let (slim, tall) = place(&[t(0, 0, 6, 4), t(6, 0, 6, 5), t(0, 5, 24, 5)], 600.0);
        assert_eq!((slim[0].2, slim[1].0, slim[2].1), (294.0, 306.0, 220.0));
        assert_eq!(tall, 220.0 + 208.0);
    }

    #[test]
    fn filters_are_spoken_in_a_few_words() {
        assert_eq!(spoken(&json!({ "op": "rel", "args": [{ "dir": "past", "n": 3, "unit": "month" }] })), "last 3 months");
        assert_eq!(spoken(&json!({ "op": "rel", "args": [{ "dir": "past", "n": 1, "unit": "day" }] })), "yesterday");
        assert_eq!(spoken(&json!({ "op": "=", "args": ["Bali", "Medan", "Solo"] })), "Bali and 2 more");
        assert_eq!(spoken(&json!({ "op": "between", "args": ["2026-01-02", "2026-02-03"] })), "2 Jan 2026 \u{2013} 3 Feb 2026");
        assert_eq!(cap("this week"), "This week");
    }
}
