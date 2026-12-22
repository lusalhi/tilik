//! Pemindahan berkas unggahan dari SQLite (versi 0.3 dan sebelumnya) ke DuckDB. Berkas lamanya tidak diubah.
use crate::app::{App, Extra};
use crate::drivers::{ConnSpec, Engine, Job, Rows, collect, duck};
use crate::import::{self, Cell, Form};
use crate::query::compile::Ctx;
use crate::query::sql::Dialect;
use crate::query::{Ask, Native, Source, native};
use crate::store::{Card, SourceRow};
use crate::types::{Fail, Res, Ty};
use chrono::{NaiveDate, NaiveDateTime};
use rusqlite::{Connection, OpenFlags, types::ValueRef};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Jenis sumber untuk salinan lama yang masih dipakai pertanyaan SQL.
pub const OLD: &str = "old_uploads";

/// Jenis tiap kolom menurut Tilik, dicari dengan nama tabel dan kolomnya.
type Known = HashMap<(String, String), Ty>;

/// Alamat berkas milik Tilik disimpan lengkap. Kalau folder datanya dipindah atau dipulihkan dari cadangan,
/// alamatnya diarahkan ke berkas yang ada di folder ini.
pub fn settle(app: &App) -> Res<()> {
    for s in app.store.sources()?.into_iter().filter(|s| s.kind != "user") {
        let Some(name) = s.spec.path.as_deref().and_then(|p| Path::new(p).file_name()) else { continue };
        let here = app.dir.join(name);
        if s.spec.path.as_deref().map(Path::new) != Some(here.as_path()) && here.is_file() {
            app.store.update_source(s.id, &s.name, &ConnSpec { path: Some(here.to_string_lossy().into_owned()), ..s.spec })?;
        }
    }
    Ok(())
}

struct Moved {
    table: String,
    cols: Vec<(String, Form)>,
}

/// Pindahkan unggahan lama kalau ada. Aman dipanggil berkali-kali. Pemanggil harus memegang `app.uploads`.
pub async fn run(app: &Arc<App>) -> Res<()> {
    let Some(old) = app.store.sources()?.into_iter().find(|s| s.kind == "uploads" && s.engine == Dialect::Sqlite) else { return Ok(()) };
    let from = PathBuf::from(old.spec.path.clone().unwrap_or_default());
    let to = app.uploads_path();
    let meta = app.store.meta();
    let known: Known = meta.tables.values().filter(|t| t.db_id == old.id).flat_map(|t| t.fields.iter().map(|f| ((t.name.clone(), f.name.clone()), f.ty))).collect();
    let (a, b) = (from.clone(), to.clone());
    let moved = tokio::task::spawn_blocking(move || copy(&a, &b, &known)).await.map_err(|e| Fail::with("Your uploaded files could not be prepared for this version.", e))??;
    let spec = ConnSpec { path: Some(to.to_string_lossy().into_owned()), ..Default::default() };
    let stay = check(app, &old, &spec).await?;
    switch(app, &old, &spec, &moved, &stay)?;
    app.forget_engine(old.id);
    // Salinan lama yang masih dipakai juga perlu dibaca, supaya tabelnya terlihat.
    for s in app.store.sources()?.iter().filter(|s| s.kind == OLD) {
        app.sync_later(s.id);
    }
    app.sync(old.id).await
}

/// Isi satu sel SQLite. Tanggal disimpan sebagai teks di sana, jadi dikenali dari tipe kolomnya.
fn cell(v: ValueRef<'_>, declared: &str) -> Cell {
    match v {
        ValueRef::Null => Cell::Empty,
        ValueRef::Integer(n @ 0..=1) if declared == "BOOLEAN" => Cell::Bool(n == 1),
        ValueRef::Integer(n) => Cell::Int(n),
        ValueRef::Real(n) => Cell::Num(n),
        ValueRef::Text(t) | ValueRef::Blob(t) => {
            let t = String::from_utf8_lossy(t).into_owned();
            let moment = match declared {
                "DATE" | "DATETIME" => ["%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M"]
                    .iter()
                    .find_map(|f| NaiveDateTime::parse_from_str(&t, f).ok())
                    .or_else(|| NaiveDate::parse_from_str(&t, "%Y-%m-%d").ok().map(Into::into)),
                _ => None,
            };
            moment.map(Cell::Moment).unwrap_or(Cell::Text(t))
        }
    }
}

