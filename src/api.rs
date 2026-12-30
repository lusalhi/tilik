//! API lokal untuk antarmuka Tilik. Hanya melayani komputer ini sendiri.
use crate::app::{Answer, App, Extra, Goal, Held};
use crate::copies::{Copy, Part, free_label};
use crate::decks::{self, Deck, Template};
use crate::drivers::{ConnSpec, Engine, Msg, stream};
use crate::import::{self, ColPick, Mode};
use crate::live::Word;
use crate::long::{Look, is_long};
use crate::origin::{self, Asked, Done, Folder, Found, Mark, Origin};
use crate::pick::What;
use crate::query::sql::Dialect;
use crate::query::{Ask, ColRef, Filter, Join, Query as Visual, Source, native};
use crate::share::Kind;
use crate::store::{Board, Card, Tile};
use crate::types::{Fail, OutCol, Res, Table};
use crate::window::Cmd;
use crate::{desk, export, insight, notes, update};
use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, DefaultBodyLimit, Multipart, Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::mpsc::{Receiver, Sender};
use tokio::task::JoinHandle;

type Ax = State<Arc<App>>;
type Out = Result<Json<Value>, Fail>;

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        let code = StatusCode::from_u16(self.status).unwrap_or(StatusCode::BAD_REQUEST);
        (code, Json(json!({ "error": self.message, "detail": self.detail }))).into_response()
    }
}

#[derive(rust_embed::RustEmbed)]
#[folder = "native/page/dist/"]
struct Page;

const CSP: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https:; font-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// Tolak permintaan dari situs lain: alamat harus localhost, dan setiap permintaan yang mengubah sesuatu wajib membawa
/// kepala yang tidak bisa dikirim situs lain. Program dari akun lain ditolak oleh `keyed`.
async fn guard(State(port): State<u16>, req: Request, next: Next) -> Response {
    let h = req.headers();
    let get = |k: header::HeaderName| h.get(k).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let mine = [format!("localhost:{port}"), format!("127.0.0.1:{port}")];
    let host = get(header::HOST);
    let origin = get(header::ORIGIN);
    let from_us = origin.is_empty() || mine.iter().any(|m| origin == format!("http://{m}"));
    let marked = matches!(*req.method(), Method::GET | Method::HEAD) || h.contains_key("x-tilik");
    if !mine.contains(&host) || !from_us || !marked {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": "Request refused because it didn't come from Tilik." }))).into_response();
    }
    // Tidak semua jawaban memakai isi permintaannya. Kalau sambungannya ditutup sebelum isinya sampai, Windows bisa ikut
    // membuang jawabannya. Jadi isi yang kecil selalu dibaca dulu sampai habis.
    const SMALL: usize = 64 << 10;
    let small = get(header::CONTENT_LENGTH).parse().is_ok_and(|n: usize| (1..=SMALL).contains(&n));
    let req = if small {
        let (head, body) = req.into_parts();
        match axum::body::to_bytes(body, SMALL).await {
            Ok(b) => Request::from_parts(head, Body::from(b)),
            Err(e) => return Fail::with("The request stopped halfway.", e).into_response(),
        }
    } else {
        req
    };
    let mut r = next.run(req).await;
    seal(&mut r);
    r
}
/// Batasi apa yang boleh dilakukan browser dengan sebuah jawaban.
pub fn seal(r: &mut Response) {
    let set = r.headers_mut();
    set.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(CSP));
    set.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    set.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    set.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
}

/// Hanya untuk yang memegang kunci dari `door`. Halamannya sendiri tidak dijaga, karena isinya sama untuk semua orang.
async fn keyed(State(a): Ax, req: Request, next: Next) -> Response {
    let sent = req.headers().get("x-tilik").and_then(|v| v.to_str().ok());
    // Gambar dimuat browser dari alamatnya saja, jadi kuncinya ikut di sana.
    let picture = *req.method() == Method::GET && req.uri().path().starts_with("/api/pictures/");
    let written = req.uri().query().filter(|_| picture).and_then(|q| q.strip_prefix("key="));
    let ok = [sent, written].into_iter().flatten().any(|k| a.door.fits(k));
    if ok {
        return next.run(req).await;
    }
    Fail { status: 401, ..Fail::new("This page is no longer connected to Tilik.") }.into_response()
}

#[derive(Deserialize)]
struct Ticket {
    ticket: String,
}
/// Halaman di browser menukar karcis di alamatnya dengan kunci.
async fn enter(State(a): Ax, ConnectInfo(from): ConnectInfo<SocketAddr>, Json(x): Json<Ticket>) -> Out {
    let key = if a.door.stranger(from) { None } else { a.door.enter(&x.ticket) };
    key.map(|k| Json(json!({ "key": k }))).ok_or_else(|| Fail { status: 401, ..Fail::new("This link was already used. Open Tilik again to get a new one.") })
}

pub async fn asset(headers: HeaderMap, req: Request) -> Response {
    let path = req.uri().path().trim_start_matches('/');
    if path.starts_with("api/") {
        return Fail::not_found("API address").into_response();
    }
    // Semua halaman ditangani antarmuka, jadi alamat tanpa berkas jatuh ke index.
    let name = if path.rsplit('/').next().is_some_and(|p| p.contains('.')) { path } else { "index.html" };
    // Berkas yang besar disimpan sudah dipadatkan, dan browser yang membukanya.
    let (file, packed) = match (Page::get(name), Page::get(&format!("{name}.gz"))) {
        (Some(f), _) => (f, false),
        (None, Some(f)) => (f, true),
        _ if name == "index.html" => return (StatusCode::NOT_FOUND, "Tilik's page is not built yet. Run tools/package/page.sh first.").into_response(),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let tag = format!("\"{}\"", file.metadata.sha256_hash().iter().take(12).map(|b| format!("{b:02x}")).collect::<String>());
    if headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()) == Some(tag.as_str()) {
        return StatusCode::NOT_MODIFIED.into_response();
    }
    let kind = match name.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "wasm" => "application/wasm",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    };
    let mut r = ([(header::CONTENT_TYPE, kind.to_string()), (header::ETAG, tag), (header::CACHE_CONTROL, "no-cache".to_string())], file.data).into_response();
    if packed {
        r.headers_mut().insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    }
    r
}

pub fn router(app: Arc<App>, port: u16) -> Router {
    Router::new()
        .route("/api/boot", get(boot))
        .route("/api/settings", put(settings))
        .route("/api/notes", get(notes_list).post(notes_done))
        .route("/api/quit", post(quit))
        .route("/api/window", post(window))
        .route("/api/update", get(update_state).post(update_do))
        .route("/api/sources", get(sources).post(source_add))
        .route("/api/sources/test", post(source_test))
        .route("/api/sources/schemas", post(source_schemas))
        .route("/api/sources/{id}", put(source_edit).delete(source_drop))
        .route("/api/sources/{id}/sync", post(source_sync))
        .route("/api/sources/{id}/schema", get(source_schema))
        .route("/api/tables/{id}", get(table_one).put(table_edit).delete(table_drop))
        .route("/api/tables/{id}/insight", get(table_insight))
        .route("/api/tables/study", post(table_study))
        .route("/api/tables/{id}/update", post(file_update).delete(file_stop))
        .route("/api/origins", get(origins))
        .route("/api/fields/{id}", put(field_edit))
        .route("/api/fields/{id}/values", get(field_values))
        .route("/api/run", post(run))
        .route("/api/last", post(last))
        .route("/api/goal", post(goal))
        .route("/api/sql", post(sql))
        .route("/api/check", post(check))
        .route("/api/export", post(export_file))
        .route("/api/export/save", post(export_save))
        .route("/api/export/reveal", post(export_reveal))
        .route("/api/data-folder", post(data_folder))
        .route("/api/place", post(place_do))
        .route("/api/image", post(image_save).layer(DefaultBodyLimit::max(64 << 20)))
        // CSV boleh sebesar apa pun. Yang lain dibatasi sambil diterima.
        .route("/api/upload", post(upload).layer(DefaultBodyLimit::disable()))
        .route("/api/reading", get(reading))
        .route("/api/upload/{token}", post(upload_commit).delete(upload_drop))
        .route("/api/pick", post(pick_new))
        .route("/api/pick/{token}", post(pick_deep))
        .route("/api/decks", post(deck_save))
        .route("/api/decks/read", post(deck_read).layer(DefaultBodyLimit::max(200 << 20)))
        .route("/api/decks/objects", post(deck_objects).layer(DefaultBodyLimit::max(100 << 20)))
        .route("/api/decks/{id}", get(deck_one).post(deck_edit))
        .route("/api/templates", get(templates).post(template_save))
        .route("/api/templates/{id}", put(template_save_as).delete(template_drop))
        .route("/api/slides/save", post(slides_save).layer(DefaultBodyLimit::max(200 << 20)))
        .route("/api/templates/read", post(template_read).layer(DefaultBodyLimit::max(50 << 20)))
        .route("/api/pictures", get(pictures).post(picture_add).layer(DefaultBodyLimit::max(50 << 20)))
        .route("/api/pictures/{id}", get(picture_one))
        .route("/api/fonts", get(fonts).post(font_add).layer(DefaultBodyLimit::max(50 << 20)))
        .route("/api/fonts/{id}", get(font_one))
        .route("/api/library", get(library))
        .route("/api/library/{kind}/{id}", put(library_edit).delete(library_drop))
        .route("/api/versions/{kind}/{id}", get(versions))
        .route("/api/versions/{kind}/{id}/{version}", get(version_one))
        .route("/api/folders", post(folder_add))
        .route("/api/folders/{id}", put(folder_edit))
        .route("/api/cards", post(card_save))
        .route("/api/cards/{id}", get(card_one).put(card_save_as))
        .route("/api/cards/{id}/run", post(card_run))
        .route("/api/cards/{id}/copy", post(copy_keep).delete(copy_drop))
        .route("/api/cards/{id}/copy/stop", post(copy_stop))
        .route("/api/copies", get(copies))
        .route("/api/shares", get(shares).post(share_on))
        .route("/api/shares/{kind}/{id}", axum::routing::delete(share_off).put(share_set))
        .route("/api/guests/{id}", put(guest_let))
        .route("/api/boards", post(board_save))
        .route("/api/boards/{id}", get(board_one).put(board_save_as))
        // Yang di atas ini butuh kunci, termasuk yang ditambahkan nanti.
        .route_layer(from_fn_with_state(app.clone(), keyed))
        .route("/api/enter", post(enter))
        .fallback(asset)
        .layer(from_fn_with_state(port, guard))
        .with_state(app)
}

