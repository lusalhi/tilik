//! Salinan hasil pertanyaan di komputer ini: keadaannya, umurnya, dan tombol untuk memperbaruinya. Pasangannya di web: copies.js.
use crate::app::{Page, Shell};
use crate::data::{Copied, Used, del, get, post};
use crate::format::{ago, count, when as clock};
use crate::look::*;
use crate::soft::*;
use crate::source::browse;
use crate::ui::*;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// Pertanyaan yang salinannya, dan tabel yang berkasnya, baru saja berganti isi. Hasil yang membacanya perlu dihitung lagi.
#[derive(Clone, Debug, Default)]
pub struct Renewed {
    pub cards: Vec<i64>,
    pub tables: Vec<i64>,
}
impl Renewed {
    pub fn has(&self, used: &[Used]) -> bool {
        used.iter().any(|u| if u.file.is_some() { self.tables.contains(&u.table) } else { self.cards.contains(&u.card) })
    }
}

pub const WHY: &str = "Its result becomes a table in \u{201c}My files\u{201d}, so you can combine it with uploaded files. You decide when to update it. The copy isn't encrypted.";
/// Pesan mesin untuk yang dihentikan sendiri, jadi tidak perlu diberitahukan.
const STOPPED: &str = "Copying was stopped.";

impl Shell {
    /// Selama ada yang sedang disalin atau dibaca, keadaannya dicek berkala.
    pub fn watch_files(self) {
        let busy = computed(move || self.copies.with(|l| l.iter().flat_map(|l| l.iter()).any(|c| c.busy)) || self.origins.with(|l| l.iter().flat_map(|l| l.iter()).any(|o| o.busy)));
        effect(move || if busy.get() {
            set_interval(Duration::from_millis(1500), move || _ = spawn(async move {
                self.read_copies().await;
                self.read_origins().await;
            }));
        });
    }
    pub async fn read_copies(self) {
        if let Ok(all) = get::<Vec<Copied>>("/api/copies").await {
            self.copies.set(Some(Rc::new(all)));
        }
    }
    /// Nomor sumber "My files".
    pub fn files(&self) -> Option<i64> {
        self.sources.with(|l| l.iter().flat_map(|l| l.iter()).find(|s| s.kind == "uploads").map(|s| s.id))
    }
    fn find_copy(&self, ok: impl Fn(&Copied) -> bool) -> Option<Copied> {
        self.copies.with(|l| l.iter().flat_map(|l| l.iter()).find(|c| ok(c)).cloned())
    }
    /// Salinan milik satu pertanyaan, atau yang menjadi satu tabel.
    pub fn copy_of(&self, card: i64) -> Option<Copied> {
        self.find_copy(|c| c.card == card)
    }
    pub fn copy_in(&self, table: i64) -> Option<Copied> {
        self.find_copy(|c| c.table == Some(table))
    }
    /// Kerjakan `f` setiap kali ada yang baru diperbarui dan termasuk yang dibaca di sini.
    pub fn on_renewed(self, mine: impl Fn(&Renewed) -> bool + 'static, f: impl Fn(&Renewed) + 'static) {
        let first = Cell::new(true);
        effect(move || {
            let now = self.renewed.get();
            if !first.replace(false) && untracked(|| mine(&now)) {
                untracked(|| f(&now));
            }
        });
    }
    /// Beri tahu kalau pekerjaannya ternyata lama. Pemberitahuannya dibatalkan oleh pemanggil begitu selesai.
    pub fn slowly(self, text: String) -> Spawned<()> {
        set_timeout(Duration::from_millis(1500), move || self.toast(text, false, None))
    }
    /// Kerjakan sesuatu yang tetap jalan walaupun halamannya ditinggalkan.
    pub fn keep_on<T: 'static>(self, f: impl Future<Output = T> + 'static) {
        Owner::detached().run(|| _ = spawn(f));
    }

    fn mark_copy(&self, id: i64, name: &str, busy: bool) {
        self.copies.update(|l| {
            let all = Rc::make_mut(l.get_or_insert_default());
            match all.iter_mut().find(|c| c.card == id) {
                Some(c) => c.busy = busy,
                None if busy => all.push(Copied { card: id, name: Some(name.into()), busy, ..Copied::default() }),
                None => {}
            }
        });
    }
    async fn copies_changed(self) {
        self.read_copies().await;
        _ = self.read_sources().await;
        self.read_library().await;
    }
    /// Buat salinannya, atau perbarui yang sudah ada.
    pub async fn keep_copy(self, id: i64, name: String) {
        if untracked(|| self.copy_of(id)).is_none() {
            self.read_copies().await;
        }
        let old = untracked(|| self.copy_of(id)).is_some_and(|c| c.at.is_some());
        self.mark_copy(id, &name, true);
        let slow = self.slowly(format!("{} \"{name}\". You can keep working.", if old { "Updating the copy of" } else { "Copying" }));
        let got = post::<Option<Copied>>(format!("/api/cards/{id}/copy"), json!({})).await;
        slow.cancel();
        self.copies_changed().await;
        match got {
            Ok(done) => {
                let done = done.unwrap_or_default();
                let rows = count(done.rows.unwrap_or(0), "row");
                self.renewed.set(Rc::new(Renewed { cards: vec![id], tables: Vec::new() }));
                let open = done.table.filter(|_| !old).map(|t| ("Open table", self.opener(t)));
                self.toast(if old { format!("Copy updated: {rows}.") } else { format!("\"{name}\" is now a table in My files: {rows}.") }, false, open);
            }
            Err(e) if e.message == STOPPED => {}
            Err(e) => self.toast(format!("{} {}", if old { "The copy could not be updated." } else { "The copy could not be made." }, e.whole()), true, None),
        }
    }
    fn opener(self, table: i64) -> Rc<dyn Fn()> {
        Rc::new(move || if let Some(db) = untracked(|| self.files()) {
            self.go(browse(db, table));
        })
    }
    /// Perbarui semua salinan. Yang dari database yang sama bergantian, supaya database itu tidak dibebani sekaligus.
    /// Hasilnya yang berhasil, dan yang gagal beserta sebabnya.
    pub async fn copy_all(self) -> (Vec<i64>, Vec<(String, String)>) {
        let mut by: Vec<Vec<Copied>> = Vec::new();
        for c in self.copies.get_untracked().iter().flat_map(|l| l.iter()).filter(|c| !c.busy) {
            match by.iter_mut().find(|l| l[0].source == c.source) {
                Some(l) => l.push(c.clone()),
                None => by.push(vec![c.clone()]),
            }
        }
        let jobs: Vec<_> = by.into_iter().map(|some| spawn(async move {
            let (mut done, mut bad) = (Vec::new(), Vec::new());
            for c in some {
                let name = c.name.unwrap_or_default();
                self.mark_copy(c.card, &name, true);
                match post::<Value>(format!("/api/cards/{}/copy", c.card), json!({})).await {
                    Ok(_) => done.push(c.card),
                    Err(e) if e.message == STOPPED => {}
                    Err(e) => bad.push((name.clone(), e.message)),
                }
                self.mark_copy(c.card, &name, false);
            }
            (done, bad)
        })).collect();
        let (mut done, mut bad) = (Vec::new(), Vec::new());
        for j in jobs {
            let (d, b) = j.await;
            done.extend(d);
            bad.extend(b);
        }
        (done, bad)
    }
    /// Benar kalau salinannya jadi dihapus.
    pub async fn drop_copy(self, id: i64, name: String) -> bool {
        let text = "The table is deleted from this computer. The question itself stays. Questions that use this copy will stop working.";
        if !self.sure(format!("Delete the copy of \"{name}\"?"), ("Delete copy", "Cancel"), Kind::Danger, move || view().child(say(text, 450, 14.0, 21.0))).await {
            return false;
        }
        if let Err(e) = del(format!("/api/cards/{id}/copy")).await {
            self.failed(&e);
            return false;
        }
        self.copies_changed().await;
        self.toast("Copy deleted.", false, None);
        true
    }
    /// Tawarkan menyimpan salinannya, dengan penjelasan akibatnya.
    pub async fn offer_copy(self, id: i64, name: String) {
        if self.sure("Keep a copy on this computer?", ("Keep a copy", "Cancel"), Kind::Main, || view().child(say(WHY, 450, 14.0, 21.0))).await {
            self.keep_copy(id, name).await;
        }
    }
    /// Hentikan yang sedang berjalan. Yang belum pernah jadi sekalian dibatalkan.
    async fn stop_copy(self, c: Copied) {
        let id = c.card;
        let got = if c.at.is_some() { post::<Value>(format!("/api/cards/{id}/copy/stop"), json!({})).await } else { del(format!("/api/cards/{id}/copy")).await };
        match got {
            Ok(_) => self.read_copies().await,
            Err(e) => self.failed(&e),
        }
    }
}