/// Salin semua tabel ke berkas DuckDB baru. Berkas barunya baru dipasang setelah isinya terbukti sama.
fn copy(from: &Path, to: &Path, known: &Known) -> Res<Vec<Moved>> {
    let temp = to.with_extension("new");
    let wal = PathBuf::from(format!("{}.wal", temp.display()));
    for f in [&temp, &wal] {
        let _ = std::fs::remove_file(f);
    }
    let mut out = vec![];
    if from.is_file() {
        let c = Connection::open_with_flags(from, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        let tables: Vec<String> = c.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY rowid")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        out = duck::write(&temp, |d| tables.iter().map(|t| copy_table(&c, d, t, known)).collect())?;
    } else {
        duck::write(&temp, |_| Ok(()))?;
    }
    std::fs::rename(&temp, to)?;
    Ok(out)
}

fn copy_table(c: &Connection, d: &duckdb::Connection, table: &str, known: &Known) -> Res<Moved> {
    let q = import::quote;
    let mut declared: Vec<(String, String)> = c.prepare("SELECT name, type FROM pragma_table_info(?1)")?.query_map([table], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    // Teks yang sudah dibaca Tilik sebagai tanggal disimpan sebagai tanggal sungguhan.
    for x in declared.iter_mut().filter(|x| x.1 == "TEXT") {
        match known.get(&(table.to_string(), x.0.clone())) {
            Some(Ty::Date) => x.1 = "DATE".into(),
            Some(Ty::Datetime) => x.1 = "DATETIME".into(),
            _ => {}
        }
    }
    let list: Vec<String> = declared.iter().map(|x| q(&x.0)).collect();
    let sql = format!("SELECT {} FROM {}", list.join(", "), q(table));
    let row = |r: &rusqlite::Row| -> Res<Vec<Cell>> { declared.iter().enumerate().map(|(i, x)| Ok(cell(r.get_ref(i)?, &x.1))).collect() };
    let mut forms: Vec<Form> = declared
        .iter()
        .map(|x| match x.1.as_str() {
            "BOOLEAN" => Form::Bool,
            "INTEGER" => Form::Int,
            "REAL" => Form::Num,
            "DATE" => Form::Date,
            "DATETIME" => Form::Moment,
            _ => Form::Text,
        })
        .collect();
    let mut filled = vec![0i64; forms.len()];
    let mut total = 0i64;
    let mut st = c.prepare(&sql)?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        for ((f, n), x) in forms.iter_mut().zip(&mut filled).zip(row(r)?) {
            *f = f.fit(std::iter::once(&x));
            *n += (x != Cell::Empty) as i64;
        }
        total += 1;
    }
    drop(rows);
    let cols: Vec<(String, Form)> = declared.iter().map(|x| x.0.clone()).zip(forms.iter().copied()).collect();
    import::create(d, table, &cols)?;
    let mut rows = st.query([])?;
    import::fill(d, table, &forms, std::iter::from_fn(|| rows.next().map_err(Fail::from).and_then(|r| r.map(&row).transpose()).transpose()))?;
    // Jumlah baris dan jumlah isi tiap kolom dicocokkan sebelum berkas baru dipakai.
    let counts: Vec<String> = std::iter::once("COUNT(*)".to_string()).chain(list.iter().map(|x| format!("COUNT({x})"))).collect();
    let got: Vec<i64> = d.query_row(&format!("SELECT {} FROM {}", counts.join(", "), q(table)), [], |r| (0..counts.len()).map(|i| r.get(i)).collect())?;
    if got[0] != total || got[1..] != filled {
        return Err(Fail::with("Your uploaded files could not be prepared for this version.", format!("{table}: {got:?} instead of {total} {filled:?}")));
    }
    Ok(Moved { table: table.into(), cols })
}

fn sample(ty: &str) -> Value {
    match ty {
        "number" => json!(1),
        "date" => json!("2024-01-01"),
        _ => json!("a"),
    }
}

/// Bentuk yang bisa dibandingkan antar mesin: 1 sama dengan 1.0 dan benar, `T` di tengah waktu sama dengan spasi.
fn plain(v: &Value) -> String {
    match v {
        Value::Bool(b) => format!("{:.9e}", *b as u8 as f64),
        Value::Number(n) => format!("{:.9e}", n.as_f64().unwrap_or(0.0) + 0.0),
        Value::String(s) if s.len() >= 16 && s.as_bytes()[10] == b'T' && crate::drivers::moment_kind(s).is_some() => s.replacen('T', " ", 1),
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

fn same(a: &Rows, b: &Rows) -> bool {
    let flat = |r: &Rows| {
        let mut v: Vec<Vec<String>> = r.rows.iter().map(|x| x.iter().map(plain).collect()).collect();
        v.sort();
        v
    };
    a.cols.len() == b.cols.len() && a.truncated == b.truncated && flat(a) == flat(b)
}

fn mentions(v: &Value, name: &str) -> bool {
    match v {
        Value::String(s) => s == name,
        Value::Array(a) => a.iter().any(|x| mentions(x, name)),
        Value::Object(o) => o.iter().any(|(k, x)| k == name || mentions(x, name)),
        _ => false,
    }
}

/// Pertanyaan SQL dijalankan di kedua berkas. Yang gagal atau hasilnya berbeda tetap memakai berkas lama.
async fn check(app: &Arc<App>, old: &SourceRow, spec: &ConnSpec) -> Res<HashSet<i64>> {
    let cards: Vec<Card> = app.store.cards_of(old.id)?;
    let (was, now) = (Arc::new(Engine::new(Dialect::Sqlite, &old.spec)), Arc::new(Engine::new(Dialect::Duckdb, spec)));
    let looks: String = app.store.looks()?;
    let looks: Vec<Value> = serde_json::from_str(&looks)?;
    let mut stay = HashSet::new();
    for c in &cards {
        let Ask::Native(n) = &c.ask else { continue };
        let ask = |e: &Arc<Engine>, d: Dialect| -> Res<(Arc<Engine>, Job)> { Ok((e.clone(), job(app, n, d)?)) };
        let Ok((e, j)) = ask(&was, Dialect::Sqlite) else { continue };
        // Yang sudah rusak sebelum dipindah tidak perlu ditahan di berkas lama.
        let Ok(a) = collect(e, j).await else { continue };
        let b = match ask(&now, Dialect::Duckdb) {
            Ok((e, j)) => collect(e, j).await,
            Err(e) => Err(e),
        };
        let fine = b.is_ok_and(|b| {
            same(&a, &b) && a.cols.iter().zip(&b.cols).all(|(x, y)| x.name == y.name || !(mentions(&c.viz, &x.name) || looks.iter().any(|v| mentions(v, &x.name))))
        });
        if !fine {
            stay.insert(c.id);
        }
    }
    // Pertanyaan yang dibangun di atasnya harus ikut memakai berkas yang sama.
    loop {
        let more: Vec<i64> = cards
            .iter()
            .filter(|c| !stay.contains(&c.id))
            .filter(|c| match &c.ask {
                Ask::Query(q) => std::iter::once(&q.source).chain(q.joins.iter().map(|j| &j.source)).any(|s| matches!(s, Source::Card(id) if stay.contains(id))),
                Ask::Native(_) => false,
            })
            .map(|c| c.id)
            .collect();
        if more.is_empty() {
            return Ok(stay);
        }
        stay.extend(more);
    }
}

fn job(app: &App, n: &Native, d: Dialect) -> Res<Job> {
    let meta = app.store.meta();
    let card = |id: i64| app.store.card_def(id);
    let ctx = Ctx { meta: &meta, d, now: app.now(), week: app.week(), card: &card };
    let extra = Extra { vars: native::names(&n.sql).into_iter().filter(|k| n.vars.get(k).is_none_or(|v| v.default.is_null() && v.ty != "field")).map(|k| { let v = sample(n.vars.get(&k).map_or("text", |v| &v.ty)); (k, v) }).collect::<HashMap<_, _>>(), ..Default::default() };
    let (sql, params) = native::expand(n, &extra.vars, &ctx)?.render(d);
    Ok(Job { sql, params, hints: None, max_rows: crate::app::GROUP_ROWS, timeout: Duration::from_secs(30), tz: app.tz() })
}

/// Pindahkan sumbernya sekaligus. Nomor tabel dan kolom tetap, jadi pertanyaan dan dashboard tidak berubah.
fn switch(app: &App, old: &SourceRow, spec: &ConnSpec, moved: &[Moved], stay: &HashSet<i64>) -> Res<()> {
    let mut c = app.store.conn();
    let t = c.transaction()?;
    t.execute("UPDATE source SET engine = 'duckdb', spec = ?2, version = NULL, status = 'new' WHERE id = ?1", rusqlite::params![old.id, serde_json::to_string(spec)?])?;
    for m in moved {
        for (name, form) in &m.cols {
            // Tipe yang artinya sama dicatat langsung supaya pengaturan kolom dari pengguna tidak dianggap usang.
            let ty: Ty = duck::kind_of(form.sql());
            t.execute(
                "UPDATE field SET db_type = ?4 WHERE name = ?3 AND ty = ?5 AND table_id IN (SELECT id FROM tbl WHERE source_id = ?1 AND name = ?2)",
                rusqlite::params![old.id, m.table, name, form.sql(), ty.as_str()],
            )?;
        }
    }
    if !stay.is_empty() {
        t.execute(
            "INSERT INTO source(name, engine, spec, kind) VALUES('My files (before version 0.4)', 'sqlite', ?1, ?2)",
            rusqlite::params![serde_json::to_string(&old.spec)?, OLD],
        )?;
        let id = t.last_insert_rowid();
        for card in stay {
            t.execute(
                "UPDATE card SET source_id = ?2, ask = json_set(ask, CASE WHEN json_type(ask, '$.native') IS NULL THEN '$.query.db' ELSE '$.native.db' END, ?2) WHERE id = ?1",
                rusqlite::params![card, id],
            )?;
        }
    }
    Ok(t.commit()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn card(name: &str, ask: Value, viz: Value) -> Card {
        serde_json::from_value(json!({ "name": name, "ask": ask, "viz": viz })).unwrap()
    }

    #[test]
    fn a_moved_data_folder_finds_its_own_files() {
        let dir = std::env::temp_dir().join(format!("tilik-settle-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mine.db"), "").unwrap();
        let app = App::new(Store::memory().unwrap(), dir.clone());
        let add = |kind: &str, path: &str| app.store.add_source("x", Dialect::Sqlite, &ConnSpec { path: Some(path.into()), ..Default::default() }, kind).unwrap();
        let ids = [add("uploads", "/before/mine.db"), add("sample", "/before/other.db"), add("user", "/before/mine.db")];
        settle(&app).unwrap();
        let at = ids.map(|i| app.store.source(i).unwrap().spec.path.unwrap());
        assert_eq!(at, [dir.join("mine.db").to_string_lossy().into_owned(), "/before/other.db".into(), "/before/mine.db".into()]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn old_uploads_move_without_losing_anything() {
        let dir = std::env::temp_dir().join(format!("tilik-upgrade-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("berkas-saya.db");
        Connection::open(&file)
            .unwrap()
            .execute_batch(
                "CREATE TABLE sales(day DATE, at DATETIME, city TEXT, total REAL, qty INTEGER, paid BOOLEAN, epoch INTEGER, note TEXT);
                 INSERT INTO sales VALUES ('2024-01-01', '2024-01-01 10:20:30', 'Solo', 10.5, 3, 1, 1704067200, 'a'), ('2024-01-02', '2024-01-02 00:00:00', 'Solo', 4, 1, 0, 1704153600, NULL), ('2024-02-03', NULL, 'Bandung', NULL, 9007199254740993, NULL, 1706918400, '2024-01-01');
                 CREATE TABLE mixed(a INTEGER, b DATE, \"c \"\"x\"\"\" BOOLEAN); INSERT INTO mixed VALUES (1, '2024-01-01', 1), (2.5, 'soon', 'maybe'), ('3 pcs', NULL, 0);
                 CREATE TABLE bare(n TEXT)",
            )
            .unwrap();
        let before = std::fs::read(&file).unwrap();
        let app = Arc::new(App::new(Store::memory().unwrap(), dir.clone()));
        let spec = ConnSpec { path: Some(file.to_string_lossy().into_owned()), ..Default::default() };
        let id = app.store.add_source("My files", Dialect::Sqlite, &spec, "uploads").unwrap();
        app.sync(id).await.unwrap();
        let find = |t: &str, f: &str| {
            let m = app.store.meta();
            let t = m.tables.values().find(|x| x.db_id == id && x.name == t).unwrap().clone();
            (t.id, t.fields.iter().find(|x| x.name == f).unwrap().clone())
        };
        let (sales, epoch) = (find("sales", "city").0, find("sales", "epoch").1.id);
        app.store.edit_field(epoch, &json!({ "coerce": "epoch_s", "label": "Moment" })).unwrap();
        app.store.edit_field(find("sales", "total").1.id, &json!({ "semantic": "money" })).unwrap();
        let native = |sql: &str| json!({ "native": { "db": id, "sql": sql } });
        let save = |c: Card| app.store.save_card(&c).unwrap();
        let visual = save(card(
            "By month",
            json!({ "query": { "db": id, "source": { "table": sales }, "aggs": [{ "fn": "sum", "col": { "field": find("sales", "total").1.id } }], "groups": [{ "col": { "field": find("sales", "day").1.id }, "bucket": "month" }] } }),
            json!({}),
        ));
        let plain = save(card("Plain", native("SELECT city, SUM(total) FROM sales GROUP BY city"), json!({})));
        let named = save(card("Named", native("SELECT city, SUM(total) FROM sales GROUP BY city"), json!({ "y": ["SUM(total)"] })));
        let asked = save(card("Asked", native("SELECT * FROM sales WHERE city = {{city}}"), json!({})));
        let lite = save(card("Lite", native("SELECT strftime('%Y', day) AS y, julianday(day) AS j FROM sales"), json!({})));
        app.store.save_card(&Card { cols: vec![crate::types::OutCol::plain("y", Ty::Text), crate::types::OutCol::plain("j", Ty::Float)], ..app.store.card(lite).unwrap() }).unwrap();
        let above = save(card("Above", json!({ "query": { "db": id, "source": { "card": lite }, "aggs": [{ "fn": "count" }] } }), json!({})));
        let broken = save(card("Broken", native("SELECT nope FROM sales"), json!({})));
        let run = |c: i64| {
            let app = app.clone();
            async move { app.run(&app.store.card(c).unwrap().ask, &Extra::default()).await.map(|a| a.rows.rows) }
        };
        let was = (run(visual).await.unwrap(), run(lite).await.unwrap(), run(above).await.unwrap());

        super::run(&app).await.unwrap();
        super::run(&app).await.unwrap();

        let s = app.store.source(id).unwrap();
        assert_eq!((s.engine, s.kind.as_str(), s.status.as_str(), s.name.as_str()), (Dialect::Duckdb, "uploads", "ready", "My files"));
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert_eq!(app.store.sources().unwrap().len(), 2);
        let old = app.store.sources().unwrap().into_iter().find(|s| s.kind == OLD).unwrap().id;
        let place = |c: i64| (app.store.card(c).unwrap().ask.db(), app.store.cards_of(old).unwrap().iter().any(|x| x.id == c));
        for c in [visual, plain, asked, broken] {
            assert_eq!(place(c), (id, false), "{c}");
        }
        for c in [named, lite, above] {
            assert_eq!(place(c), (old, true), "{c}");
        }
        assert_eq!((run(visual).await.unwrap(), run(lite).await.unwrap(), run(above).await.unwrap()), was);

        // Nomor, nama, dan pengaturan kolom tetap.
        let e = find("sales", "epoch").1;
        assert_eq!((e.id, e.coerce.as_deref(), e.label.as_str(), e.db_type.as_str()), (epoch, Some("epoch_s"), "Moment", "BIGINT"));
        assert_eq!((find("sales", "city").0, find("sales", "total").1.semantic.as_deref()), (sales, Some("money")));
        let all = |t: &str| {
            let ask: Ask = serde_json::from_value(native(&format!("SELECT * FROM {t}"))).unwrap();
            let app = app.clone();
            async move { json!(app.run(&ask, &Extra::default()).await.unwrap().rows.rows) }
        };
        assert_eq!(
            all("sales").await,
            json!([
                ["2024-01-01", "2024-01-01 10:20:30", "Solo", 10.5, 3, true, 1704067200, "a"],
                ["2024-01-02", "2024-01-02 00:00:00", "Solo", 4.0, 1, false, 1704153600, null],
                ["2024-02-03", null, "Bandung", null, "9007199254740993", null, 1706918400, "2024-01-01"]
            ])
        );
        assert_eq!(all("mixed").await, json!([["1", "2024-01-01", "yes"], ["2.5", "soon", "maybe"], ["3 pcs", null, "no"]]));
        assert_eq!(all("bare").await, json!([]));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
