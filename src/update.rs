//! Memperbarui Tilik sendiri, dari GitHub atau dari folder yang dipilih pengguna.
//!
//! Versi baru disiapkan di folder data selagi Tilik dipakai, lalu dipasang saat Tilik dinyalakan lagi, sebelum datanya dibuka.
//! Yang lama menunggu yang baru benar-benar menyala. Kalau gagal, program dan data yang lama dikembalikan.
use crate::app::App;
use crate::desk;
use crate::types::{Fail, Res};
use serde::Serialize;
use serde_json::{Value, json};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const NOW: &str = env!("CARGO_PKG_VERSION");
const REPO: &str = "lusalhi/tilik";
/// Ujung nama paket untuk sistem ini, sama dengan yang dibuat tools/package/pack.py.
const PACK: &str = if cfg!(windows) { "-Windows.zip" } else if cfg!(target_os = "macos") { "-Mac.zip" } else { "-Linux.tar.gz" };
/// Di macOS, dan di jenis komputer yang tidak punya paket, Tilik hanya memberi tahu.
const ABLE: bool = cfg!(all(any(windows, target_os = "linux"), target_arch = "x86_64"));
/// Versi pengembangan tidak mengganti dirinya sendiri tanpa diminta.
pub const DEFAULT: &str = if cfg!(debug_assertions) { "off" } else { "github" };
const DAY: i64 = 86_400;
const MOST: u64 = 500 << 20;
/// Tempat cadangan kalau GitHub tidak bisa dibuka, misalnya karena diblokir jaringan kantor. Diisi tools/package/mirror.py setiap rilis.
const SPARE: &str = "https://tilik.lusalhi.dev";
/// Kunci publik Ed25519 untuk daftar di tempat cadangan. Kosong: tempat cadangannya tidak dipakai.
const KEY: &str = include_str!("../tools/package/update-key.txt");
/// Salinan data sebelum versi baru membukanya.
pub const KEPT: &str = "tilik-before-update.db";

pub type Version = (u32, u32, u32);

