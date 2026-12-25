//! Asal tabel di "My files": berkas atau folder yang diingat Tilik, umurnya, dan cara membaca ulang isinya. Pasangannya di web: files.js.
use crate::app::{Page, Shell};
use crate::copies::{Renewed, age_of, chip, news, old_copy, way};
use crate::data::{Origin, Table, Used, Wire, del, get, post, post_on};
use crate::format::{ago, count};
use crate::look::*;
use crate::over::{Row, item};
use crate::query::list;
use crate::soft::*;
use crate::ui::*;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

/// Pesan mesin untuk yang dihentikan sendiri, jadi tidak perlu diberitahukan.
const STOPPED: &str = "Reading was stopped.";

/// Beberapa nama di dalam kalimat. Yang kebanyakan cukup dihitung.
fn names<'a>(all: impl IntoIterator<Item = &'a str>, most: usize) -> String {
    let all: Vec<&str> = all.into_iter().collect();
    let shown = all.iter().take(most).map(|n| format!("\u{201c}{n}\u{201d}")).collect::<Vec<_>>().join(", ");
    if all.len() > most { format!("{shown} and {} more", all.len() - most) } else { shown }
}
fn texts(v: &Value) -> impl Iterator<Item = &str> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str)
}

impl Origin {
    pub fn what(&self) -> &'static str {
        if self.folder { "folder" } else { "file" }
    }
    /// Sudah diketahui letaknya, jadi bisa dibaca ulang tanpa bertanya.
    fn known(&self) -> bool {
        self.path.is_some() && !self.many
    }
    /// Umur isinya, misalnya "From Targets.xlsx, read 3 days ago".
    pub fn text(&self) -> String {
        if self.many {
            return "Combined from several uploads".into();
        }
        let from = if self.folder { format!("{} in {}", count(self.files, "file"), self.file) } else { self.file.clone() };
        format!("From {from}, read {}", ago(self.at.as_deref().unwrap_or_default()))
    }
    /// Hal yang perlu diketahui tentang berkasnya sekarang.
    pub fn news(&self) -> Option<String> {
        match self.state.as_deref() {
            _ if self.busy => Some("Updating\u{2026}".into()),
            _ if self.many => None,
            _ if self.error.is_some() => Some("The last update failed.".into()),
            Some("gone") => Some(format!("The {} is no longer there.", self.what())),
            Some("changed") => Some(format!("The {} has changed.", self.what())),
            _ => None,
        }
    }
    /// Umur dan kabarnya, selain yang sudah terlihat dari tombol yang sedang berputar.
    pub fn line(&self) -> String {
        self.text() + &self.news().filter(|_| !self.busy).map_or(String::new(), |n| format!(". {n}"))
    }
}

