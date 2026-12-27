use super::{BATCH, ConnSpec, Job, Msg, RawCol, RawTable, Tx, apply_hints, hex, too_slow, write_blocked};
use crate::types::{Fail, OutCol, Res, Ty, json_decimal, json_float, json_int};
use chrono::{Offset, Utc};
use mysql_async::consts::{ColumnFlags, ColumnType};
use mysql_async::prelude::Queryable;
use mysql_async::{Column, Conn, Opts, OptsBuilder, Params, QueryResult, Row, SslOpts, Value as My};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

pub struct Db {
    spec: ConnSpec,
    idle: Mutex<Vec<(Conn, Instant)>>,
    gate: Semaphore,
}

fn explain(e: mysql_async::Error, limit: Duration) -> Fail {
    if let mysql_async::Error::Server(s) = &e {
        return match s.code {
            1792 | 1290 => write_blocked(),
            3024 | 1969 | 1317 => too_slow(limit),
            _ => Fail::with("MySQL rejected this query.", &s.message),
        };
    }
    Fail::with("MySQL rejected this query.", e)
}

/// Mode hanya-baca MySQL tidak mencegah `SELECT ... INTO OUTFILE` menulis berkas di server.
fn writes_file(sql: &str) -> bool {
    let words: Vec<String> = sql.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).map(str::to_uppercase).collect();
    words.windows(2).any(|w| w[0] == "INTO" && matches!(w[1].as_str(), "OUTFILE" | "DUMPFILE"))
}

fn kind_of(c: &Column) -> Ty {
    use ColumnType::*;
    let binary = c.character_set() == 63;
    match c.column_type() {
        MYSQL_TYPE_TINY if c.column_length() == 1 => Ty::Bool,
        MYSQL_TYPE_BIT if c.column_length() == 1 => Ty::Bool,
        MYSQL_TYPE_TINY | MYSQL_TYPE_SHORT | MYSQL_TYPE_LONG | MYSQL_TYPE_LONGLONG | MYSQL_TYPE_INT24 | MYSQL_TYPE_YEAR | MYSQL_TYPE_BIT => Ty::Int,
        MYSQL_TYPE_FLOAT | MYSQL_TYPE_DOUBLE => Ty::Float,
        MYSQL_TYPE_DECIMAL | MYSQL_TYPE_NEWDECIMAL => {
            if c.decimals() == 0 { Ty::Int } else { Ty::Float }
        }
        MYSQL_TYPE_DATE | MYSQL_TYPE_NEWDATE => Ty::Date,
        MYSQL_TYPE_DATETIME | MYSQL_TYPE_TIMESTAMP | MYSQL_TYPE_DATETIME2 | MYSQL_TYPE_TIMESTAMP2 => Ty::Datetime,
        MYSQL_TYPE_TIME | MYSQL_TYPE_TIME2 => Ty::Time,
        MYSQL_TYPE_JSON => Ty::Json,
        MYSQL_TYPE_GEOMETRY => Ty::Binary,
        MYSQL_TYPE_NULL => Ty::Unknown,
        _ if binary && !c.flags().contains(ColumnFlags::ENUM_FLAG) => Ty::Binary,
        _ => Ty::Text,
    }
}

fn cell(v: My, ty: Ty, ct: ColumnType) -> Value {
    let flag = |n: i64| if ty == Ty::Bool { Value::Bool(n != 0) } else { json_int(n) };
    match v {
        My::NULL => Value::Null,
        My::Int(n) => flag(n),
        My::UInt(n) => i64::try_from(n).map(flag).unwrap_or_else(|_| Value::String(n.to_string())),
        My::Float(n) => json_decimal(&n.to_string()),
        My::Double(n) => json_float(n),
        My::Date(0, ..) => Value::Null,
        My::Date(y, m, d, h, i, s, us) => {
            let mut t = format!("{y:04}-{m:02}-{d:02}");
            if ty != Ty::Date || h + i + s > 0 {
                t.push_str(&format!(" {h:02}:{i:02}:{s:02}"));
                if us > 0 {
                    t.push_str(&format!(".{:03}", us / 1000));
                }
            }
            Value::String(t)
        }
        My::Time(neg, d, h, m, s, _) => Value::String(format!("{}{:02}:{m:02}:{s:02}", if neg { "-" } else { "" }, d * 24 + h as u32)),
        My::Bytes(b) => {
            if ct == ColumnType::MYSQL_TYPE_BIT {
                return flag(b.iter().take(8).fold(0i64, |a, x| (a << 8) | *x as i64));
            }
            if ty == Ty::Binary {
                return hex(&b);
            }
            let s = String::from_utf8_lossy(&b).into_owned();
            match ty {
                Ty::Int | Ty::Float => json_decimal(&s),
                Ty::Bool => Value::Bool(s != "0"),
                Ty::Date | Ty::Datetime if s.starts_with("0000-00-00") => Value::Null,
                _ => Value::String(s),
            }
        }
    }
}

