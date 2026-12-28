//! Dialog pertanyaan: simpan, riwayat versi, tambah ke dashboard, dan rincian satu baris.
use crate::app::{Page, Shell};
use crate::copies::WHY;
use crate::data::{Card, Col, Fail, Res, get, post, put};
use crate::folder::places;
use crate::format::{Fmt, ago, num, show, when};
use crate::hunt::{Entry, Section, hunt, link, tap};
use crate::look::*;
use crate::over::{Go, away, select};
use crate::query::{Book, mark};
use crate::soft::*;
use crate::tabs::split;
use crate::ui::*;
use nsh_core::element::input;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::rc::Rc;

/// Pekerjaan yang tidak ikut berhenti saat dialognya ditutup.
pub fn work(f: impl Future<Output = ()> + 'static) {
    Owner::detached().run(|| _ = spawn(f));
}

/// Isi awal formulir simpan. folder kosong: folder yang terakhir dipakai.
pub struct Meta {
    /// "peek" atau "dashboard".
    pub what: &'static str,
    pub name: String,
    pub about: Option<String>,
    pub folder: Option<Option<i64>>,
    /// Hasilnya disimpan sebagai salinan di komputer ini. Kosong: tidak ditawarkan.
    pub keep: Option<bool>,
}
thread_local! { static LAST: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) }; }
/// save dipanggil dengan nama, keterangan, dan foldernya, lalu pilihan salinannya kalau diubah. Dialognya ditutup oleh pemanggil setelah berhasil.
pub fn save_form(sh: Shell, title: &'static str, m: Meta, save: impl Fn(Value, Option<bool>) + 'static) {
    let (m, save) = (Rc::new(m), Rc::new(save));
    sh.dialog(title, 460.0, move || {
        let (name, about) = (signal(m.name.clone()), signal(m.about.clone().unwrap_or_default()));
        let folder = signal(m.folder.unwrap_or_else(|| LAST.get()));
        let (start, keep) = (m.keep.unwrap_or(false), signal(m.keep.unwrap_or(false)));
        let all = sh.library.get_untracked().unwrap_or_default();
        let save = save.clone();
        let go: Go = Rc::new(move || {
            let (n, a, f) = (name.get_untracked().trim().to_string(), about.get_untracked().trim().to_string(), folder.get_untracked());
            if !n.is_empty() {
                LAST.set(f);
                save(json!({ "name": n, "description": if a.is_empty() { Value::Null } else { a.into() }, "folder_id": f }), Some(keep.get_untracked()).filter(|k| *k != start));
            }
        });
        let (enter, press) = (go.clone(), go);
        let body = view().gap(p(13.0))
            .child(field("Name", typed(name, "", true, move || away(&enter))))
            .child(field("Description", view().px(p(11.0)).py(p(7.0)).rounded(p(8.0)).border(p(1.0)).border_color(EDGE).bg(CARD).soft().hover(|s| s.border_color(INK3)).focus_within(|s| s.border_color(FOCUS))
                .child(input().multiline(true).min_h(p(63.0)).max_h(p(160.0)).font_family(SANS).font_weight(FontWeight(450)).text_size(p(14.0)).line_height(p(21.0)).text_color(INK).placeholder(format!("Optional. Describe this {} for later.", m.what)).placeholder_color(move || if dark() { INK3.dark } else { INK3.light }).default_value(about.get_untracked()).on_change(move |t: &str| about.set(t.to_string())))))
            .child(field("Folder", select(sh, "Folder", move || folder.get(), places(&all, None), move |v| folder.set(v))))
            .when(m.keep.is_some(), |v| v.child(view().child(check("Keep a copy on this computer", move || keep.get(), move |on| keep.set(on)).mx(p(-9.0))).child(say(WHY, 450, 12.5, 18.75).text_color(INK2).pl(p(24.0)))));
        (body, vec![button(Kind::Bare, "", "Cancel").on_press(move || sh.dialog.set(None)), wait(button(Kind::Main, "", "Save"), move || name.with(|n| !n.trim().is_empty())).on_press(move || away(&press))])
    });
}

// Riwayat versi

