//! Sambungan ke berkas DuckDB. Pembaca membuka berkasnya baca-saja dan berbagi satu salinan selama masih dipakai.
//! Penulis (hanya untuk berkas unggahan milik Tilik) menunggu sampai semua pembaca selesai.
use super::{BATCH, ConnSpec, Job, Msg, RawCol, RawTable, Tx, apply_hints, hex, postgres::show, too_slow, write_blocked};
use crate::types::{Fail, OutCol, Res, Ty, json_decimal, json_float, json_int};
use chrono::{DateTime, NaiveDate, NaiveTime, TimeDelta, Utc};
use chrono_tz::Tz;
use duckdb::core::{LogicalTypeHandle, LogicalTypeId as Id};
use duckdb::types::{TimeUnit, ValueRef};
use duckdb::{Connection, Statement, ffi};
use serde_json::Value;
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, RwLock, Weak, mpsc};
use std::time::{Duration, Instant};

pub struct Db {
    path: PathBuf,
}

/// Pegangan database dari DuckDB sendiri. Dibutuhkan untuk memeriksa SQL tanpa menjalankannya.
struct RawDb(ffi::duckdb_database);
// SAFETY: DuckDB mengizinkan satu database dipakai dari banyak utas. Pegangan ini hanya dipakai untuk membuat sambungan.
unsafe impl Send for RawDb {}
unsafe impl Sync for RawDb {}
impl Drop for RawDb {
    fn drop(&mut self) {
        // SAFETY: pegangan ini berasal dari duckdb_open_ext dan ditutup sekali.
        unsafe { ffi::duckdb_close(&mut self.0) }
    }
}

struct RawConn(ffi::duckdb_connection);
impl Drop for RawConn {
    fn drop(&mut self) {
        // SAFETY: sambungan ini dibuat duckdb_connect dan diputus sekali.
        unsafe { ffi::duckdb_disconnect(&mut self.0) }
    }
}

/// Folder untuk hasil sementara kueri besar, dibuang setelah berkasnya ditutup.
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Satu berkas yang sedang terbuka. Urutan isinya menentukan urutan penutupannya.
struct Opened {
    conn: Mutex<Connection>,
    db: RawDb,
    _temp: Temp,
}

/// Pengatur giliran satu berkas: banyak pembaca, atau satu penulis.
#[derive(Default)]
struct Gate {
    turn: RwLock<()>,
    live: Mutex<Weak<Opened>>,
}

fn gate(path: &Path) -> &'static Gate {
    static ALL: LazyLock<Mutex<HashMap<PathBuf, &'static Gate>>> = LazyLock::new(Mutex::default);
    let key = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    ALL.lock().unwrap_or_else(|e| e.into_inner()).entry(key).or_insert_with(|| Box::leak(Box::default()))
}

fn text_of(e: &duckdb::Error) -> String {
    match e {
        duckdb::Error::DuckDBFailure(_, Some(m)) => m.clone(),
        _ => e.to_string(),
    }
}

fn cannot_open(path: &Path, m: String) -> Fail {
    let mut head = [0u8; 16];
    let _ = std::fs::File::open(path).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head));
    if &head == b"SQLite format 3\0" {
        Fail::new("This file is not a DuckDB database. It is a SQLite database, so choose SQLite instead.")
    } else if m.contains("not a valid DuckDB database") {
        Fail::new("This file is not a DuckDB database.")
    } else if m.contains("Could not set lock") || m.contains("being used by another process") {
        Fail::with("Another program is using this DuckDB file. Close it there, then try again.", path.display())
    } else if m.contains("encrypted") {
        Fail::new("This DuckDB file is encrypted, so Tilik can't open it.")
    } else {
        Fail::with("The DuckDB file can't be opened.", m)
    }
}

/// Buka berkasnya. Berkas lain, internet, dan ekstensi tambahan ditutup untuk semua kueri.
fn open(path: &Path, write: bool) -> Res<Opened> {
    open_as(path, write, false)
}