/// Kabar yang perlu diketahui tentang satu salinan.
pub fn news(c: &Copied) -> Vec<View> {
    let mut out = Vec::new();
    if let Some(e) = c.error.as_ref().filter(|_| !c.busy) {
        out.push(note("alert", format!("{} {e}", if c.at.is_some() { "The last update failed, so the older copy is still used." } else { "The copy could not be made." }), false));
    }
    if c.stale && !c.busy {
        out.push(note("info", "The question has changed since this copy was made. Update it to match.", false));
    }
    out
}

/// Tombol kecil yang membuka kotak di bawahnya.
pub fn chip(sh: Shell, name: &'static str, mark: impl IntoElement, text: String, warn: bool, w: f64, make: impl Fn() -> View + 'static) -> View {
    let (me, make) = (element_ref(), Rc::new(make));
    row().element_ref(&me).h(p(28.0)).px(p(8.0)).gap(p(5.0)).min_w(p(0.0)).flex_shrink(1.0).rounded(p(6.0)).text_color(if warn { WARN } else { INK2 }).cursor_pointer().soft().hover(|s| s.bg(WASH)).focusable(true).accessible(true).role(AccessibilityRole::Button).label(name)
        .on_press(move || {
            let make = make.clone();
            sh.panel_by(&me, w, move || make());
        })
        .child(mark).child(say(text, 500, 12.5, 18.75).truncate().flex_shrink(1.0))
}

