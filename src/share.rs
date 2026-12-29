//! Dashboard dan presentasi yang dibagikan lewat tautan di jaringan yang sama. Pintunya terpisah dari `api`: hanya terbuka selama ada yang
//! dibagikan, dan hanya mengenal isi tautannya. Dashboard hanya bisa dilihat. Presentasi bisa disunting orang yang sudah disetujui, lihat
//! guests.rs. Penerimanya mengirim nomor kartu dan isi filter, lalu kuerinya disusun di sini dari isi yang tersimpan. Jadi mereka tidak
//! pernah mengirim SQL atau nama kolom, dan tidak pernah menerimanya.
use crate::api;
use crate::app::{Answer, App, Extra, Goal, Target};
use crate::bind::{self, Like, Links, Picked, Reach};
use crate::guests::{self, Guests, Visitor};
use crate::live::Word;
use crate::query::Ask;
use crate::store::{Board, Card, Store};
use crate::types::{Fail, OutCol, Res};
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Extension, Path as UrlPath, Query, Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OnceCell, OwnedSemaphorePermit, Semaphore, oneshot};

/// Ikut terhapus bersama isinya, karena nomornya bisa dipakai lagi.
pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS share(
  board_id INTEGER NOT NULL REFERENCES board(id) ON DELETE CASCADE, home TEXT NOT NULL, token TEXT NOT NULL UNIQUE,
  at TEXT NOT NULL DEFAULT (datetime('now')), PRIMARY KEY(board_id, home));
CREATE TABLE IF NOT EXISTS share_deck(
  deck_id INTEGER NOT NULL REFERENCES deck(id) ON DELETE CASCADE, home TEXT NOT NULL, token TEXT NOT NULL UNIQUE,
  at TEXT NOT NULL DEFAULT (datetime('now')), peeks INTEGER NOT NULL DEFAULT 0,
  exports INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(deck_id, home));
";
/// Catatan komputer ini, di folder bawaan.
const FILE: &str = "share.json";
const PORT: u16 = 7400;
/// Sambungan yang dilayani sekaligus. Yang berikutnya menunggu, supaya orang di jaringan tidak bisa menghabiskan jatah berkas terbuka Tilik.
const CROWD: usize = 120;
/// Kueri tamu yang berjalan bersamaan, dan berapa lama jawabannya dipakai bersama.
const TURNS: usize = 4;
const WARM: Duration = Duration::from_secs(20);
/// Hasil yang diingat sekaligus.
const KEPT: usize = 40;

