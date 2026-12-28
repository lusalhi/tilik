//! Sambungan ke database sumber. Semua kueri berjalan sebagai kueri baca dan
//! hasilnya dialirkan sedikit demi sedikit lewat saluran.
pub mod duck;
pub mod mysql;
pub mod oracle;
pub mod postgres;
pub mod sqlite;

use crate::query::sql::Dialect;
use crate::types::{Fail, OutCol, Res, Ty};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::{Receiver, Sender, channel};

pub const BATCH: usize = 500;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ConnSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// "auto", "verify", atau "off"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssl: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ca_path: Option<String>,
    /// Skema yang dibaca. Kosong berarti semuanya.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub schemas: Vec<String>,
}

impl ConnSpec {
    pub fn ssl_mode(&self) -> &str {
        self.ssl.as_deref().unwrap_or("auto")
    }
}

#[derive(Clone, Debug)]
pub struct Job {
    pub sql: String,
    pub params: Vec<String>,
    /// Kolom yang sudah diketahui dari penyusun kueri.
    pub hints: Option<Vec<OutCol>>,
    pub max_rows: usize,
    pub timeout: Duration,
    pub tz: Tz,
}

pub enum Msg {
    Cols(Vec<OutCol>),
    Rows(Vec<Vec<Value>>),
}
pub type Tx = Sender<Msg>;

#[derive(Debug, Serialize)]
pub struct Rows {
    pub cols: Vec<OutCol>,
    pub rows: Vec<Vec<Value>>,
    pub truncated: bool,
}

/// Bentuk mentah sebuah tabel hasil pembacaan struktur database.
#[derive(Debug, Default, Clone)]
pub struct RawTable {
    pub schema: Option<String>,
    pub name: String,
    pub kind: String,
    pub description: Option<String>,
    pub rows: Option<i64>,
    pub cols: Vec<RawCol>,
}

#[derive(Debug, Default, Clone)]
pub struct RawCol {
    pub name: String,
    pub db_type: String,
    pub ty: Option<Ty>,
    pub pk: bool,
    /// (skema, tabel, kolom) tujuan
    pub fk: Option<(Option<String>, String, String)>,
    pub description: Option<String>,
}

pub enum Engine {
    Sqlite(sqlite::Db),
    Duckdb(duck::Db),
    Postgres(postgres::Db),
    Mysql(mysql::Db),
    Oracle(oracle::Db),
}

impl Engine {
    pub fn new(d: Dialect, spec: &ConnSpec) -> Engine {
        match d {
            Dialect::Sqlite => Engine::Sqlite(sqlite::Db::new(spec)),
            Dialect::Duckdb => Engine::Duckdb(duck::Db::new(spec)),
            Dialect::Postgres => Engine::Postgres(postgres::Db::new(spec)),
            Dialect::Mysql => Engine::Mysql(mysql::Db::new(spec)),
            Dialect::Oracle => Engine::Oracle(oracle::Db::new(spec)),
        }
    }
    async fn run(&self, job: Job, tx: Tx) -> Res<bool> {
        match self {
            Engine::Sqlite(d) => d.run(job, tx).await,
            Engine::Duckdb(d) => d.run(job, tx).await,
            Engine::Postgres(d) => d.run(job, tx).await,
            Engine::Mysql(d) => d.run(job, tx).await,
            Engine::Oracle(d) => d.run(job, tx).await,
        }
    }
    pub async fn ping(&self) -> Res<String> {
        let limit = Duration::from_secs(20);
        let f = async {
            match self {
                Engine::Sqlite(d) => d.ping().await,
                Engine::Duckdb(d) => d.ping().await,
                Engine::Postgres(d) => d.ping().await,
                Engine::Mysql(d) => d.ping().await,
                Engine::Oracle(d) => d.ping().await,
            }
        };
        tokio::time::timeout(limit, f).await.unwrap_or_else(|_| Err(Fail::new("The database did not respond within 20 seconds. Check the address and your network.")))
    }
    /// Skema yang bisa dibaca akun ini, beserta banyaknya tabel. Kosong untuk database yang tidak bisa dipilih skemanya.
    pub async fn schemas(&self) -> Res<Vec<(String, i64)>> {
        match self {
            Engine::Postgres(d) => d.schemas().await,
            Engine::Oracle(d) => d.schemas().await,
            Engine::Sqlite(_) | Engine::Duckdb(_) | Engine::Mysql(_) => Ok(vec![]),
        }
    }

    pub async fn describe(&self) -> Res<Vec<RawTable>> {
        match self {
            Engine::Sqlite(d) => d.describe().await,
            Engine::Duckdb(d) => d.describe().await,
            Engine::Postgres(d) => d.describe().await,
            Engine::Mysql(d) => d.describe().await,
            Engine::Oracle(d) => d.describe().await,
        }
    }
}

/// Mulai kueri dan kembalikan ujung penerima. Kalau penerimanya dibuang,
/// kueri di database ikut dibatalkan.
pub fn stream(e: Arc<Engine>, job: Job) -> (Receiver<Msg>, tokio::task::JoinHandle<Res<bool>>) {
    let (tx, rx) = channel(4);
    let h = tokio::spawn(async move { e.run(job, tx).await });
    (rx, h)
}