const PARTS: [(&str, &str); 20] = [("name", "name"), ("description", "description"), ("data", "data"), ("formulas", "formulas"), ("filters", "filters"), ("summary", "summary"), ("sorting", "sorting"), ("sql", "SQL"), ("variables", "variables"), ("display", "display"), ("clicks", "click actions"), ("titles", "card titles"), ("tabs", "tabs"), ("layout", "layout"), ("text", "text"), ("template", "template"), ("slides", "slides"), ("order", "slide order"), ("content", "what is on the slides"), ("notes", "notes")];
fn listed(l: &[String]) -> String {
    match l {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}
/// Satu kalimat tentang apa yang berubah di sebuah versi dibanding versi sebelumnya.
fn told(v: &Value) -> String {
    let Some(changes) = v["changes"].as_array() else { return "Oldest version".into() };
    let names = |k: &str| v[k].as_array().into_iter().flatten().filter_map(Value::as_str).map(|n| format!("\"{n}\"")).collect::<Vec<_>>();
    let cards = |l: Vec<String>| if l.len() > 3 { format!("{} cards", l.len()) } else { listed(&l) };
    let (added, removed) = (names("added"), names("removed"));
    let parts: Vec<String> = changes.iter().filter_map(Value::as_str).filter_map(|c| PARTS.iter().find(|x| x.0 == c)).map(|x| x.1.to_string()).collect();
    let all: Vec<String> = [("added", cards(added)), ("removed", cards(removed)), ("changed", listed(&parts))].into_iter().filter(|x| !x.1.is_empty()).map(|(w, l)| format!("{w} {l}")).collect();
    if all.is_empty() {
        return "Small changes".into();
    }
    let t = all.join("; ");
    t[..1].to_uppercase() + &t[1..]
}
/// Daftar versi. Versi yang dipilih dibuka dulu, belum langsung dikembalikan.
pub fn history(sh: Shell, kind: &'static str, id: i64, open: impl Fn(Value) + 'static) {
    let open = Rc::new(open);
    work(async move {
        let all = match get::<Vec<Value>>(format!("/api/versions/{kind}/{id}")).await {
            Ok(v) => Rc::new(v),
            Err(e) => return sh.failed(&e),
        };
        sh.dialog("Version history", 520.0, move || {
            let busy = signal(None::<i64>);
            let mut rows = Vec::new();
            for (i, v) in all.iter().enumerate() {
                let (at, n) = (v["at"].as_str().unwrap_or_default().to_string(), v["id"].as_i64());
                let mut note = if all.len() > 1 { told(v) } else { "Saved".into() };
                if i > 0 && v["name"] != all[i - 1]["name"] {
                    note = format!("\"{}\". {note}", v["name"].as_str().unwrap_or_default());
                }
                let line = row().gap(p(10.0)).px(p(10.0)).py(p(8.0)).rounded(p(8.0)).child(icon(if n.is_some() { "history" } else { "check" }, 16.0).text_color(INK3))
                    .child(view().flex_1().min_w(p(0.0)).child(say(when(&at), 550, 13.5, 20.0)).child(say(note, 450, 12.5, 18.75).text_color(INK2)));
                rows.push(match n {
                    None => line.child(tag("Current")),
                    Some(n) => {
                        let open = open.clone();
                        line.cursor_pointer().soft().hover(|s| s.bg(WASH)).focusable(true).accessible(true).role(AccessibilityRole::Button).label(when(&at))
                            .on_press(move || if busy.get_untracked().is_none() {
                                busy.set(Some(n));
                                let open = open.clone();
                                work(async move {
                                    match get::<Value>(format!("/api/versions/{kind}/{id}/{n}")).await {
                                        Ok(v) => open(v),
                                        Err(e) => sh.failed(&e),
                                    }
                                    if sh.dialog.with_untracked(|d| d.is_some()) {
                                        _ = busy.try_set(None);
                                    }
                                });
                            })
                            .child(dynamic(move || if busy.get() == Some(n) { spinner(14.0).into_element() } else { say(ago(&at), 450, 12.5, 18.75).text_color(INK3).into_element() }))
                    }
                });
            }
            let alone = rows.len() == 1;
            let pace = if kind == "deck" { "about every 10 minutes while you edit" } else { "each time you save a change" };
            (view().child(say("Open a version to look at it. Nothing changes until you restore it.", 450, 13.5, 20.25).text_color(INK2).mb(p(8.0))).child(view().mx(p(-10.0)).children(rows))
                .when(alone, |v| v.child(say(format!("No earlier versions yet. Tilik keeps one {pace}, up to 50."), 450, 14.0, 21.0).text_color(INK2).mt(p(8.0)))), vec![])
        });
    });
}

// Tambah ke dashboard

/// Taruh kartu baru di bawah semua kotak, atau di bawah isi satu tab. Kotak di tab sesudahnya ikut turun.
fn placed(tiles: &mut Vec<Value>, tab: Option<&str>, card: &Card) {
    let int = |t: &Value, k: &str| t[k].as_i64().unwrap_or(0);
    let (w, h) = if crate::model::is_kpi(card.viz["type"].as_str().unwrap_or_default()) { (6, 4) } else { (12, 8) };
    let mut heads: Vec<(i64, i64, String)> = tiles.iter().filter(|t| t["kind"] == "heading").filter_map(|t| Some((int(t, "y"), int(t, "h"), t["opts"]["tab"].as_str()?.to_string()))).collect();
    heads.sort();
    let at = tab.and_then(|id| heads.iter().position(|x| x.2 == id));
    // Kotak di atas judul tab pertama ikut tab pertama.
    let from = at.filter(|i| *i > 0).map_or(i64::MIN, |i| heads[i].0);
    let next = at.and_then(|i| heads.get(i + 1)).map(|x| x.0);
    let y = tiles.iter().filter(|t| int(t, "y") >= from && next.is_none_or(|n| int(t, "y") < n)).map(|t| int(t, "y") + int(t, "h")).max().unwrap_or(0);
    if let Some(n) = next.filter(|n| y + h > *n) {
        for t in tiles.iter_mut().filter(|t| int(t, "y") >= n) {
            t["y"] = (int(t, "y") + y + h - n).into();
        }
    }
    tiles.push(json!({ "kind": "card", "card_id": card.id, "x": 0, "y": y, "w": w, "h": h, "opts": {} }));
}
pub fn add_to_board(sh: Shell, card: Rc<Card>) {
    let add = move |mut b: Value, tab: Option<String>, card: Rc<Card>| work(async move {
        let mut tiles = b["tiles"].as_array().cloned().unwrap_or_default();
        for t in &mut tiles {
            crate::query::unset(t, "card");
        }
        placed(&mut tiles, tab.as_deref(), &card);
        b["tiles"] = tiles.into();
        let got = match b["id"].as_i64() {
            Some(id) => put(format!("/api/boards/{id}"), b.clone()).await,
            None => post("/api/boards", b.clone()).await,
        };
        match got {
            Ok(v) => {
                sh.load_library();
                sh.dialog.set(None);
                let id = v["id"].as_i64().unwrap_or(0);
                sh.toast(format!("Added to \"{}\".", b["name"].as_str().unwrap_or_default()), false, Some(("Open", Rc::new(move || sh.go(Page::Board(id, Rc::default()))))));
            }
            Err(e) => sh.failed(&e),
        }
    });
    let lib = sh.library.get_untracked().unwrap_or_default();
    sh.dialog("Add to dashboard", 420.0, move || {
        let (one, card) = (card.clone(), card.clone());
        let mut fresh = Entry::new("plus", "New dashboard", move || add(json!({ "name": one.name, "description": null, "folder_id": one.folder_id, "params": [], "tiles": [] }), None, one.clone()));
        fresh.more = "create".into();
        let items = lib.iter().filter(|x| x.kind == "board" && x.trashed_at.is_none()).map(|x| {
            let (id, card) = (x.id, card.clone());
            Entry::new("board", x.name.clone(), move || {
                let card = card.clone();
                work(async move {
                    let b = match get::<Value>(format!("/api/boards/{id}")).await {
                        Ok(b) => b,
                        Err(e) => return sh.failed(&e),
                    };
                    let tabs = split(&mut serde_json::from_value(b.clone()).unwrap_or_default());
                    if tabs.is_empty() {
                        return add(b, None, card);
                    }
                    sh.dialog("Add to which tab?", 420.0, move || {
                        (view().p(p(0.0)).mx(p(-10.0)).children(tabs.iter().map(|t| {
                            let (b, card, id) = (b.clone(), card.clone(), t.id.clone());
                            tap("tabs", t.text.clone(), None, move || add(b.clone(), Some(id.clone()), card.clone()))
                        })), vec![])
                    });
                });
            })
        }).collect();
        (flush(hunt(vec![Section { title: String::new(), sub: String::new(), items: vec![fresh] }, Section { title: "Dashboard".into(), sub: String::new(), items }], "Search dashboards", "No matches.", 360.0, None)), vec![])
    });
}
/// Daftar yang menyentuh tepi dialognya.
pub fn flush(v: View) -> View {
    view().mx(p(-22.0)).mb(p(-20.0)).border_t(p(1.0)).border_t_color(LINE2).child(v)
}

// Rincian satu baris

pub struct At {
    pub table: i64,
    /// Kunci barisnya. Kosong: hanya yang sudah terbaca yang bisa ditampilkan.
    pub pk: Value,
    pub known: Option<(Vec<Col>, Vec<Value>)>,
}
/// Semua isi satu baris, lengkap dengan data lain yang merujuk kepadanya.
pub fn record(sh: Shell, b: Rc<Book>, at: At) {
    work(async move {
        let t = b.table(at.table).cloned();
        let key = t.as_ref().and_then(|t| t.fields.iter().find(|f| f.semantic.as_deref() == Some("pk"))).map(|f| f.id).filter(|_| !at.pk.is_null());
        let only = |table: i64, field: i64| json!({ "db": b.source.id, "source": { "table": table }, "filters": [{ "col": { "field": field }, "op": "=", "args": [at.pk] }] });
        let got = match (key, at.known) {
            (Some(k), _) => {
                let mut q = only(at.table, k);
                q["limit"] = 1.into();
                match post::<Res>("/api/run", json!({ "ask": { "query": q } })).await {
                    Ok(mut r) if !r.rows.is_empty() => Ok((r.cols, r.rows.remove(0))),
                    Ok(_) => Err(Fail { message: "This row can't be found anymore.".into(), detail: None, code: 404 }),
                    Err(e) => Err(e),
                }
            }
            (_, Some(k)) => Ok(k),
            _ => Err(Fail { message: "This row can't be opened because its table has no key.".into(), detail: None, code: 0 }),
        };
        let (cols, row_) = match got {
            Ok(x) => x,
            Err(e) => return sh.failed(&e),
        };
        let label = t.as_ref().map_or("Row".to_string(), |t| t.label.clone());
        let id = if at.pk.is_null() { String::new() } else { format!(" #{}", at.pk.as_str().map_or_else(|| at.pk.to_string(), String::from)) };
        let name = cols.iter().position(|c| c.means("name")).and_then(|i| row_[i].as_str()).filter(|s| !s.is_empty()).map(String::from);
        // Tabel lain yang menunjuk ke baris ini: tulisannya, keterangannya, dan kuerinya.
        let near: Rc<Vec<(String, String, Value)>> = Rc::new(key.map_or(Vec::new(), |k| b.tables.iter().flat_map(|o| o.fields.iter().filter(move |f| f.fk_field == Some(k)).map(move |f| (o, f))).take(12).map(|(o, f)| {
            (o.label.clone(), if f.label == format!("{label} ID") { String::new() } else { format!("through {}", f.label) }, only(o.id, f.id))
        }).collect()));
        let (b, cols, row_) = (b.clone(), Rc::new(cols), Rc::new(row_));
        sh.dialog(name.unwrap_or_else(|| format!("{label}{id}")), 620.0, move || {
            let lines = cols.iter().zip(row_.iter()).map(|(c, v)| {
                let to = c.field_id.and_then(|f| b.field(f)).and_then(|(_, f)| b.field(f.fk_field?)).filter(|(_, f)| f.semantic.as_deref() == Some("pk")).map(|(t, _)| (t.id, t.label.clone()));
                let t = show(v, c, &Fmt::default());
                let value = match to {
                    _ if v.is_null() => view().child(say("empty", 450, 14.0, 21.0).text_color(INK3)),
                    Some((table, name)) => {
                        let (b, pk) = (b.clone(), v.clone());
                        row().gap(p(5.0)).child(link("", t, move || record(sh, b.clone(), At { table, pk: pk.clone(), known: None }))).child(say(format!("in {name}"), 450, 14.0, 21.0).text_color(INK2))
                    }
                    None => view().child(say(t, 550, 14.0, 21.0).selectable(true)),
                };
                view().flex_row().items_start().gap(p(14.0)).py(p(8.0)).border_b(p(1.0)).border_b_color(LINE2)
                    .child(row().w(p(190.0)).flex_none().gap(p(8.0)).text_color(INK2).child(icon(mark(c.semantic.as_deref(), &c.ty), 13.0)).child(say(c.label.clone(), 450, 14.0, 21.0).truncate().flex_shrink(1.0)))
                    .child(value.flex_1().min_w(p(0.0)))
            }).collect::<Vec<_>>();
            let counts: Vec<Signal<Option<Option<i64>>>> = near.iter().map(|_| signal(None)).collect();
            for (n, (_, _, q)) in counts.iter().copied().zip(near.iter()) {
                let mut q = q.clone();
                q["aggs"] = json!([{ "fn": "count" }]);
                spawn(async move { n.set(Some(post::<Res>("/api/run", json!({ "ask": { "query": q } })).await.ok().and_then(|r| r.rows.first()?.first()?.as_i64()))) });
            }
            let related = near.iter().zip(counts).map(|((name, sub, q), n)| {
                let q = q.clone();
                row().gap(p(10.0)).px(p(10.0)).py(p(6.0)).rounded(p(8.0)).cursor_pointer().soft().hover(|s| s.bg(WASH)).focusable(true).accessible(true).role(AccessibilityRole::Button).label(name.clone())
                    .opacity(move || if n.get() == Some(Some(0)) { 0.5f32 } else { 1.0 })
                    .on_press(move || if n.get_untracked() != Some(Some(0)) {
                        sh.hop(Page::query(json!({ "query": q }), json!({ "type": "table" })));
                    })
                    .child(icon("table", 16.0).text_color(INK3)).child(view().flex_1().child(say(name.clone(), 550, 13.5, 20.0)).when(!sub.is_empty(), |v| v.child(say(sub.clone(), 450, 12.5, 18.75).text_color(INK2))))
                    .child(say(move || SharedString::from(match n.get() {
                        None => "\u{2026}".to_string(),
                        Some(None) => "?".into(),
                        Some(Some(n)) => num(n as f64, 0, 0),
                    }), 700, 13.5, 20.0).tabular_nums())
            }).collect::<Vec<_>>();
            (view().children(lines).when(!related.is_empty(), |v| v.child(say("Related data", 700, 14.0, 21.0).mt(p(18.0)).mb(p(6.0))).child(view().rounded(p(8.0)).border(p(1.0)).border_color(LINE).p(p(4.0)).children(related))), vec![])
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_card_lands_below_the_others_in_its_tab() {
        let card = Card { id: Some(9), viz: json!({ "type": "number" }), ..Card::default() };
        let tile = |y: i64, h: i64| json!({ "kind": "card", "y": y, "h": h, "opts": {} });
        let tab = |y: i64, id: &str| json!({ "kind": "heading", "y": y, "h": 1, "opts": { "tab": id } });
        let ys = |l: &[Value]| l.iter().map(|t| t["y"].as_i64().unwrap()).collect::<Vec<_>>();
        let mut flat = vec![tile(0, 4), tile(4, 6)];
        placed(&mut flat, None, &card);
        assert_eq!((ys(&flat), &flat[2]["w"]), (vec![0, 4, 10], &json!(6)));
        let mut two = vec![tab(0, "a"), tile(1, 8), tab(9, "b"), tile(10, 5)];
        placed(&mut two, Some("a"), &card);
        assert_eq!(ys(&two), [0, 1, 13, 14, 9]);
        let mut last = vec![tab(0, "a"), tile(1, 8), tab(9, "b"), tile(10, 5)];
        placed(&mut last, Some("b"), &card);
        assert_eq!(ys(&last), [0, 1, 9, 10, 15]);
    }

    #[test]
    fn versions_are_described_in_one_sentence() {
        assert_eq!(told(&json!({ "changes": null })), "Oldest version");
        assert_eq!(told(&json!({ "changes": ["filters", "display"], "added": ["A"], "removed": [] })), "Added \"A\"; changed filters and display");
        assert_eq!(told(&json!({ "changes": [], "added": [], "removed": [] })), "Small changes");
    }
}
