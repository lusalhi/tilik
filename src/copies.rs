//! Salinan hasil pertanyaan di komputer ini. Isinya menjadi tabel di "My files", supaya data dari database lain bisa
//! digabung dengan berkas unggahan. Database asalnya hanya dibaca, dan salinannya hanya berubah kalau diminta.
use crate::app::{App, Extra};
use crate::drivers::{Engine, Job, Msg, duck, moment_kind, stream};
use crate::import;
use crate::query::Ask;
use crate::query::compile::unique;
use crate::query::dates::parse_moment;
use crate::query::sql::Dialect;
use crate::store::{Card, Store};
use crate::sync;
use crate::types::{Fail, Meta, OutCol, Res, Ty};
use chrono::{NaiveTime, Utc};
use duckdb::appender_params_from_iter;
use duckdb::types::Value as Duck;
use rusqlite::{OptionalExtension, Row, params};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

/// Baris terbanyak dalam satu salinan.
const ROWS: usize = 5_000_000;
/// Pesan untuk penyalinan yang sengaja dihentikan. Ini bukan kegagalan, jadi tidak dicatat.
const STOPPED: &str = "Copying was stopped.";
/// Menyalin boleh lebih lama daripada kueri biasa.
const TIME: Duration = Duration::from_secs(600);

/// Tabel ini ditambahkan belakangan tanpa menaikkan versi penyimpanan, karena Tilik lama tetap bisa membuka datanya.
/// `name` nama tabel di "My files", kosong selama salinannya belum pernah jadi. `ask` isi pertanyaannya waktu disalin.
pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS copy(
  card_id INTEGER PRIMARY KEY, name TEXT, at TEXT, rows INTEGER, ask TEXT, cols TEXT, error TEXT, tried_at TEXT);
";

#[derive(Clone, Debug)]
pub struct Copy {
    pub card: i64,
    pub name: Option<String>,
    pub at: Option<String>,
    pub rows: Option<i64>,
    pub ask: Option<String>,
    pub cols: Vec<OutCol>,
    pub error: Option<String>,
    pub tried: Option<String>,
}

fn copy_row(r: &Row) -> rusqlite::Result<Copy> {
    let cols: Option<String> = r.get("cols")?;
    Ok(Copy {
        card: r.get("card_id")?,
        name: r.get("name")?,
        at: r.get("at")?,
        rows: r.get("rows")?,
        ask: r.get("ask")?,
        cols: cols.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default(),
        error: r.get("error")?,
        tried: r.get("tried_at")?,
    })
}

impl Store {
    pub fn copies(&self) -> Res<Vec<Copy>> {
        let c = self.conn();
        let mut st = c.prepare("SELECT * FROM copy ORDER BY card_id")?;
        Ok(st.query_map([], copy_row)?.collect::<Result<_, _>>()?)
    }
    pub fn copy(&self, card: i64) -> Res<Option<Copy>> {
        Ok(self.conn().query_row("SELECT * FROM copy WHERE card_id = ?1", [card], copy_row).optional()?)
    }
    /// Catat bahwa pertanyaan ini mau disalin, walau salinannya belum jadi.
    fn copy_on(&self, card: i64) -> Res<()> {
        self.conn().execute("INSERT OR IGNORE INTO copy(card_id) VALUES(?1)", [card])?;
        Ok(())
    }
    fn copy_off(&self, card: i64) -> Res<()> {
        self.conn().execute("DELETE FROM copy WHERE card_id = ?1", [card])?;
        Ok(())
    }
    fn copy_set(&self, c: &Copy) -> Res<()> {
        self.conn().execute(
            "UPDATE copy SET name = ?2, at = ?3, rows = ?4, ask = ?5, cols = ?6, error = ?7, tried_at = datetime('now') WHERE card_id = ?1",
            params![c.card, c.name, c.at, c.rows, c.ask, serde_json::to_string(&c.cols)?, c.error],
        )?;
        Ok(())
    }
    /// Pembaruan yang gagal hanya menyisakan pesannya. Salinan lamanya tetap dipakai.
    fn copy_failed(&self, card: i64, e: &Fail) -> Res<()> {
        self.conn().execute("UPDATE copy SET error = ?2, tried_at = datetime('now') WHERE card_id = ?1", params![card, e.to_string()])?;
        Ok(())
    }
    /// Semua salinan ikut hilang bersama berkas "My files".
    pub fn copies_gone(&self) -> Res<()> {
        self.conn().execute("DELETE FROM copy", [])?;
        Ok(())
    }
}

/// Bentuk kolom di berkas salinan, dari yang tersempit ke yang terluas di setiap daftar pilihannya.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Bool,
    Int,
    Huge,
    Num,
    Date,
    Moment,
    Time,
    Json,
}

