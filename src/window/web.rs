//! Jendela yang isinya digambar mesin web bawaan sistem: WKWebView di macOS, WebKitGTK di Linux.
//! Kalau mesinnya tidak ada, pemanggil jatuh ke browser.
use super::{Cmd, Plan, Remote, Step};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

#[cfg(target_os = "linux")]
#[path = "gtk.rs"]
mod host;
#[cfg(target_os = "macos")]
#[path = "mac.rs"]
mod host;

pub fn run(plan: Plan) -> Result<(), String> {
    host::run(plan)
}

impl Remote {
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
}

impl Plan {
    /// Alamat Tilik tanpa garis miring penutup.
    fn url(&self) -> String {
        format!("http://localhost:{}", self.door.port())
    }
    /// Halaman pertama. Penandanya memberi tahu antarmuka bahwa ia berada di jendela sendiri. Hanya bisa dibuka sekali.
    fn start(&self) -> Result<String, String> {
        // Dipakai uji (tools/uji/nyala.py) untuk langsung membuka sebuah dashboard.
        let page = std::env::var("TILIK_BOARD").map(|id| format!("dashboard/{id}")).unwrap_or_default();
        self.door.link(&format!("/{page}?window=1")).map_err(|e| e.to_string())
    }
    /// Hanya halaman Tilik yang boleh tampil di jendela ini.
    fn ours(&self, to: &str) -> bool {
        to == "about:blank" || to.strip_prefix(&self.url()).is_some_and(|r| r.is_empty() || r.starts_with(['/', '?', '#']))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicU64;

    fn plan() -> Plan {
        Plan { door: Arc::new(crate::door::Door::at(7373)), dir: PathBuf::new(), dark: None, remote: Arc::default() }
    }

    #[test]
    fn only_our_own_pages_stay_in_the_window() {
        let p = plan();
        for u in ["http://localhost:7373", "http://localhost:7373/", "http://localhost:7373/peek/new#abc", "http://localhost:7373?window=1", "about:blank"] {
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