/// Folder datanya bisa saja dibuka dari komputer lain. Di sana tautan dari komputer ini tidak berlaku, jadi tidak ada pintu yang terbuka
/// tanpa diminta. Portnya diingat supaya tautan yang sudah dikirim tetap bisa dibuka setelah Tilik dinyalakan ulang.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Here {
    id: String,
    port: Option<u16>,
}
impl Here {
    fn read(home: &Path) -> Here {
        std::fs::read_to_string(home.join(FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
    fn write(&self, home: &Path) -> Res<()> {
        Ok(std::fs::write(home.join(FILE), json!(self).to_string())?)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Board,
    Deck,
}
impl Kind {
    /// Tabel isinya, tabel tautannya, dan sebutannya.
    fn names(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Kind::Board => ("board", "share", "The dashboard"),
            Kind::Deck => ("deck", "share_deck", "The presentation"),
        }
    }
}
#[derive(Clone)]
pub struct Link {
    pub kind: Kind,
    pub id: i64,
    pub name: String,
    pub token: String,
    pub at: String,
    /// Orang yang masuk lewat tautan presentasi ini boleh memasang peek yang tersimpan.
    pub peeks: bool,
    /// Mereka boleh mengekspornya jadi PowerPoint atau PDF. Bawaannya tidak.
    pub exports: bool,
}
/// Folder di tempat sampah, beserta semua folder di dalamnya.
const GONE: &str = "WITH RECURSIVE gone(id) AS (SELECT id FROM folder WHERE trashed_at IS NOT NULL UNION SELECT f.id FROM folder f JOIN gone g ON f.parent_id = g.id)";
impl Store {
    /// Tautan yang berlaku. Selama isinya di tempat sampah, tautannya tidak.
    fn links(&self, home: &str) -> Res<Vec<Link>> {
        let c = self.conn();
        let mut all = Vec::new();
        for kind in [Kind::Board, Kind::Deck] {
            let (item, table, _) = kind.names();
            let mut st = c.prepare(&format!(
                "{GONE} SELECT s.{item}_id, b.name, s.token, s.at, {} FROM {table} s JOIN {item} b ON b.id = s.{item}_id
                 WHERE s.home = ?1 AND b.trashed_at IS NULL AND (b.folder_id IS NULL OR b.folder_id NOT IN (SELECT id FROM gone)) ORDER BY b.name",
                if kind == Kind::Deck { "s.peeks, s.exports" } else { "0, 0" },
            ))?;
            for l in st.query_map([home], |r| Ok(Link { kind, id: r.get(0)?, name: r.get(1)?, token: r.get(2)?, at: r.get(3)?, peeks: r.get(4)?, exports: r.get(5)? }))? {
                all.push(l?);
            }
        }
        Ok(all)
    }
    fn link_add(&self, kind: Kind, id: i64, home: &str, token: &str) -> Res<()> {
        let (c, (item, table, name)) = (self.conn(), kind.names());
        c.query_row(&format!("SELECT id FROM {item} WHERE id = ?1"), [id], |_| Ok(())).optional()?.ok_or_else(|| Fail::not_found(name))?;
        let new = c.execute(&format!("INSERT OR IGNORE INTO {table}({item}_id, home, token) VALUES(?1, ?2, ?3)"), params![id, home, token])? > 0;
        if new && kind == Kind::Deck {
            c.execute("UPDATE share_deck SET peeks = 1 WHERE token = ?1", [token])?;
        }
        Ok(())
    }
    fn link_peeks(&self, deck: i64, home: &str, on: bool) -> Res<()> {
        let n = self.conn().execute("UPDATE share_deck SET peeks = ?3 WHERE deck_id = ?1 AND home = ?2", params![deck, home, on])?;
        if n == 0 { Err(Fail::not_found("The link")) } else { Ok(()) }
    }
    fn link_exports(&self, deck: i64, home: &str, on: bool) -> Res<()> {
        let n = self.conn().execute("UPDATE share_deck SET exports = ?3 WHERE deck_id = ?1 AND home = ?2", params![deck, home, on])?;
        if n == 0 { Err(Fail::not_found("The link")) } else { Ok(()) }
    }
    /// Peek yang bisa dipasang tamu, tanpa keterangan tentang asal datanya. only: hanya yang satu ini.
    fn open_peeks(&self, only: Option<i64>) -> Res<Vec<Value>> {
        let c = self.conn();
        let mut st = c.prepare(&format!(
            "{GONE} SELECT id, name, description, COALESCE(json_extract(viz, '$.type'), 'table') FROM card
             WHERE trashed_at IS NULL AND (folder_id IS NULL OR folder_id NOT IN (SELECT id FROM gone)) AND (?1 IS NULL OR id = ?1) ORDER BY name COLLATE NOCASE",
        ))?;
        let all = st.query_map([only], |r| Ok(json!({ "kind": "card", "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "description": r.get::<_, Option<String>>(2)?, "shape": r.get::<_, String>(3)? })))?;
        Ok(all.collect::<Result<_, _>>()?)
    }
    fn link_drop(&self, kind: Kind, id: i64, home: &str) -> Res<()> {
        let (item, table, _) = kind.names();
        self.conn().execute(&format!("DELETE FROM {table} WHERE {item}_id = ?1 AND home = ?2"), params![id, home])?;
        Ok(())
    }
}

type Kept = Arc<OnceCell<(Instant, Res<Bytes>)>>;
/// Pintu untuk tamu. Isi `door` ada selama pintunya terbuka, dan membuangnya menutup pintu itu.
pub struct Hub {
    door: tokio::sync::Mutex<Option<(u16, oneshot::Sender<()>)>>,
    turns: Semaphore,
    warm: Mutex<HashMap<String, Kept>>,
    /// Orang yang ikut menyunting presentasi.
    pub guests: Guests,
    /// Gambar dari tamu dibuka satu per satu.
    pub drawing: tokio::sync::Mutex<()>,
    /// Ekspor tamu yang sedang dibuat, dan siapa saja yang memintanya.
    pub exports: Arc<Semaphore>,
    pub making: Mutex<HashSet<u64>>,
}
impl Default for Hub {
    fn default() -> Hub {
        Hub { door: Default::default(), turns: Semaphore::new(TURNS), warm: Mutex::default(), guests: Guests::default(), drawing: Default::default(), exports: Arc::new(Semaphore::new(guests::EXPORTS)), making: Mutex::default() }
    }
}
impl Hub {
    /// Beberapa orang yang membuka dashboard yang sama cukup dijawab dari satu kueri.
    async fn once(&self, key: String, make: impl Future<Output = Res<Value>>) -> Res<Bytes> {
        let mine = {
            let mut all = self.warm.lock().unwrap_or_else(|e| e.into_inner());
            all.retain(|_, k| match k.get() {
                Some((at, out)) => at.elapsed() < if out.is_ok() { WARM } else { WARM / 10 },
                // Masih dihitung, selama ada yang menunggunya.
                None => Arc::strong_count(k) > 1,
            });
            if all.len() >= KEPT {
                all.clear();
            }
            all.entry(key).or_default().clone()
        };
        let work = async {
            let _turn = self.turns.acquire().await;
            let out = make.await.map(|v| Bytes::from(v.to_string()));
            (Instant::now(), out)
        };
        mine.get_or_init(|| work).await.1.clone()
    }
}

impl App {
    fn links(&self) -> Res<Vec<Link>> {
        self.store.links(&Here::read(&self.place.home).id)
    }
    /// Yang sedang dibagikan, untuk pemiliknya.
    pub async fn shares(&self) -> Res<Value> {
        let base = self.share.door.lock().await.as_ref().map(|d| d.0).and_then(|p| Some(format!("http://{}:{p}", address()?)));
        let links = self.links()?.into_iter().map(|l| json!({ "kind": l.kind, "id": l.id, "name": l.name, "path": format!("/s/{}", l.token), "at": l.at, "peeks": l.peeks, "exports": l.exports })).collect::<Vec<_>>();
        Ok(json!({ "base": base, "links": links, "guests": self.guests() }))
    }
    pub async fn share_on(self: &Arc<App>, kind: Kind, id: i64) -> Res<()> {
        let mut here = Here::read(&self.place.home);
        if here.id.is_empty() {
            here.id = crate::door::random()?;
            here.write(&self.place.home)?;
        }
        // 32 huruf sudah tidak mungkin ditebak, dan alamatnya tetap muat di satu baris.
        self.store.link_add(kind, id, &here.id, &crate::door::random()?[..32])?;
        if let Err(e) = self.tend().await {
            self.store.link_drop(kind, id, &here.id)?;
            return Err(e);
        }
        Ok(())
    }
    /// Boleh tidaknya tamu sebuah presentasi memasang peek. Halaman mereka langsung diberi tahu.
    pub fn share_peeks(&self, deck: i64, on: bool) -> Res<()> {
        self.store.link_peeks(deck, &Here::read(&self.place.home).id, on)?;
        self.deck_ring(deck);
        Ok(())
    }
    pub fn peeks_shared(&self, deck: i64) -> bool {
        self.links().is_ok_and(|all| all.iter().any(|l| l.kind == Kind::Deck && l.id == deck && l.peeks))
    }
    /// Boleh tidaknya tamu sebuah presentasi mengekspornya.
    pub fn share_exports(&self, deck: i64, on: bool) -> Res<()> {
        self.store.link_exports(deck, &Here::read(&self.place.home).id, on)?;
        self.deck_ring(deck);
        Ok(())
    }
    pub fn exports_shared(&self, deck: i64) -> bool {
        self.links().is_ok_and(|all| all.iter().any(|l| l.kind == Kind::Deck && l.id == deck && l.exports))
    }
    /// Peek ini boleh dipasang tamu di presentasi yang tautannya membolehkan.
    pub fn peek_open(&self, card: i64) -> bool {
        self.store.open_peeks(Some(card)).is_ok_and(|l| !l.is_empty())
    }
    pub async fn share_off(self: &Arc<App>, kind: Kind, id: i64) -> Res<()> {
        self.store.link_drop(kind, id, &Here::read(&self.place.home).id)?;
        if kind == Kind::Deck {
            self.guests_drop(id);
        }
        self.tend().await
    }
    /// Sesuaikan pintunya setelah Tilik menyala, atau setelah dashboardnya dibuang atau dikembalikan.
    pub async fn share_check(self: &Arc<App>) {
        if let Err(e) = self.tend().await {
            eprintln!("  Shared links can't be opened: {e}");
        }
    }
    /// Buka pintunya kalau ada yang dibagikan, dan tutup kalau tidak ada lagi.
    async fn tend(self: &Arc<App>) -> Res<()> {
        let mut door = self.share.door.lock().await;
        if self.links()?.is_empty() {
            *door = None;
        } else if door.is_none() {
            let mut here = Here::read(&self.place.home);
            let l = listen(here.port).await.map_err(|e| Fail::with("Tilik can't share on this network.", e))?;
            let port = l.local_addr()?.port();
            // Port yang sedang dipakai program lain tidak dilupakan, karena tautan yang sudah dikirim menyebutnya.
            if here.port.is_none() {
                here.port = Some(port);
                here.write(&self.place.home)?;
            }
            let (stop, stopped) = oneshot::channel::<()>();
            let app = self.clone();
            tokio::spawn(async move {
                let run = axum::serve(Few(l, Arc::new(Semaphore::new(CROWD))), router(app)).with_graceful_shutdown(async { _ = stopped.await });
                if let Err(e) = run.await {
                    eprintln!("  Shared links can't be opened anymore: {e}");
                }
            });
            *door = Some((port, stop));
        }
        Ok(())
    }
}

async fn listen(before: Option<u16>) -> io::Result<TcpListener> {
    let at = |p: u16| TcpListener::bind((Ipv4Addr::UNSPECIFIED, p));
    if let Some(p) = before {
        // Pintu yang baru saja ditutup butuh sesaat untuk melepas portnya.
        for _ in 0..20 {
            if let Ok(l) = at(p).await {
                return Ok(l);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
    for p in PORT..PORT + 20 {
        if let Ok(l) = at(p).await {
            return Ok(l);
        }
    }
    at(0).await
}
/// Alamat komputer ini di jaringannya. Tidak ada yang dikirim: membuka soket UDP hanya menanyakan jalan mana yang akan dipakai.
/// Alamat di internet dicoba dulu, lalu alamat yang biasa ada di jaringan tanpa internet.
fn address() -> Option<Ipv4Addr> {
    [[1, 1, 1, 1], [192, 168, 1, 1], [192, 168, 0, 1], [10, 0, 0, 1], [172, 16, 0, 1], [169, 254, 1, 1]].into_iter().find_map(|to| {
        let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        s.connect((Ipv4Addr::from(to), 9)).ok()?;
        match s.local_addr().ok()?.ip() {
            IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
            _ => None,
        }
    })
}

/// Pintu yang jumlah sambungannya dibatasi. Sambungan yang ditutup memberi tempat untuk yang berikutnya.
struct Few(TcpListener, Arc<Semaphore>);
struct Seat(TcpStream, #[allow(dead_code)] Option<OwnedSemaphorePermit>);
impl axum::serve::Listener for Few {
    type Io = Seat;
    type Addr = SocketAddr;
    async fn accept(&mut self) -> (Seat, SocketAddr) {
        let seat = self.1.clone().acquire_owned().await.ok();
        let (io, from) = axum::serve::Listener::accept(&mut self.0).await;
        (Seat(io, seat), from)
    }
    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.0.local_addr()
    }
}
impl AsyncRead for Seat {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_read(cx, buf)
    }
}
impl AsyncWrite for Seat {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}

// Yang bisa diminta tamu

pub fn router(app: Arc<App>) -> Router {
    let boards = Router::new()
        .route("/api/board", get(board))
        .route("/api/card", post(card))
        .route("/api/choices", post(choices))
        .route_layer(from_fn(looking));
    let decks = Router::new()
        // Slide yang disalin bisa membawa banyak isi.
        .route("/api/deck", get(deck).post(deck_edit).layer(DefaultBodyLimit::max(2 << 20)))
        .route("/api/deck/run", post(deck_run))
        .route("/api/library", get(peeks))
        .route("/api/cards/{id}", get(deck_card))
        .route("/api/deck/choices", post(deck_choices))
        .route("/api/pictures", post(picture_add).layer(DefaultBodyLimit::max(20 << 20)))
        .route("/api/pictures/{id}", get(picture))
        .route("/api/fonts/{id}", get(font))
        // Batas kirimannya diperiksa sendiri, setelah gilirannya tiba.
        .route("/api/deck/export", post(deck_export))
        .route_layer(from_fn(editing));
    Router::new()
        .route("/api/boot", get(boot))
        .route("/api/join", post(join))
        .merge(boards)
        .merge(decks)
        // Yang di atas ini butuh tautan yang berlaku, termasuk yang ditambahkan nanti.
        .route_layer(from_fn_with_state(app.clone(), invited))
        .fallback(page)
        .layer(DefaultBodyLimit::max(64 << 10))
        .layer(from_fn(sealed))
        .with_state(app)
}

type Ax = State<Arc<App>>;
/// Dashboard yang boleh dilihat pemegang tautan ini.
#[derive(Clone, Copy)]
struct Guest(i64);
/// Yang datang lewat sebuah tautan. Untuk presentasi, orangnya dikenali dari kuncinya sendiri.
#[derive(Clone)]
struct Came(Link, Option<Visitor>);

fn closed() -> Fail {
    Fail { status: 401, ..Fail::new("This link no longer works.") }
}
async fn invited(State(a): Ax, mut req: Request, next: Next) -> Response {
    let sent = req.headers().get("x-tilik").and_then(|v| v.to_str().ok());
    // Gambar dimuat browser dari alamatnya saja, jadi kuncinya ikut di sana.
    let picture = *req.method() == Method::GET && req.uri().path().starts_with("/api/pictures/");
    let written = req.uri().query().filter(|_| picture).and_then(|q| q.strip_prefix("key="));
    let (token, key) = {
        let all = sent.or(written).unwrap_or_default();
        let (t, k) = all.split_once('.').unwrap_or((all, ""));
        (t.to_string(), k.to_string())
    };
    let find = || a.links().ok()?.into_iter().find(|l| l.token == token);
    let Some(l) = find() else { return closed().into_response() };
    let who = a.guest(l.id, &key).filter(|_| l.kind == Kind::Deck);
    let inside = who.as_ref().is_some_and(|v| v.state == guests::State::In);
    req.extensions_mut().insert(Came(l.clone(), who));
    let r = next.run(req).await;
    // Tautannya bisa saja dimatikan, atau orangnya dikeluarkan, selama kuerinya berjalan.
    if find().is_none() {
        return closed().into_response();
    }
    if inside && a.guest(l.id, &key).is_none_or(|v| v.state != guests::State::In) { outside().into_response() } else { r }
}
async fn looking(Extension(Came(l, _)): Extension<Came>, mut req: Request, next: Next) -> Response {
    if l.kind != Kind::Board {
        return StatusCode::NOT_FOUND.into_response();
    }
    req.extensions_mut().insert(Guest(l.id));
    next.run(req).await
}
fn outside() -> Fail {
    Fail { status: 403, ..Fail::new("The person who shared these slides hasn't let you in.") }
}
/// Hanya untuk yang sudah disetujui.
async fn editing(Extension(Came(l, who)): Extension<Came>, mut req: Request, next: Next) -> Response {
    if l.kind != Kind::Deck {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(v) = who.filter(|v| v.state == guests::State::In) else { return outside().into_response() };
    req.extensions_mut().insert(v);
    next.run(req).await
}
/// Halamannya sama dengan halaman Tilik sendiri, dan tidak berisi data.
async fn page(headers: axum::http::HeaderMap, req: Request) -> Response {
    let path = req.uri().path();
    let known = path.starts_with("/s/") || !path.starts_with("/api/") && path.contains('.');
    if known { api::asset(headers, req).await } else { StatusCode::NOT_FOUND.into_response() }
}
async fn sealed(req: Request, next: Next) -> Response {
    let mut r = next.run(req).await;
    api::seal(&mut r);
    // Sambungan yang menganggur tidak menghabiskan tempat untuk orang lain.
    r.headers_mut().insert(header::CONNECTION, HeaderValue::from_static("close"));
    r
}

/// Dashboard seperti yang dilihat tamu, dan bahan untuk menjawab permintaannya.
struct Shown {
    /// Filternya, seperti yang tersimpan.
    params: Vec<Value>,
    cards: HashMap<i64, (Card, Value)>,
    view: Value,
    /// Berubah kalau yang dilihat tamu berubah.
    rev: String,
}
/// Yang dibutuhkan halamannya dari sebuah pertanyaan: hitungannya apa saja.
pub fn gist(ask: &Ask) -> Value {
    match ask {
        Ask::Query(q) => json!({ "query": { "aggs": q.aggs.iter().map(|a| json!({ "fn": a.func })).collect::<Vec<_>>() } }),
        Ask::Native(_) => json!({ "native": {} }),
    }
}
/// Filter seperti yang dilihat tamu. Kolomnya disebut dengan urutan filternya, bukan nomornya.
pub fn filters(a: &App, params: &[Value]) -> Vec<Value> {
    let meta = a.store.meta();
    params.iter().enumerate().map(|(i, p)| {
        let mut v = json!({});
        for k in ["id", "name", "type", "default", "by"] {
            if !p[k].is_null() {
                v[k] = p[k].clone();
            }
        }
        if let Some((_, f)) = p["field"].as_i64().and_then(|f| meta.field(f)) {
            v["field"] = json!({ "id": i, "label": f.label, "ty": f.ty, "semantic": f.semantic, "coerce": f.coerce, "stats": f.stats.as_ref().map(|s| json!({ "distinct": s.distinct })) });
        }
        v
    }).collect()
}
fn shown(a: &App, id: i64) -> Res<Shown> {
    let b: Board = a.store.board(id)?;
    let params: Vec<Value> = b.params.as_array().cloned().unwrap_or_default();
    let mut cards = HashMap::new();
    let mut tiles = Vec::new();
    for t in b.tiles {
        let mut opts = json!({});
        for k in ["text", "tab", "title"] {
            if !t.opts[k].is_null() {
                opts[k] = t.opts[k].clone();
            }
        }
        let mut v = json!({ "id": t.id, "kind": t.kind, "x": t.x, "y": t.y, "w": t.w, "h": t.h });
        if let Some(c) = t.card_id {
            let c = a.store.card(c)?;
            let ask = json!(c.ask);
            // Hanya apakah filternya berpengaruh. Kolomnya sendiri tidak disebut.
            for p in &params {
                if let Some(r) = bind::reach(&ask, &t.opts["maps"], p) {
                    opts["maps"][bind::text(p, "id")] = json!(!matches!(r, Reach::Idle));
                }
            }
            v["card"] = json!({ "name": c.name, "description": c.description, "viz": c.viz, "ask": gist(&c.ask), "trashed": c.trashed_at.is_some() });
            cards.insert(t.id, (c, t.opts));
        }
        v["opts"] = opts;
        tiles.push(v);
    }
    let mut view = json!({ "name": b.name, "description": b.description, "params": filters(a, &params), "tiles": tiles });
    let sum = ring::digest::digest(&ring::digest::SHA256, view.to_string().as_bytes());
    let rev: String = sum.as_ref()[..8].iter().map(|b| format!("{b:02x}")).collect();
    view["rev"] = json!(rev);
    Ok(Shown { params, cards, view, rev })
}
impl Shown {
    /// Halaman tamunya masih memakai susunan yang lama, jadi harus dimuat ulang.
    fn check(&self, rev: &str) -> Res<()> {
        if self.rev == rev { Ok(()) } else { Err(Fail { status: 409, ..Fail::new("This dashboard was changed.") }) }
    }
    /// Isi filter dari tamu, dibatasi ke filter yang ada dan ke bagian yang memang dimiliki sebuah filter.
    fn pure(&self, picked: &Picked) -> Picked {
        const UNITS: [&str; 5] = ["day", "week", "month", "quarter", "year"];
        self.params.iter().filter_map(|p| {
            let (id, v) = (bind::text(p, "id"), picked.get(bind::text(p, "id"))?);
            let clean = if p["type"] == "unit" {
                json!(v.as_str().filter(|u| UNITS.contains(u))?)
            } else {
                json!({ "op": v["op"].as_str()?, "args": v["args"].as_array().filter(|l| l.len() <= 1000)? })
            };
            Some((id.to_string(), clean))
        }).collect()
    }
}
/// Pesan dari database bisa menyebut tabel, SQL, atau alamat servernya, jadi tamu hanya mendapat pesan umum.
pub fn vague(e: Fail) -> Fail {
    match e.status {
        422 => Fail { detail: None, ..e },
        _ => Fail::new("Try again later, or tell the person who shared this link."),
    }
}

async fn boot(State(a): Ax, Extension(Came(l, who)): Extension<Came>) -> Json<Value> {
    let s = |k: &str, d: &str| a.store.setting(k).unwrap_or_else(|| d.to_string());
    let mut v = json!({
        "name": l.name, "version": env!("CARGO_PKG_VERSION"), "timezone": a.tz().name(), "now": a.now().format("%Y-%m-%dT%H:%M:%S").to_string(),
        "settings": { "theme": "system", "week_start": s("week_start", "monday"), "currency": s("currency", "Rp"), "number_style": s("number_style", "en") },
    });
    if l.kind == Kind::Deck {
        v["joined"] = json!(match who.map(|v| v.state) {
            None => "no",
            Some(guests::State::Asking) => "asking",
            Some(guests::State::In) => "in",
            Some(guests::State::Out) => "refused",
        });
    }
    Json(v)
}
async fn board(State(a): Ax, Extension(g): Extension<Guest>) -> Result<Json<Value>, Fail> {
    Ok(Json(shown(&a, g.0).map_err(vague)?.view))
}

#[derive(Deserialize)]
struct CardIn {
    rev: String,
    tile: i64,
    #[serde(default)]
    picked: Picked,
}
async fn card(State(a): Ax, Extension(g): Extension<Guest>, Json(x): Json<CardIn>) -> Result<Response, Fail> {
    let b = shown(&a, g.0).map_err(vague)?;
    b.check(&x.rev)?;
    let (c, opts) = b.cards.get(&x.tile).filter(|(c, _)| c.trashed_at.is_none()).ok_or_else(|| Fail::not_found("The card"))?;
    let (body, _) = bind::asked(&json!(c.ask), &c.viz, &opts["maps"], &b.params, &b.pure(&x.picked));
    Ok(api::json_text(answer(&a, c, &body).await?))
}
/// Jalankan permintaan yang sudah disusun di sini, dan jawab dengan yang boleh dilihat tamu.
async fn answer(a: &App, c: &Card, body: &Value) -> Result<Bytes, Fail> {
    let extra: Extra = serde_json::from_value(body.clone()).map_err(|_| Fail::new("This filter can't be used."))?;
    let goal: Option<Goal> = serde_json::from_value(body["goal"].clone()).unwrap_or_default();
    let run = async {
        let aim = async {
            match &goal {
                Some(g) => Some(a.target(g).await),
                None => None,
            }
        };
        let (out, goal) = tokio::join!(a.run(&c.ask, &extra), aim);
        Ok(json!(public(Answer { goal, ..out.map_err(vague)? }, &c.viz)))
    };
    let key = format!("{}{}{}", a.key(&c.ask, &extra), json!(goal), c.viz);
    a.share.once(key, run).await
}
/// Hasil tanpa keterangan tentang asalnya, dan tanpa isi kolom yang disembunyikan di tabelnya.
fn public(mut x: Answer, viz: &Value) -> Answer {
    let hide: Vec<&str> = viz["hide"].as_array().filter(|_| viz["type"].as_str().is_none_or(|t| t == "table")).into_iter().flatten().filter_map(Value::as_str).collect();
    for (i, c) in x.rows.cols.iter_mut().enumerate() {
        *c = OutCol { field_id: None, r: None, ..c.clone() };
        // Kolomnya sendiri tetap ada, karena urutannya dipakai untuk mengenali hitungannya.
        if hide.contains(&c.name.as_str()) {
            c.label.clear();
            x.rows.rows.iter_mut().for_each(|r| r[i] = Value::Null);
        }
    }
    x.copies.clear();
    x.goal = x.goal.map(|t| Target { cols: vec![], error: t.error.map(|_| "Its number can't be read right now.".into()), ..t });
    x
}

#[derive(Deserialize)]
struct ChoicesIn {
    rev: String,
    /// Urutan filternya di dashboard.
    param: usize,
    #[serde(default)]
    q: String,
    #[serde(default)]
    picked: Picked,
    /// Hanya periksa apakah nilai-nilai ini masih ada.
    #[serde(default)]
    only: Vec<Value>,
}
/// Pilihan isi sebuah filter. Yang bisa dibaca hanya kolom yang dipilih pemiliknya untuk filter itu.
async fn choices(State(a): Ax, Extension(g): Extension<Guest>, Json(x): Json<ChoicesIn>) -> Result<Response, Fail> {
    let b = shown(&a, g.0).map_err(vague)?;
    b.check(&x.rev)?;
    let p = b.params.get(x.param).filter(|p| p["type"] == "text").ok_or_else(|| Fail::not_found("The filter"))?;
    let field = p["field"].as_i64().ok_or_else(|| Fail::not_found("The filter"))?;
    let links = |f: i64| {
        let meta = a.store.meta();
        let db = meta.field(f)?.0.db_id;
        let mut all: Vec<_> = meta.tables.values().filter(|t| t.db_id == db).map(|t| (t.id, t.fields.iter().map(|f| (f.id, f.fk_field)).collect())).collect();
        all.sort_by_key(|t: &(i64, Vec<_>)| t.0);
        Some(Links::new(all))
    };
    let mut like = Like::default();
    b.cards.values().for_each(|(c, opts)| like.add(&json!(c.ask), &opts["maps"]));
    let from = bind::narrow(p, &b.params, &b.pure(&x.picked), links, &like).unwrap_or(Value::Null);
    listed(&a, field, from, x.only, &x.q).await
}
async fn listed(a: &App, field: i64, from: Value, only: Vec<Value>, q: &str) -> Result<Response, Fail> {
    let only: Vec<Value> = only.into_iter().filter(|v| !v.is_array() && !v.is_object()).take(1000).collect();
    let q: String = q.chars().take(200).collect();
    let key = json!(["choices", field, from, only, q, a.tz().name()]).to_string();
    let run = async { api::choices(a, field, from, only, &q).await.map_err(vague) };
    Ok(api::json_text(a.share.once(key, run).await?))
}

// Presentasi

#[derive(Deserialize)]
struct JoinIn {
    name: String,
}
/// Minta ikut menyunting. Kuncinya baru berlaku setelah pemiliknya setuju.
async fn join(State(a): Ax, Extension(Came(l, _)): Extension<Came>, Json(x): Json<JoinIn>) -> Result<Json<Value>, Fail> {
    if l.kind != Kind::Deck {
        return Err(Fail::not_found("The presentation"));
    }
    Ok(Json(json!({ "key": a.guest_ask(l.id, &x.name)? })))
}
async fn deck(State(a): Ax, Extension(v): Extension<Visitor>) -> Result<Json<Value>, Fail> {
    Ok(Json(a.deck_for_guest(v.deck, &v)?))
}
async fn deck_edit(State(a): Ax, Extension(v): Extension<Visitor>, Json(w): Json<Word>) -> Result<Json<Value>, Fail> {
    Ok(Json(a.deck_say(v.deck, w, Some(&v)).await?))
}
/// Peek yang bisa dipasang, kalau pemiliknya mengizinkan.
async fn peeks(State(a): Ax, Extension(v): Extension<Visitor>) -> Result<Json<Value>, Fail> {
    if !a.peeks_shared(v.deck) {
        return Err(Fail::not_found("The list of peeks"));
    }
    Ok(Json(json!(a.store.open_peeks(None)?)))
}
async fn deck_card(State(a): Ax, Extension(v): Extension<Visitor>, UrlPath(id): UrlPath<i64>) -> Result<Json<Value>, Fail> {
    Ok(Json(guests::card_view(&a.deck_card(v.deck, id)?)))
}
#[derive(Deserialize)]
struct DeckRunIn {
    card: i64,
    #[serde(default)]
    picked: Picked,
}
#[derive(Deserialize)]
struct DeckChoicesIn {
    /// Urutan filternya di presentasi.
    param: usize,
    #[serde(default)]
    q: String,
}
/// Pilihan isi sebuah filter presentasi. Yang bisa dibaca hanya kolom yang dipilih pemiliknya untuk filter itu, selama tamunya boleh menggantinya.
async fn deck_choices(State(a): Ax, Extension(v): Extension<Visitor>, Json(x): Json<DeckChoicesIn>) -> Result<Response, Fail> {
    let d = a.store.deck(v.deck)?.body;
    let field = Some(&d["params"][x.param]).filter(|p| a.peeks_shared(v.deck) && p["type"] == "text").and_then(|p| p["field"].as_i64()).ok_or_else(|| Fail::not_found("The filter"))?;
    listed(&a, field, Value::Null, Vec::new(), &x.q).await
}
/// Hasil satu kartu dengan filter sebuah slide. Filternya harus benar-benar dipakai di presentasi ini, kecuali tamunya boleh menggantinya.
async fn deck_run(State(a): Ax, Extension(v): Extension<Visitor>, Json(x): Json<DeckRunIn>) -> Result<Response, Fail> {
    let c = a.deck_card(v.deck, x.card)?;
    let d = a.store.deck(v.deck)?.body;
    // Yang baru disalin tamu ke slide lain belum tentu sudah sampai ke sini, jadi cukup filternya dipakai di salah satu slide.
    let used = |s: &Value| serde_json::from_value::<Picked>(s["picked"].clone()).unwrap_or_default() == x.picked;
    let may = || a.peeks_shared(v.deck) && guests::fair(&json!(x.picked), &guests::filter_ids(&d));
    if c.trashed_at.is_some() || !x.picked.is_empty() && !d["slides"].as_array().is_some_and(|l| l.iter().any(used)) && !may() {
        return Err(Fail::not_found("The card"));
    }
    let params = d["params"].as_array().cloned().unwrap_or_default();
    // Jenis grafiknya bisa diganti di slide, jadi target dari peek lain dibaca apa pun jenis asalnya.
    let mut viz = c.viz.clone();
    if let Some(m) = viz.as_object_mut() {
        m.shift_remove("type");
    }
    let (body, _) = bind::asked(&json!(c.ask), &viz, &d["maps"][x.card.to_string()], &params, &x.picked);
    let out = answer(&a, &c, &body).await?;
    a.guest_saw(&v, x.card, std::str::from_utf8(&out).unwrap_or_default());
    Ok(api::json_text(out))
}
async fn picture(State(a): Ax, Extension(v): Extension<Visitor>, UrlPath(id): UrlPath<i64>) -> Result<Response, Fail> {
    if !v.pics.contains(&id) {
        a.deck_uses(v.deck, "pic", id)?;
    }
    api::picture_of(&a, id)
}
#[derive(Deserialize)]
struct PictureIn {
    #[serde(default)]
    name: String,
}
async fn picture_add(State(a): Ax, Extension(v): Extension<Visitor>, Query(q): Query<PictureIn>, body: Bytes) -> Result<Json<Value>, Fail> {
    Ok(Json(a.guest_picture(&v, q.name, body).await?))
}
async fn font(State(a): Ax, Extension(v): Extension<Visitor>, UrlPath(id): UrlPath<i64>) -> Result<Response, Fail> {
    a.deck_uses(v.deck, "face", id)?;
    api::font_of(&a, id)
}
/// Presentasi jadi berkas untuk disimpan di komputer tamunya.
async fn deck_export(State(a): Ax, Extension(v): Extension<Visitor>, body: Body) -> Result<Response, Fail> {
    let (name, data) = a.guest_export(v, body).await?;
    let kind = if name.ends_with(".pdf") { "application/pdf" } else { "application/vnd.openxmlformats-officedocument.presentationml.presentation" };
    let name: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    Ok(([(header::CONTENT_TYPE, kind.to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename*=UTF-8''{name}"))], data).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drivers::ConnSpec;
    use crate::last::Last;
    use crate::query::sql::Dialect;
    use crate::store::Tile;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Kirim satu permintaan ke pintu tamu. 0: pintunya tertutup.
    async fn ask(port: u16, line: &str, token: &str, body: Value) -> (u16, Value) {
        let Ok(mut s) = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await else { return (0, Value::Null) };
        let body = if body.is_null() { String::new() } else { body.to_string() };
        // Pintu yang sedang ditutup bisa memutus sambungannya tanpa menjawab, dan itu sama dengan tidak ada yang menjawab.
        let sent = s.write_all(format!("{line} HTTP/1.1\r\nHost: 192.168.1.5:{port}\r\nX-Tilik: {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).await;
        let mut got = String::new();
        if sent.is_err() || s.read_to_string(&mut got).await.is_err() || got.is_empty() {
            return (0, Value::Null);
        }
        let (head, body) = got.split_once("\r\n\r\n").unwrap();
        assert!(head.to_lowercase().contains("content-security-policy") && head.to_lowercase().contains("connection: close"), "{head}");
        (head.split(' ').nth(1).unwrap().parse().unwrap(), serde_json::from_str(body).unwrap_or_default())
    }
    /// Pesanan di dua kota, dan dashboard yang menampilkannya.
    async fn shop(name: &str) -> (Arc<App>, i64, impl Fn(&str) -> i64) {
        let dir = std::env::temp_dir().join(format!("tilik-share-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("shop.sqlite");
        rusqlite::Connection::open(&file).unwrap().execute_batch(
            "CREATE TABLE city(id INTEGER PRIMARY KEY, city TEXT, area TEXT); INSERT INTO city VALUES(1, 'Bandung', 'West'), (2, 'Solo', 'Middle');
             CREATE TABLE sale(id INTEGER PRIMARY KEY, city_id INTEGER REFERENCES city(id), amount INTEGER, buyer TEXT);
             INSERT INTO sale VALUES(1, 1, 10, 'Hidden Ana'), (2, 2, 5, 'Hidden Budi'), (3, 1, 7, 'Hidden Cici');",
        ).unwrap();
        // Tiap tes punya portnya sendiri, supaya tidak berebut saat berjalan bersamaan.
        let free = std::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap().local_addr().unwrap().port();
        Here { id: String::new(), port: Some(free) }.write(&dir).unwrap();
        let app = Arc::new(App::new(Store::memory().unwrap(), Last::none(), dir));
        let db = app.store.add_source("Shop", Dialect::Sqlite, &ConnSpec { path: Some(file.to_string_lossy().into_owned()), ..Default::default() }, "user").unwrap();
        app.sync(db).await.unwrap();
        let meta = app.store.meta();
        let field = move |n: &str| {
            let (t, f) = n.split_once('.').unwrap();
            meta.tables.values().find(|x| x.name == t).unwrap().fields.iter().find(|x| x.name == f).unwrap().id
        };
        (app, db, field)
    }
    fn save(app: &App, name: &str, ask: Value, viz: Value) -> i64 {
        app.store.save_card(&serde_json::from_value(json!({ "name": name, "ask": ask, "viz": viz })).unwrap()).unwrap()
    }
    fn tile(card: i64, y: i64, maps: Value) -> Tile {
        serde_json::from_value(json!({ "card_id": card, "x": 0, "y": y, "w": 12, "h": 4, "opts": { "maps": maps, "jump": { "board": 77 } } })).unwrap()
    }
    fn make(app: &App, params: Value, tiles: Vec<Tile>) -> i64 {
        app.store.save_board(&Board { tiles, ..serde_json::from_value(json!({ "name": "Sales", "params": params })).unwrap() }).unwrap()
    }
    async fn link(app: &Arc<App>, board: i64) -> (u16, String) {
        app.share_on(Kind::Board, board).await.unwrap();
        let port = app.share.door.lock().await.as_ref().unwrap().0;
        (port, app.links().unwrap().into_iter().find(|l| l.id == board).unwrap().token)
    }

    #[tokio::test]
    async fn a_link_shows_one_dashboard_and_nothing_else() {
        let (app, db, f) = shop("one").await;
        let city = json!({ "field": f("city.city"), "via": f("sale.city_id") });
        let sums = save(&app, "Sum", json!({ "query": { "db": db, "source": { "table": app.store.meta().field(f("sale.id")).unwrap().0.id }, "aggs": [{ "fn": "sum", "col": { "field": f("sale.amount") } }], "groups": [{ "col": city }] } }), json!({ "type": "bar" }));
        let rows = save(&app, "Rows", json!({ "native": { "db": db, "sql": "SELECT buyer, amount FROM sale JOIN city ON city.id = city_id WHERE {{place}}", "vars": { "place": { "type": "field", "field": f("city.city") } } } }), json!({ "type": "table", "hide": ["buyer"] }));
        let bad = save(&app, "Broken", json!({ "native": { "db": db, "sql": "SELECT * FROM nowhere" } }), json!({}));
        let asks = save(&app, "Asks", json!({ "native": { "db": db, "sql": "SELECT {{n}} AS n", "vars": { "n": { "type": "number", "label": "Size" } } } }), json!({}));
        let params = json!([{ "id": "city", "name": "City", "type": "text", "field": f("city.city"), "by": ["area"] }, { "id": "area", "name": "Area", "type": "text", "field": f("city.area") }, { "id": "when", "name": "Time", "type": "date" }]);
        let id = make(&app, params, vec![tile(sums, 0, json!({ "city": { "col": city } })), tile(rows, 4, json!({ "city": { "var": "place" } })), tile(bad, 8, json!({})), tile(asks, 12, json!({}))]);
        let other = make(&app, json!([]), vec![tile(sums, 0, json!({}))]);
        assert!(app.share.door.lock().await.is_none());
        let (port, token) = link(&app, id).await;

        // Tanpa tautan yang benar tidak ada jawaban, juga dengan kunci milik Tilik sendiri.
        for t in ["", "0", &token[1..], app.door.key()] {
            assert_eq!(ask(port, "GET /api/board", t, Value::Null).await.0, 401);
        }
        // Yang lain tidak ada di pintu ini.
        for line in ["GET /api/sources".into(), "GET /api/library".into(), "POST /api/run".into(), "GET /api/shares".into(), format!("GET /api/boards/{other}"), "GET /api/settings".into(), "GET /".into(), "GET /dashboard/1".into()] {
            assert_eq!(ask(port, &line, &token, Value::Null).await.0, 404, "{line}");
        }
        assert_eq!(ask(port, "GET /api/boot", &token, Value::Null).await.1["name"], "Sales");
        let (code, b) = ask(port, "GET /api/board", &token, Value::Null).await;
        assert_eq!((code, b["tiles"].as_array().unwrap().len()), (200, 4));
        let told = b.to_string();
        for secret in ["SELECT", "nowhere", "sale", "jump", "\"db\"", "\"source\"", "via"] {
            assert!(!told.contains(secret), "{secret} in {told}");
        }
        assert_eq!((&b["tiles"][0]["opts"]["maps"], &b["tiles"][2]["opts"]["maps"], &b["params"][1]["field"]["id"]), (&json!({ "city": true }), &Value::Null, &json!(1)));

        let get = async |i: usize, picked: Value| ask(port, "POST /api/card", &token, json!({ "rev": b["rev"], "tile": b["tiles"][i]["id"], "picked": picked })).await;
        let solo = json!({ "city": { "op": "=", "args": ["Solo"] } });
        assert_eq!(get(0, json!({})).await.1["rows"].as_array().unwrap().len(), 2);
        let (_, r) = get(0, solo.clone()).await;
        assert_eq!((&r["rows"], &r["cols"][0]["r"], &r["cols"][0]["field_id"]), (&json!([["Solo", 5]]), &Value::Null, &Value::Null));
        // Kolom yang disembunyikan di tabelnya tidak ikut terkirim.
        let (_, r) = get(1, solo).await;
        assert_eq!((&r["rows"], &r["cols"][0]["label"]), (&json!([[null, 5]]), &json!("")));
        // Yang bukan isi sebuah filter dibuang: rumus, kolom, dan filter yang tidak ada di dashboard ini.
        let (_, r) = get(0, json!({ "city": { "op": "=", "args": ["Solo"], "expr": "1 = 1", "col": { "field": f("sale.buyer") } }, "x": { "op": "=", "args": [1] } })).await;
        assert_eq!(r["rows"], json!([["Solo", 5]]));
        assert_eq!(get(0, json!({ "city": { "op": "1 = 1 OR", "args": ["Solo"] } })).await.0, 400);
        // Pesan galatnya tidak menyebut isi databasenya. Yang perlu diisi tetap diberitahukan.
        let (code, e) = get(2, json!({})).await;
        assert!(code == 400 && e["detail"].is_null() && !e.to_string().contains("nowhere"), "{e}");
        assert_eq!(get(3, json!({})).await.1["error"], "Enter a value for \"Size\" first.");
        assert_eq!(ask(port, "POST /api/card", &token, json!({ "rev": b["rev"], "tile": 999 })).await.0, 404);

        let pick = async |more: Value| {
            let mut v = json!({ "rev": b["rev"], "param": 0 });
            v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            ask(port, "POST /api/choices", &token, v).await
        };
        assert_eq!(pick(json!({})).await.1, json!({ "more": false, "values": ["Bandung", "Solo"] }));
        assert_eq!(pick(json!({ "q": "ban" })).await.1["values"], json!(["Bandung"]));
        assert_eq!(pick(json!({ "only": ["Solo", "Gone"] })).await.1["values"], json!(["Solo"]));
        // Disempitkan filter lain, dan tidak dengan filter yang tidak dipilih pemiliknya.
        assert_eq!(pick(json!({ "picked": { "area": { "op": "=", "args": ["Middle"] } } })).await.1["values"], json!(["Solo"]));
        assert_eq!(pick(json!({ "param": 1, "picked": { "city": { "op": "=", "args": ["Solo"] } } })).await.1["values"], json!(["Middle", "West"]));
        assert_eq!((pick(json!({ "param": 2 })).await.0, pick(json!({ "param": 9 })).await.0), (404, 404));

        // Setelah dashboardnya diubah, halaman yang lama harus dimuat ulang.
        let mut now = app.store.board(id).unwrap();
        now.tiles.truncate(1);
        app.store.save_board(&now).unwrap();
        assert_eq!(get(0, json!({})).await.0, 409);
        let _ = std::fs::remove_dir_all(&app.dir);
    }

    #[tokio::test]
    async fn turning_a_link_off_works_at_once() {
        let (app, _, _) = shop("off").await;
        let (a, b) = (make(&app, json!([]), vec![]), make(&app, json!([]), vec![]));
        let ((port, one), (_, two)) = (link(&app, a).await, link(&app, b).await);
        let code = async |t: &str| ask(port, "GET /api/board", t, Value::Null).await.0;
        assert_eq!((code(&one).await, code(&two).await), (200, 200));
        // Dibagikan lagi: tautannya tetap sama.
        assert_eq!(link(&app, a).await.1, one);
        app.share_off(Kind::Board, a).await.unwrap();
        assert_eq!((code(&one).await, code(&two).await), (401, 200));
        assert_ne!(link(&app, a).await.1, one);
        app.share_off(Kind::Board, a).await.unwrap();

        // Di tempat sampah tautannya tidak berlaku, dan pintunya tertutup karena tidak ada lagi yang dibagikan.
        app.store.trash("board", b, true).unwrap();
        assert_eq!(code(&two).await, 401);
        app.share_check().await;
        for _ in 0..50 {
            if code(&two).await == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!((code(&two).await, app.share.door.lock().await.is_none()), (0, true));
        app.store.trash("board", b, false).unwrap();
        app.share_check().await;
        // Portnya diingat, jadi tautan yang sudah dikirim berlaku lagi.
        assert_eq!(code(&two).await, 200);
        app.share_off(Kind::Board, b).await.unwrap();
        let (again, two) = link(&app, b).await;
        assert_eq!((again, code(&two).await), (port, 200));
        let folder = app.store.save_folder(0, "Old", None).unwrap();
        app.store.move_item("board", b, Some(folder)).unwrap();
        app.store.trash("folder", folder, true).unwrap();
        assert_eq!(code(&two).await, 401);

        // Nomor yang dipakai lagi tidak mewarisi tautannya.
        app.store.trash("board", b, true).unwrap();
        app.store.purge("board", b).unwrap();
        assert_eq!(make(&app, json!([]), vec![]), b);
        assert!(app.links().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&app.dir);
    }

    #[tokio::test]
    async fn people_edit_slides_only_after_the_owner_lets_them_in() {
        let (app, db, f) = shop("deck").await;
        let rows = |sql: &str| json!({ "native": { "db": db, "sql": sql, "vars": { "place": { "type": "field", "field": f("city.city") } } } });
        let sale = save(&app, "Sale", rows("SELECT city, amount FROM sale JOIN city ON city.id = city_id WHERE {{place}}"), json!({ "type": "table" }));
        let other = save(&app, "Other", rows("SELECT buyer FROM sale"), json!({}));
        let solo = json!({ "city": { "op": "=", "args": ["Solo"] } });
        let body = json!({
            "maps": { sale.to_string(): { "city": { "var": "place" } } }, "params": [{ "id": "city", "name": "City", "type": "text", "field": f("city.city") }],
            "slides": [{ "id": "e1", "kind": "Empty", "back": "bg", "picked": solo, "els": [{ "id": "e2", "t": "chart", "x": 1.0, "y": 1.0, "w": 90.0, "h": 90.0, "card": sale }, { "id": "e3", "t": "text", "x": 1.0, "y": 1.0, "w": 90.0, "h": 90.0, "runs": ["Hi"] }] }],
        });
        let id = app.store.add_deck(&serde_json::from_value(json!({ "name": "Rapat", "body": body })).unwrap()).unwrap();
        app.share_on(Kind::Deck, id).await.unwrap();
        assert!(app.peeks_shared(id));
        app.share_peeks(id, false).unwrap();
        let (port, token) = (app.share.door.lock().await.as_ref().unwrap().0, app.links().unwrap()[0].token.clone());
        let read = async |line: &str, key: &str| ask(port, line, key, Value::Null).await;

        // Tautannya sendiri baru cukup untuk minta masuk.
        assert_eq!((&read("GET /api/boot", &token).await.1["joined"], read("GET /api/deck", &token).await.0), (&json!("no"), 403));
        assert_eq!(ask(port, "POST /api/join", &token, json!({ "name": "  " })).await.0, 400);
        let key = async |name: &str| format!("{token}.{}", ask(port, "POST /api/join", &token, json!({ "name": name })).await.1["key"].as_str().unwrap());
        let (rina, budi) = (key(" Rina  A ").await, key("Budi").await);
        assert_eq!((&read("GET /api/boot", &rina).await.1["joined"], read("GET /api/deck", &rina).await.0), (&json!("asking"), 403));
        let all = app.guests();
        assert_eq!((&all[0]["name"], &all[0]["asking"], all.len()), (&json!("Rina A"), &json!(true), 2));
        app.guest_let(all[0]["id"].as_u64().unwrap(), true).unwrap();
        assert_eq!((read("GET /api/deck", &rina).await.0, read("GET /api/deck", &budi).await.0), (200, 403));

        // Isinya, tanpa asal datanya.
        let d = read("GET /api/deck", &rina).await.1;
        for secret in ["SELECT", "maps", "params", "buyer", "\"db\"", "folder_id"] {
            assert!(!d.to_string().contains(secret), "{secret} in {d}");
        }
        assert_eq!((read(&format!("GET /api/cards/{sale}"), &rina).await.0, read(&format!("GET /api/cards/{other}"), &rina).await.0, read("GET /api/pictures/1", &rina).await.0), (200, 404, 404));
        let run = async |body: Value| ask(port, "POST /api/deck/run", &rina, body).await;
        assert_eq!(run(json!({ "card": sale, "picked": solo })).await.1["rows"], json!([["Solo", 5]]));
        assert_eq!((run(json!({ "card": other })).await.0, run(json!({ "card": sale, "picked": { "city": { "op": "=", "args": ["Bandung"] } } })).await.0), (404, 404));
        assert_eq!((read("GET /api/board", &rina).await.0, ask(port, "POST /api/card", &rina, json!({ "tile": 1 })).await.0, read("GET /api/library", &rina).await.0), (404, 404, 404));

        // Suntingannya berlaku, dan yang bukan haknya dilewati.
        let say = async |key: &str, page: &str, n: u64, ops: Value| ask(port, "POST /api/deck", key, json!({ "run": d["run"], "page": page, "since": d["rev"], "n": n, "ops": ops })).await;
        let page = d["page"].as_str().unwrap();
        let set = |id: &str, to: Value| json!({ "do": "set", "on": "e1", "id": id, "to": to });
        assert_eq!(say(&rina, page, 1, json!([set("e3", json!({ "runs": ["Halo"] })), set("e2", json!({ "card": other })), { "do": "set", "to": { "name": "X", "maps": {} } }])).await.0, 200);
        let now = app.store.deck(id).unwrap();
        assert_eq!((&now.body["slides"][0]["els"][1]["runs"], &now.body["slides"][0]["els"][0]["card"], now.name.as_str()), (&json!(["Halo"]), &json!(sale), "Rapat"));
        assert_eq!((say(&rina, "abcdefgh", 2, json!([])).await.0, say(&budi, page, 2, json!([])).await.0), (403, 403));
        assert_eq!(say(&rina, page, 3, json!([set("e3", json!({ "x": "far" }))])).await.0, 400);

        // Warna yang lebih dulu dicatat berlaku untuk semua halaman, dan tamu hanya tahu warna untuk isi data yang sudah dilihatnya.
        let dye = |key: &str, slot: usize| json!({ "card": sale, "by": "city", "key": key, "slot": slot });
        let dyed = async |colors: Value| ask(port, "POST /api/deck", &rina, json!({ "run": d["run"], "page": page, "since": d["rev"], "n": 0, "colors": colors })).await.1["colors"].clone();
        let when = app.store.deck(id).unwrap().updated_at;
        app.store.dye_deck(id, serde_json::from_value(json!([dye("string:Bandung", 0), dye("string:Solo", 0), { "card": other, "by": "", "key": "x", "slot": 1 }])).unwrap()).unwrap();
        assert_eq!(dyed(json!([dye("string:Solo", 4), dye("string:Bandung", 5), dye("string:Medan", 6)])).await, json!({ sale.to_string(): { "city": { "string:Solo": 1 } } }));
        let had = app.store.deck(id).unwrap();
        assert_eq!((&had.body["colors"], had.updated_at), (&json!({ sale.to_string(): { "city": { "string:Bandung": 0, "string:Solo": 1 } } }), when));
        assert!(!read("GET /api/deck", &rina).await.1.to_string().contains("Bandung"));

        // Peek lain baru bisa dipasang setelah pemiliknya mengizinkan. Halamannya langsung tahu, dan asal datanya tetap tidak disebut.
        assert_eq!(d["peeks"], json!(false));
        app.share_peeks(id, true).unwrap();
        assert_eq!(say(&rina, page, 10, json!([])).await.1["peeks"], json!(true));
        let gone = save(&app, "Gone", rows("SELECT 1"), json!({}));
        app.store.trash("card", gone, true).unwrap();
        let list = read("GET /api/library", &rina).await.1;
        assert_eq!(list, json!([{ "kind": "card", "id": other, "name": "Other", "description": null, "shape": "table" }, { "kind": "card", "id": sale, "name": "Sale", "description": null, "shape": "table" }]));
        assert_eq!(read("GET /api/library", &budi).await.0, 403);
        let (code, card) = read(&format!("GET /api/cards/{other}"), &rina).await;
        assert!(code == 200 && !card.to_string().contains("SELECT"), "{card}");
        assert_eq!((run(json!({ "card": other })).await.0, run(json!({ "card": gone })).await.0, read(&format!("GET /api/cards/{gone}"), &rina).await.0), (200, 404, 404));
        let add = |id: &str, card: i64| json!({ "do": "add", "on": "e1", "what": { "id": id, "t": "chart", "x": 1.0, "y": 1.0, "w": 90.0, "h": 90.0, "card": card }, "after": null });
        let cards = || app.store.deck(id).unwrap().body["slides"][0]["els"].as_array().unwrap().iter().filter_map(|e| e["card"].as_i64()).collect::<Vec<_>>();
        say(&rina, page, 11, json!([add("g1", other), add("g2", gone)])).await;
        assert!(cards().contains(&other) && !cards().contains(&gone));
        // Yang sudah dipasang tetap ada setelah izinnya dicabut.
        let late = save(&app, "Late", rows("SELECT 1"), json!({}));
        app.share_peeks(id, false).unwrap();
        say(&rina, page, 12, json!([add("g3", late)])).await;
        assert!(cards().contains(&other) && !cards().contains(&late));
        assert_eq!((run(json!({ "card": other })).await.0, run(json!({ "card": late })).await.0, read("GET /api/library", &rina).await.0), (200, 404, 404));

        // Filter yang sudah ada bisa diganti selama peeknya dibagikan, dan pilihannya bisa dibaca tanpa menyebut kolomnya.
        let bandung = json!({ "city": { "op": "=", "args": ["Bandung"] } });
        let slide = |to: Value| json!([{ "do": "set", "on": "", "id": "e1", "to": to }]);
        let wish = async || ask(port, "POST /api/deck/choices", &rina, json!({ "param": 0, "q": "" })).await;
        let picked = || app.store.deck(id).unwrap().body["slides"][0]["picked"].clone();
        assert_eq!((wish().await.0, say(&rina, page, 20, slide(json!({ "picked": bandung }))).await.0, picked()), (404, 200, solo.clone()));
        app.share_peeks(id, true).unwrap();
        let shown = say(&rina, page, 21, json!([])).await.1["filters"].clone();
        assert_eq!((&shown[0]["name"], &shown[0]["on"], &shown[0]["field"]["id"]), (&json!("City"), &json!([sale]), &json!(0)));
        assert_eq!(read("GET /api/deck", &rina).await.1["filters"], shown);
        assert_eq!(wish().await.1["values"], json!(["Bandung", "Solo"]));
        assert_eq!(ask(port, "POST /api/deck/choices", &rina, json!({ "param": 1, "q": "" })).await.0, 404);
        assert_eq!(run(json!({ "card": sale, "picked": bandung })).await.1["rows"].as_array().unwrap().len(), 2);
        assert_eq!(run(json!({ "card": sale, "picked": { "buyer": { "op": "=", "args": ["x"] } } })).await.0, 404);
        say(&rina, page, 22, slide(json!({ "picked": bandung }))).await;
        assert_eq!(picked(), bandung);
        app.share_peeks(id, false).unwrap();
        assert_eq!(say(&rina, page, 23, json!([])).await.1["filters"], json!([]));

        // Gambar dari komputernya sendiri selalu bisa ditambahkan, tapi gambar lain tidak bisa dibaca atau dipasang.
        let svg = |w: u32| format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="20"><rect width="9" height="9" fill="#f00"/></svg>"##);
        let mine = app.store.save_picture(&crate::decks::picture("Payroll", svg(30).as_bytes()).unwrap()).unwrap()["id"].clone();
        let send = async |key: &str, data: String| {
            let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap();
            s.write_all(format!("POST /api/pictures?name=logo.svg HTTP/1.1\r\nHost: 192.168.1.5:{port}\r\nX-Tilik: {key}\r\nContent-Length: {}\r\n\r\n{data}", data.len()).as_bytes()).await.unwrap();
            let mut got = String::new();
            s.read_to_string(&mut got).await.unwrap();
            let (head, body) = got.split_once("\r\n\r\n").unwrap();
            (head.split(' ').nth(1).unwrap().parse::<u16>().unwrap(), serde_json::from_str::<Value>(body).unwrap_or_default())
        };
        let (code, own) = send(&rina, svg(40)).await;
        assert_eq!((code, send(&budi, svg(40)).await.0, send(&rina, "hello".into()).await.0), (200, 403, 400));
        assert_eq!((read("GET /api/pictures", &rina).await.0, read(&format!("GET /api/pictures/{mine}"), &rina).await.0), (405, 404));
        let hang = |n: &str, pic: &Value| json!([{ "do": "add", "on": "e1", "what": { "id": n, "t": "pic", "x": 1.0, "y": 1.0, "w": 40.0, "h": 20.0, "pic": pic }, "after": null }]);
        say(&rina, page, 24, hang("p1", &own["id"])).await;
        say(&rina, page, 25, hang("p2", &mine)).await;
        let pics: Vec<Value> = app.store.deck(id).unwrap().body["slides"][0]["els"].as_array().unwrap().iter().map(|e| e["pic"].clone()).filter(|p| !p.is_null()).collect();
        assert_eq!(pics, [own["id"].clone()]);

        // Dikeluarkan selagi menunggu kabar: jawabannya langsung datang. Setelah tautannya mati, kuncinya tidak berlaku lagi.
        let rev = say(&rina, page, 13, json!([])).await.1["rev"].clone();
        let wait = async |key: &str| ask(port, "POST /api/deck", key, json!({ "run": d["run"], "page": page, "since": rev, "crowd": 99, "wait": true })).await.0;
        let put = |on: bool| app.guest_let(all[0]["id"].as_u64().unwrap(), on).unwrap();
        wait(&rina).await;
        let now = say(&rina, page, 4, json!([])).await.1;
        let (code, _) = tokio::join!(tokio::time::timeout(Duration::from_secs(5), ask(port, "POST /api/deck", &rina, json!({ "run": d["run"], "page": page, "since": rev, "crowd": now["crowd"], "dyed": now["dyed"], "wait": true }))), async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            put(false);
        });
        assert_eq!((code.unwrap().0, &read("GET /api/boot", &rina).await.1["joined"]), (403, &json!("refused")));
        put(true);
        app.share_off(Kind::Deck, id).await.unwrap();
        assert!(app.guests().is_empty());
        app.share_on(Kind::Deck, id).await.unwrap();
        let (port, token) = (app.share.door.lock().await.as_ref().unwrap().0, app.links().unwrap()[0].token.clone());
        assert_eq!(ask(port, "GET /api/deck", &format!("{token}.{}", rina.split_once('.').unwrap().1), Value::Null).await.0, 403);
        let _ = std::fs::remove_dir_all(&app.dir);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn people_export_slides_only_while_the_owner_allows_it() {
        let (app, _, _) = shop("export").await;
        let svg = |w: u32| format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="20"><rect width="9" height="9" fill="#f00"/></svg>"##);
        let pic = |name: &str, w: u32| app.store.save_picture(&crate::decks::picture(name, svg(w).as_bytes()).unwrap()).unwrap()["id"].as_i64().unwrap();
        let face = |data: &[u8]| app.store.save_font(&crate::fonts::typeface("a.ttf", data).unwrap()).unwrap()["face"].as_i64().unwrap();
        let (logo, payroll) = (pic("Logo", 30), pic("Payroll", 50));
        let (sora, secret) = (face(include_bytes!("../assets/fonts/sora.ttf")), face(include_bytes!("../assets/fonts/newsreader.ttf")));
        let body = json!({ "look": { "font": { "face": sora } }, "slides": [{ "id": "e1", "kind": "Empty", "back": "bg", "els": [{ "id": "e2", "t": "pic", "x": 1.0, "y": 1.0, "w": 90.0, "h": 90.0, "pic": logo }] }] });
        let id = app.store.add_deck(&serde_json::from_value(json!({ "name": "Rapat", "body": body })).unwrap()).unwrap();
        app.share_on(Kind::Deck, id).await.unwrap();
        // Izin yang satu tidak ikut membuka yang lain.
        assert!(app.peeks_shared(id) && !app.exports_shared(id));
        let (port, token) = (app.share.door.lock().await.as_ref().unwrap().0, app.links().unwrap()[0].token.clone());
        let key = async |name: &str| format!("{token}.{}", ask(port, "POST /api/join", &token, json!({ "name": name })).await.1["key"].as_str().unwrap());
        let (rina, budi) = (key("Rina").await, key("Budi").await);
        let who = app.guests()[0]["id"].as_u64().unwrap();
        app.guest_let(who, true).unwrap();

        // Kepala jawabannya dan isinya.
        let get = async |key: &str, ask: &Value| {
            let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap();
            let ask = ask.to_string();
            s.write_all(format!("POST /api/deck/export HTTP/1.1\r\nHost: 192.168.1.5:{port}\r\nX-Tilik: {key}\r\nContent-Length: {}\r\n\r\n{ask}", ask.len()).as_bytes()).await.unwrap();
            let mut got = Vec::new();
            s.read_to_end(&mut got).await.unwrap();
            let cut = got.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
            let head = String::from_utf8(got[..cut].to_vec()).unwrap();
            (head.split(' ').nth(1).unwrap().parse::<u16>().unwrap(), head.to_lowercase(), got[cut + 4..].to_vec())
        };
        let ppt = |pic: i64, face: i64| json!({ "name": "Rapat é", "form": "pptx", "look": { "head": crate::fonts::family(face), "body": "Arial" }, "kinds": [{ "name": "Empty" }], "slides": [{ "items": [{ "t": "pic", "id": pic, "w": 90, "h": 90 }] }] });
        let pdf = |pic: i64, face: i64| json!({ "name": "Rapat", "form": "pdf", "sheets": [{ "ops": [{ "k": "image", "id": pic, "x": 0, "y": 0, "w": 90, "h": 90 }, { "k": "text", "s": "Halo", "z": 20, "font": crate::fonts::family(face), "c": "#000000" }] }] });
        let code = async |key: &str, ask: Value| get(key, &ask).await.0;

        assert_eq!((code(&rina, ppt(logo, sora)).await, ask(port, "GET /api/deck", &rina, Value::Null).await.1["exports"].clone()), (403, json!(false)));
        app.share_exports(id, true).unwrap();
        assert_eq!(ask(port, "GET /api/deck", &rina, Value::Null).await.1["exports"], json!(true));
        let before = std::fs::read_dir(&app.dir).unwrap().count();
        let (status, head, file) = get(&rina, &ppt(logo, sora)).await;
        assert!(status == 200 && head.contains("attachment; filename*=utf-8''rapat_%c3%a9_") && head.contains(".pptx") && file.starts_with(b"PK"), "{head}");
        let (status, head, file) = get(&rina, &pdf(logo, sora)).await;
        assert!(status == 200 && head.contains("application/pdf") && head.contains("cache-control: no-store") && file.starts_with(b"%PDF-"), "{head}");
        // Tidak ada yang tertinggal di komputer pemiliknya.
        assert_eq!((std::fs::read_dir(&app.dir).unwrap().count(), app.saved.lock().unwrap().len()), (before, 0));

        // Gambar dan huruf lain di komputer ini tidak ikut, dan yang ditolak tidak menyebut apa pun tentangnya.
        for bad in [ppt(payroll, sora), ppt(logo, secret), ppt(999, sora), pdf(payroll, sora), pdf(logo, secret)] {
            let (status, _, said) = get(&rina, &bad).await;
            assert!(status == 409 && !String::from_utf8_lossy(&said).contains("Payroll"), "{bad}");
        }
        let (status, _, said) = get(&rina, &json!({ "slides": "x" })).await;
        assert_eq!((status, serde_json::from_slice::<Value>(&said).unwrap()), (400, json!({ "error": "These slides can't be exported.", "detail": null })));
        assert_eq!(code(&rina, json!({ "form": "pdf", "sheets": vec![json!({}); crate::slides::PARTS + 1] })).await, 400);

        // Yang belum disetujui, yang dikeluarkan, dan yang hanya memegang tautannya.
        for k in [&budi, &token, &format!("{token}.{}", "0".repeat(64)), &"x".to_string()] {
            assert!([401, 403].contains(&code(k, ppt(logo, sora)).await));
        }
        assert_eq!(ask(port, "GET /api/deck/export", &rina, Value::Null).await.0, 405);

        // Satu orang satu, dan yang dicabut selagi menunggu gilirannya tidak mendapat berkasnya.
        let busy = app.share.exports.clone().acquire_many_owned(guests::EXPORTS as u32).await.unwrap();
        let wish = ppt(logo, sora);
        let (first, _) = tokio::join!(get(&rina, &wish), async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            assert_eq!(code(&rina, wish.clone()).await, 400);
            app.share_exports(id, false).unwrap();
            drop(busy);
        });
        assert_eq!((first.0, app.share.making.lock().unwrap().len()), (403, 0));
        app.share_exports(id, true).unwrap();
        assert_eq!(code(&rina, wish.clone()).await, 200);
        app.guest_let(who, false).unwrap();
        assert_eq!(code(&rina, wish.clone()).await, 403);
        app.guest_let(who, true).unwrap();
        // Tautan yang baru mulai dari mati lagi.
        app.share_off(Kind::Deck, id).await.unwrap();
        app.share_on(Kind::Deck, id).await.unwrap();
        assert!(!app.exports_shared(id));
        let _ = std::fs::remove_dir_all(&app.dir);
    }

    #[test]
    fn links_from_before_peeks_were_shared_stay_closed() {
        let path = std::env::temp_dir().join(format!("tilik-peeks-{}.db", std::process::id()));
        let (old, new) = {
            let s = Store::open(&path).unwrap();
            let deck = || s.add_deck(&serde_json::from_value(json!({ "name": "Rapat", "body": { "slides": [] } })).unwrap()).unwrap();
            let all = (deck(), deck());
            s.conn().execute_batch("ALTER TABLE share_deck DROP COLUMN peeks; ALTER TABLE share_deck DROP COLUMN exports").unwrap();
            s.conn().execute("INSERT INTO share_deck(deck_id, home, token) VALUES(?1, 'here', 'one')", [all.0]).unwrap();
            all
        };
        let s = Store::open(&path).unwrap();
        s.link_add(Kind::Deck, new, "here", "two").unwrap();
        // Membuka tautan yang sudah ada tidak mengubah izinnya.
        s.link_add(Kind::Deck, old, "here", "three").unwrap();
        let of = |id: i64| s.links("here").unwrap().into_iter().find(|l| l.id == id).unwrap().peeks;
        assert_eq!((of(old), of(new)), (false, true));
        assert!(s.links("here").unwrap().iter().all(|l| !l.exports));
        drop(s);
        for end in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{end}", path.display()));
        }
    }

    #[tokio::test]
    async fn another_computer_does_not_open_the_door() {
        let (app, _, _) = shop("two").await;
        let id = make(&app, json!([]), vec![]);
        link(&app, id).await;
        std::fs::remove_file(app.place.home.join(FILE)).unwrap();
        app.share_check().await;
        assert!(app.links().unwrap().is_empty() && app.share.door.lock().await.is_none());
        let _ = std::fs::remove_dir_all(&app.dir);
    }

    #[tokio::test]
    async fn people_who_look_at_the_same_card_share_one_query() {
        let (hub, n) = (&Hub::default(), &std::sync::atomic::AtomicUsize::new(0));
        let one = |bad: bool| hub.once(bad.to_string(), async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if bad { Err(Fail::new("no")) } else { Ok(json!(1)) }
        });
        let (a, b) = tokio::join!(one(false), one(false));
        assert_eq!((a.unwrap(), b.unwrap(), one(false).await.unwrap()), ("1".into(), "1".into(), "1".into()));
        assert_eq!(n.load(std::sync::atomic::Ordering::Relaxed), 1);
        assert!(one(true).await.is_err());
        // Yang ditinggalkan sebelum selesai tidak tertahan, dan dihitung lagi untuk yang berikutnya.
        assert!(tokio::time::timeout(Duration::from_millis(1), hub.once("x".into(), async { std::future::pending().await })).await.is_err());
        assert_eq!(hub.once("x".into(), async { Ok(json!(2)) }).await.unwrap(), "2");
    }
}