impl Kind {
    fn sql(self) -> &'static str {
        match self {
            Kind::Bool => "BOOLEAN",
            Kind::Int => "BIGINT",
            Kind::Huge => "HUGEINT",
            Kind::Num => "DOUBLE",
            Kind::Date => "DATE",
            Kind::Moment => "TIMESTAMP",
            Kind::Time => "TIME",
            Kind::Json => "JSON",
        }
    }
    fn ty(self) -> Ty {
        match self {
            Kind::Bool => Ty::Bool,
            Kind::Int | Kind::Huge => Ty::Int,
            Kind::Num => Ty::Float,
            Kind::Date => Ty::Date,
            Kind::Moment => Ty::Datetime,
            Kind::Time => Ty::Time,
            Kind::Json => Ty::Json,
        }
    }
    /// true kalau isi ini muat tanpa berubah.
    fn fits(self, v: &Value) -> bool {
        let digits = |max: usize| match v {
            Value::Number(n) => n.is_i64(),
            Value::String(s) => {
                let d = s.strip_prefix('-').unwrap_or(s);
                !d.is_empty() && d.len() <= max && d.bytes().all(|b| b.is_ascii_digit())
            }
            _ => false,
        };
        let forever = |s: &str| matches!(s, "infinity" | "-infinity");
        // Yang bentuknya benar tapi tidak ada di kalender atau jam, misalnya 99:99, akan ditolak DuckDB.
        let real = |s: &str| parse_moment(s).is_some() && !s.starts_with("0000") && !s.contains(":60");
        match (self, v) {
            (Kind::Bool, v) => v.is_boolean(),
            (Kind::Int, _) => digits(18),
            (Kind::Huge, _) => digits(37),
            (Kind::Num, Value::Number(_)) => true,
            (Kind::Num, Value::String(s)) => s.bytes().any(|b| b.is_ascii_digit()) && s.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'e' | b'E')) && s.parse::<f64>().is_ok(),
            (Kind::Date, Value::String(s)) => forever(s) || (moment_kind(s) == Some(Ty::Date) && real(s)),
            // Jam dengan selisih zona, misalnya `+07:00`, tidak bisa disimpan tanpa mengubah tulisannya.
            (Kind::Moment, Value::String(s)) => forever(s) || (real(s) && moment_kind(s).is_some_and(|t| t == Ty::Date || !s[11..].contains(['+', '-', ' ']))),
            (Kind::Time, Value::String(s)) => ["%H:%M:%S%.f", "%H:%M"].iter().any(|f| NaiveTime::parse_from_str(s, f).is_ok()),
            (Kind::Json, Value::String(s)) => serde_json::from_str::<serde::de::IgnoredAny>(s).is_ok(),
            (Kind::Json, _) => true,
            _ => false,
        }
    }
}

/// Bentuk yang masih mungkin untuk satu kolom. Setiap isi yang dibaca mencoret bentuk yang tidak muat.
struct Shape {
    ty: Ty,
    left: Vec<Kind>,
    /// Angka yang ditulis sebagai teks tetap teks, seperti di tampilan hasilnya.
    typed: bool,
    any: bool,
}

/// Dari mana tipe kolomnya didapat.
#[derive(Clone, Copy, PartialEq)]
enum Known {
    /// Dari penyusun kueri, atau database yang selalu tahu tipenya.
    Sure,
    /// SQLite tidak mewajibkan tipe, jadi ditebak dari isinya.
    Loose,
    /// Oracle tidak selalu tahu apakah angkanya bulat, dan DATE bisa memuat jam.
    Oracle,
}

impl Shape {
    fn new(ty: Ty, known: Known) -> Shape {
        let typed = known == Known::Loose && matches!(ty, Ty::Unknown | Ty::Text | Ty::Date | Ty::Datetime);
        let left = match ty {
            _ if typed => vec![Kind::Int, Kind::Num, Kind::Date, Kind::Moment],
            Ty::Bool => vec![Kind::Bool],
            Ty::Int => vec![Kind::Int, Kind::Huge, Kind::Num],
            Ty::Float if known == Known::Oracle => vec![Kind::Int, Kind::Huge, Kind::Num],
            Ty::Float => vec![Kind::Num],
            Ty::Date => vec![Kind::Date, Kind::Moment],
            Ty::Datetime if known == Known::Oracle => vec![Kind::Date, Kind::Moment],
            Ty::Datetime => vec![Kind::Moment],
            Ty::Time => vec![Kind::Time],
            Ty::Json => vec![Kind::Json],
            _ => vec![],
        };
        Shape { ty, left, typed, any: false }
    }
    fn see(&mut self, v: &Value) {
        if v.is_null() {
            return;
        }
        self.any = true;
        if !self.left.is_empty() {
            let typed = self.typed;
            self.left.retain(|k| k.fits(v) && !(typed && v.is_string() && matches!(k, Kind::Int | Kind::Num)));
        }
    }
    /// None berarti teks.
    fn end(&self) -> Option<Kind> {
        if self.any {
            return self.left.first().copied();
        }
        Some(match self.ty {
            Ty::Bool => Kind::Bool,
            Ty::Int => Kind::Int,
            Ty::Float => Kind::Num,
            Ty::Date => Kind::Date,
            Ty::Datetime => Kind::Moment,
            Ty::Time => Kind::Time,
            Ty::Json => Kind::Json,
            _ => return None,
        })
    }
}

/// Berkas sementara yang dihapus begitu tidak dipakai lagi.
pub struct Part(pub PathBuf);
impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(self.0.with_extension("part.wal"));
    }
}

/// Hasil pertanyaan yang sudah lengkap di berkas sementara, menunggu dipindahkan.
struct Stage {
    part: Part,
    cols: Vec<OutCol>,
    kinds: Vec<Option<Kind>>,
    rows: i64,
}