impl Db {
    pub fn new(spec: &ConnSpec) -> Db {
        Db { spec: spec.clone(), idle: Mutex::new(Vec::new()), gate: Semaphore::new(6) }
    }

    fn opts(&self, tls: bool) -> Opts {
        let s = &self.spec;
        let mut b = OptsBuilder::default()
            .ip_or_hostname(s.host.clone().map(|h| h.trim().to_string()).filter(|h| !h.is_empty()).unwrap_or_else(|| "127.0.0.1".into()))
            .tcp_port(s.port.unwrap_or(3306))
            .user(s.user.clone().filter(|u| !u.is_empty()))
            .pass(s.password.clone().filter(|p| !p.is_empty()))
            .db_name(s.database.clone().filter(|d| !d.is_empty()))
            .prefer_socket(false);
        if tls {
            let mut o = SslOpts::default();
            if s.ssl_mode() == "verify" {
                if let Some(p) = s.ca_path.as_deref().filter(|p| !p.trim().is_empty()) {
                    o = o.with_root_certs(vec![PathBuf::from(p).into()]);
                }
            } else {
                o = o.with_danger_accept_invalid_certs(true).with_danger_skip_domain_validation(true);
            }
            b = b.ssl_opts(o);
        }
        b.into()
    }

    async fn dial(&self) -> Res<Conn> {
        let host = self.spec.host.clone().unwrap_or_else(|| "127.0.0.1".into());
        let bad = |e: mysql_async::Error| {
            let d = match &e {
                mysql_async::Error::Server(s) => s.message.clone(),
                e => e.to_string(),
            };
            Fail::with(format!("Can't connect to MySQL at {host}."), d)
        };
        let limit = Duration::from_secs(12);
        let slow = || Fail::new(format!("MySQL at {host} did not respond within 12 seconds."));
        let mode = self.spec.ssl_mode();
        if mode != "off" {
            match tokio::time::timeout(limit, Conn::new(self.opts(true))).await.map_err(|_| slow())? {
                Ok(c) => return Ok(c),
                // Mode auto kembali ke sambungan biasa hanya kalau server memang tidak punya TLS.
                Err(mysql_async::Error::Driver(mysql_async::DriverError::NoClientSslFlagFromServer)) if mode == "auto" => {}
                Err(e) => return Err(bad(e)),
            }
        }
        tokio::time::timeout(limit, Conn::new(self.opts(false))).await.map_err(|_| slow())?.map_err(bad)
    }

    async fn take(&self) -> Res<Conn> {
        loop {
            let got = self.idle.lock().unwrap_or_else(|e| e.into_inner()).pop();
            match got {
                Some((mut c, t)) if t.elapsed() < Duration::from_secs(120) => {
                    if c.ping().await.is_ok() {
                        return Ok(c);
                    }
                }
                Some(_) => continue,
                None => {
                    let mut c = self.dial().await?;
                    c.query_drop("SET SESSION TRANSACTION READ ONLY").await.map_err(|e| explain(e, Duration::ZERO))?;
                    return Ok(c);
                }
            }
        }
    }

    fn give(&self, c: Conn) {
        self.idle.lock().unwrap_or_else(|e| e.into_inner()).push((c, Instant::now()));
    }

    pub async fn run(&self, job: Job, tx: Tx) -> Res<bool> {
        if writes_file(&job.sql) {
            return Err(write_blocked());
        }
        let _slot = self.gate.acquire().await.map_err(|e| Fail::with("The query queue is closed.", e))?;
        let mut c = self.take().await?;
        let id = c.id();
        let limit = job.timeout;
        let done = tokio::select! {
            r = tokio::time::timeout(limit + Duration::from_secs(3), work(&mut c, &job, &tx)) => r.ok(),
            _ = tx.closed() => None,
        };
        match done {
            // Sisa baris yang belum dibaca membuat sambungan tidak bisa dipakai lagi.
            Some(Ok(false)) => {
                self.give(c);
                Ok(false)
            }
            Some(r) => {
                drop(c);
                r
            }
            None => {
                drop(c);
                if let Ok(mut k) = self.dial().await {
                    let _ = k.query_drop(format!("KILL QUERY {id}")).await;
                    let _ = k.disconnect().await;
                }
                Err(too_slow(limit))
            }
        }
    }

