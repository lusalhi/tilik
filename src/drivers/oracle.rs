//! Sambungan ke Oracle Database memakai driver resmi Oracle yang seluruhnya Rust, jadi Oracle Client tidak perlu dipasang.
//! Driver ini menahan utas sampai jawabannya datang, jadi semua pekerjaannya dijalankan di utas tersendiri.
use super::{BATCH, ConnSpec, Job, Msg, RawCol, RawTable, Tx, apply_hints, hex, postgres::show, too_slow, write_blocked};
use crate::types::{Fail, OutCol, Res, Ty, json_decimal, json_float};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime, Offset, TimeZone, Utc};
use chrono_tz::Tz;
use oracledb::{Config, Connection, Cursor, Error, ErrorKind, FromDbValue, JsonValue, Metadata, OracleIntervalDS, OracleIntervalYM, OracleNumber, OracleTimestamp, Row, Vector};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

/// Batas tunggu untuk pekerjaan kecil seperti masuk, memeriksa sambungan, dan keluar.
const SHORT: Duration = Duration::from_secs(12);
/// Banyaknya kueri yang boleh berjalan bersamaan ke satu database.
const LINKS: usize = 6;

pub struct Db {
    pool: Arc<Pool>,
    gate: Arc<Semaphore>,
}

struct Pool {
    spec: ConnSpec,
    idle: Mutex<Vec<Link>>,
    /// Password-nya harus dikirim lengkap dengan spasi atau tanda kutip di ujungnya.
    exact: AtomicBool,
}

/// Satu sambungan, beserta zona waktu yang sedang dipakainya.
struct Link {
    conn: Connection,
    zone: Option<Tz>,
    since: Instant,
    state: State,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Good,
    /// Driver-nya berhenti mendadak saat menanyakan bentuk hasil. Belum ada yang dikirim, jadi masih bisa dicoba cara lain.
    Confused,
    /// Driver-nya berhenti mendadak di tengah jalan.
    Broken,
}

/// Jalankan bagian driver yang membaca isi jawaban server.
///
/// Driver ini masih versi beta dan bisa panik saat menemukan tipe yang jarang dipakai. Kalau paniknya dibiarkan merambat,
/// driver-nya panik sekali lagi saat dibersihkan dan seluruh Tilik ikut berhenti. Jadi paniknya ditahan di sini, dan
/// sambungannya dibuang lewat `lose`.
fn hold<T>(f: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(f)).ok()
}

fn odd() -> Fail {
    Fail::new("Tilik can't read one of the column types in this result. List the columns you need instead of using SELECT *, and leave out object types.")
}

/// Password tanpa spasi dan tanda kutip di ujungnya, kalau memang ada yang dibuang.
fn bare(password: &str) -> Option<&str> {
    let p = password.trim();
    let p = p.strip_prefix('"').and_then(|p| p.strip_suffix('"')).unwrap_or(p);
    (!p.is_empty() && p != password).then_some(p)
}

/// Pesan Oracle tanpa alamat bantuan di baris terakhirnya.
fn message(e: &Error) -> String {
    let m = match e.kind() {
        ErrorKind::DbError(d) => d.message().to_string(),
        _ => {
            // Sebab aslinya, misalnya "connection refused", ada di kesalahan yang dibungkusnya.
            let mut all = e.to_string();
            let mut from = std::error::Error::source(e);
            while let Some(x) = from {
                all.push_str(&format!("\n{x}"));
                from = x.source();
            }
            all
        }
    };
    m.lines().filter(|l| !l.trim_start().starts_with("Help: ")).collect::<Vec<_>>().join("\n").trim().to_string()
}

fn explain(e: Error, limit: Duration) -> Fail {
    match e.kind() {
        ErrorKind::CallTimeoutExceeded => return too_slow(limit),
        ErrorKind::MissingBindValue(_) | ErrorKind::WrongNumPositionalBinds(..) => return Fail::new("Oracle variables such as :name can't be filled in here. Write {{name}} instead, and Tilik will ask for the value."),
        _ => {}
    }
    match e.db_error_code() {
        Some(1456 | 14551 | 14552) => write_blocked(),
        Some(1013) => too_slow(limit),
        _ => Fail::with("Oracle rejected this query.", message(&e)),
    }
}

/// Potong SQL menjadi kata dan tanda baca. Komentar, teks, dan nama dalam tanda kutip dilewati.
fn words(sql: &str) -> Vec<String> {
    let c: Vec<char> = sql.chars().collect();
    let at = |i: usize| c.get(i).copied().unwrap_or('\0');
    let mut out = vec![];
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '-' if at(i + 1) == '-' => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            }
            '/' if at(i + 1) == '*' => {
                i += 2;
                while i < c.len() && !(c[i] == '*' && at(i + 1) == '/') {
                    i += 1;
                }
                i += 2;
            }
            q @ ('\'' | '"') => {
                i += 1;
                while i < c.len() && c[i] != q {
                    i += 1;
                }
                i += 1;
                out.push(q.to_string());
            }
            x if x.is_alphanumeric() || matches!(x, '_' | '$' | '#') => {
                let s = i;
                // Angka dan kata boleh menempel di SQL, misalnya `1=1and`.
                while x.is_ascii_digit() && at(i).is_ascii_digit() {
                    i += 1;
                }
                while !x.is_ascii_digit() && i < c.len() && (c[i].is_alphanumeric() || matches!(c[i], '_' | '$' | '#')) {
                    i += 1;
                }
                let w: String = c[s..i].iter().collect::<String>().to_uppercase();
                // Teks bergaya q'[...]' boleh memuat tanda kutip tunggal di dalamnya.
                if matches!(w.as_str(), "Q" | "NQ") && at(i) == '\'' {
                    let end = match at(i + 1) {
                        '[' => ']',
                        '(' => ')',
                        '{' => '}',
                        '<' => '>',
                        x => x,
                    };
                    i += 2;
                    while i < c.len() && !(c[i] == end && at(i + 1) == '\'') {
                        i += 1;
                    }
                    i += 2;
                    out.push("'".into());
                } else {
                    out.push(w);
                }
            }
            x => {
                if !x.is_whitespace() {
                    out.push(x.to_string());
                }
                i += 1;
            }
        }
    }
    out
}

