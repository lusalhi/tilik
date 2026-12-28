use super::{BATCH, ConnSpec, Job, Msg, RawCol, RawTable, Tx, apply_hints, hex, too_slow, write_blocked};
use crate::types::{Fail, OutCol, Res, Ty, json_decimal, json_float, json_int};
use bytes::BytesMut;
use chrono::{DateTime, Duration as Span, NaiveDate, NaiveDateTime, NaiveTime};
use chrono_tz::Tz;
use futures_util::StreamExt;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime, pem::PemObject};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use serde_json::Value;
use std::collections::HashMap;
use std::error::Error;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tokio_postgres::config::SslMode;
use tokio_postgres::error::SqlState;
use tokio_postgres::types::{Format, FromSql, IsNull, Kind, ToSql, Type, to_sql_checked};
use tokio_postgres::{Client, Config, NoTls};
use tokio_postgres_rustls::MakeRustlsConnect;

pub struct Db {
    spec: ConnSpec,
    idle: Mutex<Vec<(Client, Instant)>>,
    gate: Semaphore,
}

/// Parameter teks: server yang menafsirkannya sesuai tipe kolom.
#[derive(Debug)]
struct Text<'a>(&'a str);
impl ToSql for Text<'_> {
    fn to_sql(&self, _: &Type, out: &mut BytesMut) -> Result<IsNull, Box<dyn Error + Sync + Send>> {
        out.extend_from_slice(self.0.as_bytes());
        Ok(IsNull::No)
    }
    fn accepts(_: &Type) -> bool {
        true
    }
    fn encode_format(&self, _: &Type) -> Format {
        Format::Text
    }
    to_sql_checked!();
}

struct Raw<'a>(&'a [u8]);
impl<'a> FromSql<'a> for Raw<'a> {
    fn from_sql(_: &Type, raw: &'a [u8]) -> Result<Raw<'a>, Box<dyn Error + Sync + Send>> {
        Ok(Raw(raw))
    }
    fn accepts(_: &Type) -> bool {
        true
    }
}