// Umum

async fn boot(State(a): Ax) -> Out {
    let s = |k: &str, d: &str| a.store.setting(k).unwrap_or_else(|| d.to_string());
    Ok(Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "data_dir": a.dir.to_string_lossy(),
        "place": a.place.view(),
        "timezone": a.tz().name(),
        "now": a.now().format("%Y-%m-%dT%H:%M:%S").to_string(),
        "window": a.window.open(),
        "unseen": notes::unseen(&a.store) > 0,
        "preparing": a.preparing.load(std::sync::atomic::Ordering::Relaxed),
        "settings": {
            "theme": s("theme", "system"), "week_start": s("week_start", "monday"), "timezone": s("timezone", "system"),
            "timeout": a.timeout().as_secs(), "currency": s("currency", "Rp"), "number_style": s("number_style", "en"),
            "remember": s("remember", "on"), "update": update::source(&a), "library_sort": s("library_sort", "kind"),
        },
    })))
}

async fn settings(State(a): Ax, Json(v): Json<Value>) -> Out {
    for (k, v) in v.as_object().into_iter().flatten() {
        let v = v.as_str().map(String::from).unwrap_or_else(|| v.to_string());
        let ok = match k.as_str() {
            "theme" => matches!(v.as_str(), "system" | "light" | "dark"),
            "week_start" => matches!(v.as_str(), "monday" | "sunday"),
            "number_style" => matches!(v.as_str(), "id" | "en"),
            "timezone" => v == "system" || v.parse::<chrono_tz::Tz>().is_ok(),
            "timeout" => v.parse::<u64>().is_ok_and(|n| (5..=3600).contains(&n)),
            "currency" => v.chars().count() <= 8,
            "remember" => matches!(v.as_str(), "on" | "off"),
            "library_sort" => matches!(v.strip_suffix("-desc").unwrap_or(&v), "kind" | "name" | "updated"),
            // Foldernya sendiri hanya bisa dipilih lewat jendela milik sistem.
            "update" => matches!(v.as_str(), "github" | "off") || v == "folder" && a.store.setting("update_folder").is_some(),
            _ => false,
        };
        if !ok {
            return Err(Fail::new("That setting value can't be used."));
        }
        a.store.set_setting(k, &v)?;
        // Mematikan ini berjanji menghapus isinya, jadi baru dianggap mati kalau isinya memang sudah hilang.
        if k == "remember" && v == "off" && !a.forget_results(None).await {
            a.store.set_setting(k, "on")?;
            return Err(Fail::new("The saved dashboard results could not be deleted, so this setting is still on."));
        }
        if k == "update" {
            update::begin(&a, true);
        }
        if k == "theme" {
            a.window.send(Cmd::Dark(match v.as_str() {
                "dark" => Some(true),
                "light" => Some(false),
                _ => None,
            }));
        }
    }
    boot(State(a)).await
}

async fn quit(State(a): Ax) -> Out {
    a.quit.notify_one();
    Ok(Json(json!({ "ok": true })))
}

async fn notes_list(State(a): Ax) -> Json<Value> {
    Json(notes::list(&a.store))
}
async fn notes_done(State(a): Ax) -> Out {
    notes::done(&a.store)?;
    Ok(Json(json!({ "ok": true })))
}

async fn update_state(State(a): Ax) -> Json<Value> {
    Json(update::state(&a))
}

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
enum RenewIn {
    Check,
    /// Pilih folder tempat paketnya ditaruh, lalu pakai folder itu.
    Folder,
    Restart,
    /// Tunjukkan versi yang harus dipasang sendiri.
    Show,
}

async fn update_do(State(a): Ax, Json(x): Json<RenewIn>) -> Out {
    match x {
        RenewIn::Check => {
            update::begin(&a, false);
        }
        RenewIn::Folder => match a.ask_path(What::Folder, a.store.setting("update_folder").map(PathBuf::from)).await? {
            Asked::At(p) => {
                a.store.set_setting("update_folder", &p.to_string_lossy())?;
                a.store.set_setting("update", "folder")?;
                update::begin(&a, true);
            }
            Asked::Cancelled => {}
            Asked::Unable(why) => return Err(Fail::with("A window for choosing a folder can't be opened on this computer.", why)),
        },
        RenewIn::Restart => {
            if !matches!(a.update.phase(), update::Phase::Ready { .. }) {
                return Err(Fail::new("No update is ready to install yet."));
            }
            a.update.again.store(true, Ordering::Relaxed);
            a.quit.notify_one();
        }
        RenewIn::Show => update::show(&a)?,
    }
    Ok(Json(update::state(&a)))
}

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
enum WindowIn {
    /// Halaman memeriksa apakah kuncinya masih berlaku.
    Hello,
    Focus,
    /// Buka sebuah halaman di browser.
    Browser {
        #[serde(default)]
        path: String,
    },
    /// Alamat untuk masuk dari browser, diminta Tilik kedua.
    Link,
}

async fn window(State(a): Ax, Json(x): Json<WindowIn>) -> Out {
    let w = &a.window;
    match x {
        WindowIn::Hello => {}
        WindowIn::Focus => w.send(Cmd::Focus),
        WindowIn::Browser { path } => {
            let link = a.door.link(if path.starts_with('/') { &path } else { "/" })?;
            tokio::task::block_in_place(|| desk::browse(&link))?;
        }
        WindowIn::Link => return Ok(Json(json!({ "link": a.door.link("/")? }))),
    }
    Ok(Json(json!({ "window": w.open() })))
}

// Sumber data

#[derive(Deserialize)]
struct SourceIn {
    #[serde(default)]
    name: String,
    engine: Option<Dialect>,
    #[serde(default)]
    spec: ConnSpec,
    /// Dipakai saat menguji perubahan tanpa mengetik ulang kata sandi.
    #[serde(default)]
    id: Option<i64>,
}

async fn sources(State(a): Ax) -> Out {
    let meta = a.store.meta();
    let list = a.store.sources()?;
    let out: Vec<Value> = list
        .iter()
        .map(|s| {
            let mut v = s.public();
            let mine: Vec<&Table> = meta.tables.values().filter(|t| t.db_id == s.id).map(|t| t.as_ref()).collect();
            v["tables"] = json!(mine.len());
            v["suggested"] = json!(insight::suggest(&mine).into_iter().take(6).collect::<Vec<_>>());
            v
        })
        .collect();
    Ok(Json(json!(out)))
}

fn fill_password(a: &App, id: Option<i64>, spec: &mut ConnSpec) -> Res<()> {
    if let (None, Some(id)) = (&spec.password, id) {
        spec.password = a.store.source(id)?.spec.password;
    }
    Ok(())
}

fn check_spec(d: Dialect, spec: &mut ConnSpec) -> Res<()> {
    let file = match d {
        Dialect::Sqlite => Some("SQLite"),
        Dialect::Duckdb => Some("DuckDB"),
        _ => None,
    };
    if let Some(file) = file {
        let p = spec.path.as_deref().unwrap_or("").trim().trim_matches('"').to_string();
        if p.is_empty() {
            return Err(Fail::new(format!("Enter the location of the {file} file.")));
        }
        spec.path = Some(p);
    }
    Ok(())
}

async fn source_test(State(a): Ax, Json(mut s): Json<SourceIn>) -> Out {
    let d = s.engine.ok_or_else(|| Fail::new("Pick a database type."))?;
    check_spec(d, &mut s.spec)?;
    fill_password(&a, s.id, &mut s.spec)?;
    let v = Engine::new(d, &s.spec).ping().await?;
    Ok(Json(json!({ "version": v })))
}

/// Skema yang bisa dipilih, juga sebelum sambungannya disimpan.
async fn source_schemas(State(a): Ax, Json(mut s): Json<SourceIn>) -> Out {
    let d = s.engine.ok_or_else(|| Fail::new("Pick a database type."))?;
    check_spec(d, &mut s.spec)?;
    fill_password(&a, s.id, &mut s.spec)?;
    let all = Engine::new(d, &s.spec).schemas().await?;
    Ok(Json(json!(all.into_iter().map(|(name, tables)| json!({ "name": name, "tables": tables })).collect::<Vec<_>>())))
}

async fn source_add(State(a): Ax, Json(mut s): Json<SourceIn>) -> Out {
    let d = s.engine.ok_or_else(|| Fail::new("Pick a database type."))?;
    check_spec(d, &mut s.spec)?;
    Engine::new(d, &s.spec).ping().await?;
    let id = a.store.add_source(&s.name, d, &s.spec, "user")?;
    a.sync_later(id);
    Ok(Json(json!({ "id": id })))
}

async fn source_edit(State(a): Ax, Path(id): Path<i64>, Json(mut s): Json<SourceIn>) -> Out {
    let old = a.store.source(id)?;
    if old.kind != "user" {
        a.store.update_source(id, &s.name, &old.spec)?;
        return Ok(Json(json!({ "id": id })));
    }
    check_spec(old.engine, &mut s.spec)?;
    fill_password(&a, Some(id), &mut s.spec)?;
    Engine::new(old.engine, &s.spec).ping().await?;
    a.store.update_source(id, &s.name, &s.spec)?;
    a.forget_engine(id);
    a.forget_results(Some(id)).await;
    a.sync_later(id);
    Ok(Json(json!({ "id": id })))
}

async fn source_drop(State(a): Ax, Path(id): Path<i64>) -> Out {
    let turn = a.uploads.lock().await;
    let s = a.store.source(id)?;
    let cards = a.store.cards_using(id)?;
    a.store.delete_source(id)?;
    a.forget_engine(id);
    a.forget_results(Some(id)).await;
    // Hanya berkas buatan Tilik sendiri yang ikut dihapus, bukan database pengguna.
    if matches!(s.kind.as_str(), "sample" | "uploads")
        && let Some(p) = s.spec.path.map(std::path::PathBuf::from).filter(|p| p.parent() == Some(a.dir.as_path()))
    {
        let _ = std::fs::remove_file(p);
    }
    if s.kind == "uploads" {
        a.store.copies_gone()?;
        a.store.origins_gone()?;
    }
    drop(turn);
    // Pertanyaannya ikut terhapus bersama sumbernya, jadi salinannya juga.
    a.tidy_copies().await;
    Ok(Json(json!({ "cards": cards })))
}

