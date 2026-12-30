//! Asal tabel di "My files": berkas atau folder di komputer ini yang isinya bisa dibaca lagi kapan saja.
//! Berkas aslinya hanya dibaca, dan tabelnya hanya berubah kalau diminta.
use crate::app::App;
use crate::copies::Part;
use crate::drivers::duck;
use crate::import::{self, Cell, ColPick, ColPlan, Kind, Mode, Pile, Sheet, Tally};
use crate::long::{Look, Meter, is_long};
use crate::pick::{self, KINDS, What};
use crate::query::compile::unique;
use crate::store::Store;
use crate::sync;
use crate::types::{Fail, Res, Table, Ty};
use chrono::Utc;
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Berkas terbanyak dari satu folder.
const FILES: usize = 2_000;
/// Isi folder terbanyak yang ditelusuri, supaya memilih seluruh isi komputer tidak membuat Tilik macet.
const LOOK: usize = 50_000;
/// Berkas dibaca beberapa sekaligus, selama jumlah ukurannya tidak lebih dari ini.
const TOGETHER: u64 = 64 << 20;
pub const STOPPED: &str = "Reading was stopped.";

/// Tabel ini ditambahkan belakangan tanpa menaikkan versi penyimpanan, sama seperti salinan pertanyaan.
/// `name` nama tabel di "My files". `path` kosong kalau lokasinya belum diketahui, misalnya karena berkasnya diseret ke halaman.
pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS origin(
  name TEXT PRIMARY KEY COLLATE NOCASE, path TEXT, folder INTEGER NOT NULL DEFAULT 0, deep INTEGER NOT NULL DEFAULT 0,
  file TEXT NOT NULL, sheet TEXT, cols TEXT NOT NULL, marks TEXT NOT NULL DEFAULT '[]', many INTEGER NOT NULL DEFAULT 0,
  at TEXT, error TEXT, tried_at TEXT);
";

/// Satu kolom: judulnya di berkas, namanya di tabel, dan cara membacanya. `file` kolom berisi nama berkasnya.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Want {
    pub from: String,
    pub name: String,
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub file: bool,
    /// Kolomnya sudah tidak ada di berkas, dan itu sudah disetujui.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lost: bool,
}

/// Berkas yang sudah dibaca, dan keadaannya waktu itu.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub file: String,
    pub size: u64,
    pub time: i64,
    #[serde(default)]
    pub rows: i64,
    /// Dilewati, karena kolomnya berbeda atau isinya tidak bisa dibaca.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skip: bool,
    /// Berkasnya punya beberapa lembar, jadi nama lembarnya menentukan mana yang dipakai.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub several: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Origin {
    pub name: String,
    pub path: Option<String>,
    pub folder: bool,
    /// Isi subfoldernya ikut dibaca.
    pub deep: bool,
    /// Nama berkas atau foldernya untuk ditampilkan.
    pub file: String,
    pub sheet: Option<String>,
    pub cols: Vec<Want>,
    pub marks: Vec<Mark>,
    /// Isinya gabungan beberapa unggahan, jadi tidak bisa diganti dari satu berkas.
    pub many: bool,
    pub at: Option<String>,
    pub error: Option<String>,
    pub tried: Option<String>,
}

fn origin_row(r: &Row) -> rusqlite::Result<Origin> {
    let json = |k: &str| r.get::<_, String>(k);
    Ok(Origin {
        name: r.get("name")?,
        path: r.get("path")?,
        folder: r.get("folder")?,
        deep: r.get("deep")?,
        file: r.get("file")?,
        sheet: r.get("sheet")?,
        cols: serde_json::from_str(&json("cols")?).unwrap_or_default(),
        marks: serde_json::from_str(&json("marks")?).unwrap_or_default(),
        many: r.get("many")?,
        at: r.get("at")?,
        error: r.get("error")?,
        tried: r.get("tried_at")?,
    })
}

impl Store {
    pub fn origins(&self) -> Res<Vec<Origin>> {
        let c = self.conn();
        let mut st = c.prepare("SELECT * FROM origin ORDER BY name")?;
        Ok(st.query_map([], origin_row)?.collect::<Result<_, _>>()?)
    }
    pub fn origin(&self, name: &str) -> Res<Option<Origin>> {
        Ok(self.conn().query_row("SELECT * FROM origin WHERE name = ?1", [name], origin_row).optional()?)
    }
    pub fn origin_set(&self, o: &Origin) -> Res<()> {
        self.conn().execute(
            "INSERT OR REPLACE INTO origin(name, path, folder, deep, file, sheet, cols, marks, many, at, error, tried_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, datetime('now'))",
            params![o.name, o.path, o.folder, o.deep, o.file, o.sheet, serde_json::to_string(&o.cols)?, serde_json::to_string(&o.marks)?, o.many, o.at, o.error],
        )?;
        Ok(())
    }
    /// Pembacaan yang gagal hanya menyisakan pesannya. Isi tabelnya tidak berubah.
    fn origin_failed(&self, name: &str, e: &str) -> Res<()> {
        self.conn().execute("UPDATE origin SET error = ?2, tried_at = datetime('now') WHERE name = ?1", [name, e])?;
        Ok(())
    }
    pub fn origin_off(&self, name: &str) -> Res<()> {
        self.conn().execute("DELETE FROM origin WHERE name = ?1", [name])?;
        Ok(())
    }
    pub fn origins_gone(&self) -> Res<()> {
        self.conn().execute("DELETE FROM origin", [])?;
        Ok(())
    }
}

// Mencari berkas

/// Satu berkas yang bisa dibaca. `name` lokasinya dilihat dari folder yang dipilih.
#[derive(Clone, Debug)]
pub struct Found {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub time: i64,
}

impl Found {
    pub fn at(path: &Path) -> Res<Found> {
        let m = std::fs::metadata(path).map_err(|e| Fail::with(format!("\"{}\" can't be opened.", path.display()), e))?;
        Ok(Found { name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(), path: path.into(), size: m.len(), time: stamp(&m) })
    }
    pub fn mark(&self, rows: i64) -> Mark {
        Mark { file: self.name.clone(), size: self.size, time: self.time, rows, skip: false, several: false }
    }
}

fn stamp(m: &std::fs::Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64)
}

/// Berkas yang bisa dibaca di sebuah folder, menurut abjad.
pub fn list(dir: &Path, deep: bool) -> Res<Vec<Found>> {
    let mut out = walk(dir, deep)?;
    if out.len() > FILES {
        return Err(Fail::new(format!("This folder has {} files. Tilik can combine up to {FILES} at a time, so pick a smaller folder.", out.len())));
    }
    out.sort_by_cached_key(|f| order(&f.name));
    Ok(out)
}

fn walk(dir: &Path, deep: bool) -> Res<Vec<Found>> {
    let bad = |e: std::io::Error| Fail::with("This folder can't be opened.", e);
    let (mut out, mut seen) = (vec![], 0);
    let mut todo = vec![(dir.to_path_buf(), String::new())];
    while let Some((at, name)) = todo.pop() {
        let items = match std::fs::read_dir(&at) {
            Ok(i) => i,
            Err(e) if name.is_empty() => return Err(bad(e)),
            Err(_) => continue,
        };
        for x in items.flatten() {
            seen += 1;
            let n = x.file_name().to_string_lossy().into_owned();
            // Berkas tersembunyi, dan penanda yang dibuat Excel selama sebuah berkas sedang dibuka.
            if n.starts_with('.') || n.starts_with("~$") {
                continue;
            }
            let Ok(ty) = x.file_type() else { continue };
            let full = if name.is_empty() { n.clone() } else { format!("{name}/{n}") };
            if deep && seen > LOOK {
                return Err(Fail::new("This folder has too many files and subfolders to look through. Pick a smaller folder."));
            }
            if ty.is_dir() {
                if deep {
                    todo.push((x.path(), full));
                }
                continue;
            }
            let known = Path::new(&n).extension().is_some_and(|e| KINDS.iter().any(|k| e.eq_ignore_ascii_case(k)));
            if !known {
                continue;
            }
            // Tautan diikuti supaya yang tercatat keadaan berkas aslinya.
            let Ok(m) = std::fs::metadata(x.path()) else { continue };
            if m.is_file() {
                out.push(Found { name: full, path: x.path(), size: m.len(), time: stamp(&m) });
            }
        }
    }
    Ok(out)
}

/// Urutan nama seperti yang dibaca orang: "2.xlsx" sebelum "10.xlsx".
fn order(name: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = vec![];
    let mut digits = false;
    for c in name.to_lowercase().chars() {
        if out.is_empty() || c.is_ascii_digit() != digits {
            digits = c.is_ascii_digit();
            out.push((u64::MAX, String::new()));
        }
        if let Some(x) = out.last_mut() {
            x.1.push(c);
            if digits {
                x.0 = x.1.parse().unwrap_or(u64::MAX - 1);
            }
        }
    }
    out
}

/// Baca berkas-berkasnya beberapa sekaligus, lalu serahkan hasilnya satu per satu sesuai urutan.
fn each<T: Send>(files: &[Found], stop: &AtomicBool, read: impl Fn(&Found) -> Res<T> + Sync, mut then: impl FnMut(&Found, Res<T>) -> Res<()>) -> Res<()> {
    let most = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4);
    let going = || if stop.load(Ordering::Relaxed) { Err(Fail::new(STOPPED)) } else { Ok(()) };
    let mut rest = files;
    while !rest.is_empty() {
        going()?;
        let mut sum = 0;
        let n = rest.iter().take(most).take_while(|f| { sum += f.size; sum <= TOGETHER }).count().max(1);
        let (now, later) = rest.split_at(n);
        let got: Vec<Res<T>> = std::thread::scope(|s| {
            let on: Vec<_> = now.iter().map(|f| s.spawn(|| read(f))).collect();
            on.into_iter().map(|h| h.join().unwrap_or_else(|_| Err(Fail::new("This file can't be read.")))).collect()
        });
        // Satu berkas besar bisa lama dibaca, jadi diperiksa lagi sebelum isinya dipakai.
        going()?;
        for (f, x) in now.iter().zip(got) {
            then(f, x)?;
        }
        rest = later;
    }
    going()
}

// Mencocokkan kolom

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

pub fn place(head: &[String], name: &str) -> Option<usize> {
    head.iter().position(|h| same(h, name))
}