/// Pastikan SQL-nya satu perintah baca, lalu buang tanda penutupnya.
///
/// Transaksi baca-saja di Oracle tidak menahan CREATE dan DROP. Fungsi yang ditulis di dalam WITH juga bisa mengubah data
/// lewat transaksinya sendiri. Jadi keduanya ditolak di sini, sebelum dikirim.
fn inspect(sql: &str) -> Res<&str> {
    let mut sql = sql.trim();
    loop {
        // Garis miring di baris terakhir adalah perintah jalankan milik SQL*Plus.
        let cut = sql.strip_suffix(';').or_else(|| sql.strip_suffix('/').filter(|s| s.trim_end_matches([' ', '\t']).ends_with(['\n', ';'])));
        match cut {
            Some(s) => sql = s.trim_end(),
            None => break,
        }
    }
    let w = words(sql);
    match w.iter().find(|x| *x != "(").map(String::as_str) {
        None => return Err(Fail::new("Write a SQL query first.")),
        Some("SELECT" | "WITH") => {}
        Some(_) => return Err(write_blocked()),
    }
    if w.windows(2).any(|p| p[0] == "WITH" && matches!(p[1].as_str(), "FUNCTION" | "PROCEDURE")) {
        return Err(Fail::new("Functions written inside a query can change data, so Tilik doesn't run them."));
    }
    if w.windows(2).any(|p| p[0] == "FOR" && p[1] == "UPDATE") {
        return Err(Fail::new("FOR UPDATE locks rows for everyone else, so Tilik doesn't run it."));
    }
    if w.iter().any(|x| x == ";") {
        return Err(Fail::new("Run only one SQL statement at a time."));
    }
    Ok(sql)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Number,
    Double,
    Float,
    Text,
    Padded,
    Day,
    Moment,
    Span,
    Months,
    Bytes,
    Json,
    Bool,
    Vector,
    Xml,
    Other,
}

fn kind_of(c: &Metadata) -> (Kind, Ty) {
    match c.db_type().name() {
        // Skala dan presisi nol berarti angkanya bebas, seperti hasil hitungan.
        "DB_TYPE_NUMBER" => (Kind::Number, if c.precision() > 0 && c.scale() == 0 { Ty::Int } else { Ty::Float }),
        "DB_TYPE_BINARY_INTEGER" => (Kind::Number, Ty::Int),
        "DB_TYPE_BINARY_DOUBLE" => (Kind::Double, Ty::Float),
        "DB_TYPE_BINARY_FLOAT" => (Kind::Float, Ty::Float),
        "DB_TYPE_CHAR" | "DB_TYPE_NCHAR" => (Kind::Padded, Ty::Text),
        "DB_TYPE_VARCHAR" | "DB_TYPE_NVARCHAR" | "DB_TYPE_CLOB" | "DB_TYPE_NCLOB" | "DB_TYPE_LONG" | "DB_TYPE_LONG_NVARCHAR" | "DB_TYPE_ROWID" | "DB_TYPE_UROWID" => (Kind::Text, Ty::Text),
        "DB_TYPE_XMLTYPE" => (Kind::Xml, Ty::Other),
        "DB_TYPE_DATE" => (Kind::Day, Ty::Datetime),
        "DB_TYPE_TIMESTAMP" | "DB_TYPE_TIMESTAMP_TZ" | "DB_TYPE_TIMESTAMP_LTZ" => (Kind::Moment, Ty::Datetime),
        "DB_TYPE_INTERVAL_DS" => (Kind::Span, Ty::Other),
        "DB_TYPE_INTERVAL_YM" => (Kind::Months, Ty::Other),
        "DB_TYPE_RAW" | "DB_TYPE_LONG_RAW" | "DB_TYPE_BLOB" => (Kind::Bytes, Ty::Binary),
        "DB_TYPE_JSON" => (Kind::Json, Ty::Json),
        "DB_TYPE_BOOLEAN" => (Kind::Bool, Ty::Bool),
        "DB_TYPE_VECTOR" => (Kind::Vector, Ty::Other),
        _ => (Kind::Other, Ty::Other),
    }
}

/// Jenis kolom dari kamus data Oracle.
fn kind_of_column(t: &str, precision: Option<i64>, scale: Option<i64>) -> Ty {
    let t = t.to_uppercase();
    match t.split('(').next().unwrap_or_default().trim() {
        // NUMBER tanpa ukuran bisa berisi apa saja, jadi nanti dipastikan dari isinya.
        "NUMBER" if precision.is_none() && scale.is_none() => Ty::Float,
        "NUMBER" => if scale.unwrap_or(0) <= 0 { Ty::Int } else { Ty::Float },
        "FLOAT" | "BINARY_FLOAT" | "BINARY_DOUBLE" => Ty::Float,
        "CHAR" | "NCHAR" | "VARCHAR2" | "NVARCHAR2" | "CLOB" | "NCLOB" | "ROWID" | "UROWID" => Ty::Text,
        "DATE" => Ty::Datetime,
        x if x.starts_with("TIMESTAMP") => Ty::Datetime,
        "RAW" | "LONG RAW" | "BLOB" | "BFILE" => Ty::Binary,
        "JSON" => Ty::Json,
        "BOOLEAN" => Ty::Bool,
        _ => Ty::Other,
    }
}

/// Oracle tidak selalu tahu apakah sebuah angka bulat, dan DATE bisa memuat jam. Jenis pastinya dilihat dari isinya.
pub fn settle<'a>(ty: Ty, vals: impl Iterator<Item = &'a Value>) -> Ty {
    let fits = |v: &Value| match (ty, v) {
        (Ty::Float, Value::Number(n)) => n.is_i64(),
        (Ty::Float, Value::String(s)) => s.trim_start_matches('-').bytes().all(|b| b.is_ascii_digit()),
        (Ty::Datetime, Value::String(s)) => s.len() == 10,
        _ => false,
    };
    let mut any = false;
    for v in vals.filter(|v| !v.is_null()) {
        if !fits(v) {
            return ty;
        }
        any = true;
    }
    match ty {
        Ty::Float if any => Ty::Int,
        Ty::Datetime if any => Ty::Date,
        t => t,
    }
}

/// Kolom yang sebagian isinya memuat jam ditulis dengan jam semua, supaya bentuknya seragam.
pub fn even(cols: &[OutCol], rows: &mut [Vec<Value>]) {
    for (i, _) in cols.iter().enumerate().filter(|(_, c)| c.ty == Ty::Datetime) {
        for r in rows.iter_mut() {
            if let Value::String(s) = &mut r[i]
                && s.len() == 10
            {
                s.push_str(" 00:00:00");
            }
        }
    }
}

fn naive(t: &OracleTimestamp) -> Option<NaiveDateTime> {
    let d = NaiveDate::from_ymd_opt(t.year() as i32, t.month() as u32, t.day() as u32)?;
    Some(d.and_time(NaiveTime::from_hms_nano_opt(t.hour() as u32, t.minute() as u32, t.second() as u32, t.nanoseconds())?))
}

