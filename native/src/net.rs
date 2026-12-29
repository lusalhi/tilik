//! Sambungan ke mesin Tilik di komputer ini, lewat HTTP biasa.
use crate::data::{Fail, Plan, head, read};
use nsh_core::image::loader::{Get, Transport, set_transport};
use nsh_core::image::{CacheHeaders, Fetched};
use nsh_core::prelude::{FileDropEvent, FileFilter, blocking, file_dialog};
use serde::de::DeserializeOwned;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

static PORT: AtomicU16 = AtomicU16::new(0);
static KEY: RwLock<String> = RwLock::new(String::new());
/// key: tanpa ini mesinnya tidak mau menjawab.
pub fn connect(port: u16, key: &str) {
    *KEY.write().unwrap_or_else(|e| e.into_inner()) = key.into();
    PORT.store(port, Ordering::Relaxed);
    set_transport(Arc::new(Pictures));
}
pub fn base() -> String {
    format!("http://localhost:{}", PORT.load(Ordering::Relaxed))
}

pub fn key() -> String {
    KEY.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Hanya halaman di browser yang bisa menjadi tamu.
pub fn admit(_: &str) {}

/// Sambungan sebuah kueri yang boleh dihentikan. Mesin membatalkan kuerinya begitu sambungannya putus.
#[derive(Clone, Default)]
pub struct Wire(Arc<Mutex<Option<TcpStream>>>);
impl Wire {
    pub fn cut(&self) {
        if let Some(s) = self.0.lock().unwrap_or_else(|e| e.into_inner()).take() {
            _ = s.shutdown(std::net::Shutdown::Both);
        }
    }
}

/// Satu permintaan ke mesin. Dijalankan di utas lain supaya jendelanya tidak ikut menunggu.
pub async fn reach<T: DeserializeOwned + Send + 'static>(method: &'static str, path: String, kind: &'static str, body: Vec<u8>, wire: Option<Wire>) -> Result<T, Fail> {
    away(move || speak(method, &path, kind, body.len() as u64, &mut body.as_slice(), wire.as_ref())).await
}
async fn away<T: DeserializeOwned + Send + 'static>(work: impl FnOnce() -> Result<(u16, Vec<u8>), Fail> + Send + 'static) -> Result<T, Fail> {
    blocking(move || work().and_then(|(code, body)| read(code, &body))).await.unwrap_or_else(|e| Err(Fail::new("The request stopped halfway.", e)))
}
/// Isi sebuah berkas dari mesin, apa adanya.
pub async fn bytes(path: String) -> Result<Vec<u8>, Fail> {
    let got = blocking(move || speak("GET", &path, "application/json", 0, &mut std::io::empty(), None)).await;
    match got.unwrap_or_else(|e| Err(Fail::new("The request stopped halfway.", e)))? {
        (200, body) => Ok(body),
        (code, body) => Err(read::<serde_json::Value>(code, &body).err().unwrap_or_else(|| Fail::new("The request failed.", code))),
    }
}
/// Pemuat gambar milik jendela, karena nsh dirangkai tanpa pengunduh. Yang boleh dimuat hanya gambar dari mesin ini.
struct Pictures;
impl Transport for Pictures {
    fn get(&self, get: Get<'_>) -> Result<Fetched, String> {
        let path = get.url.strip_prefix(&base()).filter(|p| p.starts_with("/api/pictures/")).ok_or("Tilik only loads pictures from its own engine.")?;
        let (code, body) = speak("GET", path, "application/json", 0, &mut std::io::empty(), None).map_err(|e| e.message)?;
        // Tanpa ini nsh menyimpan gambarnya, beserta kunci di alamatnya, di luar folder data Tilik.
        Ok(Fetched::new(code, CacheHeaders::from_pairs([("cache-control", "no-store")]), body))
    }
}
fn speak(method: &str, path: &str, kind: &str, size: u64, body: &mut dyn Read, wire: Option<&Wire>) -> Result<(u16, Vec<u8>), Fail> {
    let port = PORT.load(Ordering::Relaxed);
    let stopped = |e: std::io::Error| Fail::new("Tilik's engine did not answer.", e);
    let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).map_err(stopped)?;
    // Batas waktu kueri diatur mesin. Yang ini hanya menjaga agar jendelanya tidak menunggu selamanya.
    s.set_read_timeout(Some(Duration::from_secs(3700))).map_err(stopped)?;
    if let Some(w) = wire {
        *w.0.lock().unwrap_or_else(|e| e.into_inner()) = s.try_clone().ok();
    }
    let head = format!("{method} {path} HTTP/1.1\r\nHost: localhost:{port}\r\nX-Tilik: {}\r\nContent-Type: {kind}\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n", key());
    let sent = s.write_all(head.as_bytes()).and_then(|_| std::io::copy(body, &mut s));
    // Yang terkirim kurang dari yang dijanjikan, misalnya berkasnya diubah di tengah jalan. Tanpa ini mesin menunggu sisanya.
    let short = matches!(sent, Ok(n) if n < size);
    if short || sent.is_err() {
        _ = s.shutdown(std::net::Shutdown::Write);
    }
    let mut raw = Vec::new();
    let got = s.read_to_end(&mut raw);
    if short {
        return Err(Fail { message: "This file changed while it was being sent. Try again.".into(), detail: None, code: 0 });
    }
    // Mesin boleh menolak sebelum semuanya terkirim, dan jawabannya itulah yang menjelaskan sebabnya.
    if raw.is_empty() {
        sent.map_err(stopped)?;
        got.map_err(stopped)?;
    }
    answer(&raw).ok_or_else(|| Fail::new("Tilik's engine gave an answer that can't be read.", path))
}

