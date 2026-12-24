//! Hasil terakhir tiap kartu dashboard, supaya dashboard langsung terisi saat dibuka sambil angkanya dihitung ulang.
//! Berkasnya boleh hilang kapan saja: isinya cuma salinan, dan setiap gangguan di sini tidak menghentikan kuerinya.
use rusqlite::{Connection, ErrorCode, OptionalExtension, params};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

/// Naik kalau bentuk jawabannya berubah, supaya hasil dari Tilik versi lama tidak dipakai.
const VERSION: i64 = 1;
/// Hasil yang lebih besar dari ini tidak disimpan.
const ONE: usize = 2 << 20;
/// Batas seluruh isinya. Yang paling lama tidak dilihat dibuang duluan.
const ALL: i64 = 100 << 20;
const DAYS: u32 = 30;

pub struct Last {
    path: Option<PathBuf>,
    conn: Mutex<Option<Connection>>,
    /// Bertambah setiap ada yang dibuang.
    turn: AtomicU64,
}

/// Diambil sebelum kuerinya dijalankan, untuk disimpan bersama hasilnya.
pub struct Mark {
    turn: u64,
    at: String,
}

/// Satu hasil: kapan kuerinya dimulai (UTC) dan isinya sebagai JSON.
pub struct Kept {
    pub at: String,
    pub body: String,
}

fn open(path: &Path) -> rusqlite::Result<Connection> {
    let c = Connection::open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    // Yang dihapus ditimpa nol dan ruangnya dikembalikan, karena isinya data pengguna.
    c.execute_batch("PRAGMA auto_vacuum = FULL; PRAGMA secure_delete = ON; PRAGMA journal_mode = TRUNCATE;")?;
    if c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? != VERSION {
        c.execute_batch(&format!(
            "BEGIN; DROP TABLE IF EXISTS result;
             CREATE TABLE result(key TEXT PRIMARY KEY, source_id INTEGER NOT NULL, at TEXT NOT NULL, seen TEXT NOT NULL, size INTEGER NOT NULL, body TEXT NOT NULL);
             PRAGMA user_version = {VERSION}; COMMIT;"
        ))?;
    }
    expire(&c)?;
    Ok(c)
}

fn expire(c: &Connection) -> rusqlite::Result<usize> {
    c.execute(&format!("DELETE FROM result WHERE seen < datetime('now', '-{DAYS} days')"), [])
}

impl Last {
    pub fn new(path: PathBuf) -> Last {
        let l = Last { conn: Mutex::new(None), path: Some(path), turn: AtomicU64::new(0) };
        l.with(|_| Ok(()));
        l
    }

    /// Tidak menyimpan apa pun.
    #[cfg(test)]
    pub fn none() -> Last {
        Last { conn: Mutex::new(None), path: None, turn: AtomicU64::new(0) }
    }

