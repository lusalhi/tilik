//! Beranda.
use crate::app::{Page, Shell};
use crate::data::{Item, Schema, Source, get};
use crate::folder::share;
use crate::format::{ago, count};
use crate::look::*;
use crate::soft::*;
use crate::ui::*;
use nsh_core::prelude::*;
use std::rc::Rc;

const GAP: f64 = 10.0;

pub fn sign(x: &Item) -> &'static str {
    match (x.kind.as_str(), x.shape.as_deref().unwrap_or("table")) {
        ("folder", _) => "folder",
        ("board", _) => "board",
        ("deck", _) => "layers",
        (_, "box") => "spread",
        (_, "share") => "stacked",
        (_, s) => ["table", "number", "trend", "gauge", "line", "area", "bar", "combo", "row", "pie", "waterfall", "scatter", "funnel", "flow", "heat", "map", "pivot"].into_iter().find(|k| *k == s).unwrap_or("table"),
    }
}
pub fn kind(x: &Item) -> &'static str {
    match x.kind.as_str() {
        "board" => "Dashboard",
        "deck" => "Slides",
        "folder" => "Folder",
        _ => "Peek",
    }
}
fn plate(mark: &str, ink: AdaptiveColor, back: AdaptiveColor) -> View {
    row().w(p(34.0)).h(p(34.0)).flex_none().rounded(p(8.0)).justify_center().bg(back).text_color(ink).child(icon(mark, 17.0))
}
/// Tinta dan latar ikon menurut jenisnya, supaya dashboard, slide, dan folder terbaca sekilas di antara peek.
fn tint(kind: &str) -> (AdaptiveColor, AdaptiveColor) {
    match kind {
        "folder" => (WARN, WARN_WASH),
        "board" => (LINK, NOTE_WASH),
        "deck" => (SPOT, fade(SPOT, 0.15, 0.2)),
        // Lebih gelap dari latar yang sedang ditunjuk, atau lebih terang di mode gelap, supaya kotaknya tidak hilang di sana.
        _ => (INK2, AdaptiveColor::new(WASH.light, NOOK.dark)),
    }
}
pub fn badge(x: &Item) -> View {
    let (ink, back) = tint(&x.kind);
    plate(sign(x), ink, back)
}
/// Ikon untuk yang bukan isi Library, misalnya sumber data.
pub fn plain(mark: &str) -> View {
    let (ink, back) = tint("");
    plate(mark, ink, back)
}

/// Satu pilihan: ikon, nama, dan keterangannya.
fn pick(w: f64, mark: View, name: &str, note: String, go: impl Fn() + 'static) -> View {
    row().w(p(w)).gap(p(12.0)).px(p(13.0)).py(p(11.0)).rounded(p(12.0)).border(p(1.0)).border_color(LINE).bg(TILE).soft().hover(|s| s.bg(fade(WASH, 0.55, 0.55))).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Link).label(name.to_string()).on_press(move || go())
        .child(mark)
        .child(view().flex_1().child(say(name.to_string(), 650, 14.0, 21.0).truncate()).child(say(note, 450, 12.0, 18.0).text_color(INK2).truncate()))
}
fn section(title: &'static str, note: &'static str, list: Vec<View>) -> View {
    view().mt(p(30.0)).child(say(title, 700, 16.0, 21.6))
        .when(!note.is_empty(), |v| v.child(say(note, 450, 14.0, 21.0).text_color(INK2).mt(p(4.0))))
        .child(view().flex_row().flex_wrap().gap(p(GAP)).mt(p(10.0)).children(list))
}

/// Tabel yang pantas dibuatkan ringkasan: id, nama, dan keterangannya.
/// Yang kedua: belum ada satu tabel pun. Kalau mesinnya tidak menjawab, itu belum tentu benar.
async fn suggested() -> (Vec<(i64, String, String)>, bool) {
    let Ok(mut all) = get::<Vec<Source>>("/api/sources").await else { return (Vec::new(), false) };
    // Yang milik pengguna didahulukan daripada data contoh.
    all.sort_by_key(|s| s.kind == "sample");
    let bare = all.iter().all(|s| s.status == "error" || s.status == "ready" && s.tables == 0);
    let mut out = Vec::new();
    for s in all.iter().filter(|s| s.status == "ready") {
        let tables = get::<Schema>(format!("/api/sources/{}/schema", s.id)).await.unwrap_or_default().tables;
        for t in s.suggested.iter().take(4).filter_map(|id| tables.iter().find(|t| t.id == *id)) {
            out.push((t.id, t.label.clone(), t.row_count.map(|n| count(n, "row") + " \u{b7} ").unwrap_or_default() + &s.name));
        }
    }
    out.truncate(6);
    (out, bare)
}