/// `reach` membolehkan berkas lain ikut dibuka. Hanya untuk SQL yang seluruhnya ditulis Tilik sendiri.
fn open_as(path: &Path, write: bool, reach: bool) -> Res<Opened> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    // Hasil sementara ditaruh di folder sistem, bukan di sebelah berkas pengguna.
    let temp = Temp(std::env::temp_dir().join(format!("tilik-duckdb-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))));
    let text = |s: &str| CString::new(s).map_err(|_| Fail::new("The file location contains a character that can't be used."));
    let options = [
        ("access_mode", if write { "READ_WRITE" } else { "READ_ONLY" }),
        // Harus sebelum akses luar ditutup, karena setelah itu foldernya tidak bisa diganti lagi.
        ("temp_directory", &temp.0.to_string_lossy()),
        ("enable_external_access", if reach { "true" } else { "false" }),
        ("autoinstall_known_extensions", "false"),
        ("autoload_known_extensions", "false"),
    ];
    let name = text(&path.to_string_lossy())?;
    let mut db = RawDb(std::ptr::null_mut());
    // SAFETY: setelan dibuat, dipakai, lalu dilepas di sini. Pesan kesalahan dilepas setelah disalin.
    unsafe {
        let mut config: ffi::duckdb_config = std::ptr::null_mut();
        let made = ffi::duckdb_create_config(&mut config) == ffi::DuckDBSuccess;
        let refused = options.iter().find(|(k, v)| !made || ffi::duckdb_set_config(config, text(k).unwrap_or_default().as_ptr(), text(v).unwrap_or_default().as_ptr()) != ffi::DuckDBSuccess);
        if let Some((k, _)) = refused {
            ffi::duckdb_destroy_config(&mut config);
            return Err(cannot_open(path, format!("The setting {k} was refused.")));
        }
        let mut message: *mut std::ffi::c_char = std::ptr::null_mut();
        let opened = ffi::duckdb_open_ext(name.as_ptr(), &mut db.0, config, &mut message) == ffi::DuckDBSuccess;
        ffi::duckdb_destroy_config(&mut config);
        let why = if message.is_null() { String::new() } else { CStr::from_ptr(message).to_string_lossy().into_owned() };
        ffi::duckdb_free(message.cast());
        if !opened {
            return Err(cannot_open(path, why));
        }
    }
    // SAFETY: `db` hidup lebih lama dari sambungan ini, karena keduanya disimpan bersama.
    let conn = unsafe { Connection::open_from_raw(db.0) }?;
    Ok(Opened { conn: Mutex::new(conn), db, _temp: temp })
}

fn with<T>(path: &Path, f: impl FnOnce(&Opened, &Connection) -> Res<T>) -> Res<T> {
    if !path.is_file() {
        return Err(Fail::new(format!("DuckDB file not found: {}", path.display())));
    }
    let g = gate(path);
    let _turn = g.turn.read().unwrap_or_else(|e| e.into_inner());
    let shared = {
        let mut live = g.live.lock().unwrap_or_else(|e| e.into_inner());
        match live.upgrade() {
            Some(o) => o,
            None => {
                let o = Arc::new(open(path, false)?);
                *live = Arc::downgrade(&o);
                o
            }
        }
    };
    let conn = shared.conn.lock().unwrap_or_else(|e| e.into_inner()).try_clone()?;
    f(&shared, &conn)
}

/// Jalankan `f` dengan sambungan baca-saja.
pub fn read<T>(path: &Path, f: impl FnOnce(&Connection) -> Res<T>) -> Res<T> {
    with(path, |_, c| f(c))
}

/// Isi berkas sementara milik Tilik yang belum dilihat siapa pun, jadi tidak perlu menunggu giliran.
pub fn build<T>(path: &Path, f: impl FnOnce(&Connection) -> Res<T>) -> Res<T> {
    let o = open(path, true)?;
    let c = o.conn.lock().unwrap_or_else(|e| e.into_inner());
    f(&c)
}

/// Ubah berkas milik Tilik. Semua perubahan jadi, atau tidak sama sekali.
pub fn write<T>(path: &Path, f: impl FnOnce(&Connection) -> Res<T>) -> Res<T> {
    change(path, &[], f)
}

/// Sama seperti `write`, dengan isi berkas `part` terbaca sebagai database bernama `part`.
/// `f` hanya boleh menjalankan SQL buatan Tilik sendiri, karena berkas lain sedang bisa dibuka.
pub fn write_from<T>(path: &Path, part: &Path, f: impl FnOnce(&Connection) -> Res<T>) -> Res<T> {
    change(path, &[part], f)
}

/// Sama seperti `write_from`, dengan beberapa berkas sekaligus. Yang pertama bernama `part`, berikutnya `part1`, `part2`, dan seterusnya.
pub fn write_from_all<T>(path: &Path, parts: &[&Path], f: impl FnOnce(&Connection) -> Res<T>) -> Res<T> {
    change(path, parts, f)
}

pub fn part_name(i: usize) -> String {
    if i == 0 { "part".into() } else { format!("part{i}") }
}

fn change<T>(path: &Path, parts: &[&Path], f: impl FnOnce(&Connection) -> Res<T>) -> Res<T> {
    let g = gate(path);
    let end = Instant::now() + Duration::from_secs(30);
    let _turn = loop {
        match g.turn.try_write() {
            Ok(t) => break t,
            Err(std::sync::TryLockError::Poisoned(e)) => break e.into_inner(),
            Err(_) if Instant::now() > end => return Err(Fail::new("Another query is still reading your uploaded files. Wait for it to finish, then try again.")),
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    let o = open_as(path, true, !parts.is_empty())?;
    let c = o.conn.lock().unwrap_or_else(|e| e.into_inner());
    for (i, p) in parts.iter().enumerate() {
        c.execute_batch(&format!("ATTACH '{}' AS {} (READ_ONLY)", p.to_string_lossy().replace('\'', "''"), part_name(i)))?;
    }
    c.execute_batch("BEGIN TRANSACTION")?;
    match f(&c) {
        Ok(v) => {
            c.execute_batch("COMMIT")?;
            Ok(v)
        }
        Err(e) => {
            let _ = c.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

/// Nama tabel yang dibaca sebuah kueri, menurut DuckDB sendiri. Kosong kalau kuerinya tidak bisa dibaca.
pub fn tables(path: &Path, sql: &str) -> Vec<String> {
    let Ok(text) = CString::new(sql.trim_end_matches(|x: char| x.is_whitespace() || x == ';')) else { return vec![] };
    let names = with(path, |o, _| {
        let mut raw = RawConn(std::ptr::null_mut());
        let mut out = vec![];
        // SAFETY: semua penunjuk berasal dari DuckDB, dipakai selama `raw` masih hidup, lalu dilepas sekali.
        unsafe {
            if ffi::duckdb_connect(o.db.0, &mut raw.0) != ffi::DuckDBSuccess {
                return Ok(out);
            }
            let mut list = ffi::duckdb_get_table_names(raw.0, text.as_ptr(), false);
            if !list.is_null() {
                for i in 0..ffi::duckdb_get_list_size(list) {
                    let mut item = ffi::duckdb_get_list_child(list, i);
                    let name = ffi::duckdb_get_varchar(item);
                    if !name.is_null() {
                        out.push(CStr::from_ptr(name).to_string_lossy().into_owned());
                        ffi::duckdb_free(name.cast());
                    }
                    ffi::duckdb_destroy_value(&mut item);
                }
                ffi::duckdb_destroy_value(&mut list);
            }
        }
        Ok(out)
    });
    names.unwrap_or_default()
}

/// Jenis kolom dari tulisan tipenya, misalnya `DECIMAL(12,2)` atau `VARCHAR[]`.
pub fn kind_of(t: &str) -> Ty {
    let t = t.to_uppercase();
    if t.ends_with(']') {
        return Ty::Other;
    }
    match t.split('(').next().unwrap_or_default().trim() {
        "BOOLEAN" => Ty::Bool,
        "TINYINT" | "SMALLINT" | "INTEGER" | "BIGINT" | "HUGEINT" | "UTINYINT" | "USMALLINT" | "UINTEGER" | "UBIGINT" | "UHUGEINT" => Ty::Int,
        "FLOAT" | "DOUBLE" | "DECIMAL" => Ty::Float,
        "VARCHAR" | "UUID" | "ENUM" => Ty::Text,
        "DATE" => Ty::Date,
        "TIMESTAMP" | "TIMESTAMP_S" | "TIMESTAMP_MS" | "TIMESTAMP_NS" | "TIMESTAMP WITH TIME ZONE" => Ty::Datetime,
        "TIME" | "TIME_NS" | "TIME WITH TIME ZONE" => Ty::Time,
        "JSON" => Ty::Json,
        "BLOB" => Ty::Binary,
        _ => Ty::Other,
    }
}

/// Jenis kolom hasil kueri, dan apakah isinya bisa dibaca langsung.
fn kind_of_result(t: &LogicalTypeHandle) -> (Ty, bool) {
    match t.id() {
        Id::Boolean => (Ty::Bool, true),
        Id::Tinyint | Id::Smallint | Id::Integer | Id::Bigint | Id::Hugeint | Id::UTinyint | Id::USmallint | Id::UInteger | Id::UBigint | Id::UHugeint | Id::IntegerLiteral => (Ty::Int, true),
        Id::Float | Id::Double | Id::Decimal => (Ty::Float, true),
        Id::Varchar if t.get_alias().is_some_and(|a| a.eq_ignore_ascii_case("json")) => (Ty::Json, true),
        Id::Varchar | Id::StringLiteral | Id::Enum | Id::Uuid => (Ty::Text, true),
        Id::Date => (Ty::Date, true),
        Id::Timestamp | Id::TimestampS | Id::TimestampMs | Id::TimestampNs | Id::TimestampTZ => (Ty::Datetime, true),
        Id::Time => (Ty::Time, true),
        Id::TimeTZ | Id::TimeNs => (Ty::Time, false),
        Id::Blob => (Ty::Binary, true),
        Id::SqlNull => (Ty::Unknown, true),
        _ => (Ty::Other, false),
    }
}

/// Daftar, struct, dan peta ditulis sebagai JSON. Tipe lain memakai tulisan DuckDB sendiri.
fn as_text(t: &LogicalTypeHandle, col: &str) -> String {
    match t.id() {
        Id::List | Id::Array | Id::Struct | Id::Map | Id::Union => format!("CAST(to_json({col}) AS VARCHAR)"),
        _ => format!("CAST({col} AS VARCHAR)"),
    }
}

fn moment(unit: TimeUnit, n: i64, tz: Option<Tz>) -> Value {
    match n {
        i64::MAX => return Value::from("infinity"),
        n if n <= -i64::MAX => return Value::from("-infinity"),
        _ => {}
    }
    let t = match unit {
        TimeUnit::Second => DateTime::from_timestamp(n, 0),
        TimeUnit::Millisecond => DateTime::from_timestamp_millis(n),
        TimeUnit::Microsecond => DateTime::from_timestamp_micros(n),
        TimeUnit::Nanosecond => Some(DateTime::from_timestamp_nanos(n)),
    };
    t.map(|t: DateTime<Utc>| Value::from(show(tz.map_or(t.naive_utc(), |z| t.with_timezone(&z).naive_local())))).unwrap_or(Value::Null)
}

fn cell(v: ValueRef<'_>, tz: Option<Tz>) -> Value {
    let big = |n: Option<i64>, s: String| n.map_or(Value::String(s), json_int);
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Boolean(b) => Value::Bool(b),
        ValueRef::TinyInt(n) => Value::from(n),
        ValueRef::SmallInt(n) => Value::from(n),
        ValueRef::Int(n) => Value::from(n),
        ValueRef::BigInt(n) => json_int(n),
        ValueRef::HugeInt(n) => big(n.try_into().ok(), n.to_string()),
        ValueRef::UHugeInt(n) => big(n.try_into().ok(), n.to_string()),
        ValueRef::UTinyInt(n) => Value::from(n),
        ValueRef::USmallInt(n) => Value::from(n),
        ValueRef::UInt(n) => Value::from(n),
        ValueRef::UBigInt(n) => big(n.try_into().ok(), n.to_string()),
        ValueRef::Float(n) => json_decimal(&n.to_string()),
        ValueRef::Double(n) => json_float(n),
        ValueRef::Decimal(d) => json_decimal(&d.to_string()),
        ValueRef::Timestamp(unit, n) => moment(unit, n, tz),
        ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) | ValueRef::Geometry(b) => hex(b),
        ValueRef::Date32(i32::MAX) => Value::from("infinity"),
        ValueRef::Date32(d) if d <= -i32::MAX => Value::from("-infinity"),
        ValueRef::Date32(d) => NaiveDate::from_ymd_opt(1970, 1, 1)
            .and_then(|e| e.checked_add_signed(TimeDelta::days(d as i64)))
            .map_or(Value::Null, |d| Value::from(d.format("%Y-%m-%d").to_string())),
        ValueRef::Time64(unit, n) => Value::from(NaiveTime::MIN.overflowing_add_signed(TimeDelta::microseconds(unit.to_micros(n))).0.format("%H:%M:%S").to_string()),
        v @ ValueRef::Enum(..) => v.as_str().map_or(Value::Null, Value::from),
        other => Value::String(format!("{:?}", other.to_owned())),
    }
}

fn explain(e: duckdb::Error) -> Fail {
    let m = text_of(&e);
    if m.contains("read-only mode") {
        return write_blocked();
    }
    if m.contains("disabled by configuration") {
        return Fail::with("Tilik only reads the DuckDB file itself. Other files and web addresses can't be opened from a query.", m);
    }
    Fail::with("DuckDB rejected this query.", m)
}

/// Periksa SQL sebelum dijalankan: satu perintah saja, dan hanya yang membaca.
fn inspect(o: &Opened, sql: &str) -> Res<()> {
    // Pustakanya menjalankan semua perintah sebelum yang terakhir, jadi jumlahnya dihitung dulu.
    let copy = CString::new(sql).map_err(|_| Fail::new("The SQL contains a character that can't be used."))?;
    let mut raw = RawConn(std::ptr::null_mut());
    let mut list: ffi::duckdb_extracted_statements = std::ptr::null_mut();
    // SAFETY: semua penunjuk berasal dari DuckDB, dipakai selama `raw` masih hidup, lalu dilepas sekali.
    unsafe {
        if ffi::duckdb_connect(o.db.0, &mut raw.0) != ffi::DuckDBSuccess {
            return Err(Fail::new("The DuckDB file can't be opened."));
        }
        let n = ffi::duckdb_extract_statements(raw.0, copy.as_ptr(), &mut list);
        let message = |p: *const std::ffi::c_char| if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into_owned() };
        let out = match n {
            0 => {
                let m = message(ffi::duckdb_extract_statements_error(list));
                Err(if m.is_empty() { Fail::new("Write a SQL query first.") } else { Fail::with("DuckDB rejected this query.", m) })
            }
            1 => {
                let mut st: ffi::duckdb_prepared_statement = std::ptr::null_mut();
                let ok = ffi::duckdb_prepare_extracted_statement(raw.0, list, 0, &mut st) == ffi::DuckDBSuccess;
                let kind = ffi::duckdb_prepared_statement_type(st);
                // Kesalahan tulis dilaporkan lagi waktu disiapkan sungguhan, dengan pesan yang sama.
                let reads = !ok
                    || matches!(
                        kind,
                        ffi::duckdb_statement_type_DUCKDB_STATEMENT_TYPE_SELECT
                            | ffi::duckdb_statement_type_DUCKDB_STATEMENT_TYPE_EXPLAIN
                            | ffi::duckdb_statement_type_DUCKDB_STATEMENT_TYPE_CALL
                            | ffi::duckdb_statement_type_DUCKDB_STATEMENT_TYPE_MULTI
                    );
                ffi::duckdb_destroy_prepare(&mut st);
                if reads { Ok(()) } else { Err(write_blocked()) }
            }
            _ => Err(Fail::new("Run only one SQL statement at a time.")),
        };
        ffi::duckdb_destroy_extracted(&mut list);
        out
    }
}

fn work(path: &Path, job: &Job, tx: &Tx) -> Res<bool> {
    with(path, |o, c| {
        let sql = job.sql.trim_end_matches(|x: char| x.is_whitespace() || x == ';');
        inspect(o, sql)?;
        c.execute_batch(&format!("SET TimeZone = '{}'", job.tz.name())).map_err(explain)?;
        let late = AtomicBool::new(false);
        let handle = c.interrupt_handle();
        let (done, wait) = mpsc::channel::<()>();
        std::thread::scope(|s| {
            // Kueri dihentikan kalau waktunya habis atau tidak ada lagi yang menunggu hasilnya.
            let late = &late;
            s.spawn(move || {
                let end = Instant::now() + job.timeout;
                while let Err(mpsc::RecvTimeoutError::Timeout) = wait.recv_timeout(Duration::from_millis(50)) {
                    let over = Instant::now() > end;
                    if over || tx.is_closed() {
                        late.fetch_or(over, Ordering::Relaxed);
                        handle.interrupt();
                    }
                }
            });
            let out = fetch(c, sql, job, tx).map_err(|e| if late.load(Ordering::Relaxed) { too_slow(job.timeout) } else { e });
            drop(done);
            out
        })
    })
}

fn fetch(c: &Connection, sql: &str, job: &Job, tx: &Tx) -> Res<bool> {
    let kinds = |s: &Statement| -> Vec<LogicalTypeHandle> { (0..s.column_count()).map(|i| s.column_logical_type(i)).collect() };
    let mut st = c.prepare(sql).map_err(explain)?;
    if st.column_count() == 0 {
        return Err(Fail::new("This query doesn't return a table."));
    }
    if st.parameter_count() != job.params.len() {
        return Err(Fail::new("The number of query parameters doesn't match. ? and $1 are not supported; use {{variable}}."));
    }
    let bound = || duckdb::params_from_iter(job.params.iter());
    // Satu sambungan hanya memuat satu hasil terbuka, jadi hasil kosong ini dibuang sebelum kueri aslinya jalan.
    let peek = || -> Option<(Vec<LogicalTypeHandle>, Vec<String>)> {
        let mut p = c.prepare(&format!("SELECT * FROM (\n{sql}\n) AS q LIMIT 0")).ok()?;
        drop(p.stream_arrow(bound()).ok()?);
        Some((kinds(&p), p.column_names()))
    };
    // Selama nilai terikatnya belum diisi, DuckDB belum tahu tipe hasilnya, jadi ditanyakan lewat hasil kosong.
    let early = if job.params.is_empty() { None } else { peek() };
    let types = early.map(|e| e.0).unwrap_or_else(|| kinds(&st));
    let mut names = None;
    if types.iter().any(|t| !kind_of_result(t).1) {
        let q: Vec<String> = (1..=types.len()).map(|i| format!("c{i}")).collect();
        let list: Vec<String> = types.iter().zip(&q).map(|(t, q)| if kind_of_result(t).1 { q.clone() } else { as_text(t, q) }).collect();
        // EXPLAIN dan CALL tidak bisa dibungkus, jadi yang itu dibaca apa adanya.
        if let (Ok(x), Some(p)) = (c.prepare(&format!("SELECT {} FROM (\n{sql}\n) AS q({})", list.join(", "), q.join(", "))), peek()) {
            names = Some(p.1);
            st = x;
        }
    }
    // Hasilnya dialirkan, supaya tabel besar tidak ditampung semuanya di memori.
    drop(st.stream_arrow(bound()).map_err(explain)?);
    let got = kinds(&st);
    let n = got.len();
    let zoned: Vec<Option<Tz>> = got.iter().map(|t| (t.id() == Id::TimestampTZ).then_some(job.tz)).collect();
    let types = if names.is_some() { types } else { got };
    let names = names.unwrap_or_else(|| st.column_names());
    let cols: Vec<OutCol> = names.iter().zip(&types).map(|(n, t)| OutCol::plain(n, kind_of_result(t).0)).collect();
    if tx.blocking_send(Msg::Cols(apply_hints(cols, &job.hints))).is_err() {
        return Ok(false);
    }
    let mut rows = st.raw_query();
    let mut batch = Vec::new();
    let mut total = 0;
    while let Some(r) = rows.next().map_err(explain)? {
        if total == job.max_rows {
            let _ = tx.blocking_send(Msg::Rows(batch));
            return Ok(true);
        }
        total += 1;
        let mut out = Vec::with_capacity(n);
        for (i, tz) in zoned.iter().enumerate() {
            out.push(cell(r.get_ref(i).map_err(explain)?, *tz));
        }
        batch.push(out);
        if batch.len() == BATCH && tx.blocking_send(Msg::Rows(std::mem::take(&mut batch))).is_err() {
            return Ok(false);
        }
    }
    if !batch.is_empty() {
        let _ = tx.blocking_send(Msg::Rows(batch));
    }
    Ok(false)
}

/// Tabel dan kolom di berkas ini. Skema `main` tidak ditulis, karena di situlah hampir semua tabel berada.
pub fn describe(c: &Connection) -> Res<Vec<RawTable>> {
    let outer = |s: String| (s != "main").then_some(s);
    let mut out: Vec<RawTable> = vec![];
    let mut at = HashMap::new();
    let mut st = c.prepare(
        "SELECT schema_name, table_name, comment, 'table' FROM duckdb_tables() WHERE NOT internal AND NOT temporary AND database_name = current_database() \
         UNION ALL SELECT schema_name, view_name, comment, 'view' FROM duckdb_views() WHERE NOT internal AND NOT temporary AND database_name = current_database() ORDER BY 1, 2",
    )?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        let (schema, name): (String, String) = (r.get(0)?, r.get(1)?);
        at.insert((schema.clone(), name.clone()), out.len());
        out.push(RawTable { schema: outer(schema), name, kind: r.get(3)?, description: r.get(2)?, rows: None, cols: vec![] });
    }
    let mut st = c.prepare(
        "SELECT schema_name, table_name, column_name, data_type, comment FROM duckdb_columns() \
         WHERE NOT internal AND database_name = current_database() ORDER BY schema_name, table_name, column_index",
    )?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        let Some(i) = at.get(&(r.get(0)?, r.get(1)?)) else { continue };
        let db_type: String = r.get(3)?;
        let ty = kind_of(&db_type);
        // Tulisan tipe struct bisa sangat panjang.
        let db_type = if db_type.chars().count() > 60 { db_type.chars().take(59).chain(['…']).collect() } else { db_type };
        out[*i].cols.push(RawCol { name: r.get(2)?, db_type, ty: Some(ty), pk: false, fk: None, description: r.get(4)? });
    }
    // Skema tujuan hanya tertulis di teks batasannya, jadi dicari dulu di skema yang sama.
    let mut st = c.prepare(
        "SELECT schema_name, table_name, constraint_type, constraint_column_names[1], referenced_table, referenced_column_names[1], constraint_text FROM duckdb_constraints() \
         WHERE database_name = current_database() AND constraint_type IN ('PRIMARY KEY', 'FOREIGN KEY') AND len(constraint_column_names) = 1",
    )?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        let (schema, table): (String, String) = (r.get(0)?, r.get(1)?);
        let Some(i) = at.get(&(schema.clone(), table)) else { continue };
        let (kind, col): (String, String) = (r.get(2)?, r.get(3)?);
        let Some(c) = out[*i].cols.iter_mut().find(|c| c.name == col) else { continue };
        if kind == "PRIMARY KEY" {
            c.pk = true;
        } else if let (Some(to), Some(key)) = (r.get::<_, Option<String>>(4)?, r.get::<_, Option<String>>(5)?) {
            let text: String = r.get(6)?;
            let named = at.keys().filter(|(_, t)| *t == to).map(|(s, _)| s).find(|s| text.contains(&format!("REFERENCES {s}.")));
            let target = named.cloned().unwrap_or(if at.contains_key(&(schema.clone(), to.clone())) && !text.contains(&format!("REFERENCES main.{to}")) { schema } else { "main".into() });
            c.fk = Some((Some(outer(target).unwrap_or_default()), to, key));
        }
    }
    Ok(out)
}

impl Db {
    pub fn new(spec: &ConnSpec) -> Db {
        Db { path: PathBuf::from(spec.path.clone().unwrap_or_default()) }
    }

    async fn blocking<T: Send + 'static>(&self, f: impl FnOnce(&Path) -> Res<T> + Send + 'static) -> Res<T> {
        let p = self.path.clone();
        tokio::task::spawn_blocking(move || f(&p)).await.map_err(|e| Fail::with("DuckDB stopped unexpectedly.", e))?
    }

    pub async fn run(&self, job: Job, tx: Tx) -> Res<bool> {
        self.blocking(move |p| work(p, &job, &tx)).await
    }

    pub async fn ping(&self) -> Res<String> {
        self.blocking(|p| read(p, |c| Ok(format!("DuckDB {}", c.query_row("SELECT version()", [], |r| r.get::<_, String>(0))?.trim_start_matches('v'))))).await
    }

    pub async fn describe(&self) -> Res<Vec<RawTable>> {
        self.blocking(|p| read(p, describe)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drivers::{Engine, Rows, collect};
    use crate::query::sql::Dialect;
    use serde_json::json;

    struct Shop {
        dir: PathBuf,
        engine: Arc<Engine>,
    }
    impl Drop for Shop {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
    impl Shop {
        fn new(name: &str, sql: &str) -> Shop {
            let dir = std::env::temp_dir().join(format!("tilik-duck-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("it's a shop.duckdb");
            write(&path, |c| Ok(c.execute_batch(sql)?)).unwrap();
            let spec = ConnSpec { path: Some(path.to_string_lossy().into_owned()), ..Default::default() };
            Shop { engine: Arc::new(Engine::new(Dialect::Duckdb, &spec)), dir }
        }
        async fn ask(&self, sql: &str, params: &[&str]) -> Res<Rows> {
            self.within(sql, params, Duration::from_secs(20)).await
        }
        async fn within(&self, sql: &str, params: &[&str], timeout: Duration) -> Res<Rows> {
            let job = Job { sql: sql.into(), params: params.iter().map(|p| p.to_string()).collect(), hints: None, max_rows: 1000, timeout, tz: chrono_tz::Asia::Jakarta };
            collect(self.engine.clone(), job).await
        }
        async fn fails(&self, sql: &str) -> String {
            self.ask(sql, &[]).await.map(|r| r.rows).expect_err(sql).to_string()
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn every_type_is_shown() {
        let s = Shop::new("types", "CREATE TYPE mood AS ENUM ('sad', 'happy'); CREATE TABLE t(a INTEGER)");
        let r = s
            .ask(
                "SELECT true AS b, 1::TINYINT AS i1, 9007199254740993 AS i8, 170141183460469231731687303715884105727::HUGEINT AS i16, 0.1::FLOAT AS f4, 2.5::DOUBLE AS f8, 12.50::DECIMAL(9,2) AS d, \
                 'x' AS s, '\\xAB'::BLOB AS bin, DATE '2024-02-29' AS day, TIMESTAMP '2024-02-29 10:20:30' AS ts, TIMESTAMPTZ '2024-02-29 10:20:30+00' AS tz, TIME '10:20:30' AS tm, \
                 INTERVAL '1 month 2 days' AS iv, uuid '6c1b0f8a-0000-4000-8000-000000000001' AS u, 'happy'::mood AS e, '{\"a\":1}'::JSON AS j, [1, 2] AS l, {'k': 'v'} AS st, map {'k': 1} AS m, NULL AS n, 1/0 AS inf",
                &[],
            )
            .await
            .unwrap();
        let want = json!([
            true, 1, "9007199254740993", "170141183460469231731687303715884105727", 0.1, 2.5, 12.5, "x", "0xab", "2024-02-29", "2024-02-29 10:20:30", "2024-02-29 17:20:30", "10:20:30",
            "1 month 2 days", "6c1b0f8a-0000-4000-8000-000000000001", "happy", "{\"a\":1}", "[1,2]", "{\"k\":\"v\"}", "{\"k\":1}", null, null
        ]);
        assert_eq!(json!(r.rows[0]), want);
        let ty: Vec<Ty> = r.cols.iter().map(|c| c.ty).collect();
        use Ty::*;
        assert_eq!(ty, [Bool, Int, Int, Int, Float, Float, Float, Text, Binary, Date, Datetime, Datetime, Time, Other, Text, Text, Json, Other, Other, Other, Unknown, Float]);
        assert_eq!(r.cols.iter().take(4).map(|c| c.name.as_str()).collect::<Vec<_>>(), ["b", "i1", "i8", "i16"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn structure_with_keys_and_schemas() {
        let s = Shop::new(
            "keys",
            "CREATE TABLE city(id INTEGER PRIMARY KEY, name VARCHAR); CREATE SCHEMA hr; CREATE TABLE hr.staff(id INTEGER PRIMARY KEY, boss INTEGER REFERENCES hr.staff(id), city VARCHAR); \
             CREATE TABLE shop(id INTEGER, city_id INTEGER REFERENCES city(id), tags VARCHAR[]); CREATE VIEW big AS SELECT * FROM shop; COMMENT ON TABLE shop IS 'All shops'",
        );
        let t = s.engine.describe().await.unwrap();
        let names: Vec<_> = t.iter().map(|t| (t.schema.as_deref(), t.name.as_str(), t.kind.as_str())).collect();
        assert_eq!(names, [(Some("hr"), "staff", "table"), (None, "big", "view"), (None, "city", "table"), (None, "shop", "table")]);
        let shop = &t[3];
        assert_eq!(shop.description.as_deref(), Some("All shops"));
        assert_eq!(shop.cols[1].fk, Some((Some(String::new()), "city".into(), "id".into())));
        assert_eq!((shop.cols[2].db_type.as_str(), shop.cols[2].ty), ("VARCHAR[]", Some(Ty::Other)));
        assert!(t[2].cols[0].pk && !t[2].cols[1].pk);
        assert_eq!(t[0].cols[1].fk, Some((Some("hr".into()), "staff".into(), "id".into())));
        assert!(s.engine.ping().await.unwrap().starts_with("DuckDB 2."));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn only_single_reading_statements_run() {
        let s = Shop::new("safe", "CREATE TABLE t AS SELECT range AS n FROM range(5)");
        let before = std::fs::read(s.dir.join("it's a shop.duckdb")).unwrap();
        let other = s.dir.join("other.csv");
        std::fs::write(&other, "a\n1\n").unwrap();
        for sql in ["DELETE FROM t", "INSERT INTO t VALUES (1)", "CREATE TEMP TABLE x AS SELECT 1", "SET memory_limit = '1GB'", "DROP TABLE t", "BEGIN", "PRAGMA enable_profiling", "PRAGMA profiling_output='x.json'", "RESET threads", "EXPLAIN ANALYZE DELETE FROM t", "INSTALL httpfs", "LOAD httpfs", "ATTACH ':memory:' AS m", "USE main"] {
            assert!(s.fails(sql).await.contains("only reads"), "{sql}: {}", s.fails(sql).await);
        }
        for sql in ["SELECT 1; SELECT 2", "DROP TABLE t; SELECT 1", "SELECT 1; DELETE FROM t"] {
            assert!(s.fails(sql).await.contains("only one SQL statement"), "{sql}");
        }
        for sql in [format!("SELECT * FROM read_csv('{}')", other.display()), format!("SELECT * FROM '{}'", other.display()), format!("COPY t TO '{}'", s.dir.join("out.csv").display()), "SELECT * FROM glob('/*')".into(), "SELECT * FROM 'https://example.com/a.parquet'".into()] {
            assert!(!s.fails(&sql).await.is_empty(), "{sql}");
        }
        assert!(!s.dir.join("out.csv").exists());
        assert!(s.fails("SELECT * FROM nothing_here").await.contains("rejected"));
        assert!(s.fails("  -- just a note").await.contains("Write a SQL query"));
        let n = |r: Rows| r.rows.len();
        for (sql, rows) in [("SELECT * FROM t;  ", 5), ("FROM t -- all of it", 5), ("PRAGMA table_info('t')", 1), ("PRAGMA show_tables", 1), ("CALL pragma_version()", 1), ("PIVOT t ON n % 2 USING count(*)", 1), ("FROM t SELECT sum(n)", 1), ("DESCRIBE t", 1), ("SUMMARIZE t", 1), ("SHOW TABLES", 1), ("EXPLAIN SELECT * FROM t", 1), ("WITH x AS (SELECT 1) SELECT * FROM x", 1), ("VALUES (1), (2)", 2)] {
            assert_eq!(n(s.ask(sql, &[]).await.unwrap_or_else(|e| panic!("{sql}: {e}"))), rows, "{sql}");
        }
        assert_eq!(std::fs::read(s.dir.join("it's a shop.duckdb")).unwrap(), before);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn values_limits_and_time() {
        let s = Shop::new("limits", "CREATE TABLE t AS SELECT range AS n, DATE '2024-01-01' + range::INTEGER AS d FROM range(5000)");
        let r = s.ask("SELECT n FROM t WHERE d >= ? AND n < ? ORDER BY n", &["2024-01-03", "5"]).await.unwrap();
        assert_eq!(json!(r.rows), json!([[2], [3], [4]]));
        let r = s.ask("SELECT ? AS a, [?, 'z'] AS b, 1 + CAST(? AS INTEGER) AS c, 5 AS d", &["x", "y", "2"]).await.unwrap();
        assert_eq!((json!(r.rows), r.cols.len()), (json!([["x", "[\"y\",\"z\"]", 3, 5]]), 4));
        let r = s.ask("SELECT * FROM t", &[]).await.unwrap();
        assert!(r.truncated && r.rows.len() == 1000);
        assert_eq!(json!(r.rows[999]), json!([999, "2026-09-26"]));
        let t = Instant::now();
        let e = s.within("SELECT count(*) FROM range(3000000000) a, range(100) b WHERE hash(a.range) % 7 = b.range", &[], Duration::from_millis(400)).await.unwrap_err();
        assert!(e.to_string().contains("took more than") && t.elapsed() < Duration::from_secs(10), "{e} {:?}", t.elapsed());
        assert_eq!(json!(s.ask("SELECT current_setting('TimeZone')", &[]).await.unwrap().rows), json!([["Asia/Jakarta"]]));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn readers_and_the_writer_take_turns() {
        let s = Shop::new("turns", "CREATE TABLE t(n INTEGER)");
        let path = s.dir.join("it's a shop.duckdb");
        let mut all = vec![];
        for i in 0..12 {
            let p = path.clone();
            if i % 3 == 0 {
                all.push(tokio::task::spawn_blocking(move || write(&p, |c| Ok(c.execute_batch(&format!("INSERT INTO t VALUES ({i})"))?))));
            } else {
                all.push(tokio::task::spawn_blocking(move || read(&p, |c| Ok(c.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0)).map(|_| ())?))));
            }
        }
        for x in all {
            x.await.unwrap().unwrap();
        }
        assert_eq!(json!(s.ask("SELECT n FROM t ORDER BY n", &[]).await.unwrap().rows), json!([[0], [3], [6], [9]]));
        // Perubahan yang gagal di tengah jalan tidak meninggalkan apa pun.
        assert!(write(&path, |c| -> Res<()> { c.execute_batch("DELETE FROM t")?; Err(Fail::new("stop")) }).is_err());
        assert_eq!(s.ask("SELECT n FROM t", &[]).await.unwrap().rows.len(), 4);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn wrong_files_are_explained() {
        let s = Shop::new("wrong", "CREATE TABLE t(n INTEGER)");
        let at = |name: &str| Engine::new(Dialect::Duckdb, &ConnSpec { path: Some(s.dir.join(name).to_string_lossy().into_owned()), ..Default::default() });
        std::fs::write(s.dir.join("text.duckdb"), "hello ".repeat(2000)).unwrap();
        rusqlite::Connection::open(s.dir.join("lite.db")).unwrap().execute_batch("CREATE TABLE a(b)").unwrap();
        assert!(at("text.duckdb").ping().await.unwrap_err().to_string().contains("not a DuckDB database"));
        let e = at("lite.db").ping().await.unwrap_err().to_string();
        assert!(e.contains("not a DuckDB database"), "{e}");
        assert!(at("missing.duckdb").ping().await.unwrap_err().to_string().contains("not found"));
    }
}
