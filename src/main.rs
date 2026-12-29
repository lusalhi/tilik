//! Tilik: aplikasi analitik data yang berjalan di komputer sendiri.
#![cfg_attr(windows, windows_subsystem = "windows")]
mod api;
mod app;
// Berkas ini dan ops.rs sama dengan yang dipakai halamannya, supaya filter dan suntingan slide selalu dihitung dengan cara yang sama.
#[path = "../native/src/bind.rs"]
mod bind;
mod copies;
mod decks;
mod fonts;
mod desk;
mod door;
mod drivers;
mod export;
mod guests;
mod history;
mod import;
mod insight;
mod last;
mod live;
mod long;
mod notes;
#[path = "../native/src/ops.rs"]
mod ops;
mod origin;
mod pick;
mod place;
mod query;
mod sample;
mod share;
mod slides;
mod starter;
mod store;
mod sync;
mod types;
mod update;
mod window;

use crate::place::Place;
use crate::types::{Fail, Res};
use axum::serve::ListenerExt;
use std::ffi::OsString;
use std::io::{ErrorKind, IsTerminal, Read, Write};
use std::net::{Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tilik_native::Invite;
use tokio::net::{TcpListener, TcpSocket, TcpStream};

const PORT: u16 = 7373;

/// Cara Tilik ditampilkan.
#[derive(Clone, Copy, PartialEq)]
enum View {
    /// Tilik punya jendelanya sendiri, jadi menutupnya berarti menutup Tilik.
    Window,
    Browser,
    Nothing,
}

struct Args {
    port: Option<u16>,
    dir: Option<PathBuf>,
    view: View,
    sample: bool,
    detach: bool,
    /// Tilik yang memintanya menyala lagi masih berhenti. Isinya port yang tadi dipakai.
    again: Option<u16>,
    /// Baru dipasang, dan versi lamanya menunggu di belakang untuk mengambil alih kalau gagal.
    updated: bool,
}

const HELP: &str = "Tilik, a data analytics app that runs on your own computer.

Double-click to open it, or from a terminal:

  tilik [options]

  --browser            Open in your browser instead of Tilik's own window
  --no-browser         Only run the engine, and print a link to open it
  --port <number>      Use this port (default 7373)
  --data-dir <folder>  Keep Tilik's data in another folder (or set TILIK_DATA_DIR)
  --no-sample          Don't create the sample data
  --detach             Run in the background and free the terminal
  --version            Show the version

  tilik <link>         Edit slides on another computer, from a tilik:// link
";

/// Tautan yang dibuka browser. Isinya bisa ditulis situs mana pun, dan di Windows bisa menutup tanda kutipnya lalu menambahkan pilihan lain.
/// Jadi ini diperiksa sebelum pilihan yang lain, dan tidak boleh disertai apa pun. Some(None): tautannya tidak bisa dipakai.
fn invited(mut all: impl Iterator<Item = OsString>) -> Option<Option<Invite>> {
    let first = all.next()?;
    let link = first.to_string_lossy();
    Invite::like(&link).then(|| Invite::read(&link).filter(|_| all.next().is_none()))
}

fn args() -> Result<Args, String> {
    let mut a = Args { port: None, dir: std::env::var_os("TILIK_DATA_DIR").map(PathBuf::from), view: View::Window, sample: true, detach: false, again: None, updated: false };
    let mut behind = false;
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        match x.as_str() {
            "--port" => a.port = Some(it.next().and_then(|p| p.parse().ok()).ok_or("--port needs a number from 1 to 65535")?),
            "--data-dir" => a.dir = Some(it.next().map(PathBuf::from).ok_or("--data-dir needs a folder")?),
            "--browser" => a.view = View::Browser,
            // Dulu memilih jendela yang sekarang sudah jadi bawaan.
            "--native" => {}
            "--no-browser" => a.view = View::Nothing,
            "--no-sample" => a.sample = false,
            "--detach" => a.detach = true,
            // Dipakai Tilik sendiri untuk anak proses yang dilepas.
            "--behind" => behind = true,
            "--again" => a.again = it.next().and_then(|p| p.parse().ok()),
            "--updated" => a.updated = true,
            "--version" | "-V" => {
                println!("tilik {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--help" | "-h" => {
                println!("{HELP}");
                std::process::exit(0);
            }
            // macOS lama menambahkan argumen ini saat aplikasi dibuka lewat Finder.
            x if x.starts_with("-psn_") => {}
            x => return Err(format!("unknown option \"{x}\", see --help")),
        }
    }
    a.detach &= !behind;
    Ok(a)
}

fn show(url: &str) {
    if desk::browse(url).is_err() {
        println!("  Your browser did not open. Go to this address yourself: {url}");
    }
}

/// Port ini di 127.0.0.1, dan pemegang port yang sama di ::1. Untuk "localhost" browser mencoba ::1 lebih dulu, jadi kalau dibiarkan
/// kosong, akun lain bisa menunggu di sana dan mengambil kunci dari browser. Yang di ::1 hanya dipegang, supaya browser ditolak dan pindah ke 127.0.0.1.
/// macOS tidak menolak sambungan ke port yang hanya dipegang, melainkan membiarkannya menunggu. Jadi di sana ::1 ikut dilayani.
/// Di Linux tidak boleh, karena `Door::stranger` hanya mengenali pemilik sambungan IPv4.
type Doorway = (TcpListener, Option<Six>);
enum Six {
    Held(#[allow(dead_code)] TcpSocket),
    Open(TcpListener),
}
async fn bind(port: u16) -> std::io::Result<Doorway> {
    let l = TcpListener::bind(("127.0.0.1", port)).await?;
    let port = l.local_addr()?.port();
    match six(port, cfg!(target_os = "macos")) {
        Err(e) if matches!(e.kind(), ErrorKind::AddrInUse | ErrorKind::PermissionDenied) => Err(e),
        // Komputer tanpa IPv6, jadi tidak ada yang bisa menunggu di sana.
        held => Ok((l, held.ok())),
    }
}
fn six(port: u16, open: bool) -> std::io::Result<Six> {
    let s = TcpSocket::new_v6()?;
    if open {
        // Supaya portnya bisa dipakai lagi setelah dinyalakan ulang, sama seperti yang di 127.0.0.1.
        s.set_reuseaddr(true)?;
    }
    s.bind((Ipv6Addr::LOCALHOST, port).into())?;
    Ok(if open { Six::Open(s.listen(1024)?) } else { Six::Held(s) })
}
/// Kedua pintunya sekaligus.
struct Both(TcpListener, Option<Six>);
impl axum::serve::Listener for Both {
    type Io = TcpStream;
    type Addr = SocketAddr;
    async fn accept(&mut self) -> (TcpStream, SocketAddr) {
        use axum::serve::Listener;
        match &mut self.1 {
            Some(Six::Open(six)) => tokio::select! {
                x = Listener::accept(&mut self.0) => x,
                x = Listener::accept(six) => x,
            },
            _ => Listener::accept(&mut self.0).await,
        }
    }
    fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.0.local_addr()
    }
}
async fn listen(want: Option<u16>, before: Option<u16>) -> Res<Doorway> {
    // Port 0 berarti yang mana saja, jadi setelah dinyalakan ulang yang tadi boleh dipakai lagi.
    if let Some(p) = want.filter(|p| *p != 0 || before.is_none()) {
        return bind(p).await.map_err(|e| Fail::with(format!("Port {p} can't be used."), e));
    }
    // Port yang tadi dipakai didahulukan, supaya halaman yang masih terbuka di browser tersambung lagi.
    for p in before.into_iter().chain(PORT..PORT + 20) {
        if let Ok(l) = bind(p).await {
            return Ok(l);
        }
    }
    Ok(bind(0).await?)
}

/// Minta sesuatu dari Tilik yang sudah berjalan. None: kuncinya tidak cocok.
fn call(port: u16, key: &str, what: &str) -> std::io::Result<Option<serde_json::Value>> {
    let mut s = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(2))?;
    s.set_read_timeout(Some(Duration::from_secs(3)))?;
    let body = format!(r#"{{"do":"{what}"}}"#);
    write!(s, "POST /api/window HTTP/1.1\r\nHost: localhost:{port}\r\nX-Tilik: {key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())?;
    let mut out = String::new();
    s.read_to_string(&mut out)?;
    let (head, body) = out.split_once("\r\n\r\n").unwrap_or_default();
    match head.split(' ').nth(1) {
        Some("401") => Ok(None),
        _ => Ok(Some(serde_json::from_str(body)?)),
    }
}

/// Tilik sudah berjalan, jadi cukup tampilkan yang itu.
fn wake(at: &Place, view: View) -> Res<()> {
    // Tilik yang baru saja dinyalakan mungkin belum menulis portnya.
    let port = (0..20).find_map(|i| {
        let p = std::fs::read_to_string(at.dir.join("tilik.port")).ok().and_then(|s| s.trim().parse::<u16>().ok());
        if p.is_none() && i < 19 {
            std::thread::sleep(Duration::from_millis(100));
        }
        p
    });
    let ask = |what| {
        let got = port.ok_or(ErrorKind::NotFound.into()).and_then(|p| call(p, &door::read(&at.home).unwrap_or_default(), what));
        got.map_err(|e| Fail::with("Tilik is already running, but it doesn't answer yet. Wait a moment, then open it again.", e))?
            // Folder datanya dipakai bersama, dan yang sedang membukanya orang lain di komputer yang sama.
            .ok_or_else(|| Fail::new("Tilik is already open for another user of this computer, and only one of you can use this folder at a time. Close Tilik there first."))
    };
    if view == View::Window {
        desk::pass_focus();
        if ask("focus")?["window"] == true {
            println!("Tilik is already running.");
            return Ok(());
        }
    }
    let got = ask("link")?;
    let url = got["link"].as_str().unwrap_or_default();
    if view == View::Nothing {
        println!("Tilik is already running. Open it with this link, which works once: {url}");
    } else {
        println!("Tilik is already running.");
        show(url);
    }
    Ok(())
}

/// Folder data yang dipilih sendiri tidak bisa dibuka. Tanpa jalan keluar dari sini, Tilik tidak akan terbuka lagi di komputer ini.
fn stuck(a: Args, at: &Place, e: Fail) -> Res<()> {
    if !at.moved() || a.updated {
        return Err(e);
    }
    let why = format!("{e}\n\nFolder: {}", at.dir.display());
    match desk::ask("Tilik can't open its data", &format!("{why}\n\nDo you want to use the data folder on this computer instead? You can choose the other folder again in Settings."), "Use this computer") {
        Some(true) => {
            at.forget()?;
            start(a)
        }
        Some(false) => Ok(()),
        None => Err(Fail::new(format!("{why}\n\nTo use the data folder on this computer instead, delete this file: {}", at.note_file().display()))),
    }
}

fn start(a: Args) -> Res<()> {
    let mut at = Place::find(a.dir.clone())?;
    let held = match at.enter(a.again.is_some()) {
        Ok(held) => held,
        Err(e) => return stuck(a, &at, e),
    };
    let Some(mut held) = held else {
        return wake(&at, a.view);
    };
    if a.detach {
        drop(held);
        return desk::detach(&at.home);
    }
    held = at.follow(held);
    // Kuncinya sudah didapat, jadi biasanya Tilik di sana berhenti mendadak. Tapi di folder yang disalin OneDrive dan sejenisnya, kuncinya
    // tidak berarti, dan bisa saja Tilik di sana memang masih terbuka.
    // Versi yang baru dipasang tidak bertanya lagi, karena versi yang memasangnya sudah.
    if let Some(name) = at.other().filter(|_| at.moved() && !a.updated) {
        let text = format!("The last computer that opened this folder is {name}, and Tilik there has not closed it. If Tilik is still open on {name}, close it first and wait for the folder to sync. Otherwise, someone's changes will be lost.\n\nFolder: {}\n\nDo you want to open it here anyway?", at.dir.display());
        match desk::ask("Is Tilik still open somewhere else?", &text, "Open anyway") {
            Some(false) => return Ok(()),
            Some(true) => {}
            None => eprintln!("  The last computer that opened this folder is {name}, and Tilik there has not closed it."),
        }
    }
    let dir = at.dir.clone();
    let port_file = dir.join("tilik.port");
    if !a.updated {
        held = match update::install(&at.home, &dir, held, || place::lock(&dir).ok().flatten()) {
            Ok(held) => held,
            Err(code) => std::process::exit(code),
        };
    }
    // Setelah pembaruan, karena versi yang baru mencatat dan melepasnya sendiri.
    let signed = at.sign();
    let _ = std::fs::remove_file(&port_file);
    let db = dir.join("tilik.db");
    let fresh = !db.is_file();
    let store = match if at.moved() { store::Store::open_alone(&db) } else { store::Store::open(&db) } {
        Ok(s) => s,
        Err(e) => {
            drop(signed);
            drop(held);
            return stuck(a, &at, e);
        }
    };
    notes::start(&store, fresh)?;
    let app = Arc::new(app::App::over(store, last::Last::new(dir.join("results.db")), at, door::Door::new()?));
    app.settle()?;
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let (l, six) = rt.block_on(listen(a.port, a.again))?;
    let port = l.local_addr()?.port();
    app.door.open(port, &app.place.home)?;
    std::fs::write(&port_file, port.to_string())?;

    println!("\n  Tilik {} is running.\n", env!("CARGO_PKG_VERSION"));
    if a.view != View::Window {
        println!("  Address : {}\n            This link works once. Run Tilik again to get a new one.", app.door.link("/")?);
    }
    println!("  Data    : {}", dir.display());
    println!("  To stop : {}\n", if a.view == View::Window { "close its window" } else { "Settings > Quit Tilik, or press Ctrl+C here" });

    let _in = rt.enter();
    if a.sample {
        let app = app.clone();
        let first = app.store.sources()?.is_empty() && app.store.setting("sample_done").is_none();
        app.preparing.store(first, Ordering::Relaxed);
        rt.spawn(async move {
            if let Err(e) = starter::ensure(&app).await {
                eprintln!("  The sample data is not ready: {e}");
            }
            app.preparing.store(false, Ordering::Relaxed);
        });
    }
    for s in app.store.sources()?.iter().filter(|s| s.kind != "sample" && s.status == "new") {
        app.sync_later(s.id);
    }
    update::tidy(&app.place.home);
    rt.spawn(update::watch(app.clone()));
    let tidy = app.clone();
    rt.spawn(async move { tidy.tidy_copies().await });
    let share = app.clone();
    rt.spawn(async move { share.share_check().await });
    let server = rt.spawn(serve(Both(l, six), app.clone(), port));

    match a.view {
        View::Window => {
            match window::run(window::Plan { door: app.door.clone(), dir: app.place.home.clone(), remote: app.window.clone() }) {
                Ok(()) => app.quit.notify_one(),
                Err(e) => {
                    eprintln!("  Tilik's window can't be opened here ({e}), so it opens in your browser. To stop: Settings > Quit Tilik.");
                    show(&app.door.link("/")?);
                }
            }
        }
        // Setelah dinyalakan ulang juga, karena kuncinya baru. Halaman yang tadi terbuka mendapatkannya dari halaman ini.
        View::Browser => show(&app.door.link("/")?),
        View::Nothing => {}
    }
    let out = rt.block_on(server).map_err(|e| Fail::with("Tilik stopped unexpectedly.", e))?;
    let _ = std::fs::remove_file(&port_file);
    door::close(&app.place.home);
    drop(signed);
    drop(held);
    // Kueri yang masih berjalan di database lain tidak perlu ditunggu.
    rt.shutdown_background();
    out
}

/// Layani antarmuka sampai diminta berhenti.
async fn serve(l: Both, app: Arc<app::App>, port: u16) -> Res<()> {
    let stop = app.clone();
    // `tap_io` hanya supaya alamat pengunjungnya ikut diteruskan.
    let run = axum::serve(l.tap_io(|_| {}), api::router(app.clone(), port).into_make_service_with_connect_info::<SocketAddr>()).with_graceful_shutdown(async move {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            // Beri waktu supaya jawaban terakhir sampai ke halaman.
            _ = stop.quit.notified() => tokio::time::sleep(Duration::from_millis(200)).await,
        }
        println!("  Tilik has stopped.");
        if stop.update.again.load(Ordering::Relaxed) {
            update::again(port);
        }
        stop.window.send(window::Cmd::Exit);
        // Jangan menunggu halaman yang masih memegang sambungan.
        let port_file = stop.dir.join("tilik.port");
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let _ = std::fs::remove_file(port_file);
            door::close(&stop.place.home);
            stop.place.leave();
            std::process::exit(0);
        });
    });
    Ok(run.await?)
}