async fn source_sync(State(a): Ax, Path(id): Path<i64>) -> Out {
    a.store.source(id)?;
    a.sync_later(id);
    Ok(Json(json!({ "ok": true })))
}

fn brief(t: &Table) -> Value {
    json!({ "id": t.id, "db_id": t.db_id, "schema": t.schema, "name": t.name, "label": t.label, "description": t.description, "kind": t.kind, "hidden": t.hidden, "row_count": t.row_count })
}

/// Seluruh tabel dan kolom sebuah database, dipakai penyusun dan editor SQL.
async fn source_schema(State(a): Ax, Path(id): Path<i64>) -> Out {
    let s = a.store.source(id)?;
    let meta = a.store.meta();
    let mut t: Vec<&Arc<Table>> = meta.tables.values().filter(|t| t.db_id == id).collect();
    t.sort_by_key(|t| (t.schema.clone(), t.label.to_lowercase()));
    let copies: Vec<Value> = if s.kind == "uploads" { a.store.copies()?.iter().map(|c| a.copy_view(c)).collect() } else { vec![] };
    Ok(Json(json!({ "source": s.public(), "tables": t, "copies": copies })))
}

async fn table_one(State(a): Ax, Path(id): Path<i64>) -> Out {
    let meta = a.store.meta();
    let t = meta.table(id).ok_or_else(|| Fail::not_found("The table"))?;
    let mut inbound = vec![];
    for o in meta.tables.values() {
        for f in o.fields.iter().filter(|f| f.fk_field.is_some_and(|k| t.field(k).is_some())) {
            inbound.push(json!({ "table": brief(o), "field": f }));
        }
    }
    inbound.sort_by_key(|v| v["table"]["label"].as_str().unwrap_or_default().to_lowercase());
    let out: HashMap<String, Value> = t.fields.iter().filter_map(|f| meta.field(f.fk_field?).map(|(tt, _)| (f.id.to_string(), json!(tt)))).collect();
    Ok(Json(json!({ "table": t, "source": a.store.source(t.db_id)?.public(), "inbound": inbound, "outbound": out })))
}

async fn table_edit(State(a): Ax, Path(id): Path<i64>, Json(v): Json<Value>) -> Out {
    a.store.edit_table(id, &v)?;
    Ok(Json(json!({ "ok": true })))
}

async fn field_edit(State(a): Ax, Path(id): Path<i64>, Json(v): Json<Value>) -> Out {
    a.store.edit_field(id, &v)?;
    Ok(Json(json!({ "ok": true })))
}

/// Hapus tabel hasil unggahan. Tabel di database pengguna tidak pernah disentuh.
async fn table_drop(State(a): Ax, Path(id): Path<i64>) -> Out {
    let meta = a.store.meta();
    let t = meta.table(id).ok_or_else(|| Fail::not_found("The table"))?;
    if a.store.source(t.db_id)?.kind != "uploads" {
        return Err(Fail::new("Only uploaded tables can be deleted from here."));
    }
    if let Some(c) = copy_of(&a, t)? {
        a.drop_copy(c.card).await?;
        return Ok(Json(json!({ "ok": true })));
    }
    let _turn = a.uploads.lock().await;
    let (path, name) = (a.uploads_path(), t.name.clone());
    tokio::task::spawn_blocking(move || import::drop_table(&path, &name))
        .await
        .map_err(|e| Fail::with("The table could not be deleted.", e))??;
    a.stop_file(&t.name);
    a.store.origin_off(&t.name)?;
    a.forget_results(Some(t.db_id)).await;
    a.sync(t.db_id).await?;
    Ok(Json(json!({ "ok": true })))
}

/// Salinan yang isinya ada di tabel ini.
fn copy_of(a: &App, t: &Table) -> Res<Option<Copy>> {
    Ok(a.store.copies()?.into_iter().find(|c| c.name.as_ref() == Some(&t.name)))
}

#[derive(Deserialize)]
struct StudyIn {
    tables: Vec<i64>,
    /// Paling lama ditunggu sekian detik. Sisanya tetap dikerjakan di belakang layar.
    wait: Option<u64>,
}

/// Kenali isi tabel yang sedang dipakai. `new` benar kalau ada yang baru dikenali, jadi kolomnya perlu dibaca lagi.
async fn table_study(State(a): Ax, Json(s): Json<StudyIn>) -> Out {
    let app = a.clone();
    let job = tokio::spawn(async move { futures_util::future::join_all(s.tables.iter().map(|t| app.study(*t))).await.contains(&true) });
    let new = match s.wait {
        Some(n) => tokio::time::timeout(Duration::from_secs(n), job).await.is_ok_and(|r| r.unwrap_or(false)),
        None => job.await.unwrap_or(false),
    };
    Ok(Json(json!({ "new": new })))
}

async fn table_insight(State(a): Ax, Path(id): Path<i64>) -> Out {
    a.study(id).await;
    // Nama di tabel yang dirujuk juga dipakai ringkasannya.
    let meta = a.store.meta();
    let near: BTreeSet<i64> = meta.table(id).into_iter().flat_map(|t| &t.fields).filter_map(|f| Some(meta.field(f.fk_field?)?.0.id)).collect();
    futures_util::future::join_all(near.iter().map(|t| a.study(*t))).await;
    Ok(Json(insight::build(&a.store.meta(), id)?))
}

#[derive(Deserialize)]
struct ValuesIn {
    #[serde(default)]
    q: String,
    /// `Within` dalam bentuk JSON, kalau pilihannya disempitkan filter lain.
    within: Option<String>,
}

/// Tabel tempat kolom pilihan bertemu dengan kolom filter lain, beserta syaratnya.
#[derive(Deserialize)]
struct Within {
    table: i64,
    #[serde(default)]
    joins: Vec<Join>,
    col: ColRef,
    filters: Vec<Filter>,
}

/// Isi unik sebuah kolom untuk pilihan filter.
async fn field_values(State(a): Ax, Path(id): Path<i64>, Query(v): Query<ValuesIn>) -> Out {
    let within = v.within.as_deref().map(serde_json::from_str).transpose()?.unwrap_or_default();
    Ok(Json(choices(&a, id, within, vec![], &v.q).await?))
}
/// within: batas dari filter lain, atau kosong. only: hanya nilai-nilai ini, kalau ada.
pub async fn choices(a: &App, id: i64, within: Value, only: Vec<Value>, q: &str) -> Res<Value> {
    let meta = a.store.meta();
    let (t, f) = meta.field(id).ok_or_else(|| Fail::not_found("The column"))?;
    let mut w = match within {
        Value::Null => Within { table: t.id, joins: vec![], col: ColRef { field: Some(f.id), ..Default::default() }, filters: vec![] },
        v => serde_json::from_value(v)?,
    };
    if w.col.field != Some(f.id) {
        return Err(Fail::new("The choices come from another column."));
    }
    let mut add = |op: &str, args| w.filters.push(Filter { col: Some(w.col.clone()), op: op.into(), args, expr: None });
    add("not_null", vec![]);
    if !only.is_empty() {
        add("=", only);
    }
    if !q.trim().is_empty() {
        add("contains", vec![json!(q.trim())]);
    }
    let q: Visual = serde_json::from_value(json!({ "db": t.db_id, "source": { "table": w.table }, "joins": w.joins, "groups": [{ "col": w.col }], "filters": w.filters, "limit": 200 }))?;
    let r = a.run(&Ask::Query(q), &Extra::default()).await?;
    let list: Vec<Value> = r.rows.rows.into_iter().filter_map(|mut r| r.pop()).collect();
    Ok(json!({ "more": list.len() >= 200, "values": list }))
}

// Menjalankan pertanyaan

#[derive(Deserialize)]
struct RunIn {
    ask: Ask,
    #[serde(default, flatten)]
    extra: Extra,
    /// Diminta kartu dashboard: simpan hasilnya untuk `last`.
    #[serde(default)]
    keep: bool,
    #[serde(default)]
    goal: Option<Goal>,
}
impl RunIn {
    fn key(&self, a: &App) -> String {
        let key = a.key(&self.ask, &self.extra);
        self.goal.as_ref().map_or(key.clone(), |g| format!("{key}{}", json!(g)))
    }
}

pub fn json_text(body: impl Into<Body>) -> Response {
    ([(header::CONTENT_TYPE, "application/json")], body.into()).into_response()
}

async fn run(State(a): Ax, Json(r): Json<RunIn>) -> Result<Response, Fail> {
    // Dicatat sebelum kuerinya berjalan: sumber atau pengaturannya bisa diganti selama menunggu jawabannya.
    let kept = r.keep.then(|| (a.last.mark(), r.key(&a)));
    let aim = async {
        match &r.goal {
            Some(g) => Some(a.target(g).await),
            None => None,
        }
    };
    let (out, goal) = tokio::join!(a.run(&r.ask, &r.extra), aim);
    let out = Answer { goal, ..out? };
    let text = serde_json::to_string(&out).map_err(|e| Fail::with("The result could not be read.", e))?;
    let Some((mark, key)) = kept.filter(|_| a.remembers()) else { return Ok(json_text(text)) };
    let body = Bytes::from(text);
    let copy = body.clone();
    // Disimpan setelah jawabannya dikirim, supaya tidak menambah waktu tunggu.
    tokio::task::spawn_blocking(move || {
        if let Ok(text) = std::str::from_utf8(&copy) {
            a.last.put(&key, r.ask.db(), text, &mark);
        }
    });
    Ok(json_text(body))
}

#[derive(Deserialize)]
struct LastIn {
    items: Vec<Value>,
}

/// Hasil terakhir beberapa kartu sekaligus, urut sesuai permintaannya. Yang belum ada berisi null.
async fn last(State(a): Ax, Json(x): Json<LastIn>) -> Result<Response, Fail> {
    let find = move || {
        let on = a.remembers();
        let one = |v: Value| -> Option<String> {
            let r: RunIn = serde_json::from_value(v).ok()?;
            let k = a.last.get(&r.key(&a))?;
            Some(format!("{{\"at\":\"{}\",\"res\":{}}}", k.at, k.body))
        };
        let all: Vec<String> = x.items.into_iter().map(|v| if on { one(v) } else { None }.unwrap_or_else(|| "null".into())).collect();
        format!("[{}]", all.join(","))
    };
    Ok(json_text(tokio::task::spawn_blocking(find).await.map_err(|e| Fail::with("The saved results could not be read.", e))?))
}