fn moment(t: &OracleTimestamp, tz: Tz) -> Value {
    let Some(n) = naive(t) else { return Value::Null };
    Value::from(show(if t.is_utc() { tz.from_utc_datetime(&n).naive_local() } else { n }))
}

/// Lama waktu ditulis seperti di PostgreSQL, misalnya `1 day 02:03:04.5`.
fn span(t: &OracleIntervalDS) -> Value {
    let (d, ns) = (t.days(), t.nanoseconds());
    let minus = t.hours() < 0 || t.minutes() < 0 || t.seconds() < 0 || ns < 0;
    let day = if d == 0 { String::new() } else { format!("{d} day{} ", if d.abs() == 1 { "" } else { "s" }) };
    let part = if ns == 0 { String::new() } else { format!(".{:09}", ns.unsigned_abs()).trim_end_matches('0').to_string() };
    Value::String(format!("{day}{}{:02}:{:02}:{:02}{part}", if minus { "-" } else { "" }, t.hours().unsigned_abs(), t.minutes().unsigned_abs(), t.seconds().unsigned_abs()))
}

fn months(t: &OracleIntervalYM) -> Value {
    let part = |n: i32, word: &str| (n != 0).then(|| format!("{n} {word}{}", if n.abs() == 1 { "" } else { "s" }));
    let all: Vec<String> = [part(t.years(), "year"), part(t.months().into(), "month")].into_iter().flatten().collect();
    Value::String(if all.is_empty() { "0 months".into() } else { all.join(" ") })
}

fn vector(v: &Vector) -> Value {
    let s = format!("{v:?}");
    // Bentuk aslinya `Dense(Float32([1.0, 2.5]))`. Yang berguna hanya daftar angkanya.
    let list = s.strip_prefix("Dense(").and_then(|x| Some(x.get(x.find('[')?..=x.rfind(']')?)?.to_string()));
    Value::String(list.unwrap_or(s))
}

fn json(v: JsonValue, tz: Tz) -> Value {
    match v {
        JsonValue::Null => Value::Null,
        JsonValue::Boolean(b) => Value::Bool(b),
        JsonValue::Number(n) => json_decimal(&n.to_string()),
        JsonValue::BinaryDouble(n) => json_float(n),
        JsonValue::BinaryFloat(n) => json_decimal(&n.to_string()),
        JsonValue::String(s) => Value::String(s),
        JsonValue::Timestamp(t) => moment(&t, tz),
        JsonValue::IntervalDS(t) => span(&t),
        JsonValue::IntervalYM(t) => months(&t),
        JsonValue::Raw(b) | JsonValue::JsonId(b) => hex(&b),
        JsonValue::JsonArray(a) => Value::Array(a.into_iter().map(|x| json(x, tz)).collect()),
        JsonValue::JsonObject(o) => {
            let mut keys: Vec<(String, JsonValue)> = o.into_iter().collect();
            keys.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(keys.into_iter().map(|(k, x)| (k, json(x, tz))).collect())
        }
        JsonValue::Vector(v) => vector(&v),
    }
}

fn cell(r: &mut Row, i: usize, kind: Kind, tz: Tz) -> Result<Value, Error> {
    fn get<'a, T: FromDbValue<'a>>(r: &'a mut Row, i: usize, f: impl FnOnce(T) -> Value) -> Result<Value, Error> {
        Ok(r.take::<Option<T>>(i)?.map_or(Value::Null, f))
    }
    match kind {
        Kind::Number => get(r, i, |n: OracleNumber| json_decimal(&n.to_string())),
        Kind::Double => get(r, i, json_float),
        Kind::Float => get(r, i, |n: f32| json_decimal(&n.to_string())),
        Kind::Text => get(r, i, Value::String),
        // CHAR selalu diisi spasi sampai penuh.
        Kind::Padded => get(r, i, |s: String| Value::from(s.trim_end_matches(' '))),
        Kind::Day => get(r, i, |t: OracleTimestamp| match naive(&t) {
            Some(n) if n.time() == NaiveTime::MIN => Value::from(n.format("%Y-%m-%d").to_string()),
            _ => moment(&t, tz),
        }),
        Kind::Moment => get(r, i, |t: OracleTimestamp| moment(&t, tz)),
        Kind::Span => get(r, i, |t: OracleIntervalDS| span(&t)),
        Kind::Months => get(r, i, |t: OracleIntervalYM| months(&t)),
        Kind::Bytes => get(r, i, |b: Vec<u8>| hex(&b)),
        Kind::Json => get(r, i, |v: JsonValue| match json(v, tz) {
            Value::String(s) => Value::String(s),
            v => Value::String(v.to_string()),
        }),
        Kind::Bool => get(r, i, Value::Bool),
        Kind::Vector => get(r, i, |v: Vector| vector(&v)),
        Kind::Xml | Kind::Other => get(r, i, Value::String),
    }
}

impl Pool {
    fn host(&self) -> &str {
        self.spec.host.as_deref().map(str::trim).filter(|h| !h.is_empty()).unwrap_or("127.0.0.1")
    }