/// Keadaan salinan milik pertanyaan yang sedang dibuka. source: nama database asalnya.
pub fn own(sh: Shell, c: &Copied, name: String, source: String) -> View {
    let (id, bad) = (c.card, !c.busy && (c.error.is_some() || c.at.is_none()));
    let text = match &c.at {
        Some(_) if c.busy => "Updating copy".into(),
        None if c.busy => "Copying".into(),
        Some(at) => format!("Copied {}", ago(at)),
        None if c.error.is_some() => "Copy failed".into(),
        None => "Not copied yet".into(),
    };
    let sign = if c.busy { spinner(12.0) } else { view().child(icon(if bad { "alert" } else { "copy" }, 14.0)) };
    chip(sh, "Copy on this computer", sign, text, bad, 330.0, move || {
        let (name, source) = (name.clone(), source.clone());
        view().px(p(14.0)).py(p(13.0)).gap(p(12.0)).child(dynamic(move || {
            let c = sh.copy_of(id)?;
            let (it, that) = (name.clone(), name.clone());
            let title = c.at.as_deref().map_or("No copy yet".to_string(), |at| format!("Copied {}", clock(at)));
            let (table, stop) = (c.table, c.clone());
            let update = move |s: &str| small(s, if c.busy { "Copying" } else if c.at.is_some() { "Update copy" } else { "Try again" });
            Some(view().gap(p(12.0))
                .child(view().child(say(title, 650, 14.0, 21.0)).when(stop.at.is_some(), |v| v.child(say(format!("{} in \u{201c}My files\u{201d}", count(stop.rows.unwrap_or(0), "row")), 450, 14.0, 21.0).text_color(INK2))))
                .children(news(&stop))
                .when(stop.at.is_some(), |v| v.child(say(format!("This page reads {source} directly. Only questions on \u{201c}My files\u{201d} use the copy."), 450, 14.0, 21.0).text_color(INK2)))
                .child(row().gap(p(8.0)).child(job(update, "refresh", stop.busy, move || sh.keep_on(sh.keep_copy(id, it.clone()))))
                    .when_some(table, |v, t| v.child(small("", "Open table").on_press(move || sh.opener(t)())))
                    .child(view().flex_1())
                    .child(if stop.busy {
                        quiet("Stop").on_press(move || sh.keep_on(sh.stop_copy(stop.clone())))
                    } else {
                        quiet("Delete copy").on_press(move || {
                            sh.shut();
                            sh.keep_on(sh.drop_copy(id, that.clone()));
                        })
                    })))
        }))
    })
}
/// Tombol kecil tanpa bingkai.
fn quiet(name: &'static str) -> View {
    small("", name).bg(fade(CARD, 0.0, 0.0)).border_color(fade(CARD, 0.0, 0.0)).text_color(INK2)
}

