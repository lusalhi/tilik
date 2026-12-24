//! Tilik: aplikasi analitik data yang berjalan di komputer sendiri.
#![cfg_attr(windows, windows_subsystem = "windows")]
mod api;
mod app;
mod desk;
mod drivers;
mod export;
mod history;
mod import;
mod insight;
mod last;
mod query;
mod sample;
mod starter;
mod store;
mod sync;
mod types;
mod window;

use crate::types::{Fail, Res};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::net::TcpListener;

const PORT: u16 = 7373;

/// Cara Tilik ditampilkan.
#[derive(Clone, Copy, PartialEq)]
enum View {
    #[cfg_attr(all(feature = "nsh", target_os = "linux"), allow(dead_code))]
    Window,
    #[cfg(feature = "nsh")]
    Native,
    Browser,
    Nothing,
}
impl View {
    /// Di Linux, mesin web memakai GTK 3 dan jendela baru memakai GTK 4. Keduanya tidak bisa hidup dalam satu program,
    /// jadi yang memuat keduanya selalu membuka jendela baru.
    #[cfg(all(feature = "nsh", target_os = "linux"))]
    const FIRST: View = View::Native;
    #[cfg(not(all(feature = "nsh", target_os = "linux")))]
    const FIRST: View = View::Window;
    /// Tilik punya jendelanya sendiri, jadi menutupnya berarti menutup Tilik.
    fn own(self) -> bool {
        !matches!(self, View::Browser | View::Nothing)
    }
}

struct Args {
    port: Option<u16>,
    dir: Option<PathBuf>,
    view: View,
    sample: bool,
    detach: bool,
}

const HELP: &str = "Tilik, a data analytics app that runs on your own computer.

Double-click to open it, or from a terminal:

  tilik [options]

  --browser            Open in your browser instead of Tilik's own window
  --no-browser         Only run the engine, open nothing
  --port <number>      Use this port (default 7373)
  --data-dir <folder>  Keep Tilik's data in another folder (or set TILIK_DATA_DIR)
  --no-sample          Don't create the sample data
  --detach             Run in the background and free the terminal
  --version            Show the version
";

