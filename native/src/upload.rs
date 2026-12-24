//! Unggah dua langkah: baca berkasnya dulu, periksa kolomnya, baru simpan.
use crate::app::{Page, Shell};
use crate::data::{Fail, Plan, Schema, SheetCol, Table, del, get, post, upload};
use crate::format::count;
use crate::look::*;
use crate::over::{away, select};
use crate::ui::*;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cell::Cell;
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
    open(sh, None);
}

pub fn open(sh: Shell, file: Option<PathBuf>) {
    let first = Rc::new(Cell::new(file));
    sh.dialog("Upload file", 520.0, move || {
        let (busy, bad, over) = (signal(false), signal(None::<Fail>), signal(false));
        // Mesin menahan isi berkas di memori, jadi yang datang setelah dialognya ditutup atau diganti langsung dibuang.
        let me = Owner::current();
        let turn = Rc::new(Cell::new(0u32));
        let read = {
            let turn = turn.clone();
            move |f: PathBuf| {
                let (turn, now) = (turn.clone(), turn.get() + 1);
                turn.set(now);
                busy.set(true);
                bad.set(None);
                Owner::detached().run(|| spawn(async move {
                    let got = upload(f).await;
                    if !me.is_live() || turn.get() != now {
                        return release(got.map(|p| p.token).unwrap_or_default());
                    }
                    match got {
                        Ok(p) => check(sh, p),
                        Err(e) => {
                            bad.set(Some(e));
                            busy.set(false);
                        }
                    }
                }));
            }
        };
        if let Some(f) = first.take() {
            read(f);
        }
        let (choose, drop_in) = (read.clone(), read);
        let choose = move || {
            let read = choose.clone();
            spawn(async move {
                match file_dialog().title("Choose a file").filter(FileFilter::new("Tables", TYPES)).open_file().await {
                    Ok(Some(f)) => read(f),
                    Ok(None) => {}
                    Err(e) => bad.set(Some(Fail { message: "The file picker could not be opened. Drag the file here instead.".into(), detail: Some(e), code: 0 })),
                }
            });
        };
        let body = view().child(dynamic(move || Some(problem(&bad.get()?, None))))
            .child(view().items_center().gap(p(11.0)).px(p(20.0)).py(p(36.0)).rounded(p(12.0)).border(p(2.0)).border_dashed().border_color(move || if over.get() { FOCUS } else { EDGE }).text_color(INK2)
                .on_file_drag_enter(move || over.set(true)).on_file_drag_leave(move || over.set(false))
                .on_file_drop(move |e: &FileDropEvent| {
                    over.set(false);
                    if let Some(f) = dropped(e) {
                        drop_in(f);
                    }
                })
                .child(dynamic(move || {
                    if busy.get() {
                        return row().gap(p(10.0)).py(p(20.0)).child(spinner(16.0)).child(say("Reading file\u{2026}", 450, 14.0, 21.0));
                    }
                    let choose = choose.clone();
                    view().items_center().gap(p(11.0)).child(icon("sheet", 30.0)).child(say("Drag a file here, or", 450, 14.0, 21.0)).child(button(Kind::Main, "", "Choose file").on_press(move || choose()))
                        .child(say("CSV, TSV, Excel (.xlsx, .xls), or ODS. Contents are stored only on this computer.", 450, 12.5, 18.75).text_center())
                })));
        (body, Vec::new())
    });
}

