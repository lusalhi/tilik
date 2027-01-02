//! Halaman data: daftar sumber, isi satu sumber, dan keterangan satu tabel.
use crate::app::{Page, Shell};
use crate::connect::{connect, engine, is_full};
use crate::copies::way;
use crate::data::{Col, Copied, Fail, Field, Origin, Schema, Source, Table, del, dropped, get, post, put};
use crate::folder::{broad, crumbs, header, list, sheet, title};
use crate::format::{Fmt, ago, count, date, num, show};
use crate::home::plain;
use crate::look::*;
use crate::query::mark;
use crate::over::{Row, dropdown, groups, item, risky, select};
use crate::soft::*;
use crate::ui::*;
use crate::upload::pick;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::rc::Rc;

/// Halaman yang menampilkan isi satu tabel.
pub fn browse(db: i64, table: i64) -> Page {
    Page::query(json!({ "query": { "db": db, "source": { "table": table } } }), Value::Null)
}
fn kind(s: &Source) -> &'static str {
    match s.kind.as_str() {
        "sample" => "Sample data",
        "uploads" => "Uploaded files",
        _ => engine(&s.engine),
    }
}
/// Letak sebuah database, tanpa pengguna dan kata sandinya.
fn place(s: &Source) -> Option<String> {
    if s.kind != "user" {
        return None;
    }
    let t = |k: &str| s.spec[k].as_str().filter(|t| !t.is_empty());
    if let Some(p) = t("path") {
        return Some(p.into());
    }
    match t("host") {
        Some(h) if is_full(h) => {
            // Dari alamat Oracle yang lengkap cukup nama komputernya.
            let at = h.to_ascii_uppercase().match_indices("HOST").find_map(|(i, _)| {
                let rest = h.get(i + 4..)?.trim_start().strip_prefix('=')?.trim_start();
                Some(rest.split(|c: char| c.is_whitespace() || c == '(' || c == ')').next()?.to_string())
            });
            at.filter(|a| !a.is_empty())
        }
        h => Some(format!("{}/{}", h.unwrap_or("localhost"), t("database").unwrap_or_default())),
    }
}
fn told(parts: impl IntoIterator<Item = Option<String>>) -> String {
    parts.into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ")
}

/// Halaman yang juga menerima berkas yang dijatuhkan ke atasnya.
fn landing(sh: Shell, inside: View) -> View {
    let over = signal(false);
    view().flex_1()
        .on_file_drag_enter(move || over.set(true)).on_file_drag_leave(move || over.set(false))
        .on_file_drop(move |e: &FileDropEvent| {
            over.set(false);
            if let Some(f) = dropped(e) {
                crate::upload::open(sh, Some(f), None);
            }
        })
        .child(vertical_scroll().flex_1().child(inside))
        .child(when(move || over.get(), || view().absolute().left(p(12.0)).right(p(12.0)).top(p(12.0)).bottom(p(12.0)).items_center().justify_center().gap(p(10.0)).rounded(p(16.0)).border(p(2.0)).border_dashed().border_color(FOCUS).bg(fade(PAGE, 0.9, 0.9)).text_color(LINK).pointer_events(PointerEvents::None)
            .child(icon("upload", 28.0)).child(say("Drop the file here", 650, 17.0, 25.5))))
}

pub fn data(sh: Shell) -> View {
    spawn(sh.watch_sources());
    let one = move |s: &Source| {
        let id = s.id;
        let state = match s.status.as_str() {
            "syncing" => row().gap(p(6.0)).text_color(INK2).child(spinner(12.0)).child(say("Reading tables\u{2026}", 450, 13.0, 19.5)),
            "error" => row().gap(p(6.0)).text_color(DANGER).tooltip(hint(s.error.as_deref().unwrap_or("Problem"))).child(icon("alert", 13.0)).child(say("Problem", 600, 13.0, 19.5)),
            _ => row().child(say(count(s.tables, "table"), 450, 13.0, 19.5).text_color(INK2)),
        };
        row().cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Link).label(s.name.clone()).on_press(move || sh.go(Page::Source(id)))
            .child(row().flex_1().min_w(p(0.0)).gap(p(13.0)).py(p(14.0))
                .child(plain(if s.kind.ends_with("uploads") { "sheet" } else { "database" }))
                .child(view().flex_1().min_w(p(0.0)).child(say(s.name.clone(), 650, 14.5, 21.75).truncate()).child(say(told([Some(kind(s).to_string()), place(s)]), 450, 12.5, 18.75).text_color(INK2).truncate())))
            .child(state.flex_none().pr(p(4.0)))
    };
    let tools = vec![button(Kind::Soft, "upload", "Upload file").on_press(move || pick(sh)), button(Kind::Main, "plus", "Connect database").on_press(move || connect(sh, None))];
    landing(sh, sheet().child(title("Data", "Databases and files to peek into. Tilik only reads. Your databases are never changed.", tools)).child(dynamic(move || {
        let Some(all) = sh.sources.get() else { return loading() };
        if all.is_empty() { empty("database", "No data yet", "Connect a database or upload CSV and Excel files.") } else { list(all.iter().map(one).collect()) }
    })))
}