async fn sql(State(a): Ax, Json(r): Json<RunIn>) -> Out {
    Ok(Json(json!({ "sql": a.show_sql(&r.ask, &r.extra)? })))
}

/// Periksa pertanyaan tanpa menjalankannya: kolom hasil atau pesan kesalahan.
async fn goal(State(a): Ax, Json(g): Json<Goal>) -> Out {
    Ok(Json(json!(a.target(&g).await)))
}

async fn check(State(a): Ax, Json(r): Json<RunIn>) -> Out {
    Ok(Json(match &r.ask {
        Ask::Native(n) => {
            let (vars, cards) = native::uses(&n.sql);
            json!({ "vars": vars, "cards": cards.into_iter().map(|id| used_card(&a, id, n.db)).collect::<Vec<_>>() })
        }
        Ask::Query(_) => json!({ "cols": a.prepare(&r.ask, &r.extra, None)?.cols }),
    }))
}

/// Pertanyaan tersimpan yang dipakai di dalam SQL: nama dan kolomnya, atau alasan kenapa tidak bisa dipakai.
fn used_card(a: &App, id: i64, db: i64) -> Value {
    let Ok(c) = a.store.card_def(id) else { return json!({ "id": id, "gone": true }) };
    if c.ask.db() != db {
        let here = c.files == Some(db);
        return match a.store.copy(id) {
            Ok(Some(k)) if here && k.at.is_some() => json!({ "id": id, "name": c.name, "cols": k.cols, "copied_at": k.at }),
            _ if here => json!({ "id": id, "name": c.name, "error": "It uses another database. Keep a copy of it on this computer first." }),
            _ => json!({ "id": id, "name": c.name, "error": "It uses another database." }),
        };
    }
    match a.prepare(&c.ask, &Extra::default(), None) {
        Ok(r) => json!({ "id": id, "name": c.name, "cols": r.cols.unwrap_or(c.cols) }),
        Err(e) => json!({ "id": id, "name": c.name, "error": e.message }),
    }
}

#[derive(Deserialize)]
struct CardRun {
    #[serde(flatten)]
    extra: Extra,
}

async fn card_run(State(a): Ax, Path(id): Path<i64>, Json(r): Json<CardRun>) -> Out {
    let c = a.store.card(id)?;
    let out = a.run(&c.ask, &r.extra).await?;
    Ok(Json(json!(out)))
}

#[derive(Deserialize)]
struct ExportIn {
    ask: Ask,
    #[serde(flatten)]
    extra: Extra,
    format: String,
    #[serde(default)]
    name: String,
}

/// Unduhan lewat browser.
async fn export_file(State(a): Ax, Json(x): Json<ExportIn>) -> Result<Response, Fail> {
    let (file, mime, body) = export_body(&a, x).await?;
    let ascii: String = file.chars().map(|c| if c.is_ascii() { c } else { '_' }).collect();
    let name: String = file.bytes().map(|b| if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_') { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    Ok(([(header::CONTENT_TYPE, mime.to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{name}"))], body).into_response())
}

/// Di jendela sendiri tidak ada pengelola unduhan, jadi berkasnya langsung ditaruh di folder Downloads.
async fn export_save(State(a): Ax, Json(x): Json<ExportIn>) -> Out {
    let dir = desk::downloads()?;
    let (file, _, body) = export_body(&a, x).await?;
    let part = dir.join(format!(".{file}.{}.part", std::process::id()));
    let done = async {
        let mut out = std::io::BufWriter::new(std::fs::File::create(&part)?);
        let mut body = body.into_data_stream();
        while let Some(b) = body.next().await {
            let b = b.map_err(|e| Fail::with("The export stopped unexpectedly.", e))?;
            tokio::task::block_in_place(|| std::io::Write::write_all(&mut out, &b))?;
        }
        std::io::Write::flush(&mut out)?;
        let path = desk::free_name(&dir, &file);
        std::fs::rename(&part, &path)?;
        Ok::<_, Fail>(path)
    }
    .await;
    let path = done.inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })?;
    Ok(Json(saved(&a, path)))
}

/// Catat berkas yang baru disimpan supaya nanti bisa ditunjukkan di foldernya.
fn saved(a: &App, path: PathBuf) -> Value {
    let name = |p: Option<&std::path::Path>| p.and_then(|p| p.file_name()).unwrap_or_default().to_string_lossy().into_owned();
    let (file, folder) = (name(Some(&path)), name(path.parent()));
    let mut list = a.saved.lock().unwrap_or_else(|e| e.into_inner());
    list.push(path);
    json!({ "name": file, "folder": folder, "id": list.len() - 1 })
}

#[derive(Deserialize)]
struct ImageIn {
    name: String,
}

/// Gambar dari halaman, dipakai kalau papan klip menolak menerimanya.
async fn image_save(State(a): Ax, Query(q): Query<ImageIn>, body: Bytes) -> Out {
    if !body.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(Fail::new("That is not a PNG image."));
    }
    let path = desk::free_name(&desk::downloads()?, &format!("{}_{}.png", import::slug(&q.name), a.now().format("%Y-%m-%d")));
    tokio::task::block_in_place(|| std::fs::write(&path, &body))?;
    Ok(Json(saved(&a, path)))
}

/// Presentasi jadi PowerPoint atau PDF di folder Downloads. Slidenya sudah disusun antarmuka dengan angka yang tampil saat itu.
async fn slides_save(State(a): Ax, Json(ask): Json<crate::slides::Ask>) -> Out {
    let dir = desk::downloads()?;
    let path = tokio::task::block_in_place(|| {
        let (end, data) = crate::slides::file(&a.store, &ask)?;
        let file = a.file_name(&ask.name, end);
        // Baru diberi namanya setelah utuh, supaya yang gagal di tengah jalan tidak meninggalkan berkas rusak.
        let part = dir.join(format!(".{file}.{}.part", std::process::id()));
        let done = std::fs::write(&part, &data).and_then(|_| {
            let path = desk::free_name(&dir, &file);
            std::fs::rename(&part, &path).map(|_| path)
        });
        Ok::<_, Fail>(done.inspect_err(|_| {
            let _ = std::fs::remove_file(&part);
        })?)
    })?;
    Ok(Json(saved(&a, path)))
}

#[derive(Deserialize)]
struct RevealIn {
    id: usize,
}

/// Hanya berkas yang disimpan Tilik sendiri yang bisa ditunjukkan.
async fn export_reveal(State(a): Ax, Json(x): Json<RevealIn>) -> Out {
    let path = a.saved.lock().unwrap_or_else(|e| e.into_inner()).get(x.id).cloned();
    let path = path.filter(|p| p.exists()).ok_or_else(|| Fail::not_found("The file"))?;
    desk::reveal(&path)?;
    Ok(Json(json!({ "ok": true })))
}

/// Buka folder data di pengelola berkas.
async fn data_folder(State(a): Ax) -> Out {
    open::that_detached(&a.dir).map_err(|e| Fail::with("The folder could not be opened.", e))?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
enum PlaceIn {
    /// Pilih folder lain lewat jendela milik sistem.
    Choose,
    /// Folder bawaan di komputer ini.
    Home,
    /// Pakai folder yang tadi dipilih. Tilik menyala ulang untuk itu.
    Use { copy: bool },
}

/// Halaman tidak pernah menyebut foldernya sendiri. Yang dipakai selalu yang tadi dipilih lewat jendela milik sistem.
async fn place_do(State(a): Ax, Json(x): Json<PlaceIn>) -> Out {
    let held = |p| *a.picked.lock().unwrap_or_else(|e| e.into_inner()) = p;
    let pick = match x {
        PlaceIn::Choose => match a.ask_path(What::Folder, Some(a.dir.clone())).await? {
            Asked::At(p) => Some(p),
            Asked::Cancelled => return Ok(Json(json!({ "to": null }))),
            Asked::Unable(why) => return Err(Fail::with("A window for choosing a folder can't be opened on this computer.", why)),
        },
        PlaceIn::Home => None,
        PlaceIn::Use { copy } => {
            let plan = a.picked.lock().unwrap_or_else(|e| e.into_inner()).take().ok_or_else(|| Fail::new("Choose a folder first."))?;
            a.place.ask(plan, copy)?;
            a.update.again.store(true, Ordering::Relaxed);
            a.quit.notify_one();
            return Ok(Json(update::state(&a)));
        }
    };
    let place = a.place.clone();
    // Folder jaringan bisa lama menjawab.
    let plan = tokio::task::spawn_blocking(move || place.plan(pick.as_deref())).await.map_err(|e| Fail::with("The folder could not be checked.", e))??;
    let out = plan.view();
    held(Some(plan));
    Ok(Json(out))
}

enum ExcelMsg {
    Rows(Vec<Vec<Value>>),
    Finish,
}

// Hanya kueri yang selesai tanpa terpotong boleh memulai kompresi workbook.
// Jika penulis berhenti lebih dulu, pemanggil mengambil kesalahannya dari task penulis.
async fn excel_rows(mut rx: Receiver<Msg>, query: JoinHandle<Res<bool>>, send: Sender<ExcelMsg>) -> Res<()> {
    while let Some(m) = rx.recv().await {
        if let Msg::Rows(rows) = m
            && send.send(ExcelMsg::Rows(rows)).await.is_err()
        {
            return Ok(());
        }
    }
    let cut = query.await.map_err(|e| Fail::with("The export stopped unexpectedly.", e))??;
    if cut {
        return Err(Fail::new("The result has more than 1,048,575 rows, which is over Excel's limit. Use CSV."));
    }
    let _ = send.send(ExcelMsg::Finish).await;
    Ok(())
}

fn excel_file(cols: &[OutCol], mut get: Receiver<ExcelMsg>) -> Res<Vec<u8>> {
    let mut sheet = export::Sheet::new(cols)?;
    while let Some(msg) = get.blocking_recv() {
        let rows = match msg {
            ExcelMsg::Rows(rows) => rows,
            ExcelMsg::Finish => return sheet.finish(),
        };
        for row in rows {
            sheet.push(&row)?;
        }
    }
    Err(Fail::new("The export stopped unexpectedly."))
}

async fn export_body(a: &Arc<App>, x: ExportIn) -> Result<(String, &'static str, Body), Fail> {
    let (ext, mime, cap) = match x.format.as_str() {
        "csv" => ("csv", "text/csv; charset=utf-8", 5_000_000),
        "json" => ("json", "application/json; charset=utf-8", 5_000_000),
        "xlsx" => ("xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", export::XLSX_ROWS),
        _ => return Err(Fail::new("Unknown export format.")),
    };
    let r = a.prepare(&x.ask, &x.extra, Some(cap))?;
    let mut job = a.job(&r);
    job.timeout = job.timeout.max(Duration::from_secs(600));
    let (mut rx, h) = stream(r.engine.clone(), job);
    // Tunggu kolomnya dulu supaya kesalahan kueri masih bisa dilaporkan dengan benar.
    let cols = match rx.recv().await {
        Some(Msg::Cols(c)) => c,
        _ => {
            h.await.map_err(|e| Fail::with("The export stopped unexpectedly.", e))??;
            return Err(Fail::new("There is no result to export."));
        }
    };
    let day = a.now().format("%Y-%m-%d");
    let base = import::slug(if x.name.trim().is_empty() { "result" } else { &x.name });
    let file = format!("{base}_{day}.{ext}");
    let body = if ext == "xlsx" {
        let (send, get) = tokio::sync::mpsc::channel(4);
        let made = tokio::task::spawn_blocking(move || excel_file(&cols, get));
        excel_rows(rx, h, send).await?;
        Body::from(made.await.map_err(|e| Fail::with("The export stopped unexpectedly.", e))??)
    } else {
        let json = ext == "json";
        let (send, get) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(4);
        tokio::spawn(async move {
            let mut first = true;
            let head = if json { b"[".to_vec() } else { export::csv_line(&cols.iter().map(|c| Value::String(c.label.clone())).collect::<Vec<_>>()) };
            if send.send(Ok(head.into())).await.is_err() {
                return;
            }
            while let Some(m) = rx.recv().await {
                let Msg::Rows(rows) = m else { continue };
                let mut out = Vec::new();
                for r in rows {
                    out.extend(if json { export::json_line(&cols, &r, first) } else { export::csv_line(&r) });
                    first = false;
                }
                if send.send(Ok(out.into())).await.is_err() {
                    return;
                }
            }
            // Berkas yang putus di tengah jalan harus terlihat gagal, bukan terlihat lengkap.
            let end = match h.await {
                Ok(Ok(false)) => Ok(Bytes::from_static(if json { b"\n]\n" } else { b"" })),
                Ok(Ok(true)) => Err(std::io::Error::other("more than 5 million rows")),
                Ok(Err(e)) => Err(std::io::Error::other(e.to_string())),
                Err(e) => Err(std::io::Error::other(e)),
            };
            let _ = send.send(end).await;
        });
        Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(get))
    };
    Ok((file, mime, body))
}