/// Kolom yang dicari tapi tidak ada di lembar ini.
fn missing<'a>(head: &[String], cols: &'a [Want]) -> Vec<&'a str> {
    cols.iter().filter(|w| !w.file && w.kind != Kind::Skip && place(head, &w.from).is_none()).map(|w| w.from.as_str()).collect()
}

fn quoted(names: &[&str]) -> String {
    let some: Vec<String> = names.iter().take(4).map(|n| format!("\"{n}\"")).collect();
    if names.len() > 4 { format!("{} and {} more", some.join(", "), names.len() - 4) } else { some.join(", ") }
}

fn without(names: &[&str]) -> String {
    format!("It has no {} {}.", if names.len() == 1 { "column" } else { "columns" }, quoted(names))
}

/// Satu lembar dari sebuah berkas. CSV yang besar tidak dimuat ke memori: isinya baru dibaca lagi waktu ditulis ke tabel.
enum Leaf {
    Held(Sheet),
    Long(Arc<Look>),
}
impl Leaf {
    fn name(&self) -> &str {
        match self {
            Leaf::Held(s) => &s.name,
            Leaf::Long(l) => &l.name,
        }
    }
    fn head(&self) -> &[String] {
        match self {
            Leaf::Held(s) => &s.head,
            Leaf::Long(l) => &l.head,
        }
    }
    fn tally(&self, i: usize) -> Tally {
        match self {
            Leaf::Held(s) => s.column(i),
            Leaf::Long(l) => l.tally[i].clone(),
        }
    }
}

/// Baca satu berkas. `known` berkas besar yang baru saja dilihat, jadi tidak perlu dilihat lagi.
fn leaves(f: &Found, known: &[Arc<Look>], stop: &AtomicBool, meter: &Meter) -> Res<Vec<Leaf>> {
    if !is_long(&f.name, f.size) {
        return Ok(import::read_path(&f.path)?.into_iter().map(Leaf::Held).collect());
    }
    Ok(vec![Leaf::Long(match known.iter().find(|l| l.fits(f)) {
        Some(l) => l.clone(),
        None => Arc::new(Look::new(f, stop, meter)?),
    })])
}

/// Lembar yang dipakai dari satu berkas di folder: yang namanya sama, atau semua yang susunannya cocok.
fn fitting(sheets: Vec<Leaf>, cols: &[Want], name: Option<&str>) -> Result<Vec<Leaf>, String> {
    let why = sheets.iter().map(|s| missing(s.head(), cols)).min_by_key(Vec::len).map(|m| without(&m)).unwrap_or_default();
    let mut ok: Vec<Leaf> = sheets.into_iter().filter(|s| missing(s.head(), cols).is_empty()).collect();
    if let Some(i) = name.and_then(|n| ok.iter().position(|s| same(s.name(), n))) {
        ok = vec![ok.swap_remove(i)];
    }
    if ok.is_empty() { Err(why) } else { Ok(ok) }
}

/// Lembar yang dipakai dari satu berkas: yang namanya sama, atau yang kolomnya paling cocok.
/// Berkas CSV hanya punya satu lembar, yang namanya mengikuti nama berkasnya.
fn chosen(mut sheets: Vec<Leaf>, cols: &[Want], name: Option<&str>) -> Option<Leaf> {
    let i = name.and_then(|n| sheets.iter().position(|s| same(s.name(), n))).or_else(|| (0..sheets.len()).min_by_key(|i| missing(sheets[*i].head(), cols).len()))?;
    Some(sheets.swap_remove(i))
}

/// Pilih cara baca sekali untuk seluruh lembar, termasuk kalau isinya disimpan bertahap.
fn pour_sheet(s: Sheet, cols: &[Want], file: &str, pile: &mut Pile, stop: &AtomicBool) -> Res<(i64, Vec<Odd>)> {
    let kept: Vec<_> = cols.iter().filter(|w| w.kind != Kind::Skip).collect();
    let names = import::unique_names(kept.iter().map(|w| w.name.as_str()));
    let from: Vec<_> = kept.iter().map(|w| if w.file { None } else { place(&s.head, &w.from) }).collect();
    let kinds: Vec<_> = kept.iter().zip(&from).map(|(w, i)| i.map_or(w.kind, |i| s.column(i).settle(w.kind))).collect();
    let mut odd: Vec<_> = kept.iter().map(|w| Odd { name: w.name.clone(), kind: w.kind, count: 0, example: String::new() }).collect();
    s.batches(|rows| {
        if stop.load(Ordering::Relaxed) {
            return Err(Fail::new(STOPPED));
        }
        let data = rows.iter().map(|row| {
            odd.iter_mut().enumerate().map(|(i, bad)| {
                if kept[i].file {
                    return Cell::Text(file.into());
                }
                let Some(col) = from[i] else { return Cell::Empty };
                import::convert(&row[col], kinds[i]).unwrap_or_else(|| {
                    if bad.count == 0 {
                        bad.example = import::show(&row[col]);
                    }
                    bad.count += 1;
                    Cell::Empty
                })
            }).collect()
        });
        pile.push(&names, import::Ready::of(data, &kinds))
    })?;
    odd.retain(|b| b.count > 0);
    Ok((s.len() as i64, odd))
}

/// Hal yang perlu disetujui dulu sebelum isi tabelnya diganti.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Doubt {
    /// Kolom yang sudah tidak ada di berkasnya.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    /// Lembar yang dulu dipakai sudah tidak ada, dan lembar yang akan menggantikannya.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<(String, String)>,
    /// Isi yang tidak cocok lagi dengan jenis kolomnya.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub misfit: Vec<Odd>,
    /// Berkas yang dulu ikut, tapi sekarang tidak bisa dibaca atau kolomnya berbeda.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<Skipped>,
    /// Berkas yang dulu ikut, tapi sudah tidak ada di foldernya.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<String>,
}