fn args() -> Result<Args, String> {
    let mut a = Args { port: None, dir: std::env::var_os("TILIK_DATA_DIR").map(PathBuf::from), view: View::FIRST, sample: true, detach: false };
    let mut behind = false;
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        match x.as_str() {
            "--port" => a.port = Some(it.next().and_then(|p| p.parse().ok()).ok_or("--port needs a number from 1 to 65535")?),
            "--data-dir" => a.dir = Some(it.next().map(PathBuf::from).ok_or("--data-dir needs a folder")?),
            "--browser" => a.view = View::Browser,
            #[cfg(feature = "nsh")]
            "--native" => a.view = View::Native,
            "--no-browser" => a.view = View::Nothing,
            "--no-sample" => a.sample = false,
            "--detach" => a.detach = true,
            // Dipakai Tilik sendiri untuk anak proses yang dilepas.
            "--behind" => behind = true,
            "--version" | "-V" => {
                println!("tilik {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--help" | "-h" => {
                let native = if cfg!(feature = "nsh") { "  --native             Preview the new window that needs no web engine\n" } else { "" };
                println!("{HELP}{native}");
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

fn data_dir(pick: Option<PathBuf>) -> Res<PathBuf> {
    let d = match pick {
        Some(d) => std::path::absolute(d)?,
        None => directories::ProjectDirs::from("", "", "Tilik").ok_or_else(|| Fail::new("Your user data folder could not be found. Use --data-dir."))?.data_local_dir().to_path_buf(),
    };
    std::fs::create_dir_all(&d)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(d)
}

fn show(url: &str) {
    if open::that_detached(url).is_err() {
        println!("  Your browser did not open. Go to this address yourself: {url}");
    }
}

async fn listen(want: Option<u16>) -> Res<TcpListener> {
    if let Some(p) = want {
        return TcpListener::bind(("127.0.0.1", p)).await.map_err(|e| Fail::with(format!("Port {p} can't be used."), e));
    }
    for p in PORT..PORT + 20 {
        if let Ok(l) = TcpListener::bind(("127.0.0.1", p)).await {
            return Ok(l);
        }
    }
    Ok(TcpListener::bind(("127.0.0.1", 0)).await?)
}

/// Kunci folder data supaya dua Tilik tidak menulis bersamaan.
fn lock(dir: &Path) -> Res<Option<File>> {
    let f = OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("tilik.lock"))?;
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

/// Minta Tilik yang sudah berjalan memunculkan jendelanya. false kalau ia berjalan tanpa jendela.
fn focus(port: u16) -> std::io::Result<bool> {
    let mut s = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(2))?;
    s.set_read_timeout(Some(Duration::from_secs(3)))?;
    let body = r#"{"do":"focus"}"#;
    write!(s, "POST /api/window HTTP/1.1\r\nHost: localhost:{port}\r\nX-Tilik: 1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())?;
    let mut out = String::new();
    s.read_to_string(&mut out)?;
    Ok(out.contains(r#""window":true"#))
}

/// Tilik sudah berjalan, jadi cukup tampilkan yang itu.
fn wake(dir: &Path, view: View) {
    // Tilik yang baru saja dinyalakan mungkin belum menulis portnya.
    let port = (0..20).find_map(|i| {
        let p = std::fs::read_to_string(dir.join("tilik.port")).ok().and_then(|s| s.trim().parse::<u16>().ok());
        if p.is_none() && i < 19 {
            std::thread::sleep(Duration::from_millis(100));
        }
        p
    });
    let port = port.unwrap_or(PORT);
    let url = format!("http://localhost:{port}");
    println!("Tilik is already running at {url}");
    let shown = view.own() && {
        desk::pass_focus();
        focus(port).unwrap_or(false)
    };
    if !shown && view != View::Nothing {
        show(&url);
    }
}

fn start(a: Args) -> Res<()> {
    let dir = data_dir(a.dir)?;
    let port_file = dir.join("tilik.port");
    let Some(held) = lock(&dir)? else {
        wake(&dir, a.view);
        return Ok(());
    };
    if a.detach {
        drop(held);
        return desk::detach(&dir);
    }
    let _ = std::fs::remove_file(&port_file);
    let app = Arc::new(app::App::new(store::Store::open(&dir.join("tilik.db"))?, last::Last::new(dir.join("results.db")), dir.clone()));
    app.settle()?;
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let l = rt.block_on(listen(a.port))?;
    let port = l.local_addr()?.port();
    std::fs::write(&port_file, port.to_string())?;
    let url = format!("http://localhost:{port}");

    println!("\n  Tilik {} is running.\n\n  Address : {url}\n  Data    : {}", env!("CARGO_PKG_VERSION"), dir.display());
    println!("  To stop : {}\n", if a.view.own() { "close its window" } else { "Settings > Quit Tilik, or press Ctrl+C here" });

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
    let server = rt.spawn(serve(l, app.clone(), port));

    match a.view {
        View::Window => {
            let dark = match app.store.setting("theme").as_deref() {
                Some("dark") => Some(true),
                Some("light") => Some(false),
                _ => None,
            };
            match window::run(window::Plan { url: url.clone(), dir: dir.clone(), dark, remote: app.window.clone() }) {
                Ok(()) => app.quit.notify_one(),
                Err(e) => {
                    eprintln!("  Tilik's window can't be opened here ({e}), so it opens in your browser. To stop: Settings > Quit Tilik.");
                    show(&url);
                    // Cukup dijelaskan sekali, bukan tiap kali Tilik dibuka.
                    if cfg!(windows) && app.store.setting("told_no_window").is_none() {
                        let _ = app.store.set_setting("told_no_window", "1");
                        desk::tell("Tilik", "Tilik's own window needs Microsoft Edge WebView2, which was not found or could not start on this computer.\n\nTilik opened in your browser instead, and everything works there too. To stop it, go to Settings > Quit Tilik.\n\nTo get the window, install the WebView2 Runtime from Microsoft and open Tilik again.");
                    }
                }
            }
        }
        #[cfg(feature = "nsh")]
        View::Native => match window::native(port, &dir, &app.window) {
            Ok(()) => app.quit.notify_one(),
            Err(e) => {
                eprintln!("  The native window can't be opened here ({e}), so Tilik opens in your browser. To stop: Settings > Quit Tilik.");
                show(&url);
            }
        },
        View::Browser => show(&url),
        View::Nothing => {}
    }
    let out = rt.block_on(server).map_err(|e| Fail::with("Tilik stopped unexpectedly.", e))?;
    let _ = std::fs::remove_file(&port_file);
    drop(held);
    // Kueri yang masih berjalan di database lain tidak perlu ditunggu.
    rt.shutdown_background();
    out
}

/// Layani antarmuka sampai diminta berhenti.
async fn serve(l: TcpListener, app: Arc<app::App>, port: u16) -> Res<()> {
    let stop = app.clone();
    let run = axum::serve(l, api::router(app.clone(), port)).with_graceful_shutdown(async move {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            // Beri waktu supaya jawaban terakhir sampai ke halaman.
            _ = stop.quit.notified() => tokio::time::sleep(Duration::from_millis(200)).await,
        }
        println!("  Tilik has stopped.");
        stop.window.send(window::Cmd::Exit);
        // Jangan menunggu halaman yang masih memegang sambungan.
        let port_file = stop.dir.join("tilik.port");
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let _ = std::fs::remove_file(port_file);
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
    let out = args().map_err(Fail::new).and_then(start);
    if let Err(e) = out {
        eprintln!("\n  Tilik can't start: {e}\n");
        if cfg!(windows) || !std::io::stderr().is_terminal() {
            desk::tell("Tilik can't start", &e.to_string());
        }
        std::process::exit(1);
    }
}