/// Apa saja yang berbeda dari berkas yang terakhir dibaca, satu kalimat untuk masing-masing.
fn doubts(r: &Value) -> Vec<String> {
    let (c, mut out) = (&r["check"], Vec::new());
    let many = |l: &Value| l.as_array().is_some_and(|l| l.len() > 1);
    let text = |v: &Value| v.as_str().map_or_else(|| if v.is_null() { String::new() } else { v.to_string() }, String::from);
    if let [was, now] = &list(c, "sheet") {
        out.push(format!("The sheet \u{201c}{}\u{201d} is no longer there. \u{201c}{}\u{201d} would be used instead.", text(was), text(now)));
    }
    if !list(c, "missing").is_empty() {
        let (a, b, d) = if many(&c["missing"]) { ("Columns", "are", "They") } else { ("Column", "is", "It") };
        out.push(format!("{a} {} {b} no longer in the file. {d} would stay in the table, but empty.", names(texts(&c["missing"]), 4)));
    }
    if !list(r, "added").is_empty() {
        out.push(format!("New in the file: {}. {} would be added.", names(texts(&r["added"]), 4), if many(&r["added"]) { "These columns" } else { "This column" }));
    }
    for m in list(c, "misfit") {
        let kind = match m["kind"].as_str().unwrap_or_default().split('_').next() {
            Some("number") => "a number",
            Some("date") => "a date",
            Some("bool") => "yes or no",
            _ => "something else",
        };
        let n = m["count"].as_i64().unwrap_or(0);
        out.push(format!("\u{201c}{}\u{201d} should be {kind}, but {} can't be read that way, such as \u{201c}{}\u{201d}. {} would be left empty.", text(&m["name"]), count(n, "cell"), text(&m["example"]), if n > 1 { "They" } else { "It" }));
    }
    if !list(c, "gone").is_empty() {
        out.push(format!("No longer in the folder: {}. {} rows would be removed.", names(texts(&c["gone"]), 4), if many(&c["gone"]) { "Their" } else { "Its" }));
    }
    let lost = list(c, "lost");
    out.extend(lost.iter().take(4).map(|l| format!("\u{201c}{}\u{201d} can't be used anymore. {}", text(&l["file"]), text(&l["why"]))));
    if lost.len() > 4 {
        out.push(format!("{} can't be used anymore.", count(lost.len() as i64 - 4, "more file")));
    }
    out
}
/// Kabar setelah isinya diganti.
fn updated(name: &str, r: &Value) -> String {
    let files = r["files"].as_i64().unwrap_or(1);
    let mut out = format!("\u{201c}{name}\u{201d} updated: {}{}.", count(r["rows"].as_i64().unwrap_or(0), "row"), if files > 1 { format!(" from {}", count(files, "file")) } else { String::new() });
    if !list(r, "added").is_empty() {
        out += &format!(" New: {}.", names(texts(&r["added"]), 4));
    }
    let left = list(r, "skipped");
    if !left.is_empty() {
        out += &format!(" {} left out: {}.", count(left.len() as i64, "file"), names(left.iter().filter_map(|s| s["file"].as_str()), 2));
    }
    out
}

/// Isi dialog selama menunggu jendela sistem dijawab. other: cara lain, kalau jendelanya tidak kelihatan.
pub fn waiting(what: &str, other: Option<Rc<dyn Fn()>>) -> View {
    view().items_center().gap(p(11.0)).text_color(INK2).child(spinner(20.0)).child(say(format!("Choose the {what} in the window that just opened."), 450, 14.0, 21.0).text_center())
        .when_some(other, |v, go| v.child(row().cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label("No window? Choose it here instead").on_press(move || go()).child(say("No window? Choose it here instead", 600, 12.5, 18.75).text_color(LINK))))
}

