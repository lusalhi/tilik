//! Letak folder data. Biasanya folder bawaan di komputer ini, tapi bisa dipindah ke drive lain atau folder jaringan.
//! Database SQLite rusak kalau ditulis dari dua komputer sekaligus, jadi satu folder hanya boleh dibuka satu Tilik pada satu waktu.
use crate::desk;
use crate::types::{Fail, Res};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const DB: &str = "tilik.db";
/// Catatan letaknya, selalu di folder bawaan.
const NOTE: &str = "place.json";
/// Nama komputer yang sedang membuka folder itu.
const WHO: &str = "tilik.computer";
const LOCK: &str = "tilik.lock";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Note {
    /// Kosong: folder bawaan.
    at: Option<PathBuf>,
    /// Pindah ke sini begitu Tilik dinyalakan lagi.
    next: Option<Next>,
    /// Kenapa pindahnya gagal.
    failed: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Next {
    to: PathBuf,
    /// Bawa data yang sekarang. Kalau tidak, data yang sudah ada di sana yang dibuka.
    copy: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Place {
    /// Folder milik komputer ini: ukuran jendela, pembaruan, dan catatan letak datanya.
    pub home: PathBuf,
    /// Folder datanya.
    pub dir: PathBuf,
    /// Ditentukan saat Tilik dinyalakan, jadi tidak bisa diganti dari Settings.
    fixed: bool,
    note: Note,
}

/// Folder yang baru dipilih, menunggu disetujui.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    to: PathBuf,
    /// Sudah ada data Tilik di sana, dan ini terakhir berubahnya (milidetik).
    has: Option<u64>,
    home: bool,
    /// Layanan yang menyalin folder ini ke komputer lain.
    synced: Option<&'static str>,
}
impl Plan {
    pub fn view(&self) -> Value {
        json!({ "to": self.to.to_string_lossy(), "has": self.has, "home": self.home, "synced": self.synced })
    }
}

/// Buat foldernya, dan tutup dari pengguna lain di komputer ini karena isinya memuat password.
fn own(d: PathBuf) -> Res<PathBuf> {
    fs::create_dir_all(&d)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&d, fs::Permissions::from_mode(0o700))?;
    }
    Ok(d)
}
/// Berkas di folder yang tertutup ikut ditutup. Di folder bersama izinnya dibiarkan, supaya pemakai lain tetap bisa membukanya.
pub fn private(file: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if file.parent().and_then(|d| d.metadata().ok()).is_some_and(|m| m.permissions().mode() & 0o077 == 0) {
            fs::set_permissions(file, fs::Permissions::from_mode(0o600))?;
        }
    }
    let _ = file;
    Ok(())
}

/// Kunci folder data supaya dua Tilik tidak menulis bersamaan. None: sudah dikunci yang lain.
pub fn lock(dir: &Path) -> Res<Option<File>> {
    hold(&dir.join(LOCK))
}
fn hold(file: &Path) -> Res<Option<File>> {
    let f = OpenOptions::new().create(true).truncate(false).write(true).open(file)?;
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

/// Nama komputer ini.
fn computer() -> String {
    let name = if cfg!(windows) { std::env::var("COMPUTERNAME").ok() } else {
        let run = || std::process::Command::new("hostname").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        fs::read_to_string("/proc/sys/kernel/hostname").ok().or_else(run)
    };
    name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| "another computer".into())
}

/// Layanan yang menyalin sendiri isi folder ini ke komputer lain. Kuncinya tidak ikut terkirim, jadi dua komputer bisa menulis tanpa saling tahu.
/// Foldernya tetap boleh dipakai bergantian. Yang menjaganya hanya peringatan, dan nama komputer di `WHO` yang ikut tersalin.
fn synced(p: &Path) -> Option<&'static str> {
    let env = ["OneDrive", "OneDriveCommercial", "OneDriveConsumer"].iter().filter_map(std::env::var_os).any(|d| !d.is_empty() && p.starts_with(d));
    if env {
        return Some("OneDrive");
    }
    p.components().find_map(|c| {
        let c = c.as_os_str().to_string_lossy().to_lowercase();
        match c.as_str() {
            _ if c.starts_with("onedrive") => Some("OneDrive"),
            _ if c.starts_with("dropbox") => Some("Dropbox"),
            "google drive" | "googledrive" | "my drive" | "shared drives" => Some("Google Drive"),
            "iclouddrive" | "icloud drive" | "mobile documents" => Some("iCloud Drive"),
            "nextcloud" => Some("Nextcloud"),
            "cloudstorage" => Some("a cloud service"),
            _ => None,
        }
    })
}

