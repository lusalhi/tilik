//! Sambungan ke mesin Tilik dari halaman di browser, lewat `fetch`.
use crate::gone::{lost, shut};
use crate::data::{Fail, Plan, head, read};
use crate::export::SENT;
use nsh_core::picker::{FilePickRequest, PickedFile, PickedStatus};
use nsh_core::platform::{HttpBody, HttpCache, HttpRequest};
use nsh_core::prelude::{FileDropEvent, FileFilter, HostCallOptions, fetch, host_call_with, pick_files};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::rc::Rc;
use std::task::{Poll, Waker};
use std::time::Duration;

thread_local! {
    static HOME: RefCell<String> = const { RefCell::new(String::new()) };
    static KEY: RefCell<String> = const { RefCell::new(String::new()) };
}
fn write(to: &mut String, letter: u32) {
    match char::from_u32(letter) {
        Some('\0') | None => to.clear(),
        Some(c) => to.push(c),
    }
}
/// Kunci dari mesinnya, dikirim start.js satu huruf demi satu huruf. Nol memulai kunci yang baru.
pub fn spell(letter: u32) {
    KEY.with_borrow_mut(|k| write(k, letter));
}
/// Asal halaman ini, dikirim dengan cara yang sama. Permintaannya harus ke situ, karena browser menganggap 127.0.0.1 situs lain dari localhost.
pub fn from(letter: u32) {
    HOME.with_borrow_mut(|h| write(h, letter));
}
pub fn key() -> String {
    KEY.with_borrow(String::clone)
}
/// Pakai kunci tamu yang baru didapat, bersama kunci tautannya. Halamannya mengingatnya untuk pembukaan berikutnya.
pub fn admit(pass: &str) {
    KEY.with_borrow_mut(|k| *k = format!("{}.{pass}", k.split('.').next().unwrap_or_default()));
    nsh_core::prelude::host_post("pass", pass.into());
}
/// Mesinnya menjawab. 401 berarti ia sudah berganti, dan tidak mengenal kunci di halaman ini.
fn heard(status: u16) {
    if status == 401 { shut() } else { lost(false) }
}
pub fn base() -> String {
    HOME.with_borrow(String::clone)
}

/// Undangan hanya membuka jendela Tilik. Halaman ini datang dari mesinnya sendiri, jadi versinya juga selalu cocok.
pub fn came() -> Option<&'static crate::invite::Invite> {
    None
}
pub fn unlike(_: &crate::data::Boot) -> Option<String> {
    None
}

/// Permintaan yang boleh dihentikan. Browser membatalkannya begitu penantinya dibuang.
#[derive(Clone, Default)]
pub struct Wire(Rc<(Cell<bool>, RefCell<Option<Waker>>)>);
impl Wire {
    pub fn cut(&self) {
        self.0.0.set(true);
        if let Some(w) = self.0.1.take() {
            w.wake();
        }
    }
}

pub async fn reach<T: DeserializeOwned + Send + 'static>(method: &'static str, path: String, kind: &'static str, body: Vec<u8>, wire: Option<Wire>) -> Result<T, Fail> {
    let headers = vec![("X-Tilik".into(), key()), ("Content-Type".into(), kind.into())];
    let body = if body.is_empty() { HttpBody::Empty } else { HttpBody::Bytes(body) };
    let mut got = pin!(fetch(HttpRequest { method: method.into(), url: base() + &path, headers, body, follow_redirects: true, cache: HttpCache::NoStore }));
    let got = poll_fn(|cx| {
        if let Some(w) = &wire {
            if w.0.0.get() {
                return Poll::Ready(Err("stopped".to_string()));
            }
            *w.0.1.borrow_mut() = Some(cx.waker().clone());
        }
        got.as_mut().poll(cx)
    }).await;
    match got {
        Ok(r) => {
            heard(r.status());
            read(r.status(), &r.body)
        }
        Err(e) if e == "stopped" => Err(Fail::new("Stopped.", e)),
        Err(e) => {
            lost(true);
            Err(Fail::new("Tilik's engine did not answer.", e))
        }
    }
}

/// Isi sebuah berkas dari mesin, apa adanya.
pub async fn bytes(path: String) -> Result<Vec<u8>, Fail> {
    let headers = vec![("X-Tilik".into(), key())];
    let got = fetch(HttpRequest { method: "GET".into(), url: base() + &path, headers, body: HttpBody::Empty, follow_redirects: true, cache: HttpCache::Default }).await;
    // Sama seperti `reach`: halamannya memberi tahu kalau mesinnya mati, dan kalau sudah kembali.
    match &got {
        Ok(r) => heard(r.status()),
        Err(_) => lost(true),
    }
    match got {
        Ok(r) if r.ok() => Ok(r.body),
        Ok(r) => Err(read::<serde_json::Value>(r.status(), &r.body).err().unwrap_or_else(|| Fail::new("The request failed.", r.status()))),
        Err(e) => Err(Fail::new("Tilik's engine did not answer.", e)),
    }
}

