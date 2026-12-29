//! Tilik sebagai halaman web: di tab browser.
//! Yang hanya bisa dilakukan halamannya dikerjakan page/start.js lewat pesan pendek.
use crate::app::Shell;
use nsh_core::element::desktop::WindowRef;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cell::Cell;

thread_local! { static AT: Cell<(bool, bool, bool)> = const { Cell::new((false, false, false)) }; }
/// apple: papan ketiknya buatan Apple. guest: lihat `guest`. desk: lihat `desk`.
pub fn start(apple: bool, guest: bool, desk: bool) {
    AT.set((apple, guest, desk));
}
/// Presentasi di tautan ini bisa dibuka di jendela Tilik. Terpasang tidaknya Tilik di komputer ini tidak bisa diketahui dari sini.
pub fn desk() -> bool {
    AT.get().2
}
pub fn to_desk() {
    host_post("desk", Value::Null);
}
/// Yang dibuka sebuah tautan dari komputer lain, bukan Tilik sendiri.
pub fn guest() -> bool {
    AT.get().1
}
pub fn apple() -> bool {
    AT.get().0
}
/// Tilik tampil di jendelanya sendiri, bukan di tab browser.
pub fn framed() -> bool {
    false
}
/// Riwayatnya dipegang browser, supaya tombol kembali di sana ikut bekerja.
pub const OWN: bool = false;
pub fn turn(by: isize) {
    host_post("turn", json!(by));
}

pub use crate::gone::{quit, updating, veil};
/// Halamannya sendiri yang memberi tahu browser kalau ada yang belum disimpan.
pub fn hold(_: bool) {}
/// Muat ulang halamannya, karena mesinnya sudah berganti versi.
pub fn reload(_: Shell) {
    host_post("reload", Value::Null);
}

/// Besar halaman dan tabnya diurus browser.
pub fn zoom(_: i32) {}
pub fn close() {}
/// Penuhi layar, atau kembali seperti semula.
pub fn fill(on: bool) {
    host_post("full", json!(on));
}

/// Sambungkan alamat dan riwayat ke halamannya.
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
}