pub fn home(sh: Shell) -> View {
    let (ideas, bare) = (signal(Rc::new(Vec::<(i64, String, String)>::new())), signal(false));
    sh.load_library();
    // Dibaca lagi setiap kali daftar isinya berubah, misalnya setelah data contohnya selesai dibuat.
    effect(move || {
        sh.library.with(|_| ());
        spawn(async move {
            let (all, none) = suggested().await;
            ideas.set(Rc::new(all));
            bare.set(none);
        });
    });
    let open = move |x: &Item| {
        let x = x.clone();
        move || sh.open(&x)
    };
    let starts = [("search", "", "Take a peek", "Pick a table, filter, summarize. No SQL needed.", "/peek"), ("sql", "", "Write SQL", "With variables you can change.", "/sql"), ("board", "board", "Build a dashboard", "Bring several charts together.", "/dashboard/new"), ("layers", "deck", "Make slides", "For PowerPoint or PDF, with your latest numbers.", "/slides/new"), ("upload", "", "Upload file", "Turn CSV or Excel into tables.", "/upload")];
    view().flex_1().child(vertical_scroll().flex_1().child(dynamic(move || {
        let w = (window().width.0 as f64 - 48.0).min(1032.0);
        // Kolomnya sebanyak yang muat, paling sempit 250.
        let cols = ((w + GAP) / (250.0 + GAP)).floor().max(1.0);
        let each = share(w, cols, GAP);
        let five = if w >= 900.0 { 5.0 } else if w >= 600.0 { 3.0 } else { 2.0 };
        let start = share(w, five, GAP);
        let lib = sh.library.get().unwrap_or_default();
        let making = sh.boot.with(|b| b.preparing);
        let live: Vec<&Item> = lib.iter().filter(|x| x.trashed_at.is_none()).collect();
        let stars = live.iter().filter(|x| x.starred).map(|x| pick(each, badge(x), &x.name, kind(x).into(), open(x))).collect::<Vec<_>>();
        let mut seen: Vec<&&Item> = live.iter().filter(|x| x.seen_at.is_some() && x.kind != "folder").collect();
        seen.sort_by(|a, b| b.seen_at.cmp(&a.seen_at));
        let seen = seen.into_iter().take(8).map(|x| pick(each, badge(x), &x.name, format!("{} \u{b7} {}", kind(x), ago(x.seen_at.as_deref().unwrap_or_default())), open(x))).collect::<Vec<_>>();
        let tables = ideas.get();
        let tables = tables.iter().map(|(id, name, note)| {
            let id = *id;
            pick(each, plate("sparkles", WARN, WARN_WASH), name, note.clone(), move || sh.go(Page::Summary(id)))
        }).collect::<Vec<_>>();
        view().w(p(w)).self_center().pt(p(28.0)).pb(p(80.0))
            .child(say("What do you want to look at?", 700, 27.0, 33.75).letter_spacing(p(-0.54)).mt(p(10.0)).mb(p(18.0)))
            .child(view().flex_row().flex_wrap().gap(p(GAP)).children(starts.map(|(mark, kind, name, note, path)| {
                let (ink, back) = tint(kind);
                // Yang tersisa di baris terakhir melebar, supaya tidak ada tempat kosong di sebelahnya.
                view().w(p(start)).flex_grow(1.0).p(p(16.0)).gap(p(2.0)).rounded(p(12.0)).border(p(1.0)).border_color(LINE).bg(TILE).soft().hover(|s| s.bg(fade(WASH, 0.55, 0.55))).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Link).label(name).on_press(move || match path {
                    "/upload" => crate::upload::pick(sh),
                    "/peek" => sh.go(Page::query(serde_json::Value::Null, serde_json::Value::Null)),
                    "/sql" => sh.go(Page::sql(None)),
                    "/slides/new" => sh.go(Page::NewSlides(None)),
                    _ => sh.go(Page::NewBoard),
                })
                    .child(plate(mark, ink, back).mb(p(10.0)))
                    .child(say(name, 650, 14.5, 21.75))
                    .child(say(note, 450, 13.0, 18.2).text_color(INK2))
            })))
            .when(making, |v| v.child(row().gap(p(9.0)).mt(p(22.0)).text_color(INK2).child(spinner(14.0)).child(say("Preparing the sample data. This takes a few seconds.", 450, 14.0, 21.0))))
            .when(bare.get() && !making, |v| v.child(empty("database", "No data yet", "Connect PostgreSQL, MySQL, Oracle, SQLite, or DuckDB, or upload CSV and Excel files.").child(button(Kind::Main, "", "Connect database").mt(p(9.0)).on_press(move || sh.go(Page::Data)))))
            .when(!stars.is_empty(), |v| v.child(section("Starred", "", stars)))
            .when(!tables.is_empty(), |v| v.child(section("Automatic summaries", "One click makes a dashboard with an overview of the table.", tables)))
            .when(!seen.is_empty(), |v| v.child(section("Recently opened", "", seen)))
    })))
}
