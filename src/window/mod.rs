//! Jendela Tilik sendiri. Isinya digambar oleh mesin web bawaan sistem: WebView2 di Windows,
//! WKWebView di macOS, dan WebKitGTK di Linux. Kalau mesinnya tidak ada, pemanggil jatuh ke browser.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(target_os = "linux")]
#[path = "gtk.rs"]
mod host;
#[cfg(not(target_os = "linux"))]
#[path = "native.rs"]
mod host;

/// Perintah untuk jendela. Boleh dikirim dari utas mana pun.
#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Focus,
    Zoom(Step),
    /// true gelap, false terang, None ikut sistem.
    Dark(Option<bool>),
    /// Halaman sudah tergambar, jadi jendelanya boleh muncul.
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
    /// Tombol tutup ditekan. Halaman ditanya dulu lewat `CLOSING`, karena mungkin ada yang belum disimpan.
    /// Kalau halamannya tidak menjawab, jendela tetap ditutup.
    fn closing(self: &Arc<Self>) {
        let (me, n) = (self.clone(), self.turn.fetch_add(1, Ordering::Relaxed) + 1);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            if me.turn.load(Ordering::Relaxed) == n {
                me.send(Cmd::Exit);
            }
        });
    }
    /// Kalau halamannya lama tergambar, jendela tetap muncul.
    fn show_later(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            me.send(Cmd::Show);
        });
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
    /// Alamat Tilik tanpa garis miring penutup, misalnya http://localhost:7373.
    pub url: String,
    pub dir: PathBuf,
    pub dark: Option<bool>,
    pub remote: Arc<Remote>,
}

impl Plan {
    /// Halaman pertama. Penandanya memberi tahu antarmuka bahwa ia berada di jendela sendiri.
    fn start(&self) -> String {
        format!("{}/?window=1", self.url)
    }
    /// Hanya halaman Tilik yang boleh tampil di jendela ini.
    fn ours(&self, to: &str) -> bool {
        to == "about:blank" || to.strip_prefix(&self.url).is_some_and(|r| r.is_empty() || r.starts_with(['/', '?', '#']))
    }
}

/// Tautan ke luar dibuka di browser. Selain alamat web tidak ada yang dibuka.
fn outside(url: &str) {
    if url.starts_with("https://") || url.starts_with("http://") {
        let _ = open::that_detached(url);
    }
}

const CLOSING: &str = "window.tilikClosing && window.tilikClosing()";

/// Ukuran jendela terakhir, disimpan di folder data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Shape {
    width: f64,
    height: f64,
    maximized: bool,
    zoom: f64,
}

impl Default for Shape {
    fn default() -> Shape {
        Shape { width: 1280.0, height: 840.0, maximized: false, zoom: 1.0 }
    }
}

const MIN: (f64, f64) = (380.0, 420.0);
const ZOOMS: [f64; 11] = [0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

impl Shape {
    fn load(dir: &Path) -> Shape {
        let s: Shape = std::fs::read(dir.join("window.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Shape { width: s.width.clamp(MIN.0, 8000.0), height: s.height.clamp(MIN.1, 8000.0), zoom: s.zoom.clamp(ZOOMS[0], 2.0), ..s }
    }
    fn save(&self, dir: &Path) {
        if let Ok(b) = serde_json::to_vec(self) {
            let _ = std::fs::write(dir.join("window.json"), b);
        }
    }
    fn step(&mut self, s: Step) -> f64 {
        self.zoom = match s {
            Step::Reset => 1.0,
            Step::In => ZOOMS.into_iter().find(|z| *z > self.zoom + 0.001).unwrap_or(2.0),
            Step::Out => ZOOMS.into_iter().rev().find(|z| *z < self.zoom - 0.001).unwrap_or(0.5),
        };
        self.zoom
    }
}

/// Buka jendela dan tunggu sampai ditutup. Harus dipanggil dari utas utama.
/// Galat berarti jendelanya tidak sempat muncul.
pub fn run(plan: Plan) -> Result<(), String> {
    let remote = plan.remote.clone();
    let out = host::run(plan);
    remote.link(None);
    out
}

/// Jendela yang digambar langsung oleh sistem, tanpa mesin web. Aturannya sama dengan `run`.
#[cfg(feature = "nsh")]
pub fn native(port: u16, dir: &Path, remote: &Arc<Remote>) -> Result<(), String> {
    use tilik_native::Order;
    let (to, orders) = std::sync::mpsc::channel();
    remote.link(Some(Box::new(move |c| {
        let _ = match c {
            Cmd::Focus => to.send(Order::Focus),
            Cmd::Dark(d) => to.send(Order::Dark(d)),
            Cmd::Exit => to.send(Order::Exit),
            _ => Ok(()),
        };
    })));
    let out = tilik_native::open(port, Some(dir.join("window")), orders);
    remote.link(None);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> Plan {
        Plan { url: "http://localhost:7373".into(), dir: PathBuf::new(), dark: None, remote: Arc::default() }
    }

    #[test]
    fn only_our_own_pages_stay_in_the_window() {
        let p = plan();
        for u in ["http://localhost:7373", "http://localhost:7373/", "http://localhost:7373/ask/new#abc", "http://localhost:7373?window=1", "about:blank"] {
            assert!(p.ours(u), "{u}");
        }
        for u in ["http://localhost:73730/", "http://localhost:7373.evil.example/", "http://localhost:7373@evil.example/", "https://example.com/", "file:///etc/passwd", "http://127.0.0.1:7373/", "javascript:alert(1)"] {
            assert!(!p.ours(u), "{u}");
        }
    }

    #[test]
    fn zoom_moves_in_steps_and_stops_at_the_ends() {
        let mut s = Shape::default();
        assert_eq!(s.step(Step::In), 1.1);
        assert_eq!(s.step(Step::In), 1.25);
        assert_eq!(s.step(Step::Out), 1.1);
        assert_eq!(s.step(Step::Reset), 1.0);
        for _ in 0..20 {
            s.step(Step::In);
        }
        assert_eq!(s.zoom, 2.0);
        for _ in 0..20 {
            s.step(Step::Out);
        }
        assert_eq!(s.zoom, 0.5);
    }

    #[test]
    fn a_silent_page_still_lets_the_window_close() {
        let r: Arc<Remote> = Arc::default();
        let hits = Arc::new(AtomicU64::new(0));
        let h = hits.clone();
        r.link(Some(Box::new(move |c| {
            assert!(matches!(c, Cmd::Exit));
            h.fetch_add(1, Ordering::Relaxed);
        })));
        // Halaman menjawab "tunggu": penutupan otomatis batal.
        r.closing();
        r.answer(false);
        std::thread::sleep(Duration::from_millis(1700));
        assert_eq!(hits.load(Ordering::Relaxed), 0);
        r.answer(true);
        assert_eq!(hits.load(Ordering::Relaxed), 1);
        r.closing();
        std::thread::sleep(Duration::from_millis(1700));
        assert_eq!(hits.load(Ordering::Relaxed), 2);
    }
}