    /// Alamat lengkap dengan nama layanan, dan cadangannya dengan SID untuk database lama.
    fn targets(&self) -> Res<(String, Option<String>)> {
        let host = self.host();
        // Alamat lengkap dari tnsnames.ora atau Oracle Cloud bisa langsung ditempel.
        if host.starts_with('(') {
            return Ok((host.to_string(), None));
        }
        let name = self.spec.database.as_deref().unwrap_or_default().trim();
        if name.is_empty() {
            return Err(Fail::new("Enter the service name of the Oracle database, for example ORCLPDB1."));
        }
        if [host, name].iter().any(|v| v.contains(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '=' | '"' | '\''))) {
            return Err(Fail::new("The host or service name contains a character that can't be used."));
        }
        let tls = self.spec.ssl_mode() == "verify";
        let port = self.spec.port.unwrap_or(if tls { 2484 } else { 1521 });
        let full = |key: &str| {
            format!("(DESCRIPTION=(ADDRESS=(PROTOCOL={})(HOST={host})(PORT={port}))(CONNECT_DATA=({key}={name})))", if tls { "tcps" } else { "tcp" })
        };
        Ok((full("SERVICE_NAME"), Some(full("SID"))))
    }

    fn dial(&self) -> Res<Link> {
        let s = &self.spec;
        let user = s.user.as_deref().unwrap_or_default().trim();
        if user.is_empty() {
            return Err(Fail::new("Enter the user name for the Oracle database."));
        }
        let password = s.password.as_deref().unwrap_or_default();
        if password.is_empty() {
            return Err(Fail::new("Enter the password for the Oracle database."));
        }
        let open_with = |target: &str, password: &str| -> Result<Connection, Error> {
            let mut c = Config::default().set_connect_string(target)?.set_credentials(user, password);
            c = c.set_program("Tilik")?.set_transport_connect_timeout(Some(SHORT));
            if let Some(p) = s.ca_path.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
                // Driver-nya meminta folder, tetapi orang bisa saja menunjuk berkasnya.
                let p = std::path::Path::new(p);
                let dir = if p.file_name().is_some_and(|f| f == "ewallet.pem") { p.parent().unwrap_or(p) } else { p };
                c = c.set_wallet_location(dir.to_string_lossy());
            }
            oracledb::connect(c)
        };
        // Program lain, misalnya DBeaver, diam-diam membuang spasi dan tanda kutip di ujung password, jadi
        // itu dicoba lebih dulu. Kalau ternyata memang bagian dari password, diingat supaya sambungan
        // berikutnya tidak menambah hitungan salah yang bisa mengunci akunnya.
        let open = |target: &str| {
            let Some(p) = bare(password).filter(|_| !self.exact.load(Relaxed)) else {
                return open_with(target, password);
            };
            match open_with(target, p) {
                Err(e) if e.db_error_code() == Some(1017) => open_with(target, password).inspect(|_| self.exact.store(true, Relaxed)),
                r => r,
            }
        };
        let (first, second) = self.targets()?;
        let conn = match (open(&first), second) {
            (Ok(c), _) => c,
            (Err(e), Some(sid)) if matches!(e.kind(), ErrorKind::InvalidServiceName(..)) => open(&sid).map_err(|x| self.refused(if matches!(x.kind(), ErrorKind::InvalidSid(..)) { e } else { x }))?,
            (Err(e), _) => return Err(self.refused(e)),
        };
        let set = |sql: &str| conn.execute(sql, &[]).map(|_| ()).map_err(|e| self.refused(e));
        conn.set_call_timeout(Some(SHORT)).map_err(|e| self.refused(e))?;
        // Tanggal yang ditulis sebagai teks dibaca sama di semua server, apa pun bahasa dan negaranya.
        set("ALTER SESSION SET NLS_DATE_FORMAT = 'YYYY-MM-DD HH24:MI:SS' NLS_TIMESTAMP_FORMAT = 'YYYY-MM-DD HH24:MI:SS.FF' NLS_TIMESTAMP_TZ_FORMAT = 'YYYY-MM-DD HH24:MI:SS.FF' NLS_NUMERIC_CHARACTERS = '.,'")?;
        Ok(Link { conn, zone: None, since: Instant::now(), state: State::Good })
    }

    fn refused(&self, e: Error) -> Fail {
        let place = if self.host().starts_with('(') { "that address" } else { self.host() };
        let name = self.spec.database.as_deref().unwrap_or_default().trim();
        match (e.kind(), e.db_error_code()) {
            (_, Some(1017)) => {
                let user = self.spec.user.as_deref().unwrap_or_default().trim();
                let at = if self.host().starts_with('(') { place.to_string() } else { format!("{place}, service \"{name}\",") };
                Fail::with(format!("Oracle at {at} refused this password for user \"{user}\"."), message(&e))
            }
            (_, Some(28000)) => Fail::with("This Oracle account is locked. Ask the database administrator to unlock it.", message(&e)),
            (_, Some(28001)) => Fail::with("The password of this Oracle account has expired. Change it in another program first, then connect again.", message(&e)),
            (ErrorKind::InvalidServiceName(..) | ErrorKind::InvalidSid(..), _) => Fail::with(format!("Oracle at {place} is running, but it has no service named \"{name}\"."), message(&e)),
            (ErrorKind::ServerVersionNotSupported, _) => Fail::with("This Oracle version is too old. Tilik needs Oracle Database 11.2 or newer.", message(&e)),
            _ => Fail::with(format!("Can't connect to Oracle at {place}."), message(&e)),
        }
    }

    fn take(&self) -> Res<Link> {
        loop {
            let got = self.idle.lock().unwrap_or_else(|e| e.into_inner()).pop();
            match got {
                Some(l) if l.since.elapsed() < Duration::from_secs(120) && l.conn.ping().is_ok() => return Ok(l),
                Some(_) => continue,
                None => return self.dial(),
            }
        }
    }

    /// Simpan sambungan untuk dipakai lagi. Transaksi bacanya ditutup dulu supaya kueri berikutnya melihat data terbaru.
    fn give(&self, mut l: Link) {
        if l.state == State::Good && l.conn.set_call_timeout(Some(SHORT)).is_ok() && l.conn.rollback().is_ok() {
            l.since = Instant::now();
            let mut idle = self.idle.lock().unwrap_or_else(|e| e.into_inner());
            if idle.len() < LINKS {
                idle.push(l);
            }
        }
    }
}

fn set_zone(l: &mut Link, tz: Tz) -> Result<(), Error> {
    if l.zone == Some(tz) {
        return Ok(());
    }
    if l.conn.execute(&format!("ALTER SESSION SET TIME_ZONE = '{}'", tz.name()), &[]).is_err() {
        // Daftar zona waktu di server lama bisa kurang lengkap, jadi dipakai selisih jamnya.
        let off = Utc::now().with_timezone(&tz).offset().fix().local_minus_utc();
        l.conn.execute(&format!("ALTER SESSION SET TIME_ZONE = '{}{:02}:{:02}'", if off < 0 { "-" } else { "+" }, off.abs() / 3600, off.abs() % 3600 / 60), &[])?;
    }
    l.zone = Some(tz);
    Ok(())
}

