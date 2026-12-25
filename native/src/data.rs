//! Data dari mesin Tilik. Lewat API yang sama dengan antarmuka web, jadi keduanya selalu melihat hal yang sama.
use nsh_core::prelude::blocking;
use serde::{Deserialize, Serialize};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

static PORT: AtomicU16 = AtomicU16::new(0);
pub fn connect(port: u16) {
    PORT.store(port, Ordering::Relaxed);
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fail {
    pub message: String,
    pub detail: Option<String>,
    /// Kode jawaban mesin. 0: tidak sampai dijawab.
    pub code: u16,
}
impl Fail {
    /// Pesannya beserta rinciannya, untuk ditulis dalam satu kalimat.
    pub fn whole(&self) -> String {
        self.detail.as_ref().map_or(self.message.clone(), |d| format!("{} {d}", self.message))
    }
    fn new(message: &str, detail: impl ToString) -> Fail {
        Fail { message: message.into(), detail: Some(detail.to_string()), code: 0 }
    }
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

/// Satu permintaan ke mesin di komputer ini. Dijalankan di utas lain supaya jendelanya tidak ikut menunggu.
fn ask(method: &str, path: &str, body: Option<String>, wire: Option<&Wire>) -> Result<Vec<u8>, Fail> {
    let body = body.unwrap_or_default();
    speak(method, path, "application/json", body.len() as u64, &mut body.as_bytes(), wire)
}
fn speak(method: &str, path: &str, kind: &str, size: u64, body: &mut dyn Read, wire: Option<&Wire>) -> Result<Vec<u8>, Fail> {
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
    let (code, body) = answer(&raw).ok_or_else(|| Fail::new("Tilik's engine gave an answer that can't be read.", path))?;
    if (200..300).contains(&code) {
        return Ok(body);
    }
    let v: Value = serde_json::from_slice(&body).unwrap_or_default();
    let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    Err(Fail { message: text("message").or_else(|| text("error")).unwrap_or_else(|| format!("The request failed ({code}).")), detail: text("detail"), code })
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

async fn call<T: DeserializeOwned + Send + 'static>(method: &'static str, path: String, body: Option<Value>, wire: Option<Wire>) -> Result<T, Fail> {
    let work = blocking(move || {
        let raw = ask(method, &path, body.map(|b| b.to_string()), wire.as_ref())?;
        serde_json::from_slice(&raw).map_err(|e| Fail::new("Tilik's engine gave an answer that can't be read.", e))
    });
    work.await.unwrap_or_else(|e| Err(Fail::new("The request stopped halfway.", e)))
}
pub async fn get<T: DeserializeOwned + Send + 'static>(path: impl Into<String>) -> Result<T, Fail> {
    call("GET", path.into(), None, None).await
}
pub async fn post<T: DeserializeOwned + Send + 'static>(path: impl Into<String>, body: Value) -> Result<T, Fail> {
    call("POST", path.into(), Some(body), None).await
}
/// Kirim gambar PNG ke mesin.
pub async fn send(path: String, png: Vec<u8>) -> Result<Value, Fail> {
    let work = blocking(move || {
        let raw = speak("POST", &path, "image/png", png.len() as u64, &mut png.as_slice(), None)?;
        serde_json::from_slice(&raw).map_err(|e| Fail::new("Tilik's engine gave an answer that can't be read.", e))
    });
    work.await.unwrap_or_else(|e| Err(Fail::new("The request stopped halfway.", e)))
}
/// Permintaan yang bisa dihentikan lewat sambungannya.
pub async fn post_on<T: DeserializeOwned + Send + 'static>(wire: &Wire, path: impl Into<String>, body: Value) -> Result<T, Fail> {
    call("POST", path.into(), Some(body), Some(wire.clone())).await
}
pub async fn run_on(wire: &Wire, body: Value) -> Result<Res, Fail> {
    post_on(wire, "/api/run", body).await
}