pub async fn collect(e: Arc<Engine>, job: Job) -> Res<Rows> {
    let native = job.hints.is_none();
    let (loose, oracle) = (native && matches!(*e, Engine::Sqlite(_)), native && matches!(*e, Engine::Oracle(_)));
    let (mut rx, h) = stream(e, job);
    let mut cols = Vec::new();
    let mut rows = Vec::new();
    while let Some(m) = rx.recv().await {
        match m {
            Msg::Cols(c) => cols = c,
            Msg::Rows(r) => rows.extend(r),
        }
    }
    let truncated = h.await.map_err(|e| Fail::with("The query stopped unexpectedly.", e))??;
    if loose || oracle {
        for (i, c) in cols.iter_mut().enumerate() {
            let vals = rows.iter().map(|r: &Vec<Value>| &r[i]);
            c.ty = if oracle { oracle::settle(c.ty, vals) } else { refine(c.ty, vals) };
        }
        if oracle {
            oracle::even(&cols, &mut rows);
        }
    }
    Ok(Rows { cols, rows, truncated })
}

/// SQLite tidak mewajibkan tipe, jadi tipe kolom ditebak dari isinya.
pub fn refine<'a>(ty: Ty, vals: impl Iterator<Item = &'a Value>) -> Ty {
    if !matches!(ty, Ty::Unknown | Ty::Text | Ty::Date | Ty::Datetime) {
        return ty;
    }
    let (mut n, mut int, mut num, mut date, mut time) = (0usize, 0usize, 0usize, 0usize, 0usize);
    for v in vals {
        match v {
            Value::Null => continue,
            Value::Number(x) if x.is_i64() => {
                int += 1;
                num += 1;
            }
            Value::Number(_) => num += 1,
            Value::String(s) => match moment_kind(s) {
                Some(Ty::Date) => date += 1,
                Some(_) => time += 1,
                None => {}
            },
            _ => {}
        }
        n += 1;
        if n > 5000 {
            break;
        }
    }
    if n == 0 {
        return if ty == Ty::Unknown { Ty::Text } else { ty };
    }
    if int == n {
        Ty::Int
    } else if num == n {
        Ty::Float
    } else if date == n {
        Ty::Date
    } else if date + time == n {
        Ty::Datetime
    } else {
        Ty::Text
    }
}

/// Kenali teks ISO: `2024-01-31` atau `2024-01-31 10:20[:30]`.
pub fn moment_kind(s: &str) -> Option<Ty> {
    let b = s.as_bytes();
    if b.len() < 10 || !s.is_char_boundary(10) || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    chrono::NaiveDate::parse_from_str(&s[..10], "%Y-%m-%d").ok()?;
    if b.len() == 10 {
        return Some(Ty::Date);
    }
    let clock = &b[11..];
    let ok = matches!(b[10], b' ' | b'T')
        && clock.len() >= 5
        && clock[..2].iter().all(u8::is_ascii_digit)
        && clock[2] == b':'
        && clock[3..5].iter().all(u8::is_ascii_digit)
        && clock[5..].iter().all(|c| c.is_ascii_digit() || matches!(c, b':' | b'.' | b'+' | b'-' | b'Z' | b' '));
    ok.then_some(Ty::Datetime)
}

pub fn apply_hints(cols: Vec<OutCol>, hints: &Option<Vec<OutCol>>) -> Vec<OutCol> {
    match hints {
        Some(h) if h.len() == cols.len() => {
            h.iter().zip(cols).map(|(h, c)| OutCol { ty: if h.ty == Ty::Unknown { c.ty } else { h.ty }, ..h.clone() }).collect()
        }
        _ => {
            // Nama kembar dari SQL bebas dibedakan supaya bisa dirujuk.
            let mut used = std::collections::HashSet::new();
            cols.into_iter()
                .map(|mut c| {
                    c.name = crate::query::compile::unique(&mut used, &c.name);
                    c
                })
                .collect()
        }
    }
}

pub fn hex(b: &[u8]) -> Value {
    let mut s = String::from("0x");
    for x in b.iter().take(32) {
        s.push_str(&format!("{x:02x}"));
    }
    if b.len() > 32 {
        s.push('…');
    }
    Value::String(s)
}

pub fn too_slow(t: Duration) -> Fail {
    Fail::new(format!("The query was stopped because it took more than {} seconds. Narrow down the data or raise the time limit in Settings.", t.as_secs()))
}

pub fn write_blocked() -> Fail {
    Fail::new("Tilik only reads data. Commands that change data are not run.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dates_are_recognised_only_when_real() {
        assert_eq!(moment_kind("2024-02-29"), Some(Ty::Date));
        assert_eq!(moment_kind("2023-02-29"), None);
        assert_eq!(moment_kind("2024-01-05T10:20:30.123Z"), Some(Ty::Datetime));
        assert_eq!(moment_kind("2024-01-05 coffee"), None);
        assert_eq!(moment_kind("0812-3456-789"), None);
        assert_eq!(moment_kind("2024-01-0é"), None);
    }

    #[test]
    fn mixed_columns_stay_text() {
        let v = [json!("2024-01-01"), json!(null), json!("tomorrow")];
        assert_eq!(refine(Ty::Unknown, v.iter()), Ty::Text);
        let v = [json!(1), json!(null), json!(2.5)];
        assert_eq!(refine(Ty::Unknown, v.iter()), Ty::Float);
        let v = [json!("2024-01-01"), json!("2024-01-01 10:00:00")];
        assert_eq!(refine(Ty::Unknown, v.iter()), Ty::Datetime);
    }
}