/// Tulisan yang bisa ditekan.
fn link(t: String, go: impl Fn() + 'static) -> View {
    row().cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label(t.clone()).on_press(move || go()).child(say(t, 600, 14.0, 21.0).text_color(LINK))
}
fn search(q: Signal<String>, hold: &'static str) -> View {
    row().h(p(40.0)).px(p(13.0)).gap(p(9.0)).mb(p(12.0)).rounded(p(8.0)).border(p(1.0)).border_color(EDGE).focus_within(|s| s.border_color(FOCUS)).bg(CARD).text_color(INK3).child(icon("search", 16.0)).child(line(q, hold, false))
}

/// Asal isi satu tabel di "My files", untuk ditulis di sebelah namanya.
fn origin(t: &Table, c: Option<&Copied>, o: Option<&Origin>) -> String {
    let own = t.description.clone().filter(|d| !d.is_empty());
    if let Some(c) = c {
        let news = if c.busy { ". Updating\u{2026}" } else if c.error.is_some() { ". The last update failed." } else { "" };
        return format!("Copied from {} {}{news}", c.source.as_deref().unwrap_or("a peek"), ago(c.at.as_deref().unwrap_or_default()));
    }
    match o {
        // Keterangan yang dibuat Tilik waktu mengunggah sudah tercakup oleh asalnya.
        Some(o) => told([own.filter(|d| !d.starts_with("From the file ") && !d.starts_with("Combined from the folder ")), Some(o.text())]) + &o.news().map_or(String::new(), |n| format!(". {n}")),
        None => own.unwrap_or_else(|| if t.kind == "view" { "View".into() } else { String::new() }),
    }
}

/// Baris di bawah nama tabel di jendela sempit. Banyak tabel tidak punya keterangan.
fn below(rows: Option<String>, about: &str) -> String {
    told([rows, Some(about.to_string()).filter(|a| !a.is_empty())])
}

