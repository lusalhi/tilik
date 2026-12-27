//! Tilik sebagai halaman web: di tab browser, atau di jendela macOS dan Linux yang isinya digambar mesin web.
//! Yang hanya bisa dilakukan halamannya dikerjakan page/start.js lewat pesan pendek.
use crate::app::Shell;
use crate::look::{INK2, PAGE};
use crate::ui::{empty, p};
use nsh_core::element::desktop::WindowRef;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cell::Cell;
use std::time::Duration;

thread_local! { static AT: Cell<(bool, bool, bool)> = const { Cell::new((false, false, false)) }; }
/// framed: di jendelanya sendiri. apple: papan ketiknya buatan Apple. guest: lihat `guest`.
pub fn start(framed: bool, apple: bool, guest: bool) {
    AT.set((framed, apple, guest));
}
/// Yang dibuka tautan sebuah dashboard dari komputer lain, bukan Tilik sendiri.
pub fn guest() -> bool {
    AT.get().2
}
pub fn apple() -> bool {
    AT.get().1
}
/// Tilik tampil di jendelanya sendiri, bukan di tab browser.
pub fn framed() -> bool {
    AT.get().0
}
/// Riwayatnya dipegang browser, supaya tombol kembali di sana ikut bekerja.
pub const OWN: bool = false;
pub fn turn(by: isize) {
    host_post("turn", json!(by));
}

/// Mesin Tilik tidak menjawab, atau baru menjawab lagi.
#[derive(Clone, Copy, PartialEq)]
enum Gone {
    No,
    Lost,
    /// Mesinnya menyala lagi dengan kunci yang baru, dan halaman ini belum mendapatkannya.
    Shut,
    /// Sedang dinyalakan ulang dengan versi baru. Isinya tanda dari mesin yang lama.
    Updating(Option<i64>),
    Quit,
}
thread_local! { static GONE: Cell<Option<Signal<Gone>>> = const { Cell::new(None) }; }
fn mark(to: Gone) {
    if let Some(g) = GONE.get().filter(|g| !matches!((g.get_untracked(), to), (Gone::Quit, _) | (Gone::Updating(_), Gone::Lost | Gone::No)) && g.get_untracked() != to) {
        g.set(to);
    }
}
pub fn lost(on: bool) {
    mark(if on { Gone::Lost } else { Gone::No });
}
pub fn shut() {
    mark(Gone::Shut);
}
pub fn quit() {
    mark(Gone::Quit);
}
/// Halamannya sendiri yang memberi tahu browser kalau ada yang belum disimpan.
pub fn hold(_: bool) {}
pub fn updating(run: Option<i64>) {
    mark(Gone::Updating(run));
}
/// Menutupi halaman selama mesinnya tidak ada, lalu hilang sendiri begitu menyala lagi.
pub fn veil(sh: Shell) -> AnyElement {
    let gone = signal(Gone::No);
    GONE.set(Some(gone));
    effect(move || {
        let state = gone.get();
        if matches!(state, Gone::Lost | Gone::Shut | Gone::Updating(_)) {
            set_interval(Duration::from_millis(2500), move || {
                spawn(async move {
                    let got = crate::data::get::<Value>(if guest() { "/api/boot" } else { "/api/update" }).await;
                    // Mesin yang lama masih bisa menjawab sebentar, dan itu bukan tanda bahwa yang baru sudah menyala.
                    if let (Gone::Updating(run), Ok(v)) = (state, got) && v["run"].as_i64() != run && gone.get_untracked() == state {
                        gone.set(Gone::No);
                    }
                });
            });
        }
    });
    // Mesinnya sudah berganti versi atau membuka folder data yang lain, jadi halamannya juga harus yang baru, begitu tidak ada lagi yang belum disimpan.
    let old = signal(false);
    effect(move || if old.get() && !sh.unsaved() {
        spawn(async move {
            // Halamannya mungkin sedang berpindah, dan alamat yang baru belum tercatat.
            timer(Duration::from_millis(600)).await;
            if !untracked(|| sh.unsaved()) {
                host_post("reload", Value::Null);
            }
        });
    });
    let (run, first) = (computed(move || sh.news.with(|n| n.run)), Cell::new(0));
    effect(move || {
        let now = run.get();
        if ![0, now].contains(&first.replace(now)) {
            spawn(async move {
                if crate::data::get::<crate::data::Boot>("/api/boot").await.is_ok_and(|b| sh.boot.with_untracked(|was| b.version != was.version || b.data_dir != was.data_dir)) {
                    old.set(true);
                }
            });
        }
    });
    let was = Cell::new(false);
    effect(move || {
        let now = matches!(gone.get(), Gone::Lost | Gone::Shut | Gone::Updating(_));
        // Yang gagal dibaca selama mesinnya mati dibaca lagi.
        if was.replace(now) && !now {
            untracked(|| {
                sh.toast.set(None);
                if guest() {
                    // Halaman dari versi yang lama belum tentu cocok dengan mesin yang baru.
                    return drop(spawn(async move {
                        let new = crate::data::get::<crate::data::Boot>("/api/boot").await.is_ok_and(|b| sh.boot.with_untracked(|was| b.version != was.version));
                        if new { host_post("reload", Value::Null) } else { sh.start() }
                    }));
                }
                spawn(sh.follow());
                sh.load_library();
                spawn(sh.watch_sources());
            });
        }
    });
    dynamic(move || {
        let (title, note) = match gone.get() {
            Gone::No => return None,
            Gone::Shut if guest() => ("This link was turned off", "Ask the person who shared this dashboard for a new link."),
            _ if guest() => ("Can't reach this dashboard", "The computer that shares it may be off or asleep, Tilik may be closed there, or the link was turned off. This page reconnects by itself."),
            Gone::Lost => ("Tilik stopped", "Open Tilik again and this page will reconnect by itself. Your unsaved work is still here."),
            Gone::Shut => ("This page lost its connection", "Tilik was closed and opened again. Open it in this browser and this page will reconnect by itself. Your unsaved work is still here."),
            Gone::Updating(_) => ("Restarting Tilik", "This page comes back by itself, usually within a minute. Moving a lot of data takes longer."),
            Gone::Quit => ("Tilik is closed", "You can close this tab. Double-click Tilik to open it again."),
        };
        Some(view().absolute().left(p(0.0)).right(p(0.0)).top(p(0.0)).bottom(p(0.0)).items_center().justify_center().bg(PAGE).text_color(INK2).on_press(|| ()).child(empty("power", title, note)))
    })
}