    pub async fn ping(&self) -> Res<String> {
        let mut c = self.take().await?;
        let v: Option<String> = c.query_first("SELECT VERSION()").await.map_err(|e| explain(e, Duration::ZERO))?;
        self.give(c);
        let v = v.unwrap_or_default();
        Ok(if v.contains("MariaDB") { format!("MariaDB {}", v.split('-').next().unwrap_or(&v)) } else { format!("MySQL {v}") })
    }

    pub async fn describe(&self) -> Res<Vec<RawTable>> {
        let mut c = self.take().await?;
        let bad = |e| explain(e, Duration::ZERO);
        let db: Option<Option<String>> = c.query_first("SELECT DATABASE()").await.map_err(bad)?;
        let Some(db) = db.flatten() else {
            return Err(Fail::new("Enter the name of the MySQL database to open."));
        };
        let tables: Vec<(String, String, Option<u64>, Option<String>)> = c
            .exec("SELECT TABLE_NAME, TABLE_TYPE, TABLE_ROWS, TABLE_COMMENT FROM information_schema.TABLES WHERE TABLE_SCHEMA = ? ORDER BY TABLE_NAME", (&db,))
            .await
            .map_err(bad)?;
        let mut out: Vec<RawTable> = tables
            .into_iter()
            .map(|(name, kind, rows, note)| {
                let view = kind.contains("VIEW");
                RawTable {
                    schema: None,
                    name,
                    kind: if view { "view" } else { "table" }.into(),
                    description: note.filter(|n| !n.is_empty() && !view),
                    rows: rows.filter(|_| !view).map(|n| n as i64),
                    cols: vec![],
                }
            })
            .collect();
        let cols: Vec<(String, String, String, String, String, Option<String>)> = c
            .exec(
                "SELECT TABLE_NAME, COLUMN_NAME, DATA_TYPE, COLUMN_TYPE, COLUMN_KEY, COLUMN_COMMENT FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = ? ORDER BY TABLE_NAME, ORDINAL_POSITION",
                (&db,),
            )
            .await
            .map_err(bad)?;
        for (t, name, dt, full, key, note) in cols {
            let Some(t) = out.iter_mut().find(|x| x.name == t) else { continue };
            let full_low = full.to_lowercase();
            let ty = match dt.to_lowercase().as_str() {
                "tinyint" if full_low.starts_with("tinyint(1)") => Ty::Bool,
                "bit" if full_low == "bit(1)" => Ty::Bool,
                "tinyint" | "smallint" | "mediumint" | "int" | "integer" | "bigint" | "year" | "bit" => Ty::Int,
                "decimal" | "numeric" | "float" | "double" | "real" => Ty::Float,
                "date" => Ty::Date,
                "datetime" | "timestamp" => Ty::Datetime,
                "time" => Ty::Time,
                "json" => Ty::Json,
                "char" | "varchar" | "text" | "tinytext" | "mediumtext" | "longtext" | "enum" | "set" | "uuid" | "inet4" | "inet6" => Ty::Text,
                "binary" | "varbinary" | "blob" | "tinyblob" | "mediumblob" | "longblob" => Ty::Binary,
                _ => Ty::Other,
            };
            t.cols.push(RawCol { name, db_type: full, ty: Some(ty), pk: key == "PRI", fk: None, description: note.filter(|n| !n.is_empty()) });
        }
        for t in &mut out {
            // Kunci gabungan bukan pengenal tunggal.
            if t.cols.iter().filter(|c| c.pk).count() > 1 {
                t.cols.iter_mut().for_each(|c| c.pk = false);
            }
        }
        let fks: Vec<(String, String, String, String, String)> = c
            .exec(
                "SELECT CONSTRAINT_NAME, TABLE_NAME, COLUMN_NAME, REFERENCED_TABLE_NAME, REFERENCED_COLUMN_NAME FROM information_schema.KEY_COLUMN_USAGE \
                 WHERE TABLE_SCHEMA = ? AND REFERENCED_TABLE_SCHEMA = TABLE_SCHEMA AND REFERENCED_TABLE_NAME IS NOT NULL",
                (&db,),
            )
            .await
            .map_err(bad)?;
        for (k, t, col, rt, rc) in &fks {
            if fks.iter().filter(|f| f.0 == *k && f.1 == *t).count() > 1 {
                continue;
            }
            if let Some(c) = out.iter_mut().find(|x| &x.name == t).and_then(|x| x.cols.iter_mut().find(|c| &c.name == col)) {
                c.fk = Some((None, rt.clone(), rc.clone()));
            }
        }
        self.give(c);
        Ok(out)
    }
}