pub fn source(sh: Shell, id: i64) -> View {
    spawn(sh.watch_sources());
    spawn(sh.read_copies());
    spawn(sh.read_origins());
    let me = computed(move || sh.sources.with(|l| l.as_ref().map(|l| l.iter().find(|s| s.id == id).cloned())));
    let (q, hid) = (signal(String::new()), signal(false));
    let tables = signal(None::<Result<Rc<Vec<Table>>, Fail>>);
    let read = move || {
        spawn(async move { tables.set(Some(get::<Schema>(format!("/api/sources/{id}/schema")).await.map(|s| Rc::new(s.tables)))) });
    };
    // Tabelnya dibaca lagi setiap kali sumbernya selesai disinkronkan.
    let stamp = computed(move || me.with(|m| m.as_ref().and_then(|m| m.as_ref()).map(|s| (s.status.clone(), s.synced_at.clone(), s.tables))));
    effect(move || match stamp.get() {
        Some((status, ..)) if status != "syncing" => read(),
        _ => {}
    });
    sh.on_renewed(|_| true, move |_| read());
    let sync = move || {
        spawn(async move {
            match post::<Value>(format!("/api/sources/{id}/sync"), json!({})).await {
                Ok(_) => sh.watch_sources().await,
                Err(e) => {
                    sh.watch_sources().await;
                    sh.failed(&e);
                }
            }
        });
    };
    let remove = move |s: Source| {
        spawn(async move {
            #[derive(Default, serde::Deserialize)]
            #[serde(default)]
            struct Used {
                kind: String,
                source_id: Option<i64>,
            }
            let n = get::<Vec<Used>>("/api/library").await.unwrap_or_default().iter().filter(|x| x.kind == "card" && x.source_id == Some(id)).count() as i64;
            let used = if n > 0 { format!("{} using this data will be deleted too. ", count(n, "peek")) } else { String::new() };
            let kept = if !s.kind.ends_with("uploads") { "The original database is not touched."
            } else if untracked(|| sh.copies.with(|l| l.as_ref().is_some_and(|l| !l.is_empty()))) {
                "Uploaded tables and copies of peeks will be removed from Tilik."
            } else {
                "Uploaded tables will be removed from Tilik."
            };
            sh.confirm(format!("Remove \"{}\"?", s.name), used + kept, "Remove", move || {
                let name = s.name.clone();
                spawn(async move {
                    match del(format!("/api/sources/{id}")).await {
                        Ok(_) => {
                            sh.go(Page::Data);
                            sh.toast(format!("\"{name}\" removed."), false, None);
                            sh.load_library();
                        }
                        Err(e) => sh.failed(&e),
                    }
                });
            });
        });
    };
    let head = dynamic(move || {
        let s = me.get()??;
        let mut tools = Vec::new();
        if s.kind == "uploads" {
            tools.push(button(Kind::Soft, "upload", "Upload file").on_press(move || pick(sh)));
        }
        tools.push(button(Kind::Soft, "sql", "Write SQL").on_press(move || sh.go(Page::sql(Some(id)))));
        let syncing = s.status == "syncing";
        if s.kind != "uploads" {
            tools.push(job(|i| button(Kind::Soft, i, "Reread tables"), "refresh", syncing, sync));
        } else if sh.can_update() {
            tools.push(job(|i| button(Kind::Soft, i, "Update all"), "refresh", sh.renewing.get(), move || if let Some(Ok(all)) = tables.get_untracked() {
                sh.keep_on(sh.update_all(all));
            }));
        }
        let menu = s.clone();
        tools.push(tool("More", 34.0, icon("more", 16.0)).on_press(move |e: &PressEvent| {
            let (a, b) = (menu.clone(), menu.clone());
            let mut rows = Vec::new();
            if menu.kind == "uploads" && !syncing {
                rows.push(item("refresh", "Reread tables", sync));
            }
            if menu.kind == "user" {
                rows.push(item("pencil", "Edit connection", move || connect(sh, Some(a.clone()))));
            }
            sh.menu_under(e, 34.0, 34.0, true, groups([rows, vec![risky("trash", "Remove", move || remove(b.clone()))]]));
        }));
        let some = s.spec["schemas"].as_array().map(|l| if let [one] = &l[..] { format!("only schema {}", one.as_str().unwrap_or_default()) } else { format!("only {}", count(l.len() as i64, "schema")) });
        let about = told([Some(kind(&s).to_string()), s.version.clone().filter(|v| !v.is_empty()), place(&s), some, s.synced_at.as_deref().map(|t| format!("read {}", ago(t)))]);
        Some(view().child(title(&s.name, about, tools)).when(s.status == "error", |v| v.child(problem(&Fail { message: "This database can't be read yet.".into(), detail: s.error.clone(), code: 0 }, Some(Box::new(sync))))))
    });
    let tight = computed(move || broad() < 600.0);
    let one = move |t: &Table| {
        let (id, db, over) = (t.id, t.db_id, signal(false));
        let mine = me.with(|m| matches!(m, Some(Some(s)) if s.kind == "uploads"));
        let (copy, from) = if mine { (sh.copy_in(id), sh.origin_of(id)) } else { (None, None) };
        let about = origin(t, copy.as_ref(), from.as_ref());
        let name = t.label.clone();
        let rows = t.row_count.map(|n| count(n, "row"));
        // Di jendela sempit, keterangan dan jumlah barisnya pindah ke bawah nama.
        let tight = tight.get();
        let more = if tight { below(rows.clone(), &about) } else { String::new() };
        row().opacity(if t.hidden { 0.6f32 } else { 1.0 })
            .child(view().flex_1().min_w(p(0.0)).py(p(if tight { 9.0 } else { 13.0 })).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Link).label(t.label.clone())
                .on_mouse_enter(move |_: &MouseEvent| over.set(true)).on_mouse_leave(move |_: &MouseEvent| over.set(false)).on_press(move || sh.go(browse(db, id)))
                .child(row().gap(p(10.0))
                    .child(say(t.label.clone(), 650, 14.0, 21.0).text_color(move || if over.get() { LINK } else { INK }).whitespace_nowrap().map(|v| if tight { v.truncate().flex_shrink(1.0) } else { v.flex_none() }))
                    .when_some(t.place().map(str::to_string), |v, s| v.child(say(s, 450, 12.5, 18.75).font_family(MONO).flex_none()))
                    .when(!tight, |v| v.child(say(about, 450, 13.0, 19.5).text_color(INK2).truncate().flex_shrink(1.0))))
                .when(!more.is_empty(), |v| v.child(say(more, 450, 12.5, 18.75).text_color(INK2).truncate())))
            .when_some(rows.filter(|_| !tight), |v, n| v.child(say(n, 450, 13.0, 19.5).text_color(INK2).whitespace_nowrap().flex_none()))
            .when_some(from.filter(|o| o.state.as_deref() == Some("changed") && !o.many && !sh.renewing.get()), move |v, o| v.child(job(|i| small(i, "Update"), "refresh", o.busy, move || sh.keep_on(sh.update_file(id, name.clone(), false)))))
            .child(small("sparkles", "Summarize").on_press(move || sh.go(Page::Summary(id))))
            .child(tool("Edit columns and descriptions", 28.0, icon("sliders", 15.0)).on_press(move || sh.go(Page::Table(id))))
    };
    let many = computed(move || tables.with(|t| matches!(t, Some(Ok(t)) if t.len() > 6)));
    let body = dynamic(move || {
        let busy = me.with(|m| matches!(m, Some(Some(s)) if s.status == "syncing"));
        let all = match tables.get() {
            Some(Ok(t)) => t,
            Some(Err(e)) => return problem(&e, Some(Box::new(read))),
            None if busy => return row().justify_center().gap(p(10.0)).p(p(30.0)).text_color(INK2).child(spinner(16.0)).child(say("Reading tables\u{2026}", 450, 14.0, 21.0)),
            None => return loading(),
        };
        let shown: Vec<View> = all.iter().filter(|t| (hid.get() || !t.hidden) && q.with(|q| t.has(q))).map(one).collect();
        let n = all.iter().filter(|t| t.hidden).count() as i64;
        view().child(if shown.is_empty() { empty("table", if all.is_empty() { "No tables here yet" } else { "No matching tables" }, "") } else { list(shown) })
            .when(n > 0, |v| v.child(link(if hid.get() { "Hide again".into() } else { format!("Show {}", count(n, "hidden table")) }, move || hid.update(|h| *h = !*h)).mt(p(12.0)).self_start()))
    });
    let gone = computed(move || me.with(|m| matches!(m, Some(None))));
    let page = sheet().child(crumbs(sh, vec![("Data".into(), Page::Data)])).child(head).child(when(move || many.get(), move || search(q, "Search tables"))).child(body);
    view().flex_1().child(when(move || gone.get(), move || empty("database", "This data source doesn't exist", "").child(button(Kind::Soft, "", "Back to Data").mt(p(9.0)).on_press(move || sh.go(Page::Data))))).child(landing(sh, page))
}

