//! Jendela Tilik sendiri, digambar langsung oleh sistem lewat nsh. Isinya ada di folder native/.
use crate::door::Door;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tilik_native::{Invite, Order, tell};

/// Perintah untuk jendela. Boleh dikirim dari utas mana pun.
#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Focus,
    /// true gelap, false terang, None ikut sistem.
    Dark(Option<bool>),
    Exit,
}

/// Pegangan ke jendela yang sedang terbuka.
#[derive(Default)]
pub struct Remote(AtomicBool);

impl Remote {
    /// Tidak melakukan apa-apa kalau Tilik berjalan tanpa jendela.
    pub fn send(&self, c: Cmd) {
        if self.open() {
            tell(match c {
                Cmd::Focus => Order::Focus,
                Cmd::Dark(d) => Order::Dark(d),
                Cmd::Exit => Order::Exit,
            });
        }
    }
    pub fn open(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

pub struct Plan {
    pub door: Arc<Door>,
    pub dir: PathBuf,
    pub remote: Arc<Remote>,
}

/// Buka jendela dan tunggu sampai ditutup. Harus dipanggil dari utas utama.
/// Galat berarti jendelanya tidak sempat muncul.
pub fn run(plan: Plan) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    tilik_native::on_link(crate::desk::follow);
    plan.remote.0.store(true, Ordering::Relaxed);
    let out = tilik_native::open(plan.door.port(), plan.door.key(), Some(plan.dir.join("window")));
    plan.remote.0.store(false, Ordering::Relaxed);
    out
}

/// Buka jendela untuk menyunting presentasi di komputer lain. Prosesnya berdiri sendiri: mesin dan folder data di komputer ini tidak pernah
/// dibuka, jadi tidak ada yang bisa sampai ke komputer itu, dan Tilik yang sedang berjalan tidak terganggu.
pub fn visit(i: Invite) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    tilik_native::on_link(crate::desk::follow);
    // Di luar folder data, karena yang diingat hanya ukuran jendelanya.
    tilik_native::visit(i, directories::ProjectDirs::from("", "", "Tilik").map(|d| d.cache_dir().join("visit")))
}

/// nsh menulis fungsi ini dalam C dengan berkas Apple, yang tidak ada saat merangkai versi macOS dari sistem lain.
/// Tanpa penggantinya, macOS menolak menyalakan Tilik karena ada fungsi yang tidak ditemukan.
#[cfg(mac_from_afar)]
#[unsafe(no_mangle)]
extern "C" fn platform_apple_os_log(_log: *mut std::ffi::c_void, _kind: u8, message: *const std::ffi::c_char) {
    if !message.is_null() {
        // SAFETY: nsh selalu mengirim tulisan yang diakhiri nol.
        eprintln!("{}", unsafe { std::ffi::CStr::from_ptr(message) }.to_string_lossy());
    }
}