/// Jalankan kueri dan alirkan hasilnya. Bernilai benar kalau masih ada baris yang tidak diambil.
/// `asked` berarti bentuk hasilnya ditanyakan lewat server, karena cara biasa membuat driver-nya berhenti.
fn work(l: &mut Link, sql: &str, asked: bool, job: &Job, tx: &Tx) -> Res<bool> {
    let fail = |e| explain(e, job.timeout);
    let end = Instant::now() + job.timeout;
    // Batas waktu drivernya berlaku untuk satu jawaban, jadi sisanya dihitung lagi setiap kali mengambil baris.
    let tick = |c: &Connection| match end.checked_duration_since(Instant::now()) {
        Some(left) => c.set_call_timeout(Some(left.max(Duration::from_millis(50)))).map_err(fail),
        None => Err(too_slow(job.timeout)),
    };
    set_zone(l, job.tz).map_err(fail)?;
    let c = &l.conn;
    c.execute("SET TRANSACTION READ ONLY", &[]).map_err(fail)?;
    tick(c)?;
    let sql = if asked { plain(&l.conn, sql)? } else { sql.into() };
    let mut cur = open(l, &sql, job)?;
    let c = &l.conn;
    let mut kinds: Vec<(Kind, Ty)> = cur.columns().iter().map(kind_of).collect();
    // Kolom yang sudah diketahui memuat jam selalu ditulis dengan jamnya.
    if let Some(h) = job.hints.as_ref().filter(|h| h.len() == kinds.len()) {
        for (k, _) in kinds.iter_mut().zip(h).filter(|(k, h)| k.0 == Kind::Day && h.ty == Ty::Datetime) {
            k.0 = Kind::Moment;
        }
    }
    let cols = cur.columns().iter().zip(&kinds).map(|(c, k)| OutCol::plain(c.name(), k.1)).collect();
    if tx.blocking_send(Msg::Cols(apply_hints(cols, &job.hints))).is_err() {
        return Ok(true);
    }
    let mut out = Vec::new();
    let mut total = 0;
    loop {
        if total % batch_of(job) == 0 {
            tick(c)?;
        }
        let mut row = match hold(|| cur.next()) {
            Some(Some(r)) => r.map_err(fail)?,
            Some(None) => break,
            None => return Err(lose(l, cur)),
        };
        if total == job.max_rows {
            if !out.is_empty() {
                let _ = tx.blocking_send(Msg::Rows(out));
            }
            return Ok(true);
        }
        total += 1;
        out.push(kinds.iter().enumerate().map(|(i, k)| cell(&mut row, i, k.0, job.tz)).collect::<Result<_, _>>().map_err(fail)?);
        if out.len() == BATCH && tx.blocking_send(Msg::Rows(std::mem::take(&mut out))).is_err() {
            return Ok(true);
        }
    }
    if !out.is_empty() {
        let _ = tx.blocking_send(Msg::Rows(out));
    }
    Ok(false)
}

fn batch_of(job: &Job) -> usize {
    BATCH.min(job.max_rows + 1)
}

/// Mulai jalankan kuerinya tanpa mengambil barisnya.
///
/// Driver ini bisa menghentikan seluruh Tilik kalau baris berisi tipe objek dibaca sebelum tipenya dikenal. Jadi bentuk
/// hasilnya ditanyakan dulu, lalu kolom seperti itu diganti sebelum ada baris yang dikirim server.
fn open(l: &mut Link, sql: &str, job: &Job) -> Res<Cursor> {
    let fail = |e: Error| {
        let line = match e.kind() {
            ErrorKind::DbError(d) if d.offset() > 0 && sql.contains('\n') => Some(sql.bytes().take(d.offset()).filter(|b| *b == b'\n').count() + 1),
            _ => None,
        };
        let mut f = explain(e, job.timeout);
        // Pesan Oracle tidak menyebut tempat salahnya, jadi nomor barisnya ditambahkan.
        if let (Some(n), Some(d)) = (line, f.detail.as_mut()) {
            d.push_str(&format!("\nLine {n}"));
        }
        f
    };
    // Tabel yang baru saja dibuat atau diubah belum bisa dibaca dari transaksi baca-saja. Kuerinya sendiri sudah
    // diperiksa hanya membaca, jadi aman dicoba sekali lagi di transaksi biasa.
    let fresh = |e: &Error| e.db_error_code() == Some(1466);
    let start = |c: &Connection, sql: &str| c.statement(sql)?.exclude_from_cache().prefetch_rows(0).fetch_array_size(batch_of(job) as u32).build();
    for last in [false, true] {
        let mut st = start(&l.conn, sql).map_err(fail)?;
        if !st.is_query() {
            return Err(write_blocked());
        }
        match hold(|| st.ensure_fully_parsed()) {
            Some(Err(e)) if fresh(&e) && !last => {
                drop(st);
                l.conn.rollback().map_err(fail)?;
                continue;
            }
            // Di versi 11 driver-nya gagal mencari bentuk tipe objek, dan kesalahannya datang dari blok PL/SQL miliknya.
            Some(Err(e)) if e.db_error_code() == Some(6550) => {
                drop(st);
                l.state = State::Confused;
                return Err(odd());
            }
            Some(r) => r.map_err(fail)?,
            None => {
                let e = lose(l, st);
                l.state = State::Confused;
                return Err(e);
            }
        }
        let sql = readable(sql, &st.out_metadata().iter().map(|c| (c.name().to_string(), kind_of(c).0)).collect::<Vec<_>>())?;
        drop(st);
        let st = start(&l.conn, &sql).map_err(fail)?;
        match hold(move || st.query(&[])) {
            Some(Err(e)) if fresh(&e) && !last => l.conn.rollback().map_err(fail)?,
            Some(r) => return r.map_err(fail),
            None => return Err(lose(l, ())),
        }
    }
    Err(odd())
}

/// Buang sambungan yang driver-nya berhenti mendadak. Membersihkan pernyataannya membuat driver panik sekali lagi, jadi itu
/// juga ditahan. Kalau pernyataannya cuma dilupakan, sambungannya tetap terbuka di server.
fn lose<T>(l: &mut Link, open: T) -> Fail {
    let _ = hold(|| drop(open));
    l.state = State::Broken;
    odd()
}

/// Tanyakan bentuk hasil ke server lewat DBMS_SQL, lalu ganti kolom yang tidak bisa dibaca driver. Kuerinya hanya diurai,
/// tidak dijalankan.
fn plain<'a>(c: &Connection, sql: &'a str) -> Res<Cow<'a, str>> {
    const ASK: &str = "DECLARE
  c INTEGER := DBMS_SQL.OPEN_CURSOR;
  n INTEGER;
  d DBMS_SQL.DESC_TAB3;
  s VARCHAR2(32767);
BEGIN
  DBMS_SQL.PARSE(c, :1, DBMS_SQL.NATIVE);
  DBMS_SQL.DESCRIBE_COLUMNS3(c, n, d);
  FOR i IN 1 .. n LOOP
    s := s || CASE
      WHEN d(i).col_type IN (58, 109) AND d(i).col_type_name = 'XMLTYPE' THEN 'x'
      WHEN d(i).col_type IN (58, 102, 109, 111, 114) THEN 'o'
      ELSE '-' END || d(i).col_name || CHR(0);
  END LOOP;
  DBMS_SQL.CLOSE_CURSOR(c);
  :2 := s;
END;";
    let got = c.execute(ASK, &[&sql, &oracledb::DB_TYPE_VARCHAR]).and_then(|mut r| r.out_bind_data().take::<String>(0));
    let Ok(got) = got else { return Err(odd()) };
    let cols: Vec<_> = got
        .split_terminator('\0')
        .map(|c| {
            let kind = if c.starts_with('x') { Kind::Xml } else if c.starts_with('o') { Kind::Other } else { Kind::Text };
            (c[1..].to_string(), kind)
        })
        .collect();
    readable(sql, &cols)
}