const SEMANTIC: [(&str, &str); 20] = [
    ("", "No special meaning"), ("pk", "Primary key"), ("fk", "Foreign key"), ("name", "Name"), ("category", "Category"), ("money", "Money"), ("quantity", "Quantity"), ("score", "Score/rating"), ("created_at", "Created time"), ("updated_at", "Updated time"),
    ("email", "Email"), ("url", "Link"), ("image", "Image address"), ("phone", "Phone number"), ("city", "City"), ("state", "Province"), ("country", "Country"), ("latitude", "Latitude"), ("longitude", "Longitude"), ("long_text", "Long text"),
];
pub fn type_name(ty: &str) -> &'static str {
    match ty {
        "int" => "Whole number",
        "float" => "Decimal",
        "text" => "Text",
        "bool" => "Yes/no",
        "date" => "Date",
        "datetime" => "Date & time",
        "time" => "Time",
        "json" => "JSON",
        "binary" => "Binary",
        "other" => "Other",
        _ => "Unknown",
    }
}
/// Ringkasan isi kolom, dari baris yang dibaca saat sinkronisasi.
fn facts(f: &Field) -> Vec<(&'static str, String)> {
    let Some(s) = f.stats.as_ref().filter(|s| s.sampled > 0.0) else { return Vec::new() };
    let c = Col { ty: if f.coerce.is_some() { "datetime".into() } else { f.ty.clone() }, semantic: f.semantic.clone(), ..Col::default() };
    let edge = |v: &Value| (!v.is_null() && (c.is_num() || c.is_time())).then(|| if c.is_time() { v.as_str().map_or(v.to_string(), |t| date(t, None, false)) } else { show(v, &c, &Fmt::default()) });
    let mut out = vec![("Distinct values", num(s.distinct, 0, 2))];
    if s.nulls > 0.0 {
        out.push(("Empty", format!("{}%", num(s.nulls / s.sampled * 100.0, 0, 1))));
    }
    out.extend(edge(&s.min).map(|v| ("Minimum", v)));
    out.extend(edge(&s.max).map(|v| ("Maximum", v)));
    if let Some(a) = s.avg.filter(|_| c.is_num() && !matches!(f.semantic.as_deref(), Some("pk" | "fk"))) {
        out.push(("Average", show(&a.into(), &c, &Fmt::default())));
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
struct Detail {
    table: Table,
    source: Source,
    inbound: Vec<Inbound>,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
struct Inbound {
    field: Field,
    table: Table,
}

pub fn table(sh: Shell, id: i64) -> View {
    let got = signal(None::<Result<Rc<Detail>, Fail>>);
    // Semua tabel di sumber yang sama, untuk memilih kolom yang dirujuk.
    let around = signal(Rc::new(Vec::<Table>::new()));
    let read = move || {
        spawn(async move {
            // Isinya baru dikenali saat tabelnya dibuka. Kalau lama, halamannya tidak ikut menunggu sampai selesai.
            let _ = post::<Value>("/api/tables/study", json!({ "tables": [id], "wait": 3 })).await;
            let d = get::<Detail>(format!("/api/tables/{id}")).await;
            if let Ok(d) = &d {
                let db = d.table.db_id;
                spawn(async move { around.set(Rc::new(get::<Schema>(format!("/api/sources/{db}/schema")).await.unwrap_or_default().tables)) });
            }
            got.set(Some(d.map(Rc::new)));
        });
    };
    read();
    spawn(sh.read_copies());
    spawn(sh.read_origins());
    sh.on_renewed(move |r| r.tables.contains(&id) || sh.copy_in(id).is_some_and(|c| r.cards.contains(&c.card)), move |_| read());
    view().flex_1().child(vertical_scroll().flex_1().child(sheet().child(dynamic(move || match got.get() {
        None => loading(),
        Some(Err(e)) => problem(&e, Some(Box::new(read))),
        Some(Ok(d)) => detail(sh, &d, around),
    }))))
}
/// Tombol di atas halaman satu tabel. mine: tabelnya ada di "My files".
fn actions(sh: Shell, id: i64, db: i64, label: &str, mine: bool, copy: Option<Copied>, from: Option<Origin>) -> Vec<View> {
    let mut tools = Vec::new();
    let file = mine && copy.is_none() && from.as_ref().is_none_or(|o| !o.many);
    let folder = from.as_ref().is_some_and(|o| o.folder);
    if let Some(c) = &copy {
        let (card, name) = (c.card, c.name.clone().unwrap_or_default());
        tools.push(job(|i| button(Kind::Soft, i, "Update copy"), "refresh", c.busy, move || sh.keep_on(sh.keep_copy(card, name.clone()))));
    }
    if file {
        let name = label.to_string();
        tools.push(job(|i| button(Kind::Soft, i, if folder { "Update from folder" } else { "Update from file" }), "refresh", from.as_ref().is_some_and(|o| o.busy), move || sh.keep_on(sh.update_file(id, name.clone(), false))));
    }
    tools.push(button(Kind::Soft, "sparkles", "Automatic summary").on_press(move || sh.go(Page::Summary(id))));
    tools.push(button(Kind::Main, "table", "View contents").on_press(move || sh.go(browse(db, id))));
    if mine {
        let label = label.to_string();
        let gone = move || sh.go(Page::Source(db));
        tools.push(tool("More", 34.0, icon("more", 16.0)).on_press(move |e: &PressEvent| {
            let mut rows = Vec::new();
            if let Some(o) = from.as_ref().filter(|o| file && o.path.is_some()) {
                let name = label.clone();
                rows.push(if o.busy {
                    item("x", "Stop updating", move || sh.stop_file(id))
                } else {
                    item(if folder { "folder" } else { "sheet" }, format!("Choose another {}", o.what()), move || sh.keep_on(sh.update_file(id, name.clone(), true)))
                });
            }
            let (label, copy) = (label.clone(), copy.clone());
            let gone = risky("trash", if copy.is_some() { "Delete copy" } else { "Delete table" }, move || {
                if let Some(c) = copy.clone() {
                    return sh.keep_on(async move { if sh.drop_copy(c.card, c.name.unwrap_or_default()).await { gone() } });
                }
                sh.confirm(format!("Delete table \"{label}\"?"), "This uploaded table and its contents will be deleted from this computer. Peeks that use it will stop working.", "Delete table", move || {
                    spawn(async move {
                        match del(format!("/api/tables/{id}")).await {
                            Ok(_) => gone(),
                            Err(e) => sh.failed(&e),
                        }
                    });
                });
            });
            sh.menu_under(e, 34.0, 34.0, true, groups([rows, vec![gone]]));
        }));
    }
    tools
}
/// Kirim satu perubahan. Yang tampil sudah diganti lebih dulu, jadi yang gagal hanya diberitahukan.
fn save(sh: Shell, path: String, patch: Value) {
    spawn(async move {
        if let Err(e) = put(path, patch).await {
            sh.failed(&e);
        }
    });
}

fn detail(sh: Shell, d: &Detail, around: Signal<Rc<Vec<Table>>>) -> View {
    let (t, id, db) = (d.table.clone(), d.table.id, d.table.db_id);
    let (name, open, hidden) = (signal(t.label.clone()), signal(None::<i64>), signal(t.hidden));
    let full = t.place().map(|s| format!("{s}.")).unwrap_or_default() + &t.name;
    let about = told([t.row_count.map(|n| count(n, "row")), Some(count(t.fields.len() as i64, "column"))]);
    let (mine, label) = (d.source.kind == "uploads", t.label.clone());
    let head = dynamic(move || {
        let (copy, from) = if mine { (sh.copy_in(id), sh.origin_of(id)) } else { (None, None) };
        header(view().child(say(move || SharedString::from(name.get()), 700, 23.0, 28.75).letter_spacing(p(-0.46)))
                .child(row().mt(p(3.0)).gap(p(4.0)).text_color(INK2).child(say(full.clone(), 450, 13.0, 21.0).font_family(MONO).truncate().flex_shrink(1.0).min_w(p(0.0))).child(say(format!("\u{b7} {about}"), 450, 14.0, 21.0).whitespace_nowrap().flex_none()))
                .when_some(copy.clone(), |v, c| v.child(row().gap(p(4.0)).text_color(INK2).child(say("Copy of", 450, 14.0, 21.0)).child(way(sh, c.name.unwrap_or_default(), Page::card(c.card)))
                    .child(say(format!("{}, updated {}", c.source.map_or(String::new(), |s| format!("from {s}")), ago(c.at.as_deref().unwrap_or_default())).trim_start_matches(", ").to_string(), 450, 14.0, 21.0).truncate())))
                .when_some(from.as_ref(), |v, o| v.child(view().when_some(o.path.clone(), |v, at| v.tooltip(hint(&at))).child(say(o.line(), 450, 14.0, 21.0).text_color(INK2)))), actions(sh, id, db, &label, mine, copy, from))
    });
    let at = move || format!("/api/tables/{id}");
    let meta = view().flex_row().flex_wrap().items_end().gap(p(14.0)).p(p(16.0)).bg(TILE).border(p(1.0)).border_color(LINE).rounded(p(12.0))
        .child(late("Display name", &t.label, "", move |v| {
            name.set(v.clone());
            save(sh, at(), json!({ "label": v }));
        }).flex_1().min_w(p(180.0)))
        .child(late("Description", t.description.as_deref().unwrap_or_default(), "Describe what's in this table", move |v| save(sh, at(), json!({ "description": v }))).flex_1().flex_grow(1.6).min_w(p(220.0)))
        .child(switch("Hide from list", move || hidden.get(), move |on| {
            hidden.set(on);
            save(sh, at(), json!({ "hidden": on }));
        }).h(p(36.0)).flex_none());
    let n = t.fields.len();
    let fields = view().bg(TILE).border(p(1.0)).border_color(LINE).rounded(p(12.0)).overflow_hidden().children(t.fields.iter().enumerate().map(|(i, f)| column(sh, signal(Rc::new(f.clone())), open, around).when(i > 0 && n > 1, |v| v.border_t(p(1.0)).border_t_color(LINE2))));
    let from: Vec<View> = d.inbound.iter().map(|x| {
        let (to, over) = (x.table.id, signal(false));
        row().cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Link).label(x.table.label.clone()).on_mouse_enter(move |_: &MouseEvent| over.set(true)).on_mouse_leave(move |_: &MouseEvent| over.set(false)).on_press(move || sh.go(Page::Table(to)))
            .child(say(x.table.label.clone(), 650, 14.0, 21.0).text_color(move || if over.get() { LINK } else { INK })).child(say(format!("through {}", x.field.label), 450, 13.0, 19.5).text_color(INK2))
    }).collect();
    view().w(move || p(broad())).child(crumbs(sh, vec![("Data".into(), Page::Data), (d.source.name.clone(), Page::Source(db))])).child(head).child(meta)
        .child(head2("Columns").mt(p(30.0)).mb(p(10.0))).child(fields)
        .when(!from.is_empty(), |v| v.child(head2("Referenced by").mt(p(30.0)).mb(p(10.0))).child(list(from)))
}

/// Satu kolom: barisnya, dan isian di bawahnya kalau sedang dibuka.
fn column(sh: Shell, f: Signal<Rc<Field>>, open: Signal<Option<i64>>, around: Signal<Rc<Vec<Table>>>) -> View {
    let id = untracked(|| f.with(|f| f.id));
    let on = computed(move || open.get() == Some(id));
    let edit = move |change: fn(&mut Field, &Value), key: &'static str, v: Value| {
        f.update(|f| change(Rc::make_mut(f), &v));
        save(sh, format!("/api/fields/{id}"), json!({ key: v }));
    };
    // Tabel dan kolom yang dirujuk.
    let target = move || {
        let to = f.with(|f| f.fk_field)?;
        around.with(|all| all.iter().find_map(|t| t.fields.iter().find(|x| x.id == to).map(|x| (t.label.clone(), x.label.clone()))))
    };
    let face = dynamic(move || {
        let f = f.get();
        let kind = target().map(|t| format!("to {}", t.0)).or_else(|| f.semantic.as_deref().and_then(|s| SEMANTIC.iter().find(|x| x.0 == s)).map(|s| s.1.to_string())).unwrap_or_else(|| type_name(&f.ty).into());
        row().gap(p(11.0)).px(p(16.0)).h(p(43.0)).opacity(if f.hidden { 0.55f32 } else { 1.0 })
            .child(icon(mark(f.semantic.as_deref(), &f.ty), 15.0).text_color(INK3)).child(say(f.label.clone(), 650, 14.0, 21.0).whitespace_nowrap().flex_none())
            .child(say(f.name.clone(), 450, 12.5, 18.75).font_family(MONO).text_color(INK2).truncate().flex_shrink(1.0))
            .child(say(f.description.clone().unwrap_or_default(), 450, 12.5, 18.75).text_color(INK2).truncate().flex_1())
            .child(tag(kind)).child(icon(if on.get() { "chevUp" } else { "chevDown" }, 14.0).text_color(INK3))
    });
    let form = move || {
        let now = untracked(|| f.get());
        let means = computed(move || f.with(|f| f.semantic.clone().unwrap_or_default()));
        let half = |a: View, b: View| view().flex_row().items_start().gap(p(12.0)).child(a.flex_1().min_w(p(0.0))).child(b.flex_1().min_w(p(0.0)));
        let meaning = field("Meaning", select(sh, "Meaning", move || means.get(), SEMANTIC.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), move |v: String| {
            let was = untracked(|| f.with(|f| f.fk_field));
            f.update(|f| {
                let f = Rc::make_mut(f);
                f.semantic = Some(v.clone()).filter(|v| !v.is_empty());
                f.fk_field = f.fk_field.filter(|_| v == "fk");
            });
            let mut patch = json!({ "semantic": if v.is_empty() { Value::Null } else { v.clone().into() } });
            // Yang bukan lagi kunci tamu tidak merujuk ke mana-mana.
            if v != "fk" && was.is_some() {
                patch["fk_field"] = Value::Null;
            }
            save(sh, format!("/api/fields/{id}"), patch);
        }));
        let number = matches!(now.ty.as_str(), "int" | "float");
        let side = dynamic(move || {
            if means.get() == "fk" {
                let shown = move || target().map_or("Pick a column".to_string(), |(t, c)| format!("{t} \u{2192} {c}"));
                let rows = move || around.with(|all| all.iter().filter_map(|t| {
                    let keys: Vec<&Field> = t.fields.iter().filter(|x| x.semantic.as_deref() == Some("pk") || x.name.eq_ignore_ascii_case("id")).collect();
                    (!keys.is_empty()).then(|| std::iter::once(Row::Title(t.label.clone())).chain(keys.into_iter().map(|x| {
                        let to = x.id;
                        item(mark(x.semantic.as_deref(), &x.ty), x.label.clone(), move || edit(|f, v| f.fk_field = v.as_i64(), "fk_field", to.into()))
                    })).collect::<Vec<_>>())
                }).flatten().collect());
                return Some(field("References", dropdown(sh, "References", shown, Some("Search target tables"), rows)));
            }
            let ways = [("", "No"), ("epoch_s", "Seconds since 1970 (Unix)"), ("epoch_ms", "Milliseconds since 1970")];
            number.then(|| field("Read as time", select(sh, "Read as time", move || f.with(|f| f.coerce.clone().unwrap_or_default()), ways.map(|(a, b)| (a.to_string(), b.to_string())).to_vec(), move |v: String| {
                edit(|f, v| f.coerce = v.as_str().map(str::to_string), "coerce", if v.is_empty() { Value::Null } else { v.into() });
            })).child(say("For times stored as numbers.", 450, 12.5, 18.75).text_color(INK2)))
        });
        let known = dynamic(move || {
            let f = f.get();
            let all = facts(&f);
            let n = f.stats.as_ref().map_or(0.0, |s| s.sampled);
            (!all.is_empty()).then(|| view().gap(p(13.0))
                .child(view().flex_row().flex_wrap().gap_x(p(26.0)).gap_y(p(6.0)).pt(p(12.0)).border_t(p(1.0)).border_t_color(LINE2).children(all.into_iter().map(|(k, v)| view().child(say(k, 450, 12.0, 18.0).text_color(INK2)).child(say(v, 650, 14.0, 21.0)))))
                .when(n < 1e9, |v| v.child(say(format!("Based on {}.", count(n as i64, "row")), 450, 12.5, 18.75).text_color(INK2))))
        });
        view().pt(p(4.0)).pr(p(16.0)).pb(p(17.0)).pl(p(43.0)).gap(p(13.0))
            .child(half(late("Display name", &now.label, "", move |v| edit(|f, v| f.label = v.as_str().unwrap_or_default().into(), "label", v.into())), late("Description", now.description.as_deref().unwrap_or_default(), "", move |v| edit(|f, v| f.description = v.as_str().map(str::to_string), "description", v.into()))))
            .child(half(meaning, view().child(side)))
            .child(row().gap(p(8.0)).child(switch("Hide this column", move || f.with(|f| f.hidden), move |on| edit(|f, v| f.hidden = v == true, "hidden", on.into()))).child(view().flex_1()).child(say(now.db_type.clone(), 450, 13.0, 19.5).font_family(MONO).text_color(INK2)))
            .child(known)
    };
    // Dipotong, supaya isinya terbuka dan tertutup bersama barisnya tanpa menimpa baris di bawahnya.
    view().overflow_hidden().child(view().cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label(untracked(|| f.with(|f| f.label.clone()))).soft().hover(|s| s.bg(fade(WASH, 0.55, 0.55))).on_press(move || {
        glide();
        open.set(if untracked(|| on.get()) { None } else { Some(id) });
    }).child(face))
        .child(when(move || on.get(), move || form().fade(180.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(spec: Value) -> Source {
        Source { kind: "user".into(), engine: "oracle".into(), spec, ..Source::default() }
    }

    #[test]
    fn a_source_says_where_it_is_without_its_user() {
        assert_eq!(place(&src(json!({ "path": "/data/a.db" }))).as_deref(), Some("/data/a.db"));
        assert_eq!(place(&src(json!({ "host": "db", "database": "shop", "user": "me" }))).as_deref(), Some("db/shop"));
        assert_eq!(place(&src(json!({ "host": "(DESCRIPTION=(ADDRESS=(Host = ora.local)(PORT=1521)))" }))).as_deref(), Some("ora.local"));
        assert_eq!(place(&Source { kind: "sample".into(), ..src(json!({ "path": "/x" })) }), None);
    }

    #[test]
    fn a_table_without_a_description_shows_only_its_rows() {
        let rows = || Some("8 rows".to_string());
        assert_eq!(below(rows(), "One row per receipt."), "8 rows \u{b7} One row per receipt.");
        assert_eq!(below(rows(), ""), "8 rows");
        assert_eq!(below(None, "View"), "View");
        assert_eq!(below(None, ""), "");
    }

    #[test]
    fn a_table_in_my_files_says_where_its_contents_come_from() {
        let t = |about: &str| Table { description: Some(about.into()), ..Table::default() };
        let o = Origin { file: "a.csv".into(), at: Some("2999-01-01 00:00:00".into()), state: Some("changed".into()), ..Origin::default() };
        assert_eq!(origin(&t("From the file a.csv"), None, Some(&o)), "From a.csv, read just now. The file has changed.");
        assert_eq!(origin(&t("Goals"), None, Some(&Origin { state: None, ..o })), "Goals \u{b7} From a.csv, read just now");
        let c = Copied { source: Some("Shop".into()), at: Some("2999-01-01 00:00:00".into()), error: Some("No".into()), ..Copied::default() };
        assert_eq!(origin(&t("x"), Some(&c), None), "Copied from Shop just now. The last update failed.");
        assert_eq!(origin(&Table { kind: "view".into(), ..Table::default() }, None, None), "View");
    }

    #[test]
    fn column_facts_follow_the_type() {
        let f = |v: Value| serde_json::from_value::<Field>(v).unwrap();
        let names = |f: &Field| facts(f).into_iter().map(|x| x.0).collect::<Vec<_>>();
        assert_eq!(names(&f(json!({ "ty": "int", "semantic": "pk", "stats": { "sampled": 8, "distinct": 8, "nulls": 0.0, "min": 1, "max": 8, "avg": 4.5 } }))), ["Distinct values", "Minimum", "Maximum"]);
        assert_eq!(names(&f(json!({ "ty": "text", "stats": { "sampled": 8, "distinct": 8, "nulls": 2, "min": "a", "max": "b" } }))), ["Distinct values", "Empty"]);
        assert!(facts(&f(json!({ "ty": "text", "stats": null }))).is_empty());
    }
}
