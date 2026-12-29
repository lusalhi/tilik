//! Jendela Tilik yang digambar langsung oleh sistem, tanpa mesin web.
mod app;
mod ask;
mod atlas;
mod begin;
mod bind;
mod board;
mod cells;
mod clip;
mod connect;
mod copies;
mod data;
mod deck;
mod display;
mod drill;
mod easel;
mod edit;
mod export;
mod facts;
mod files;
mod filter;
mod find;
mod folder;
mod format;
mod formula;
#[cfg_attr(target_arch = "wasm32", path = "frame_web.rs")]
mod frame;
mod gone;
mod graph;
#[cfg(target_os = "linux")]
#[path = "gtk.rs"]
mod late;
mod grid;
mod guest;
mod home;
mod hue;
mod hunt;
// Halaman di browser tidak pernah dibuka dari sebuah undangan.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
mod invite;
mod join;
mod kinds;
mod kpi;
mod letters;
mod live;
mod look;
mod maker;
mod maps;
mod model;
#[cfg_attr(target_arch = "wasm32", path = "net_web.rs")]
mod net;
mod notes;
mod office;
mod ops;
mod over;
mod pack;
mod pane;
mod past;
mod picks;
mod pivot;
mod plot;
mod query;
mod quill;
mod recipe;
mod reel;
mod route;
mod rows;
mod rules;
mod saves;
mod settings;
mod share;
mod shot;
mod sketch;
mod slides;
mod soft;
mod source;
mod sql;
mod stage;
mod steps;
mod table;
mod tabs;
mod tile;
mod ui;
mod update;
mod upload;
mod vars;
mod wire;

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(windows)]
use nsh_platform_windows as platform;

const SANS: &[u8] = include_bytes!("../assets/hanken-grotesk-latin.woff2");

const MONO: &[u8] = include_bytes!("../assets/geist-mono-latin.woff2");
/// Huruf judul slide, satu untuk tiap template.
const HEADS: [&[u8]; 5] = [include_bytes!("../assets/familjen-grotesk-latin.woff2"), include_bytes!("../assets/young-serif-latin.woff2"), include_bytes!("../assets/archivo-black-latin.woff2"), include_bytes!("../assets/sora-latin.woff2"), include_bytes!("../assets/newsreader-latin.woff2")];

#[cfg(not(target_arch = "wasm32"))]
/// Perintah dari mesin untuk jendela yang sedang terbuka.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    Focus,
    /// true gelap, false terang, None ikut sistem.
    Dark(Option<bool>),
    /// Masuk atau keluar layar penuh. None berarti kebalikan dari yang sekarang.
    Full(Option<bool>),
    /// Minta ditutup dari menu macOS, sama seperti menekan tombol tutup.
    Ask,
    Exit,
}

#[cfg(not(target_arch = "wasm32"))]
pub use frame::tell;
#[cfg(target_os = "macos")]
pub use frame::on_link;
#[cfg(not(target_arch = "wasm32"))]
pub use invite::Invite;

#[cfg(target_arch = "wasm32")]
pub use frame::start;
/// Isi halaman Tilik di browser, yang tersambung ke mesin asal halamannya.
#[cfg(target_arch = "wasm32")]
pub fn page() -> nsh_core::element::Root {
    let mut can = nsh_core::access::Capabilities::all();
    // Pesan ke halamannya harus disebut satu per satu.
    can.host = ["at", "turn", "busy", "stay", "again", "reload", "full", "pass", "keep", "desk"].map(String::from).into();
    HEADS.iter().fold(nsh_core::element::Root::of::<app::App>().font(SANS).font(MONO), |r, f| r.font(*f)).capabilities(can)
}
#[cfg(target_arch = "wasm32")]
pub use net::{from, spell};

/// Buka jendela yang tersambung ke mesin di port ini dengan kunci ini, lalu tunggu sampai ditutup. Harus dari utas utama.
/// `dir`: tempat jendela menyimpan ukuran terakhirnya. Galat berarti jendelanya tidak sempat muncul.
#[cfg(not(target_arch = "wasm32"))]
pub fn open(port: u16, key: &str, dir: Option<std::path::PathBuf>) -> Result<(), String> {
    net::connect(port, key);
    show(dir)
}
/// Buka jendela untuk menyunting presentasi di komputer lain, lalu tunggu sampai ditutup. Alamatnya ditunjukkan dulu, dan baru dihubungi
/// setelah disetujui. Sama seperti `open`, harus dari utas utama. `dir` tidak boleh sama dengan milik jendela Tilik sendiri, yang bisa sedang terbuka.
#[cfg(not(target_arch = "wasm32"))]
pub fn visit(i: Invite, dir: Option<std::path::PathBuf>) -> Result<(), String> {
    net::visit(i);
    show(dir)
}
#[cfg(not(target_arch = "wasm32"))]
fn show(dir: Option<std::path::PathBuf>) -> Result<(), String> {
    let root = HEADS.iter().fold(platform::Root::of::<app::App>().font(SANS).font(MONO), |r, f| r.font(*f));
    frame::run(root, platform::AppOptions { title: "Tilik".into(), app_id: "app.tilik.native".into(), size: (1280, 840), data_dir: dir, ..Default::default() })
}
pub use export::SENT;
/// Banyaknya warna untuk bagian-bagian sebuah grafik.
pub use look::COLORS;
pub use model::key_of;
/// Isi ini masih presentasi yang bisa dibuka, dan ukurannya wajar.
#[cfg(not(target_arch = "wasm32"))]
pub fn fits(d: &serde_json::Map<String, serde_json::Value>) -> bool {
    deck::fits(d)
}