impl Shell {
    pub async fn read_origins(self) {
        if let Ok(all) = get::<Vec<Origin>>("/api/origins").await {
            self.origins.set(Some(Rc::new(all)));
        }
    }
    pub fn origin_of(&self, table: i64) -> Option<Origin> {
        self.origins.with(|l| l.iter().flat_map(|l| l.iter()).find(|o| o.table == table).cloned())
    }
    fn mark_file(&self, table: i64, busy: bool) {
        self.origins.update(|l| if let Some(o) = l.as_mut().and_then(|l| Rc::make_mut(l).iter_mut().find(|o| o.table == table)) {
            o.busy = busy;
        });
    }
    async fn files_changed(self, tables: Vec<i64>, cards: Vec<i64>) {
        self.read_origins().await;
        self.read_copies().await;
        _ = self.read_sources().await;
        if !tables.is_empty() || !cards.is_empty() {
            self.renewed.set(Rc::new(Renewed { cards, tables }));
        }
    }
    /// Kirim permintaannya sambil menampilkan dialog tunggu, karena jendela sistemnya terbuka di luar Tilik.
    /// None kalau dialognya ditutup lebih dulu.
    async fn pick_file(self, id: i64, name: &str, what: &'static str) -> Option<Result<Value, crate::data::Fail>> {
        let (wire, open) = (Wire::default(), Rc::new(Cell::new(true)));
        let (cord, live) = (wire.clone(), open.clone());
        self.dialog(format!("Update \u{201c}{name}\u{201d}"), 460.0, move || {
            let (cord, live) = (cord.clone(), live.clone());
            cleanup(move || if live.replace(false) {
                // Sambungannya diputus, jadi berkas yang dipilih belakangan tidak ikut dibaca.
                cord.cut();
                self.keep_on(del(format!("/api/tables/{id}/update")));
            });
            let other: Option<Rc<dyn Fn()>> = (what == "file").then(|| Rc::new(move || crate::upload::open(self, None, Some(id))) as Rc<dyn Fn()>);
            let body = view().child(view().px(p(20.0)).py(p(36.0)).rounded(p(12.0)).border(p(2.0)).border_dashed().border_color(EDGE).child(waiting(what, other)))
                .child(say("Tilik remembers where it is, so the next update won't ask.", 450, 12.5, 18.75).text_color(INK2).mt(p(12.0)));
            (body, Vec::new())
        });
        let got = post_on::<Value>(&wire, format!("/api/tables/{id}/update"), json!({ "pick": true, "sure": false })).await;
        open.replace(false).then(|| {
            self.dialog.set(None);
            got
        })
    }
    /// Baca ulang berkas asal tabel ini. pick: lokasinya dipilih dulu.
    pub async fn update_file(self, id: i64, name: String, mut pick: bool) {
        let mut sure = false;
        loop {
            let o = untracked(|| self.origin_of(id));
            let what = o.as_ref().map_or("file", |o| o.what());
            // Tabel yang diunggah sebelum lokasinya diingat, atau yang berkasnya diseret ke jendela.
            pick |= !sure && o.as_ref().is_none_or(|o| o.path.is_none());
            let got = if pick {
                let Some(got) = self.pick_file(id, &name, what).await else { return };
                got
            } else {
                self.mark_file(id, true);
                let slow = self.slowly(format!("Reading {}. You can keep working.", o.as_ref().map_or("the file", |o| &o.file)));
                let got = post::<Value>(format!("/api/tables/{id}/update"), json!({ "pick": false, "sure": sure })).await;
                slow.cancel();
                self.mark_file(id, false);
                got
            };
            let r = match got {
                Ok(r) => r,
                Err(e) => {
                    if e.message != STOPPED {
                        self.toast(format!("\u{201c}{name}\u{201d} could not be updated. {}", e.whole()), true, None);
                    }
                    return self.read_origins().await;
                }
            };
            if r["cancelled"] == true {
                return;
            }
            if let Some(why) = r["unable"].as_str() {
                return if what == "file" { crate::upload::open(self, None, Some(id)) } else { self.toast(format!("A window for choosing a folder can't be opened on this computer: {why}."), true, None) };
            }
            if let Some(need) = r["need"].as_str() {
                self.read_origins().await;
                let (file, gone) = (r["file"].as_str().unwrap_or_default(), r["gone"].as_str().unwrap_or_default());
                let text = format!("Tilik last read it from {gone}. If it was moved or renamed, choose it again. Until then, the table keeps its current contents.");
                let yes = if need == "folder" { "Choose folder" } else { "Choose file" };
                if !self.sure(format!("\u{201c}{file}\u{201d} is no longer there"), (yes, "Cancel"), Kind::Main, move || view().child(say(text.clone(), 450, 14.0, 21.0))).await {
                    return;
                }
                (pick, sure) = (true, false);
                continue;
            }
            if r["check"].is_object() {
                let (all, what) = (doubts(&r), if r["folder"] == true { "folder" } else { "file" });
                let body = move || view().gap(p(10.0)).child(say(format!("The {what} is different from the last time. Nothing has been changed yet."), 450, 14.0, 21.0))
                    .children(all.iter().map(|t| view().flex_row().items_start().gap(p(9.0)).pl(p(4.0)).child(view().w(p(5.0)).h(p(5.0)).mt(p(8.0)).flex_none().rounded(p(3.0)).bg(INK3)).child(say(t.clone(), 450, 14.0, 21.0).flex_1())));
                if !self.sure(format!("Update \u{201c}{name}\u{201d} anyway?"), ("Update anyway", "Keep the current contents"), Kind::Main, body).await {
                    return;
                }
                (pick, sure) = (false, true);
                continue;
            }
            self.files_changed(vec![id], Vec::new()).await;
            return self.toast(updated(&name, &r), false, None);
        }
    }
    pub fn stop_file(self, id: i64) {
        self.keep_on(async move {
            match del(format!("/api/tables/{id}/update")).await {
                Ok(_) => self.read_origins().await,
                Err(e) => self.failed(&e),
            }
        });
    }
    /// Ada yang bisa diperbarui tanpa memilih apa-apa lagi.
    pub fn can_update(&self) -> bool {
        self.copies.with(|l| l.as_ref().is_some_and(|l| !l.is_empty())) || self.origins.with(|l| l.iter().flat_map(|l| l.iter()).any(Origin::known))
    }
    /// Perbarui semua salinan database dan semua berkas sekaligus. tables: semua tabel di "My files".
    pub async fn update_all(self, tables: Rc<Vec<Table>>) {
        if self.renewing.get_untracked() {
            return;
        }
        self.renewing.set(true);
        let ask = self.update_each(&tables).await;
        self.renewing.set(false);
        // Yang susunannya berubah ditanyakan satu per satu.
        for o in ask {
            self.update_file(o.table, o.name, false).await;
        }
    }
    async fn update_each(self, tables: &[Table]) -> Vec<Origin> {
        let slow = self.slowly("Updating. You can keep working.".into());
        self.read_origins().await;
        self.read_copies().await;
        let mine: HashSet<i64> = self.copies.get_untracked().iter().flat_map(|l| l.iter()).filter_map(|c| c.table).collect();
        let had = self.origins.get_untracked().unwrap_or_default();
        let unknown: Vec<&str> = tables.iter().filter(|t| !mine.contains(&t.id) && !had.iter().any(|o| o.table == t.id && (o.many || o.path.is_some()))).map(|t| t.label.as_str()).collect();
        let copies = spawn(self.copy_all());
        let (mut done, mut bad, mut ask, mut same) = (Vec::new(), Vec::new(), Vec::new(), 0);
        for o in had.iter().filter(|o| o.known() && !o.busy) {
            self.mark_file(o.table, true);
            match post::<Value>(format!("/api/tables/{}/update", o.table), json!({ "lazy": true })).await {
                Ok(r) if r["same"] == true => same += 1,
                Ok(r) if r["need"].is_string() => bad.push((o.name.clone(), format!("{} is no longer there.", o.path.as_deref().unwrap_or_default()))),
                Ok(r) if r["check"].is_object() => ask.push(o.clone()),
                Ok(_) => done.push(o.table),
                Err(e) if e.message == STOPPED => {}
                Err(e) => bad.push((o.name.clone(), e.whole())),
            }
            self.mark_file(o.table, false);
        }
        let (cards, mut fail) = copies.await;
        slow.cancel();
        fail.extend(bad);
        let n = cards.len() + done.len();
        self.files_changed(done, cards).await;
        let text = summary(n, same, &fail, &unknown, ask.is_empty());
        if !text.is_empty() {
            self.toast(text, !fail.is_empty(), None);
        }
        ask
    }
    /// Pilihan untuk memperbarui data sebuah hasil, untuk ditaruh di atas sebuah menu.
    pub fn age_menu(self, used: &[Used]) -> Vec<Row> {
        if used.is_empty() {
            return Vec::new();
        }
        let one = |u: &Used| {
            let (me, name) = (u.clone(), if used.len() > 1 { format!("Update \"{}\"", u.name) } else if u.file.is_some() { "Update from file".into() } else { "Update copy".into() });
            item("refresh", name, move || self.renew(&me))
        };
        std::iter::once(Row::Title(age_of(used))).chain(used.iter().filter(|u| !u.many).map(one)).chain([Row::Line]).collect()
    }
    /// Perbarui satu salinan atau satu berkas yang dibaca sebuah hasil.
    fn renew(self, u: &Used) {
        let (u, file) = (u.clone(), u.file.is_some());
        self.keep_on(async move { if file { self.update_file(u.table, u.name, false).await } else { self.keep_copy(u.card, u.name).await } });
    }
}
/// Ringkasan setelah semuanya diperbarui. calm: tidak ada yang masih perlu ditanyakan.
fn summary(n: usize, same: i64, fail: &[(String, String)], unknown: &[&str], calm: bool) -> String {
    let mut out = Vec::new();
    if n > 0 {
        out.push(format!("{} updated.", count(n as i64, "table")));
    } else if fail.is_empty() && calm {
        out.push("Everything is up to date.".into());
    }
    if n > 0 && same > 0 {
        out.push(format!("{} had no changes.", count(same, "file")));
    }
    out.extend(fail.iter().map(|(name, e)| format!("\u{201c}{name}\u{201d} could not be updated: {e}")));
    if !unknown.is_empty() {
        out.push(format!("Skipped {}: choose {} once with \u{201c}Update from file\u{201d}.", names(unknown.iter().copied(), 4), if unknown.len() > 1 { "their files" } else { "its file" }));
    }
    out.join(" ")
}

