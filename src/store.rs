//! Penyimpanan milik Tilik sendiri: sambungan, metadata, pertanyaan, dan dashboard.
use crate::drivers::ConnSpec;
use crate::{copies, decks, history, origin};
use crate::query::sql::Dialect;
use crate::query::{Ask, CardDef};
use crate::types::{Fail, Field, Meta, OutCol, Res, Table, Ty};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

pub struct Store {
    conn: Mutex<Connection>,
    meta: RwLock<Arc<Meta>>,
}

/// Naik jadi 2 sejak unggahan disimpan di DuckDB, supaya Tilik lama menolak membukanya dengan pesan yang jelas.
const VERSION: i64 = 2;
const SCHEMA: &str = "
CREATE TABLE setting(key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE source(
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, engine TEXT NOT NULL, spec TEXT NOT NULL,
  kind TEXT NOT NULL DEFAULT 'user', status TEXT NOT NULL DEFAULT 'new', error TEXT, version TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now')), synced_at TEXT);
CREATE TABLE tbl(
  id INTEGER PRIMARY KEY, source_id INTEGER NOT NULL REFERENCES source(id) ON DELETE CASCADE,
  schema TEXT, name TEXT NOT NULL, label TEXT NOT NULL, description TEXT, kind TEXT NOT NULL,
  hidden INTEGER NOT NULL DEFAULT 0, row_count INTEGER, gone INTEGER NOT NULL DEFAULT 0, edited TEXT NOT NULL DEFAULT '');
CREATE INDEX tbl_source ON tbl(source_id);
CREATE TABLE field(
  id INTEGER PRIMARY KEY, table_id INTEGER NOT NULL REFERENCES tbl(id) ON DELETE CASCADE,
  name TEXT NOT NULL, label TEXT NOT NULL, description TEXT, ty TEXT NOT NULL, db_type TEXT NOT NULL,
  semantic TEXT, fk_field INTEGER, coerce TEXT, hidden INTEGER NOT NULL DEFAULT 0, pos INTEGER NOT NULL,
  stats TEXT, gone INTEGER NOT NULL DEFAULT 0, edited TEXT NOT NULL DEFAULT '');
CREATE INDEX field_table ON field(table_id);
CREATE TABLE folder(
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, parent_id INTEGER REFERENCES folder(id) ON DELETE CASCADE,
  created_at TEXT NOT NULL DEFAULT (datetime('now')), trashed_at TEXT);
CREATE TABLE card(
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, description TEXT, folder_id INTEGER REFERENCES folder(id) ON DELETE SET NULL,
  source_id INTEGER, ask TEXT NOT NULL, viz TEXT NOT NULL DEFAULT '{}', cols TEXT NOT NULL DEFAULT '[]',
  created_at TEXT NOT NULL DEFAULT (datetime('now')), updated_at TEXT NOT NULL DEFAULT (datetime('now')), trashed_at TEXT);
CREATE TABLE board(
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, description TEXT, folder_id INTEGER REFERENCES folder(id) ON DELETE SET NULL,
  params TEXT NOT NULL DEFAULT '[]',
  created_at TEXT NOT NULL DEFAULT (datetime('now')), updated_at TEXT NOT NULL DEFAULT (datetime('now')), trashed_at TEXT);
CREATE TABLE tile(
  id INTEGER PRIMARY KEY, board_id INTEGER NOT NULL REFERENCES board(id) ON DELETE CASCADE,
  card_id INTEGER REFERENCES card(id) ON DELETE CASCADE, kind TEXT NOT NULL,
  x INTEGER NOT NULL, y INTEGER NOT NULL, w INTEGER NOT NULL, h INTEGER NOT NULL, opts TEXT NOT NULL DEFAULT '{}');
CREATE INDEX tile_board ON tile(board_id);
CREATE TABLE recent(kind TEXT NOT NULL, item_id INTEGER NOT NULL, at TEXT NOT NULL, PRIMARY KEY(kind, item_id));
CREATE TABLE star(kind TEXT NOT NULL, item_id INTEGER NOT NULL, PRIMARY KEY(kind, item_id));
";

#[derive(Clone, Debug, Serialize)]
pub struct SourceRow {
    pub id: i64,
    pub name: String,
    pub engine: Dialect,
    #[serde(skip)]
    pub spec: ConnSpec,
    pub kind: String,
    pub status: String,
    pub error: Option<String>,
    pub version: Option<String>,
    pub created_at: String,
    pub synced_at: Option<String>,
}

impl SourceRow {
    /// Bentuk untuk antarmuka: kata sandi tidak pernah ikut.
    pub fn public(&self) -> Value {
        let mut spec = self.spec.clone();
        let has = spec.password.take().is_some_and(|p| !p.is_empty());
        let mut v = json!(self);
        v["spec"] = json!(spec);
        v["has_password"] = json!(has);
        v
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Card {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub folder_id: Option<i64>,
    pub ask: Ask,
    #[serde(default)]
    pub viz: Value,
    #[serde(default)]
    pub cols: Vec<OutCol>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub trashed_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tile {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub card_id: Option<i64>,
    #[serde(default = "card_kind")]
    pub kind: String,
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
    #[serde(default)]
    pub opts: Value,
}
fn card_kind() -> String {
    "card".into()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Board {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub folder_id: Option<i64>,
    #[serde(default)]
    pub params: Value,
    #[serde(default)]
    pub tiles: Vec<Tile>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub trashed_at: Option<String>,
}

pub const KINDS: [&str; 4] = ["card", "board", "deck", "folder"];

fn kind_table(kind: &str) -> Res<&'static str> {
    KINDS.iter().find(|k| **k == kind).copied().ok_or_else(|| Fail::new("Unknown item type."))
}

pub fn js<T: serde::de::DeserializeOwned + Default>(s: Option<String>) -> T {
    s.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn clean(name: &str, what: &str) -> Res<String> {
    let n = name.trim();
    if n.is_empty() {
        return Err(Fail::new(format!("The {what} name is empty.")));
    }
    Ok(n.chars().take(200).collect())
}

fn source_row(r: &Row) -> rusqlite::Result<SourceRow> {
    let engine: String = r.get("engine")?;
    Ok(SourceRow {
        id: r.get("id")?,
        name: r.get("name")?,
        engine: serde_json::from_value(Value::String(engine)).unwrap_or(Dialect::Sqlite),
        spec: js(r.get("spec")?),
        kind: r.get("kind")?,
        status: r.get("status")?,
        error: r.get("error")?,
        version: r.get("version")?,
        created_at: r.get("created_at")?,
        synced_at: r.get("synced_at")?,
    })
}

fn card_row(r: &Row) -> rusqlite::Result<Option<Card>> {
    let ask: String = r.get("ask")?;
    let Ok(ask) = serde_json::from_str(&ask) else { return Ok(None) };
    Ok(Some(Card {
        id: r.get("id")?,
        name: r.get("name")?,
        description: r.get("description")?,
        folder_id: r.get("folder_id")?,
        ask,
        viz: js(r.get("viz")?),
        cols: js(r.get("cols")?),
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
        trashed_at: r.get("trashed_at")?,
    }))
}

/// Nomor item yang terhapus bisa dipakai lagi, jadi bintang dan riwayatnya ikut dibuang.
fn forget_gone(c: &Connection) -> Res<()> {
    for kind in KINDS {
        for t in ["star", "recent", "version"] {
            c.execute(&format!("DELETE FROM {t} WHERE kind = '{kind}' AND item_id NOT IN (SELECT id FROM {kind})"), [])?;
        }
    }
    Ok(())
}

impl Store {
    pub fn open(path: &Path) -> Res<Store> {
        let conn = Connection::open(path)?;
        crate::place::private(path)?;
        Store::init(conn, "WAL")
    }
    /// Di folder yang mungkin ada di jaringan. WAL butuh memori bersama, yang tidak ada di sana, jadi dipakai catatan biasa.
    /// Kuncinya dipegang terus, sehingga komputer lain tetap tertolak walaupun kunci folder datanya tidak bekerja.
    pub fn open_alone(path: &Path) -> Res<Store> {
        let conn = Connection::open(path)?;
        crate::place::private(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
        Store::init(conn, "TRUNCATE")
    }

    #[cfg(test)]
    pub fn memory() -> Res<Store> {
        Store::init(Connection::open_in_memory()?, "WAL")
    }

    fn init(conn: Connection, journal: &str) -> Res<Store> {
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", journal)?;
        conn.pragma_update(None, "foreign_keys", true)?;
        let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if v > VERSION {
            return Err(Fail::new("This data was created by a newer version of Tilik. Update Tilik first."));
        }
        if v == 0 {
            conn.execute_batch(&format!("BEGIN; {SCHEMA} COMMIT;"))?;
        }
        if v == 1 {
            // Unggahan versi lama tersimpan di SQLite. Berkasnya tetap bisa dibaca sebagai database biasa.
            conn.execute("UPDATE source SET kind = 'user' WHERE kind = 'uploads'", [])?;
        }
        conn.execute_batch(history::SCHEMA)?;
        conn.execute_batch(copies::SCHEMA)?;
        conn.execute_batch(origin::SCHEMA)?;
        conn.execute_batch(decks::SCHEMA)?;
        conn.execute_batch(crate::fonts::SCHEMA)?;
        conn.execute_batch(crate::share::SCHEMA)?;
        if conn.prepare("SELECT peeks FROM share_deck").is_err() {
            // Tautan yang sudah dikirim tidak membuka lebih banyak dari yang dijanjikan saat dibuat.
            conn.execute("ALTER TABLE share_deck ADD COLUMN peeks INTEGER NOT NULL DEFAULT 0", [])?;
        }
        if conn.prepare("SELECT exports FROM share_deck").is_err() {
            conn.execute("ALTER TABLE share_deck ADD COLUMN exports INTEGER NOT NULL DEFAULT 0", [])?;
        }
        conn.pragma_update(None, "user_version", VERSION)?;
        conn.execute("UPDATE source SET status = 'new' WHERE status = 'syncing'", [])?;
        // Nomor pertanyaan tertinggi yang pernah dipakai. Lihat `save_card`.
        conn.execute(
            "INSERT INTO setting(key, value) SELECT 'last_card', COALESCE(MAX(id), 0) FROM card WHERE true
             ON CONFLICT(key) DO UPDATE SET value = MAX(CAST(value AS INTEGER), CAST(excluded.value AS INTEGER))",
            [],
        )?;
        let s = Store { conn: Mutex::new(conn), meta: RwLock::new(Arc::new(Meta::default())) };
        s.reload_meta()?;
        Ok(s)
    }

    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn meta(&self) -> Arc<Meta> {
        self.meta.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn reload_meta(&self) -> Res<()> {
        let mut m = Meta::default();
        {
            let c = self.conn();
            let mut st = c.prepare("SELECT * FROM tbl WHERE gone = 0")?;
            let tables = st.query_map([], |r| {
                Ok(Table {
                    id: r.get("id")?,
                    db_id: r.get("source_id")?,
                    schema: r.get("schema")?,
                    name: r.get("name")?,
                    label: r.get("label")?,
                    description: r.get("description")?,
                    kind: r.get("kind")?,
                    hidden: r.get("hidden")?,
                    row_count: r.get("row_count")?,
                    fields: vec![],
                })
            })?;
            let mut tables: std::collections::HashMap<i64, Table> = tables.map(|t| t.map(|t| (t.id, t))).collect::<Result<_, _>>()?;
            let mut st = c.prepare("SELECT * FROM field WHERE gone = 0 ORDER BY pos, id")?;
            let fields = st.query_map([], |r| {
                let ty: String = r.get("ty")?;
                let stats: Option<String> = r.get("stats")?;
                Ok(Field {
                    id: r.get("id")?,
                    table_id: r.get("table_id")?,
                    name: r.get("name")?,
                    label: r.get("label")?,
                    description: r.get("description")?,
                    ty: Ty::parse(&ty),
                    db_type: r.get("db_type")?,
                    semantic: r.get("semantic")?,
                    fk_field: r.get("fk_field")?,
                    coerce: r.get("coerce")?,
                    hidden: r.get("hidden")?,
                    pos: r.get("pos")?,
                    stats: stats.and_then(|s| serde_json::from_str(&s).ok()),
                })
            })?;
            for f in fields {
                let f = f?;
                if let Some(t) = tables.get_mut(&f.table_id) {
                    m.field_table.insert(f.id, t.id);
                    t.fields.push(f);
                }
            }
            m.tables = tables.into_iter().map(|(k, t)| (k, Arc::new(t))).collect();
        }
        *self.meta.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(m);
        Ok(())
    }

    // Pengaturan

    pub fn setting(&self, key: &str) -> Option<String> {
        self.conn().query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten()
    }
    pub fn set_setting(&self, key: &str, value: &str) -> Res<()> {
        self.conn().execute("INSERT INTO setting(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [key, value])?;
        Ok(())
    }

    // Sumber data

    pub fn sources(&self) -> Res<Vec<SourceRow>> {
        let c = self.conn();
        let mut st = c.prepare("SELECT * FROM source ORDER BY kind = 'sample', name COLLATE NOCASE")?;
        Ok(st.query_map([], source_row)?.collect::<Result<_, _>>()?)
    }
    pub fn source(&self, id: i64) -> Res<SourceRow> {
        self.conn().query_row("SELECT * FROM source WHERE id = ?1", [id], source_row).optional()?.ok_or_else(|| Fail::not_found("The database"))
    }
    pub fn add_source(&self, name: &str, engine: Dialect, spec: &ConnSpec, kind: &str) -> Res<i64> {
        let c = self.conn();
        let engine = json!(engine);
        c.execute(
            "INSERT INTO source(name, engine, spec, kind) VALUES(?1, ?2, ?3, ?4)",
            params![clean(name, "database")?, engine.as_str(), serde_json::to_string(spec)?, kind],
        )?;
        Ok(c.last_insert_rowid())
    }
    pub fn update_source(&self, id: i64, name: &str, spec: &ConnSpec) -> Res<()> {
        self.conn().execute("UPDATE source SET name = ?2, spec = ?3 WHERE id = ?1", params![id, clean(name, "database")?, serde_json::to_string(spec)?])?;
        Ok(())
    }
    pub fn source_status(&self, id: i64, status: &str, error: Option<&str>) -> Res<()> {
        self.conn().execute(
            "UPDATE source SET status = ?2, error = ?3, synced_at = CASE WHEN ?2 = 'ready' THEN datetime('now') ELSE synced_at END WHERE id = ?1",
            params![id, status, error],
        )?;
        Ok(())
    }
    pub fn source_version(&self, id: i64, v: &str) -> Res<()> {
        self.conn().execute("UPDATE source SET version = ?2 WHERE id = ?1", params![id, v])?;
        Ok(())
    }
    pub fn delete_source(&self, id: i64) -> Res<()> {
        {
            let mut c = self.conn();
            let t = c.transaction()?;
            t.execute("DELETE FROM card WHERE source_id = ?1", [id])?;
            t.execute("DELETE FROM source WHERE id = ?1", [id])?;
            forget_gone(&t)?;
            t.commit()?;
        }
        self.reload_meta()
    }
    /// Contoh dari versi 0.1 yang masih berbahasa Indonesia. Kalau belum pernah diubah, isinya dibuang supaya bisa
    /// diganti. Kalau sudah, contoh itu jadi sumber data biasa dan semuanya dibiarkan. Hasilnya: dibuang atau tidak.
    pub fn retire_sample(&self, id: i64) -> Res<bool> {
        const CARDS: &str = "'Omzet bulan lalu', 'Transaksi bulan lalu', 'Rata-rata belanja per struk', 'Rata-rata rating', 'Omzet per bulan', 'Transaksi per kanal', 'Omzet per cabang', '10 menu terlaris', 'Jam paling ramai', 'Cara bayar', 'Porsi terjual per kategori dan cabang', 'Margin per menu', 'Menu dan omzetnya (SQL)'";
        const BOARD: &str = "name = 'Ringkasan Kedai Kopi' AND updated_at = created_at AND trashed_at IS NULL";
        let gone = {
            let mut c = self.conn();
            let t = c.transaction()?;
            let ours = "SELECT id FROM card WHERE source_id = ?1";
            let used = format!("SELECT board_id FROM tile WHERE card_id IN ({ours})");
            let changed: i64 = t.query_row(
                &format!(
                    "SELECT (SELECT COUNT(*) FROM card WHERE source_id = ?1 AND NOT (name IN ({CARDS}) AND updated_at = created_at AND trashed_at IS NULL))
                          + (SELECT COUNT(*) FROM board WHERE id IN ({used}) AND NOT ({BOARD}))
                          + (SELECT COUNT(*) FROM tbl WHERE source_id = ?1 AND edited LIKE '%label%')
                          + (SELECT COUNT(*) FROM field f JOIN tbl ON tbl.id = f.table_id WHERE tbl.source_id = ?1 AND f.edited LIKE '%label%')"
                ),
                [id],
                |r| r.get(0),
            )?;
            if changed > 0 {
                t.execute("UPDATE source SET kind = 'user' WHERE id = ?1", [id])?;
            } else {
                t.execute(&format!("DELETE FROM board WHERE id IN ({used})"), [id])?;
                t.execute("DELETE FROM card WHERE source_id = ?1", [id])?;
                t.execute("DELETE FROM source WHERE id = ?1", [id])?;
                t.execute(
                    "DELETE FROM folder WHERE name = 'Contoh: Kedai Kopi Nusa'
                       AND id NOT IN (SELECT folder_id FROM card WHERE folder_id IS NOT NULL UNION SELECT folder_id FROM board WHERE folder_id IS NOT NULL UNION SELECT parent_id FROM folder WHERE parent_id IS NOT NULL)",
                    [],
                )?;
                forget_gone(&t)?;
            }
            t.execute("DELETE FROM setting WHERE key = 'sample_done'", [])?;
            t.execute("UPDATE source SET name = 'My files' WHERE kind = 'uploads' AND name = 'Berkas saya'", [])?;
            t.commit()?;
            changed == 0
        };
        self.reload_meta()?;
        Ok(gone)
    }
    pub fn cards_using(&self, source: i64) -> Res<i64> {
        Ok(self.conn().query_row("SELECT COUNT(*) FROM card WHERE source_id = ?1 AND trashed_at IS NULL", [source], |r| r.get(0))?)
    }

    // Metadata yang disunting pengguna

    pub fn edit_table(&self, id: i64, v: &Value) -> Res<()> {
        self.edit("tbl", id, v, &["label", "description", "hidden"])
    }
    pub fn edit_field(&self, id: i64, v: &Value) -> Res<()> {
        if let Some(t) = v.get("fk_field").and_then(Value::as_i64) {
            self.meta().field(t).ok_or_else(|| Fail::not_found("The target column"))?;
        }
        self.edit("field", id, v, &["label", "description", "hidden", "semantic", "fk_field", "coerce", "ty"])
    }
    fn edit(&self, table: &str, id: i64, v: &Value, allowed: &[&str]) -> Res<()> {
        {
            let mut c = self.conn();
            let t = c.transaction()?;
            let seen: Option<String> = t.query_row(&format!("SELECT edited FROM {table} WHERE id = ?1"), [id], |r| r.get(0)).optional()?;
            let mut seen: Vec<String> = seen.ok_or_else(|| Fail::not_found("This data source"))?.split(',').filter(|s| !s.is_empty()).map(String::from).collect();
            for k in allowed {
                let Some(x) = v.get(*k) else { continue };
                let val: rusqlite::types::Value = match x {
                    Value::Null => rusqlite::types::Value::Null,
                    Value::Bool(b) => (*b as i64).into(),
                    Value::Number(n) => n.as_i64().unwrap_or(0).into(),
                    Value::String(s) if *k == "label" => clean(s, "display")?.into(),
                    Value::String(s) => s.trim().to_string().into(),
                    _ => continue,
                };
                t.execute(&format!("UPDATE {table} SET {k} = ?2 WHERE id = ?1"), params![id, val])?;
                if !seen.iter().any(|s| s == k) {
                    seen.push(k.to_string());
                }
            }
            t.execute(&format!("UPDATE {table} SET edited = ?2 WHERE id = ?1"), params![id, seen.join(",")])?;
            t.commit()?;
        }
        self.reload_meta()
    }

    // Pertanyaan

    pub fn card(&self, id: i64) -> Res<Card> {
        self.conn().query_row("SELECT * FROM card WHERE id = ?1", [id], card_row).optional()?.flatten().ok_or_else(|| Fail::not_found("The peek"))
    }
    pub fn card_def(&self, id: i64) -> Res<CardDef> {
        let c = self.card(id)?;
        let (files, copy) = self
            .conn()
            .query_row("SELECT s.id, c.name FROM source s LEFT JOIN copy c ON c.card_id = ?1 WHERE s.kind = 'uploads'", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .unwrap_or_default();
        Ok(CardDef { name: c.name, ask: c.ask, cols: c.cols, files, copy })
    }
    /// Nomor yang akan didapat pertanyaan baru berikutnya.
    pub fn next_card(&self) -> Res<i64> {
        Ok(self.conn().query_row(
            "SELECT 1 + MAX(COALESCE((SELECT MAX(id) FROM card), 0), COALESCE((SELECT CAST(value AS INTEGER) FROM setting WHERE key = 'last_card'), 0))",
            [],
            |r| r.get(0),
        )?)
    }
    pub fn save_card(&self, card: &Card) -> Res<i64> {
        let mut c = self.conn();
        let name = clean(&card.name, "peek")?;
        let (ask, viz, cols) = (serde_json::to_string(&card.ask)?, card.viz.to_string(), serde_json::to_string(&card.cols)?);
        let t = c.transaction()?;
        if card.id == 0 {
            // Nomor yang pernah dipakai tidak dipakai lagi: SQL dan pertanyaan lain merujuk ke nomornya,
            // dan jangan sampai membaca pertanyaan yang salah setelah yang lama dihapus.
            let id: i64 = t.query_row(
                "INSERT INTO setting(key, value) SELECT 'last_card', COALESCE(MAX(id), 0) + 1 FROM card WHERE true
                 ON CONFLICT(key) DO UPDATE SET value = MAX(CAST(value AS INTEGER) + 1, CAST(excluded.value AS INTEGER))
                 RETURNING CAST(value AS INTEGER)",
                [],
                |r| r.get(0),
            )?;
            t.execute(
                "INSERT INTO card(id, name, description, folder_id, source_id, ask, viz, cols) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![id, name, card.description, card.folder_id, card.ask.db(), ask, viz, cols],
            )?;
            t.commit()?;
            return Ok(id);
        }
        let old = history::body(&t, "card", card.id)?.ok_or_else(|| Fail::not_found("The peek"))?;
        t.execute(
            "UPDATE card SET name = ?2, description = ?3, folder_id = ?4, source_id = ?5, ask = ?6, viz = ?7, cols = ?8, updated_at = datetime('now') WHERE id = ?1",
            params![card.id, name, card.description, card.folder_id, card.ask.db(), ask, viz, cols],
        )?;
        history::record(&t, "card", card.id, &old)?;
        t.commit()?;
        Ok(card.id)
    }

    // Dashboard

    pub fn board(&self, id: i64) -> Res<Board> {
        let c = self.conn();
        let mut b = c
            .query_row("SELECT * FROM board WHERE id = ?1", [id], |r| {
                Ok(Board {
                    id: r.get("id")?,
                    name: r.get("name")?,
                    description: r.get("description")?,
                    folder_id: r.get("folder_id")?,
                    params: js(r.get("params")?),
                    tiles: vec![],
                    created_at: r.get("created_at")?,
                    updated_at: r.get("updated_at")?,
                    trashed_at: r.get("trashed_at")?,
                })
            })
            .optional()?
            .ok_or_else(|| Fail::not_found("The dashboard"))?;
        let mut st = c.prepare("SELECT * FROM tile WHERE board_id = ?1 ORDER BY y, x, id")?;
        b.tiles = st
            .query_map([id], |r| {
                Ok(Tile {
                    id: r.get("id")?,
                    card_id: r.get("card_id")?,
                    kind: r.get("kind")?,
                    x: r.get("x")?,
                    y: r.get("y")?,
                    w: r.get("w")?,
                    h: r.get("h")?,
                    opts: js(r.get("opts")?),
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(b)
    }
    pub fn save_board(&self, b: &Board) -> Res<i64> {
        let mut c = self.conn();
        let t = c.transaction()?;
        let name = clean(&b.name, "dashboard")?;
        let list = if b.params.is_array() { b.params.to_string() } else { "[]".into() };
        let old = if b.id == 0 { None } else { Some(history::body(&t, "board", b.id)?.ok_or_else(|| Fail::not_found("The dashboard"))?) };
        let id = if b.id == 0 {
            t.execute("INSERT INTO board(name, description, folder_id, params) VALUES(?1, ?2, ?3, ?4)", params![name, b.description, b.folder_id, list])?;
            t.last_insert_rowid()
        } else {
            t.execute(
                "UPDATE board SET name = ?2, description = ?3, folder_id = ?4, params = ?5, updated_at = datetime('now') WHERE id = ?1",
                params![b.id, name, b.description, b.folder_id, list],
            )?;
            b.id
        };
        t.execute("DELETE FROM tile WHERE board_id = ?1", [id])?;
        for x in &b.tiles {
            if x.kind == "card" && x.card_id.is_none() {
                continue;
            }
            let opts = if x.opts.is_object() { x.opts.to_string() } else { "{}".into() };
            t.execute(
                "INSERT INTO tile(board_id, card_id, kind, x, y, w, h, opts) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![id, x.card_id, x.kind, x.x.clamp(0, 23), x.y.max(0), x.w.clamp(1, 24), x.h.clamp(1, 60), opts],
            )
            .map_err(|_| Fail::new("One of the peeks on this dashboard was permanently deleted."))?;
        }
        if let Some(old) = old {
            history::record(&t, "board", id, &old)?;
        }
        t.commit()?;
        Ok(id)
    }

    // Folder, sampah, dan daftar isi

    pub fn save_folder(&self, id: i64, name: &str, parent: Option<i64>) -> Res<i64> {
        let c = self.conn();
        let name = clean(name, "folder")?;
        // Telusuri ke atas supaya folder tidak bisa dipindah ke dalam dirinya sendiri.
        let (mut up, mut hops) = (parent, 0);
        while let Some(p) = up {
            hops += 1;
            if p == id || hops > 50 {
                return Err(Fail::new("A folder can't be moved into itself."));
            }
            up = c.query_row("SELECT parent_id FROM folder WHERE id = ?1", [p], |r| r.get(0)).optional()?.ok_or_else(|| Fail::not_found("The parent folder"))?;
        }
        if id == 0 {
            c.execute("INSERT INTO folder(name, parent_id) VALUES(?1, ?2)", params![name, parent])?;
            return Ok(c.last_insert_rowid());
        }
        c.execute("UPDATE folder SET name = ?2, parent_id = ?3 WHERE id = ?1", params![id, name, parent])?;
        Ok(id)
    }

    pub fn move_item(&self, kind: &str, id: i64, folder: Option<i64>) -> Res<()> {
        if kind == "folder" {
            let name: String = self.conn().query_row("SELECT name FROM folder WHERE id = ?1", [id], |r| r.get(0)).optional()?.ok_or_else(|| Fail::not_found("The folder"))?;
            self.save_folder(id, &name, folder)?;
            return Ok(());
        }
        self.conn().execute(&format!("UPDATE {} SET folder_id = ?2 WHERE id = ?1", kind_table(kind)?), params![id, folder])?;
        Ok(())
    }

    pub fn trash(&self, kind: &str, id: i64, on: bool) -> Res<()> {
        let t = kind_table(kind)?;
        let n = self.conn().execute(&format!("UPDATE {t} SET trashed_at = CASE WHEN ?2 THEN datetime('now') END WHERE id = ?1"), params![id, on])?;
        if n == 0 { Err(Fail::not_found("The item")) } else { Ok(()) }
    }

    /// Hapus permanen, hanya untuk item yang sudah ada di Sampah.
    pub fn purge(&self, kind: &str, id: i64) -> Res<()> {
        let t = kind_table(kind)?;
        let mut c = self.conn();
        let tx = c.transaction()?;
        let n = tx.execute(&format!("DELETE FROM {t} WHERE id = ?1 AND trashed_at IS NOT NULL"), [id])?;
        if n == 0 {
            return Err(Fail::new("Move it to the Trash first before deleting it permanently."));
        }
        tx.execute("DELETE FROM recent WHERE kind = ?1 AND item_id = ?2", params![kind, id])?;
        tx.execute("DELETE FROM star WHERE kind = ?1 AND item_id = ?2", params![kind, id])?;
        tx.execute("DELETE FROM version WHERE kind = ?1 AND item_id = ?2", params![kind, id])?;
        // Nomornya bisa dipakai lagi oleh dashboard berikutnya, jadi kartu yang membukanya ikut dilepas.
        if kind == "board" {
            tx.execute("UPDATE tile SET opts = json_remove(opts, '$.jump') WHERE json_extract(opts, '$.jump.board') = ?1", [id])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn star(&self, kind: &str, id: i64, on: bool) -> Res<()> {
        kind_table(kind)?;
        let sql = if on { "INSERT OR IGNORE INTO star(kind, item_id) VALUES(?1, ?2)" } else { "DELETE FROM star WHERE kind = ?1 AND item_id = ?2" };
        self.conn().execute(sql, params![kind, id])?;
        Ok(())
    }

    pub fn touch(&self, kind: &str, id: i64) {
        let _ = self.conn().execute(
            "INSERT INTO recent(kind, item_id, at) VALUES(?1, ?2, strftime('%Y-%m-%d %H:%M:%f', 'now')) ON CONFLICT(kind, item_id) DO UPDATE SET at = excluded.at",
            params![kind, id],
        );
    }

    /// Semua folder, dashboard, presentasi, dan pertanyaan dalam satu daftar ringkas.
    pub fn library(&self) -> Res<Vec<Value>> {
        let c = self.conn();
        let mut st = c.prepare(
            "SELECT i.*, s.item_id IS NOT NULL AS starred, r.at AS seen_at, c.at AS copied_at FROM (
               SELECT 'folder' AS kind, id, name, NULL AS description, parent_id AS folder_id, NULL AS shape, NULL AS source_id, created_at AS updated_at, trashed_at FROM folder
               UNION ALL SELECT 'board', id, name, description, folder_id, NULL, NULL, updated_at, trashed_at FROM board
               UNION ALL SELECT 'deck', id, name, description, folder_id, NULL, NULL, updated_at, trashed_at FROM deck
               UNION ALL SELECT 'card', id, name, description, folder_id, COALESCE(json_extract(viz, '$.type'), 'table'), source_id, updated_at, trashed_at FROM card
             ) i LEFT JOIN star s ON s.kind = i.kind AND s.item_id = i.id LEFT JOIN recent r ON r.kind = i.kind AND r.item_id = i.id
             LEFT JOIN copy c ON i.kind = 'card' AND c.card_id = i.id
             ORDER BY i.name COLLATE NOCASE",
        )?;
        let rows = st.query_map([], |r| {
            Ok(json!({
                "kind": r.get::<_, String>("kind")?, "id": r.get::<_, i64>("id")?, "name": r.get::<_, String>("name")?,
                "description": r.get::<_, Option<String>>("description")?, "folder_id": r.get::<_, Option<i64>>("folder_id")?,
                "shape": r.get::<_, Option<String>>("shape")?, "source_id": r.get::<_, Option<i64>>("source_id")?,
                "updated_at": r.get::<_, String>("updated_at")?, "trashed_at": r.get::<_, Option<String>>("trashed_at")?,
                "starred": r.get::<_, bool>("starred")?, "seen_at": r.get::<_, Option<String>>("seen_at")?,
                "copied_at": r.get::<_, Option<String>>("copied_at")?,
            }))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Dashboard yang memakai sebuah pertanyaan, untuk peringatan sebelum dihapus.
    pub fn boards_with(&self, card: i64) -> Res<Vec<Value>> {
        let c = self.conn();
        let mut st = c.prepare("SELECT DISTINCT b.id, b.name FROM tile t JOIN board b ON b.id = t.board_id WHERE t.card_id = ?1 AND b.trashed_at IS NULL ORDER BY b.name")?;
        Ok(st.query_map([card], |r| Ok(json!({ "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)? })))?.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::Native;

    fn card(name: &str) -> Card {
        let ask = Ask::Native(Native { db: 1, sql: "SELECT 1".into(), vars: Default::default() });
        Card { id: 0, name: name.into(), description: None, folder_id: None, ask, viz: json!({"type": "bar"}), cols: vec![], created_at: String::new(), updated_at: String::new(), trashed_at: None }
    }

    #[test]
    fn passwords_never_leave_the_store() {
        let s = Store::memory().unwrap();
        let spec = ConnSpec { password: Some("rahasia".into()), ..Default::default() };
        let id = s.add_source("Toko", Dialect::Postgres, &spec, "user").unwrap();
        let v = s.source(id).unwrap().public();
        assert!(!v.to_string().contains("rahasia"));
        assert_eq!(v["has_password"], json!(true));
    }

    #[test]
    fn trash_guards_permanent_deletion() {
        let s = Store::memory().unwrap();
        let id = s.save_card(&card("A")).unwrap();
        assert!(s.purge("card", id).is_err());
        s.trash("card", id, true).unwrap();
        assert!(s.library().unwrap()[0]["trashed_at"].is_string());
        s.trash("card", id, false).unwrap();
        assert!(s.library().unwrap()[0]["trashed_at"].is_null());
        s.trash("card", id, true).unwrap();
        s.purge("card", id).unwrap();
        assert!(s.card(id).is_err());
        assert!(s.trash("card; DROP TABLE card", 1, true).is_err());
    }

    #[test]
    fn a_peek_number_is_never_used_twice() {
        let s = Store::memory().unwrap();
        let (a, b) = (s.save_card(&card("A")).unwrap(), s.save_card(&card("B")).unwrap());
        s.trash("card", b, true).unwrap();
        s.purge("card", b).unwrap();
        let next = s.next_card().unwrap();
        let c = s.save_card(&card("C")).unwrap();
        assert!(a < b && b < c && c == next, "{a} {b} {c} {next}");
        assert_eq!(s.card(c).unwrap().name, "C");
        // Data dari versi yang belum mencatat nomor terakhirnya.
        s.conn().execute("DELETE FROM setting WHERE key = 'last_card'", []).unwrap();
        assert_eq!((s.next_card().unwrap(), s.save_card(&card("D")).unwrap()), (c + 1, c + 1));
    }

    #[test]
    fn folders_cannot_swallow_themselves() {
        let s = Store::memory().unwrap();
        let a = s.save_folder(0, "A", None).unwrap();
        let b = s.save_folder(0, "B", Some(a)).unwrap();
        assert!(s.move_item("folder", a, Some(b)).is_err());
        assert!(s.save_folder(0, "  ", None).is_err());
    }

    #[test]
    fn a_deleted_board_is_no_longer_opened_by_cards() {
        let s = Store::memory().unwrap();
        let c = s.save_card(&card("A")).unwrap();
        let tile = |opts| Tile { id: 0, card_id: Some(c), kind: "card".into(), x: 0, y: 0, w: 6, h: 4, opts };
        let board = |tiles| Board { id: 0, name: "Papan".into(), description: None, folder_id: None, params: json!([]), tiles, created_at: String::new(), updated_at: String::new(), trashed_at: None };
        let (stay, gone) = (s.save_board(&board(vec![])).unwrap(), s.save_board(&board(vec![])).unwrap());
        let from = s.save_board(&board(vec![tile(json!({ "title": "X", "jump": { "board": gone } })), tile(json!({ "jump": { "board": stay } })), tile(json!({}))])).unwrap();
        s.trash("board", gone, true).unwrap();
        // Selama masih di tempat sampah, tautannya bisa berfungsi lagi.
        assert_eq!(s.board(from).unwrap().tiles[0].opts["jump"]["board"], gone);
        s.purge("board", gone).unwrap();
        let mut left: Vec<_> = s.board(from).unwrap().tiles.iter().map(|t| t.opts.to_string()).collect();
        left.sort();
        assert_eq!(left, [json!({ "jump": { "board": stay } }).to_string(), json!({ "title": "X" }).to_string(), "{}".into()]);
    }

    #[test]
    fn saving_a_board_is_all_or_nothing() {
        let s = Store::memory().unwrap();
        let c = s.save_card(&card("A")).unwrap();
        let tile = |card_id| Tile { id: 0, card_id: Some(card_id), kind: "card".into(), x: 0, y: 0, w: 6, h: 4, opts: json!({}) };
        let mut b = Board { id: 0, name: "Papan".into(), description: None, folder_id: None, params: json!([]), tiles: vec![tile(c)], created_at: String::new(), updated_at: String::new(), trashed_at: None };
        b.id = s.save_board(&b).unwrap();
        b.tiles.push(tile(999));
        assert!(s.save_board(&b).is_err());
        assert_eq!(s.board(b.id).unwrap().tiles.len(), 1);
    }
}
