//! Hasil terakhir tiap kartu dashboard, supaya dashboard langsung terisi saat dibuka sambil angkanya dihitung ulang.
//! Berkasnya boleh hilang kapan saja: isinya cuma salinan, dan setiap gangguan di sini tidak menghentikan kuerinya.
use rusqlite::{Connection, ErrorCode, OptionalExtension, params};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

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
}

/// Satu hasil: kapan dihitung (UTC) dan isinya sebagai JSON.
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
    c.execute(&format!("DELETE FROM result WHERE seen < datetime('now', '-{DAYS} days')"), [])?;
    Ok(c)
}

impl Last {
    pub fn new(path: PathBuf) -> Last {
        let l = Last { conn: Mutex::new(None), path: Some(path) };
        l.with(|_| Ok(()));
        l
    }

    /// Tidak menyimpan apa pun.
    #[cfg(test)]
    pub fn none() -> Last {
        Last { conn: Mutex::new(None), path: None }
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
            let kept = c.query_row("SELECT at, body FROM result WHERE key = ?1", [key], |r| Ok(Kept { at: r.get(0)?, body: r.get(1)? })).optional()?;
            if kept.is_some() {
                c.execute("UPDATE result SET seen = datetime('now') WHERE key = ?1 AND seen < datetime('now', '-1 hour')", [key])?;
            }
            Ok(kept)
        })
        .flatten()
    }

    pub fn put(&self, key: &str, source: i64, body: &str) {
        self.put_within(key, source, body, ALL);
    }

    fn put_within(&self, key: &str, source: i64, body: &str, all: i64) {
        self.with(|c| {
            let t = c.unchecked_transaction()?;
            if body.len() > ONE {
                // Hasil lamanya ikut dibuang, supaya tidak terus tampil padahal sudah tidak diperbarui.
                t.execute("DELETE FROM result WHERE key = ?1", [key])?;
            } else {
                t.execute(
                    "INSERT OR REPLACE INTO result(key, source_id, at, seen, size, body) VALUES(?1, ?2, datetime('now'), datetime('now'), ?3, ?4)",
                    params![key, source, body.len() as i64, body],
                )?;
                t.execute(
                    "DELETE FROM result WHERE key IN (SELECT key FROM (SELECT key, SUM(size) OVER (ORDER BY key <> ?1, seen DESC, rowid DESC) AS upto FROM result) WHERE upto > ?2)",
                    params![key, all],
                )?;
            }
            t.commit()
        });
    }

    /// Buang semua hasil dari satu sumber data.
    pub fn forget(&self, source: i64) {
        self.with(|c| c.execute("DELETE FROM result WHERE source_id = ?1", [source]));
    }

    pub fn clear(&self) {
        self.with(|c| c.execute("DELETE FROM result", []));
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
        l.put("a", 1, "[1]");
        l.put("a", 1, "[2]");
        l.put("b", 2, "[3]");
        drop(l);
        let l = Last::new(d.0.join("r.db"));
        assert_eq!((body(&l, "a").as_deref(), body(&l, "b").as_deref()), (Some("[2]"), Some("[3]")));
        assert_eq!(l.get("a").unwrap().at.len(), 19);
        l.forget(1);
        assert_eq!((body(&l, "a"), body(&l, "b").is_some()), (None, true));
        l.clear();
        assert!(l.get("b").is_none());
    }

    #[test]
    fn the_oldest_make_room_and_huge_ones_are_never_kept() {
        let d = dir("room");
        let l = Last::new(d.0.join("r.db"));
        for k in ["a", "b", "c"] {
            l.put_within(k, 1, "1234567890", 25);
        }
        assert_eq!(["a", "b", "c"].map(|k| l.get(k).is_some()), [false, true, true]);
        l.put("b", 1, &"x".repeat(ONE + 1));
        assert!(l.get("b").is_none(), "hasil lama tidak boleh tertinggal");
    }

    #[test]
    fn deleted_results_leave_nothing_in_the_file() {
        let d = dir("bersih");
        let l = Last::new(d.0.join("r.db"));
        l.put("a", 1, &"RAHASIA".repeat(5000));
        l.clear();
        drop(l);
        let raw = std::fs::read(d.0.join("r.db")).unwrap();
        assert!(!raw.windows(7).any(|w| w == b"RAHASIA"));
        assert!(raw.len() < 30_000, "{}", raw.len());
        assert_eq!(std::fs::read_dir(&d.0).unwrap().filter(|f| f.as_ref().unwrap().metadata().unwrap().len() > 30_000).count(), 0);
    }

    #[test]
    fn a_broken_file_is_replaced() {
        let d = dir("rusak");
        std::fs::write(d.0.join("r.db"), "bukan database".repeat(2000)).unwrap();
        let l = Last::new(d.0.join("r.db"));
        l.put("a", 1, "[1]");
        assert_eq!(body(&l, "a").as_deref(), Some("[1]"));
        // Folder yang tidak ada tidak boleh menghentikan apa pun.
        let l = Last::new(d.0.join("tidak/ada/r.db"));
        l.put("a", 1, "[1]");
        assert!(l.get("a").is_none());
        assert!(Last::none().get("a").is_none());
    }
}