/// Simpan jawaban mesin sebagai berkas di komputer ini. Yang menyimpannya browser, lewat start.js, jadi letaknya diatur di sana.
pub async fn keep(path: &'static str, ask: &Value) -> Result<bool, Fail> {
    let body = ask.to_string();
    if body.len() > SENT {
        return Err(Fail { message: "These slides are too big to export here. Ask the person who shared them for the file.".into(), detail: None, code: 0 });
    }
    // Tanpa batas waktu di sini, karena giliran dan batasnya diatur mesin.
    let got = host_call_with("keep", json!({ "path": path, "key": key(), "body": body }), HostCallOptions::default().timeout(Duration::ZERO)).await;
    let got = got.map_err(|e| Fail::new("The file could not be downloaded.", e))?;
    let Some(code) = got["code"].as_u64() else {
        lost(true);
        return Err(Fail::new("Tilik's engine did not answer.", got["said"].as_str().unwrap_or_default()));
    };
    heard(code as u16);
    if code == 200 { Ok(true) } else { Err(read::<Value>(code as u16, got["said"].as_str().unwrap_or_default().as_bytes()).err().unwrap_or_else(|| Fail::new("The request failed.", code))) }
}

/// Batas kiriman di mesin. Browser tidak meneruskan penolakannya, jadi yang terlalu besar tidak usah dikirim.
/// 4 KB disisakan untuk pembungkusnya.
const MOST: usize = (300 << 20) - 4096;
/// Berkas yang akan diunggah: browser memberi isinya, bukan letaknya di komputer ini.
pub type Handed = PickedFile;
/// Berkas pertama yang dijatuhkan ke halaman.
pub fn dropped(e: &FileDropEvent) -> Option<Handed> {
    e.files.first().cloned()
}
/// Browser tidak memberikannya di sini. Yang ditempel datang lewat halamannya, lihat clip.rs.
pub async fn copied() -> Vec<Handed> {
    Vec::new()
}
pub async fn choose_file() -> Result<Option<Handed>, String> {
    Ok(pick_files(FilePickRequest::new(false, 1).max_size(MOST as u64).filter(FileFilter::new("Tables", crate::upload::TYPES))).await.into_iter().next())
}
pub async fn choose(name: &'static str, types: &'static [&'static str]) -> Result<Option<Handed>, String> {
    Ok(pick_files(FilePickRequest::new(false, 1).max_size(most() as u64).filter(FileFilter::new(name, types.iter().copied()))).await.into_iter().next())
}
/// Berkas yang dikirim apa adanya, seperti gambar, paling besar sebanyak ini. Kiriman tamu disimpan di komputer orang lain, jadi lebih kecil.
pub fn most() -> usize {
    if crate::frame::guest() { 20 << 20 } else { 50 << 20 }
}
pub fn too_big() -> String {
    format!("This file can't be opened, or it is larger than {} MB.", most() >> 20)
}
pub fn file_name(file: &Handed) -> String {
    file.name.to_string()
}
/// Kirim isi sebuah berkas apa adanya.
pub async fn send_file<T: DeserializeOwned + Send + 'static>(path: String, file: Handed) -> Result<T, Fail> {
    if file.status != PickedStatus::Read || file.data.bytes().len() > most() {
        return Err(Fail { message: too_big(), detail: None, code: 0 });
    }
    reach("POST", path, "application/octet-stream", file.data.bytes().to_vec(), None).await
}
pub async fn upload(file: Handed) -> Result<Plan, Fail> {
    if file.status != PickedStatus::Read || file.data.bytes().len() > MOST {
        // Yang dipilih lewat jendela sistem dibaca langsung oleh mesin, jadi tidak lewat halaman ini.
        return Err(Fail { message: "This file is larger than 300 MB, which is too big to drag here. Press Choose file and pick it there.".into(), detail: Some("On Linux, the window for choosing files needs zenity or kdialog.".into()), code: 0 });
    }
    const MARK: &str = "----tilik-berkas-7c1e5a90";
    const KIND: &str = "multipart/form-data; boundary=----tilik-berkas-7c1e5a90";
    let mut all = head(MARK, &file.name).into_bytes();
    all.extend_from_slice(file.data.bytes());
    all.extend_from_slice(format!("\r\n--{MARK}--\r\n").as_bytes());
    drop(file);
    reach("POST", "/api/upload".into(), KIND, all, None).await
}