/// Kapan yang paling lama dibaca.
fn oldest<'a>(used: impl IntoIterator<Item = &'a Used>) -> Option<&'a str> {
    used.into_iter().filter_map(|u| u.at.as_deref()).min()
}
/// Kalimat pendek tentang umur data yang dibaca sebuah hasil: salinan dari database, atau isi berkas.
pub fn age_of(used: &[Used]) -> String {
    let files = used.iter().filter(|u| u.file.is_some()).count();
    let what = if files == used.len() { "files" } else if files > 0 { "tables" } else { "copies" };
    let past = |u: &Used| ago(u.at.as_deref().unwrap_or_default());
    match used {
        [u] => u.file.as_ref().map_or_else(|| format!("{}, copied {}", u.source.as_deref().unwrap_or("Data"), past(u)), |f| format!("{f}, read {}", past(u))),
        _ => format!("{} {what}, oldest {}", used.len(), ago(oldest(used).unwrap_or_default())),
    }
}
/// Umur salinan tertua, kalau sudah lebih dari sehari.
pub fn old_copy(used: &[Used]) -> Option<String> {
    let at = oldest(used.iter().filter(|u| u.file.is_none()))?;
    crate::format::past(at).filter(|s| *s >= 86400).map(|_| ago(at))
}

/// Tautan ke sebuah pertanyaan atau tabel dari kotak yang melayang.
pub fn way(sh: Shell, name: String, to: Page) -> View {
    let over = signal(false);
    row().cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Link).label(name.clone()).on_mouse_enter(move |_: &MouseEvent| over.set(true)).on_mouse_leave(move |_: &MouseEvent| over.set(false)).on_press(move || sh.go(to.clone()))
        .child(say(name, 600, 14.0, 21.0).text_color(LINK).flex_shrink(1.0).when(over.get(), |t| t.underline()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn used(card: i64, file: Option<&str>, at: &str) -> Used {
        Used { card, table: card, name: format!("T{card}"), source: Some("Shop".into()), file: file.map(String::from), at: Some(at.into()), ..Used::default() }
    }

    #[test]
    fn the_age_of_a_result_names_its_oldest_part() {
        let (a, b) = (used(1, None, "2020-01-01 00:00:00"), used(2, Some("Targets.xlsx"), "2019-01-01 00:00:00"));
        assert!(age_of(std::slice::from_ref(&a)).starts_with("Shop, copied "));
        assert!(age_of(std::slice::from_ref(&b)).starts_with("Targets.xlsx, read "));
        assert!(age_of(&[a.clone(), b.clone()]).starts_with("2 tables, oldest ") && age_of(&[a.clone(), a.clone()]).starts_with("2 copies") && age_of(&[b.clone(), b.clone()]).starts_with("2 files"));
        // Umur berkas tidak ikut dihitung, karena isinya baru lama kalau berkasnya memang berubah.
        assert!(old_copy(std::slice::from_ref(&b)).is_none() && old_copy(&[a, b]).is_some());
        assert!(old_copy(&[used(1, None, "2999-01-01 00:00:00")]).is_none());
    }

    #[test]
    fn a_renewal_reaches_only_the_results_that_read_it() {
        let r = Renewed { cards: vec![1], tables: vec![2] };
        assert!(r.has(&[used(1, None, "")]) && r.has(&[used(2, Some("a.csv"), "")]));
        assert!(!r.has(&[used(2, None, "")]) && !r.has(&[used(1, Some("a.csv"), "")]) && !r.has(&[]));
    }
}