/// Mode "auto" mengenkripsi tanpa memeriksa sertifikat, sama seperti bawaan psql.
#[derive(Debug)]
struct AnyCert(CryptoProvider);
impl ServerCertVerifier for AnyCert {
    fn verify_server_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

// `ring` dipilih karena bisa dibangun untuk semua sistem tanpa alat tambahan.
#[allow(deprecated)]
fn tls(spec: &ConnSpec) -> Res<MakeRustlsConnect> {
    let provider = rustls::crypto::ring::default_provider();
    let b = ClientConfig::builder_with_provider(Arc::new(provider.clone()))
        .with_safe_default_protocol_versions()
        .map_err(|e| Fail::with("Encryption could not be set up.", e))?;
    let cfg = if spec.ssl_mode() == "verify" {
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        if let Some(p) = spec.ca_path.as_deref().filter(|p| !p.trim().is_empty()) {
            let bad = |e: &dyn std::fmt::Display| Fail::with(format!("The CA certificate can't be read: {p}"), e);
            for c in CertificateDer::pem_file_iter(p).map_err(|e| bad(&e))? {
                roots.add(c.map_err(|e| bad(&e))?).map_err(|e| bad(&e))?;
            }
        }
        b.with_root_certificates(roots).with_no_client_auth()
    } else {
        b.dangerous().with_custom_certificate_verifier(Arc::new(AnyCert(provider))).with_no_client_auth()
    };
    Ok(MakeRustlsConnect::new(cfg))
}

fn describe_error(e: &tokio_postgres::Error) -> String {
    if let Some(d) = e.as_db_error() {
        let mut s = d.message().to_string();
        if let Some(h) = d.hint() {
            s.push_str(&format!(" Hint: {h}"));
        }
        return s;
    }
    match e.source() {
        Some(s) => format!("{e}: {s}"),
        None => e.to_string(),
    }
}

fn explain(e: tokio_postgres::Error, limit: Duration) -> Fail {
    match e.code() {
        Some(c) if *c == SqlState::READ_ONLY_SQL_TRANSACTION => write_blocked(),
        Some(c) if *c == SqlState::QUERY_CANCELED => too_slow(limit),
        Some(c) if *c == SqlState::SYNTAX_ERROR && describe_error(&e).contains("multiple commands") => Fail::new("Run only one SQL statement at a time."),
        _ => Fail::with("PostgreSQL rejected this query.", describe_error(&e)),
    }
}

fn kind_of(t: &Type) -> (Ty, bool) {
    if let Kind::Domain(inner) = t.kind() {
        return kind_of(inner);
    }
    if let Kind::Enum(_) = t.kind() {
        return (Ty::Text, true);
    }
    match *t {
        Type::BOOL => (Ty::Bool, true),
        Type::INT2 | Type::INT4 | Type::INT8 | Type::OID => (Ty::Int, true),
        Type::FLOAT4 | Type::FLOAT8 | Type::NUMERIC => (Ty::Float, true),
        Type::TEXT | Type::VARCHAR | Type::BPCHAR | Type::NAME | Type::UNKNOWN => (Ty::Text, true),
        Type::UUID => (Ty::Text, true),
        Type::DATE => (Ty::Date, true),
        Type::TIMESTAMP | Type::TIMESTAMPTZ => (Ty::Datetime, true),
        Type::TIME => (Ty::Time, true),
        Type::JSON | Type::JSONB => (Ty::Json, true),
        Type::BYTEA => (Ty::Binary, true),
        Type::TIMETZ => (Ty::Time, false),
        _ if t.name() == "citext" => (Ty::Text, true),
        // Tipe lain dibaca sebagai teks lewat kueri pembungkus.
        _ => (Ty::Other, false),
    }
}

/// NUMERIC dikirim sebagai deretan angka basis 10.000.
pub fn numeric(b: &[u8]) -> Option<String> {
    let at = |i: usize| -> Option<i16> { Some(i16::from_be_bytes(b.get(i * 2..i * 2 + 2)?.try_into().ok()?)) };
    let (n, weight, sign, scale) = (at(0)? as i32, at(1)? as i32, at(2)? as u16, at(3)? as u16 as usize);
    match sign {
        0xC000 => return Some("NaN".into()),
        0xD000 => return Some("Infinity".into()),
        0xF000 => return Some("-Infinity".into()),
        _ => {}
    }
    let digit = |i: i32| -> Option<i16> { if i >= 0 && i < n { at(4 + i as usize) } else { Some(0) } };
    let mut s = String::new();
    if sign == 0x4000 {
        s.push('-');
    }
    if weight < 0 {
        s.push('0');
    } else {
        for i in 0..=weight {
            let d = digit(i)?;
            if i == 0 { s.push_str(&d.to_string()) } else { s.push_str(&format!("{d:04}")) }
        }
    }
    if scale > 0 {
        let mut f = String::new();
        let mut i = weight + 1;
        while f.len() < scale {
            f.push_str(&format!("{:04}", digit(i)?));
            i += 1;
        }
        f.truncate(scale);
        s.push('.');
        s.push_str(&f);
    }
    Some(s)
}

fn stamp(us: i64) -> Option<NaiveDateTime> {
    NaiveDate::from_ymd_opt(2000, 1, 1)?.and_time(NaiveTime::MIN).checked_add_signed(Span::microseconds(us))
}

pub fn show(t: NaiveDateTime) -> String {
    let f = if t.and_utc().timestamp_subsec_micros() == 0 { "%Y-%m-%d %H:%M:%S" } else { "%Y-%m-%d %H:%M:%S%.3f" };
    t.format(f).to_string()
}

fn cell(b: &[u8], t: &Type, tz: Tz) -> Value {
    if let Kind::Domain(inner) = t.kind() {
        return cell(b, inner, tz);
    }
    let int = || -> Option<i64> {
        Some(match b.len() {
            2 => i16::from_be_bytes(b.try_into().ok()?) as i64,
            4 => i32::from_be_bytes(b.try_into().ok()?) as i64,
            8 => i64::from_be_bytes(b.try_into().ok()?),
            _ => return None,
        })
    };
    let text = |b: &[u8]| Value::String(String::from_utf8_lossy(b).into_owned());
    let v = match *t {
        Type::BOOL => b.first().map(|x| Value::Bool(*x != 0)),
        Type::INT2 | Type::INT4 | Type::INT8 => int().map(json_int),
        Type::OID => b.try_into().ok().map(|x| Value::from(u32::from_be_bytes(x))),
        Type::FLOAT4 => b.try_into().ok().map(|x| json_decimal(&f32::from_be_bytes(x).to_string())),
        Type::FLOAT8 => b.try_into().ok().map(|x| json_float(f64::from_be_bytes(x))),
        Type::NUMERIC => numeric(b).map(|s| json_decimal(&s)),
        Type::DATE => int().map(|d| match d as i32 {
            i32::MAX => Value::from("infinity"),
            i32::MIN => Value::from("-infinity"),
            d => NaiveDate::from_ymd_opt(2000, 1, 1)
                .and_then(|e| e.checked_add_signed(Span::days(d as i64)))
                .map(|d| Value::from(d.format("%Y-%m-%d").to_string()))
                .unwrap_or(Value::Null),
        }),
        Type::TIMESTAMP | Type::TIMESTAMPTZ => int().map(|us| match us {
            i64::MAX => Value::from("infinity"),
            i64::MIN => Value::from("-infinity"),
            us => stamp(us)
                .map(|n| if *t == Type::TIMESTAMPTZ { DateTime::<chrono::Utc>::from_naive_utc_and_offset(n, chrono::Utc).with_timezone(&tz).naive_local() } else { n })
                .map(|n| Value::from(show(n)))
                .unwrap_or(Value::Null),
        }),
        Type::TIME => int().and_then(|us| NaiveTime::MIN.overflowing_add_signed(Span::microseconds(us)).0.format("%H:%M:%S").to_string().into()).map(Value::from),
        Type::UUID => (b.len() == 16).then(|| {
            let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
            Value::from(format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]))
        }),
        Type::JSONB => Some(text(b.get(1..).unwrap_or_default())),
        Type::BYTEA => Some(hex(b)),
        _ => None,
    };
    v.unwrap_or_else(|| text(b))
}