pub async fn put(path: impl Into<String>, body: Value) -> Result<Value, Fail> {
    call("PUT", path.into(), Some(body), None).await
}
/// Ganti pengaturan. Jawabannya keadaan yang baru.
pub async fn set(body: Value) -> Result<Boot, Fail> {
    call("PUT", "/api/settings".into(), Some(body), None).await
}
pub async fn del(path: impl Into<String>) -> Result<Value, Fail> {
    call("DELETE", path.into(), None, None).await
}
/// Kirim satu berkas ke mesin. Isinya dialirkan, jadi berkas yang besar tidak dimuat ke memori jendela ini.
pub async fn upload(file: std::path::PathBuf) -> Result<Plan, Fail> {
    let work = blocking(move || {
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
        let raw = speak("POST", "/api/upload", &format!("multipart/form-data; boundary={MARK}"), all, &mut head.as_bytes().chain(open.take(size)).chain(tail.as_bytes()), None)?;
        serde_json::from_slice(&raw).map_err(|e| Fail::new("Tilik's engine gave an answer that can't be read.", e))
    });
    work.await.unwrap_or_else(|e| Err(Fail::new("The request stopped halfway.", e)))
}
/// Hasil baca sebuah berkas atau folder, sebelum disimpan sebagai tabel. Tanpa `token` berarti tidak ada yang dibaca.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Plan {
    pub token: String,
    pub file: String,
    pub sheets: Vec<Sheet>,
    /// Isi folder ini digabungkan, dan berapa berkas lagi yang ada di subfoldernya.
    pub folder: bool,
    pub deep: bool,
    pub files: i64,
    pub below: i64,
    /// Berkas dan lembar yang tidak ikut.
    pub skipped: Vec<Left>,
    pub aside: Vec<Left>,
    /// Kenapa jendela pilih berkas milik sistem tidak bisa dibuka.
    pub unable: Option<String>,
}
/// Yang tidak ikut dibaca, dan sebabnya.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Left {
    pub file: String,
    pub why: String,
}
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Sheet {
    pub name: String,
    pub rows: i64,
    /// Banyaknya berkas yang digabungkan ke lembar ini.
    pub files: i64,
    pub cols: Vec<SheetCol>,
}
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct SheetCol {
    pub name: String,
    pub kind: String,
    pub options: Vec<String>,
    pub samples: Vec<Option<String>>,
    pub note: Option<String>,
}
/// Tulisan yang aman dipasang di alamat.
pub fn escape(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
/// Alamat satu halaman antarmuka web.
pub fn address(path: &str) -> String {
    format!("http://localhost:{}{path}", PORT.load(Ordering::Relaxed))
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Boot {
    pub now: String,
    pub version: String,
    pub data_dir: String,
    pub timezone: String,
    /// Data contoh masih dibuat.
    pub preparing: bool,
    pub settings: Map<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Item {
    pub kind: String,
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub shape: Option<String>,
    pub folder_id: Option<i64>,
    /// Database asal sebuah pertanyaan, dan kapan terakhir disalin ke komputer ini.
    pub source_id: Option<i64>,
    pub copied_at: Option<String>,
    pub updated_at: Option<String>,
    pub trashed_at: Option<String>,
    pub starred: bool,
    pub seen_at: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Col {
    pub name: String,
    pub label: String,
    pub ty: String,
    pub semantic: Option<String>,
    pub role: Option<String>,
    pub bucket: Option<String>,
    pub bin_width: Option<f64>,
    pub of: Option<String>,
    pub field_id: Option<i64>,
    /// Rujukan ke kolom asalnya, seperti di pertanyaan.
    pub r: Value,
}
impl Col {
    /// Bentuk yang bisa disimpan mesin: isian yang kosong tidak ikut ditulis.
    pub fn saved(&self) -> Value {
        let mut v = serde_json::to_value(self).unwrap_or_default();
        if let Some(o) = v.as_object_mut() {
            o.retain(|_, x| !x.is_null());
        }
        v
    }
    pub fn role(&self, r: &str) -> bool {
        self.role.as_deref() == Some(r)
    }
    pub fn means(&self, s: &str) -> bool {
        self.semantic.as_deref() == Some(s)
    }
    pub fn is_num(&self) -> bool {
        self.ty == "int" || self.ty == "float"
    }
    pub fn is_time(&self) -> bool {
        self.ty == "date" || self.ty == "datetime"
    }
    /// Satuan waktu yang benar-benar berjalan. "Monday" sampai "Sunday" berputar, jadi bukan.
    pub fn unit(&self) -> Option<&str> {
        self.bucket.as_deref().filter(|b| !b.contains("_of_"))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Res {
    pub cols: Vec<Col>,
    pub rows: Vec<Vec<Value>>,
    pub versus: Option<Versus>,
    /// Barisnya lebih banyak daripada yang dikirim.
    pub truncated: bool,
    pub limit: Option<i64>,
    /// Lama kuerinya.
    pub ms: Option<f64>,
    /// Salinan dan berkas yang dibacanya.
    pub copies: Vec<Used>,
}
/// Salinan atau berkas yang dibaca sebuah hasil. `file` hanya terisi kalau asalnya berkas.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Used {
    pub card: i64,
    pub table: i64,
    pub name: String,
    pub source: Option<String>,
    pub file: Option<String>,
    pub many: bool,
    pub at: Option<String>,
}

/// Pertanyaan tersimpan yang disebut di dalam SQL, beserta kolomnya atau alasan kenapa tidak bisa dipakai.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Cited {
    pub id: i64,
    pub name: String,
    pub cols: Option<Vec<Col>>,
    pub error: Option<String>,
    pub gone: bool,
    pub copied_at: Option<String>,
}

/// Salinan hasil sebuah pertanyaan, disimpan sebagai tabel di "My files".
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Copied {
    pub card: i64,
    pub name: Option<String>,
    pub source: Option<String>,
    pub table: Option<i64>,
    pub at: Option<String>,
    pub rows: Option<i64>,
    pub error: Option<String>,
    /// Pertanyaannya sudah diubah sejak disalin.
    pub stale: bool,
    pub busy: bool,
}
/// Berkas atau folder asal sebuah tabel di "My files".
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Origin {
    pub table: i64,
    pub name: String,
    pub file: String,
    pub path: Option<String>,
    pub folder: bool,
    pub files: i64,
    /// Gabungan beberapa unggahan, jadi tidak bisa dibaca ulang dari satu berkas.
    pub many: bool,
    pub at: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
    pub busy: bool,
}

/// Masa yang jadi pembanding.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Versus {
    pub how: String,
    pub n: i64,
    pub unit: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub open: bool,
    pub partial: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Card {
    pub id: Option<i64>,
    pub name: String,
    pub description: Option<String>,
    pub ask: Value,
    pub viz: Value,
    pub trashed: bool,
    pub cols: Vec<Col>,
    pub folder_id: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Tile {
    pub id: i64,
    pub kind: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub opts: Value,
    #[serde(skip)]
    pub tab: Option<String>,
    /// Pengenal kotak selama halamannya terbuka. Kotak yang baru ditambahkan belum punya nomor.
    #[serde(skip)]
    pub k: u32,
    pub card_id: Option<i64>,
    pub card: Option<Card>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Board {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub folder_id: Option<i64>,
    pub params: Vec<Value>,
    /// Diisi dari kotaknya setelah dibaca.
    #[serde(skip)]
    pub tabs: Vec<crate::tabs::Tab>,
    pub tiles: Vec<Tile>,
}

pub async fn run(body: Value) -> Result<Res, Fail> {
    let mut body = body;
    body["keep"] = json!(true);
    post("/api/run", body).await
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Source {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub status: String,
    pub engine: String,
    pub error: Option<String>,
    pub version: Option<String>,
    pub synced_at: Option<String>,
    pub spec: Value,
    pub has_password: bool,
    pub tables: i64,
    pub suggested: Vec<i64>,
}
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Schema {
    pub source: Source,
    pub tables: Vec<Table>,
    pub copies: Vec<Copied>,
}
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Table {
    pub id: i64,
    pub name: String,
    pub hidden: bool,
    pub label: String,
    pub db_id: i64,
    pub schema: Option<String>,
    pub description: Option<String>,
    pub kind: String,
    pub row_count: Option<i64>,
    pub fields: Vec<Field>,
}
impl Table {
    /// Ada kata yang dicari di nama atau keterangannya.
    pub fn has(&self, q: &str) -> bool {
        let q = q.trim().to_lowercase();
        q.is_empty() || format!("{} {} {} {}", self.label, self.name, self.schema.as_deref().unwrap_or_default(), self.description.as_deref().unwrap_or_default()).to_lowercase().contains(&q)
    }
    /// Skema yang perlu disebut. `public` di PostgreSQL adalah tempat bawaan.
    pub fn place(&self) -> Option<&str> {
        self.schema.as_deref().filter(|s| !s.is_empty() && *s != "public")
    }
}
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Field {
    pub id: i64,
    pub name: String,
    pub label: String,
    pub description: Option<String>,
    pub ty: String,
    pub db_type: String,
    pub semantic: Option<String>,
    pub fk_field: Option<i64>,
    pub coerce: Option<String>,
    pub hidden: bool,
    pub stats: Option<Stats>,
}
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Stats {
    pub sampled: f64,
    pub distinct: f64,
    pub nulls: f64,
    pub min: Value,
    pub max: Value,
    pub avg: Option<f64>,
}

/// Hasil yang diingat dari pembukaan sebelumnya, dan kapan itu dihitung.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Last {
    pub res: Res,
    pub at: String,
}
pub async fn last(items: Vec<Value>) -> Vec<Option<Last>> {
    post("/api/last", json!({ "items": items })).await.unwrap_or_default()
}

/// Isi filter dashboard, menurut nama filternya.
pub type Picked = std::collections::BTreeMap<String, Value>;
pub fn filled(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::String(s) => !s.is_empty(),
        Value::Object(o) => o.get("op").is_some(),
        _ => true,
    }
}
/// Permintaan untuk satu kartu, lengkap dengan saringan dashboard yang berlaku untuknya.
/// Yang kedua: nama filter yang tidak berpengaruh ke kartu ini.
pub fn asked(t: &Tile, params: &[Value], picked: &Picked) -> (Value, Vec<String>) {
    let Some(card) = &t.card else { return (Value::Null, Vec::new()) };
    let (mut filters, mut vars, mut unit, mut missed) = (Vec::new(), Map::new(), None, Vec::new());
    let groups = card.ask["query"]["groups"].as_array();
    let running = groups.into_iter().flatten().any(|g| g["bucket"].as_str().is_some_and(|b| !b.contains("_of_")));
    for p in params {
        let id = p["id"].as_str().unwrap_or_default();
        let Some(v) = picked.get(id).filter(|v| filled(v)) else { continue };
        if p["type"] == "unit" {
            if running {
                unit = Some(v.clone());
            }
            continue;
        }
        let map = &t.opts["maps"][id];
        if !map["col"].is_null() {
            filters.push(json!({ "col": map["col"], "op": v["op"], "args": v["args"] }));
        } else if let Some(name) = map["var"].as_str() {
            let args = v["args"].as_array().cloned().unwrap_or_default();
            match card.ask["native"]["vars"][name]["type"].as_str() {
                Some("field") => _ = vars.insert(name.into(), v.clone()),
                Some(_) if args.first().is_some_and(|a| !a.is_object() && !a.is_array()) => _ = vars.insert(name.into(), if args.len() == 1 { args[0].clone() } else { args.into() }),
                _ => {}
            }
        } else {
            missed.push(p["name"].as_str().unwrap_or_default().to_string());
        }
    }
    let mut body = json!({ "ask": card.ask, "filters": filters, "vars": vars });
    if let Some(u) = unit {
        body["unit"] = u;
    }
    (body, missed)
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

    #[test]
    fn dashboard_filters_reach_only_the_cards_they_are_linked_to() {
        let params = [json!({ "id": "city", "name": "City", "type": "text" }), json!({ "id": "step", "name": "Step", "type": "unit" })];
        let mut t = Tile { opts: json!({ "maps": { "city": { "col": { "field": 3 } } } }), card: Some(Card { ask: json!({ "query": { "groups": [{ "bucket": "month" }] } }), ..Card::default() }), ..Tile::default() };
        let mut picked = Picked::from([("city".into(), json!({ "op": "=", "args": ["Bali"] })), ("step".into(), json!("week"))]);
        let (body, missed) = asked(&t, &params, &picked);
        assert_eq!((&body["filters"], &body["unit"], missed.len()), (&json!([{ "col": { "field": 3 }, "op": "=", "args": ["Bali"] }]), &json!("week"), 0));
        t.opts = json!({});
        let (body, missed) = asked(&t, &params, &picked);
        assert_eq!((&body["filters"], missed), (&json!([]), vec!["City".to_string()]));
        picked.insert("city".into(), Value::Null);
        assert!(asked(&t, &params, &picked).1.is_empty());
    }
}
