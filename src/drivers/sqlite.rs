use super::{BATCH, ConnSpec, Job, Msg, RawCol, RawTable, Tx, apply_hints, hex, too_slow, write_blocked};
use crate::types::{Fail, OutCol, Res, Ty, json_float, json_int};
use rusqlite::functions::{Aggregate, Context, FunctionFlags};
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, ErrorCode, OpenFlags};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub struct Db {
    path: PathBuf,
}

struct Spread {
    sample: bool,
}
impl Aggregate<(i64, f64, f64), Option<f64>> for Spread {
    fn init(&self, _: &mut Context<'_>) -> rusqlite::Result<(i64, f64, f64)> {
        Ok((0, 0.0, 0.0))
    }
    fn step(&self, ctx: &mut Context<'_>, a: &mut (i64, f64, f64)) -> rusqlite::Result<()> {
        if let Some(x) = ctx.get::<Option<f64>>(0)? {
            a.0 += 1;
            let d = x - a.1;
            a.1 += d / a.0 as f64;
            a.2 += d * (x - a.1);
        }
        Ok(())
    }
    fn finalize(&self, _: &mut Context<'_>, a: Option<(i64, f64, f64)>) -> rusqlite::Result<Option<f64>> {
        Ok(a.and_then(|(n, _, s)| {
            let k = if self.sample { n - 1 } else { n };
            (k > 0).then(|| (s / k as f64).sqrt())
        }))
    }
}

