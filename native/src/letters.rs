//! Huruf judul dari berkas milik pengguna. Diambil dari mesin saat pertama kali ada slide yang memakainya.
use crate::data::bytes;
use crate::hue::Typeface;
use crate::look::span;
use crate::saves::work;
use nsh_core::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::time::Duration;

thread_local! {
    /// Naik tiap kali ada huruf yang selesai dipasang.
    static TURN: Cell<Option<Signal<u32>>> = const { Cell::new(None) };
    static ASKED: RefCell<HashSet<i64>> = RefCell::default();
}
pub fn start() {
    TURN.set(Some(signal(0)));
}
/// Pasang huruf ini kalau belum. Yang membacanya dihitung ulang begitu hurufnya siap.
pub fn need(f: &Typeface) -> u32 {
    let Some(turn) = TURN.get() else { return 0 };
    if ASKED.with_borrow_mut(|a| a.insert(f.face)) {
        work(load(f.face, f.weight, turn));
    }
    turn.get()
}
async fn load(face: i64, weight: u16, turn: Signal<u32>) {
    let got = match bytes(format!("/api/fonts/{face}")).await {
        Ok(data) => register_font(data).await.is_ok(),
        Err(_) => false,
    };
    if !got {
        ASKED.with_borrow_mut(|a| a.remove(&face));
        return;
    }
    // Browser baru memakainya sesaat setelah dipasang. Tandanya lebar tulisannya jadi berbeda dari huruf penggantinya.
    let wide = |face: i64| span("The quick brown fox, 0123456789", &format!("{weight} 100px '{}'", Typeface::named(face)));
    let drawn = || {
        crate::stage::forget();
        turn.update(|n| *n = n.wrapping_add(1));
    };
    for i in 0..160 {
        if wide(face) != wide(0) {
            return drawn();
        }
        // Setelah tiga detik slidenya digambar dulu, lalu hurufnya tetap ditunggu sampai semenit.
        if i == 100 {
            drawn();
        }
        timer(Duration::from_millis(if i < 100 { 30 } else { 1000 })).await;
    }
    // Belum juga terpasang. Dicoba lagi kalau slidenya digambar lagi.
    ASKED.with_borrow_mut(|a| a.remove(&face));
}