/// Tulis hasil yang sedang mengalir ke berkas sementara. Semuanya sebagai teks dulu: tipenya baru pasti setelah
/// baris terakhir. None kalau tidak ada hasilnya.
fn stage(part: Part, known: Known, mut rx: mpsc::Receiver<Msg>) -> Res<Option<Stage>> {
    let Some(Msg::Cols(cols)) = rx.blocking_recv() else { return Ok(None) };
    let mut shapes: Vec<Shape> = cols.iter().map(|c| Shape::new(c.ty, known)).collect();
    let mut rows = 0;
    duck::build(&part.0, |c| {
        let defs: Vec<String> = (0..cols.len()).map(|i| format!("c{i} VARCHAR")).collect();
        c.execute_batch(&format!("CREATE TABLE t({})", defs.join(", ")))?;
        let mut to = c.appender("t")?;
        while let Some(m) = rx.blocking_recv() {
            let Msg::Rows(list) = m else { continue };
            for r in list {
                rows += 1;
                let text = r.into_iter().zip(&mut shapes).map(|(v, s)| {
                    s.see(&v);
                    match v {
                        Value::Null => Duck::Null,
                        Value::String(t) => Duck::Text(t),
                        v => Duck::Text(v.to_string()),
                    }
                });
                to.append_row(appender_params_from_iter(text.collect::<Vec<_>>()))?;
            }
        }
        Ok(to.flush()?)
    })?;
    let kinds: Vec<Option<Kind>> = shapes.iter().map(Shape::end).collect();
    let mut used = HashSet::new();
    let cols = cols
        .iter()
        .zip(&kinds)
        .map(|(c, k)| OutCol { auto_sum: c.source_sum(), label: c.label.clone(), semantic: c.semantic.clone().filter(|s| !matches!(s.as_str(), "pk" | "fk")), ..OutCol::plain(&unique(&mut used, &c.name), k.map_or(Ty::Text, Kind::ty)) })
        .collect();
    Ok(Some(Stage { part, cols, kinds, rows }))
}

fn quote(n: &str) -> String {
    Dialect::Duckdb.ident(n)
}

/// Ganti isi tabel salinannya sekaligus, lalu catat lewat `note` sebelum disahkan. Kalau salah satunya gagal, tabel yang
/// lama tidak berubah. Hasilnya nama tabelnya.
fn put(path: &Path, s: &Stage, old: Option<&str>, want: &str, note: impl FnOnce(&str) -> Res<()>) -> Res<String> {
    duck::write_from(path, &s.part.0, |c| {
        let mut name = old.unwrap_or(want).to_string();
        let mut i = 2;
        while old.is_none() && c.query_row("SELECT COUNT(*) > 0 FROM information_schema.tables WHERE table_catalog = current_database() AND lower(table_name) = lower(?)", [&name], |r| r.get::<_, bool>(0))? {
            name = format!("{want}_{i}");
            i += 1;
        }
        let list: Vec<String> = s.cols.iter().zip(&s.kinds).enumerate().map(|(i, (c, k))| format!("{} AS {}", k.map_or(format!("c{i}"), |k| format!("CAST(c{i} AS {})", k.sql())), quote(&c.name))).collect();
        let t = quote(&name);
        c.execute_batch(&format!("DROP TABLE IF EXISTS main.{t}; CREATE TABLE main.{t} AS SELECT {} FROM part.t", list.join(", ")))?;
        note(&name)?;
        Ok(name)
    })
}

/// Judul yang belum dipakai tabel lain di sumber yang sama.
pub fn free_label(meta: &Meta, source: i64, table: i64, want: &str) -> String {
    let taken = |l: &str| meta.tables.values().any(|t| t.db_id == source && t.id != table && t.label.eq_ignore_ascii_case(l));
    let base = want.trim();
    std::iter::once(base.to_string()).chain((2..).map(|n| format!("{base} {n}"))).find(|l| !taken(l)).unwrap_or_default()
}

/// Pertanyaan yang sedang disalin, dan cara menghentikannya selama datanya masih diambil.
pub type Busy = Mutex<HashMap<i64, Option<oneshot::Sender<()>>>>;

/// Tanda sedang menyalin, dilepas dengan cara apa pun salinannya berakhir.
struct Turn(Arc<App>, i64);
impl Drop for Turn {
    fn drop(&mut self) {
        self.0.copying.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.1);
    }
}

impl App {
    /// Nomor sumber "My files", kalau sudah ada.
    pub fn files(&self) -> Option<i64> {
        self.store.sources().ok()?.into_iter().find(|s| s.kind == "uploads").map(|s| s.id)
    }