impl Doubt {
    fn any(&self) -> bool {
        self.sheet.is_some() || !(self.missing.is_empty() && self.misfit.is_empty() && self.lost.is_empty() && self.gone.is_empty())
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Odd {
    pub name: String,
    pub kind: Kind,
    pub count: usize,
    pub example: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Skipped {
    pub file: String,
    pub why: String,
}

/// Isi baru yang sudah lengkap di berkas sementara, menunggu dipindahkan.
struct Stage {
    part: Part,
    cols: Vec<Want>,
    sheet: Option<String>,
    marks: Vec<Mark>,
    rows: i64,
    added: Vec<String>,
    skipped: Vec<Skipped>,
    doubt: Doubt,
}

/// Baca semua berkasnya ke berkas sementara. Tabel yang sedang dipakai belum disentuh.
fn gather(part: Part, files: &[Found], known: &[Arc<Look>], o: &Origin, stop: &AtomicBool, meter: &Meter) -> Res<Stage> {
    let mut s = Stage { part, cols: o.cols.clone(), sheet: o.sheet.clone(), marks: vec![], rows: 0, added: vec![], skipped: vec![], doubt: Doubt::default() };
    let had = |n: &str| o.marks.iter().any(|m| m.file == n && !m.skip);
    let (cols, name) = (&o.cols, o.sheet.as_deref());
    // Yang kedua menandai berkas dengan beberapa lembar.
    let read = |f: &Found| -> Res<(Vec<Leaf>, bool)> {
        let all = leaves(f, known, stop, meter)?;
        let many = all.len() > 1;
        let some = if o.folder { fitting(all, cols, name).map_err(Fail::new)? } else { chosen(all, cols, name).into_iter().collect() };
        if some.is_empty() { Err(Fail::new("The file is empty.")) } else { Ok((some, many)) }
    };
    let had_many = o.marks.iter().any(|m| m.several);
    let mut first = true;
    let mut odd: Vec<Odd> = vec![];
    duck::build(&s.part.0, |c| {
        // Satu transaksi untuk semuanya jauh lebih cepat daripada satu per berkas.
        c.execute_batch("BEGIN")?;
        let mut pile = Pile::new(c, "t");
        each(files, stop, read, |f, got| {
            let (sheets, many) = match got {
                Ok(x) => x,
                Err(e) if !o.folder => return Err(e),
                Err(e) => {
                    let why = Skipped { file: f.name.clone(), why: e.to_string() };
                    if had(&f.name) { s.doubt.lost.push(why) } else { s.skipped.push(why) }
                    s.marks.push(Mark { skip: true, ..f.mark(0) });
                    return Ok(());
                }
            };
            let (mut n, several) = (0, sheets.len() > 1);
            for x in sheets {
                if !o.folder {
                    // Berkas dengan satu lembar saja boleh berganti nama lembar. Kolomnya tetap diperiksa di bawah.
                    if (many || had_many) && let Some(old) = name.filter(|n| !same(n, x.name())) {
                        s.doubt.sheet = Some((old.into(), x.name().into()));
                    }
                    s.sheet = Some(x.name().into());
                    let gone: Vec<String> = missing(x.head(), cols).into_iter().map(String::from).collect();
                    for w in s.cols.iter_mut().filter(|w| !w.file) {
                        let now = gone.contains(&w.from);
                        if now && !w.lost {
                            s.doubt.missing.push(w.from.clone());
                        }
                        w.lost = now;
                    }
                    if !cols.iter().any(|w| !w.file && w.kind != Kind::Skip && place(x.head(), &w.from).is_some()) {
                        return Err(Fail::new(format!("\"{}\" has none of the columns of this table, so nothing was changed. To replace the table anyway, upload the file and save it as a new table.", f.name)));
                    }
                    // Kolom yang baru ada di berkasnya ikut dimasukkan.
                    let fresh: Vec<usize> = (0..x.head().len()).filter(|i| !cols.iter().any(|w| same(&w.from, &x.head()[*i]))).collect();
                    let mut used: HashSet<String> = cols.iter().map(|w| w.name.to_lowercase()).collect();
                    for i in fresh {
                        let p = x.tally(i).plan(&x.head()[i]);
                        s.added.push(p.name.clone());
                        s.cols.push(Want { from: x.head()[i].clone(), name: unique(&mut used, &p.name), kind: p.kind, file: false, lost: false });
                    }
                }
                let label = if several { format!("{}, {}", f.name, x.name()) } else { f.name.clone() };
                let (rows, bad) = match x {
                    Leaf::Held(x) => pour_sheet(x, &s.cols, &label, &mut pile, stop)?,
                    Leaf::Long(l) => l.pour(&s.cols, &label, &mut pile, stop, meter)?,
                };
                for b in bad {
                    match odd.iter_mut().find(|o| o.name == b.name) {
                        Some(o) => o.count += b.count,
                        None => odd.push(b),
                    }
                }
                n += rows;
                first = false;
            }
            s.rows += n;
            s.marks.push(Mark { several: many && !o.folder, ..f.mark(n) });
            Ok(())
        })?;
        Ok(c.execute_batch("COMMIT")?)
    })?;
    s.doubt.misfit = odd;
    s.doubt.gone = o.marks.iter().filter(|m| o.folder && !m.skip && !files.iter().any(|f| f.name == m.file)).map(|m| m.file.clone()).collect();
    if first {
        return Err(match s.doubt.lost.first().or(s.skipped.first()) {
            Some(x) => Fail::with("None of the files in this folder match this table.", format!("{}: {}", x.file, x.why)),
            None => Fail::new("This folder has no Excel or CSV files."),
        });
    }
    Ok(s)
}

/// Satu tabel yang isinya siap dipindahkan.
struct Move {
    part: Part,
    o: Origin,
    mode: Mode,
}

/// Pindahkan semua isi barunya sekaligus, lalu catat lewat `note` sebelum disahkan. Kalau satu saja gagal, tidak ada tabel yang berubah.
fn put(path: &Path, all: &[Move], mut note: impl FnMut(&Origin, &str) -> Res<()>) -> Res<Vec<String>> {
    let parts: Vec<&Path> = all.iter().map(|m| m.part.0.as_path()).collect();
    duck::write_from_all(path, &parts, |c| {
        let mut names = vec![];
        for (n, Move { o, mode, .. }) in all.iter().enumerate() {
            let new = *mode == Mode::New;
            let (base, mut name, mut i) = (if new { import::slug(&o.name) } else { o.name.clone() }, String::new(), 1);
            while name.is_empty() || (new && c.query_row("SELECT COUNT(*) > 0 FROM information_schema.tables WHERE table_catalog = current_database() AND lower(table_name) = lower(?)", [&name], |r| r.get::<_, bool>(0))?) {
                name = if i == 1 { base.clone() } else { format!("{base}_{i}") };
                i += 1;
            }
            let t = crate::query::sql::Dialect::Duckdb.ident(&name);
            if *mode == Mode::Append {
                import::extend(c, &name, &duck::part_name(n))?;
            } else {
                c.execute_batch(&format!("DROP TABLE IF EXISTS main.{t}; CREATE TABLE main.{t} AS SELECT * FROM {}.t", duck::part_name(n)))?;
            }
            note(o, &name)?;
            names.push(name);
        }
        Ok(names)
    })
}

// Folder yang baru dipilih

/// Sekumpulan lembar dengan susunan kolom yang sama, calon satu tabel.
#[derive(Clone, Debug)]
pub struct Group {
    pub name: String,
    pub sheet: Option<String>,
    pub head: Vec<String>,
    pub cols: Vec<ColPlan>,
    pub rows: usize,
    pub files: usize,
}

pub struct Folder {
    pub path: PathBuf,
    pub deep: bool,
    pub files: Vec<Found>,
    /// Berkas di subfolder yang tidak ikut.
    pub below: usize,
    pub groups: Vec<Group>,
    pub skipped: Vec<Skipped>,
    /// Lembar yang tidak ikut, dari berkas yang lembar lainnya ikut.
    pub aside: Vec<Skipped>,
    /// Berkas besar yang sudah dilihat, supaya waktu disimpan cukup dibaca sekali lagi.
    looks: Vec<Arc<Look>>,
}

/// Ringkasan satu lembar, tanpa isinya.
struct Peek {
    file: usize,
    sheet: String,
    head: Vec<String>,
    rows: usize,
    tally: Vec<Tally>,
}

/// Baca semua berkas di folder ini dan kelompokkan menurut susunan kolomnya. Isinya tidak disimpan di memori.
pub fn survey(path: &Path, deep: bool, stop: &AtomicBool, meter: &Meter) -> Res<Folder> {
    let files = list(path, deep)?;
    let below = if deep { 0 } else { walk(path, true).map_or(0, |all| all.len().saturating_sub(files.len())) };
    if files.is_empty() && below == 0 {
        return Err(Fail::new("This folder has no Excel or CSV files."));
    }
    let mut peeks: Vec<Peek> = vec![];
    let (mut skipped, mut looks) = (vec![], vec![]);
    let mut at = 0;
    let read = |f: &Found| {
        let sum = |x: Leaf| match x {
            Leaf::Held(s) => (import::tally(&s), s.len(), s.name, s.head, None),
            Leaf::Long(l) => (l.tally.clone(), l.rows, l.name.clone(), l.head.clone(), Some(l)),
        };
        Ok(leaves(f, &[], stop, meter)?.into_iter().map(sum).collect::<Vec<_>>())
    };
    each(&files, stop, read, |f, got| {
        match got {
            Ok(x) => peeks.extend(x.into_iter().map(|(tally, rows, sheet, head, look)| {
                looks.extend(look);
                Peek { file: at, sheet, head, rows, tally }
            })),
            Err(e) => skipped.push(Skipped { file: f.name.clone(), why: e.to_string() }),
        }
        at += 1;
        Ok(())
    })?;
    let folder = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
    let set = |head: &[String]| head.iter().map(|h| h.trim().to_lowercase()).collect::<HashSet<_>>();
    // Susunan yang dipakai berkas terbanyak didahulukan.
    let mut shapes: Vec<(HashSet<String>, HashSet<usize>, usize)> = vec![];
    for (i, p) in peeks.iter().enumerate() {
        let k = set(&p.head);
        match shapes.iter_mut().find(|s| s.0 == k) {
            Some(s) => { s.1.insert(p.file); }
            None => shapes.push((k, HashSet::from([p.file]), i)),
        }
    }
    shapes.sort_by_key(|s| (std::cmp::Reverse(s.1.len()), s.2));
    let mut main: Vec<(HashSet<String>, usize)> = vec![];
    for (k, f, first) in &shapes {
        // Berkas dengan kolom tambahan tetap ikut. Kolom tambahannya saja yang tidak dipakai.
        if main.iter().any(|m| k.is_superset(&m.0)) {
            continue;
        }
        if main.is_empty() || f.len() > 1 {
            main.push((k.clone(), *first));
        }
    }
    let mut groups = vec![];
    let mut used = HashSet::new();
    let mut taken_in: HashSet<*const Peek> = HashSet::new();
    for (k, first) in &main {
        let head = &peeks[*first].head;
        // Lembar masuk ke susunan pertama yang cocok saja.
        let mine: Vec<&Peek> = peeks.iter().filter(|p| main.iter().find(|m| set(&p.head).is_superset(&m.0)).is_some_and(|m| m.0 == *k)).collect();
        let mut names: HashMap<String, usize> = HashMap::new();
        mine.iter().for_each(|p| *names.entry(p.sheet.to_lowercase()).or_default() += 1);
        let top = names.into_iter().filter(|n| n.1 > 1).max_by_key(|n| (n.1, std::cmp::Reverse(n.0.clone()))).map(|n| n.0);
        let named = |f: usize| mine.iter().any(|p| p.file == f && top.as_ref().is_some_and(|t| p.sheet.to_lowercase() == *t));
        let take: Vec<&&Peek> = mine.iter().filter(|p| !named(p.file) || top.as_ref().is_some_and(|t| p.sheet.to_lowercase() == *t)).collect();
        let mut sum: Vec<Option<Tally>> = vec![None; head.len()];
        let mut in_it = HashSet::new();
        for p in &take {
            in_it.insert(p.file);
            taken_in.insert(std::ptr::from_ref::<Peek>(p));
            for (t, h) in sum.iter_mut().zip(head) {
                let Some(x) = place(&p.head, h).map(|i| p.tally[i].clone()) else { continue };
                match t {
                    Some(t) => t.add(x),
                    None => *t = Some(x),
                }
            }
        }
        used.extend(in_it.iter().copied());
        let mut cols: Vec<ColPlan> = sum.into_iter().zip(head).map(|(t, h)| t.unwrap_or_else(|| Tally::of([].into_iter())).plan(h)).collect();
        // Nama berkas ikut dicatat, karena sering menjadi satu-satunya penanda bulan atau cabangnya.
        let mut taken: HashSet<String> = head.iter().map(|h| h.to_lowercase()).collect();
        // Sebaris dengan contoh kolom lainnya, yang diambil dari baris-baris pertama.
        let samples = take.iter().flat_map(|p| std::iter::repeat_n(files[p.file].name.clone(), p.rows.min(3))).take(3).collect();
        cols.push(ColPlan { name: unique(&mut taken, "File"), kind: Kind::Text, options: vec![Kind::Text, Kind::Skip], samples, blanks: 0, note: None });
        let sheet = top.as_ref().and_then(|t| take.iter().find(|p| p.sheet.to_lowercase() == *t)).map(|p| p.sheet.clone());
        groups.push(Group { name: if main.len() > 1 { sheet.clone().unwrap_or_else(|| folder.clone()) } else { folder.clone() }, sheet, head: head.clone(), rows: take.iter().map(|p| p.rows).sum(), files: in_it.len(), cols });
    }
    // Alasannya dilihat dari kelompok yang paling mirip.
    let why = |sheets: &[&Peek]| {
        let near = groups.iter().flat_map(|g| sheets.iter().map(move |p| (g.head.len(), g.head.iter().filter(|h| place(&p.head, h).is_none()).map(String::as_str).collect::<Vec<_>>())));
        match near.min_by_key(|(all, lack)| (lack.len() == *all, lack.len())) {
            Some((_, lack)) if lack.is_empty() => "Another sheet of this file is used.".into(),
            Some((all, lack)) if lack.len() < all => without(&lack),
            _ => "Its columns are completely different.".to_string(),
        }
    };
    let mut aside = vec![];
    for p in peeks.iter().filter(|p| p.rows > 0 && used.contains(&p.file) && !taken_in.contains(&std::ptr::from_ref(*p))) {
        aside.push(Skipped { file: format!("{}, {}", files[p.file].name, p.sheet), why: why(&[p]) });
    }
    for (i, f) in files.iter().enumerate().filter(|(i, _)| !used.contains(i)) {
        let mine: Vec<&Peek> = peeks.iter().filter(|p| p.file == i).collect();
        if !mine.is_empty() {
            skipped.push(Skipped { file: f.name.clone(), why: why(&mine) });
        }
    }
    skipped.sort_by_cached_key(|s| order(&s.file));
    Ok(Folder { path: path.into(), deep, files, below, groups, skipped, aside, looks })
}

// Keadaan berkasnya sekarang

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Same,
    Changed,
    Gone,
}

/// Bandingkan berkasnya dengan keadaan waktu terakhir dibaca, tanpa membuka isinya.
fn state(o: &Origin) -> Option<State> {
    let path = Path::new(o.path.as_ref()?);
    let now = if o.folder { list(path, o.deep).unwrap_or_default() } else { Found::at(path).ok().into_iter().collect() };
    if !path.exists() {
        return Some(State::Gone);
    }
    let same = |f: &Found, m: &Mark| f.size == m.size && f.time == m.time && (!o.folder || f.name == m.file);
    Some(if now.len() == o.marks.len() && now.iter().all(|f| o.marks.iter().any(|m| same(f, m))) { State::Same } else { State::Changed })
}

/// Tabel yang sedang dibaca ulang, dan hasil pemeriksaan berkasnya yang terakhir.
#[derive(Default)]
pub struct Watch {
    busy: Mutex<HashMap<String, Arc<AtomicBool>>>,
    states: Mutex<HashMap<String, State>>,
    looking: Arc<AtomicBool>,
    /// Lokasi yang baru dipilih, selama isinya masih menunggu disetujui.
    pub picked: Mutex<HashMap<String, PathBuf>>,
    /// Seberapa jauh berkas besar yang sedang ditunggu di dialog unggah sudah dibaca.
    pub meter: Arc<Meter>,
    /// Jendela pilih berkas hanya dibuka satu.
    asking: Arc<tokio::sync::Mutex<()>>,
}

/// Jawaban dari jendela pilih berkas.
pub enum Asked {
    At(PathBuf),
    Cancelled,
    /// Komputer ini tidak punya jendela seperti itu.
    Unable(String),
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Tanda sedang dibaca, dilepas dengan cara apa pun pembacaannya berakhir.
struct Turn(Arc<App>, String);
impl Drop for Turn {
    fn drop(&mut self) {
        lock(&self.0.watch.busy).remove(&self.1);
    }
}

/// Hasil memperbarui satu tabel.
pub enum Done {
    Fresh { rows: i64, files: usize, added: Vec<String>, skipped: Vec<Skipped> },
    /// Berkasnya belum berubah sejak terakhir dibaca.
    Same,
    /// Ada yang perlu disetujui dulu. Belum ada yang berubah.
    Ask(Doubt, Vec<String>),
}

impl App {
    /// Buka jendela pilih berkas atau folder milik sistem, lalu tunggu jawabannya.
    pub async fn ask_path(&self, what: What, start: Option<PathBuf>) -> Res<Asked> {
        let turn = self.watch.asking.clone().try_lock_owned().map_err(|_| Fail::new("The window for choosing a file is already open. It may be behind this one."))?;
        let (tell, wait) = tokio::sync::oneshot::channel();
        // Utas biasa, supaya Tilik tetap bisa ditutup selama jendelanya belum dijawab.
        std::thread::spawn(move || {
            let out = pick::choose(what, start.as_deref());
            drop(turn);
            let _ = tell.send(out);
        });
        Ok(match wait.await.map_err(|e| Fail::with("The window for choosing a file stopped unexpectedly.", e))? {
            Ok(Some(p)) => Asked::At(p),
            Ok(None) => Asked::Cancelled,
            Err(e) => Asked::Unable(e),
        })
    }

    /// Tabel unggahan dengan nomor ini, asal bukan salinan pertanyaan.
    pub fn file_table(&self, id: i64) -> Res<Arc<Table>> {
        let meta = self.store.meta();
        let t = meta.tables.get(&id).filter(|t| Some(t.db_id) == self.files()).cloned().ok_or_else(|| Fail::not_found("The table"))?;
        if self.store.copies()?.iter().any(|c| c.name.as_ref() == Some(&t.name)) {
            return Err(Fail::new("This table is a copy of a peek, not a file."));
        }
        Ok(t)
    }

    /// Asal tabel ini. Kalau belum tercatat, karena diunggah sebelum Tilik mengingatnya, disusun dari kolomnya yang sekarang.
    pub fn origin_of(&self, t: &Table) -> Res<Origin> {
        if let Some(o) = self.store.origin(&t.name)? {
            return Ok(o);
        }
        let kind = |ty: Ty| match ty {
            Ty::Int | Ty::Float => Kind::Number,
            Ty::Date | Ty::Datetime => Kind::Date,
            Ty::Bool => Kind::Bool,
            _ => Kind::Text,
        };
        let cols = t.fields.iter().map(|f| Want { from: f.name.clone(), name: f.name.clone(), kind: kind(f.ty), file: false, lost: false }).collect();
        Ok(Origin { name: t.name.clone(), cols, ..Default::default() })
    }

    /// Asal semua tabel unggahan, untuk ditampilkan. Berkasnya diperiksa sebentar, tapi tidak ditunggu kalau lambat.
    pub async fn origins_view(self: &Arc<App>) -> Res<Vec<Value>> {
        let all = self.store.origins()?;
        if !self.watch.looking.swap(true, Ordering::Relaxed) {
            let (app, list, looking) = (self.clone(), all.clone(), self.watch.looking.clone());
            // Folder jaringan yang terputus bisa lama menjawab. Selama itu tidak ada pemeriksaan kedua.
            let look = tokio::task::spawn_blocking(move || {
                let now = list.iter().filter_map(|o| Some((o.name.clone(), state(o)?))).collect();
                *lock(&app.watch.states) = now;
                looking.store(false, Ordering::Relaxed);
            });
            let _ = tokio::time::timeout(Duration::from_millis(800), look).await;
        }
        let (meta, files) = (self.store.meta(), self.files());
        let (states, busy) = (lock(&self.watch.states).clone(), lock(&self.watch.busy).keys().cloned().collect::<HashSet<_>>());
        Ok(all
            .iter()
            .filter_map(|o| {
                let t = meta.tables.values().find(|t| Some(t.db_id) == files && t.name.eq_ignore_ascii_case(&o.name))?;
                Some(json!({
                    "table": t.id, "name": t.label, "file": o.file, "folder": o.folder, "deep": o.deep, "path": o.path, "sheet": o.sheet, "files": o.marks.iter().filter(|m| !m.skip).count(),
                    "many": o.many, "at": o.at, "error": o.error, "tried": o.tried, "busy": busy.contains(&o.name), "state": states.get(&o.name),
                }))
            })
            .collect())
    }

    /// Hentikan pembacaan yang sedang berjalan. Isi tabelnya yang lama tetap dipakai.
    pub fn stop_file(&self, name: &str) {
        if let Some(s) = lock(&self.watch.busy).get(name) {
            s.store(true, Ordering::Relaxed);
        }
    }

    /// Baca ulang asal tabel ini. `path` lokasi baru yang dipilih, kalau ada. `sure` berarti hal yang meragukan sudah disetujui.
    pub async fn refresh_file(self: &Arc<App>, t: &Table, path: Option<PathBuf>, sure: bool, lazy: bool) -> Res<Done> {
        let mut o = self.origin_of(t)?;
        if o.many {
            return Err(Fail::new("This table combines several uploads, so it can't be updated from one file. To combine files and keep them updated, put them in one folder and import that folder."));
        }
        let moved = path.is_some();
        if let Some(p) = path {
            o.file = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            // Berkas pengganti belum tentu berisi daftar berkas yang sama, jadi catatan lamanya tidak dibandingkan.
            if o.path.as_deref() != p.to_str() {
                o.marks = vec![];
            }
            o.path = Some(p.to_string_lossy().into_owned());
        }
        let Some(path) = o.path.clone().map(PathBuf::from) else { return Err(Fail::new("Tilik doesn't know where this file is yet.")) };
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut busy = lock(&self.watch.busy);
            if busy.contains_key(&t.name) {
                return Err(Fail::new("This table is already being updated."));
            }
            busy.insert(t.name.clone(), stop.clone());
        }
        let turn = Turn(self.clone(), t.name.clone());
        let table = t.name.clone();
        // Berjalan sendiri, supaya tetap selesai walau halamannya ditutup.
        let work = tokio::spawn(async move {
            let app = &turn.0;
            let out = app.reread(o, path, sure, lazy, stop).await;
            // Berkas pengganti yang salah pilih bukan masalah di berkas lamanya.
            if let Err(e) = &out
                && !moved
                && e.message != STOPPED
            {
                let _ = app.store.origin_failed(&table, &e.to_string());
            }
            out
        });
        work.await.map_err(|e| Fail::with("Reading stopped unexpectedly.", e))?
    }

    async fn reread(self: &Arc<App>, mut o: Origin, path: PathBuf, sure: bool, lazy: bool, stop: Arc<AtomicBool>) -> Res<Done> {
        let gone = |e| Fail::with("Reading stopped unexpectedly.", e);
        // Umurnya dihitung sejak berkasnya mulai dibaca, bukan sejak selesai.
        let at = Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let part = self.file_part();
        let was = o.clone();
        let made = tokio::task::spawn_blocking(move || {
            if lazy && was.error.is_none() && state(&was) == Some(State::Same) {
                return Ok(None);
            }
            let files = if was.folder { list(&path, was.deep)? } else { vec![Found::at(&path)?] };
            let out = gather(part, &files, &[], &was, &stop, &Meter::default()).map(Some);
            crate::desk::release_memory();
            out
        })
        .await
        .map_err(gone)??;
        let Some(s) = made else {
            self.store.origin_set(&Origin { at: Some(at), ..o })?;
            return Ok(Done::Same);
        };
        if s.doubt.any() && !sure {
            return Ok(Done::Ask(s.doubt, s.added));
        }
        (o.at, o.error, o.cols, o.marks, o.sheet) = (Some(at), None, s.cols, s.marks, s.sheet);
        let (rows, files) = (s.rows, o.marks.iter().filter(|m| !m.skip).count());
        self.settle_files(vec![Move { part: s.part, o, mode: Mode::Replace }]).await?;
        Ok(Done::Fresh { rows, files, added: s.added, skipped: s.skipped })
    }

    /// Berkas sementara baru untuk satu pembacaan.
    pub fn file_part(&self) -> Part {
        static TURN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Part(self.dir.join(format!("copy-file-{}-{}.part", std::process::id(), TURN.fetch_add(1, Ordering::Relaxed))))
    }

    /// Jadikan isi berkas-berkas sementara tabel di "My files" beserta asalnya. Hasilnya nama tabel-tabelnya.
    async fn settle_files(self: &Arc<App>, all: Vec<Move>) -> Res<Vec<String>> {
        let _turn = self.uploads.lock().await;
        let source = self.uploads_source()?;
        // Selama berkasnya dibaca, tabelnya bisa saja sudah dihapus.
        let meta = self.store.meta();
        if all.iter().any(|m| m.mode != Mode::New && !meta.tables.values().any(|t| t.db_id == source && t.name == m.o.name)) {
            return Err(Fail::new("This table was deleted while its file was being read."));
        }
        let (app, path) = (self.clone(), self.uploads_path());
        let names = tokio::task::spawn_blocking(move || {
            let mut old: Vec<(String, Option<Origin>)> = vec![];
            let made = put(&path, &all, |o, n| {
                old.push((n.to_string(), app.store.origin(n)?));
                app.store.origin_set(&Origin { name: n.into(), ..o.clone() })
            });
            // Kalau tabelnya batal berganti, catatan lamanya dikembalikan.
            if made.is_err() {
                for (n, was) in old.into_iter().rev() {
                    let _ = was.map_or_else(|| app.store.origin_off(&n), |w| app.store.origin_set(&w));
                }
            }
            made
        })
        .await
        .map_err(|e| Fail::with("The table could not be saved.", e))??;
        self.forget_results(Some(source)).await;
        // Mulai di sini datanya sudah berganti, jadi yang gagal bukan lagi pembacaan berkasnya.
        let (_, e) = self.engine(source)?;
        for name in &names {
            if let Err(e) = sync::touch(&self.store, e.clone(), source, Some(name), self.tz()).await {
                eprintln!("  The table \"{name}\" could not be read yet: {e}");
                self.sync_later(source);
            }
        }
        Ok(names)
    }

    /// Gabungkan berkas di folder yang baru dipilih. Setiap kelompok menjadi satu tabel, dan `into` tabel lama yang isinya diganti.
    /// Semuanya tersimpan sekaligus, atau tidak ada yang berubah sama sekali.
    pub async fn keep_folder(self: &Arc<App>, f: Arc<Folder>, jobs: Vec<Join>, stop: Arc<AtomicBool>) -> Res<(Vec<String>, Vec<Skipped>)> {
        let mut todo = vec![];
        for j in jobs {
            let g = f.groups.get(j.group).ok_or_else(|| Fail::not_found("The sheet"))?;
            if j.cols.len() != g.head.len() + 1 {
                return Err(Fail::new("The column choices don't match the files. Choose the folder again."));
            }
            let o = Origin {
                name: j.into.clone().unwrap_or(j.name),
                path: Some(f.path.to_string_lossy().into_owned()),
                folder: true,
                deep: f.deep,
                file: f.name(),
                sheet: g.sheet.clone(),
                cols: wants(&g.head, &j.cols),
                ..Default::default()
            };
            todo.push((self.file_part(), o, if j.into.is_none() { Mode::New } else { Mode::Replace }));
        }
        let meter = self.watch.meter.clone();
        let made = tokio::task::spawn_blocking(move || {
            let out = todo
                .into_iter()
                .map(|(part, mut o, mode)| {
                    o.at = Some(Utc::now().format("%Y-%m-%d %H:%M:%S").to_string());
                    let s = gather(part, &f.files, &f.looks, &o, &stop, &meter)?;
                    o.marks = s.marks;
                    Ok((Move { part: s.part, o, mode }, s.skipped))
                })
                .collect::<Res<Vec<_>>>();
            crate::desk::release_memory();
            out
        })
        .await
        .map_err(|e| Fail::with("The import stopped unexpectedly.", e))??;
        let (moves, mut skips): (Vec<Move>, Vec<Vec<Skipped>>) = made.into_iter().unzip();
        let skipped = if skips.len() == 1 { skips.remove(0) } else { vec![] };
        let names = self.settle_files(moves).await?;
        Ok((names, skipped))
    }

    /// Simpan satu berkas besar yang sudah diperiksa. `o` catatan asalnya, dengan `name` nama tabelnya.
    pub async fn keep_long(self: &Arc<App>, look: Arc<Look>, o: Origin, cols: &[ColPick], mode: Mode, stop: Arc<AtomicBool>) -> Res<String> {
        if cols.len() != look.head.len() {
            return Err(Fail::new("The column choices don't match the file. Upload it again."));
        }
        let (part, meter) = (self.file_part(), self.watch.meter.clone());
        let read = Origin { sheet: Some(look.name.clone()), cols: wants(&look.head, cols), ..Default::default() };
        let s = tokio::task::spawn_blocking(move || {
            // Kolomnya diperiksa dari isi yang tadi, jadi isinya harus masih sama.
            let now = Found::at(&look.found.path)?;
            if !look.fits(&now) {
                return Err(Fail::new("This file changed while you were checking it. Choose it again."));
            }
            let out = gather(part, &[look.found.clone()], &[look], &read, &stop, &meter);
            crate::desk::release_memory();
            out
        })
        .await
        .map_err(|e| Fail::with("The import stopped unexpectedly.", e))??;
        let o = match mode {
            // Isi yang ditambahkan ke isi lama tidak lagi bisa dibaca ulang dari satu berkas.
            Mode::Append => Origin { name: o.name.clone(), many: true, file: o.file, at: o.at, ..self.store.origin(&o.name)?.unwrap_or_default() },
            _ => Origin { sheet: s.sheet, cols: s.cols, marks: if o.path.is_some() { s.marks } else { vec![] }, ..o },
        };
        Ok(self.settle_files(vec![Move { part: s.part, o, mode }]).await?.remove(0))
    }
}

/// Satu kelompok berkas yang akan disimpan. `group` nomornya di `Folder::groups`.
pub struct Join {
    pub group: usize,
    pub cols: Vec<ColPick>,
    pub name: String,
    pub into: Option<String>,
}

impl Folder {
    pub fn name(&self) -> String {
        self.path.file_name().unwrap_or(self.path.as_os_str()).to_string_lossy().into_owned()
    }
}

/// Catat pilihan kolom beserta judul aslinya. Kolom ke-n+1, kalau ada, berisi nama berkas.
pub fn wants(head: &[String], picks: &[ColPick]) -> Vec<Want> {
    let names = import::names(picks);
    picks.iter().zip(names).enumerate().map(|(i, (p, n))| Want { from: head.get(i).cloned().unwrap_or_default(), name: n.unwrap_or_else(|| p.name.clone()), kind: p.kind, file: i >= head.len(), lost: false }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Extra;
    use crate::import::Job;
    use crate::last::Last;
    use crate::query::{Ask, Native};

    struct Place(PathBuf);
    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn place(name: &str) -> (Place, Arc<App>) {
        let dir = std::env::temp_dir().join(format!("tilik-origin-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("in")).unwrap();
        (Place(dir.clone()), Arc::new(App::new(Store::memory().unwrap(), Last::none(), dir)))
    }
    impl Place {
        fn put(&self, name: &str, text: impl AsRef<[u8]>) -> PathBuf {
            let p = self.0.join("in").join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
            // Waktu ubahnya dibuat selalu berbeda, karena jam sebagian sistem berkas tidak teliti.
            static TICK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1_700_000_000);
            let t = std::time::UNIX_EPOCH + Duration::from_secs(TICK.fetch_add(7, Ordering::Relaxed));
            std::fs::File::options().write(true).open(&p).unwrap().set_modified(t).unwrap();
            p
        }
    }
    fn book(sheets: &[(&str, &[&[&str]])]) -> Vec<u8> {
        let mut b = rust_xlsxwriter::Workbook::new();
        for (name, rows) in sheets {
            let s = b.add_worksheet().set_name(*name).unwrap();
            for (r, row) in rows.iter().enumerate() {
                for (c, v) in row.iter().enumerate() {
                    match v.parse::<f64>() {
                        Ok(n) => s.write_number(r as u32, c as u16, n).unwrap(),
                        Err(_) => s.write_string(r as u32, c as u16, *v).unwrap(),
                    };
                }
            }
        }
        b.save_to_buffer().unwrap()
    }

    /// Simpan lembar pertama berkas ini sebagai tabel, seperti yang dilakukan halaman unggah.
    async fn keep(app: &Arc<App>, path: &Path, edit: impl Fn(&mut Vec<ColPick>)) -> Arc<Table> {
        let source = app.uploads_source().unwrap();
        let (found, sheet) = (Found::at(path).unwrap(), import::read_path(path).unwrap().remove(0));
        let mut cols: Vec<ColPick> = import::plan(&sheet).into_iter().map(|c| ColPick { name: c.name, kind: c.kind }).collect();
        edit(&mut cols);
        let o = Origin { path: Some(path.to_string_lossy().into_owned()), file: found.name.clone(), sheet: Some(sheet.name.clone()), cols: wants(&sheet.head, &cols), marks: vec![found.mark(0)], at: Some("2026-01-01 00:00:00".into()), ..Default::default() };
        let names = import::store(&app.uploads_path(), &[Job { sheet: &sheet, cols: &cols, want: "target".into(), mode: Mode::New }], |n| app.store.origin_set(&Origin { name: n[0].clone(), ..o })).unwrap();
        app.sync(source).await.unwrap();
        table(app, &names[0])
    }
    fn table(app: &App, name: &str) -> Arc<Table> {
        app.store.meta().tables.values().find(|t| t.name == name).cloned().unwrap()
    }
    async fn rows(app: &App, sql: &str) -> Value {
        json!(app.run(&Ask::Native(Native { db: app.files().unwrap(), sql: sql.into(), vars: Default::default() }), &Extra::default()).await.unwrap().rows.rows)
    }
    fn ask(d: Done) -> (Doubt, Vec<String>) {
        match d {
            Done::Ask(d, a) => (d, a),
            Done::Same => panic!("nothing was read"),
            Done::Fresh { .. } => panic!("the table was changed without asking"),
        }
    }
    fn fresh(d: Done) -> (i64, usize, Vec<String>, Vec<String>) {
        match d {
            Done::Fresh { rows, files, added, skipped } => (rows, files, added, skipped.into_iter().map(|s| format!("{}: {}", s.file, s.why)).collect()),
            Done::Same => panic!("nothing was read"),
            Done::Ask(d, _) => panic!("asked about {d:?}"),
        }
    }

    #[test]
    fn stopping_works_even_during_the_only_file() {
        let (p, _app) = place("stop");
        let one = [Found::at(&p.put("a.csv", "a\n1\n")).unwrap()];
        let stop = AtomicBool::new(false);
        let r = each(&one, &stop, |_| { stop.store(true, Ordering::Relaxed); Ok(()) }, |_, _| panic!("used after it was stopped"));
        assert_eq!(r.unwrap_err().message, STOPPED);
        // Dihentikan waktu isinya sedang ditulis.
        stop.store(false, Ordering::Relaxed);
        let r = each(&one, &stop, |_| Ok(()), |_, _| { stop.store(true, Ordering::Relaxed); Ok(()) });
        assert_eq!(r.unwrap_err().message, STOPPED);
    }

    #[tokio::test]
    async fn a_file_is_read_again_with_the_choices_made_at_first() {
        let (at, app) = place("file");
        let p = at.put("Target.csv", "Kota;Target;Kode;Catatan\nMedan;1.500;007;a\nBandung;2.000;008;b\n");
        let t = keep(&app, &p, |c| {
            c[0].name = "city".into();
            c[3].kind = Kind::Skip;
        })
        .await;
        assert_eq!(rows(&app, "SELECT city, \"Target\", \"Kode\" FROM target ORDER BY 1").await, json!([["Bandung", 2000, "008"], ["Medan", 1500, "007"]]));

        // Belum berubah: pembaruan massal melewatinya, yang diminta langsung tetap membaca.
        assert!(matches!(app.refresh_file(&t, None, false, true).await.unwrap(), Done::Same));
        assert_eq!(fresh(app.refresh_file(&t, None, false, false).await.unwrap()).0, 2);

        // Urutan kolom berubah, penulisan angkanya berganti, dan ada kolom baru.
        at.put("Target.csv", "Wilayah,kode,TARGET,Kota,Catatan\nBarat,009,\"1,500.5\",Medan,a\nTimur,010,\"2,000\",Ambon,b\nTimur,011,3,Sorong,c\n");
        assert_eq!(app.origins_view().await.unwrap()[0]["state"], json!("changed"));
        assert_eq!(fresh(app.refresh_file(&t, None, false, true).await.unwrap()), (3, 1, vec!["Wilayah".to_string()], vec![]));
        assert_eq!(rows(&app, "SELECT city, \"Target\", \"Kode\", \"Wilayah\" FROM target ORDER BY 1").await, json!([["Ambon", 2000.0, "010", "Timur"], ["Medan", 1500.5, "009", "Barat"], ["Sorong", 3.0, "011", "Timur"]]));
        // Nomor tabelnya tetap, jadi pertanyaan yang memakainya tidak rusak.
        assert_eq!(table(&app, "target").id, t.id);
        assert_eq!(app.origins_view().await.unwrap()[0]["state"], json!("same"));
    }

    #[tokio::test]
    async fn another_sheet_is_never_used_silently() {
        let (at, app) = place("sheet");
        let p = at.put("buku.xlsx", book(&[("Jan", &[&["Kota", "Jumlah"], &["Medan", "1"]]), ("Feb", &[&["Kota", "Jumlah"], &["Ambon", "2"]])]));
        let t = keep(&app, &p, |_| {}).await;
        fresh(app.refresh_file(&t, None, false, false).await.unwrap());
        // Lembar "Jan" dihapus, jadi sisanya cuma satu lembar yang isinya lain.
        at.put("buku.xlsx", book(&[("Feb", &[&["Kota", "Jumlah"], &["Ambon", "2"]])]));
        assert_eq!(ask(app.refresh_file(&t, None, false, false).await.unwrap()).0.sheet, Some(("Jan".into(), "Feb".into())));
        assert_eq!(rows(&app, "SELECT * FROM target").await, json!([["Medan", 1]]));
        fresh(app.refresh_file(&t, None, true, false).await.unwrap());
        // Satu-satunya lembar boleh berganti nama, seperti ekspor yang memakai tanggal sebagai nama lembarnya.
        at.put("buku.xlsx", book(&[("Mar", &[&["Kota", "Jumlah"], &["Palu", "3"]])]));
        fresh(app.refresh_file(&t, None, false, false).await.unwrap());
        assert_eq!(rows(&app, "SELECT * FROM target").await, json!([["Palu", 3]]));
    }

    #[tokio::test]
    async fn several_tables_are_saved_together_or_not_at_all() {
        let (at, app) = place("together");
        let t = keep(&app, &at.put("Target.csv", "Kota,Target\nMedan,1\n"), |_| {}).await;
        let before = app.store.origin("target").unwrap().unwrap();
        let part = |sql: &str| {
            let p = app.file_part();
            duck::build(&p.0, |c| Ok(c.execute_batch(sql)?)).unwrap();
            p
        };
        let to = |name: &str, new: bool, part: Part| Move { part, o: Origin { name: name.into(), file: "lain".into(), ..Default::default() }, mode: if new { Mode::New } else { Mode::Replace } };
        let good = "CREATE TABLE t AS SELECT 9 AS a";
        assert!(app.settle_files(vec![to("target", false, part(good)), to("Baru", true, part(good)), to("Gagal", true, part("CREATE TABLE salah(a INT)"))]).await.is_err());
        assert_eq!(rows(&app, "SELECT * FROM target").await, json!([["Medan", 1]]));
        assert_eq!((app.store.origins().unwrap().len(), app.store.origin("target").unwrap().unwrap().file), (1, before.file));
        assert_eq!(app.settle_files(vec![to("target", false, part(good)), to("Baru", true, part(good)), to("Baru", true, part(good))]).await.unwrap(), ["target", "baru", "baru_2"]);
        assert_eq!((rows(&app, "SELECT * FROM target").await, rows(&app, "SELECT * FROM baru_2").await, table(&app, "target").id), (json!([[9]]), json!([[9]]), t.id));
    }

    /// CSV besar tidak pernah dimuat utuh, tapi hasilnya harus sama seperti berkas kecil.
    #[tokio::test]
    async fn a_large_csv_is_saved_in_pieces() {
        let (at, app) = place("large");
        let no = || Arc::new(AtomicBool::new(false));
        let look = |p: &Path| {
            let f = Found::at(p).unwrap();
            assert!(is_long(&f.name, f.size));
            Arc::new(Look::new(&f, &no(), &Meter::default()).unwrap())
        };
        let picks = |l: &Look| -> Vec<ColPick> { l.tally.iter().zip(&l.head).map(|(t, h)| t.clone().plan(h)).map(|c| ColPick { name: c.name, kind: c.kind }).collect() };
        let text = |head: &str, n: usize, row: &dyn Fn(usize) -> String| std::iter::once(head.to_string()).chain((1..=n).map(row)).collect::<Vec<_>>().join("\n");
        let origin = |p: &Path, name: &str| Origin { name: name.into(), path: Some(p.to_string_lossy().into_owned()), file: "Jual.csv".into(), at: Some("2026-01-01 00:00:00".into()), ..Default::default() };

        // Pecahan baru muncul di baris-baris terakhir, jadi tipe kolomnya baru melebar di tengah jalan.
        let p = at.put("Jual.csv", text("No;Kota;Nilai;Tanggal;Buang", 500, &|i| format!("{i};Kota {};{};{:02}/01/2026;x", i % 7, if i > 480 { "1.000,5".into() } else { format!("{i}.000") }, i % 28 + 1)));
        let l = look(&p);
        let mut cols = picks(&l);
        (cols[1].name, cols[4].kind) = ("city".into(), Kind::Skip);
        assert_eq!(app.keep_long(l.clone(), origin(&p, "Jual"), &cols, Mode::New, no()).await.unwrap(), "jual");
        let sum = "SELECT count(*), sum(\"No\"), sum(\"Nilai\"), count(DISTINCT city), min(\"Tanggal\")::VARCHAR FROM jual";
        assert_eq!(rows(&app, sum).await, json!([[500, 125_250, 115_440_000.0 + 20_010.0, 7, "2026-01-01"]]));
        assert_eq!(rows(&app, "SELECT * FROM jual ORDER BY 1 LIMIT 1").await[0].as_array().unwrap().len(), 4);
        let t = table(&app, "jual");
        assert!(matches!(app.refresh_file(&t, None, false, true).await.unwrap(), Done::Same));

        // Isinya diperbarui: penulisan angkanya berganti, dan ada kolom baru.
        at.put("Jual.csv", text("Kota,Nilai,No,Tanggal,Buang,Baru", 300, &|i| format!("Kota {i},\"{i},000.25\",{i},2026-02-01,x,{i}")));
        assert_eq!(fresh(app.refresh_file(&t, None, false, true).await.unwrap()), (300, 1, vec!["Baru".to_string()], vec![]));
        assert_eq!(rows(&app, "SELECT count(*), sum(\"Nilai\"), sum(\"Baru\") FROM jual").await, json!([[300, 45_150_000.0 + 75.0, 45_150]]));
        // Yang tidak bisa dibaca lagi dihitung di seluruh berkas, dan ditanyakan dulu.
        at.put("Jual.csv", text("Kota,Nilai,No,Tanggal,Buang,Baru", 300, &|i| format!("Kota {i},{},{i},2026-02-01,x,{i}", if i % 100 == 0 { "kosong".into() } else { i.to_string() })));
        let odd = ask(app.refresh_file(&t, None, false, false).await.unwrap()).0.misfit;
        assert_eq!((odd.len(), odd[0].name.as_str(), odd[0].count, odd[0].example.as_str()), (1, "Nilai", 3, "kosong"));
        assert_eq!(table(&app, "jual").id, t.id);

        // Berkasnya berganti di antara diperiksa dan disimpan.
        let e = app.keep_long(l, origin(&p, "Lain"), &cols, Mode::New, no()).await.unwrap_err();
        assert!(e.message.contains("changed while"), "{}", e.message);

        // Ditambahkan ke tabel lama: yang tidak muat diperlebar, yang kosong tidak mengubah apa-apa, yang tidak ada kosong.
        let more = at.put("Tambah.csv", text("no,CITY,Nilai,Baru", 200, &|i| format!("A{i},Kota {i},,{i}.5")));
        let l = look(&more);
        assert_eq!(app.keep_long(l.clone(), origin(&more, "jual"), &picks(&l), Mode::Append, no()).await.unwrap(), "jual");
        assert_eq!(rows(&app, "SELECT count(*), count(\"Nilai\"), count(\"Tanggal\"), min(\"No\"), max(\"No\"), sum(\"Baru\") FROM jual").await, json!([[500, 300, 300, "1", "A99", 45_150.0 + 20_200.0]]));
        assert_eq!(rows(&app, "SELECT DISTINCT typeof(\"Nilai\") FROM jual").await, json!([["DOUBLE"]]));
        assert!(app.store.origin("jual").unwrap().unwrap().many);
        let wrong = at.put("Salah.csv", text("No,Asing", 600, &|i| format!("{i},{i}")));
        let l = look(&wrong);
        assert!(app.keep_long(l.clone(), origin(&wrong, "jual"), &picks(&l), Mode::Append, no()).await.unwrap_err().message.contains("\"Asing\" doesn't exist"));
        assert_eq!(rows(&app, "SELECT count(*) FROM jual").await, json!([[500]]));
        assert!(std::fs::read_dir(&at.0).unwrap().flatten().all(|f| !f.file_name().to_string_lossy().ends_with(".part")));
    }

    #[tokio::test]
    async fn a_folder_can_mix_large_and_small_files() {
        let (at, app) = place("mixed");
        let no = || AtomicBool::new(false);
        at.put("2026-01.csv", "Kota,Nilai\n".to_string() + &(1..=500).map(|i| format!("Medan,\"{i},000\"\n")).collect::<String>());
        at.put("2026-02.csv", "Nilai;Kota\n2.000;Ambon\n");
        at.put("asing.csv", "Entah\n".to_string() + &"x\n".repeat(2000));
        let f = Arc::new(survey(&at.0.join("in"), false, &no(), &Meter::default()).unwrap());
        assert_eq!((f.groups.len(), f.groups[0].rows, f.groups[0].files, f.looks.len(), f.skipped.len()), (1, 501, 2, 2, 1));
        // Koma dan titik berarti ribuan di berkas yang berbeda, jadi tiap berkas dibaca dengan caranya sendiri.
        let cols = f.groups[0].cols.iter().map(|c| ColPick { name: c.name.clone(), kind: if c.name == "Nilai" { Kind::NumberEach } else { c.kind } }).collect();
        let (names, _) = app.keep_folder(f, vec![Join { group: 0, cols, name: "Gabungan".into(), into: None }], Arc::new(no())).await.unwrap();
        let sql = format!("SELECT \"File\", count(*), sum(\"Nilai\") FROM {} GROUP BY 1 ORDER BY 1", names[0]);
        assert_eq!(rows(&app, &sql).await, json!([["2026-01.csv", 500, 125_250_000], ["2026-02.csv", 1, 2000]]));
        // Diperbarui dengan aturan yang sama.
        at.put("2026-03.csv", "Kota,Nilai\n".to_string() + &"Palu,5\n".repeat(1000));
        assert_eq!(fresh(app.refresh_file(&table(&app, &names[0]), None, false, true).await.unwrap()).0, 1501);
    }

    #[tokio::test]
    async fn sheets_that_are_not_used_are_listed() {
        let (at, _app) = place("aside");
        at.put("a.xlsx", book(&[("Data", &[&["Kota", "Jumlah"], &["Medan", "1"]]), ("Catatan", &[&["Isi"], &["x"]]), ("Kosong", &[&["Entah"]])]));
        at.put("b.xlsx", book(&[("Data", &[&["Kota", "Jumlah"], &["Ambon", "2"]]), ("Lama", &[&["Kota", "Jumlah"], &["Palu", "3"]])]));
        let f = survey(&at.0.join("in"), false, &AtomicBool::new(false), &Meter::default()).unwrap();
        assert_eq!((f.groups.len(), f.groups[0].files, f.groups[0].rows, f.skipped.len()), (1, 2, 2, 0));
        assert_eq!(f.aside.iter().map(|s| format!("{}: {}", s.file, s.why)).collect::<Vec<_>>(), ["a.xlsx, Catatan: Its columns are completely different.", "b.xlsx, Lama: Another sheet of this file is used."]);

        // Dengan dua kelompok, alasannya mengikuti kelompok yang paling mirip, bukan selalu yang pertama.
        let stock: &[&[&str]] = &[&["Barang", "Rak", "Sisa"], &["Kopi", "A", "4"]];
        at.put("c.xlsx", book(&[("Stok", stock), ("Arsip", stock), ("Sebagian", &[&["Barang", "Rak"], &["Teh", "B"]])]));
        at.put("d.xlsx", book(&[("Stok", stock)]));
        at.put("e.csv", "Barang,Sisa\nGula,2\n");
        let f = survey(&at.0.join("in"), false, &AtomicBool::new(false), &Meter::default()).unwrap();
        assert_eq!((f.groups.len(), f.skipped.len(), f.skipped[0].why.as_str()), (2, 1, "It has no column \"Rak\"."));
        assert_eq!(f.aside[2..].iter().map(|s| format!("{}: {}", s.file, s.why)).collect::<Vec<_>>(), ["c.xlsx, Arsip: Another sheet of this file is used.", "c.xlsx, Sebagian: It has no column \"Sisa\"."]);
    }

    #[tokio::test]
    async fn doubtful_changes_wait_for_an_answer() {
        let (at, app) = place("ask");
        let p = at.put("Target.csv", "Kota,Target\nMedan,1\nBandung,2\n");
        let t = keep(&app, &p, |_| {}).await;
        let old = json!([["Bandung", 2], ["Medan", 1]]);

        at.put("Target.csv", "Kota,Sasaran\nMedan,5\n");
        let (d, added) = ask(app.refresh_file(&t, None, false, false).await.unwrap());
        assert_eq!((d.missing, added), (vec!["Target".to_string()], vec!["Sasaran".to_string()]));
        assert_eq!(rows(&app, "SELECT * FROM target ORDER BY 1").await, old);

        // Setelah disetujui, kolom lamanya kosong dan tidak ditanyakan lagi.
        fresh(app.refresh_file(&t, None, true, false).await.unwrap());
        assert_eq!(rows(&app, "SELECT * FROM target").await, json!([["Medan", null, 5]]));
        at.put("Target.csv", "Kota,Sasaran\nMedan,6\n");
        fresh(app.refresh_file(&t, None, false, false).await.unwrap());
        // Kolomnya kembali, lalu berisi teks.
        at.put("Target.csv", "Kota,Sasaran,Target\nMedan,6,8\nAmbon,7,belum ada\nSorong,8,-\nPalu,9,besok\n");
        let (d, _) = ask(app.refresh_file(&t, None, false, false).await.unwrap());
        assert_eq!(d.misfit.iter().map(|m| (m.name.as_str(), m.count, m.example.as_str())).collect::<Vec<_>>(), [("Target", 3, "belum ada")]);
        fresh(app.refresh_file(&t, None, true, false).await.unwrap());
        assert_eq!(rows(&app, "SELECT \"Kota\", \"Target\" FROM target ORDER BY 1").await, json!([["Ambon", null], ["Medan", 8], ["Palu", null], ["Sorong", null]]));

        // Berkas yang sama sekali lain tidak pernah menggantikan isinya, walau sudah disetujui.
        at.put("Target.csv", "x,y\n1,2\n");
        assert!(app.refresh_file(&t, None, true, false).await.err().unwrap().message.contains("none of the columns"));
        std::fs::remove_file(&p).unwrap();
        assert!(app.refresh_file(&t, None, true, false).await.is_err());
        let o = app.origins_view().await.unwrap().remove(0);
        assert!(o["error"].is_string() && o["state"] == json!("gone") && o["busy"] == json!(false), "{o}");
        assert_eq!(rows(&app, "SELECT COUNT(*) FROM target").await, json!([[4]]));

        // Dipindahkan: lokasi barunya diingat, dan pesan lamanya hilang.
        let q = at.put("baru/Target 2.csv", "Kota,Sasaran,Target\nMedan,1,1\n");
        fresh(app.refresh_file(&t, Some(q.clone()), false, false).await.unwrap());
        let o = app.store.origin("target").unwrap().unwrap();
        assert_eq!((o.path.as_deref(), o.file.as_str(), o.error), (q.to_str(), "Target 2.csv", None));
    }

    #[tokio::test]
    async fn older_uploads_learn_their_file_later() {
        let (at, app) = place("old");
        let p = at.put("Target.csv", "Kota,Target,Tanggal\nMedan,1,31/12/2026\n");
        let t = keep(&app, &p, |_| {}).await;
        app.store.origin_off("target").unwrap();
        assert!(app.refresh_file(&t, None, false, false).await.is_err());
        at.put("Target.csv", "Kota,Target,Tanggal\nMedan,1.5,30/12/2026\n");
        fresh(app.refresh_file(&t, Some(p.clone()), false, false).await.unwrap());
        assert_eq!(rows(&app, "SELECT * FROM target").await, json!([["Medan", 1.5, "2026-12-30"]]));
        assert_eq!(app.store.origin("target").unwrap().unwrap().path.as_deref(), p.to_str());
        // Gabungan beberapa unggahan tidak bisa dibaca dari satu berkas.
        app.store.origin_set(&Origin { many: true, ..app.store.origin("target").unwrap().unwrap() }).unwrap();
        assert!(app.refresh_file(&t, Some(p), false, false).await.err().unwrap().message.contains("several uploads"));
    }

    #[tokio::test]
    async fn excel_refresh_checks_all_batches_with_the_original_choices() {
        let (at, app) = place("excel-batches");
        let path = at.put("items.xlsx", book(&[("Items", &[&["Item", "Qty"], &["A", "1"]])]));
        let table = keep(&app, &path, |_| {}).await;
        let mut data: Vec<&[&str]> = vec![&["Qty", "Item"]];
        data.extend(std::iter::repeat_n(&["2", "B"][..], 100));
        data.push(&["unknown", "C"]);
        at.put("items.xlsx", book(&[("Items", &data)]));
        let doubt = ask(app.refresh_file(&table, None, false, false).await.unwrap()).0;
        assert_eq!(doubt.misfit[0].example, "unknown");
        fresh(app.refresh_file(&table, None, true, false).await.unwrap());
        assert_eq!(rows(&app, "SELECT count(*), sum(Qty), count(Item) FROM target").await, json!([[101, 200, 101]]));
    }

    #[tokio::test]
    async fn the_same_sheet_is_used() {
        let (at, app) = place("sheet");
        let p = at.put("Buku.xlsx", book(&[("Jan", &[&["Kota", "Target"], &["Medan", "1"]]), ("Feb", &[&["Kota", "Target"], &["Medan", "2"]])]));
        let t = keep(&app, &p, |_| {}).await;
        at.put("Buku.xlsx", book(&[("Feb", &[&["Kota", "Target"], &["Medan", "3"]]), ("Jan", &[&["Kota", "Target"], &["Medan", "4"]])]));
        fresh(app.refresh_file(&t, None, false, false).await.unwrap());
        assert_eq!(rows(&app, "SELECT * FROM target").await, json!([["Medan", 4]]));
        // Lembarnya hilang: lembar lain tidak dipakai diam-diam.
        at.put("Buku.xlsx", book(&[("Feb", &[&["Kota", "Target"], &["Medan", "5"]]), ("Mar", &[&["x"], &["1"]])]));
        assert_eq!(ask(app.refresh_file(&t, None, false, false).await.unwrap()).0.sheet, Some(("Jan".into(), "Feb".into())));
        fresh(app.refresh_file(&t, None, true, false).await.unwrap());
        fresh(app.refresh_file(&t, None, false, false).await.unwrap());
        assert_eq!(rows(&app, "SELECT * FROM target").await, json!([["Medan", 5]]));
    }

    #[tokio::test]
    async fn a_folder_becomes_one_table() {
        let (at, app) = place("folder");
        at.put("jual 10.csv", "Kota,Jumlah,Hari\nMedan,2.5,2026-10-01\n");
        at.put("jual 2.csv", "Hari;Kota;Jumlah\n2026-02-01;Bandung;1.000\n");
        at.put("jual 1.xlsx", book(&[("Data", &[&["Kota", "Jumlah", "Hari", "Catatan"], &["Ambon", "7", "2026-01-01", "x"]])]));
        at.put("catatan.csv", "Nama,Umur\nA,1\n");
        at.put("rusak.xlsx", "bukan excel");
        at.put("~$jual 1.xlsx", "penanda");
        at.put(".sembunyi.csv", "Kota,Jumlah,Hari\nx,1,2026-01-01\n");
        at.put("gambar.png", "x");
        at.put("lama/jual 0.csv", "Kota,Jumlah,Hari\nPalu,9,2025-12-01\n");
        let dir = at.0.join("in");
        let no = || AtomicBool::new(false);
        let f = survey(&dir, false, &no(), &Meter::default()).unwrap();
        assert_eq!((f.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), f.below), (vec!["catatan.csv", "jual 1.xlsx", "jual 2.csv", "jual 10.csv", "rusak.xlsx"], 1));
        assert_eq!(f.groups.iter().map(|g| (g.files, g.rows, g.cols.iter().map(|c| c.name.as_str()).collect::<Vec<_>>())).collect::<Vec<_>>(), [(3, 3, vec!["Hari", "Kota", "Jumlah", "File"])]);
        assert_eq!(f.skipped.iter().map(|s| s.file.as_str()).collect::<Vec<_>>(), ["catatan.csv", "rusak.xlsx"]);
        assert_eq!(f.skipped[0].why, "Its columns are completely different.");
        assert!(survey(&dir, false, &AtomicBool::new(true), &Meter::default()).err().unwrap().message == STOPPED);

        let picks = |f: &Folder| f.groups[0].cols.iter().map(|c| ColPick { name: c.name.clone(), kind: c.kind }).collect::<Vec<_>>();
        // Titik di "1.000" bisa berarti ribuan, tapi "2.5" di berkas lain berarti desimal.
        assert!(f.groups[0].cols[2].note.is_some());
        let cols = picks(&f);
        let go = Arc::new(no());
        let (names, skipped) = app.keep_folder(Arc::new(f), vec![Join { group: 0, cols, name: "Penjualan".into(), into: None }], go.clone()).await.unwrap();
        assert_eq!((names.clone(), skipped.len()), (vec!["penjualan".to_string()], 2));
        let all = "SELECT \"File\", \"Kota\", \"Jumlah\", CAST(\"Hari\" AS VARCHAR) FROM penjualan ORDER BY 4";
        assert_eq!(rows(&app, all).await, json!([["jual 1.xlsx", "Ambon", 7.0, "2026-01-01"], ["jual 2.csv", "Bandung", 1.0, "2026-02-01"], ["jual 10.csv", "Medan", 2.5, "2026-10-01"]]));

        // Berkas yang dilewati tidak membuat foldernya terus dianggap berubah.
        let t = table(&app, "penjualan");
        assert!(matches!(app.refresh_file(&t, None, false, true).await.unwrap(), Done::Same));
        at.put("jual 11.csv", "Kota,Jumlah,Hari\nSorong,4,2026-11-01\n");
        at.put("jual 12.csv", "Kota,Hari\nSorong,2026-12-01\n");
        let (n, files, _, skipped) = fresh(app.refresh_file(&t, None, false, true).await.unwrap());
        assert_eq!((n, files, skipped[1].as_str()), (4, 4, "jual 12.csv: It has no column \"Jumlah\"."));

        // Berkas yang dulu ikut lalu hilang atau rusak perlu disetujui dulu.
        std::fs::remove_file(dir.join("jual 11.csv")).unwrap();
        at.put("jual 2.csv", "Hari;Kota\n2026-02-01;Bandung\n");
        let (d, _) = ask(app.refresh_file(&t, None, false, false).await.unwrap());
        assert_eq!((d.gone, d.lost.iter().map(|l| l.file.as_str()).collect::<Vec<_>>()), (vec!["jual 11.csv".to_string()], vec!["jual 2.csv"]));
        assert_eq!(rows(&app, "SELECT COUNT(*) FROM penjualan").await, json!([[4]]));
        assert_eq!(fresh(app.refresh_file(&t, None, true, false).await.unwrap()).0, 2);
        assert!(matches!(app.refresh_file(&t, None, false, true).await.unwrap(), Done::Same));

        // Dengan subfolder, menggantikan tabel yang sama.
        let f = survey(&dir, true, &no(), &Meter::default()).unwrap();
        assert_eq!((f.below, f.files.iter().any(|f| f.name == "lama/jual 0.csv")), (0, true));
        let cols = picks(&f);
        app.keep_folder(Arc::new(f), vec![Join { group: 0, cols, name: String::new(), into: Some("penjualan".into()) }], go).await.unwrap();
        assert_eq!(rows(&app, "SELECT \"File\" FROM penjualan WHERE \"Kota\" = 'Palu'").await, json!([["lama/jual 0.csv"]]));
        assert_eq!((table(&app, "penjualan").id, std::fs::read_dir(&at.0).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().ends_with(".part")).count()), (t.id, 0));
    }

    #[test]
    fn sheets_with_the_same_columns_belong_together() {
        let (at, _app) = place("group");
        let jual: &[&[&str]] = &[&["Kota", "Jumlah"], &["Medan", "1"]];
        let stok: &[&[&str]] = &[&["Barang", "Sisa"], &["Kopi", "3"]];
        for m in ["Jan", "Feb"] {
            at.put(&format!("{m}.xlsx"), book(&[("Jual", jual), ("Stok", stok)]));
        }
        let f = survey(&at.0.join("in"), false, &AtomicBool::new(false), &Meter::default()).unwrap();
        assert_eq!(f.groups.iter().map(|g| (g.name.as_str(), g.files, g.rows, g.sheet.as_deref())).collect::<Vec<_>>(), [("Jual", 2, 2, Some("Jual")), ("Stok", 2, 2, Some("Stok"))]);
        assert!(f.skipped.is_empty());
        // Lembar per bulan di satu berkas digabung semuanya.
        let (at, _app) = place("months");
        at.put("2026.xlsx", book(&[("Jan", jual), ("Feb", jual), ("Mar", jual)]));
        let f = survey(&at.0.join("in"), false, &AtomicBool::new(false), &Meter::default()).unwrap();
        assert_eq!((f.groups.len(), f.groups[0].rows, &f.groups[0].sheet), (1, 3, &None));
        // Folder kosong dijelaskan, dan yang isinya hanya di subfolder tetap bisa dilanjutkan.
        let (at, _app) = place("empty");
        assert!(survey(&at.0.join("in"), false, &AtomicBool::new(false), &Meter::default()).is_err());
        at.put("a/b.csv", "x\n1\n");
        let f = survey(&at.0.join("in"), false, &AtomicBool::new(false), &Meter::default()).unwrap();
        assert_eq!((f.files.len(), f.below, f.groups.len()), (0, 1, 0));
    }

    #[tokio::test]
    async fn numbers_written_differently_in_each_file() {
        let (at, app) = place("numbers");
        at.put("a.csv", "Kota;Total;Berat\nMedan;1.234,5;2,5\n");
        at.put("b.csv", "Kota,Total,Berat\nAmbon,\"1,234.5\",\"1,000\"\n");
        at.put("c.csv", "Kota;Total;Berat\nPalu;1.000;7\n");
        let f = survey(&at.0.join("in"), false, &AtomicBool::new(false), &Meter::default()).unwrap();
        let c = &f.groups[0].cols;
        // "Berat" masih bisa dibaca dengan satu cara, jadi hanya diberi peringatan.
        assert_eq!((c[1].kind, c[2].kind), (Kind::NumberEach, Kind::NumberDot));
        assert!(c[1].note.is_some() && c[2].note.is_some() && c[2].options.contains(&Kind::NumberEach), "{c:?}");
        let cols = c.iter().map(|c| ColPick { name: c.name.clone(), kind: if c.name == "Berat" { Kind::NumberEach } else { c.kind } }).collect();
        app.keep_folder(Arc::new(f), vec![Join { group: 0, cols, name: "x".into(), into: None }], Arc::default()).await.unwrap();
        assert_eq!(rows(&app, "SELECT \"Kota\", \"Total\", \"Berat\" FROM x ORDER BY 1").await, json!([["Ambon", 1234.5, 1000.0], ["Medan", 1234.5, 2.5], ["Palu", 1000.0, 7.0]]));
    }

    #[test]
    fn names_are_ordered_like_people_read_them() {
        let mut n = vec!["b 10", "b 2", "a", "B 1", "2026-1", "2025-12", "10"];
        n.sort_by_cached_key(|x| order(x));
        assert_eq!(n, ["10", "2025-12", "2026-1", "a", "B 1", "b 2", "b 10"]);
    }
}