fn tell(body: Value) {
    spawn(async move { _ = crate::data::post::<Value>("/api/window", body).await });
}
pub fn zoom(by: i32) {
    tell(json!({ "do": "zoom", "step": match by { 0 => "reset", 1 => "in", _ => "out" } }));
}
pub fn close() {
    tell(json!({ "do": "close" }));
}
/// Penuhi layar, atau kembali seperti semula.
pub fn fill(on: bool) {
    if framed() { tell(json!({ "do": "full", "on": on })) } else { host_post("full", json!(on)) }
}

/// Sambungkan alamat, riwayat, dan tombol tutup ke halamannya.
pub fn obey(sh: Shell, _: WindowRef) {
    let known = signal(false);
    effect(move || if known.get() {
        let (id, at, path, title) = sh.place();
        host_post("at", json!({ "id": id, "at": at, "path": path, "title": title }));
    });
    effect(move || host_post("busy", json!(sh.unsaved())));
    on_host_event("at", move |v| {
        let (id, path) = (v["id"].as_u64().unwrap_or(0), v["path"].as_str().unwrap_or("/").to_string());
        if known.get_untracked() && untracked(|| sh.unsaved()) {
            // Tetap di sini dulu. Kalau setuju, halamannya mengulang perpindahannya.
            host_post("stay", Value::Null);
            return sh.leave(|me| {
                me.guard.set(None);
                host_post("again", Value::Null);
            });
        }
        sh.arrive(id, &path);
        known.set(true);
    });
    on_host_event("closing", move |_| {
        if untracked(|| sh.unsaved()) {
            tell(json!({ "do": "hold" }));
            sh.leave(|_| close());
        } else {
            close();
        }
    });
}