/// Ganti kolom yang tidak bisa dibaca driver: XML menjadi teks, dan objek menjadi keterangan singkat.
fn readable<'a>(sql: &'a str, cols: &[(String, Kind)]) -> Res<Cow<'a, str>> {
    let Some((first, _)) = cols.iter().find(|(_, k)| matches!(k, Kind::Xml | Kind::Other)) else { return Ok(sql.into()) };
    let mut seen = HashSet::new();
    if cols.iter().any(|(n, _)| n.contains(['"', '\0']) || !seen.insert(n)) {
        return Err(Fail::new(format!("The column \"{first}\" has a type that Tilik can't read. Leave it out, or give every column its own name so Tilik can skip it.")));
    }
    let list: Vec<String> = cols
        .iter()
        .map(|(n, k)| match k {
            Kind::Xml => format!("XMLSERIALIZE(CONTENT \"{n}\" AS CLOB) AS \"{n}\""),
            Kind::Other => format!("CASE WHEN \"{n}\" IS NOT NULL THEN '(can''t be shown)' END AS \"{n}\""),
            _ => format!("\"{n}\""),
        })
        .collect();
    Ok(format!("SELECT {} FROM (\n{sql}\n)", list.join(", ")).into())
}

impl Db {
    pub fn new(spec: &ConnSpec) -> Db {
        Db { pool: Arc::new(Pool { spec: spec.clone(), idle: Mutex::default(), exact: AtomicBool::default() }), gate: Arc::new(Semaphore::new(LINKS)) }
    }

    async fn apart<T: Send + 'static>(&self, f: impl FnOnce(&Pool) -> Res<T> + Send + 'static) -> Res<T> {
        let pool = self.pool.clone();
        tokio::task::spawn_blocking(move || f(&pool)).await.map_err(|e| Fail::with("The query stopped unexpectedly.", e))?
    }

    pub async fn run(&self, job: Job, tx: Tx) -> Res<bool> {
        // Akhir baris disamakan dulu, supaya batas komentar yang diperiksa sama dengan yang dibaca server.
        let sql = inspect(&job.sql.replace("\r\n", "\n").replace('\r', "\n"))?.to_string();
        let slot = self.gate.clone().acquire_owned().await.map_err(|e| Fail::with("The query queue is closed.", e))?;
        let limit = job.timeout;
        let out = tx.clone();
        let who = Arc::new(Mutex::new(None));
        let mine = who.clone();
        let task = self.apart(move |p| {
            let _slot = slot;
            let go = |asked| {
                let mut l = p.take()?;
                *mine.lock().unwrap_or_else(|e| e.into_inner()) = l.conn.session_id().ok().zip(l.conn.serial_num().ok());
                let r = work(&mut l, &sql, asked, &job, &out);
                let state = l.state;
                p.give(l);
                Ok::<_, Fail>((r, state))
            };
            match go(false)? {
                (_, State::Confused) => go(true)?.0,
                (r, _) => r,
            }
        });
        tokio::select! {
            r = task => r,
            _ = tx.closed() => {
                // Driver-nya tidak bisa menyela kueri dari luar. Perintah batal dicoba lewat sambungan lain, dan hanya
                // berhasil kalau akunnya diizinkan. Kalau tidak, server berhenti sendiri saat batas waktunya habis.
                let busy = *who.lock().unwrap_or_else(|e| e.into_inner());
                if let Some((sid, serial)) = busy {
                    let pool = self.pool.clone();
                    tokio::task::spawn_blocking(move || {
                        if let Ok(l) = pool.take() {
                            let _ = l.conn.execute(&format!("ALTER SYSTEM CANCEL SQL '{sid}, {serial}'"), &[]);
                            pool.give(l);
                        }
                    });
                }
                Err(too_slow(limit))
            }
        }
    }

    pub async fn ping(&self) -> Res<String> {
        self.apart(|p| {
            let l = p.take()?;
            let v = l.conn.version().map_err(|e| p.refused(e))?;
            p.give(l);
            Ok(format!("Oracle Database {v}"))
        })
        .await
    }

    /// Skema yang bisa dibaca akun ini, beserta banyaknya tabel.
    pub async fn schemas(&self) -> Res<Vec<(String, i64)>> {
        self.apart(|p| {
            let l = p.take()?;
            let out = ours(&l.conn).and_then(|ours| {
                all(&l.conn, &format!("SELECT o.owner, COUNT(DISTINCT o.object_name) FROM all_objects o WHERE {ours} GROUP BY o.owner ORDER BY o.owner"), |r| Ok((r.take(0)?, r.take(1)?)))
            });
            p.give(l);
            out
        })
        .await
    }

    pub async fn describe(&self) -> Res<Vec<RawTable>> {
        self.apart(|p| {
            let l = p.take()?;
            let out = catalog(&l.conn, &p.spec.schemas);
            p.give(l);
            out
        })
        .await
    }
}

/// Baca seluruh hasil sebuah kueri kamus data.
fn all<T>(c: &Connection, sql: &str, f: impl Fn(&mut Row) -> Result<T, Error>) -> Res<Vec<T>> {
    let bad = |e| explain(e, Duration::from_secs(120));
    c.set_call_timeout(Some(Duration::from_secs(120))).map_err(bad)?;
    let st = c.statement(sql).map_err(bad)?.exclude_from_cache().prefetch_rows(BATCH as u32).fetch_array_size(2000).build().map_err(bad)?;
    st.query(&[]).map_err(bad)?.map(|r| r.and_then(|mut r| f(&mut r)).map_err(bad)).collect()
}