fn uri(p: &Path, extra: &str) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut o = String::from("file:");
    if !s.starts_with('/') && s.contains(':') {
        o.push('/');
    }
    for b in s.bytes() {
        match b {
            b'%' | b'?' | b'#' | b' ' => o.push_str(&format!("%{b:02X}")),
            _ if b < 0x80 => o.push(b as char),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o + extra
}

pub fn open(path: &Path) -> Res<Connection> {
    if !path.is_file() {
        return Err(Fail::new(format!("SQLite file not found: {}", path.display())));
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_URI;
    let check = |c: &Connection| c.query_row("SELECT COUNT(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0));
    let first = Connection::open_with_flags(uri(path, "?mode=ro"), flags).and_then(|c| check(&c).map(|_| c));
    let conn = match first {
        Ok(c) => c,
        Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == ErrorCode::NotADatabase => {
            return Err(Fail::new("This file is not a SQLite database, or it is encrypted."));
        }
        // Berkas WAL di folder yang tidak bisa ditulis hanya bisa dibuka sebagai salinan beku.
        Err(first) => Connection::open_with_flags(uri(path, "?immutable=1"), flags)
            .and_then(|c| check(&c).map(|_| c))
            .map_err(|_| Fail::with("The SQLite file can't be opened.", first))?,
    };
    conn.busy_timeout(Duration::from_secs(5))?;
    let f = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    for (name, sample) in [("stddev_pop", false), ("stddev_samp", true), ("stddev", true)] {
        conn.create_aggregate_function(name, 1, f, Spread { sample })?;
    }
    Ok(conn)
}

pub fn kind_of(decl: Option<&str>) -> Ty {
    let Some(d) = decl else { return Ty::Unknown };
    let d = d.to_uppercase();
    let has = |s: &str| d.contains(s);
    if d.trim().is_empty() {
        Ty::Unknown
    } else if has("BOOL") {
        Ty::Bool
    } else if has("DATETIME") || has("TIMESTAMP") {
        Ty::Datetime
    } else if has("DATE") {
        Ty::Date
    } else if has("TIME") {
        Ty::Time
    } else if has("INT") {
        Ty::Int
    } else if has("CHAR") || has("CLOB") || has("TEXT") || has("UUID") || has("STRING") {
        Ty::Text
    } else if has("REAL") || has("FLOA") || has("DOUB") || has("NUMERIC") || has("DECIMAL") || has("MONEY") {
        Ty::Float
    } else if has("JSON") {
        Ty::Json
    } else if has("BLOB") {
        Ty::Binary
    } else {
        Ty::Unknown
    }
}

fn cell(v: ValueRef<'_>, ty: Ty) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(n) if ty == Ty::Bool && (n == 0 || n == 1) => Value::Bool(n == 1),
        ValueRef::Integer(n) => json_int(n),
        ValueRef::Real(n) => json_float(n),
        ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => hex(b),
    }
}

fn explain(e: rusqlite::Error) -> Fail {
    match &e {
        rusqlite::Error::MultipleStatement => Fail::new("Run only one SQL statement at a time."),
        rusqlite::Error::SqliteFailure(c, m) => {
            let m = m.clone().unwrap_or_else(|| c.to_string());
            if c.code == ErrorCode::ReadOnly || m.contains("not authorized") {
                return write_blocked();
            }
            Fail::with("SQLite rejected this query.", m)
        }
        rusqlite::Error::SqlInputError { msg, .. } => {
            if msg.contains("not authorized") { write_blocked() } else { Fail::with("SQLite rejected this query.", msg) }
        }
        _ => Fail::with("SQLite rejected this query.", e),
    }
}

fn guard(ctx: AuthContext<'_>) -> Authorization {
    match ctx.action {
        AuthAction::Attach { .. } | AuthAction::Detach { .. } => Authorization::Deny,
        AuthAction::Function { function_name } if function_name.eq_ignore_ascii_case("load_extension") => Authorization::Deny,
        _ => Authorization::Allow,
    }
}

fn work(path: &Path, job: &Job, tx: &Tx) -> Res<bool> {
    let mut conn = open(path)?;
    conn.authorizer(Some(guard))?;
    let end = Instant::now() + job.timeout;
    let late = Arc::new(AtomicBool::new(false));
    let (seen, gone) = (late.clone(), tx.clone());
    conn.progress_handler(
        20_000,
        Some(move || {
            let over = Instant::now() > end;
            if over {
                seen.store(true, Ordering::Relaxed);
            }
            over || gone.is_closed()
        }),
    )?;
    let fail = |e: rusqlite::Error| if late.load(Ordering::Relaxed) { too_slow(job.timeout) } else { explain(e) };
    let mut st = conn.prepare(&job.sql).map_err(fail)?;
    if !st.readonly() {
        return Err(write_blocked());
    }
    let n = st.column_count();
    if n == 0 {
        return Err(Fail::new("This query doesn't return a table."));
    }
    let cols: Vec<OutCol> = st.columns().map(|c| OutCol::plain(c.name(), kind_of(c.decl_type()))).collect();
    let cols = apply_hints(cols, &job.hints);
    let tys: Vec<Ty> = cols.iter().map(|c| c.ty).collect();
    if tx.blocking_send(Msg::Cols(cols)).is_err() {
        return Ok(false);
    }
    let mut rows = st.query(rusqlite::params_from_iter(job.params.iter())).map_err(fail)?;
    let mut batch = Vec::new();
    let mut total = 0;
    let mut cut = false;
    while let Some(r) = rows.next().map_err(fail)? {
        if total == job.max_rows {
            cut = true;
            break;
        }
        total += 1;
        let mut out = Vec::with_capacity(n);
        for (i, ty) in tys.iter().enumerate() {
            out.push(cell(r.get_ref(i).map_err(fail)?, *ty));
        }
        batch.push(out);
        if batch.len() == BATCH && tx.blocking_send(Msg::Rows(std::mem::take(&mut batch))).is_err() {
            return Ok(false);
        }
    }
    if !batch.is_empty() {
        let _ = tx.blocking_send(Msg::Rows(batch));
    }
    Ok(cut)
}

impl Db {
    pub fn new(spec: &ConnSpec) -> Db {
        Db { path: PathBuf::from(spec.path.clone().unwrap_or_default()) }
    }

    async fn blocking<T: Send + 'static>(&self, f: impl FnOnce(&Path) -> Res<T> + Send + 'static) -> Res<T> {
        let p = self.path.clone();
        tokio::task::spawn_blocking(move || f(&p)).await.map_err(|e| Fail::with("SQLite stopped unexpectedly.", e))?
    }

    pub async fn run(&self, job: Job, tx: Tx) -> Res<bool> {
        self.blocking(move |p| work(p, &job, &tx)).await
    }

    pub async fn ping(&self) -> Res<String> {
        self.blocking(|p| {
            open(p)?;
            Ok(format!("SQLite {}", rusqlite::version()))
        })
        .await
    }

    pub async fn describe(&self) -> Res<Vec<RawTable>> {
        self.blocking(|p| {
            let conn = open(p)?;
            let mut st = conn.prepare(
                "SELECT name, type FROM sqlite_master WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite!_%' ESCAPE '!' \
                 AND name NOT IN (SELECT m.name || s.x FROM sqlite_master m, (SELECT '_data' x UNION SELECT '_idx' UNION SELECT '_content' UNION SELECT '_docsize' UNION SELECT '_config') s \
                 WHERE m.sql LIKE 'CREATE VIRTUAL TABLE%') ORDER BY name",
            )?;
            let names: Vec<(String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
            let mut out = Vec::new();
            for (name, kind) in names {
                let mut cols = Vec::new();
                let mut st = conn.prepare("SELECT name, type, pk, hidden FROM pragma_table_xinfo(?1)")?;
                // Tampilan (view) yang rusak tidak boleh menggagalkan tabel lain.
                let list = st
                    .query_map([&name], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?)))
                    .and_then(|r| r.collect::<Result<Vec<_>, _>>());
                let Ok(list) = list else { continue };
                let keys = list.iter().filter(|c| c.2 > 0).count();
                for (c, t, pk, hidden) in list {
                    if hidden == 1 {
                        continue;
                    }
                    let ty = kind_of(Some(&t));
                    cols.push(RawCol { name: c, db_type: t, ty: Some(ty), pk: pk > 0 && keys == 1, fk: None, description: None });
                }
                let mut st = conn.prepare("SELECT id, \"table\", \"from\", \"to\" FROM pragma_foreign_key_list(?1)")?;
                let fks: Vec<(i64, String, String, Option<String>)> =
                    st.query_map([&name], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?;
                for (id, table, from, to) in &fks {
                    if fks.iter().filter(|f| f.0 == *id).count() > 1 {
                        continue;
                    }
                    if let Some(c) = cols.iter_mut().find(|c| c.name.eq_ignore_ascii_case(from)) {
                        c.fk = Some((None, table.clone(), to.clone().unwrap_or_default()));
                    }
                }
                out.push(RawTable { schema: None, name, kind, description: None, rows: None, cols });
            }
            Ok(out)
        })
        .await
    }
}