/// Daftar salinan dan berkas yang dibaca sebuah hasil, dengan tombol untuk memperbaruinya.
fn used_list(sh: Shell, used: Rc<Vec<Used>>) -> View {
    if used.iter().any(|u| u.file.is_some()) {
        sh.keep_on(sh.read_origins());
    }
    if used.iter().any(|u| u.file.is_none()) {
        sh.keep_on(sh.read_copies());
    }
    let (live, many) = (used.iter().any(|u| u.file.is_none()), used.len() > 1);
    let head = match (live, many) {
        (true, true) => "These results use copies on this computer, not the live data.",
        (true, _) => "This result uses a copy on this computer, not the live data.",
        (_, true) => "These results show the files as last read.",
        _ => "This result shows the file as last read.",
    };
    view().px(p(14.0)).py(p(13.0)).gap(p(12.0)).child(say(head, 450, 14.0, 21.0)).children(used.iter().map(|u| {
        let u = u.clone();
        view().child(dynamic(move || {
            let (o, c) = (sh.origin_of(u.table).filter(|_| u.file.is_some()), sh.copy_of(u.card).filter(|_| u.file.is_none()));
            let me = u.clone();
            let (to, about, busy) = match &u.file {
                Some(f) => {
                    let o = o.unwrap_or_else(|| Origin { file: f.clone(), many: u.many, at: u.at.clone(), ..Origin::default() });
                    (Page::Table(u.table), o.line(), o.busy)
                }
                None => {
                    let at = c.as_ref().map_or(u.at.clone(), |c| c.at.clone());
                    let age = at.map_or("not copied yet".into(), |at| format!("copied {}", ago(&at)));
                    (Page::card(u.card), u.source.iter().cloned().chain([age]).collect::<Vec<_>>().join(", "), c.as_ref().is_some_and(|c| c.busy))
                }
            };
            view().gap(p(8.0))
                .child(row().gap(p(10.0)).child(view().flex_1().min_w(p(0.0)).child(way(sh, u.name.clone(), to)).child(say(about, 450, 12.5, 18.75).text_color(INK2)))
                    .when(!u.many, |v| v.child(job(|s| small(s, "Update"), "refresh", busy, move || sh.renew(&me)))))
                .children(c.iter().flat_map(news))
        }))
    }))
}
/// Umur salinan dan berkas di bawah hasil sebuah pertanyaan.
pub fn used_copies(sh: Shell, used: &[Used]) -> View {
    let (all, sign) = (Rc::new(used.to_vec()), if used.iter().all(|u| u.file.is_some()) { "sheet" } else { "copy" });
    chip(sh, "Age of the data", icon(sign, 14.0), age_of(used), false, 360.0, move || used_list(sh, all.clone()))
}
/// Di kartu dashboard, umur salinan baru disebut setelah sehari, dan berkas hanya kalau isinya sudah berubah. Hasilnya ikon dan tulisannya.
pub fn aged(sh: Shell, used: &[Used]) -> Option<(&'static str, String)> {
    let moved = used.iter().filter(|u| u.file.is_some()).any(|u| sh.origin_of(u.table).is_some_and(|o| o.state.as_deref() == Some("changed")));
    if moved { Some(("sheet", "File changed".into())) } else { old_copy(used).map(|t| ("copy", t)) }
}
/// tiny: tempatnya sempit, jadi cukup ikonnya.
pub fn card_age(sh: Shell, used: &[Used], tiny: bool) -> Option<View> {
    let (sign, text) = aged(sh, used)?;
    let (all, me) = (Rc::new(used.to_vec()), element_ref());
    Some(row().element_ref(&me).h(p(24.0)).px(p(6.0)).gap(p(4.0)).flex_none().rounded(p(6.0)).text_color(INK2).cursor_pointer().soft().hover(|s| s.bg(WASH)).focusable(true).accessible(true).role(AccessibilityRole::Button).label(format!("{text}. {}", age_of(used)))
        .on_press(move || {
            let all = all.clone();
            sh.panel_by(&me, 360.0, move || used_list(sh, all.clone()));
        })
        .child(if tiny { icon(sign, 14.0).into_element() } else { say(text, 500, 12.0, 18.0).whitespace_nowrap().into_element() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_file_is_explained_before_anything_is_replaced() {
        let lost = [1, 2, 3, 4, 5, 6].map(|n| json!({ "file": format!("{n}.csv"), "why": "It is empty." }));
        let r = json!({ "check": { "sheet": ["Jan", "Feb"], "missing": ["City"], "misfit": [{ "name": "Total", "kind": "number_dot", "count": 2, "example": "n/a" }], "gone": ["a.csv", "b.csv"], "lost": lost },
            "added": ["Note", "Tax"], "folder": true });
        let all = doubts(&r);
        assert_eq!(all[0], "The sheet \u{201c}Jan\u{201d} is no longer there. \u{201c}Feb\u{201d} would be used instead.");
        assert_eq!(all[1], "Column \u{201c}City\u{201d} is no longer in the file. It would stay in the table, but empty.");
        assert_eq!(all[2], "New in the file: \u{201c}Note\u{201d}, \u{201c}Tax\u{201d}. These columns would be added.");
        assert_eq!(all[3], "\u{201c}Total\u{201d} should be a number, but 2 cells can't be read that way, such as \u{201c}n/a\u{201d}. They would be left empty.");
        assert_eq!(all[4], "No longer in the folder: \u{201c}a.csv\u{201d}, \u{201c}b.csv\u{201d}. Their rows would be removed.");
        assert_eq!((all.len(), all[5].as_str(), all[9].as_str()), (10, "\u{201c}1.csv\u{201d} can't be used anymore. It is empty.", "2 more files can't be used anymore."));
        assert!(doubts(&json!({ "check": { "sheet": null } })).is_empty());
    }

    #[test]
    fn updates_are_summed_up_in_one_message() {
        assert_eq!(updated("Sales", &json!({ "rows": 1, "files": 1, "added": [] })), "\u{201c}Sales\u{201d} updated: 1 row.");
        let r = json!({ "rows": 1200, "files": 3, "added": ["Tax"], "skipped": [{ "file": "a.csv" }, { "file": "b.csv" }, { "file": "c.csv" }] });
        assert_eq!(updated("Sales", &r), "\u{201c}Sales\u{201d} updated: 1,200 rows from 3 files. New: \u{201c}Tax\u{201d}. 3 files left out: \u{201c}a.csv\u{201d}, \u{201c}b.csv\u{201d} and 1 more.");
        assert_eq!(summary(0, 2, &[], &[], true), "Everything is up to date.");
        assert_eq!(summary(0, 0, &[], &[], false), "");
        assert_eq!(summary(2, 1, &[("A".into(), "Gone.".into())], &["B", "C"], true), "2 tables updated. 1 file had no changes. \u{201c}A\u{201d} could not be updated: Gone. Skipped \u{201c}B\u{201d}, \u{201c}C\u{201d}: choose their files once with \u{201c}Update from file\u{201d}.");
    }

    #[test]
    fn a_table_says_where_it_came_from() {
        let mut o = Origin { file: "Q1".into(), folder: true, files: 3, at: Some("2999-01-01 00:00:00".into()), state: Some("gone".into()), ..Origin::default() };
        assert_eq!(o.line(), "From 3 files in Q1, read just now. The folder is no longer there.");
        o.busy = true;
        assert_eq!((o.line(), o.news()), ("From 3 files in Q1, read just now".into(), Some("Updating\u{2026}".into())));
        (o.busy, o.many) = (false, true);
        assert_eq!(o.line(), "Combined from several uploads");
    }
}
