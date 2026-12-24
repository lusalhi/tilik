//! Jendela Tilik yang digambar langsung oleh sistem, tanpa mesin web.
mod app;
mod ask;
mod board;
mod cells;
mod connect;
mod data;
mod display;
mod drill;
mod edit;
mod filter;
mod find;
mod folder;
mod format;
mod formula;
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
mod sketch;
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
    Exit,
}

/// Buka jendela yang tersambung ke mesin di port ini, lalu tunggu sampai ditutup. Harus dari utas utama.
/// `dir`: tempat jendela menyimpan ukuran terakhirnya. Galat berarti jendelanya tidak sempat muncul.
pub fn open(port: u16, dir: Option<std::path::PathBuf>, orders: std::sync::mpsc::Receiver<Order>) -> Result<(), String> {
    data::connect(port);
    app::listen(orders);
    let root = platform::Root::of::<app::App>().font(SANS).font(MONO);
    let options = platform::AppOptions { title: "Tilik".into(), app_id: "app.tilik.native".into(), size: (1280, 840), data_dir: dir, ..Default::default() };
    ended(platform::run_app(platform::AppSource::Rust(root), options))
}
#[cfg(target_os = "linux")]
fn ended(code: impl std::fmt::Debug) -> Result<(), String> {
    let code = format!("{code:?}");
    if code.contains("ExitCode(0)") { Ok(()) } else { Err(format!("The window could not be opened ({code}).")) }
}
#[cfg(windows)]
fn ended<T>(_: T) -> Result<(), String> {
    Ok(())
}