/// Kode dan isi jawaban HTTP, termasuk yang dikirim sepotong-sepotong.
fn answer(raw: &[u8]) -> Option<(u16, Vec<u8>)> {
    let cut = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&raw[..cut]).ok()?.to_ascii_lowercase();
    let code = head.split_whitespace().nth(1)?.parse().ok()?;
    let mut rest = &raw[cut + 4..];
    if !head.lines().any(|l| l.starts_with("transfer-encoding:") && l.contains("chunked")) {
        return Some((code, rest.to_vec()));
    }
    let mut out = Vec::new();
    loop {
        let end = rest.windows(2).position(|w| w == b"\r\n")?;
        let size = usize::from_str_radix(std::str::from_utf8(&rest[..end]).ok()?.split(';').next()?.trim(), 16).ok()?;
        if size == 0 {
            return Some((code, out));
        }
        out.extend_from_slice(rest.get(end + 2..end + 2 + size)?);
        rest = rest.get(end + 4 + size..)?;
    }
}

/// Berkas yang akan diunggah: letaknya di komputer ini.
pub type Handed = std::path::PathBuf;
pub async fn choose_file() -> Result<Option<Handed>, String> {
    file_dialog().title("Choose a file").filter(FileFilter::new("Tables", crate::upload::TYPES)).open_file().await
}
pub async fn choose(name: &'static str, types: &'static [&'static str]) -> Result<Option<Handed>, String> {
    file_dialog().title("Choose a file").filter(FileFilter::new(name, types.iter().copied())).open_file().await
}
pub fn file_name(file: &Handed) -> String {
    file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}
/// Berkas yang dikirim apa adanya, seperti gambar, paling besar sebanyak ini.
pub fn most() -> usize {
    50 << 20
}
pub fn too_big() -> String {
    format!("This file can't be opened, or it is larger than {} MB.", most() >> 20)
}
/// Kirim isi sebuah berkas apa adanya.
pub async fn send_file<T: DeserializeOwned + Send + 'static>(path: String, file: Handed) -> Result<T, Fail> {
    away(move || {
        let bad = |e: std::io::Error| Fail::new("This file can't be opened.", e);
        let open = std::fs::File::open(&file).map_err(bad)?;
        let info = open.metadata().map_err(bad)?;
        if !info.is_file() || info.len() > most() as u64 {
            return Err(Fail { message: too_big(), detail: None, code: 0 });
        }
        speak("POST", &path, "application/octet-stream", info.len(), &mut open.take(info.len()), None)
    }).await
}
/// Berkas pertama yang dijatuhkan ke jendela.
pub fn dropped(e: &FileDropEvent) -> Option<Handed> {
    e.uris.first().and_then(|u| local(u))
}
/// Berkas yang disalin di pengelola berkas.
pub async fn copied() -> Vec<Handed> {
    nsh_core::element::clipboard_files().await.iter().filter_map(|u| local(u)).collect()
}
/// Alamat `file:` menjadi letak berkas di komputer ini.
fn local(uri: &str) -> Option<Handed> {
    let rest = uri.strip_prefix("file://")?;
    let (host, path) = rest.split_at(rest.find('/')?);
    let raw = path.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(raw.len()), 0);
    while i < raw.len() {
        let code = (raw[i] == b'%').then(|| path.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(code.unwrap_or(raw[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    let path = String::from_utf8(out).ok()?;
    if !cfg!(windows) {
        return Some(path.into());
    }
    Some(windows(host, &path).into())
}
/// `/C:/data` menjadi `C:/data`, dan nama komputer di jaringan menjadi `//komputer/...`.
fn windows(host: &str, path: &str) -> String {
    match path.as_bytes() {
        _ if !host.is_empty() && host != "localhost" => format!("//{host}{path}"),
        [b'/', d, b':', ..] if d.is_ascii_alphabetic() => path[1..].into(),
        _ => path.into(),
    }
}
/// Kirim satu berkas ke mesin. Isinya dialirkan, jadi berkas yang besar tidak dimuat ke memori jendela ini.
pub async fn upload(file: Handed) -> Result<Plan, Fail> {
    away(move || {
        const MARK: &str = "----tilik-berkas-7c1e5a90";
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let bad = |e: std::io::Error| Fail::new("This file can't be opened.", e);
        let open = std::fs::File::open(&file).map_err(bad)?;
        let info = open.metadata().map_err(bad)?;
        if !info.is_file() {
            return Err(Fail { message: format!("\"{name}\" is a folder. Choose a file."), detail: None, code: 0 });
        }
        let size = info.len();
        let head = head(MARK, &name);
        let tail = format!("\r\n--{MARK}--\r\n");
        let all = head.len() as u64 + size + tail.len() as u64;
        speak("POST", "/api/upload", &format!("multipart/form-data; boundary={MARK}"), all, &mut head.as_bytes().chain(open.take(size)).chain(tail.as_bytes()), None)
    }).await
}
/// Simpan jawaban mesin sebagai berkas di komputer ini, di tempat yang dipilih penggunanya. Salah: tidak jadi. Hanya untuk jendela tamu.
pub async fn keep(path: &'static str, ask: &serde_json::Value) -> Result<bool, Fail> {
    let end = if ask["form"] == "pdf" { "pdf" } else { "pptx" };
    // Yang tidak boleh ada di nama berkas, di sistem mana pun.
    let name: String = ask["name"].as_str().unwrap_or_default().chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c }).take(60).collect();
    let body = ask.to_string();
    let got = blocking(move || speak("POST", path, "application/json", body.len() as u64, &mut body.as_bytes(), None)).await;
    let data = match got.unwrap_or_else(|e| Err(Fail::new("The request stopped halfway.", e)))? {
        (200, data) => data,
        (code, said) => return Err(read::<serde_json::Value>(code, &said).err().unwrap_or_else(|| Fail::new("The request failed.", code))),
    };
    let to = file_dialog().title("Save slides").file_name(format!("{}.{end}", name.trim())).filter(FileFilter::new(if end == "pdf" { "PDF" } else { "PowerPoint" }, [end])).save_file().await;
    let bad = |e: String| Fail::new("The file could not be saved.", e);
    let Some(to) = to.map_err(bad)? else { return Ok(false) };
    blocking(move || std::fs::write(to, data)).await.map_err(|e| bad(e.to_string()))?.map_err(|e| bad(e.to_string()))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::image::loader::{Context, Location, read_now};

    /// Port dan kuncinya dipakai bersama, jadi yang mengubahnya bergantian.
    static TURN: Mutex<()> = Mutex::new(());

    #[test]
    fn a_dropped_file_address_becomes_a_path() {
        if !cfg!(windows) {
            assert_eq!(local("file:///home/me/toko%20kopi%20%C3%A9.csv"), Some("/home/me/toko kopi é.csv".into()));
            assert_eq!(local("file:///a/100%.csv"), Some("/a/100%.csv".into()));
        }
        assert_eq!(local("https://example.com/a.csv"), None);
        assert_eq!(windows("", "/C:/data/a.csv"), "C:/data/a.csv");
        assert_eq!(windows("nas", "/share/a.csv"), "//nas/share/a.csv");
    }

    #[test]
    fn the_window_loads_a_picture_from_the_engine() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let door = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        connect(door.local_addr().unwrap().port(), "kunci");
        let engine = std::thread::spawn(move || {
            let (mut s, _) = door.accept().unwrap();
            let mut asked = Vec::new();
            while !asked.ends_with(b"\r\n\r\n") {
                let mut b = [0];
                s.read_exact(&mut b).unwrap();
                asked.push(b[0]);
            }
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nCache-Control: private, max-age=31536000, immutable\r\n\r\npng").unwrap();
            String::from_utf8(asked).unwrap()
        });
        // Lewat pemuat yang sama dengan yang dipakai kanvas slide.
        let load = |url: String| read_now(&Location::Url(url), &Context::default());
        assert_eq!(&*load(crate::data::picture(7)).unwrap(), b"png");
        assert!(engine.join().unwrap().starts_with("GET /api/pictures/7?key=kunci HTTP/1.1\r\n"));
        assert!(load(base() + "/api/boot").is_err());
        assert!(load("http://example.com/api/pictures/7".into()).is_err());
    }

    #[test]
    fn a_file_that_gets_shorter_does_not_wait_forever() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let door = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        connect(door.local_addr().unwrap().port(), "");
        // Seperti mesin: menunggu sampai semua yang dijanjikan datang, atau sampai pengirimnya selesai.
        let engine = std::thread::spawn(move || door.accept().unwrap().0.read_to_end(&mut Vec::new()).unwrap());
        let said = speak("POST", "/api/image", "application/octet-stream", 10, &mut &b"half"[..], None);
        assert!(said.unwrap_err().message.contains("changed while"));
        assert!(engine.join().unwrap() > 4);
    }

    #[test]
    fn answers_are_read_whole_and_in_pieces() {
        assert_eq!(answer(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi"), Some((200, b"hi".to_vec())));
        assert_eq!(answer(b"HTTP/1.1 404 No\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n"), Some((404, b"abcde".to_vec())));
        assert_eq!(answer(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\nabc"), None);
        assert_eq!(answer(b"nonsense"), None);
    }
}
