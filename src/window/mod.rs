//! Jendela Tilik sendiri. Di Windows digambar langsung lewat nsh, di macOS dan Linux oleh mesin web bawaan sistem.
//! build.rs yang menentukan: `web_window` berarti memakai mesin web.
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[cfg(not(web_window))]
#[path = "nsh.rs"]
mod host;
#[cfg(web_window)]
#[path = "web.rs"]
mod host;

/// Perintah untuk jendela. Boleh dikirim dari utas mana pun.
#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Focus,
    #[cfg_attr(not(web_window), allow(dead_code))]
    Zoom(Step),
    /// Penuhi layar, atau kembali seperti semula.
    #[cfg_attr(not(web_window), allow(dead_code))]
    Full(bool),
    /// true gelap, false terang, None ikut sistem.
    Dark(Option<bool>),
    /// Halaman sudah tergambar, jadi jendelanya boleh muncul.
    #[cfg_attr(not(web_window), allow(dead_code))]
    Show,
    /// Minta ditutup dari menu, sama seperti menekan tombol tutup.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Ask,
    Exit,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    In,
    Out,
    Reset,
}

type Sink = Box<dyn Fn(Cmd) + Send>;

/// Pegangan ke jendela yang sedang terbuka.
#[derive(Default)]
pub struct Remote {
    sink: Mutex<Option<Sink>>,
    turn: AtomicU64,
}

impl Remote {
    /// false kalau Tilik berjalan tanpa jendela.
    pub fn send(&self, c: Cmd) -> bool {
        let s = self.sink.lock().unwrap_or_else(|e| e.into_inner());
        s.as_ref().map(|f| f(c)).is_some()
    }
    pub fn open(&self) -> bool {
        self.sink.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }
    fn link(&self, s: Option<Sink>) {
        *self.sink.lock().unwrap_or_else(|e| e.into_inner()) = s;
    }
    /// Jawaban halaman: boleh ditutup, atau tunggu karena sedang bertanya ke pengguna.
    pub fn answer(&self, ok: bool) {
        self.turn.fetch_add(1, Ordering::Relaxed);
        if ok {
            self.send(Cmd::Exit);
        }
    }
}

pub struct Plan {
    pub port: u16,
    pub dir: PathBuf,
    #[cfg_attr(not(web_window), allow(dead_code))]
    pub dark: Option<bool>,
    pub remote: Arc<Remote>,
}

/// Buka jendela dan tunggu sampai ditutup. Harus dipanggil dari utas utama.
/// Galat berarti jendelanya tidak sempat muncul.
pub fn run(plan: Plan) -> Result<(), String> {
    let remote = plan.remote.clone();
    let out = host::run(plan);
    remote.link(None);
    out
}