    fn with<T>(&self, f: impl Fn(&Connection) -> rusqlite::Result<T>) -> Option<T> {
        let path = self.path.as_ref()?;
        let mut held = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        for again in [true, false] {
            let out = match held.take().map_or_else(|| open(path), Ok) {
                Ok(c) => {
                    let out = f(&c);
                    *held = Some(c);
                    out
                }
                Err(e) => Err(e),
            };
            match out {
                Ok(v) => return Some(v),
                // Berkas yang rusak cukup dibuat baru.
                Err(e) if again && matches!(e.sqlite_error_code(), Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)) => {
                    *held = None;
                    let _ = std::fs::remove_file(path);
                }
                Err(e) => {
                    eprintln!("  Saved results are not available: {e}");
                    return None;
                }
            }
        }
        None
    }

    pub fn get(&self, key: &str) -> Option<Kept> {
        self.with(|c| {
            let sql = format!("SELECT at, body FROM result WHERE key = ?1 AND seen >= datetime('now', '-{DAYS} days')");
            let kept = c.query_row(&sql, [key], |r| Ok(Kept { at: r.get(0)?, body: r.get(1)? })).optional()?;
            if kept.is_some() {
                c.execute("UPDATE result SET seen = datetime('now') WHERE key = ?1 AND seen < datetime('now', '-1 hour')", [key])?;
            }
            Ok(kept)
        })
        .flatten()
    }

    pub fn mark(&self) -> Mark {
        Mark { turn: self.turn.load(SeqCst), at: chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string() }
    }

    /// Hasil yang kuerinya dimulai sebelum pembuangan terakhir tidak disimpan: sumbernya bisa sudah diganti atau dihapus.
    pub fn put(&self, key: &str, source: i64, body: &str, mark: &Mark) {
        self.put_within(key, source, body, mark, ALL);
    }

    fn put_within(&self, key: &str, source: i64, body: &str, mark: &Mark, all: i64) {
        self.with(|c| {
            if self.turn.load(SeqCst) != mark.turn {
                return Ok(());
            }
            let t = c.unchecked_transaction()?;
            // Kueri yang lebih baru bisa selesai lebih dulu, dan hasilnya tidak boleh tertimpa. Waktu yang belum terjadi
            // berasal dari jam komputer yang sempat salah.
            t.execute("DELETE FROM result WHERE key = ?1 AND (at <= ?2 OR at > datetime('now'))", params![key, mark.at])?;
            // Yang terlalu besar tidak disimpan. Hasil lamanya tetap dibuang, supaya tidak terus tampil padahal sudah tidak diperbarui.
            if body.len() <= ONE {
                t.execute(
                    "INSERT OR IGNORE INTO result(key, source_id, at, seen, size, body) VALUES(?1, ?2, ?3, datetime('now'), ?4, ?5)",
                    params![key, source, mark.at, body.len() as i64, body],
                )?;
                t.execute(
                    "DELETE FROM result WHERE key IN (SELECT key FROM (SELECT key, SUM(size) OVER (ORDER BY key <> ?1, seen DESC, rowid DESC) AS upto FROM result) WHERE upto > ?2)",
                    params![key, all],
                )?;
            }
            expire(&t)?;
            t.commit()
        });
    }

    /// Buang semua hasil, atau hanya yang dari satu sumber data. false kalau isinya masih tertinggal.
    pub fn forget(&self, source: Option<i64>) -> bool {
        self.turn.fetch_add(1, SeqCst);
        let Some(path) = &self.path else { return true };
        let done = self.with(|c| match source {
            Some(id) => c.execute("DELETE FROM result WHERE source_id = ?1", [id]),
            None => c.execute("DELETE FROM result", []),
        });
        if done.is_some() {
            return true;
        }
        // Kalau isinya tidak bisa dihapus, misalnya karena disk penuh, berkasnya yang dibuang.
        let mut held = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        *held = None;
        let mut spare = path.clone().into_os_string();
        spare.push("-journal");
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(&spare);
        !path.exists() && !Path::new(&spare).exists()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn dir(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("tilik-last-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn body(l: &Last, key: &str) -> Option<String> {
        l.get(key).map(|k| k.body)
    }

    #[test]
    fn results_outlive_a_restart_until_their_source_is_gone() {
        let d = dir("restart");
        let l = Last::new(d.0.join("r.db"));
        assert!(l.get("a").is_none());
        l.put("a", 1, "[1]", &l.mark());
        l.put("a", 1, "[2]", &l.mark());
        l.put("b", 2, "[3]", &l.mark());
        drop(l);
        let l = Last::new(d.0.join("r.db"));
        assert_eq!((body(&l, "a").as_deref(), body(&l, "b").as_deref()), (Some("[2]"), Some("[3]")));
        assert_eq!(l.get("a").unwrap().at.len(), 19);
        assert!(l.forget(Some(1)));
        assert_eq!((body(&l, "a"), body(&l, "b").is_some()), (None, true));
        assert!(l.forget(None));
        assert!(l.get("b").is_none());
    }

    #[test]
    fn the_oldest_make_room_and_huge_ones_are_never_kept() {
        let d = dir("room");
        let l = Last::new(d.0.join("r.db"));
        for k in ["a", "b", "c"] {
            l.put_within(k, 1, "1234567890", &l.mark(), 25);
        }
        assert_eq!(["a", "b", "c"].map(|k| l.get(k).is_some()), [false, true, true]);
        l.put("b", 1, &"x".repeat(ONE + 1), &l.mark());
        assert!(l.get("b").is_none(), "hasil lama tidak boleh tertinggal");
    }

    #[test]
    fn deleted_results_leave_nothing_in_the_file() {
        let d = dir("bersih");
        let l = Last::new(d.0.join("r.db"));
        l.put("a", 1, &"RAHASIA".repeat(5000), &l.mark());
        assert!(l.forget(None));
        drop(l);
        let raw = std::fs::read(d.0.join("r.db")).unwrap();
        assert!(!raw.windows(7).any(|w| w == b"RAHASIA"));
        assert!(raw.len() < 30_000, "{}", raw.len());
        assert_eq!(std::fs::read_dir(&d.0).unwrap().filter(|f| f.as_ref().unwrap().metadata().unwrap().len() > 30_000).count(), 0);
    }

    #[test]
    fn a_late_result_never_replaces_a_newer_one() {
        let d = dir("telat");
        let l = Last::new(d.0.join("r.db"));
        let at = |at: &str| Mark { at: at.into(), ..l.mark() };
        let (early, later) = (at("2026-01-01 10:00:00"), at("2026-01-01 10:00:05"));
        l.put("a", 1, "[2]", &later);
        l.put("a", 1, "[1]", &early);
        l.put("a", 1, &"x".repeat(ONE + 1), &early);
        assert_eq!(l.get("a").map(|k| (k.at, k.body)), Some(("2026-01-01 10:00:05".into(), "[2]".into())));
        // Jam komputer yang sempat maju terlalu jauh tidak membuat hasilnya macet.
        l.put("a", 1, "[3]", &at("2999-01-01 00:00:00"));
        l.put("a", 1, "[4]", &l.mark());
        assert_eq!(body(&l, "a").as_deref(), Some("[4]"));
        // Sumbernya diganti selagi kuerinya berjalan.
        let old = l.mark();
        assert!(l.forget(Some(1)));
        l.put("a", 1, "[5]", &old);
        assert!(l.get("a").is_none());
        l.put("a", 1, "[6]", &l.mark());
        assert_eq!(body(&l, "a").as_deref(), Some("[6]"));
    }

    #[test]
    fn unused_results_expire_without_a_restart() {
        let d = dir("lama");
        let l = Last::new(d.0.join("r.db"));
        l.put("a", 1, "[1]", &l.mark());
        l.put("b", 1, "[2]", &l.mark());
        l.with(|c| c.execute("UPDATE result SET seen = datetime('now', '-31 days') WHERE key = 'a'", []));
        assert_eq!((body(&l, "a"), body(&l, "b").as_deref()), (None, Some("[2]")));
        l.put("c", 1, "[3]", &l.mark());
        assert_eq!(l.with(|c| c.query_row("SELECT COUNT(*) FROM result", [], |r| r.get::<_, i64>(0))), Some(2));
    }

    #[test]
    fn forgetting_removes_the_file_when_its_rows_cannot_be_deleted() {
        let d = dir("macet");
        let path = d.0.join("r.db");
        let l = Last::new(path.clone());
        l.put("a", 1, "[1]", &l.mark());
        l.with(|c| c.execute_batch("CREATE TRIGGER no BEFORE DELETE ON result BEGIN SELECT RAISE(ABORT, 'no'); END"));
        assert!(l.forget(None));
        assert!(!path.exists() && l.get("a").is_none());
        // Yang tetap tidak bisa dibuang harus dilaporkan.
        std::fs::create_dir(d.0.join("folder")).unwrap();
        assert!(!Last::new(d.0.join("folder")).forget(None));
    }

    #[test]
    fn a_broken_file_is_replaced() {
        let d = dir("rusak");
        std::fs::write(d.0.join("r.db"), "bukan database".repeat(2000)).unwrap();
        let l = Last::new(d.0.join("r.db"));
        l.put("a", 1, "[1]", &l.mark());
        assert_eq!(body(&l, "a").as_deref(), Some("[1]"));
        // Folder yang tidak ada tidak boleh menghentikan apa pun.
        let l = Last::new(d.0.join("tidak/ada/r.db"));
        l.put("a", 1, "[1]", &l.mark());
        assert!(l.get("a").is_none());
        assert!(Last::none().get("a").is_none());
    }
}