/// Syarat untuk tabel yang bukan bawaan Oracle.
///
/// Penandanya baru ada sejak versi 12. Di versi 11 pemilik bawaannya disebut satu per satu, dan tabel bawaan di akun
/// SYSTEM dikenali dari namanya, karena akun itu juga dipakai orang untuk menyimpan tabelnya sendiri. Namanya dicocokkan
/// seketat mungkin, supaya tabel orang seperti SALES$ atau MVIEW_SALES tetap tampil.
fn not_built_in(major: usize) -> &'static str {
    if major >= 12 {
        return "o.oracle_maintained = 'N'";
    }
    "o.owner NOT IN ('ANONYMOUS', 'APEX_PUBLIC_USER', 'APPQOSSYS', 'CTXSYS', 'DBSNMP', 'DIP', 'DMSYS', 'DVF', 'DVSYS', 'EXFSYS', 'LBACSYS', 'MDDATA', 'MDSYS', 'MGMT_VIEW', 'OLAPSYS',
             'ORACLE_OCM', 'ORDDATA', 'ORDPLUGINS', 'ORDSYS', 'OUTLN', 'OWBSYS', 'OWBSYS_AUDIT', 'SI_INFORMTN_SCHEMA', 'SPATIAL_CSW_ADMIN_USR', 'SPATIAL_WFS_ADMIN_USR', 'SYS', 'SYSMAN',
             'TSMSYS', 'WKPROXY', 'WKSYS', 'WK_TEST', 'WMSYS', 'XDB', 'XS$NULL')
           AND NOT (o.owner = 'SYSTEM' AND REGEXP_LIKE(o.object_name, '^(AQ\\$|DEF\\$_|LOGMNR|LOGSTDBY\\$|MVIEW\\$_|REPCAT\\$_)|^(HELP|OL\\$(HINTS|NODES)?|PRODUCT_PRIVS|SQLPLUS_PRODUCT_PROFILE|MVIEW_(EVALUATIONS|EXCEPTIONS|FILTER|FILTERINSTANCE|LOG|RECOMMENDATIONS|WORKLOAD))$', 'c'))"
}

/// Syarat untuk objek `o` yang ditampilkan. Tabel bawaan Oracle, isi keranjang sampah, dan tabel pembantu tidak ikut.
fn ours(c: &Connection) -> Res<String> {
    let own = not_built_in(c.version().map_err(|e| explain(e, SHORT))?.0);
    Ok(format!(
        "o.object_type IN ('TABLE', 'VIEW') AND {own} AND o.secondary = 'N' AND o.temporary = 'N'
           AND o.object_name NOT LIKE 'BIN$%' AND o.object_name NOT LIKE 'MLOG$\\_%' ESCAPE '\\' AND o.object_name NOT LIKE 'RUPD$\\_%' ESCAPE '\\'
           AND (o.owner = SYS_CONTEXT('USERENV', 'CURRENT_SCHEMA') OR (o.owner NOT LIKE 'APEX\\_%' ESCAPE '\\' AND o.owner NOT IN ('FLOWS_FILES', 'ORDS_METADATA', 'ORDS_PUBLIC_USER')))"
    ))
}

/// Syarat untuk skema yang dipilih, atau kosong kalau semuanya dibaca. Satu daftar IN paling banyak berisi 1000 nama.
fn chosen(schemas: &[String]) -> String {
    let lists: Vec<String> = schemas.chunks(500).map(|some| format!("o.owner IN ({})", some.iter().map(|s| format!("'{}'", s.replace('\'', "''"))).collect::<Vec<_>>().join(", "))).collect();
    if lists.is_empty() { String::new() } else { format!(" AND ({})", lists.join(" OR ")) }
}