fn main() {
    desk::limit_memory();
    desk::join_terminal();
    // Driver databasenya membawa pustaka enkripsi yang berbeda, jadi yang dipakai harus ditentukan sekali di sini.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    if let Some(i) = invited(std::env::args_os().skip(1)) {
        let out = i.ok_or_else(|| desk::BAD_LINK.to_string()).and_then(|i| window::visit(i).map_err(|e| format!("Tilik's window can't be opened here ({e}). Go back to the page in your browser and continue there.")));
        if let Err(e) = out {
            eprintln!("\n  Tilik can't open this link: {e}\n");
            desk::tell("Tilik can't open this link", &e);
            std::process::exit(1);
        }
        return;
    }
    let out = args().map_err(Fail::new);
    let quiet = out.as_ref().is_ok_and(|a| a.updated);
    let out = out.and_then(start);
    if let Err(e) = out {
        eprintln!("\n  Tilik can't start: {e}\n");
        // Kalau baru dipasang, versi lamanya yang mengambil alih.
        if !quiet && (cfg!(windows) || !std::io::stderr().is_terminal()) {
            desk::tell("Tilik can't start", &e.to_string());
        }
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_from_a_website_brings_no_other_options() {
        let link = "tilik://192.168.1.5:7400/s/0123456789abcdef0123456789abcdef";
        let came = |all: &[&str]| invited(all.iter().map(OsString::from)).map(|i| i.map(|i| i.web()));
        assert_eq!(came(&[link]), Some(Some(link.replace("tilik:", "http:"))));
        // Begitulah Windows membaca tautan yang berisi tanda kutip. Tidak ada yang dijalankan, dan tidak dianggap pilihan biasa.
        for all in [&[link, "--data-dir", "x"][..], &[link, ""], &[link, link], &["tilik:"], &["TILIK://127.0.0.1:7373/s/0123456789abcdef0123456789abcdef"], &["tilik://x --no-browser"]] {
            assert_eq!(came(all), Some(None), "{all:?}");
        }
        for all in [&[][..], &["--no-browser"], &["--data-dir", link], &["http://192.168.1.5:7400/"]] {
            assert_eq!(came(all), None, "{all:?}");
        }
    }

    #[tokio::test]
    async fn nobody_else_can_wait_at_the_same_port() {
        let (l, six) = listen(Some(0), None).await.unwrap();
        let port = l.local_addr().unwrap().port();
        if six.is_none() {
            return;
        }
        assert_eq!(std::net::TcpListener::bind((Ipv6Addr::LOCALHOST, port)).unwrap_err().kind(), ErrorKind::AddrInUse);
        let came = TcpStream::connect((Ipv6Addr::LOCALHOST, port)).await.map(|_| ()).map_err(|e| e.kind());
        assert_eq!(came, if cfg!(target_os = "macos") { Ok(()) } else { Err(ErrorKind::ConnectionRefused) });
        assert!(TcpStream::connect(("127.0.0.1", port)).await.is_ok());
        // Kalau sudah ada yang menunggu di ::1, portnya tidak dipakai.
        drop((l, six));
        let Ok(_other) = std::net::TcpListener::bind((Ipv6Addr::LOCALHOST, port)) else { return };
        assert!(listen(Some(port), None).await.is_err());
        assert_ne!(listen(None, Some(port)).await.unwrap().0.local_addr().unwrap().port(), port);
    }

    /// Jalan yang dipakai di macOS, dicoba di semua sistem.
    #[tokio::test]
    async fn a_page_can_come_in_over_ipv6_too() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = l.local_addr().unwrap().port();
        let Ok(open) = six(port, true) else { return };
        let who = |axum::extract::ConnectInfo(from): axum::extract::ConnectInfo<SocketAddr>| async move { from.ip().to_string() };
        let router = axum::Router::new().route("/", axum::routing::get(who)).into_make_service_with_connect_info::<SocketAddr>();
        let server = tokio::spawn(async move { axum::serve(Both(l, Some(open)).tap_io(|_| {}), router).await });
        for ip in ["127.0.0.1", "::1"] {
            let mut s = TcpStream::connect((ip, port)).await.unwrap();
            s.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").await.unwrap();
            let mut got = String::new();
            s.read_to_string(&mut got).await.unwrap();
            assert!(got.starts_with("HTTP/1.1 200") && got.ends_with(&format!("\r\n\r\n{ip}")), "{got}");
        }
        server.abort();
        let _ = server.await;
        // Setelah dinyalakan ulang, portnya langsung bisa dipakai lagi.
        assert!(six(port, true).is_ok());
    }
}