/// Berkas berisi data pengguna di folder ini. Yang lain bisa dibuat ulang, atau milik komputer ini saja.
fn files(dir: &Path) -> Res<Vec<String>> {
    let mut all: Vec<String> = fs::read_dir(dir)?.flatten().filter(|f| f.path().is_file()).filter_map(|f| f.file_name().into_string().ok()).filter(|n| [".db", ".duckdb", ".duckdb.wal"].iter().any(|e| n.ends_with(e)) && n != crate::update::KEPT).collect();
    // Tanpa berkas ini foldernya belum dianggap berisi data, jadi ditaruh paling akhir.
    all.sort_by_key(|n| (n == DB, n.clone()));
    Ok(all)
}
/// Tidak ada apa-apa di sini selain sisa Tilik dan berkas buatan sistem.
fn empty(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|all| all.flatten().all(|f| [LOCK, WHO, ".DS_Store", "desktop.ini", "Thumbs.db"].iter().any(|n| f.file_name() == *n)))
}
/// Foldernya sendiri kalau kosong atau sudah berisi data Tilik. Kalau berisi yang lain, folder "Tilik" di dalamnya.
fn aim(p: &Path) -> Res<PathBuf> {
    let inside = p.join("Tilik");
    [p, &inside].into_iter().find(|d| d.join(DB).is_file() || !d.exists() || empty(d)).map(Path::to_path_buf).ok_or_else(|| Fail::new("This folder and the Tilik folder in it already have other files. Choose an empty folder."))
}

fn carry(from: &Path, to: &Path) -> std::io::Result<()> {
    let (mut a, mut b) = (File::open(from)?, File::create(to)?);
    std::io::copy(&mut a, &mut b)?;
    // Folder jaringan sering baru melaporkan disk penuh di sini.
    match b.sync_all() {
        Err(e) if !matches!(e.kind(), ErrorKind::Unsupported | ErrorKind::InvalidInput) => Err(e),
        _ => Ok(()),
    }
}
/// Salin semua datanya. Kalau gagal di tengah jalan, yang sudah tersalin dibuang.
fn carry_all(from: &Path, to: &Path) -> Res<()> {
    let db = from.join(DB);
    if db.is_file() {
        crate::update::whole(&db)?;
    }
    let mut made = Vec::new();
    let out = files(from)?.iter().try_for_each(|name| {
        let (part, end) = (to.join(format!("{name}.part")), to.join(name));
        made.push(part.clone());
        carry(&from.join(name), &part)?;
        // OneDrive dan antivirus sering memegang berkas yang baru dibuat untuk sebentar.
        crate::update::stubborn(|| fs::rename(&part, &end))?;
        made.push(end);
        Ok::<_, std::io::Error>(())
    });
    out.map_err(|e| {
        for f in &made {
            let _ = fs::remove_file(f);
        }
        Fail::with("Your data could not be copied to the new folder.", e)
    })
}