fn catalog(c: &Connection, schemas: &[String]) -> Res<Vec<RawTable>> {
    type Text = Option<String>;
    let need = |r: &mut Row, i: usize| Ok::<String, Error>(r.take::<Text>(i)?.unwrap_or_default());
    let me = all(c, "SELECT SYS_CONTEXT('USERENV', 'CURRENT_SCHEMA') FROM dual", |r| need(r, 0))?.pop().unwrap_or_default();

    let (ours, chosen) = (ours(c)?, chosen(schemas));
    let found = all(
        c,
        &format!("SELECT o.owner, o.object_name, o.object_type, t.num_rows, m.comments
         FROM all_objects o
         LEFT JOIN all_tables t ON t.owner = o.owner AND t.table_name = o.object_name
         LEFT JOIN all_tab_comments m ON m.owner = o.owner AND m.table_name = o.object_name
         WHERE {ours}{chosen}
           AND (t.table_name IS NULL OR (t.nested = 'NO' AND (t.iot_type IS NULL OR t.iot_type = 'IOT')))
         ORDER BY o.owner, o.object_name"),
        |r| Ok((need(r, 0)?, need(r, 1)?, need(r, 2)?, r.take::<Option<OracleNumber>>(3)?, r.take::<Text>(4)?)),
    )?;
    let mut out = Vec::with_capacity(found.len());
    let mut at: HashMap<(String, String), usize> = HashMap::new();
    for (owner, name, kind, rows, note) in found {
        let view = kind == "VIEW";
        // Nama tabel bisa muncul dua kali kalau tabelnya juga punya objek pembantu.
        if at.contains_key(&(owner.clone(), name.clone())) {
            continue;
        }
        at.insert((owner.clone(), name.clone()), out.len());
        out.push(RawTable {
            // Tabel milik sendiri ditulis tanpa skema, seperti kebiasaan di Oracle.
            schema: (owner != me).then_some(owner),
            name,
            kind: if view { "view" } else { "table" }.into(),
            description: note.filter(|n| !n.trim().is_empty()),
            rows: rows.filter(|_| !view).and_then(|n| n.to_string().parse().ok()),
            cols: vec![],
        });
    }

    let owners: BTreeSet<&String> = at.keys().map(|k| &k.0).collect();
    let owners: Vec<String> = owners.into_iter().map(|o| format!("'{}'", o.replace('\'', "''"))).collect();
    let mut keys: HashMap<(String, String), Vec<(String, String)>> = HashMap::new();
    let mut rules = vec![];
    for some in owners.chunks(500) {
        let list = some.join(", ");
        let cols = all(
            c,
            &format!(
                "SELECT c.owner, c.table_name, c.column_name, c.data_type, c.data_precision, c.data_scale, c.char_length, m.comments
                 FROM all_tab_cols c
                 LEFT JOIN all_col_comments m ON m.owner = c.owner AND m.table_name = c.table_name AND m.column_name = c.column_name
                 WHERE c.owner IN ({list}) AND c.hidden_column = 'NO' ORDER BY c.owner, c.table_name, c.column_id"
            ),
            |r| Ok((need(r, 0)?, need(r, 1)?, need(r, 2)?, need(r, 3)?, r.take::<Option<i64>>(4)?, r.take::<Option<i64>>(5)?, r.take::<Option<i64>>(6)?, r.take::<Text>(7)?)),
        )?;
        for (owner, table, name, t, precision, scale, len, note) in cols {
            let Some(i) = at.get(&(owner, table)) else { continue };
            let db_type = match (t.as_str(), precision, scale, len) {
                ("NUMBER", Some(p), Some(s), _) if s != 0 => format!("NUMBER({p},{s})"),
                ("NUMBER", Some(p), ..) => format!("NUMBER({p})"),
                ("NUMBER", None, Some(0), _) => "INTEGER".into(),
                (_, _, _, Some(n)) if n > 0 => format!("{t}({n})"),
                _ => t.clone(),
            };
            out[*i].cols.push(RawCol { name, db_type, ty: Some(kind_of_column(&t, precision, scale)), pk: false, fk: None, description: note.filter(|n| !n.trim().is_empty()) });
        }
        rules.extend(all(
            c,
            &format!("SELECT owner, constraint_name, constraint_type, table_name, r_owner, r_constraint_name FROM all_constraints WHERE owner IN ({list}) AND constraint_type IN ('P', 'R') AND status = 'ENABLED'"),
            |r| Ok((need(r, 0)?, need(r, 1)?, need(r, 2)?, need(r, 3)?, need(r, 4)?, need(r, 5)?)),
        )?);
        for (owner, rule, table, col) in all(
            c,
            &format!("SELECT owner, constraint_name, table_name, column_name FROM all_cons_columns WHERE owner IN ({list}) ORDER BY owner, constraint_name, position"),
            |r| Ok((need(r, 0)?, need(r, 1)?, need(r, 2)?, need(r, 3)?)),
        )? {
            keys.entry((owner, rule)).or_default().push((table, col));
        }
    }
    let mut linked = HashSet::new();
    for (owner, rule, kind, table, r_owner, r_rule) in rules {
        // Kunci gabungan bukan pengenal tunggal, dan hubungan lewat beberapa kolom tidak bisa ditelusuri otomatis.
        let Some([(_, col)]) = keys.get(&(owner.clone(), rule)).map(Vec::as_slice) else { continue };
        let Some(cell) = at.get(&(owner.clone(), table.clone())).and_then(|i| out[*i].cols.iter_mut().find(|x| x.name == *col)) else { continue };
        if kind == "P" {
            cell.pk = true;
        } else if let Some([(to, to_col)]) = keys.get(&(r_owner.clone(), r_rule)).map(Vec::as_slice)
            && linked.insert((owner, table, col.clone()))
        {
            cell.fk = Some((Some(if r_owner == me { String::new() } else { r_owner }), to.clone(), to_col.clone()));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn chosen_schemas_fit_in_lists_oracle_accepts() {
        assert_eq!(chosen(&[]), "");
        assert_eq!(chosen(&["HR".into(), "O'X".into()]), " AND (o.owner IN ('HR', 'O''X'))");
        let many: Vec<String> = (0..501).map(|i| format!("S{i}")).collect();
        assert!(chosen(&many).ends_with("'S499') OR o.owner IN ('S500'))"));
    }

    #[test]
    fn password_ends_are_cleaned_like_other_programs_do() {
        for (typed, clean) in [("rahasia ", "rahasia"), (" ra ha\t", "ra ha"), ("\"rahasia\"", "rahasia"), ("rahasia\r\n", "rahasia")] {
            assert_eq!(bare(typed), Some(clean), "{typed:?}");
        }
        for same in ["rahasia", "ra ha", "ra\"ha", "\"rahasia", "\"\"", "  "] {
            assert_eq!(bare(same), None, "{same:?}");
        }
    }

    #[test]
    fn only_single_read_queries_pass() {
        assert_eq!(inspect("  SELECT 1 FROM dual;\n/\n").unwrap(), "SELECT 1 FROM dual");
        assert_eq!(inspect("select 6\n/\n2 from dual").unwrap(), "select 6\n/\n2 from dual");
        for ok in ["(select 1 from dual)", "/* hi */ with a as (select 1 x from dual) select * from a", "select ';' x, q'[it's; drop]' y from dual -- ; drop", "select \"DELETE\" from t"] {
            assert!(inspect(ok).is_ok(), "should run: {ok}");
        }
        for bad in [
            "",
            "-- nothing",
            "drop table t",
            "create table t(a number)",
            "begin delete from t; end;",
            "explain plan for select 1 from dual",
            "select 1 from dual; drop table t",
            "with function f return number is pragma autonomous_transaction; begin return 1; end; select f from dual",
            "select * from (WITH /* x */ \n Procedure p is begin null; end; select 1 from dual)",
            "select q'[x]' from dual; delete from t",
            "select * from t for /* x */ update",
            "select 1q'[']' from (with function f return number is begin return 1; end; select f from dual)",
        ] {
            assert!(inspect(bad).is_err(), "should be refused: {bad}");
        }
    }

    #[test]
    fn times_look_the_same_in_a_whole_column() {
        let mut rows = vec![vec![json!("2024-01-01"), json!("2024-01-01")], vec![json!("2024-01-01 10:00:00"), json!(null)]];
        even(&[OutCol::plain("a", Ty::Datetime), OutCol::plain("b", Ty::Date)], &mut rows);
        assert_eq!(rows, vec![vec![json!("2024-01-01 00:00:00"), json!("2024-01-01")], vec![json!("2024-01-01 10:00:00"), json!(null)]]);
    }

    #[test]
    fn numbers_and_dates_settle_on_what_they_hold() {
        assert_eq!(settle(Ty::Float, [json!(1), json!(null), json!("12345678901234567890")].iter()), Ty::Int);
        assert_eq!(settle(Ty::Float, [json!(1), json!(1.5)].iter()), Ty::Float);
        assert_eq!(settle(Ty::Float, [json!(null)].iter()), Ty::Float);
        assert_eq!(settle(Ty::Datetime, [json!("2024-01-01"), json!(null)].iter()), Ty::Date);
        assert_eq!(settle(Ty::Datetime, [json!("2024-01-01"), json!("2024-01-01 10:00:00")].iter()), Ty::Datetime);
    }

    #[test]
    fn addresses_are_built_safely() {
        let pool = |host: &str, name: &str, ssl: &str| Pool { spec: ConnSpec { host: Some(host.into()), database: Some(name.into()), ssl: Some(ssl.into()), ..Default::default() }, idle: Mutex::default(), exact: AtomicBool::default() };
        assert_eq!(pool("db", "ORCL", "off").targets().unwrap().0, "(DESCRIPTION=(ADDRESS=(PROTOCOL=tcp)(HOST=db)(PORT=1521))(CONNECT_DATA=(SERVICE_NAME=ORCL)))");
        assert!(pool("db", "ORCL", "verify").targets().unwrap().1.unwrap().contains("(PROTOCOL=tcps)(HOST=db)(PORT=2484))(CONNECT_DATA=(SID=ORCL)"));
        assert!(pool("db", "x)(SERVER=y", "off").targets().is_err());
        assert!(pool("db", " ", "off").targets().is_err());
        assert_eq!(pool("(DESCRIPTION=(x=y))", "", "off").targets().unwrap(), ("(DESCRIPTION=(x=y))".into(), None));
    }
}
