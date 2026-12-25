//! Unggah dua langkah: baca berkasnya dulu, periksa kolomnya, baru simpan.
use crate::app::{Page, Shell};
use crate::copies::Renewed;
use crate::data::{Fail, Plan, Schema, SheetCol, Table, Wire, del, get, post, post_on, upload};
use crate::files::waiting;
use crate::format::count;
use crate::look::*;
use crate::over::{away, select};
use crate::query::list;
use crate::source::browse;
use crate::ui::{check as check_box, *};
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

const TYPES: [&str; 8] = ["csv", "tsv", "txt", "xlsx", "xls", "xlsm", "xlsb", "ods"];

/// Berkas pertama yang dijatuhkan ke jendela.
pub fn dropped(e: &FileDropEvent) -> Option<PathBuf> {
    e.uris.first().and_then(|u| local(u))
}
/// Alamat `file:` menjadi letak berkas di komputer ini.
fn local(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let (host, path) = rest.split_at(rest.find('/')?);
    let raw = path.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(raw.len()), 0);
    while i < raw.len() {
        let code = (raw[i] == b'%').then(|| path.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(code.unwrap_or(raw[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    let path = String::from_utf8(out).ok()?;
    if !cfg!(windows) {
        return Some(path.into());
    }
    Some(windows(host, &path).into())
}
/// `/C:/data` menjadi `C:/data`, dan nama komputer di jaringan menjadi `//komputer/...`.
fn windows(host: &str, path: &str) -> String {
    match path.as_bytes() {
        _ if !host.is_empty() && host != "localhost" => format!("//{host}{path}"),
        [b'/', d, b':', ..] if d.is_ascii_alphabetic() => path[1..].into(),
        _ => path.into(),
    }
}
fn release(token: String) {
    if !token.is_empty() {
        Owner::detached().run(|| spawn(async move { _ = del(format!("/api/upload/{token}")).await }));
    }
}
pub fn pick(sh: Shell) {
    open(sh, None, None);
}

thread_local! {
    /// Jendela sistem tidak bisa dibuka di komputer ini, jadi berkasnya dipilih lewat jendela Tilik sendiri.
    static NO_WINDOW: Cell<bool> = const { Cell::new(false) };
}
/// Yang sedang dibaca: berkas yang sudah ada, atau pilihan di jendela sistem ("file" atau "folder").
enum From {
    Here(PathBuf),
    Pick(&'static str),
}

/// file: berkas yang langsung dibaca. into: tabel yang isinya akan diganti.
pub fn open(sh: Shell, file: Option<PathBuf>, into: Option<i64>) {
    let first = Rc::new(Cell::new(file));
    sh.dialog("Upload file", 520.0, move || {
        let (busy, bad, over, asked) = (signal(false), signal(None::<Fail>), signal(false), signal(None::<&'static str>));
        // Mesin menahan isi berkas di memori, jadi yang datang setelah dialognya ditutup atau diganti langsung dibuang.
        let me = Owner::current();
        let (turn, wire) = (Rc::new(Cell::new(0u32)), Rc::new(RefCell::new(Wire::default())));
        let cord = wire.clone();
        cleanup(move || cord.borrow().cut());
        // Batalkan yang sedang ditunggu.
        let halt = {
            let (turn, wire) = (turn.clone(), wire.clone());
            move || {
                turn.set(turn.get() + 1);
                wire.borrow().cut();
                busy.set(false);
                asked.set(None);
                bad.set(None);
            }
        };
        let choose = signal_with(None::<Rc<dyn Fn()>>, SignalEquals::Never);
        let read = {
            let halt = halt.clone();
            move |from: From| {
                halt();
                let (turn, now, line) = (turn.clone(), turn.get(), Wire::default());
                *wire.borrow_mut() = line.clone();
                busy.set(true);
                if let From::Pick(what) = from {
                    asked.set(Some(what));
                }
                sh.keep_on(async move {
                    let (got, what) = match from {
                        From::Here(f) => (upload(f).await, ""),
                        From::Pick(what) => (post_on::<Plan>(&line, "/api/pick", json!({ "what": what })).await, what),
                    };
                    if !me.is_live() || turn.get() != now {
                        return release(got.map(|p| p.token).unwrap_or_default());
                    }
                    if let Ok(p) = &got && !p.token.is_empty() {
                        return check(sh, p.clone(), into);
                    }
                    busy.set(false);
                    asked.set(None);
                    match got.map(|p| p.unable) {
                        Err(e) => bad.set(Some(e)),
                        Ok(Some(why)) if what == "folder" => bad.set(Some(Fail { message: format!("A window for choosing a folder can't be opened on this computer: {why}."), detail: None, code: 0 })),
                        Ok(Some(_)) => {
                            NO_WINDOW.set(true);
                            if let Some(go) = choose.get_untracked() {
                                me.run(|| go());
                            }
                        }
                        Ok(None) => {}
                    }
                });
            }
        };
        // Jendela pilih berkas milik Tilik sendiri. Lokasinya tidak diingat mesin.
        let own = read.clone();
        choose.set(Some(Rc::new(move || {
            let read = own.clone();
            spawn(async move {
                match file_dialog().title("Choose a file").filter(FileFilter::new("Tables", TYPES)).open_file().await {
                    Ok(Some(f)) => read(From::Here(f)),
                    Ok(None) => {}
                    Err(e) => bad.set(Some(Fail { message: "The file picker could not be opened. Drag the file here instead.".into(), detail: Some(e), code: 0 })),
                }
            });
        })));
        if let Some(f) = first.take() {
            read(From::Here(f));
        }
        let drop_in = read.clone();
        let body = view().child(dynamic(move || Some(problem(&bad.get()?, None))))
            .child(view().items_center().gap(p(11.0)).px(p(20.0)).py(p(36.0)).rounded(p(12.0)).border(p(2.0)).border_dashed().border_color(move || if over.get() { FOCUS } else { EDGE }).text_color(INK2)
                .on_file_drag_enter(move || over.set(true)).on_file_drag_leave(move || over.set(false))
                .on_file_drop(move |e: &FileDropEvent| {
                    over.set(false);
                    if let Some(f) = dropped(e) {
                        drop_in(From::Here(f));
                    }
                })
                .child(dynamic(move || {
                    let here = move || if let Some(go) = choose.get_untracked() {
                        me.run(|| go());
                    };
                    if let Some(what) = asked.get() {
                        let halt = halt.clone();
                        let other: Option<Rc<dyn Fn()>> = (what == "file").then(|| Rc::new(move || {
                            halt();
                            here();
                        }) as Rc<dyn Fn()>);
                        return waiting(what, other);
                    }
                    if busy.get() {
                        return row().gap(p(10.0)).py(p(20.0)).child(spinner(16.0)).child(say("Reading file\u{2026}", 450, 14.0, 21.0));
                    }
                    let (one, all) = (read.clone(), read.clone());
                    let kinds = format!("CSV, TSV, Excel (.xlsx, .xls), or ODS. Contents are stored only on this computer.{}", if into.is_some() { "" } else { " A folder's files are combined into one table." });
                    view().items_center().gap(p(11.0)).child(icon("sheet", 30.0)).child(say("Drag a file here, or", 450, 14.0, 21.0))
                        .child(row().gap(p(8.0)).child(button(Kind::Main, "", "Choose file").on_press(move || if NO_WINDOW.get() { here() } else { one(From::Pick("file")) }))
                            .when(into.is_none(), |v| v.child(button(Kind::Soft, "folder", "Import from folder").on_press(move || all(From::Pick("folder"))))))
                        .child(say(kinds, 450, 12.5, 18.75).text_center())
                })));
        (body, Vec::new())
    });
}

fn kind(k: &str) -> String {
    match k {
        "number" => "Number (1234.5)",
        "number_dot" => "Number (1.234,5)",
        "number_comma" => "Number (1,234.5)",
        "number_each" => "Number (as each file writes it)",
        "date" => "Date",
        "date_dmy" => "Date (31/12/26)",
        "date_mdy" => "Date (12/31/26)",
        "bool" => "Yes/no",
        "text" => "Text",
        "skip" => "Skip",
        k => k,
    }.into()
}
/// Yang bisa diubah pada satu lembar. Semuanya milik dialognya.
#[derive(Clone)]
struct Draft {
    on: Signal<bool>,
    mode: Signal<&'static str>,
    want: Signal<String>,
    table: Signal<Option<i64>>,
    cols: Rc<Vec<(Signal<String>, Signal<String>)>>,
}
impl Draft {
    fn ok(&self) -> bool {
        (if self.mode.get() == "new" { self.want.with(|w| !w.trim().is_empty()) } else { self.table.get().is_some() }) && self.cols.iter().any(|c| c.1.with(|k| k != "skip"))
    }
    fn body(&self, index: usize) -> Value {
        let cols: Vec<Value> = self.cols.iter().map(|(n, k)| json!({ "name": n.get(), "kind": k.get() })).collect();
        let mut out = json!({ "index": index, "name": self.want.get(), "cols": cols, "mode": self.mode.get() });
        if let (true, Some(t)) = (self.mode.get() != "new", self.table.get()) {
            out["table_id"] = t.into();
        }
        out
    }
}

/// Berapa berkas yang digabungkan, dan berapa yang tidak ikut.
fn gathered(p: &Plan) -> (String, Option<String>) {
    let text = match p.sheets.first() {
        _ if p.files == 0 => "No Excel or CSV files directly in this folder.".into(),
        None => format!("{}, but none can be read.", count(p.files, "file")),
        Some(s) if s.files == p.files => format!("{} combined into one table.", count(p.files, "file")),
        Some(s) => format!("{} of {} combined into one table.", s.files, count(p.files, "file")),
    };
    let left: Vec<String> = [(p.skipped.len(), "file"), (p.aside.len(), "sheet")].into_iter().filter(|x| x.0 > 0).map(|(n, w)| count(n as i64, w)).collect();
    (text, (!left.is_empty()).then(|| format!("{} left out.", left.join(" and "))))
}

/// Langkah kedua: periksa jenis tiap kolom, lalu simpan. into: tabel yang isinya akan diganti.
fn check(sh: Shell, plan: Plan, into: Option<i64>) {
    let plan = Rc::new(plan);
    sh.dialog(format!("Check {}", plan.file), 860.0, move || {
        let plan = plan.clone();
        // Untuk satu tabel cukup satu lembar yang dipilih.
        let one = (into.is_some() || plan.folder).then(|| plan.sheets.iter().position(|s| s.rows > 0).unwrap_or(0));
        let sheets: Rc<Vec<Draft>> = Rc::new(plan.sheets.iter().enumerate().map(|(i, s)| Draft {
            on: signal(one.map_or(s.rows > 0, |o| o == i)),
            mode: signal(if into.is_some() { "replace" } else { "new" }),
            want: signal(s.name.clone()),
            table: signal(into),
            cols: Rc::new(s.cols.iter().map(|c| (signal(c.name.clone()), signal(c.kind.clone()))).collect()),
        }).collect());
        let (at, busy, bad) = (signal(0usize), signal(false), signal(None::<Fail>));
        let me = Owner::current();
        // Tabel yang sudah ada di berkas unggahan, untuk ditambah atau diganti isinya.
        let old = signal(Rc::new(Vec::<Table>::new()));
        spawn(async move {
            if sh.sources.with_untracked(Option::is_none) {
                _ = sh.read_sources().await;
            }
            let Some(id) = untracked(|| sh.files()) else { return };
            let s = get::<Schema>(format!("/api/sources/{id}/schema")).await.unwrap_or_default();
            // Salinan pertanyaan diperbarui dari pertanyaannya, bukan dari berkas.
            old.set(Rc::new(s.tables.into_iter().filter(|t| s.copies.iter().all(|c| c.table != Some(t.id))).collect()));
        });
        // Yang tidak jadi disimpan dibuang dari memori mesin. Selama sedang disimpan tidak boleh dibuang.
        let held = Rc::new(Cell::new(true));
        let (mine, token) = (held.clone(), plan.token.clone());
        let wire = Wire::default();
        let cord = wire.clone();
        cleanup(move || {
            cord.cut();
            if mine.get() {
                release(token);
            }
        });
        // Baca ulang foldernya, dengan atau tanpa subfoldernya. Tandanya tetap sama, jadi yang ini tidak ikut dibuang.
        let deep = {
            let (held, token) = (held.clone(), plan.token.clone());
            move |on: bool| {
                if busy.get_untracked() {
                    return;
                }
                busy.set(true);
                bad.set(None);
                let (held, token, line) = (held.clone(), token.clone(), wire.clone());
                sh.keep_on(async move {
                    let got = post_on::<Plan>(&line, format!("/api/pick/{token}"), json!({ "deep": on })).await;
                    match got {
                        _ if !held.get() || !me.is_live() => release(token),
                        Ok(p) => {
                            held.set(false);
                            check(sh, p, into);
                        }
                        Err(e) => {
                            bad.set(Some(e));
                            busy.set(false);
                        }
                    }
                });
            }
        };
        let all = sheets.clone();
        let ok = computed(move || all.iter().any(|s| s.on.get()) && all.iter().filter(|s| s.on.get()).all(Draft::ok));
        let (all, token) = (sheets.clone(), plan.token.clone());
        let save = move || {
            if untracked(|| !ok.get() || busy.get()) {
                return;
            }
            busy.set(true);
            bad.set(None);
            held.set(false);
            let (held, token) = (held.clone(), token.clone());
            let picks: Vec<Value> = untracked(|| all.iter().enumerate().filter(|(_, s)| s.on.get()).map(|(i, s)| s.body(i)).collect());
            let was = old.get_untracked();
            Owner::detached().run(|| spawn(async move {
                match post::<Value>(format!("/api/upload/{token}"), json!({ "sheets": picks })).await {
                    Ok(r) => {
                        let (db, first) = (r["source"].as_i64().unwrap_or_default(), r["tables"][0].as_i64().unwrap_or_default());
                        let text = match &picks[..] {
                            [one] if one["mode"] == "new" => format!("\"{}\" saved as a table.", one["name"].as_str().unwrap_or_default()),
                            [one] => format!("\"{}\" updated.", was.iter().find(|t| one["table_id"] == t.id).map_or(one["name"].as_str().unwrap_or_default(), |t| &t.label)),
                            _ => format!("{} tables saved.", picks.len()),
                        };
                        if me.is_live() {
                            sh.dialog.set(None);
                            sh.go(if picks.len() > 1 { Page::Source(db) } else { browse(db, first) });
                        }
                        sh.toast(text, false, Some(("Automatic summary", Rc::new(move || sh.go(Page::Summary(first))))));
                        sh.read_origins().await;
                        _ = sh.read_sources().await;
                        // Halaman yang sedang membaca tabelnya ikut dihitung lagi.
                        sh.renewed.set(Rc::new(Renewed { cards: Vec::new(), tables: list(&r, "tables").iter().filter_map(Value::as_i64).collect() }));
                    }
                    // Mesin mengembalikan berkasnya, jadi pilihannya bisa diperbaiki tanpa memilih ulang.
                    Err(_) if !me.is_live() => release(token),
                    Err(e) => {
                        held.set(true);
                        bad.set(Some(e));
                        busy.set(false);
                    }
                }
            }));
        };
        let (plan2, tabs) = (plan.clone(), sheets.clone());
        let strip = view().flex_row().flex_wrap().gap(p(6.0)).mb(p(14.0)).children(plan.sheets.iter().enumerate().map(|(i, s)| {
            let (on, here) = (tabs[i].on, move || at.get() == i);
            row().gap(p(8.0)).px(p(12.0)).py(p(6.0)).rounded(p(8.0)).border(p(1.0)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Tab).label(s.name.clone())
                .border_color(move || if here() { ACTION } else { LINE }).bg(move || if here() { WASH } else { RAISE }).text_color(move || if on.get() { INK } else { INK3 }).on_press(move || at.set(i))
                .child(tick(format!("Include {}", s.name), on)).child(say(s.name.clone(), 600, 14.0, 21.0))
        }));
        let body = view().child(dynamic(move || Some(problem(&bad.get()?, None)))).when(plan.folder, |v| v.child(from_folder(sh, &plan, busy, deep))).when(plan.sheets.len() > 1, |v| v.child(strip)).child(dynamic(move || {
            let i = at.get();
            let (s, d) = (plan2.sheets.get(i)?, sheets.get(i)?.clone());
            let (mode, want, table) = (d.mode, d.want, d.table);
            let folder = plan2.folder;
            let ways = move || {
                let more = [("append", "Add to an existing table"), ("replace", "Replace an existing table's contents")];
                std::iter::once(("new", "New table")).chain(more.into_iter().filter(|m| old.with(|o| !o.is_empty()) && !(folder && m.0 == "append"))).map(|(a, b)| (a, b.to_string())).collect::<Vec<_>>()
            };
            let how = dynamic(move || select(sh, "Save as", move || mode.get(), ways(), move |m| mode.set(m)));
            let to = dynamic(move || if mode.get() == "new" {
                field("Table name", typed(want, "", false, || ()))
            } else {
                let all = std::iter::once((None, "Pick a table".to_string())).chain(old.with(|o| o.iter().map(|t| (Some(t.id), t.label.clone())).collect::<Vec<_>>())).collect();
                field("Table", select(sh, "Table", move || table.get(), all, move |t| table.set(t)))
            });
            Some(view().gap(p(13.0))
                .child(view().flex_row().items_start().gap(p(12.0)).child(field("Save as", view().child(how)).flex_1().min_w(p(0.0))).child(view().flex_1().min_w(p(0.0)).child(to)))
                .child(when(move || mode.get() == "append", || note("info", "Column names must match the target table. Columns missing from the file will be empty. A table that combines several uploads can't be updated from a file later.", false)))
                .child(say(format!("{}, {}. Check each column's type, especially numbers and dates.", count(s.rows, "row"), count(s.cols.len() as i64, "column")), 450, 14.0, 21.0).text_color(INK2))
                .child(scroll().horizontal().rounded(p(12.0)).border(p(1.0)).border_color(LINE).child(view().flex_row().min_w(p(812.0)).children(s.cols.iter().zip(d.cols.iter()).map(|(c, (name, kind))| column(sh, c, *name, *kind))))))
        }));
        let fine = move || if ok.get() && !busy.get() { 1.0f32 } else { 0.5 };
        (body, vec![
            button(Kind::Bare, "", if plan.folder { "Choose another folder" } else { "Choose another file" }).on_press(move || open(sh, None, into)),
            view().flex_1(),
            button(Kind::Main, "", "Save as table").opacity(fine).child(when(move || busy.get(), || spinner(14.0))).on_press(move || away(&(Rc::new(save.clone()) as crate::over::Go))),
        ])
    });
}
/// Apa saja isi foldernya, yang tidak ikut, dan pilihan membaca subfoldernya.
fn from_folder(sh: Shell, plan: &Rc<Plan>, busy: Signal<bool>, deep: impl Fn(bool) + 'static) -> View {
    let ((text, left), me, plan) = (gathered(plan), element_ref(), plan.clone());
    let (on, below) = (plan.deep, plan.below);
    let why = move || {
        let plan = plan.clone();
        sh.panel_by(&me, 420.0, move || view().px(p(14.0)).py(p(12.0)).gap(p(8.0)).children(plan.skipped.iter().chain(&plan.aside).map(|x| view().child(say(x.file.clone(), 650, 13.5, 20.25)).child(say(x.why.clone(), 450, 13.5, 20.25).text_color(INK2)))))
    };
    row().flex_wrap().justify_between().gap_x(p(16.0)).gap_y(p(6.0)).mb(p(14.0))
        .child(row().flex_wrap().gap(p(4.0)).child(say(text, 450, 14.0, 21.0))
            .when_some(left, |v, t| v.child(say(t, 450, 14.0, 21.0)).child(row().element_ref(&me).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label("See why some were left out").on_press(why).child(say("See why", 600, 14.0, 21.0).text_color(LINK)))))
        .when(on || below > 0, |v| v.child(check_box(if below > 0 { format!("Include subfolders ({})", count(below, "more file")) } else { "Include subfolders".into() }, move || on, deep).mx(p(-9.0)).opacity(move || if busy.get() { 0.5f32 } else { 1.0 })))
}
/// Kotak centang kecil.
fn tick(name: String, on: Signal<bool>) -> View {
    row().w(p(15.0)).h(p(15.0)).flex_none().justify_center().rounded(p(3.0)).border(p(1.0)).cursor_pointer().accessible(true).role(AccessibilityRole::Checkbox).label(name)
        .border_color(move || if on.get() { ACTION } else { EDGE }).bg(move || if on.get() { ACTION } else { CARD }).on_press(move || on.update(|o| *o = !*o))
        .child(when(move || on.get(), || icon("check", 11.0).text_color(ON_ACTION)))
}
const COL: f64 = 196.0;
fn column(sh: Shell, c: &SheetCol, name: Signal<String>, pick: Signal<String>) -> View {
    let off = move || pick.with(|k| k == "skip");
    let samples = c.samples.clone();
    view().min_w(p(COL)).flex_1()
        .child(view().p(p(9.0)).gap(p(6.0)).h(p(if c.note.is_some() { 134.0 } else { 96.0 })).bg(WASH)
            .child(typed(name, "", false, || ())).child(select(sh, "Column type", move || pick.get(), c.options.iter().map(|k| (k.clone(), kind(k))).collect(), move |k| pick.set(k)))
            .when_some(c.note.clone(), |v, n| v.child(say(n, 600, 12.5, 16.9).text_color(WARN))))
        .children(samples.into_iter().map(move |t| view().h(p(34.5)).px(p(18.0)).justify_center().border_t(p(1.0)).border_t_color(LINE2).child(say(t.unwrap_or_default(), 450, 13.0, 19.5).truncate().opacity(move || if off() { 0.4f32 } else { 1.0 }))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_says_how_much_of_it_was_read() {
        let left = |n: usize| vec![crate::data::Left::default(); n];
        let sheet = |files: i64| vec![crate::data::Sheet { files, ..Default::default() }];
        assert_eq!(gathered(&Plan::default()), ("No Excel or CSV files directly in this folder.".into(), None));
        assert_eq!(gathered(&Plan { files: 2, skipped: left(2), ..Plan::default() }), ("2 files, but none can be read.".into(), Some("2 files left out.".into())));
        assert_eq!(gathered(&Plan { files: 3, sheets: sheet(3), aside: left(1), ..Plan::default() }), ("3 files combined into one table.".into(), Some("1 sheet left out.".into())));
        assert_eq!(gathered(&Plan { files: 3, sheets: sheet(2), skipped: left(1), aside: left(2), ..Plan::default() }).1.unwrap(), "1 file and 2 sheets left out.");
    }

    #[test]
    fn a_dropped_file_address_becomes_a_path() {
        if !cfg!(windows) {
            assert_eq!(local("file:///home/me/toko%20kopi%20%C3%A9.csv"), Some("/home/me/toko kopi é.csv".into()));
            assert_eq!(local("file:///a/100%.csv"), Some("/a/100%.csv".into()));
        }
        assert_eq!(local("https://example.com/a.csv"), None);
        assert_eq!(windows("", "/C:/data/a.csv"), "C:/data/a.csv");
        assert_eq!(windows("nas", "/share/a.csv"), "//nas/share/a.csv");
    }
}