    /// Keadaan satu salinan untuk antarmuka.
    pub fn copy_view(&self, c: &Copy) -> Value {
        let card = self.store.card(c.card).ok();
        let files = self.files();
        let table = c.name.as_ref().and_then(|n| self.store.meta().tables.values().find(|t| Some(t.db_id) == files && &t.name == n).map(|t| t.id));
        json!({
            "card": c.card,
            "name": card.as_ref().map(|c| c.name.clone()),
            "source": card.as_ref().and_then(|c| self.store.source(c.ask.db()).ok()).map(|s| s.name),
            "table": table,
            "at": c.at,
            "rows": c.rows,
            "error": c.error,
            "tried": c.tried,
            // Pertanyaannya sudah diubah sejak disalin, jadi isinya belum tentu cocok lagi.
            "stale": c.ask.is_some() && card.as_ref().and_then(|c| serde_json::to_string(&c.ask).ok()) != c.ask,
            "busy": self.copying.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&c.card),
        })
    }

    /// Salinan yang dibaca sebuah hasil, supaya umur datanya bisa ditampilkan.
    pub async fn copies_read(&self, ask: &Ask, sql: &str) -> Vec<Value> {
        let files = self.files();
        let (mut all, mut origins) = (self.store.copies().unwrap_or_default(), self.store.origins().unwrap_or_default());
        all.retain(|c| c.at.is_some());
        origins.retain(|o| o.at.is_some());
        if files != Some(ask.db()) || (all.is_empty() && origins.is_empty()) {
            return vec![];
        }
        let (path, sql) = (self.uploads_path(), sql.to_string());
        let names = tokio::task::spawn_blocking(move || duck::tables(&path, &sql)).await.unwrap_or_default();
        let read = |n: &str| names.iter().any(|x| x.eq_ignore_ascii_case(n));
        all.retain(|c| c.name.as_deref().is_some_and(read));
        let meta = self.store.meta();
        let label = |n: &str| meta.tables.values().find(|t| Some(t.db_id) == files && t.name.eq_ignore_ascii_case(n)).map(|t| (t.id, &t.label));
        let origins = origins.iter().filter(|o| read(&o.name)).filter_map(|o| label(&o.name).map(|(id, name)| json!({ "table": id, "name": name, "file": o.file, "at": o.at, "many": o.many })));
        all.iter()
            .map(|c| {
                let v = self.copy_view(c);
                json!({ "card": c.card, "name": v["name"], "source": v["source"], "at": c.at })
            })
            .chain(origins)
            .collect()
    }

    /// Salin hasil pertanyaan ini ke "My files", atau perbarui salinan yang sudah ada.
    pub async fn keep_copy(self: &Arc<App>, id: i64) -> Res<()> {
        let card = self.store.card(id)?;
        if self.store.source(card.ask.db())?.kind == "uploads" {
            return Err(Fail::new("This peek already reads files on this computer, so it doesn't need a copy."));
        }
        let (stop, stopped) = oneshot::channel();
        {
            let mut busy = self.copying.lock().unwrap_or_else(|e| e.into_inner());
            if busy.contains_key(&id) {
                return Err(Fail::new("This copy is already being updated."));
            }
            busy.insert(id, Some(stop));
        }
        let turn = Turn(self.clone(), id);
        self.store.copy_on(id)?;
        // Berjalan sendiri, supaya tetap selesai walau halamannya ditutup.
        let work = tokio::spawn(async move {
            let app = &turn.0;
            let out = app.make_copy(&card, stopped).await;
            if let Err(e) = out.as_ref().map_err(|e| (e.message != STOPPED).then_some(e))
                && let Some(e) = e
            {
                let _ = app.store.copy_failed(id, e);
            }
            tokio::task::spawn_blocking(crate::desk::release_memory);
            out
        });
        work.await.map_err(|e| Fail::with("Copying stopped unexpectedly.", e))?
    }

    async fn make_copy(self: &Arc<App>, card: &Card, stopped: oneshot::Receiver<()>) -> Res<()> {
        let stop = || Fail::new(STOPPED);
        // Umurnya dihitung sejak datanya mulai dibaca, bukan sejak selesai.
        let at = Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let r = self.prepare(&card.ask, &Extra::default(), Some(ROWS))?;
        let mut job = self.job(&r);
        job.timeout = job.timeout.max(TIME);
        let known = match (&r.cols, r.dialect) {
            (None, Dialect::Sqlite) => Known::Loose,
            (None, Dialect::Oracle) => Known::Oracle,
            _ => Known::Sure,
        };
        let part = Part(self.dir.join(format!("copy-{}.part", card.id)));
        let s = tokio::select! {
            s = fetch(r.engine, job, part, known) => s?,
            _ = stopped => return Err(stop()),
        };

        let _turn = self.uploads.lock().await;
        // Selama datanya diambil, salinannya bisa saja sudah dimatikan atau pertanyaannya dihapus.
        let Some(old) = self.store.copy(card.id)? else { return Err(stop()) };
        let source = self.uploads_source()?;
        let (path, want, first) = (self.uploads_path(), import::slug(&card.name), old.name.is_none());
        let new = Copy { at: Some(at), rows: Some(s.rows), ask: Some(serde_json::to_string(&card.ask)?), cols: s.cols.clone(), error: None, ..old.clone() };
        let app = self.clone();
        let (name, s) = tokio::task::spawn_blocking(move || {
            let made = put(&path, &s, old.name.as_deref(), &want, |name| app.store.copy_set(&Copy { name: Some(name.into()), ..new }));
            // Kalau tabelnya batal berganti, catatan lamanya dikembalikan.
            if made.is_err() {
                let _ = app.store.copy_set(&old);
            }
            made.map(|n| (n, s))
        })
        .await
        .map_err(|e| Fail::with("Copying stopped unexpectedly.", e))??;
        self.forget_results(Some(source)).await;
        // Mulai di sini datanya sudah berganti, jadi yang gagal bukan lagi penyalinannya. Susunan tabelnya dibaca ulang saja.
        if let Err(e) = self.learn(card, source, &name, &s.cols, first).await {
            eprintln!("  The copied table \"{name}\" could not be read yet: {e}");
            let (app, card, mine) = (self.clone(), card.clone(), self.store.copy(card.id).ok().flatten().and_then(|c| c.at));
            tokio::spawn(async move {
                let _turn = app.uploads.lock().await;
                if let Err(e) = match app.sync(source).await {
                    // Kalau sementara itu sudah disalin lagi, judul dari salinan yang ini sudah kedaluwarsa.
                    Ok(()) if app.store.copy(card.id).ok().flatten().is_none_or(|c| c.at != mine) => Ok(()),
                    Ok(()) => app.dress(&card, source, &name, &s.cols, first),
                    e => e,
                } {
                    eprintln!("  The copied table \"{name}\" still can't be read: {e}");
                }
            });
        }
        Ok(())
    }

    /// Kenali tabel salinan yang baru berganti isi.
    async fn learn(&self, card: &Card, source: i64, name: &str, cols: &[OutCol], first: bool) -> Res<()> {
        let (_, e) = self.engine(source)?;
        sync::touch(&self.store, e, source, Some(name), self.tz()).await?;
        self.dress(card, source, name, cols, first)
    }

    /// Beri tabel salinannya judul dan nama kolom yang sama dengan pertanyaannya.
    fn dress(&self, card: &Card, source: i64, name: &str, cols: &[OutCol], first: bool) -> Res<()> {
        let meta = self.store.meta();
        let Some(t) = meta.tables.values().find(|t| t.db_id == source && t.name == name) else { return Ok(()) };
        if first {
            self.store.edit_table(t.id, &json!({ "label": free_label(&meta, source, t.id, &card.name) }))?;
        }
        for c in cols {
            // Yang judulnya sudah diganti sendiri tidak disentuh.
            let Some(f) = t.fields.iter().find(|f| f.name == c.name && f.label == sync::humanize(&f.name)) else { continue };
            if !c.label.trim().is_empty() && c.label != f.label && c.label != c.name {
                self.store.edit_field(f.id, &json!({ "label": c.label }))?;
            }
            if c.semantic.is_some() && c.semantic != f.semantic && f.semantic.is_none() {
                self.store.edit_field(f.id, &json!({ "semantic": c.semantic }))?;
            }
        }
        Ok(())
    }

    /// Hentikan penyalinan yang sedang mengambil data. Salinan yang lama, kalau ada, tetap dipakai.
    pub fn stop_copy(&self, id: i64) {
        if let Some(stop) = self.copying.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&id).and_then(Option::take) {
            let _ = stop.send(());
        }
    }

    /// Hentikan penyalinannya kalau sedang berjalan, lalu hapus salinannya dari komputer ini.
    pub async fn drop_copy(self: &Arc<App>, id: i64) -> Res<()> {
        self.stop_copy(id);
        let _turn = self.uploads.lock().await;
        let Some(c) = self.store.copy(id)? else { return Ok(()) };
        if let (Some(name), Some(source)) = (c.name, self.files()) {
            let path = self.uploads_path();
            tokio::task::spawn_blocking(move || import::drop_table(&path, &name)).await.map_err(|e| Fail::with("The copy could not be deleted.", e))??;
            self.store.copy_off(id)?;
            self.forget_results(Some(source)).await;
            let (_, e) = self.engine(source)?;
            return sync::touch(&self.store, e, source, None, self.tz()).await;
        }
        self.store.copy_off(id)
    }

    /// Hapus salinan yang pertanyaannya sudah dihapus permanen.
    pub async fn tidy_copies(self: &Arc<App>) {
        for c in self.store.copies().unwrap_or_default() {
            if self.store.card(c.card).is_err_and(|e| e.status == 404)
                && let Err(e) = self.drop_copy(c.card).await
            {
                eprintln!("  The copy of a deleted peek could not be removed yet: {e}");
            }
        }
    }

    /// Judul tabelnya mengikuti nama pertanyaannya, selama judul itu belum diganti sendiri.
    pub fn rename_copy(&self, id: i64, old: &str, new: &str) -> Res<()> {
        let (Some(files), Some(name)) = (self.files(), self.store.copy(id)?.and_then(|c| c.name)) else { return Ok(()) };
        let meta = self.store.meta();
        match meta.tables.values().find(|t| t.db_id == files && t.name == name && t.label == old) {
            Some(t) if old != new => self.store.edit_table(t.id, &json!({ "label": free_label(&meta, files, t.id, new) })),
            _ => Ok(()),
        }
    }

    /// Sisa penyalinan yang terputus karena Tilik ditutup.
    pub fn sweep_copies(&self) {
        for f in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            if name.starts_with("copy-") && (name.ends_with(".part") || name.ends_with(".part.wal")) {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }
}