// Unggah berkas

async fn upload(State(a): Ax, mut form: Multipart) -> Out {
    let bad = |e: axum::extract::multipart::MultipartError| Fail::with("The file could not be received.", e);
    while let Some(mut f) = form.next_field().await.map_err(bad)? {
        let Some(name) = f.file_name().map(String::from) else { continue };
        let excel = import::is_excel(&name);
        let mut bytes = vec![];
        while let Some(b) = f.chunk().await.map_err(bad)? {
            bytes.extend_from_slice(&b);
            if is_long(&name, bytes.len() as u64) {
                return upload_long(&a, name, bytes, f).await;
            }
            if bytes.len() as u64 > import::LIMIT {
                // Sisanya tetap diterima. Kalau diputus di tengah, sebabnya bisa tidak sampai ke halaman.
                drop(bytes);
                while let Ok(Some(_)) = f.chunk().await {}
                return Err(Fail::new(import::TOO_BIG));
            }
            if excel && bytes.len() >= 4 << 20 {
                return upload_long(&a, name, bytes, f).await;
            }
        }
        let file = name.clone();
        return file_plan(&a, name, None, move || import::read(bytes, &file)).await;
    }
    Err(Fail::new("No file was chosen."))
}

/// Terima sisa berkas yang besar langsung ke berkas sementara, tanpa menahannya di memori.
async fn upload_long(a: &Arc<App>, name: String, first: Vec<u8>, mut f: axum::extract::multipart::Field<'_>) -> Out {
    let excel = import::is_excel(&name);
    let mut size = first.len() as u64;
    let part = a.file_part();
    let path = part.0.clone();
    let (send, mut get) = tokio::sync::mpsc::channel::<Bytes>(16);
    let write = tokio::task::spawn_blocking(move || {
        use std::io::Write;
        let mut to = std::fs::File::create(&path)?;
        to.write_all(&first)?;
        while let Some(b) = get.blocking_recv() {
            to.write_all(&b)?;
        }
        to.sync_all()
    });
    let mut all = Ok(());
    loop {
        match f.chunk().await {
            // Kalau tidak bisa ditulis, sebabnya ada di jawaban yang menulis, dan sisanya dibuang.
            Ok(Some(b)) => {
                size += b.len() as u64;
                if excel && size > import::LIMIT {
                    all = Err(Fail::new(import::TOO_BIG));
                    while let Ok(Some(_)) = f.chunk().await {}
                    break;
                }
                drop(send.send(b).await);
            }
            Ok(None) => break,
            Err(e) => {
                all = Err(Fail::with("The file could not be received.", e));
                break;
            }
        }
    }
    drop(send);
    write.await.map_err(|e| Fail::with("The file could not be received.", e))?.map_err(|e| Fail::with("The file could not be kept on this computer. Check that there is enough free space.", e))?;
    all?;
    if excel {
        return file_plan(a, name, None, move || import::read_excel_file(&part.0)).await;
    }
    let found = Found { name, ..Found::at(&part.0)? };
    long_plan(a, found, Some(part)).await
}

/// Seberapa jauh berkas besar yang sedang ditunggu sudah dibaca, antara 0 dan 1.
async fn reading(State(a): Ax) -> Out {
    Ok(Json(json!({ "part": a.watch.meter.share() })))
}

