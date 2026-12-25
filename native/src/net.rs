//! Sambungan ke mesin Tilik di komputer ini, lewat HTTP biasa.
use crate::data::{Fail, Plan, read};
use nsh_core::prelude::blocking;
use serde::de::DeserializeOwned;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

static PORT: AtomicU16 = AtomicU16::new(0);
pub fn connect(port: u16) {
    PORT.store(port, Ordering::Relaxed);
}
pub fn base() -> String {
    format!("http://localhost:{}", PORT.load(Ordering::Relaxed))
}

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
fn speak(method: &str, path: &str, kind: &str, size: u64, body: &mut dyn Read, wire: Option<&Wire>) -> Result<(u16, Vec<u8>), Fail> {
    let port = PORT.load(Ordering::Relaxed);
    let stopped = |e: std::io::Error| Fail::new("Tilik's engine did not answer.", e);
    let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).map_err(stopped)?;
    // Batas waktu kueri diatur mesin. Yang ini hanya menjaga agar jendelanya tidak menunggu selamanya.
    s.set_read_timeout(Some(Duration::from_secs(3700))).map_err(stopped)?;
    if let Some(w) = wire {
        *w.0.lock().unwrap_or_else(|e| e.into_inner()) = s.try_clone().ok();
    }
    let head = format!("{method} {path} HTTP/1.1\r\nHost: localhost:{port}\r\nX-Tilik: 1\r\nContent-Type: {kind}\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n");
    let sent = s.write_all(head.as_bytes()).and_then(|_| std::io::copy(body, &mut s));
    let mut raw = Vec::new();
    let got = s.read_to_end(&mut raw);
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

/// Kirim satu berkas ke mesin. Isinya dialirkan, jadi berkas yang besar tidak dimuat ke memori jendela ini.
pub async fn upload(file: std::path::PathBuf) -> Result<Plan, Fail> {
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
        let safe = name.replace('\\', "\\\\").replace('"', "%22").replace(['\r', '\n'], " ");
        let head = format!("--{MARK}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{safe}\"\r\nContent-Type: application/octet-stream\r\n\r\n");
        let tail = format!("\r\n--{MARK}--\r\n");
        let all = head.len() as u64 + size + tail.len() as u64;
        speak("POST", "/api/upload", &format!("multipart/form-data; boundary={MARK}"), all, &mut head.as_bytes().chain(open.take(size)).chain(tail.as_bytes()), None)
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read_whole_and_in_pieces() {
        assert_eq!(answer(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi"), Some((200, b"hi".to_vec())));
        assert_eq!(answer(b"HTTP/1.1 404 No\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n"), Some((404, b"abcde".to_vec())));
        assert_eq!(answer(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\nabc"), None);
        assert_eq!(answer(b"nonsense"), None);
    }
}