/// Ambil seluruh hasilnya dari database asal. Kalau ditinggalkan di tengah jalan, kuerinya ikut dihentikan.
async fn fetch(engine: Arc<Engine>, job: Job, part: Part, known: Known) -> Res<Stage> {
    let gone = |e| Fail::with("Copying stopped unexpectedly.", e);
    let (mut rx, query) = stream(engine, job);
    let (send, get) = mpsc::channel::<Msg>(4);
    let write = tokio::task::spawn_blocking(move || {
        let made = stage(part, known, get);
        // Kalau salinannya dihentikan, tidak ada lagi yang menunggu pekerjaan ini, jadi memorinya dilepas di sini.
        crate::desk::release_memory();
        made
    });
    while let Some(m) = rx.recv().await {
        if send.send(m).await.is_err() {
            break;
        }
    }
    drop((send, rx));
    // Kalau berkasnya yang gagal ditulis, itu yang dilaporkan, bukan kuerinya yang jadi terhenti karenanya.
    let made = write.await.map_err(gone)??;
    if query.await.map_err(gone)?? {
        return Err(Fail::new("The result has more than 5 million rows, which is too many to copy. Narrow it down with a filter, or summarize it first."));
    }
    made.ok_or_else(|| Fail::new("There is no result to copy."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drivers::ConnSpec;
    use crate::last::Last;
    use crate::query::Native;

    fn shape(ty: Ty, known: Known, vals: &[Value]) -> Option<Kind> {
        let mut s = Shape::new(ty, known);
        vals.iter().for_each(|v| s.see(v));
        s.end()
    }

    #[test]
    fn columns_take_the_narrowest_type_that_keeps_every_value() {
        use Known::*;
        let cases = [
            (Ty::Int, Sure, vec![json!(1), json!(null)], Some(Kind::Int)),
            (Ty::Int, Sure, vec![json!(1), json!("123456789012345678901")], Some(Kind::Huge)),
            (Ty::Int, Loose, vec![json!(1), json!(2.5)], Some(Kind::Num)),
            (Ty::Int, Loose, vec![json!(1), json!("many")], None),
            (Ty::Float, Sure, vec![json!(1), json!(2)], Some(Kind::Num)),
            (Ty::Float, Oracle, vec![json!(1), json!(2)], Some(Kind::Int)),
            (Ty::Float, Oracle, vec![json!(1), json!("12345678901234567890.5")], Some(Kind::Num)),
            (Ty::Float, Oracle, vec![json!(null)], Some(Kind::Num)),
            (Ty::Datetime, Oracle, vec![json!("2026-01-31")], Some(Kind::Date)),
            (Ty::Datetime, Oracle, vec![json!("2026-01-31"), json!("2026-01-31 08:00:00")], Some(Kind::Moment)),
            (Ty::Datetime, Sure, vec![json!("2026-01-31 08:00:00.123")], Some(Kind::Moment)),
            (Ty::Datetime, Sure, vec![json!("2026-01-31 08:00:00+07:00")], None),
            (Ty::Date, Sure, vec![json!("infinity"), json!("2026-01-31")], Some(Kind::Date)),
            // Bentuknya seperti tanggal, tapi tidak ada jam atau harinya.
            (Ty::Text, Loose, vec![json!("2026-01-31 99:99")], None),
            (Ty::Datetime, Loose, vec![json!("2026-01-31 23:59:60")], None),
            (Ty::Date, Sure, vec![json!("0000-00-00")], None),
            (Ty::Date, Sure, vec![json!("0000-01-01")], None),
            (Ty::Text, Loose, vec![json!("2026-01-31 08:00")], Some(Kind::Moment)),
            (Ty::Time, Sure, vec![json!("23:59:59")], Some(Kind::Time)),
            (Ty::Time, Sure, vec![json!("838:59:59")], None),
            (Ty::Json, Sure, vec![json!("{\"a\":1}")], Some(Kind::Json)),
            (Ty::Json, Sure, vec![json!("{oops")], None),
            // Angka yang ditulis sebagai teks, misalnya nomor telepon, tetap teks.
            (Ty::Text, Loose, vec![json!("0812")], None),
            (Ty::Text, Sure, vec![json!("2026-01-31")], None),
            (Ty::Unknown, Loose, vec![json!("2026-01-31")], Some(Kind::Date)),
            (Ty::Unknown, Loose, vec![json!(7), json!(7.5)], Some(Kind::Num)),
            (Ty::Unknown, Loose, vec![], None),
        ];
        for (ty, known, vals, want) in cases {
            assert_eq!(shape(ty, known, &vals), want, "{ty:?} {vals:?}");
        }
    }

    struct Place(PathBuf);
    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Tilik dengan satu database SQLite berisi `jual`.
    fn place(name: &str) -> (Place, Arc<App>, i64) {
        let dir = std::env::temp_dir().join(format!("tilik-copies-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        change(&dir, "CREATE TABLE jual(id INTEGER, kota TEXT, total REAL, hari TEXT, lunas BOOLEAN);
             INSERT INTO jual VALUES(1, 'Medan', 10.5, '2026-01-31', 1), (2, 'Bandung', 7, '2026-02-01', 0), (3, 'O''Hara \"x\"', NULL, NULL, NULL);");
        let app = Arc::new(App::new(Store::memory().unwrap(), Last::none(), dir.clone()));
        let db = app.store.add_source("Toko", Dialect::Sqlite, &ConnSpec { path: Some(dir.join("toko.db").to_string_lossy().into_owned()), ..Default::default() }, "user").unwrap();
        (Place(dir), app, db)
    }
    fn change(dir: &Path, sql: &str) {
        rusqlite::Connection::open(dir.join("toko.db")).unwrap().execute_batch(sql).unwrap();
    }
    fn native(db: i64, sql: &str) -> Ask {
        Ask::Native(Native { db, sql: sql.into(), vars: Default::default() })
    }
    fn save(app: &App, id: i64, name: &str, ask: Ask) -> i64 {
        app.store
            .save_card(&Card { id, name: name.into(), description: None, folder_id: None, ask, viz: json!({}), cols: vec![], created_at: String::new(), updated_at: String::new(), trashed_at: None })
            .unwrap()
    }
    async fn rows(app: &App, db: i64, sql: &str) -> Vec<Vec<Value>> {
        app.run(&native(db, sql), &Extra::default()).await.unwrap().rows.rows
    }

    #[tokio::test]
    async fn a_copy_is_read_like_a_table_and_changes_only_when_asked() {
        let (at, app, db) = place("life");
        let id = save(&app, 0, "Jual per kota", native(db, "SELECT id, kota, total AS \"Total (Rp)\", hari, lunas, 1 AS ID FROM jual"));
        app.keep_copy(id).await.unwrap();
        let files = app.files().unwrap();
        let c = app.store.copy(id).unwrap().unwrap();
        assert_eq!((c.name.as_deref(), c.rows, c.error), (Some("jual_per_kota"), Some(3), None));
        assert_eq!(c.cols.iter().map(|c| (c.name.as_str(), c.ty)).collect::<Vec<_>>(), [("id", Ty::Int), ("kota", Ty::Text), ("Total (Rp)", Ty::Float), ("hari", Ty::Date), ("lunas", Ty::Bool), ("ID_2", Ty::Int)]);

        // Tabelnya terdaftar di "My files" dengan judul pertanyaannya.
        let table = || app.store.meta().tables.values().find(|t| t.db_id == files && t.name == "jual_per_kota").cloned().unwrap();
        let t = table();
        assert_eq!((t.label.as_str(), t.name.as_str(), t.row_count), ("Jual per kota", "jual_per_kota", Some(3)));

        // Bisa digabung dengan tabel unggahan, lewat nomornya maupun nama tabelnya.
        duck::write(&app.uploads_path(), |c| Ok(c.execute_batch("CREATE TABLE target(kota VARCHAR, n BIGINT); INSERT INTO target VALUES('Medan', 5)")?)).unwrap();
        let sql = format!("SELECT t.n, j.\"Total (Rp)\", j.hari FROM target t JOIN {{{{#{id}-jual}}}} j ON j.kota = t.kota");
        let a = app.run(&native(files, &sql), &Extra::default()).await.unwrap();
        assert_eq!(a.rows.rows, [[json!(5), json!(10.5), json!("2026-01-31")]]);
        assert_eq!((a.copies.len(), &a.copies[0]["name"], &a.copies[0]["source"], &a.copies[0]["at"]), (1, &json!("Jual per kota"), &json!("Toko"), &json!(c.at)));
        let a = app.run(&native(files, "SELECT COUNT(*) FROM Jual_Per_Kota -- target"), &Extra::default()).await.unwrap();
        assert_eq!((a.rows.rows[0][0].clone(), a.copies.len()), (json!(3), 1));
        // Yang tidak membaca salinan tidak menyebutnya.
        assert!(app.run(&native(files, "SELECT 'jual_per_kota' AS jual_per_kota FROM target"), &Extra::default()).await.unwrap().copies.is_empty());
        assert!(app.run(&native(db, "SELECT 1"), &Extra::default()).await.unwrap().copies.is_empty());

        // Pertanyaannya sendiri tetap membaca databasenya. Salinannya baru berubah kalau diperbarui.
        change(&at.0, "INSERT INTO jual VALUES(4, 'Solo', 1, '2026-02-02', 1)");
        assert_eq!(app.run(&app.store.card(id).unwrap().ask, &Extra::default()).await.unwrap().rows.rows.len(), 4);
        assert_eq!(rows(&app, files, "SELECT COUNT(*) FROM jual_per_kota").await, [[json!(3)]]);
        app.keep_copy(id).await.unwrap();
        assert_eq!(rows(&app, files, "SELECT COUNT(*), SUM(id) FROM jual_per_kota").await, [[json!(4), json!(10)]]);
        assert_eq!((table().id, table().row_count), (t.id, Some(4)));

        // Pembaruan yang gagal tidak mengganggu salinan yang lama.
        save(&app, id, "Jual per kota", native(db, "SELECT tidak_ada FROM jual"));
        assert_eq!(app.copy_view(&app.store.copy(id).unwrap().unwrap())["stale"], json!(true));
        assert!(app.keep_copy(id).await.is_err());
        let c = app.store.copy(id).unwrap().unwrap();
        assert!(c.error.unwrap().contains("tidak_ada") && c.rows == Some(4));
        assert_eq!(rows(&app, files, "SELECT COUNT(*) FROM jual_per_kota").await, [[json!(4)]]);

        // Kolom yang berubah ikut berubah, dan pesan gagalnya hilang.
        save(&app, id, "Jual per kota", native(db, "SELECT kota FROM jual WHERE 1 = 0"));
        app.keep_copy(id).await.unwrap();
        let c = app.store.copy(id).unwrap().unwrap();
        assert_eq!((c.error, c.rows, c.cols.len(), table().fields.len()), (None, Some(0), 1, 1));

        app.rename_copy(id, "Jual per kota", "Penjualan").unwrap();
        assert_eq!(table().label, "Penjualan");

        app.drop_copy(id).await.unwrap();
        assert!(app.store.copy(id).unwrap().is_none());
        assert!(app.store.meta().tables.values().all(|t| t.db_id != files || t.name != "jual_per_kota"));
        assert!(app.run(&native(files, "SELECT * FROM jual_per_kota"), &Extra::default()).await.is_err());
        let e = app.run(&native(files, &format!("SELECT * FROM {{{{#{id}}}}} x")), &Extra::default()).await.err().unwrap();
        assert!(e.message.contains("Keep a copy"), "{}", e.message);
        assert!(std::fs::read_dir(&at.0).unwrap().flatten().all(|f| !f.file_name().to_string_lossy().contains(".part")));
    }

    #[tokio::test]
    async fn copies_disappear_with_their_peek() {
        let (_at, app, db) = place("gone");
        let a = save(&app, 0, "Satu", native(db, "SELECT id FROM jual"));
        let b = save(&app, 0, "satu!", native(db, "SELECT kota FROM jual"));
        for id in [a, b] {
            app.keep_copy(id).await.unwrap();
        }
        // Nama tabel yang sama dibedakan.
        assert_eq!(app.store.copies().unwrap().into_iter().filter_map(|c| c.name).collect::<Vec<_>>(), ["satu", "satu_2"]);
        app.store.trash("card", a, true).unwrap();
        app.tidy_copies().await;
        assert_eq!(app.store.copies().unwrap().len(), 2);
        app.store.purge("card", a).unwrap();
        app.tidy_copies().await;
        assert_eq!(app.store.copies().unwrap().iter().map(|c| c.card).collect::<Vec<_>>(), [b]);
        let files = app.files().unwrap();
        assert!(app.run(&native(files, "SELECT * FROM satu"), &Extra::default()).await.is_err());
        assert_eq!(rows(&app, files, "SELECT COUNT(*) FROM satu_2").await, [[json!(3)]]);

        // Pertanyaan yang membaca "My files" tidak butuh salinan.
        let c = save(&app, 0, "Tiga", native(files, "SELECT 1"));
        assert!(app.keep_copy(c).await.is_err() && app.store.copy(c).unwrap().is_none());
    }

    #[tokio::test]
    async fn a_copy_can_be_stopped_while_it_is_being_made() {
        let (at, app, db) = place("stop");
        let id = save(&app, 0, "Lama", native(db, "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 4000000000) SELECT COUNT(*) FROM n"));
        let run = tokio::spawn({
            let app = app.clone();
            async move { app.keep_copy(id).await }
        });
        while app.copying.lock().unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(app.keep_copy(id).await.unwrap_err().message.contains("already being updated"));
        app.drop_copy(id).await.unwrap();
        assert_eq!(run.await.unwrap().unwrap_err().message, STOPPED);
        assert!(app.store.copy(id).unwrap().is_none() && app.copying.lock().unwrap().is_empty() && app.files().is_none());
        drop(at);
    }

    /// Setiap tipe yang dipilih harus bisa dibaca DuckDB dari teksnya, dan kembali sama persis.
    #[test]
    fn duckdb_reads_back_what_was_written() {
        let (at, ..) = {
            let dir = std::env::temp_dir().join(format!("tilik-copies-types-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            (Place(dir),)
        };
        let vals: [(Ty, Value); 13] = [
            (Ty::Bool, json!(true)),
            (Ty::Int, json!(-42)),
            (Ty::Int, json!("9007199254740993")),
            (Ty::Int, json!("1234567890123456789012345678901234567")),
            (Ty::Float, json!(1e-7)),
            (Ty::Float, json!(0.1)),
            (Ty::Date, json!("0001-01-01")),
            (Ty::Date, json!("infinity")),
            (Ty::Datetime, json!("2026-01-31 23:59:59.123")),
            (Ty::Datetime, json!("-infinity")),
            (Ty::Time, json!("08:05:09")),
            (Ty::Json, json!("{\"a\": [1, null]}")),
            (Ty::Text, json!("baris\nbaru, 'kutip' \"ganda\" é 😀")),
        ];
        let (tx, rx) = mpsc::channel(4);
        tx.try_send(Msg::Cols(vals.iter().enumerate().map(|(i, v)| OutCol::plain(&format!("k{i}"), v.0)).collect())).ok().unwrap();
        tx.try_send(Msg::Rows(vec![vals.iter().map(|v| v.1.clone()).collect(), vec![Value::Null; vals.len()]])).ok().unwrap();
        drop(tx);
        let s = stage(Part(at.0.join("copy-1.part")), Known::Sure, rx).unwrap().unwrap();
        assert_eq!(s.cols.iter().map(|c| c.ty).collect::<Vec<_>>(), vals.iter().map(|v| v.0).collect::<Vec<_>>());
        let path = at.0.join("it's mine.duckdb");
        assert_eq!(put(&path, &s, None, "all", |_| Ok(())).unwrap(), "all");
        // Salinan yang batal dicatat tidak mengubah tabelnya.
        let (tx, rx) = mpsc::channel(4);
        tx.try_send(Msg::Cols(vec![OutCol::plain("lain", Ty::Int)])).ok().unwrap();
        drop(tx);
        let other = stage(Part(at.0.join("copy-2.part")), Known::Sure, rx).unwrap().unwrap();
        assert_eq!(put(&path, &other, Some("all"), "all", |_| Err(Fail::new("penuh"))).unwrap_err().message, "penuh");
        let e = Arc::new(Engine::new(Dialect::Duckdb, &ConnSpec { path: Some(path.to_string_lossy().into_owned()), ..Default::default() }));
        let job = Job { sql: "SELECT * FROM \"all\"".into(), params: vec![], hints: None, max_rows: 9, timeout: Duration::from_secs(20), tz: chrono_tz::Tz::UTC };
        let got = tokio::runtime::Runtime::new().unwrap().block_on(crate::drivers::collect(e, job)).unwrap();
        assert_eq!(got.cols.iter().map(|c| c.ty).collect::<Vec<_>>(), vals.iter().map(|v| v.0).collect::<Vec<_>>());
        assert_eq!(got.rows, [vals.iter().map(|v| v.1.clone()).collect::<Vec<_>>(), vec![Value::Null; vals.len()]]);
        // Bentuk jam yang diterima `fits` juga harus diterima DuckDB.
        for t in ["2026-01-31T08:00:00", "2026-01-31T08:00:00.5Z", "2026-01-31", "2026-01-31 08:00", "2026-01-31 08:00:00.123456"] {
            assert!(Kind::Moment.fits(&json!(t)));
            duck::read(&path, |c| Ok(c.query_row(&format!("SELECT CAST('{t}' AS TIMESTAMP)::VARCHAR"), [], |r| r.get::<_, String>(0))?)).unwrap();
        }
    }
}