impl Db {
    pub fn new(spec: &ConnSpec) -> Db {
        Db { spec: spec.clone(), idle: Mutex::new(Vec::new()), gate: Semaphore::new(6) }
    }

    async fn connect(&self) -> Res<Client> {
        let s = &self.spec;
        let host = s.host.as_deref().map(str::trim).filter(|h| !h.is_empty()).unwrap_or("localhost");
        let mut c = Config::new();
        c.port(s.port.unwrap_or(5432))
            .user(s.user.clone().unwrap_or_else(|| "postgres".into()))
            .dbname(s.database.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| "postgres".into()))
            .application_name("Tilik")
            .connect_timeout(Duration::from_secs(10));
        c.host(host);
        if let Some(p) = s.password.as_deref().filter(|p| !p.is_empty()) {
            c.password(p);
        }
        let bad = |e: tokio_postgres::Error| Fail::with(format!("Can't connect to PostgreSQL at {host}."), describe_error(&e));
        if s.ssl_mode() == "off" {
            c.ssl_mode(SslMode::Disable);
            let (client, conn) = c.connect(NoTls).await.map_err(bad)?;
            tokio::spawn(conn);
            Ok(client)
        } else {
            c.ssl_mode(if s.ssl_mode() == "verify" { SslMode::Require } else { SslMode::Prefer });
            let (client, conn) = c.connect(tls(s)?).await.map_err(bad)?;
            tokio::spawn(conn);
            Ok(client)
        }
    }

    async fn take(&self) -> Res<Client> {
        loop {
            let got = self.idle.lock().unwrap_or_else(|e| e.into_inner()).pop();
            match got {
                Some((c, t)) if !c.is_closed() && t.elapsed() < Duration::from_secs(120) => return Ok(c),
                Some(_) => continue,
                None => return self.connect().await,
            }
        }
    }

    fn give(&self, c: Client) {
        if !c.is_closed() {
            self.idle.lock().unwrap_or_else(|e| e.into_inner()).push((c, Instant::now()));
        }
    }

    pub async fn run(&self, job: Job, tx: Tx) -> Res<bool> {
        let _slot = self.gate.acquire().await.map_err(|e| Fail::with("The query queue is closed.", e))?;
        let mut client = self.take().await?;
        let cancel = client.cancel_token();
        let limit = job.timeout;
        let done = tokio::select! {
            r = tokio::time::timeout(limit + Duration::from_secs(5), work(&mut client, &job, &tx)) => r.ok(),
            _ = tx.closed() => None,
        };
        match done {
            Some(r) => {
                self.give(client);
                r
            }
            None => {
                let _ = if self.spec.ssl_mode() == "off" {
                    cancel.cancel_query(NoTls).await
                } else {
                    cancel.cancel_query(tls(&self.spec)?).await
                };
                Err(too_slow(limit))
            }
        }
    }

    pub async fn ping(&self) -> Res<String> {
        let c = self.take().await?;
        let v: String = c.query_one("SHOW server_version", &[]).await.map_err(|e| explain(e, Duration::ZERO))?.get(0);
        self.give(c);
        Ok(format!("PostgreSQL {v}"))
    }

    /// Skema yang bisa dibaca akun ini, beserta banyaknya tabel.
    pub async fn schemas(&self) -> Res<Vec<(String, i64)>> {
        let c = self.take().await?;
        let rows = c
            .query(
                "SELECT n.nspname::text, COUNT(*) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
                 WHERE c.relkind IN ('r', 'v', 'm', 'p', 'f') AND NOT c.relispartition \
                 AND n.nspname <> 'information_schema' AND n.nspname !~ '^pg_' \
                 AND has_schema_privilege(n.oid, 'USAGE') AND has_table_privilege(c.oid, 'SELECT') GROUP BY 1 ORDER BY 1",
                &[],
            )
            .await
            .map_err(|e| explain(e, Duration::ZERO))?;
        self.give(c);
        Ok(rows.iter().map(|r| (r.get(0), r.get(1))).collect())
    }

    pub async fn describe(&self) -> Res<Vec<RawTable>> {
        let c = self.take().await?;
        let bad = |e| explain(e, Duration::ZERO);
        let only = Some(&self.spec.schemas).filter(|s| !s.is_empty());
        let rows = c
            .query(
                "SELECT c.oid, n.nspname::text, c.relname::text, c.relkind::text, obj_description(c.oid, 'pg_class'), c.reltuples::float8 \
                 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
                 WHERE c.relkind IN ('r', 'v', 'm', 'p', 'f') AND NOT c.relispartition \
                 AND n.nspname <> 'information_schema' AND n.nspname !~ '^pg_' \
                 AND has_schema_privilege(n.oid, 'USAGE') AND has_table_privilege(c.oid, 'SELECT') AND ($1::text[] IS NULL OR n.nspname::text = ANY($1)) ORDER BY 2, 3",
                &[&only],
            )
            .await
            .map_err(bad)?;
        let mut out: Vec<RawTable> = Vec::new();
        let mut at: HashMap<u32, usize> = HashMap::new();
        for r in &rows {
            let kind: String = r.get(3);
            let n: f64 = r.get(5);
            at.insert(r.get(0), out.len());
            out.push(RawTable {
                schema: Some(r.get(1)),
                name: r.get(2),
                kind: if matches!(kind.as_str(), "v" | "m") { "view" } else { "table" }.into(),
                description: r.get(4),
                rows: (n >= 0.0 && kind != "v").then_some(n as i64),
                cols: vec![],
            });
        }
        let stmt = "SELECT a.attrelid, a.attname::text, format_type(a.atttypid, a.atttypmod), col_description(a.attrelid, a.attnum), \
                    COALESCE(NULLIF(t.typbasetype, 0), t.oid), t.typtype::text, \
                    EXISTS (SELECT 1 FROM pg_constraint k WHERE k.conrelid = a.attrelid AND k.contype = 'p' AND k.conkey = ARRAY[a.attnum]) \
                    FROM pg_attribute a JOIN pg_type t ON t.oid = a.atttypid JOIN pg_class c ON c.oid = a.attrelid JOIN pg_namespace n ON n.oid = c.relnamespace \
                    WHERE a.attnum > 0 AND NOT a.attisdropped AND c.relkind IN ('r', 'v', 'm', 'p', 'f') AND n.nspname <> 'information_schema' AND n.nspname !~ '^pg_' \
                    AND ($1::text[] IS NULL OR n.nspname::text = ANY($1)) ORDER BY a.attrelid, a.attnum";
        for r in c.query(stmt, &[&only]).await.map_err(bad)? {
            let Some(i) = at.get(&r.get::<_, u32>(0)) else { continue };
            let (oid, class): (u32, String) = (r.get(4), r.get(5));
            let ty = if class == "e" { Ty::Text } else { Type::from_oid(oid).map(|t| kind_of(&t).0).unwrap_or(Ty::Other) };
            let db_type: String = r.get(2);
            let ty = if db_type == "citext" { Ty::Text } else { ty };
            out[*i].cols.push(RawCol { name: r.get(1), db_type, ty: Some(ty), pk: r.get(6), fk: None, description: r.get(3) });
        }
        let fks = c
            .query(
                "SELECT k.conrelid, a.attname::text, n.nspname::text, f.relname::text, b.attname::text FROM pg_constraint k \
                 JOIN pg_attribute a ON a.attrelid = k.conrelid AND a.attnum = k.conkey[1] \
                 JOIN pg_class f ON f.oid = k.confrelid JOIN pg_namespace n ON n.oid = f.relnamespace \
                 JOIN pg_attribute b ON b.attrelid = k.confrelid AND b.attnum = k.confkey[1] \
                 WHERE k.contype = 'f' AND array_length(k.conkey, 1) = 1",
                &[],
            )
            .await
            .map_err(bad)?;
        for r in fks {
            let Some(i) = at.get(&r.get::<_, u32>(0)) else { continue };
            let name: String = r.get(1);
            if let Some(c) = out[*i].cols.iter_mut().find(|c| c.name == name) {
                c.fk = Some((Some(r.get(2)), r.get(3), r.get(4)));
            }
        }
        self.give(c);
        Ok(out)
    }
}

