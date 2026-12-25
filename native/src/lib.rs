//! Jendela Tilik yang digambar langsung oleh sistem, tanpa mesin web.
mod app;
mod ask;
mod board;
mod cells;
mod connect;
mod copies;
mod data;
mod display;
mod drill;
mod edit;
mod files;
mod filter;
mod find;
mod folder;
mod format;
mod formula;
mod frame;
mod grid;
mod home;
mod hunt;
mod kpi;
mod look;
mod model;
mod over;
mod plot;
mod query;
mod recipe;
mod rows;
mod rules;
mod saves;
mod settings;
mod shot;
mod sketch;
mod soft;
mod source;
mod sql;
mod steps;
mod table;
mod tabs;
mod tile;
mod ui;
mod upload;
mod vars;
mod wire;

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(windows)]
use nsh_platform_windows as platform;

const SANS: &[u8] = include_bytes!("../../web/fonts/hanken-grotesk-latin.woff2");

const MONO: &[u8] = include_bytes!("../../web/fonts/geist-mono-latin.woff2");

/// Perintah dari mesin untuk jendela yang sedang terbuka.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    Focus,
    /// true gelap, false terang, None ikut sistem.
    Dark(Option<bool>),
    /// Masuk atau keluar layar penuh.
    Full,
    Exit,
}

pub use app::tell;

/// Buka jendela yang tersambung ke mesin di port ini, lalu tunggu sampai ditutup. Harus dari utas utama.
/// `dir`: tempat jendela menyimpan ukuran terakhirnya. Galat berarti jendelanya tidak sempat muncul.
pub fn open(port: u16, dir: Option<std::path::PathBuf>) -> Result<(), String> {
    data::connect(port);
    let root = platform::Root::of::<app::App>().font(SANS).font(MONO);
    frame::run(root, platform::AppOptions { title: "Tilik".into(), app_id: "app.tilik.native".into(), size: (1280, 840), data_dir: dir, ..Default::default() })
}