/// Nomor sementara untuk isi yang ditahan.
fn token() -> String {
    static TURN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    // Jam sebagian sistem tidak cukup teliti untuk membedakan dua yang datang bersamaan.
    format!("{:x}-{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos(), TURN.fetch_add(1, Ordering::Relaxed))
}

fn clock() -> String {
    chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// Baca berkasnya, tahan isinya, dan kirim susunan kolomnya untuk diperiksa.
async fn file_plan(a: &Arc<App>, name: String, from: Option<Found>, read: impl FnOnce() -> Res<Vec<import::Sheet>> + Send + 'static) -> Out {
    // Nama yang sudah memakai spasi berarti sudah ditulis untuk dibaca orang.
    let tidy = crate::sync::humanize;
    let at = clock();
    let (sheets, plans) = tokio::task::spawn_blocking(move || {
        let out = read().map(|s| {
            let p: Vec<Value> = s.iter().map(|x| json!({ "name": tidy(&x.name), "rows": x.len(), "cols": import::plan(x) })).collect();
            (s, p)
        });
        desk::release_memory();
        out
    })
    .await
    .map_err(|e| Fail::with("This file can't be read.", e))??;
    let stem = std::path::Path::new(&name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let (token, known) = (token(), from.is_some());
    a.hold(token.clone(), Held { file: name.clone(), sheets, at, from, ..Default::default() });
    Ok(Json(json!({ "token": token, "file": name, "name": stem, "known": known, "sheets": plans })))
}

/// Sama seperti `file_plan`, untuk CSV besar yang isinya tidak ditahan. `part` berkas sementaranya, kalau dikirim dari halaman.
async fn long_plan(a: &Arc<App>, found: Found, part: Option<Part>) -> Out {
    let halt = Halt(Arc::new(AtomicBool::new(false)));
    let (stop, meter, at) = (halt.0.clone(), a.watch.meter.clone(), clock());
    let look = tokio::task::spawn_blocking(move || {
        let out = Look::new(&found, &stop, &meter);
        desk::release_memory();
        // Berkas sementaranya ikut sampai di sini, supaya tidak dihapus selama masih dibaca.
        out.map(|l| (l, part))
    });
    let (look, part) = look.await.map_err(|e| Fail::with("This file can't be read.", e))??;
    let (token, known, file) = (token(), part.is_none(), look.found.name.clone());
    let cols: Vec<_> = look.tally.iter().zip(&look.head).map(|(t, h)| t.clone().plan(h)).collect();
    let v = json!({ "token": token, "file": file, "name": look.name, "known": known, "sheets": [{ "name": crate::sync::humanize(&look.name), "rows": look.rows, "cols": cols }] });
    a.hold(token, Held { file, at, from: known.then(|| look.found.clone()), long: Some(Arc::new(look)), part, ..Default::default() });
    Ok(Json(v))
}

/// Tanda berhenti yang menyala sendiri kalau permintaannya ditinggalkan.
struct Halt(Arc<AtomicBool>);
impl Drop for Halt {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Baca semua berkas di folder ini, dan kirim susunan gabungannya untuk diperiksa.
async fn folder_plan(a: &Arc<App>, path: PathBuf, deep: bool, token: String) -> Out {
    let halt = Halt(Arc::new(AtomicBool::new(false)));
    let (stop, meter) = (halt.0.clone(), a.watch.meter.clone());
    let f = tokio::task::spawn_blocking(move || {
        let out = origin::survey(&path, deep, &stop, &meter);
        desk::release_memory();
        out
    })
    .await
    .map_err(|e| Fail::with("This folder can't be read.", e))??;
    let sheets: Vec<Value> = f.groups.iter().map(|g| json!({ "name": crate::sync::humanize(&g.name), "rows": g.rows, "files": g.files, "cols": g.cols })).collect();
    let v = json!({ "token": token, "file": f.name(), "name": f.name(), "known": true, "folder": true, "deep": f.deep, "files": f.files.len(), "below": f.below, "sheets": sheets, "skipped": f.skipped, "aside": f.aside });
    a.hold(token, Held { file: f.name(), at: clock(), folder: Some(Arc::new(f)), ..Default::default() });
    Ok(Json(v))
}

#[derive(Deserialize)]
struct PickIn {
    what: What,
}

/// Pilih berkas atau folder lewat jendela milik sistem. Lokasinya hanya datang dari jendela itu, tidak pernah dari halaman.
async fn pick_new(State(a): Ax, Json(p): Json<PickIn>) -> Out {
    let path = match a.ask_path(p.what, None).await? {
        Asked::At(p) => p,
        Asked::Cancelled => return Ok(Json(json!({ "cancelled": true }))),
        Asked::Unable(why) => return Ok(Json(json!({ "unable": why }))),
    };
    if p.what == What::Folder {
        return folder_plan(&a, path, false, token()).await;
    }
    let found = Found::at(&path)?;
    if is_long(&found.name, found.size) {
        return long_plan(&a, found, None).await;
    }
    file_plan(&a, found.name.clone(), Some(found), move || import::read_path(&path)).await
}

#[derive(Deserialize)]
struct Deep {
    deep: bool,
}

/// Baca ulang folder yang baru dipilih, dengan atau tanpa subfoldernya.
async fn pick_deep(State(a): Ax, Path(token): Path<String>, Json(d): Json<Deep>) -> Out {
    let f = a.held_folder(&token).ok_or_else(|| Fail::new(EXPIRED))?;
    folder_plan(&a, f.path.clone(), d.deep, token).await
}

const EXPIRED: &str = "What you chose has expired. Choose it again.";

#[derive(Deserialize)]
struct CommitSheet {
    index: usize,
    name: String,
    cols: Vec<ColPick>,
    #[serde(default = "fresh")]
    mode: Mode,
    #[serde(default)]
    table_id: Option<i64>,
}
fn fresh() -> Mode {
    Mode::New
}
#[derive(Deserialize)]
struct Commit {
    sheets: Vec<CommitSheet>,
}

/// Unggahan yang dibatalkan langsung dibuang, tidak menunggu waktunya habis.
async fn upload_drop(State(a): Ax, Path(token): Path<String>) -> Out {
    a.drop_held(&token);
    Ok(Json(json!({ "ok": true })))
}

fn store_sheets(app: &App, source: i64, held: &Held, picks: &[CommitSheet]) -> Res<Vec<(String, String, Mode)>> {
    let mut jobs = vec![];
    for s in picks {
        let sheet = held.sheets.get(s.index).ok_or_else(|| Fail::not_found("The sheet"))?;
        let want = target(app, source, s)?.unwrap_or_else(|| s.name.clone());
        jobs.push(import::Job { sheet, cols: &s.cols, want, mode: s.mode });
    }
    // Catatan lama, untuk dikembalikan kalau tabelnya batal disimpan.
    let mut old = vec![];
    let made = import::store(&app.uploads_path(), &jobs, |names| {
        for (j, name) in jobs.iter().zip(names) {
            let was = app.store.origin(name)?;
            old.push((name.clone(), was.clone()));
            app.store.origin_set(&match j.mode {
                // Isi yang ditambahkan ke isi lama tidak lagi bisa dibaca ulang dari satu berkas.
                Mode::Append => Origin { name: name.clone(), many: true, file: held.file.clone(), at: Some(held.at.clone()), ..was.unwrap_or_default() },
                _ => Origin {
                    name: name.clone(),
                    path: held.from.as_ref().map(|f| f.path.to_string_lossy().into_owned()),
                    file: held.file.clone(),
                    sheet: Some(j.sheet.name.clone()),
                    cols: origin::wants(&j.sheet.head, j.cols),
                    marks: held.from.iter().map(|f| Mark { several: held.sheets.len() > 1, ..f.mark(j.sheet.len() as i64) }).collect(),
                    at: Some(held.at.clone()),
                    ..Default::default()
                },
            })?;
        }
        Ok(())
    });
    if made.is_err() {
        for (name, was) in old {
            let _ = was.map_or_else(|| app.store.origin_off(&name), |w| app.store.origin_set(&w));
        }
    }
    Ok(made?.into_iter().zip(picks).map(|(n, s)| (n, s.name.clone(), s.mode)).collect())
}

/// Nama tabel lama yang akan diisi, atau None untuk tabel baru.
fn target(app: &App, source: i64, s: &CommitSheet) -> Res<Option<String>> {
    if s.mode == Mode::New {
        return Ok(None);
    }
    let id = s.table_id.ok_or_else(|| Fail::new("Pick the target table."))?;
    let meta = app.store.meta();
    let t = meta.table(id).filter(|t| t.db_id == source).ok_or_else(|| Fail::not_found("The target table"))?;
    if copy_of(app, t)?.is_some() {
        return Err(Fail::new(format!("\"{}\" is a copy of a peek, so a file can't be saved into it. Pick another table.", t.label)));
    }
    Ok(Some(t.name.clone()))
}

/// Nomor tabel-tabel yang baru disimpan. Yang baru dibuat diberi judul dan keterangan asalnya.
fn name_tables(a: &App, source: i64, made: Vec<(String, String, Mode)>, from: &str) -> Res<Vec<i64>> {
    let mut ids = vec![];
    for (name, label, mode) in made {
        let meta = a.store.meta();
        let id = meta.tables.values().find(|t| t.db_id == source && t.name == name).map(|t| t.id);
        if let Some(id) = id {
            if mode == Mode::New {
                a.store.edit_table(id, &json!({ "label": free_label(&meta, source, id, &label), "description": from }))?;
            }
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Gabungkan isi folder menjadi satu tabel untuk setiap susunan yang dipilih.
async fn folder_commit(a: &Arc<App>, f: Arc<Folder>, sheets: Vec<CommitSheet>) -> Out {
    let source = a.uploads_source()?;
    let halt = Halt(Arc::new(AtomicBool::new(false)));
    let mut jobs = vec![];
    for s in &sheets {
        if s.mode == Mode::Append {
            return Err(Fail::new("A folder can be saved as a new table, or replace an existing one."));
        }
        let into = target(a, source, s)?;
        if into.is_some() && jobs.iter().any(|j: &origin::Join| j.into == into) {
            return Err(Fail::new("Two of these can't replace the same table. Pick another table for one of them."));
        }
        jobs.push(origin::Join { group: s.index, cols: s.cols.clone(), name: s.name.clone(), into });
    }
    let (names, skipped) = a.keep_folder(f.clone(), jobs, halt.0.clone()).await?;
    let made = names.into_iter().zip(sheets).map(|(n, s)| (n, s.name, s.mode)).collect();
    let ids = name_tables(a, source, made, &format!("Combined from the folder {}.", f.name()))?;
    Ok(Json(json!({ "tables": ids, "source": source, "skipped": skipped })))
}

/// Simpan satu CSV besar.
async fn long_commit(a: &Arc<App>, held: &Held, sheets: &[CommitSheet]) -> Out {
    let (Some(look), [s]) = (&held.long, sheets) else { return Err(Fail::new("Pick one table for this file.")) };
    let source = a.uploads_source()?;
    let halt = Halt(Arc::new(AtomicBool::new(false)));
    let o = Origin {
        name: target(a, source, s)?.unwrap_or_else(|| s.name.clone()),
        path: held.from.as_ref().map(|f| f.path.to_string_lossy().into_owned()),
        file: held.file.clone(),
        at: Some(held.at.clone()),
        ..Default::default()
    };
    let name = a.keep_long(look.clone(), o, &s.cols, s.mode, halt.0.clone()).await?;
    let ids = name_tables(a, source, vec![(name, s.name.clone(), s.mode)], &format!("From the file {}.", held.file))?;
    Ok(Json(json!({ "tables": ids, "source": source })))
}

async fn upload_commit(State(a): Ax, Path(token): Path<String>, Json(c): Json<Commit>) -> Out {
    if a.held_long(&token) {
        let held = a.take_held(&token).ok_or_else(|| Fail::new(EXPIRED))?;
        let out = long_commit(&a, &held, &c.sheets).await;
        if out.is_err() {
            a.put_back(token, held);
        }
        return out;
    }
    if a.held_folder(&token).is_some() {
        // Diambil dulu, supaya permintaan kedua tidak menyimpan folder yang sama bersamaan.
        let held = a.take_held(&token).ok_or_else(|| Fail::new(EXPIRED))?;
        let f = held.folder.clone().ok_or_else(|| Fail::new(EXPIRED))?;
        let out = folder_commit(&a, f, c.sheets).await;
        if out.is_err() {
            a.put_back(token, held);
        }
        return out;
    }
    let _turn = a.uploads.lock().await;
    let held = a.take_held(&token).ok_or_else(|| Fail::new(EXPIRED))?;
    // Kalau gagal, berkasnya dikembalikan supaya pilihan bisa diperbaiki tanpa unggah ulang.
    let source = match a.uploads_source() {
        Ok(s) => s,
        Err(e) => {
            a.put_back(token, held);
            return Err(e);
        }
    };
    let app = a.clone();
    let made = tokio::task::spawn_blocking(move || match store_sheets(&app, source, &held, &c.sheets) {
        Ok(out) => Ok((out, held.file)),
        Err(e) => {
            app.put_back(token, held);
            Err(e)
        }
    })
    .await
    .map_err(|e| Fail::with("The import stopped unexpectedly.", e))??;
    let synced = a.sync(source).await;
    tokio::task::spawn_blocking(desk::release_memory);
    synced.map_err(|e| Fail::with("The file was saved, but its tables can't be read yet. Open \"My files\" on the Data page and choose \"Reread tables\".", e))?;
    let ids = name_tables(&a, source, made.0, &format!("From the file {}.", made.1))?;
    Ok(Json(json!({ "tables": ids, "source": source })))
}

// Membaca ulang berkas asalnya

async fn origins(State(a): Ax) -> Out {
    Ok(Json(json!(a.origins_view().await?)))
}

#[derive(Deserialize)]
#[serde(default)]
#[derive(Default)]
struct UpdateIn {
    /// Buka jendela untuk memilih lokasinya.
    pick: bool,
    /// Hal yang meragukan sudah disetujui.
    sure: bool,
    /// Lewati kalau berkasnya belum berubah.
    lazy: bool,
}

/// Ganti isi tabel dengan isi berkasnya yang sekarang. Selama ada yang meragukan, tidak ada yang diubah.
async fn file_update(State(a): Ax, Path(id): Path<i64>, Json(u): Json<UpdateIn>) -> Out {
    let t = a.file_table(id)?;
    let o = a.origin_of(&t)?;
    let slot = || a.watch.picked.lock().unwrap_or_else(|e| e.into_inner());
    let path = if o.many {
        None
    } else if u.pick {
        match a.ask_path(if o.folder { What::Folder } else { What::File }, o.path.clone().map(PathBuf::from)).await? {
            Asked::At(p) => {
                slot().insert(t.name.clone(), p.clone());
                Some(p)
            }
            Asked::Cancelled => return Ok(Json(json!({ "cancelled": true }))),
            Asked::Unable(why) => return Ok(Json(json!({ "unable": why }))),
        }
    } else {
        // Pemeriksaan sepintas dari "Update all" tidak membuang pilihan yang masih menunggu disetujui.
        let p = if u.lazy { None } else { slot().remove(&t.name) };
        p.filter(|_| u.sure)
    };
    if path.is_none() && !o.many {
        let known = o.path.clone().map(PathBuf::from);
        let there = tokio::task::spawn_blocking(move || known.is_some_and(|p| p.exists())).await.unwrap_or(false);
        if !there {
            return Ok(Json(json!({ "need": if o.folder { "folder" } else { "file" }, "gone": o.path, "file": o.file })));
        }
    }
    let moved = path.is_some();
    Ok(Json(match a.refresh_file(&t, path, u.sure, u.lazy).await? {
        Done::Same => json!({ "same": true }),
        Done::Ask(doubt, added) => json!({ "check": doubt, "added": added, "folder": o.folder }),
        Done::Fresh { rows, files, added, skipped } => {
            if moved {
                slot().remove(&t.name);
            }
            json!({ "rows": rows, "files": files, "added": added, "skipped": skipped })
        }
    }))
}

async fn file_stop(State(a): Ax, Path(id): Path<i64>) -> Out {
    a.stop_file(&a.file_table(id)?.name);
    Ok(Json(json!({ "ok": true })))
}

// Koleksi

async fn library(State(a): Ax) -> Out {
    Ok(Json(json!(a.store.library()?)))
}

async fn library_edit(State(a): Ax, Path((kind, id)): Path<(String, i64)>, Json(v): Json<Value>) -> Out {
    if let Some(b) = v.get("starred").and_then(Value::as_bool) {
        a.store.star(&kind, id, b)?;
    }
    if let Some(b) = v.get("trashed").and_then(Value::as_bool) {
        a.store.trash(&kind, id, b)?;
        a.share_check().await;
    }
    if let Some(f) = v.get("folder_id") {
        a.store.move_item(&kind, id, f.as_i64())?;
    }
    Ok(Json(json!({ "ok": true })))
}

async fn library_drop(State(a): Ax, Path((kind, id)): Path<(String, i64)>) -> Out {
    a.store.purge(&kind, id)?;
    a.share_check().await;
    // Hasilnya tidak mencatat milik pertanyaan mana, jadi semuanya dibuang. Dashboard berikutnya mengisinya lagi.
    a.forget_results(None).await;
    a.tidy_copies().await;
    a.store.tidy_pictures()?;
    a.store.tidy_fonts()?;
    Ok(Json(json!({ "ok": true })))
}

// Salinan di komputer ini

async fn copies(State(a): Ax) -> Out {
    Ok(Json(json!(a.store.copies()?.iter().map(|c| a.copy_view(c)).collect::<Vec<_>>())))
}

/// Buat salinannya, atau perbarui yang sudah ada. Jawabannya baru datang setelah selesai.
async fn copy_keep(State(a): Ax, Path(id): Path<i64>) -> Out {
    a.keep_copy(id).await?;
    Ok(Json(a.store.copy(id)?.map_or(Value::Null, |c| a.copy_view(&c))))
}

async fn copy_stop(State(a): Ax, Path(id): Path<i64>) -> Out {
    a.stop_copy(id);
    Ok(Json(json!({ "ok": true })))
}

async fn copy_drop(State(a): Ax, Path(id): Path<i64>) -> Out {
    a.drop_copy(id).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct FolderIn {
    name: String,
    #[serde(default)]
    parent_id: Option<i64>,
}
async fn folder_add(State(a): Ax, Json(f): Json<FolderIn>) -> Out {
    Ok(Json(json!({ "id": a.store.save_folder(0, &f.name, f.parent_id)? })))
}
async fn folder_edit(State(a): Ax, Path(id): Path<i64>, Json(f): Json<FolderIn>) -> Out {
    Ok(Json(json!({ "id": a.store.save_folder(id, &f.name, f.parent_id)? })))
}

/// Tabel dan kolom yang dirujuk pertanyaan, supaya antarmuka bisa menamainya.
fn source_of(a: &App, ask: &Ask) -> Value {
    let Ask::Query(q) = ask else { return Value::Null };
    match q.source {
        Source::Table(t) => json!({ "table": t }),
        Source::Card(c) => a.store.card(c).map(|c| json!({ "card": { "id": c.id, "name": c.name, "cols": c.cols } })).unwrap_or(Value::Null),
    }
}

async fn card_one(State(a): Ax, Path(id): Path<i64>) -> Out {
    let c = a.store.card(id)?;
    a.store.touch("card", id);
    let mut v = json!(c);
    v["boards"] = json!(a.store.boards_with(id)?);
    v["decks"] = json!(a.store.decks_with(id)?);
    v["from"] = source_of(&a, &c.ask);
    v["copy"] = a.store.copy(id)?.map_or(Value::Null, |c| a.copy_view(&c));
    Ok(Json(v))
}

/// Pertanyaan tidak boleh memakai dirinya sendiri sebagai sumber, langsung atau tidak.
fn check_loop(a: &App, id: i64, ask: &Ask) -> Res<()> {
    let mut todo = vec![ask.clone()];
    let mut seen = std::collections::HashSet::new();
    while let Some(x) = todo.pop() {
        let refs: Vec<i64> = match &x {
            Ask::Query(q) => std::iter::once(&q.source).chain(q.joins.iter().map(|j| &j.source)).filter_map(|s| if let Source::Card(c) = s { Some(*c) } else { None }).collect(),
            Ask::Native(n) => native::uses(&n.sql).1,
        };
        for c in refs {
            if c == id {
                return Err(Fail::new("This peek would use itself as its source."));
            }
            if !seen.insert(c) {
                continue;
            }
            match a.store.card(c) {
                Ok(c) => todo.push(c.ask),
                // SQL yang memakai pertanyaan terhapus tetap boleh disimpan. Kesalahannya muncul saat dijalankan.
                Err(e) if e.status == 404 && matches!(x, Ask::Native(_)) => {}
                Err(e) => return Err(e),
            }
        }
    }
    Ok(())
}

async fn card_save(State(a): Ax, Json(mut c): Json<Card>) -> Out {
    c.id = 0;
    // SQL boleh menyebut nomor yang belum ada, jadi bisa saja itu nomor yang akan didapat pertanyaan ini.
    check_loop(&a, a.store.next_card()?, &c.ask)?;
    let id = a.store.save_card(&c)?;
    a.store.touch("card", id);
    Ok(Json(json!({ "id": id })))
}
async fn card_save_as(State(a): Ax, Path(id): Path<i64>, Json(mut c): Json<Card>) -> Out {
    c.id = id;
    check_loop(&a, id, &c.ask)?;
    let old = a.store.card(id)?.name;
    a.store.save_card(&c)?;
    a.rename_copy(id, &old, c.name.trim())?;
    Ok(Json(json!({ "id": id })))
}

fn card_view(c: &Card) -> Value {
    json!({ "id": c.id, "name": c.name, "description": c.description, "ask": c.ask, "viz": c.viz, "cols": c.cols, "trashed": c.trashed_at.is_some() })
}

/// Lengkapi kotak dashboard dengan isi pertanyaannya yang sekarang.
fn fill_tiles(a: &App, v: &mut Value) -> Res<()> {
    for t in v["tiles"].as_array_mut().into_iter().flatten() {
        let Some(c) = t["card_id"].as_i64() else { continue };
        let c = a.store.card(c)?;
        t["card"] = card_view(&c);
    }
    Ok(())
}

// Presentasi

/// Pertanyaan yang disebut di sebuah isi. Yang sudah dihapus permanen tidak ikut, dan slide memberi tahu bahwa isinya hilang.
fn cards_of(a: &App, body: &Value) -> Value {
    let mut ids = std::collections::BTreeSet::new();
    decks::named(body, "card", &mut ids);
    ids.into_iter().filter_map(|id| a.store.card(id).ok()).map(|c| card_view(&c)).collect()
}

async fn deck_one(State(a): Ax, Path(id): Path<i64>) -> Out {
    let mut v = a.deck_open(id, None)?;
    a.store.touch("deck", id);
    v["cards"] = cards_of(&a, &v["body"]);
    Ok(Json(v))
}
async fn deck_save(State(a): Ax, Json(d): Json<Deck>) -> Out {
    let id = a.store.add_deck(&d)?;
    a.store.touch("deck", id);
    Ok(Json(json!({ "id": id })))
}
/// Presentasi baru dari berkas PowerPoint.
async fn deck_read(State(a): Ax, Query(q): Query<ImageIn>, body: Bytes) -> Out {
    let v = tokio::task::block_in_place(|| crate::slides::theirs::slides(&a.store, &q.name, &body))?;
    if let Some(id) = v["id"].as_i64() {
        a.store.touch("deck", id);
    }
    Ok(Json(v))
}
/// Elemen dari objek yang disalin di PowerPoint. Presentasinya diubah halamannya sendiri.
async fn deck_objects(State(a): Ax, body: Bytes) -> Out {
    Ok(Json(tokio::task::block_in_place(|| crate::slides::theirs::objects(&a.store, &body))?))
}
/// Suntingan dari sebuah halaman, dan semua yang belum diketahui halaman itu. Bisa juga menunggu sampai ada yang baru.
async fn deck_edit(State(a): Ax, Path(id): Path<i64>, Json(w): Json<Word>) -> Out {
    Ok(Json(a.deck_say(id, w, None).await?))
}

async fn templates(State(a): Ax) -> Out {
    Ok(Json(json!(a.store.templates()?)))
}
async fn template_save(State(a): Ax, Json(x): Json<Template>) -> Out {
    Ok(Json(json!({ "id": a.store.save_template(&Template { id: 0, ..x })? })))
}
async fn template_save_as(State(a): Ax, Path(id): Path<i64>, Json(x): Json<Template>) -> Out {
    Ok(Json(json!({ "id": a.store.save_template(&Template { id, ..x })? })))
}
async fn template_drop(State(a): Ax, Path(id): Path<i64>) -> Out {
    a.store.drop_template(id)?;
    a.store.tidy_pictures()?;
    a.store.tidy_fonts()?;
    Ok(Json(json!({ "ok": true })))
}

/// Template baru dari berkas PowerPoint.
async fn template_read(State(a): Ax, Query(q): Query<ImageIn>, body: Bytes) -> Out {
    Ok(Json(tokio::task::block_in_place(|| crate::slides::theirs::template(&a.store, &q.name, &body))?))
}

async fn pictures(State(a): Ax) -> Out {
    Ok(Json(json!(a.store.pictures()?)))
}
async fn picture_add(State(a): Ax, Query(q): Query<ImageIn>, body: Bytes) -> Out {
    let p = tokio::task::block_in_place(|| decks::picture(&q.name, &body))?;
    Ok(Json(a.store.save_picture(&p)?))
}
/// Isi sebuah gambar tidak pernah berubah, jadi browser boleh menyimpannya.
async fn picture_one(State(a): Ax, Path(id): Path<i64>) -> Result<Response, Fail> {
    picture_of(&a, id)
}
pub fn picture_of(a: &App, id: i64) -> Result<Response, Fail> {
    let p = a.store.load_picture(id)?;
    Ok(([(header::CONTENT_TYPE, p.mime), (header::CACHE_CONTROL, "private, max-age=31536000, immutable".to_string())], p.data).into_response())
}

async fn fonts(State(a): Ax) -> Out {
    Ok(Json(json!(a.store.fonts()?)))
}
async fn font_add(State(a): Ax, Query(q): Query<ImageIn>, body: Bytes) -> Out {
    let f = tokio::task::block_in_place(|| crate::fonts::typeface(&q.name, &body))?;
    Ok(Json(a.store.save_font(&f)?))
}
/// Huruf untuk dipasang di layar, dengan namanya di layar.
async fn font_one(State(a): Ax, Path(id): Path<i64>) -> Result<Response, Fail> {
    font_of(&a, id)
}
pub fn font_of(a: &App, id: i64) -> Result<Response, Fail> {
    let f = a.store.load_font(id)?;
    let data = crate::fonts::renamed(&f.data, &crate::fonts::family(id)).ok_or_else(|| Fail::not_found("The font"))?;
    Ok(([(header::CONTENT_TYPE, "font/ttf"), (header::CACHE_CONTROL, "private, max-age=31536000, immutable")], data).into_response())
}

async fn board_one(State(a): Ax, Path(id): Path<i64>) -> Out {
    let b = a.store.board(id)?;
    a.store.touch("board", id);
    let mut v = json!(b);
    fill_tiles(&a, &mut v)?;
    Ok(Json(v))
}

async fn shares(State(a): Ax) -> Out {
    Ok(Json(a.shares().await?))
}
#[derive(Deserialize)]
struct ShareIn {
    kind: Kind,
    id: i64,
    /// Untuk presentasi: tamunya boleh memasang peek. Bawaannya boleh.
    peeks: Option<bool>,
    /// Untuk presentasi: tamunya boleh mengekspornya. Bawaannya tidak.
    exports: Option<bool>,
}
async fn share_on(State(a): Ax, Json(x): Json<ShareIn>) -> Out {
    a.share_on(x.kind, x.id).await?;
    if let (Kind::Deck, Some(on)) = (x.kind, x.peeks) {
        a.share_peeks(x.id, on)?;
    }
    if let (Kind::Deck, Some(on)) = (x.kind, x.exports) {
        a.share_exports(x.id, on)?;
    }
    shares(State(a)).await
}
#[derive(Deserialize)]
struct LendIn {
    peeks: Option<bool>,
    exports: Option<bool>,
}
async fn share_set(State(a): Ax, Path((kind, id)): Path<(Kind, i64)>, Json(x): Json<LendIn>) -> Out {
    if kind != Kind::Deck {
        return Err(Fail::not_found("The presentation"));
    }
    if let Some(on) = x.peeks {
        a.share_peeks(id, on)?;
    }
    if let Some(on) = x.exports {
        a.share_exports(id, on)?;
    }
    shares(State(a)).await
}
async fn share_off(State(a): Ax, Path((kind, id)): Path<(Kind, i64)>) -> Out {
    a.share_off(kind, id).await?;
    shares(State(a)).await
}
#[derive(Deserialize)]
struct LetIn {
    #[serde(rename = "let")]
    on: bool,
}
/// Terima atau keluarkan orang yang membuka tautan sebuah presentasi.
async fn guest_let(State(a): Ax, Path(id): Path<u64>, Json(x): Json<LetIn>) -> Out {
    a.guest_let(id, x.on)?;
    shares(State(a)).await
}

async fn versions(State(a): Ax, Path((kind, id)): Path<(String, i64)>) -> Out {
    Ok(Json(json!(a.store.versions(&kind, id)?)))
}
async fn version_one(State(a): Ax, Path((kind, id, version)): Path<(String, i64, i64)>) -> Out {
    let mut v = a.store.version(&kind, id, version)?;
    fill_tiles(&a, &mut v)?;
    if kind == "deck" {
        v["cards"] = cards_of(&a, &v["body"]);
    }
    Ok(Json(v))
}

/// Simpan dashboard. Kotak yang membawa pertanyaan baru dibuatkan pertanyaannya dulu.
fn put_board(a: &App, id: i64, mut v: Value) -> Out {
    let folder = v["folder_id"].as_i64();
    for t in v["tiles"].as_array_mut().into_iter().flatten() {
        if t["kind"] == "card" && t["card_id"].is_null() && t["card"].is_object() {
            let mut c: Card = serde_json::from_value(t["card"].clone())?;
            c.id = 0;
            c.folder_id = folder;
            if c.cols.is_empty() {
                c.cols = a.prepare(&c.ask, &Extra::default(), None)?.cols.unwrap_or_default();
            }
            t["card_id"] = json!(a.store.save_card(&c)?);
        }
    }
    let tiles: Vec<Tile> = serde_json::from_value(v["tiles"].take())?;
    v["tiles"] = json!([]);
    let mut b: Board = serde_json::from_value(v)?;
    b.tiles = tiles;
    b.id = id;
    let id = a.store.save_board(&b)?;
    a.store.touch("board", id);
    Ok(Json(json!({ "id": id })))
}
async fn board_save(State(a): Ax, Json(b): Json<Value>) -> Out {
    put_board(&a, 0, b)
}
async fn board_save_as(State(a): Ax, Path(id): Path<i64>, Json(b): Json<Value>) -> Out {
    put_board(&a, id, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn excel_only_finishes_after_a_complete_query() {
        use crate::types::Ty;
        use tokio::sync::mpsc::channel;

        // Satu batch sudah dikirim sebelum status akhir kueri diketahui.
        async fn run(result: Res<bool>) -> (Res<()>, Res<Vec<u8>>) {
            let (tx, rx) = channel(1);
            let query = tokio::spawn(async move {
                tx.send(Msg::Rows(vec![vec![json!(42)]])).await.unwrap();
                result
            });
            let (send, get) = channel(1);
            let writer = tokio::task::spawn_blocking(move || excel_file(&[OutCol::plain("Total", Ty::Int)], get));
            (excel_rows(rx, query, send).await, writer.await.unwrap())
        }

        let (query, file) = run(Ok(true)).await;
        assert!(query.unwrap_err().message.contains("Excel's limit"));
        assert!(file.is_err());

        let (query, file) = run(Err(Fail::new("Query failed"))).await;
        assert_eq!(query.unwrap_err().message, "Query failed");
        assert!(file.is_err());

        let (query, file) = run(Ok(false)).await;
        query.unwrap();
        let sheets = import::read(file.unwrap(), "result.xlsx").unwrap();
        assert_eq!(sheets[0].rows[0], [import::Cell::Int(42)]);
    }

    #[tokio::test]
    async fn only_who_holds_the_key_gets_an_answer() {
        let dir = std::env::temp_dir().join(format!("tilik-api-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = Arc::new(App::new(crate::store::Store::open(&dir.join("tilik.db")).unwrap(), crate::last::Last::new(dir.join("results.db")), dir.clone()));
        let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = door.local_addr().unwrap().port();
        app.door.open(port, &dir).unwrap();
        let all = router(app.clone(), port).into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(door, all).await });
        let ask = async |line: &str, key: &str, body: &str| {
            let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let size = body.len();
            s.write_all(format!("{line} HTTP/1.1\r\nHost: localhost:{port}\r\nX-Tilik: {key}\r\nContent-Type: application/json\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n{body}").as_bytes()).await.unwrap();
            let mut got = String::new();
            s.read_to_string(&mut got).await.unwrap();
            let (head, body) = got.split_once("\r\n\r\n").unwrap();
            (head.split(' ').nth(1).unwrap().parse::<u16>().unwrap(), body.to_string())
        };
        let key = app.door.key().to_string();
        let with = format!("?key={key}");
        for (line, key, code) in [
            ("GET /api/boot", "1", 401), ("GET /api/boot", "", 401), ("POST /api/quit", "1", 401), ("GET /api/sources", "0", 401), ("GET /api/pictures/1", "1", 401), ("GET /api/pictures/1?key=1", "1", 401),
            // Kunci di alamat hanya berlaku untuk gambar.
            (&*format!("GET /api/boot{with}"), "1", 401), (&*format!("GET /api/pictures/1{with}"), "1", 404), ("GET /api/boot", &*key, 200), ("GET /api/nothing", "1", 404),
        ] {
            assert_eq!(ask(line, key, "").await.0, code, "{line}");
        }
        let link = app.door.link("/").unwrap();
        let ticket = json!({ "ticket": link.split_once("ticket=").unwrap().1 }).to_string();
        let (code, body) = ask("POST /api/enter", "1", &ticket).await;
        assert_eq!((code, serde_json::from_str::<Value>(&body).unwrap()["key"].as_str()), (200, Some(&*key)));
        assert_eq!(ask("POST /api/enter", "1", &ticket).await.0, 401);
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn answers_wait_for_the_whole_request() {
        let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = door.local_addr().unwrap().port();
        // Seperti /api/quit, yang tidak melihat isi permintaannya.
        let all = Router::new().route("/", post(|| async { "bye" })).route("/say", post(|b: Bytes| async { b })).layer(from_fn_with_state(port, guard));
        tokio::spawn(async move { axum::serve(door, all).await });
        for (path, said) in [("/", "bye"), ("/say", "{}")] {
            let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            s.write_all(format!("POST {path} HTTP/1.1\r\nHost: localhost:{port}\r\nX-Tilik: 1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
            let mut got = Vec::new();
            assert!(tokio::time::timeout(Duration::from_millis(150), s.read_to_end(&mut got)).await.is_err(), "{path} answered too early");
            s.write_all(b"{}").await.unwrap();
            s.read_to_end(&mut got).await.unwrap();
            let got = String::from_utf8(got).unwrap();
            assert!(got.starts_with("HTTP/1.1 200") && got.ends_with(said), "{got}");
        }
    }
}