async fn work(client: &mut Client, job: &Job, tx: &Tx) -> Res<bool> {
    let fail = |e| explain(e, job.timeout);
    let t = client.build_transaction().read_only(true).start().await.map_err(fail)?;
    t.batch_execute(&format!("SET LOCAL statement_timeout = {}; SET LOCAL TIME ZONE '{}'", job.timeout.as_millis(), job.tz.name())).await.map_err(fail)?;
    let mut st = t.prepare(&job.sql).await.map_err(fail)?;
    if st.columns().is_empty() {
        return Err(Fail::new("This query doesn't return a table. Tilik only runs read queries."));
    }
    let cols: Vec<OutCol> = st.columns().iter().map(|c| OutCol::plain(c.name(), kind_of(c.type_()).0)).collect();
    let kinds: Vec<(Ty, bool)> = st.columns().iter().map(|c| kind_of(c.type_())).collect();
    if kinds.iter().any(|k| !k.1) {
        let names: Vec<String> = (1..=kinds.len()).map(|i| format!("c{i}")).collect();
        let list: Vec<String> = names.iter().zip(&kinds).map(|(n, k)| if k.1 { n.clone() } else { format!("CAST({n} AS text)") }).collect();
        let wrapped = format!("SELECT {} FROM (\n{}\n) AS q({})", list.join(", "), job.sql, names.join(", "));
        // SHOW dan EXPLAIN tidak bisa dibungkus, tapi kolomnya memang sudah teks.
        st = t.prepare(&wrapped).await.map_err(fail)?;
    }
    let types: Vec<Type> = st.columns().iter().map(|c| c.type_().clone()).collect();
    if st.params().len() != job.params.len() {
        return Err(Fail::new("The number of query parameters doesn't match. $1, $2, and so on are not supported; use {{variable}}."));
    }
    if tx.send(Msg::Cols(apply_hints(cols, &job.hints))).await.is_err() {
        return Ok(false);
    }
    let params: Vec<Text> = job.params.iter().map(|p| Text(p)).collect();
    let portal = t.bind_raw(&st, params.iter()).await.map_err(fail)?;
    let mut total = 0;
    let mut cut = false;
    'all: loop {
        let mut rows = std::pin::pin!(t.query_portal_raw(&portal, BATCH as i32).await.map_err(fail)?);
        let mut batch = Vec::with_capacity(64);
        while let Some(r) = rows.next().await {
            let r = r.map_err(fail)?;
            if total == job.max_rows {
                cut = true;
                break;
            }
            total += 1;
            let mut out = Vec::with_capacity(types.len());
            for (i, ty) in types.iter().enumerate() {
                out.push(match r.try_get::<_, Option<Raw>>(i).map_err(fail)? {
                    Some(b) => cell(b.0, ty, job.tz),
                    None => Value::Null,
                });
            }
            batch.push(out);
        }
        let n = batch.len();
        if n > 0 && tx.send(Msg::Rows(batch)).await.is_err() {
            return Ok(false);
        }
        if cut || n < BATCH {
            break 'all;
        }
    }
    t.rollback().await.map_err(fail)?;
    Ok(cut)
}

#[cfg(test)]
mod tests {
    use super::numeric;

    fn pack(weight: i16, sign: u16, scale: i16, digits: &[i16]) -> Vec<u8> {
        let mut b = Vec::new();
        for x in [digits.len() as i16, weight, sign as i16, scale] {
            b.extend(x.to_be_bytes());
        }
        for d in digits {
            b.extend(d.to_be_bytes());
        }
        b
    }

    #[test]
    fn numeric_digits_are_exact() {
        assert_eq!(numeric(&pack(0, 0, 0, &[])).unwrap(), "0");
        assert_eq!(numeric(&pack(1, 0, 2, &[1, 2345, 6700])).unwrap(), "12345.67");
        assert_eq!(numeric(&pack(1, 0x4000, 0, &[1])).unwrap(), "-10000");
        assert_eq!(numeric(&pack(-1, 0, 4, &[5])).unwrap(), "0.0005");
        assert_eq!(numeric(&pack(-2, 0, 6, &[1200])).unwrap(), "0.000012");
        assert_eq!(numeric(&pack(0, 0xC000, 0, &[])).unwrap(), "NaN");
    }
}