fn kind(k: &str) -> String {
    match k {
        "number" => "Number (1234.5)",
        "number_dot" => "Number (1.234,5)",
        "number_comma" => "Number (1,234.5)",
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

/// Langkah kedua: periksa jenis tiap kolom, lalu simpan.
fn check(sh: Shell, plan: Plan) {
    let plan = Rc::new(plan);
    sh.dialog(format!("Check {}", plan.file), 860.0, move || {
        let plan = plan.clone();
        let sheets: Rc<Vec<Draft>> = Rc::new(plan.sheets.iter().map(|s| Draft {
            on: signal(s.rows > 0),
            mode: signal("new"),
            want: signal(s.name.clone()),
            table: signal(None),
            cols: Rc::new(s.cols.iter().map(|c| (signal(c.name.clone()), signal(c.kind.clone()))).collect()),
        }).collect());
        let (at, busy, bad) = (signal(0usize), signal(false), signal(None::<Fail>));
        // Tabel yang sudah ada di berkas unggahan, untuk ditambah atau diganti isinya.
        let old = signal(Rc::new(Vec::<Table>::new()));
        if let Some(id) = untracked(|| sh.sources.with(|l| l.iter().flat_map(|l| l.iter()).find(|s| s.kind == "uploads").map(|s| s.id))) {
            spawn(async move { old.set(Rc::new(get::<Schema>(format!("/api/sources/{id}/schema")).await.unwrap_or_default().tables)) });
        }
        // Yang tidak jadi disimpan dibuang dari memori mesin. Selama sedang disimpan tidak boleh dibuang.
        let held = Rc::new(Cell::new(true));
        let (mine, token) = (held.clone(), plan.token.clone());
        cleanup(move || if mine.get() {
            release(token);
        });
        let all = sheets.clone();
        let ok = computed(move || all.iter().any(|s| s.on.get()) && all.iter().filter(|s| s.on.get()).all(Draft::ok));
        let me = Owner::current();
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
            Owner::detached().run(|| spawn(async move {
                match post::<Value>(format!("/api/upload/{token}"), json!({ "sheets": picks })).await {
                    Ok(r) => {
                        let (db, first) = (r["source"].as_i64().unwrap_or_default(), r["tables"][0].as_i64().unwrap_or_default());
                        let text = if picks.len() > 1 { format!("{} tables saved.", picks.len()) } else { format!("\"{}\" saved as a table.", picks[0]["name"].as_str().unwrap_or_default()) };
                        if me.is_live() {
                            sh.dialog.set(None);
                            sh.go(Page::Source(db));
                        }
                        sh.toast(text, false, Some(("Automatic summary", Rc::new(move || sh.go(Page::Summary(first))))));
                        sh.watch_sources().await;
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
        let body = view().child(dynamic(move || Some(problem(&bad.get()?, None)))).when(plan.sheets.len() > 1, |v| v.child(strip)).child(dynamic(move || {
            let i = at.get();
            let (s, d) = (plan2.sheets.get(i)?, sheets.get(i)?.clone());
            let (mode, want, table) = (d.mode, d.want, d.table);
            let ways = move || {
                let more = [("append", "Add to an existing table"), ("replace", "Replace an existing table's contents")];
                std::iter::once(("new", "New table")).chain(more.into_iter().filter(|_| old.with(|o| !o.is_empty()))).map(|(a, b)| (a, b.to_string())).collect::<Vec<_>>()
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
                .child(when(move || mode.get() == "append", || note("info", "Column names must match the target table. Columns missing from the file will be empty.", false)))
                .child(say(format!("{}, {}. Check each column's type, especially numbers and dates.", count(s.rows, "row"), count(s.cols.len() as i64, "column")), 450, 14.0, 21.0).text_color(INK2))
                .child(scroll().horizontal().rounded(p(12.0)).border(p(1.0)).border_color(LINE).child(view().flex_row().min_w(p(812.0)).children(s.cols.iter().zip(d.cols.iter()).map(|(c, (name, kind))| column(sh, c, *name, *kind))))))
        }));
        let fine = move || if ok.get() && !busy.get() { 1.0f32 } else { 0.5 };
        (body, vec![
            button(Kind::Bare, "", "Choose another file").on_press(move || open(sh, None)),
            view().flex_1(),
            button(Kind::Main, "", "Save as table").opacity(fine).child(when(move || busy.get(), || spinner(14.0))).on_press(move || away(&(Rc::new(save.clone()) as crate::over::Go))),
        ])
    });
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
