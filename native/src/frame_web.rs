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

thread_local! { static AT: Cell<(bool, bool)> = const { Cell::new((false, false)) }; }
/// framed: di jendelanya sendiri. apple: papan ketiknya buatan Apple.
pub fn start(framed: bool, apple: bool) {
    AT.set((framed, apple));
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
    Quit,
}
thread_local! { static GONE: Cell<Option<Signal<Gone>>> = const { Cell::new(None) }; }
fn mark(to: Gone) {
    if let Some(g) = GONE.get().filter(|g| !matches!((g.get_untracked(), to), (Gone::Quit, _)) && g.get_untracked() != to) {
        g.set(to);
    }
}
pub fn lost(on: bool) {
    mark(if on { Gone::Lost } else { Gone::No });
}
pub fn quit() {
    mark(Gone::Quit);
}
/// Menutupi halaman selama mesinnya tidak ada, lalu hilang sendiri begitu menyala lagi.
pub fn veil(sh: Shell) -> AnyElement {
    let gone = signal(Gone::No);
    GONE.set(Some(gone));
    effect(move || if gone.get() == Gone::Lost {
        set_interval(Duration::from_millis(2500), || {
            spawn(async { _ = crate::data::get::<Value>("/api/boot").await });
        });
    });
    let was = Cell::new(false);
    effect(move || {
        let now = gone.get() == Gone::Lost;
        // Yang gagal dibaca selama mesinnya mati dibaca lagi.
        if was.replace(now) && !now {
            untracked(|| {
                sh.toast.set(None);
                sh.load_library();
                spawn(sh.watch_sources());
            });
        }
    });
    dynamic(move || {
        let (title, note) = match gone.get() {
            Gone::No => return None,
            Gone::Lost => ("Tilik stopped", "Open Tilik again and this page will reconnect by itself. Your unsaved work is still here."),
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