async fn work(c: &mut Conn, job: &Job, tx: &Tx) -> Res<bool> {
    let fail = |e| explain(e, job.timeout);
    let off = Utc::now().with_timezone(&job.tz).offset().fix().local_minus_utc();
    let zone = format!("{}{:02}:{:02}", if off < 0 { "-" } else { "+" }, off.abs() / 3600, off.abs() % 3600 / 60);
    c.query_drop(format!("SET time_zone = '{zone}', sql_select_limit = {}", job.max_rows + 1)).await.map_err(fail)?;
    let ms = job.timeout.as_millis();
    // Nama batas waktunya beda antara MySQL dan MariaDB.
    if c.query_drop(format!("SET SESSION max_execution_time = {ms}")).await.is_err() {
        let _ = c.query_drop(format!("SET SESSION max_statement_time = {}", ms as f64 / 1000.0)).await;
    }
    if job.params.is_empty() {
        let st = match c.prep(job.sql.as_str()).await {
            Ok(st) => Some(st),
            Err(mysql_async::Error::Server(e)) if e.code == 1295 => None,
            Err(e) => return Err(fail(e)),
        };
        match st {
            Some(st) => pump(c.exec_iter(st, Params::Empty).await.map_err(fail)?, job, tx).await,
            None => pump(c.query_iter(job.sql.as_str()).await.map_err(fail)?, job, tx).await,
        }
    } else {
        let vals: Vec<My> = job.params.iter().map(|p| My::Bytes(p.clone().into_bytes())).collect();
        pump(c.exec_iter(job.sql.as_str(), Params::Positional(vals)).await.map_err(fail)?, job, tx).await
    }
}

async fn pump<P: mysql_async::prelude::Protocol>(mut r: QueryResult<'_, 'static, P>, job: &Job, tx: &Tx) -> Res<bool> {
    let fail = |e| explain(e, job.timeout);
    let Some(meta) = r.columns().filter(|c| !c.is_empty()) else {
        return Err(Fail::new("This query doesn't return a table. Tilik only runs read queries."));
    };
    let cols: Vec<OutCol> = meta.iter().map(|c| OutCol::plain(&c.name_str(), kind_of(c))).collect();
    let cols = apply_hints(cols, &job.hints);
    let shape: Vec<(Ty, ColumnType)> = meta.iter().map(|c| (kind_of(c), c.column_type())).zip(&cols).map(|((k, t), c)| (if c.ty == Ty::Bool { Ty::Bool } else { k }, t)).collect();
    if tx.send(Msg::Cols(cols)).await.is_err() {
        return Ok(true);
    }
    let mut total = 0;
    let mut batch = Vec::new();
    let mut cut = false;
    while let Some(row) = r.next().await.map_err(fail)? {
        let row: Row = row;
        if total == job.max_rows {
            cut = true;
            break;
        }
        total += 1;
        batch.push(row.unwrap().into_iter().zip(&shape).map(|(v, (ty, ct))| cell(v, *ty, *ct)).collect());
        if batch.len() == BATCH && tx.send(Msg::Rows(std::mem::take(&mut batch))).await.is_err() {
            return Ok(true);
        }
    }
    if !batch.is_empty() {
        let _ = tx.send(Msg::Rows(batch)).await;
    }
    Ok(cut)
}

#[cfg(test)]
mod tests {
    use super::writes_file;

    #[test]
    fn server_side_file_writes_are_spotted() {
        assert!(writes_file("SELECT 1 INTO OUTFILE '/tmp/x'"));
        assert!(writes_file("select a into/**/dumpfile '/tmp/x' from t"));
        assert!(!writes_file("SELECT outfile FROM into_log"));
    }
}