/// Hanya versi biasa seperti 1.2.3, dengan atau tanpa v di depan.
pub fn version(s: &str) -> Option<Version> {
    let mut n = s.strip_prefix('v').unwrap_or(s).split('.').map(|x| x.parse().ok().filter(|_| x.bytes().all(|b| b.is_ascii_digit())));
    let v = (n.next()??, n.next()??, n.next()??);
    n.next().is_none().then_some(v)
}
fn text(v: Version) -> String {
    format!("{}.{}.{}", v.0, v.1, v.2)
}
fn mine() -> Version {
    version(NOW).unwrap_or_default()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Phase {
    #[default]
    Idle,
    Checking,
    Getting { version: String, percent: u64 },
    /// Sudah disiapkan, tinggal dinyalakan ulang.
    Ready { version: String },
    /// Ada, tapi harus dipasang sendiri.
    Found { version: String },
    Failed { message: String },
}

#[derive(Default)]
pub struct Update {
    phase: Mutex<Phase>,
    turn: tokio::sync::Mutex<()>,
    /// Setelah berhenti, Tilik dinyalakan lagi.
    pub again: AtomicBool,
}
impl Update {
    pub fn phase(&self) -> Phase {
        self.phase.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    fn set(&self, p: Phase) {
        *self.phase.lock().unwrap_or_else(|e| e.into_inner()) = p;
    }
}

/// Tempat paketnya: alamat dan sidik jarinya di GitHub, atau berkas di folder yang dipilih.
#[derive(Debug, PartialEq)]
enum At {
    Web { url: String, sha: String, size: u64 },
    File(PathBuf),
}

// Mencari

/// Rilis terbaru yang punya paket untuk sistem ini. Alamatnya disusun sendiri, tidak diambil dari jawabannya.
fn from_releases(all: &Value, site: &str) -> Option<(Version, At)> {
    all.as_array()?.iter().filter(|r| r["draft"] != true).filter_map(|r| {
        let tag = r["tag_name"].as_str()?;
        // Harus persis v1.2.3, karena halaman rilisnya dibuka dengan nama itu.
        let v = version(tag).filter(|v| tag == format!("v{}", text(*v)))?;
        let name = format!("Tilik-{}{PACK}", text(v));
        let a = r["assets"].as_array()?.iter().find(|a| a["name"] == name.as_str() && a["state"] != "starter")?;
        let sha = a["digest"].as_str()?.strip_prefix("sha256:")?.to_ascii_lowercase();
        Some((v, At::Web { url: format!("{site}/{REPO}/releases/download/{tag}/{name}"), sha, size: a["size"].as_u64()? }))
    }).max_by_key(|x| x.0)
}

/// Paket terbaru di folder itu. Namanya harus sama dengan yang diunduh dari halaman rilis.
fn from_folder(dir: &Path) -> Res<Option<(Version, At)>> {
    let all = fs::read_dir(dir).map_err(|e| Fail::with("The update folder can't be read.", e))?;
    Ok(all.flatten().filter_map(|f| {
        let name = f.file_name();
        let v = version(name.to_str()?.strip_prefix("Tilik-")?.strip_suffix(PACK)?)?;
        f.path().is_file().then(|| (v, At::File(f.path())))
    }).max_by_key(|x| x.0))
}

/// Isi daftar di tempat cadangan: tanda tangan di baris pertama, lalu versinya dan sidik jari paketnya. None: ini bukan daftarnya, misalnya
/// halaman pemberitahuan dari jaringan yang memblokir. Alamatnya disusun sendiri, seperti untuk GitHub.
fn from_spare(text: &str, key: &str, site: &str) -> Option<Res<Option<(Version, At)>>> {
    let (sign, list) = text.split_once('\n')?;
    let (sign, key) = (unhex(sign.trim()).filter(|s| s.len() == 64)?, unhex(key.trim())?);
    if ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key).verify(list.as_bytes(), &sign).is_err() {
        return Some(Err(Fail::new("The update on the backup server could not be verified, so it was not used.")));
    }
    let all: Value = serde_json::from_str(list).ok()?;
    let v = version(all["version"].as_str()?)?;
    let name = format!("Tilik-{}{PACK}", self::text(v));
    let f = &all["files"][&name];
    Some(Ok(f["sha256"].as_str().zip(f["size"].as_u64()).map(|(sha, size)| (v, At::Web { url: format!("{site}/{}/{name}", self::text(v)), sha: sha.to_ascii_lowercase(), size }))))
}
fn unhex(s: &str) -> Option<Vec<u8>> {
    let half = |c: u8| (c as char).to_digit(16).map(|n| n as u8);
    s.as_bytes().chunks(2).map(|c| Some(half(c[0])? << 4 | half(*c.get(1)?)?)).collect()
}

/// Kenapa versi barunya tidak jadi disiapkan.
#[derive(Debug)]
enum Stop {
    /// Tidak bisa diambil dari sini. Dari tempat lain mungkin bisa.
    Lost(Fail),
    Other(Fail),
}
impl From<Fail> for Stop {
    fn from(e: Fail) -> Stop {
        Stop::Other(e)
    }
}
impl From<std::io::Error> for Stop {
    fn from(e: std::io::Error) -> Stop {
        Stop::Other(e.into())
    }
}
impl From<Stop> for Fail {
    fn from(s: Stop) -> Fail {
        let (Stop::Lost(e) | Stop::Other(e)) = s;
        e
    }
}

struct Hub {
    api: String,
    site: String,
    /// Tempat cadangan dan kuncinya.
    spare: String,
    key: String,
    web: ureq::Agent,
}
impl Hub {
    fn new(api: &str, site: &str) -> Hub {
        let web = ureq::Agent::config_builder().https_only(api.starts_with("https:")).user_agent("Tilik").timeout_connect(Some(Duration::from_secs(20))).timeout_recv_response(Some(Duration::from_secs(30))).timeout_recv_body(Some(Duration::from_secs(3600))).build().into();
        Hub { api: api.into(), site: site.into(), spare: SPARE.into(), key: KEY.trim().into(), web }
    }
    fn newest(&self) -> Res<Option<(Version, At)>> {
        let no = |e: ureq::Error| Fail::with("GitHub could not be reached.", e);
        let body = self.web.get(format!("{}/repos/{REPO}/releases?per_page=30", self.api)).header("Accept", "application/vnd.github+json").call().map_err(no)?.body_mut().with_config().limit(8 << 20).read_to_vec().map_err(no)?;
        Ok(from_releases(&serde_json::from_slice(&body)?, &self.site))
    }
    fn spared(&self) -> Result<Option<(Version, At)>, Stop> {
        let lost = |e: ureq::Error| Stop::Lost(Fail::with("The backup server could not be reached.", e));
        let body = self.web.get(format!("{}/latest.txt", self.spare)).call().map_err(lost)?.body_mut().with_config().limit(1 << 20).read_to_string().map_err(lost)?;
        Ok(from_spare(&body, &self.key, &self.spare).ok_or_else(|| Stop::Lost(Fail::new("The backup server did not answer with a list of updates.")))??)
    }
    /// Siapkan dengan `go` dari GitHub, atau dari tempat cadangan kalau dari GitHub tidak bisa diambil. Benar kalau dari tempat cadangan.
    fn from_either<T>(&self, go: &dyn Fn(Option<(Version, At)>) -> Result<T, Stop>) -> Res<(T, bool)> {
        let first = match self.newest().map_err(Stop::Lost).and_then(go) {
            Ok(x) => return Ok((x, false)),
            Err(Stop::Lost(e)) if !self.key.is_empty() => e,
            Err(e) => return Err(e.into()),
        };
        match self.spared().and_then(go) {
            Ok(x) => Ok((x, true)),
            Err(Stop::Lost(e)) => Err(Fail::with("Tilik could not get updates from GitHub or from its backup server. Check your connection, or choose a folder below.", format!("{first} {e}"))),
            Err(e) => Err(e.into()),
        }
    }
}

// Menyiapkan

fn room(dir: &Path) -> PathBuf {
    dir.join("update")
}
fn stage(dir: &Path, v: Version) -> PathBuf {
    room(dir).join(format!("tilik-{}{}", text(v), std::env::consts::EXE_SUFFIX))
}
/// Versi yang sudah disiapkan dan lebih baru dari yang ini.
fn staged(dir: &Path) -> Option<(Version, PathBuf)> {
    let all = fs::read_dir(room(dir)).ok()?.flatten().filter_map(|f| {
        let name = f.file_name();
        let v = version(name.to_str()?.strip_prefix("tilik-")?.strip_suffix(std::env::consts::EXE_SUFFIX)?)?;
        Some((v, f.path()))
    });
    all.filter(|(v, _)| *v > mine()).max_by_key(|x| x.0)
}
/// Buang yang sudah disiapkan, kecuali `but`.
fn clear(dir: &Path, but: Option<&Path>) {
    for f in fs::read_dir(room(dir)).into_iter().flatten().flatten() {
        let name = f.file_name();
        if (name == "part" || name.to_string_lossy().starts_with("tilik-")) && Some(f.path().as_path()) != but {
            let _ = if f.path().is_dir() { fs::remove_dir_all(f.path()) } else { fs::remove_file(f.path()) };
        }
    }
}
/// Versi yang pernah gagal menyala di komputer ini.
fn failed(dir: &Path) -> Option<Version> {
    version(fs::read_to_string(room(dir).join("failed")).ok()?.trim())
}

/// Salin sambil menghitung sidik jarinya. `tell` menerima persen yang sudah selesai.
fn copy(from: &mut dyn Read, to: &Path, size: u64, tell: &dyn Fn(u64)) -> Res<String> {
    let (mut out, mut sum, mut buf) = (File::create(to)?, ring::digest::Context::new(&ring::digest::SHA256), vec![0; 256 << 10]);
    let (mut done, mut last) = (0u64, 0);
    loop {
        let n = from.read(&mut buf).map_err(|e| Fail::with("The update could not be downloaded completely.", e))?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > MOST {
            return Err(Fail::new("The update is much larger than expected, so it was not used."));
        }
        sum.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        let now = (done * 100 / size.max(1)).min(100);
        if now != std::mem::replace(&mut last, now) {
            tell(now);
        }
    }
    out.sync_all()?;
    Ok(sum.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect())
}

/// Keluarkan installernya dari dalam zip. Paket Windows hanya berisi satu berkas itu.
#[cfg(any(windows, test))]
fn installer(pack: &Path, to: &Path) -> anyhow::Result<()> {
    let mut all = zip::ZipArchive::new(File::open(pack)?)?;
    anyhow::ensure!(all.len() == 1, "it must hold one installer");
    let f = all.by_index(0)?;
    anyhow::ensure!(f.is_file() && f.name()?.ends_with("-Windows-Setup.exe"), "the installer is missing from the package");
    let mut out = File::create(to)?;
    std::io::copy(&mut f.take(MOST), &mut out)?;
    Ok(out.sync_all()?)
}

/// Ambil programnya saja dari dalam paket. Isinya installer, dan dengan /STAGE ia hanya mengeluarkan programnya ke folder
/// yang disebut, tanpa memasang apa pun. Lihat tools/package/windows/setup.nsi.
#[cfg(windows)]
fn unpack(pack: &Path, to: &Path) -> anyhow::Result<()> {
    use std::os::windows::process::CommandExt;
    let (setup, out) = (to.with_file_name("tilik-setup.exe"), to.with_file_name("tilik-files"));
    let _ = fs::remove_dir_all(&out);
    let made = (|| {
        installer(pack, &setup)?;
        // Foldernya harus disebut paling akhir dan tanpa tanda kutip, walaupun ada spasinya.
        let mut at = OsString::from("/D=");
        at.push(&out);
        let mut c = hidden(Command::new(&setup).args(["/S", "/STAGE"]).raw_arg(at)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        let code = ended(&mut c, Duration::from_secs(600))?;
        anyhow::ensure!(code.success(), "it stopped with {code}");
        Ok(stubborn(|| fs::rename(out.join("Tilik.exe"), to))?)
    })();
    let _ = stubborn(|| fs::remove_file(&setup));
    let _ = fs::remove_dir_all(&out);
    made
}
#[cfg(target_os = "linux")]
fn unpack(pack: &Path, to: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    for f in tar::Archive::new(flate2::read::GzDecoder::new(File::open(pack)?)).entries()? {
        let mut f = f?;
        if f.path()?.as_ref() == Path::new("Tilik/tilik") && f.header().entry_type().is_file() {
            std::io::copy(&mut Read::by_ref(&mut f).take(MOST), &mut File::create(to)?)?;
            return Ok(fs::set_permissions(to, fs::Permissions::from_mode(0o755))?);
        }
    }
    anyhow::bail!("the program is missing from the package")
}
#[cfg(not(any(windows, target_os = "linux")))]
fn unpack(_: &Path, _: &Path) -> anyhow::Result<()> {
    anyhow::bail!("not available on this system")
}

fn hidden(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(c, 0x0800_0000);
    c
}
/// Tunggu sampai selesai. Yang macet dihentikan.
fn ended(c: &mut Child, limit: Duration) -> anyhow::Result<ExitStatus> {
    let end = Instant::now() + limit;
    loop {
        if let Some(code) = c.try_wait()? {
            return Ok(code);
        }
        if Instant::now() > end {
            let _ = c.kill();
            let _ = c.wait();
            anyhow::bail!("it did not answer");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
/// Jalankan programnya sebentar. Yang rusak, atau yang bukan untuk komputer ini, ketahuan di sini.
fn proven(exe: &Path, v: Version) -> anyhow::Result<()> {
    let mut c = hidden(Command::new(exe).arg("--version")).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    ended(&mut c, Duration::from_secs(60))?;
    let mut said = String::new();
    c.stdout.take().map(|o| o.take(1000).read_to_string(&mut said)).transpose()?;
    anyhow::ensure!(said.trim() == format!("tilik {}", text(v)), "it says it is \"{}\"", said.trim());
    Ok(())
}

/// Program yang sedang berjalan. Dicatat sekali, karena di Linux alamatnya berubah setelah berkasnya diganti.
fn exe() -> Res<&'static Path> {
    static AT: OnceLock<Option<PathBuf>> = OnceLock::new();
    AT.get_or_init(|| std::env::current_exe().ok()).as_deref().ok_or_else(|| Fail::new("Tilik's own location could not be found."))
}
/// Folder programnya boleh ditulisi, jadi Tilik bisa mengganti dirinya sendiri.
fn replaceable() -> bool {
    let test = || Some(exe().ok()?.parent()?.join(format!(".tilik-{}", std::process::id())));
    ABLE && test().is_some_and(|f| File::create(&f).is_ok() && fs::remove_file(&f).is_ok())
}

/// Unduh atau salin paketnya, periksa, lalu simpan programnya sampai Tilik dinyalakan lagi.
/// wanted: masih diinginkan. Pengaturannya bisa diganti selama paketnya diunduh.
fn prepare(dir: &Path, v: Version, at: &At, web: &ureq::Agent, tell: &dyn Fn(u64), wanted: &dyn Fn() -> bool) -> Result<(), Stop> {
    let (part, to) = (room(dir).join("part"), stage(dir, v));
    // Nama sementaranya tetap berakhiran .exe, karena di Windows programnya dijalankan dulu untuk diperiksa.
    let raw = room(dir).join(format!("tilik-new{}", std::env::consts::EXE_SUFFIX));
    fs::create_dir_all(room(dir))?;
    let made = (|| {
        match at {
            At::Web { url, sha, size } => {
                let mut r = web.get(url).call().map_err(|e| Stop::Lost(Fail::with("The update could not be downloaded.", e)))?;
                if copy(&mut r.body_mut().as_reader(), &part, *size, tell).map_err(Stop::Lost)? != *sha {
                    return Err(Stop::Lost(Fail::new("The downloaded update is damaged, so it was not used.")));
                }
            }
            At::File(p) => {
                let mut f = File::open(p).map_err(|e| Fail::with("The package in the update folder can't be read.", e))?;
                let size = f.metadata()?.len();
                copy(&mut f, &part, size, tell)?;
            }
        }
        // Dilihat sebelum dan sesudah dicoba, supaya yang sudah tidak dipilih tidak dijalankan dan tidak disimpan.
        let still = || if wanted() { Ok(()) } else { Err(Fail::new("The update settings changed.")) };
        still()?;
        unpack(&part, &raw).map_err(|e| Fail::with("The update package is damaged or not complete yet.", e))?;
        still()?;
        proven(&raw, v).map_err(|e| Fail::with("The new version can't run on this computer, so it was not used.", e))?;
        still()?;
        Ok(stubborn(|| fs::rename(&raw, &to))?)
    })();
    clear(dir, made.is_ok().then_some(to.as_path()));
    made
}

// Memeriksa

pub fn source(a: &App) -> String {
    a.store.setting("update").unwrap_or_else(|| DEFAULT.into())
}
/// Sumbernya, dan foldernya kalau dari folder.
fn origin(a: &App) -> (String, Option<String>) {
    let from = source(a);
    let folder = a.store.setting("update_folder").filter(|_| from == "folder");
    (from, folder)
}
/// Berbeda setiap kali Tilik dinyalakan. Halamannya memakainya supaya tahu jawabannya dari yang lama atau dari yang baru.
static RUN: LazyLock<i64> = LazyLock::new(|| chrono::Utc::now().timestamp_millis());
pub fn state(a: &App) -> Value {
    let mut v = json!(a.update.phase());
    let at = a.store.setting("update_checked").and_then(|s| s.parse().ok()).and_then(|s| chrono::DateTime::from_timestamp(s, 0));
    v["run"] = json!(*RUN);
    v["source"] = json!(source(a));
    v["folder"] = json!(a.store.setting("update_folder"));
    v["checked"] = json!(at.map(|t| t.with_timezone(&a.tz()).format("%Y-%m-%dT%H:%M:%S").to_string()));
    v["back"] = json!(failed(&a.place.home).filter(|v| *v > mine()).map(text));
    v
}

fn look(a: &App, from: &(String, Option<String>)) -> Res<Phase> {
    let hub = Hub::new("https://api.github.com", "https://github.com");
    let go = |got| ready(a, from, &hub.web, got);
    let (phase, spare) = match from {
        (_, Some(folder)) => (go(from_folder(Path::new(folder))?)?, false),
        (s, _) if s == "folder" => return Err(Fail::new("Choose the update folder first.")),
        _ => hub.from_either(&go)?,
    };
    let _ = a.store.set_setting("update_spare", if spare { "1" } else { "" });
    Ok(phase)
}
/// Siapkan yang ditemukan, kalau memang lebih baru.
fn ready(a: &App, from: &(String, Option<String>), web: &ureq::Agent, got: Option<(Version, At)>) -> Result<Phase, Stop> {
    let Some((v, at)) = got.filter(|(v, _)| *v > mine() && Some(*v) != failed(&a.place.home)) else {
        clear(&a.place.home, None);
        return Ok(Phase::Idle);
    };
    let version = text(v);
    if !replaceable() {
        return Ok(Phase::Found { version });
    }
    if !stage(&a.place.home, v).is_file() {
        let tell = |percent| a.update.set(Phase::Getting { version: version.clone(), percent });
        tell(0);
        prepare(&a.place.home, v, &at, web, &tell, &|| origin(a) == *from)?;
    }
    Ok(Phase::Ready { version })
}

/// Diminta pengguna, jadi versi yang pernah gagal boleh dicoba lagi. Keadaannya langsung berubah, supaya halamannya tahu harus menunggu.
/// changed: sumbernya baru diganti. Yang disiapkan dari sumber lama langsung dibuang, supaya tidak terpasang kalau Tilik ditutup sekarang.
pub fn begin(a: &Arc<App>, changed: bool) {
    if changed {
        clear(&a.place.home, None);
        let _ = a.store.set_setting("update_found", "");
    }
    let _ = fs::remove_file(room(&a.place.home).join("failed"));
    let was = a.update.phase();
    a.update.set(Phase::Checking);
    tokio::spawn(check(a.clone(), was));
}

async fn check(a: Arc<App>, was: Phase) {
    let _turn = a.update.turn.lock().await;
    let from = origin(&a);
    if from.0 == "off" {
        clear(&a.place.home, None);
        return a.update.set(Phase::Idle);
    }
    let (me, now) = (a.clone(), from.clone());
    let got = tokio::task::spawn_blocking(move || look(&me, &now)).await.unwrap_or_else(|e| Err(Fail::with("The update check stopped unexpectedly.", e)));
    if origin(&a) != from {
        // Yang meminta sumber baru sudah menunggu giliran, jadi hasil dari sumber lama tidak ditampilkan.
        return a.update.set(Phase::Checking);
    }
    a.update.set(match got {
        Ok(p) => {
            let _ = a.store.set_setting("update_checked", &chrono::Utc::now().timestamp().to_string());
            let found = if let Phase::Found { version } = &p { version } else { "" };
            let _ = a.store.set_setting("update_found", found);
            p
        }
        // Yang sudah siap tetap bisa dipasang walaupun sedang tidak ada internet.
        Err(_) if matches!(was, Phase::Ready { .. }) && staged(&a.place.home).is_some() => was,
        Err(e) => Phase::Failed { message: e.to_string() },
    });
}

/// GitHub ditanya paling sering sekali sehari. Folder diperiksa setiap jam.
pub async fn watch(a: Arc<App>) {
    if let Some(v) = a.store.setting("update_found").filter(|v| source(&a) != "off" && version(v).is_some_and(|v| v > mine())) {
        a.update.set(Phase::Found { version: v });
    }
    tokio::time::sleep(Duration::from_secs(10)).await;
    loop {
        let from = source(&a);
        let ago = chrono::Utc::now().timestamp() - a.store.setting("update_checked").and_then(|s| s.parse().ok()).unwrap_or(0);
        if from == "folder" || from == "github" && !(0..DAY).contains(&ago) {
            check(a.clone(), a.update.phase()).await;
        }
        tokio::time::sleep(Duration::from_secs(3600)).await;
    }
}

/// Tunjukkan versi yang harus dipasang sendiri: halaman rilisnya, atau berkasnya di folder.
pub fn show(a: &App) -> Res<()> {
    let Phase::Found { version } = a.update.phase() else { return Err(Fail::not_found("The update")) };
    if source(a) == "folder" {
        return desk::reveal(&PathBuf::from(a.store.setting("update_folder").unwrap_or_default()).join(format!("Tilik-{version}{PACK}")));
    }
    // Halaman rilisnya juga tidak bisa dibuka di sini, jadi langsung ke paketnya.
    if a.store.setting("update_spare").is_some_and(|s| s == "1") {
        return Ok(open::that_detached(format!("{SPARE}/{version}/Tilik-{version}{PACK}"))?);
    }
    Ok(open::that_detached(format!("https://github.com/{REPO}/releases/tag/v{version}"))?)
}

// Memasang

/// Nyalakan Tilik lagi dengan pilihan yang sama. Yang baru menunggu sampai yang ini selesai.
pub fn again(port: u16) {
    desk::pass_focus();
    if let Err(e) = exe().and_then(|x| Ok(Command::new(x).args(options()).arg("--again").arg(port.to_string()).spawn()?)) {
        eprintln!("  Tilik could not start again: {e}");
    }
}
/// Pilihan yang dipakai saat Tilik dinyalakan, tanpa yang dipakai Tilik sendiri untuk pembaruan.
fn options() -> Vec<OsString> {
    let (mut out, mut all) = (Vec::new(), std::env::args_os().skip(1));
    while let Some(x) = all.next() {
        match x.to_str() {
            Some("--again") => drop(all.next()),
            Some("--updated") => {}
            _ => out.push(x),
        }
    }
    out
}

/// Antivirus sering memegang berkas yang baru dibuat atau baru dipakai untuk sebentar.
pub fn stubborn<T>(go: impl Fn() -> std::io::Result<T>) -> std::io::Result<T> {
    for _ in 0..40 {
        if let Ok(x) = go() {
            return Ok(x);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    go()
}
fn beside(exe: &Path, end: &str) -> PathBuf {
    let mut p = exe.as_os_str().to_owned();
    p.push(end);
    p.into()
}
/// Tukar programnya. Yang sedang berjalan tidak bisa ditimpa di Windows, tapi bisa diganti namanya.
fn swap(exe: &Path, new: &Path) -> std::io::Result<()> {
    let (old, tmp) = (beside(exe, ".old"), beside(exe, ".new"));
    let _ = fs::remove_file(&old);
    fs::copy(new, &tmp)?;
    let out = stubborn(|| fs::rename(exe, &old)).and_then(|()| stubborn(|| fs::rename(&tmp, exe)).inspect_err(|_| drop(stubborn(|| fs::rename(&old, exe)))));
    out.inspect_err(|_| drop(fs::remove_file(&tmp)))
}
fn swap_back(exe: &Path) -> std::io::Result<()> {
    let (old, bad) = (beside(exe, ".old"), beside(exe, ".new"));
    stubborn(|| fs::rename(exe, &bad))?;
    stubborn(|| fs::rename(&old, exe)).inspect_err(|_| drop(fs::rename(&bad, exe)))?;
    let _ = stubborn(|| fs::remove_file(&bad));
    Ok(())
}

/// Pindahkan yang masih di catatan WAL ke databasenya, supaya satu berkas itu lengkap dan bisa disalin.
pub fn whole(db: &Path) -> Res<()> {
    let c = rusqlite::Connection::open(db)?;
    if c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get::<_, i64>(0))? != 0 {
        return Err(Fail::new("Another program is using Tilik's data."));
    }
    Ok(())
}
fn keep(dir: &Path) -> Res<()> {
    let db = dir.join("tilik.db");
    if db.is_file() {
        whole(&db)?;
        fs::copy(&db, dir.join(KEPT))?;
    }
    Ok(())
}
fn bring_back(dir: &Path) -> std::io::Result<()> {
    if dir.join(KEPT).is_file() {
        for end in ["-wal", "-shm"] {
            let _ = fs::remove_file(dir.join(format!("tilik.db{end}")));
        }
        stubborn(|| fs::copy(dir.join(KEPT), dir.join("tilik.db")))?;
    }
    Ok(())
}

/// Versi baru dianggap menyala kalau sudah membuka datanya dan menulis portnya.
fn alive(c: &mut Child, port_file: &Path, limit: Duration) -> Result<(), &'static str> {
    let end = Instant::now() + limit;
    loop {
        if port_file.is_file() {
            return Ok(());
        }
        match c.try_wait() {
            Ok(Some(_)) => return Err("it stopped before it was ready"),
            // Macet. Aman dihentikan, karena datanya dikembalikan dari salinannya.
            _ if Instant::now() > end => {
                let _ = c.kill();
                let _ = c.wait();
                return Err("it took too long to start");
            }
            _ => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// Pasang versi yang sudah disiapkan, lalu nyalakan. Dipanggil sebelum datanya dibuka, dengan kuncinya masih dipegang.
/// Ok: tidak ada yang dipasang, jadi Tilik yang ini jalan terus. Err: sudah digantikan, dan ini kode keluarnya.
/// home: tempat versi barunya disiapkan. dir: folder datanya.
pub fn install(home: &Path, dir: &Path, held: File, lock: impl Fn() -> Option<File>) -> Result<File, i32> {
    let (Ok(exe), Some((v, new))) = (exe(), staged(home)) else { return Ok(held) };
    if !ABLE || failed(home) == Some(v) {
        return Ok(held);
    }
    let port_file = dir.join("tilik.port");
    let _ = fs::remove_file(&port_file);
    let give_up = |why: &dyn std::fmt::Display| {
        eprintln!("  Tilik {} could not be installed, so {NOW} is still used: {why}", text(v));
        let _ = fs::write(room(home).join("failed"), text(v));
        clear(home, None);
    };
    if let Err(e) = keep(dir).and_then(|()| Ok(swap(exe, &new)?)) {
        give_up(&e);
        return Ok(held);
    }
    println!("  Updating Tilik {NOW} to {}", text(v));
    // Sejak di sini datanya milik versi baru.
    drop(held);
    desk::pass_focus();
    let child = Command::new(exe).args(std::env::args_os().skip(1)).arg("--updated").spawn();
    let why = match child {
        Ok(mut c) => match alive(&mut c, &port_file, Duration::from_secs(180)) {
            // Dari terminal, perintahnya baru selesai kalau Tilik ditutup. Di Windows terminalnya memang tidak pernah menunggu.
            Ok(()) => return Err(if cfg!(windows) { 0 } else { c.wait().ok().and_then(|s| s.code()).unwrap_or(1) }),
            Err(e) => e.to_string(),
        },
        Err(e) => e.to_string(),
    };
    let held = (0..50).find_map(|i| {
        std::thread::sleep(Duration::from_millis(if i == 0 { 0 } else { 100 }));
        lock()
    });
    // Sudah ada Tilik lain yang memakai datanya, jadi jangan disentuh.
    let Some(held) = held else { return Err(0) };
    if let Err(e) = bring_back(dir) {
        eprintln!("  The data from before the update could not be put back: {e}");
    }
    if let Err(e) = swap_back(exe) {
        eprintln!("  The previous program could not be put back: {e}");
    }
    give_up(&why);
    Ok(held)
}

/// Daftar aplikasi Windows ikut menyebut versi yang sekarang, kalau Tilik yang ini dipasang dengan installernya. Yang dipasang sebelum ada
/// tautan `tilik://` juga didaftarkan untuk membukanya, sama seperti di tools/package/windows/setup.nsi.
#[cfg(windows)]
fn listed() {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyW, RegGetValueW, RegSetValueExW};
    const APP: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Tilik";
    const LINK: &str = r"Software\Classes\tilik";
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let read = |key: &str, name: &str| {
        let (mut buf, mut size, key, name) = (vec![0u16; 32 << 10], 64u32 << 10, wide(key), wide(name));
        // SAFETY: semua tulisannya diakhiri nol, dan `size` tidak lebih dari isi `buf`.
        let code = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size) };
        // Panjangnya dalam byte, dan nol di ujungnya ikut dihitung.
        (code == 0).then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
    };
    let write = |key: &str, name: &str, value: &str| {
        let (key, name, value, mut at) = (wide(key), wide(name), wide(value), std::ptr::null_mut());
        // SAFETY: semua tulisannya diakhiri nol, dan kuncinya hanya dipakai kalau berhasil dibuka.
        unsafe {
            if RegCreateKeyW(HKEY_CURRENT_USER, key.as_ptr(), &mut at) == 0 {
                RegSetValueExW(at, name.as_ptr(), 0, REG_SZ, value.as_ptr().cast(), value.len() as u32 * 2);
                RegCloseKey(at);
            }
        }
    };
    let Ok(exe) = exe() else { return };
    let home = exe.parent().map(|x| x.to_string_lossy().to_lowercase());
    if home.is_none() || read(APP, "InstallLocation").map(|x| x.to_lowercase()) != home {
        return;
    }
    if read(APP, "DisplayVersion").as_deref() != Some(NOW) {
        write(APP, "DisplayVersion", NOW);
    }
    let (key, open) = (format!(r"{LINK}\shell\open\command"), format!("\"{}\" \"%1\"", exe.display()));
    if read(&key, "").is_none_or(|was| !was.eq_ignore_ascii_case(&open)) {
        write(LINK, "", "URL:Tilik");
        write(LINK, "URL Protocol", "");
        write(&key, "", &open);
    }
}
/// Menu aplikasi yang dibuat install.sh sebelum ada tautan `tilik://`. Menunya sendiri tetap sama, jadi `install.sh --remove` yang lama juga
/// menghapus pendaftaran ini.
#[cfg(target_os = "linux")]
fn listed() {
    let Some((dir, exe)) = directories::BaseDirs::new().map(|d| d.data_dir().join("applications")).zip(exe().ok()) else { return };
    let menu = dir.join("tilik.desktop");
    let Some(new) = fs::read_to_string(&menu).ok().and_then(|was| linked(&was, exe)) else { return };
    if fs::write(&menu, new).is_ok() {
        std::thread::spawn(move || Command::new("update-desktop-database").arg(dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status());
    }
}
#[cfg(target_os = "linux")]
fn linked(menu: &str, exe: &Path) -> Option<String> {
    let path = exe.display().to_string();
    let was = format!("Exec=\"{path}\"\n");
    // Tanda kutipnya hanya dipakai kalau perlu, sama seperti di install.sh.
    let run = if path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b)) { path } else { format!("\"{path}\"") };
    (menu.contains(&was) && !menu.contains("MimeType=")).then(|| menu.replacen(&was, &format!("Exec={run} %u\nMimeType=x-scheme-handler/tilik;\n"), 1))
}

/// Buang sisa pembaruan setelah versi yang baru menyala. Yang lama mungkin masih berhenti, jadi ditunggu.
pub fn tidy(dir: &Path) {
    #[cfg(any(windows, target_os = "linux"))]
    listed();
    if staged(dir).is_none() {
        clear(dir, None);
    }
    if failed(dir).is_some_and(|v| v <= mine()) {
        let _ = fs::remove_file(room(dir).join("failed"));
    }
    if let Ok(x) = exe().map(|x| beside(x, ".old"))
        && x.exists()
    {
        std::thread::spawn(move || stubborn(|| fs::remove_file(&x)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tilik-update-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(room(&d)).unwrap();
        d
    }
    fn release(tag: &str, sha: &str) -> Value {
        json!({ "tag_name": tag, "draft": false, "prerelease": true, "assets": [{ "name": format!("Tilik-{}{PACK}", &tag[1..]), "size": 4, "digest": format!("sha256:{sha}") }] })
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn an_older_menu_entry_learns_to_open_links() {
        let entry = include_str!("../tools/package/linux/install.sh").split_once("<<ENTRY\n").unwrap().1.split_once("ENTRY\n").unwrap().0;
        for (at, run) in [("/home/me/.local/bin/tilik", "/home/me/.local/bin/tilik"), ("/home/my name/tilik", "\"/home/my name/tilik\"")] {
            let new = entry.replace("$run", run);
            let old = new.replace(&format!("Exec={run} %u\nMimeType=x-scheme-handler/tilik;\n"), &format!("Exec=\"{at}\"\n"));
            assert_eq!(linked(&old, Path::new(at)).as_deref(), Some(new.as_str()));
            // Sudah bisa, milik Tilik yang lain, atau sudah diubah sendiri oleh penggunanya.
            assert!(linked(&new, Path::new(at)).is_none() && linked(&old, Path::new("/opt/tilik")).is_none() && linked(&old.replace("tilik\"\n", "tilik\" --browser\n"), Path::new(at)).is_none());
        }
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(version("v0.10.0") > version("0.9.12"));
        for odd in ["", "1.2", "1.2.3.4", "1.2.3-beta", "1.2.+3", "x1.2.3"] {
            assert_eq!(version(odd), None, "{odd}");
        }
    }

    #[test]
    fn the_newest_release_with_a_package_is_used() {
        let mut draft = release("v9.0.0", "aa");
        draft["draft"] = json!(true);
        let mut bare = release("v8.0.0", "aa");
        bare["assets"] = json!([]);
        let mut unsure = release("v7.0.0", "aa");
        unsure["assets"][0]["digest"] = Value::Null;
        let mut odd = release("v6.0.0", "aa");
        odd["tag_name"] = json!("6.0.0");
        let all = json!([draft, bare, unsure, odd, release("v0.9.0", "BB"), release("v0.10.0", "CC"), release("v1.0.0-beta", "dd")]);
        let (v, at) = from_releases(&all, "https://github.com").unwrap();
        assert_eq!(v, (0, 10, 0));
        assert_eq!(at, At::Web { url: format!("https://github.com/{REPO}/releases/download/v0.10.0/Tilik-0.10.0{PACK}"), sha: "cc".into(), size: 4 });
    }

    #[test]
    fn the_newest_package_in_a_folder_is_used() {
        let d = dir("folder");
        for n in ["0.9.0", "0.10.0", "0.11.0-beta"] {
            fs::write(d.join(format!("Tilik-{n}{PACK}")), "x").unwrap();
        }
        fs::write(d.join("Tilik-9.0.0-Other.zip"), "x").unwrap();
        fs::create_dir(d.join(format!("Tilik-9.0.0{PACK}"))).unwrap();
        assert_eq!(from_folder(&d).unwrap().unwrap().0, (0, 10, 0));
        assert!(from_folder(&d.join("gone")).is_err());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn only_an_installer_is_taken_from_a_windows_package() {
        let d = dir("zip");
        let (pack, to) = (d.join("pack.zip"), d.join("setup.exe"));
        let make = |names: &[&str]| {
            let mut z = zip::ZipWriter::new(File::create(&pack).unwrap());
            for n in names {
                z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(b"setup").unwrap();
            }
            z.finish().unwrap();
        };
        make(&["Tilik-9.0.0-Windows-Setup.exe"]);
        installer(&pack, &to).unwrap();
        assert_eq!(fs::read(&to).unwrap(), b"setup");
        for names in [&[][..], &["Other.exe"], &["Tilik-9.0.0-Windows-Setup.exe", "Other.exe"]] {
            make(names);
            assert!(installer(&pack, &to).is_err(), "{names:?}");
        }
        fs::write(&pack, "not complete yet").unwrap();
        assert!(installer(&pack, &to).is_err());
        fs::remove_dir_all(&d).unwrap();
    }

    /// Daftar bertanda tangan, dan kunci publiknya.
    fn signed(list: &str) -> (String, String) {
        use ring::signature::KeyPair;
        let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let k = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        (format!("{}\n{list}", hex(k.sign(list.as_bytes()).as_ref())), hex(k.public_key().as_ref()))
    }

    #[test]
    fn only_a_list_signed_by_tilik_is_used() {
        let list = json!({ "version": "0.10.0", "files": { (format!("Tilik-0.10.0{PACK}")): { "size": 4, "sha256": "CC" }, "Tilik-0.10.0-Other.zip": { "size": 5, "sha256": "dd" } } }).to_string();
        let (text, key) = signed(&list);
        let at = At::Web { url: format!("https://x.id/0.10.0/Tilik-0.10.0{PACK}"), sha: "cc".into(), size: 4 };
        assert_eq!(from_spare(&text, &key, "https://x.id").unwrap().unwrap(), Some(((0, 10, 0), at)));
        assert!(from_spare(&text.replace("0.10.0", "0.99.0"), &key, "").unwrap().is_err());
        assert!(from_spare(&text, &"0".repeat(64), "").unwrap().is_err());
        for page in ["", "<html>\nThis site is blocked", &list, &text.replacen('\n', "", 1)] {
            assert!(from_spare(page, &key, "").is_none(), "{page}");
        }
        assert!(KEY.trim().is_empty() || unhex(KEY.trim()).is_some_and(|k| k.len() == 32));
    }

    #[test]
    fn the_list_made_for_a_release_can_be_read() {
        // Git di Windows bisa mengganti akhir barisnya.
        let all = include_str!("../tools/test/update-list.txt").replace('\r', "");
        let (key, text) = all.split_once('\n').unwrap();
        let (v, at) = from_spare(text, key, SPARE).unwrap().unwrap().unwrap();
        assert_eq!(v, (9, 8, 7));
        assert!(matches!(at, At::Web { size: 5, .. }), "{at:?}");
    }

    #[test]
    fn the_backup_is_used_only_when_github_cannot_be_reached() {
        // Jawaban untuk setiap permintaan, menurut awal alamatnya. Yang tidak ada dijawab 403, seperti jaringan yang memblokir.
        let serve = |answers: Vec<(&'static str, String)>| {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let site = format!("http://{}", l.local_addr().unwrap());
            std::thread::spawn(move || {
                while let Ok((mut s, _)) = l.accept() {
                    let mut head = Vec::new();
                    while !head.ends_with(b"\r\n\r\n") {
                        let mut b = [0];
                        s.read_exact(&mut b).unwrap();
                        head.push(b[0]);
                    }
                    let path = String::from_utf8_lossy(&head).split(' ').nth(1).unwrap().to_string();
                    let (code, body) = answers.iter().find(|a| path.starts_with(a.0)).map_or(("403 Forbidden", "blocked"), |a| ("200 OK", a.1.as_str()));
                    write!(s, "HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                }
            });
            site
        };
        let d = dir("either");
        let releases = |sha: &str| ("/repos", json!([release("v99.0.0", sha)]).to_string());
        let sum = |b: &[u8]| ring::digest::digest(&ring::digest::SHA256, b).as_ref().iter().map(|b| format!("{b:02x}")).collect::<String>();
        let (list, key) = signed(&json!({ "version": "99.0.0", "files": { (format!("Tilik-99.0.0{PACK}")): { "size": 4, "sha256": sum(b"pack") } } }).to_string());
        let spare = serve(vec![("/latest.txt", list.clone()), ("/99.0.0/", "pack".into())]);
        let try_it = |github: &str, spare: &str, key: &str| {
            let mut hub = Hub::new(github, github);
            (hub.spare, hub.key, hub.web) = (spare.into(), key.into(), ureq::Agent::config_builder().proxy(None).build().into());
            // Paketnya hanya diambil dan dicocokkan. Isinya bukan paket sungguhan, jadi berhenti saat dibuka.
            hub.from_either(&|got| match got.map(|(v, at)| prepare(&d, v, &at, &hub.web, &|_| (), &|| true)) {
                Some(Err(Stop::Other(e))) => Ok(e.message),
                Some(Err(e)) => Err(e),
                _ => Ok("nothing".into()),
            })
        };
        let opened = |r: Res<(String, bool)>| r.map(|(m, spare)| (m.contains("package is damaged"), spare)).map_err(|e| e.message);
        assert_eq!(opened(try_it(&serve(vec![releases(&sum(b"pack")), ("/lusalhi", "pack".into())]), &spare, &key)), Ok((true, false)));
        // Diblokir seluruhnya, hanya unduhannya, atau unduhannya diganti halaman lain.
        for github in [vec![], vec![releases(&sum(b"pack"))], vec![releases(&sum(b"pack")), ("/lusalhi", "blocked".into())], vec![("/repos", "<html>".into())]] {
            assert_eq!(opened(try_it(&serve(github), &spare, &key)), Ok((true, true)));
        }
        assert!(try_it(&serve(vec![]), &serve(vec![]), &key).unwrap_err().message.contains("backup server"));
        assert!(try_it(&serve(vec![]), &serve(vec![("/latest.txt", list.replace("99.0.0", "99.0.1"))]), &key).unwrap_err().message.contains("verified"));
        assert_eq!(try_it(&serve(vec![]), &spare, "").unwrap_err().message, "GitHub could not be reached.");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_damaged_download_is_refused() {
        let d = dir("damaged");
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let site = format!("http://{}", l.local_addr().unwrap());
        let list = json!([release("v99.0.0", &"0".repeat(64))]).to_string();
        std::thread::spawn(move || {
            for body in [list.as_str(), "oops"] {
                let (mut s, _) = l.accept().unwrap();
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    let mut b = [0];
                    s.read_exact(&mut b).unwrap();
                    head.push(b[0]);
                }
                write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        let mut hub = Hub::new(&site, &site);
        hub.web = ureq::Agent::config_builder().proxy(None).build().into();
        let (v, at) = hub.newest().unwrap().unwrap();
        let e: Fail = prepare(&d, v, &at, &hub.web, &|_| (), &|| true).unwrap_err().into();
        assert!(e.message.contains("damaged"), "{e}");
        assert_eq!(fs::read_dir(room(&d)).unwrap().count(), 0, "nothing may be left behind");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_package_that_is_no_longer_wanted_never_runs() {
        let d = dir("unwanted");
        let (ran, pack) = (d.join("ran"), d.join(format!("Tilik-9.0.0{PACK}")));
        let body = format!("#!/bin/sh\ntouch '{}'\necho 'tilik 9.0.0'\n", ran.display());
        let mut t = tar::Builder::new(flate2::write::GzEncoder::new(File::create(&pack).unwrap(), flate2::Compression::fast()));
        let mut h = tar::Header::new_gnu();
        h.set_size(body.len() as u64);
        h.set_mode(0o755);
        t.append_data(&mut h, "Tilik/tilik", body.as_bytes()).unwrap();
        t.into_inner().unwrap().finish().unwrap();
        let hub = Hub::new("https://api.github.com", "https://github.com");
        let go = |wanted: bool| prepare(&d, (9, 0, 0), &At::File(pack.clone()), &hub.web, &|_| (), &|| wanted);
        assert!(go(false).is_err());
        assert!(!ran.exists() && staged(&d).is_none());
        go(true).unwrap();
        assert!(ran.exists() && staged(&d).is_some());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn a_version_that_hangs_is_stopped() {
        let d = dir("hang");
        let start = || Command::new("sleep").arg("60").spawn().unwrap();
        let mut c = start();
        assert!(alive(&mut c, &d.join("tilik.port"), Duration::from_millis(300)).is_err());
        assert!(c.try_wait().unwrap().is_some(), "it must not keep running");
        fs::write(d.join("tilik.port"), "1").unwrap();
        let mut c = start();
        assert!(alive(&mut c, &d.join("tilik.port"), Duration::from_millis(300)).is_ok());
        c.kill().unwrap();
        c.wait().unwrap();
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn data_in_use_is_not_copied() {
        let d = dir("busy");
        let c = rusqlite::Connection::open(d.join("tilik.db")).unwrap();
        c.execute_batch("PRAGMA journal_mode = WAL; CREATE TABLE t(x); INSERT INTO t VALUES(1); BEGIN;").unwrap();
        c.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0)).unwrap();
        rusqlite::Connection::open(d.join("tilik.db")).unwrap().execute_batch("INSERT INTO t VALUES(2)").unwrap();
        assert!(keep(&d).is_err());
        assert!(!d.join(KEPT).exists());
        drop(c);
        keep(&d).unwrap();
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_failed_update_can_be_undone() {
        let d = dir("undo");
        let (exe, new) = (d.join("tilik"), d.join("new"));
        fs::write(&exe, "old").unwrap();
        fs::write(&new, "new").unwrap();
        fs::write(d.join("tilik.db"), "").unwrap();
        let c = rusqlite::Connection::open(d.join("tilik.db")).unwrap();
        c.execute_batch("PRAGMA journal_mode = WAL; CREATE TABLE t(x); INSERT INTO t VALUES(1);").unwrap();
        drop(c);
        keep(&d).unwrap();
        swap(&exe, &new).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "new");
        rusqlite::Connection::open(d.join("tilik.db")).unwrap().execute_batch("DELETE FROM t").unwrap();
        bring_back(&d).unwrap();
        swap_back(&exe).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "old");
        assert!(!beside(&exe, ".old").exists() && !beside(&exe, ".new").exists());
        let n: i64 = rusqlite::Connection::open(d.join("tilik.db")).unwrap().query_row("SELECT count(*) FROM t", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        fs::remove_dir_all(&d).unwrap();
    }
}
