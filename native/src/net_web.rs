//! Sambungan ke mesin Tilik dari halaman di browser, lewat `fetch`.
use crate::frame::lost;
use crate::data::{Fail, Plan, head, read};
use nsh_core::picker::{FilePickRequest, PickedFile, PickedStatus};
use nsh_core::platform::{HttpBody, HttpCache, HttpRequest};
use nsh_core::prelude::{FileDropEvent, FileFilter, fetch, pick_files};
use serde::de::DeserializeOwned;
use std::cell::{Cell, RefCell};
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::rc::Rc;
use std::task::{Poll, Waker};

thread_local! { static AT: Cell<(u16, bool)> = const { Cell::new((0, false)) }; }
/// digits: halamannya dibuka lewat 127.0.0.1. Browser menganggapnya situs lain dari localhost, jadi permintaannya harus ke alamat yang sama.
pub fn connect(port: u16, digits: bool) {
    AT.set((port, digits));
}
pub fn base() -> String {
    let (port, digits) = AT.get();
    format!("http://{}:{port}", if digits { "127.0.0.1" } else { "localhost" })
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
    let headers = vec![("X-Tilik".into(), "1".into()), ("Content-Type".into(), kind.into())];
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
            lost(false);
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
    let headers = vec![("X-Tilik".into(), "1".into())];
    let got = fetch(HttpRequest { method: "GET".into(), url: base() + &path, headers, body: HttpBody::Empty, follow_redirects: true, cache: HttpCache::Default }).await;
    // Sama seperti `reach`: halamannya memberi tahu kalau mesinnya mati, dan kalau sudah kembali.
    lost(got.is_err());
    match got {
        Ok(r) if r.ok() => Ok(r.body),
        Ok(r) => Err(read::<serde_json::Value>(r.status(), &r.body).err().unwrap_or_else(|| Fail::new("The request failed.", r.status()))),
        Err(e) => Err(Fail::new("Tilik's engine did not answer.", e)),
    }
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
pub async fn choose_file() -> Result<Option<Handed>, String> {
    Ok(pick_files(FilePickRequest::new(false, 1).max_size(MOST as u64).filter(FileFilter::new("Tables", crate::upload::TYPES))).await.into_iter().next())
}
pub async fn choose(name: &'static str, types: &'static [&'static str]) -> Result<Option<Handed>, String> {
    Ok(pick_files(FilePickRequest::new(false, 1).max_size(PLAIN as u64).filter(FileFilter::new(name, types.iter().copied()))).await.into_iter().next())
}
/// Berkas yang dikirim apa adanya, seperti gambar, paling besar 50 MB.
const PLAIN: usize = 50 << 20;
pub fn file_name(file: &Handed) -> String {
    file.name.to_string()
}
/// Kirim isi sebuah berkas apa adanya.
pub async fn send_file<T: DeserializeOwned + Send + 'static>(path: String, file: Handed) -> Result<T, Fail> {
    if file.status != PickedStatus::Read || file.data.bytes().len() > PLAIN {
        return Err(Fail { message: "This file can't be opened, or it is larger than 50 MB.".into(), detail: None, code: 0 });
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