impl Place {
    pub fn fixed(dir: PathBuf) -> Place {
        Place { home: dir.clone(), dir, fixed: true, note: Note::default() }
    }
    /// `pick` dari --data-dir atau TILIK_DATA_DIR.
    pub fn find(pick: Option<PathBuf>) -> Res<Place> {
        if let Some(d) = pick {
            return Ok(Place::fixed(own(std::path::absolute(d)?)?));
        }
        let home = directories::ProjectDirs::from("", "", "Tilik").ok_or_else(|| Fail::new("Your user data folder could not be found. Use --data-dir."))?;
        Ok(Place::at(own(home.data_local_dir().to_path_buf())?))
    }
    fn at(home: PathBuf) -> Place {
        let note: Note = fs::read(home.join(NOTE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Place { dir: note.at.clone().unwrap_or_else(|| home.clone()), home, fixed: false, note }
    }
    /// Datanya bukan di folder bawaan.
    pub fn moved(&self) -> bool {
        self.dir != self.home
    }
    pub fn note_file(&self) -> PathBuf {
        self.home.join(NOTE)
    }
    fn write(&self, n: &Note) -> Res<()> {
        let (file, part) = (self.note_file(), self.home.join("place.part"));
        fs::write(&part, serde_json::to_vec_pretty(n)?)?;
        Ok(fs::rename(part, file)?)
    }
    /// Kembali ke folder bawaan. Folder yang tadi tidak disentuh.
    pub fn forget(&self) -> Res<()> {
        self.write(&Note::default())
    }

    /// Pegang foldernya. None: Tilik di komputer ini sudah memakainya.
    pub fn enter(&self, wait: bool) -> Res<Option<File>> {
        // Folder bawaan boleh kosong, karena di sanalah Tilik mulai. Yang dipilih sendiri harusnya sudah berisi.
        if self.moved() && !self.dir.join(DB).is_file() {
            return Err(Fail::new(if self.dir.is_dir() { "Tilik's data is no longer in the folder you chose." } else { "The folder you chose can't be reached. If it is on the network, check your connection." }));
        }
        for i in 0..if wait { 200 } else { 1 } {
            if i > 0 {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            if let Some(f) = lock(&self.dir)? {
                return Ok(Some(f));
            }
        }
        self.other().map_or(Ok(None), |name| Err(busy(&name)))
    }
    /// Komputer lain yang terakhir tercatat membuka folder ini, dan belum tercatat menutupnya.
    pub fn other(&self) -> Option<String> {
        let name = fs::read_to_string(self.dir.join(WHO)).ok()?.trim().to_string();
        (!name.is_empty() && name != computer()).then_some(name)
    }
    /// Catat bahwa komputer ini yang membukanya, sampai catatannya dilepas. Kalau Tilik gagal menyala, catatannya ikut hilang.
    pub fn sign(&self) -> Signed {
        let _ = fs::write(self.dir.join(WHO), computer());
        Signed(self.clone())
    }
    pub fn leave(&self) {
        let _ = fs::remove_file(self.dir.join(WHO));
    }

    /// Kerjakan pindahan yang diminta dari Settings. Datanya belum dibuka siapa pun, jadi berkasnya bisa disalin begitu saja.
    /// Kalau gagal, Tilik tetap memakai folder yang sekarang dan alasannya ditampilkan di Settings.
    pub fn follow(&mut self, held: File) -> File {
        let Some(next) = self.note.next.take() else { return held };
        let at = (next.to != self.home).then(|| next.to.clone());
        let done = self.shift(&next).and_then(|new| self.write(&Note { at: at.clone(), ..Note::default() }).map(|()| new));
        match done {
            Ok(new) => {
                self.note = Note { at, ..Note::default() };
                self.dir = next.to;
                new
            }
            Err(e) => {
                self.note.failed = Some(e.to_string());
                if let Err(e) = self.write(&self.note) {
                    eprintln!("  Tilik could not write down where its data is: {e}");
                }
                held
            }
        }
    }
    fn shift(&self, next: &Next) -> Res<File> {
        let to = &next.to;
        if next.copy {
            fs::create_dir_all(to).map_err(|e| Fail::with("The new folder can't be used.", e))?;
        }
        let there = to.join(DB).is_file();
        if !next.copy && !there {
            return Err(Fail::new("Tilik's data is no longer in the folder you chose."));
        }
        let held = lock(to)?.ok_or_else(|| busy(&Place { dir: to.clone(), ..Place::default() }.other().unwrap_or_else(|| "this computer".into())))?;
        if next.copy {
            if there && *to != self.home {
                return Err(Fail::new("The new folder already has Tilik data."));
            }
            // Data lama di folder bawaan disisihkan utuh, bukan ditimpa.
            let old = files(to)?;
            if !old.is_empty() {
                if there {
                    crate::update::whole(&to.join(DB))?;
                }
                let aside = desk::free_name(to, "before-move");
                fs::create_dir_all(&aside)?;
                for f in old {
                    fs::rename(to.join(&f), aside.join(&f))?;
                }
            }
            carry_all(&self.dir, to)?;
        }
        Ok(held)
    }

    /// Periksa folder yang dipilih. Kosong: folder bawaan di komputer ini.
    pub fn plan(&self, pick: Option<&Path>) -> Res<Plan> {
        if self.fixed {
            return Err(Fail::new("Tilik was started with --data-dir, so the folder can't be changed here."));
        }
        let to = match pick {
            Some(p) if p != self.home => aim(p)?,
            _ => self.home.clone(),
        };
        if to == self.dir {
            return Err(Fail::new("Tilik already keeps its data in this folder."));
        }
        if to != self.home {
            // Dicoba di folder yang sudah ada, supaya tidak ada yang tertinggal kalau batal.
            let base = to.ancestors().find(|d| d.is_dir()).unwrap_or(&to);
            let test = base.join(format!(".tilik-{}", std::process::id()));
            let locks = (|| Ok::<_, Fail>(hold(&test)?.map(|a| (a, hold(&test)))))();
            let _ = fs::remove_file(&test);
            match locks {
                Ok(Some((_, Ok(None)))) => {}
                Err(e) => return Err(Fail::with("Tilik can't write to this folder.", e)),
                _ => return Err(Fail::new("This folder can't show other computers that it is in use, so your data would not be safe there. Choose another folder.")),
            }
        }
        let has = to.join(DB).metadata().ok().map(|m| m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64));
        Ok(Plan { home: to == self.home, synced: synced(&to), to, has })
    }
    /// Catat pindahannya. Baru dikerjakan saat Tilik dinyalakan lagi.
    pub fn ask(&self, plan: Plan, copy: bool) -> Res<()> {
        if copy && plan.has.is_some() && !plan.home || !copy && plan.has.is_none() {
            return Err(Fail::new("This folder changed since you chose it. Choose it again."));
        }
        self.write(&Note { at: self.note.at.clone(), next: Some(Next { to: plan.to, copy }), failed: None })
    }
    pub fn view(&self) -> Value {
        json!({ "moved": self.moved(), "fixed": self.fixed, "failed": self.note.failed, "synced": synced(&self.dir) })
    }
}
pub struct Signed(Place);
impl Drop for Signed {
    fn drop(&mut self) {
        self.0.leave();
    }
}
fn busy(name: &str) -> Fail {
    Fail::new(format!("Tilik is already open on {name}, and only one computer can use this folder at a time. Close Tilik there first."))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Room(PathBuf);
    impl Drop for Room {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    impl Room {
        fn new(name: &str) -> Room {
            let d = std::env::temp_dir().join(format!("tilik-place-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(d.join("home")).unwrap();
            Room(d)
        }
        fn at(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
        fn data(&self, name: &str, word: &str) {
            fs::create_dir_all(self.at(name)).unwrap();
            let c = rusqlite::Connection::open(self.at(name).join(DB)).unwrap();
            c.execute_batch(&format!("PRAGMA journal_mode = WAL; CREATE TABLE t(x); INSERT INTO t VALUES('{word}');")).unwrap();
            fs::write(self.at(name).join("my-files.duckdb"), word).unwrap();
        }
        fn word(&self, name: &str) -> [String; 2] {
            let c = rusqlite::Connection::open(self.at(name).join(DB)).unwrap();
            [c.query_row("SELECT x FROM t", [], |r| r.get(0)).unwrap(), fs::read_to_string(self.at(name).join("my-files.duckdb")).unwrap()]
        }
        /// Nyalakan Tilik lagi.
        fn start(&self) -> (Place, File) {
            let mut p = Place::at(self.at("home"));
            let held = p.enter(false).unwrap().unwrap();
            let held = p.follow(held);
            (p, held)
        }
    }

    #[test]
    fn data_moves_out_and_back_and_nothing_is_lost() {
        let r = Room::new("round");
        r.data("home", "mine");
        let (p, held) = r.start();
        fs::create_dir_all(r.at("net")).unwrap();
        fs::write(r.at("net").join("report.txt"), "").unwrap();
        // Foldernya berisi berkas lain, jadi dibuatkan folder sendiri.
        let plan = p.plan(Some(&r.at("net"))).unwrap();
        assert_eq!((plan.to.clone(), plan.has), (r.at("net/Tilik"), None));
        assert!(!r.at("net/Tilik").exists());
        p.ask(plan, true).unwrap();
        drop(held);
        let (p, held) = r.start();
        assert_eq!((p.dir.clone(), r.word("net/Tilik"), r.word("home")), (r.at("net/Tilik"), ["mine"; 2].map(String::from), ["mine"; 2].map(String::from)));

        // Kembali sambil membawa data yang sekarang. Yang lama di folder bawaan tetap ada.
        rusqlite::Connection::open(p.dir.join(DB)).unwrap().execute_batch("UPDATE t SET x = 'newer'").unwrap();
        fs::write(p.dir.join("my-files.duckdb"), "newer").unwrap();
        let plan = p.plan(None).unwrap();
        assert!(plan.home && plan.has.is_some());
        p.ask(plan, true).unwrap();
        drop(held);
        let (p, _held) = r.start();
        assert!(!p.moved());
        assert_eq!([r.word("home"), r.word("home/before-move"), r.word("net/Tilik")].map(|w| w.join(" ")), ["newer newer", "mine mine", "newer newer"]);
    }

    #[test]
    fn data_that_is_already_there_is_opened_not_replaced() {
        let r = Room::new("join");
        r.data("home", "mine");
        r.data("team", "theirs");
        let (p, held) = r.start();
        let plan = p.plan(Some(&r.at("team"))).unwrap();
        assert!(plan.has.is_some());
        assert!(p.ask(plan.clone(), true).is_err());
        p.ask(plan, false).unwrap();
        drop(held);
        let (p, _held) = r.start();
        assert_eq!((p.dir, r.word("team").join(" "), r.word("home").join(" ")), (r.at("team"), "theirs theirs".into(), "mine mine".into()));
    }

    #[test]
    fn a_folder_in_use_elsewhere_is_left_alone() {
        let r = Room::new("busy");
        r.data("home", "mine");
        r.data("team", "theirs");
        let (p, held) = r.start();
        p.ask(p.plan(Some(&r.at("team"))).unwrap(), false).unwrap();
        drop(held);
        let theirs = lock(&r.at("team")).unwrap().unwrap();
        fs::write(r.at("team").join(WHO), "SARI-PC\n").unwrap();
        // Pindahnya gagal, jadi tetap di folder yang tadi, dan tidak dicoba lagi sendiri.
        let (p, held) = r.start();
        assert!(!p.moved() && p.view()["failed"].as_str().unwrap().contains("SARI-PC"));
        drop(held);
        assert_eq!(r.start().0.note.next, None);
        // Yang sudah pindah diberi tahu siapa yang sedang membukanya.
        p.write(&Note { at: Some(r.at("team")), ..Note::default() }).unwrap();
        let p = Place::at(r.at("home"));
        assert!(p.enter(false).unwrap_err().to_string().contains("SARI-PC"));
        drop(theirs);
        assert!(p.enter(false).unwrap().is_some());
        let signed = p.sign();
        assert!(p.other().is_none() && r.at("team").join(WHO).is_file());
        drop(signed);
        assert!(!r.at("team").join(WHO).exists());
        // Foldernya hilang: tidak boleh diam-diam mulai dari kosong.
        fs::remove_dir_all(r.at("team")).unwrap();
        assert!(p.enter(false).unwrap_err().to_string().contains("can't be reached"));
        assert!(!r.at("team").exists());
        p.forget().unwrap();
        assert!(!Place::at(r.at("home")).moved());
    }

    #[test]
    fn synced_folders_are_named_and_full_ones_are_refused() {
        let r = Room::new("refuse");
        let p = Place::at(r.at("home"));
        for (name, who) in [("OneDrive - Kantor/data", "OneDrive"), ("Dropbox (Tim)", "Dropbox"), ("My Drive/x", "Google Drive")] {
            assert_eq!(p.plan(Some(&r.at(name))).unwrap().view()["synced"], who, "{name}");
        }
        assert!(p.plan(Some(&r.at("new"))).unwrap().synced.is_none());
        assert!(p.plan(Some(&r.at("home"))).unwrap_err().to_string().contains("already keeps"));
        fs::create_dir_all(r.at("full/Tilik")).unwrap();
        fs::write(r.at("full/a.txt"), "").unwrap();
        fs::write(r.at("full/Tilik/b.txt"), "").unwrap();
        assert!(p.plan(Some(&r.at("full"))).unwrap_err().to_string().contains("empty folder"));
        assert!(Place::fixed(r.at("home")).plan(Some(&r.at("new"))).is_err());
    }
}
