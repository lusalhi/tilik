//! Keadaan aplikasi yang sedang berjalan dan jalur menjalankan pertanyaan.
use crate::copies::{Busy, Part};
use crate::door::Door;
use crate::drivers::{Engine, Job, Rows, collect};
use crate::import::Sheet;
use crate::last::Last;
use crate::long::Look;
use crate::origin::{Folder, Found, Watch};
use crate::place::{Place, Plan};
use crate::query::compile::{self, Ctx};
use crate::query::past::Versus;
use crate::query::sql::{Dialect, Sql, WeekStart};
use crate::query::{Ask, Filter, native};
use crate::store::Store;
use crate::types::{Fail, OutCol, Res};
use chrono::{NaiveDateTime, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use crate::window::Remote;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, OnceCell};

pub const RAW_ROWS: usize = 2_000;
pub const GROUP_ROWS: usize = 10_000;

/// Berkas unggahan yang belum disimpan ditahan paling lama selama ini.
const HOLD: Duration = Duration::from_secs(3600);
/// Paling banyak sebanyak ini yang ditahan bersamaan.
const HELD: usize = 3;

/// Berkas atau folder yang sudah dibaca, menunggu disimpan.
#[derive(Default)]
pub struct Held {
    pub file: String,
    pub sheets: Vec<Sheet>,
    /// Waktu isinya dibaca.
    pub at: String,
    /// Berkasnya di komputer ini, kalau dipilih lewat jendela milik sistem.
    pub from: Option<Found>,
    /// Folder yang isinya akan digabung. `sheets` kosong, karena isinya baru dibaca lagi waktu disimpan.
    pub folder: Option<Arc<Folder>>,
    /// CSV besar yang juga baru dibaca lagi waktu disimpan.
    pub long: Option<Arc<Look>>,
    /// Isi yang dikirim dari halaman tapi terlalu besar untuk ditahan di memori. Dihapus kalau sudah tidak ditahan.
    #[allow(dead_code)]
    pub part: Option<Part>,
}

struct Pending {
    until: Instant,
    held: Held,
}

pub struct App {
    pub store: Store,
    pub last: Last,
    pub dir: PathBuf,
    /// Letak folder data itu, dan folder bawaan di komputer ini.
    pub place: Place,
    /// Folder data yang baru dipilih dan menunggu disetujui.
    pub picked: Mutex<Option<Plan>>,
    engines: Mutex<HashMap<i64, (Dialect, Arc<Engine>)>>,
    pending: Mutex<HashMap<String, Pending>>,
    /// Dipegang selama berkas unggahan diubah, supaya perubahannya bergiliran.
    pub uploads: tokio::sync::Mutex<()>,
    /// Tabel yang isinya sedang atau sudah dikenali. Lihat `study`.
    studies: Mutex<HashMap<i64, Arc<OnceCell<bool>>>>,
    /// Pertanyaan yang salinannya sedang dibuat atau diperbarui.
    pub copying: Busy,
    /// Tabel yang asalnya sedang dibaca ulang.
    pub watch: Watch,
    pub quit: Notify,
    pub update: crate::update::Update,
    /// true selama data contoh sedang dibuat, supaya halaman depan tidak mengira datanya kosong.
    pub preparing: AtomicBool,
    /// Yang memeriksa siapa yang boleh memakai mesin ini.
    pub door: Arc<Door>,
    /// Jendela Tilik sendiri, kalau sedang terbuka.
    pub window: Arc<Remote>,
    /// Berkas yang sudah disimpan ke Downloads, supaya bisa ditunjukkan di foldernya.
    pub saved: Mutex<Vec<PathBuf>>,
    /// Dashboard yang dibagikan lewat tautan.
    pub share: crate::share::Hub,
    /// Presentasi yang sedang disunting.
    pub live: crate::live::Rooms,
}

/// Isian sementara dari dashboard atau panel variabel.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Extra {
    pub filters: Vec<Filter>,
    pub vars: HashMap<String, Value>,
    pub unit: Option<String>,
}

/// Garis target yang angkanya diambil dari pertanyaan lain. Tanpa `col`, yang dipakai angka pertamanya.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Goal {
    pub card: i64,
    #[serde(default)]
    pub col: Option<String>,
}

/// Angka untuk garis target, atau alasan kenapa tidak ada.
#[derive(Debug, Default, Serialize)]
pub struct Target {
    pub name: String,
    pub value: Option<Value>,
    pub col: Option<String>,
    /// Kolom angka yang bisa dipilih: nama dan tulisannya.
    pub cols: Vec<(String, String)>,
    /// Barisnya lebih dari satu. Yang dipakai baris pertama.
    pub many: bool,
    pub error: Option<String>,
}

pub struct Ready {
    pub engine: Arc<Engine>,
    pub dialect: Dialect,
    pub sql: Sql,
    pub cols: Option<Vec<OutCol>>,
    pub cap: usize,
    pub versus: Option<Versus>,
}

#[derive(Serialize)]
pub struct Answer {
    #[serde(flatten)]
    pub rows: Rows,
    pub limit: usize,
    pub ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub versus: Option<Versus>,
    /// Salinan dari database lain yang ikut dibaca, beserta umurnya.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub copies: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<Target>,
}

/// Bagian dari penanda hasil yang tersimpan. Bertambah hanya kalau hasil lama gagal dihapus.
const ROUND: &str = "results_round";

impl App {
    #[cfg(test)]
    pub fn new(store: Store, last: Last, dir: PathBuf) -> App {
        App::over(store, last, Place::fixed(dir), Door::new().unwrap())
    }
    pub fn over(store: Store, last: Last, place: Place, door: Door) -> App {
        App { door: Arc::new(door), store, last, dir: place.dir.clone(), place, picked: Mutex::default(), engines: Mutex::default(), pending: Mutex::default(), uploads: Default::default(), studies: Mutex::default(), copying: Busy::default(), watch: Watch::default(), quit: Notify::new(), update: Default::default(), preparing: AtomicBool::new(false), window: Arc::default(), saved: Mutex::default(), share: Default::default(), live: Default::default() }
    }

    pub fn uploads_path(&self) -> PathBuf {
        self.dir.join("my-files.duckdb")
    }

    pub fn engine(&self, id: i64) -> Res<(Dialect, Arc<Engine>)> {
        if let Some(e) = self.engines.lock().unwrap_or_else(|e| e.into_inner()).get(&id) {
            return Ok(e.clone());
        }
        let s = self.store.source(id)?;
        let e = (s.engine, Arc::new(Engine::new(s.engine, &s.spec)));
        self.engines.lock().unwrap_or_else(|e| e.into_inner()).insert(id, e.clone());
        Ok(e)
    }

    pub fn forget_engine(&self, id: i64) {
        self.engines.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    }

    pub fn tz(&self) -> Tz {
        let pick = self.store.setting("timezone").filter(|t| !t.is_empty() && t != "system");
        pick.or_else(|| iana_time_zone::get_timezone().ok()).and_then(|t| t.parse().ok()).unwrap_or(Tz::UTC)
    }

    /// Nama berkas untuk sebuah presentasi yang diekspor hari ini.
    pub fn file_name(&self, name: &str, end: &str) -> String {
        format!("{}_{}.{end}", crate::import::slug(name), self.now().format("%Y-%m-%d"))
    }
    pub fn now(&self) -> NaiveDateTime {
        Utc::now().with_timezone(&self.tz()).naive_local()
    }

    pub fn week(&self) -> WeekStart {
        if self.store.setting("week_start").as_deref() == Some("sunday") { WeekStart::Sunday } else { WeekStart::Monday }
    }

    pub fn timeout(&self) -> Duration {
        Duration::from_secs(self.store.setting("timeout").and_then(|s| s.parse().ok()).filter(|s| (5..=3600).contains(s)).unwrap_or(120))
    }

    /// Susun SQL akhir. `cap` membatasi jumlah baris; `None` memakai batas tampilan.
    pub fn prepare(&self, ask: &Ask, extra: &Extra, cap: Option<usize>) -> Res<Ready> {
        let (dialect, engine) = self.engine(ask.db())?;
        let meta = self.store.meta();
        let card = |id: i64| self.store.card_def(id);
        let ctx = Ctx { meta: &meta, d: dialect, now: self.now(), week: self.week(), card: &card };
        Ok(match ask {
            Ask::Query(q) => {
                let mut q = compile::with_filters(q, extra.filters.clone());
                if let Some(u) = &extra.unit {
                    compile::set_bucket(&mut q, u);
                }
                let grouped = !q.aggs.is_empty() || !q.groups.is_empty();
                let cap = cap.unwrap_or(if grouped { GROUP_ROWS } else { RAW_ROWS });
                // Satu baris lebih diminta supaya ketahuan kalau hasilnya terpotong.
                let c = compile::compile(&q, &ctx, Some(cap as u64 + 1), 0)?;
                Ready { engine, dialect, sql: c.sql, cols: Some(c.cols), cap, versus: c.versus }
            }
            Ask::Native(n) => {
                let sql = native::expand(n, &extra.vars, &ctx, 0)?;
                Ready { engine, dialect, sql, cols: None, cap: cap.unwrap_or(GROUP_ROWS), versus: None }
            }
        })
    }

    /// SQL yang enak dibaca, tanpa batas baris tambahan dari Tilik.
    pub fn show_sql(&self, ask: &Ask, extra: &Extra) -> Res<String> {
        let (dialect, _) = self.engine(ask.db())?;
        let meta = self.store.meta();
        let card = |id: i64| self.store.card_def(id);
        let ctx = Ctx { meta: &meta, d: dialect, now: self.now(), week: self.week(), card: &card };
        Ok(match ask {
            Ask::Query(q) => compile::compile(&compile::with_filters(q, extra.filters.clone()), &ctx, None, 0)?.sql.inline(dialect),
            Ask::Native(n) => native::expand(n, &extra.vars, &ctx, 0)?.inline(dialect),
        })
    }

    pub fn job(&self, r: &Ready) -> Job {
        let (sql, params) = r.sql.render(r.dialect);
        Job { sql, params, hints: r.cols.clone(), max_rows: r.cap, timeout: self.timeout(), tz: self.tz() }
    }

    pub async fn run(&self, ask: &Ask, extra: &Extra) -> Res<Answer> {
        let t = Instant::now();
        self.study_bins(ask).await;
        let r = self.prepare(ask, extra, None)?;
        let job = self.job(&r);
        let copies = self.copies_read(ask, &job.sql).await;
        let rows = collect(r.engine.clone(), job).await?;
        Ok(Answer { rows, limit: r.cap, ms: t.elapsed().as_millis() as u64, versus: r.versus, copies, goal: None })
    }

    /// Angka untuk garis target. Kegagalannya jadi keterangan, supaya grafiknya sendiri tetap tampil.
    pub async fn target(&self, g: &Goal) -> Target {
        let mut t = Target::default();
        if let Err(e) = self.aim(g, &mut t).await {
            t.error = Some(e.message);
        }
        t
    }
    async fn aim(&self, g: &Goal, t: &mut Target) -> Res<()> {
        let c = self.store.card(g.card).map_err(|e| if e.status == 404 { Fail::new("This peek was deleted.") } else { e })?;
        t.name = c.name;
        let r = self.prepare(&c.ask, &Extra::default(), Some(1))?;
        let got = collect(r.engine.clone(), self.job(&r)).await?;
        let fit = |c: &OutCol| c.ty.is_number() && !matches!(c.role.as_str(), "before" | "change") && !matches!(c.semantic.as_deref(), Some("pk" | "fk" | "latitude" | "longitude"));
        t.many = got.truncated || got.rows.len() > 1;
        t.cols = got.cols.iter().filter(|c| fit(c)).map(|c| (c.name.clone(), c.label.clone())).collect();
        let at = match &g.col {
            Some(n) => got.cols.iter().position(|c| c.name == *n && fit(c)).ok_or_else(|| Fail::new("The chosen column is no longer in this peek."))?,
            None => got.cols.iter().position(|c| fit(c) && c.role == "metric").or_else(|| got.cols.iter().position(fit)).ok_or_else(|| Fail::new("This peek has no number to use."))?,
        };
        t.col = Some(got.cols[at].name.clone());
        let v = got.rows.first().ok_or_else(|| Fail::new("This peek has no rows right now."))?[at].clone();
        t.value = Some(v).filter(|v| !v.is_null());
        if t.value.is_none() { Err(Fail::new("The number in this peek is empty right now.")) } else { Ok(()) }
    }

    /// true kalau hasil kartu dashboard boleh disimpan. Bisa dimatikan di Pengaturan.
    pub fn remembers(&self) -> bool {
        self.store.setting("remember").as_deref() != Some("off")
    }

    /// Buang hasil dashboard yang tersimpan: semuanya, atau dari satu sumber data. false kalau masih ada yang tertinggal.
    pub async fn forget_results(self: &Arc<App>, source: Option<i64>) -> bool {
        let app = self.clone();
        tokio::task::spawn_blocking(move || {
            let done = app.last.forget(source);
            // Yang tertinggal tidak boleh tampil lagi, juga setelah Tilik dibuka ulang, jadi penandanya diganti.
            if !done && let Err(e) = app.store.set_setting(ROUND, &(app.round() + 1).to_string()) {
                eprintln!("  Old saved results may still be shown: {e}");
            }
            done
        })
        .await
        .unwrap_or(false)
    }

    fn round(&self) -> u64 {
        self.store.setting(ROUND).and_then(|v| v.parse().ok()).unwrap_or(0)
    }

    /// Penanda satu hasil: pertanyaannya, isian dashboardnya, dan pengaturan yang ikut menentukan angkanya.
    pub fn key(&self, ask: &Ask, extra: &Extra) -> String {
        let vars: std::collections::BTreeMap<_, _> = extra.vars.iter().collect();
        json!([ask, extra.filters, vars, extra.unit, self.tz().name(), self.week() == WeekStart::Sunday, self.round()]).to_string()
    }

    pub async fn sync(self: &Arc<App>, id: i64) -> Res<()> {
        let (d, e) = self.engine(id)?;
        let done = crate::sync::run(&self.store, e, id, self.tz()).await;
        if done.is_ok() && crate::sync::on_demand(d) {
            // Isinya mungkin sudah berubah, jadi tiap tabel dikenali sekali lagi saat berikutnya dipakai.
            let meta = self.store.meta();
            let mut all = self.studies.lock().unwrap_or_else(|e| e.into_inner());
            all.extend(meta.tables.values().filter(|t| t.db_id == id).map(|t| (t.id, Arc::default())));
        }
        done
    }

    /// Pastikan isi tabel ini sudah dikenali. Benar kalau baru saja dikenali, jadi yang sudah dibaca dari tabel ini perlu
    /// dibaca lagi. Yang gagal tidak dicoba lagi sampai databasenya dibaca ulang, supaya servernya tidak terus dibebani.
    pub async fn study(&self, table: i64) -> bool {
        let meta = self.store.meta();
        let Some(t) = meta.table(table) else { return false };
        let turn = {
            let mut all = self.studies.lock().unwrap_or_else(|e| e.into_inner());
            match all.get(&table) {
                Some(c) => c.clone(),
                None if t.fields.iter().any(|f| f.stats.is_some()) => return false,
                None => all.entry(table).or_default().clone(),
            }
        };
        if turn.initialized() {
            return false;
        }
        *turn
            .get_or_init(async || {
                let Ok((_, e)) = self.engine(t.db_id) else { return false };
                match crate::sync::study(&self.store, &e, self.tz(), t).await {
                    Ok(()) => true,
                    Err(x) => {
                        eprintln!("  Table {} could not be analyzed yet: {x}", t.name);
                        false
                    }
                }
            })
            .await
    }

    /// Kenali dulu tabel yang angkanya dibagi otomatis ke dalam rentang, karena lebarnya dihitung dari isinya.
    async fn study_bins(&self, ask: &Ask) {
        let Ask::Query(q) = ask else { return };
        for f in q.groups.iter().filter(|g| g.bin.as_ref().is_some_and(|b| b.width.is_none())).filter_map(|g| g.col.field) {
            let meta = self.store.meta();
            if let Some((t, f)) = meta.field(f)
                && f.stats.is_none()
            {
                self.study(t.id).await;
            }
        }
    }

    pub fn sync_later(self: &Arc<App>, id: i64) {
        let app = self.clone();
        let _ = self.store.source_status(id, "syncing", None);
        let files = self.files() == Some(id);
        tokio::spawn(async move {
            // "My files" tidak dibaca ulang selagi tabelnya sedang ditambah atau dibuang, supaya susunan yang lama
            // tidak tercatat lagi.
            let _turn = if files { Some(app.uploads.lock().await) } else { None };
            if let Err(e) = app.sync(id).await {
                eprintln!("  Sync failed: {e}");
            }
        });
    }

    /// Tahan isi berkas unggahan sampai disimpan, dibatalkan, atau waktunya habis.
    pub fn hold(self: &Arc<App>, token: String, it: Held) {
        self.hold_for(HOLD, token, it);
    }

    fn hold_for(self: &Arc<App>, time: Duration, token: String, it: Held) {
        let until = Instant::now() + time;
        let mut gone = vec![];
        {
            let mut held = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            // Yang memakai nomor yang sama diganti, jadi tidak perlu membuang unggahan lain.
            gone.extend(held.remove(&token));
            while held.len() >= HELD {
                let Some(oldest) = held.iter().min_by_key(|(_, p)| p.until).map(|(k, _)| k.clone()) else { break };
                gone.extend(held.remove(&oldest));
            }
            held.insert(token, Pending { until, held: it });
        }
        discard(gone);
        self.expire(until);
    }

    /// Kembalikan berkas yang gagal disimpan. Upload lain yang masih ditahan tidak ikut dibuang,
    /// jadi untuk sementara jumlahnya boleh lebih satu.
    pub fn put_back(self: &Arc<App>, token: String, held: Held) {
        let until = Instant::now() + HOLD;
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).insert(token, Pending { until, held });
        self.expire(until);
    }

    /// Buang yang waktunya habis begitu saatnya tiba.
    fn expire(self: &Arc<App>, until: Instant) {
        let app = Arc::downgrade(self);
        tokio::spawn(async move {
            tokio::time::sleep_until(until.into()).await;
            if let Some(app) = app.upgrade() {
                let now = Instant::now();
                discard(app.pending.lock().unwrap_or_else(|e| e.into_inner()).extract_if(|_, p| p.until <= now).map(|(_, p)| p).collect());
            }
        });
    }

    /// Ambil berkas yang ditahan untuk disimpan.
    pub fn take_held(&self, token: &str) -> Option<Held> {
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(token).map(|p| p.held)
    }

    /// Berkas besar yang ditahan.
    pub fn held_long(&self, token: &str) -> bool {
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).get(token).is_some_and(|p| p.held.long.is_some())
    }

    /// Folder yang ditahan. Isinya tetap ditahan sampai benar-benar tersimpan.
    pub fn held_folder(&self, token: &str) -> Option<Arc<Folder>> {
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).get(token)?.held.folder.clone()
    }

    /// Unggahan ini batal disimpan.
    pub fn drop_held(&self, token: &str) {
        discard(self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(token).into_iter().collect());
    }

    /// Database tempat berkas unggahan disimpan, dibuat saat pertama dipakai.
    pub fn uploads_source(&self) -> Res<i64> {
        if let Some(s) = self.store.sources()?.into_iter().find(|s| s.kind == "uploads") {
            return Ok(s.id);
        }
        let path = self.uploads_path();
        crate::drivers::duck::write(&path, |_| Ok(()))?;
        let spec = crate::drivers::ConnSpec { path: Some(path.to_string_lossy().into_owned()), ..Default::default() };
        self.store.add_source("My files", Dialect::Duckdb, &spec, "uploads")
    }

    /// Alamat berkas milik Tilik disimpan lengkap. Kalau folder datanya dipindah atau dipulihkan dari cadangan,
    /// alamatnya diarahkan ke berkas yang ada di folder ini.
    pub fn settle(&self) -> Res<()> {
        self.sweep_copies();
        for s in self.store.sources()?.into_iter().filter(|s| s.kind != "user") {
            let Some(name) = s.spec.path.as_deref().and_then(|p| std::path::Path::new(p).file_name()) else { continue };
            let here = self.dir.join(name);
            if s.spec.path.as_deref().map(std::path::Path::new) != Some(here.as_path()) && here.is_file() {
                self.store.update_source(s.id, &s.name, &crate::drivers::ConnSpec { path: Some(here.to_string_lossy().into_owned()), ..s.spec })?;
            }
        }
        Ok(())
    }
}

/// Buang isi berkas di utas lain, karena berkas besar terdiri dari jutaan potongan kecil.
fn discard(gone: Vec<Pending>) {
    if !gone.is_empty() {
        tokio::task::spawn_blocking(move || {
            drop(gone);
            crate::desk::release_memory();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drivers::ConnSpec;

    #[tokio::test]
    async fn results_that_cannot_be_deleted_are_never_found_again() {
        let ask: Ask = serde_json::from_value(json!({ "native": { "db": 1, "sql": "SELECT 1" } })).unwrap();
        // Sebuah folder tidak bisa dibuka sebagai berkas hasil, dan tidak bisa dihapus sebagai berkas.
        let dir = std::env::temp_dir();
        for (last, done) in [(Last::none(), true), (Last::new(dir.clone()), false)] {
            let app = Arc::new(App::new(Store::memory().unwrap(), last, dir.clone()));
            let old = app.key(&ask, &Extra::default());
            assert_eq!(app.forget_results(Some(1)).await, done);
            assert_eq!(app.key(&ask, &Extra::default()) == old, done);
        }
    }

    #[tokio::test]
    async fn a_goal_reads_one_number_from_another_peek() {
        let at = std::env::temp_dir().join(format!("tilik-goal-{}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        let path = at.join("data.duckdb");
        duckdb::Connection::open(&path).unwrap().execute_batch("CREATE TABLE t (id INTEGER, goal DOUBLE)").unwrap();
        let app = App::new(Store::memory().unwrap(), Last::none(), at.clone());
        let spec = ConnSpec { path: Some(path.to_string_lossy().into_owned()), ..Default::default() };
        let db = app.store.add_source("Uji", Dialect::Duckdb, &spec, "user").unwrap();
        let save = |sql: &str| {
            let ask = serde_json::from_value(json!({ "native": { "db": db, "sql": sql } })).unwrap();
            app.store.save_card(&crate::store::Card { id: 0, name: "Target".into(), description: None, folder_id: None, ask, viz: json!({}), cols: vec![], created_at: String::new(), updated_at: String::new(), trashed_at: None }).unwrap()
        };
        let ask = async |card: i64, col: Option<&str>| app.target(&Goal { card, col: col.map(String::from) }).await;
        let id = save("SELECT 'Mei' AS bulan, 40 AS target, 9.5 AS lain UNION ALL SELECT 'Juni', 60, 1 ORDER BY target");
        let t = ask(id, None).await;
        assert_eq!((t.name.as_str(), t.value, t.many, t.error), ("Target", Some(json!(40)), true, None));
        assert_eq!((t.col.as_deref(), t.cols.iter().map(|c| c.0.as_str()).collect::<Vec<_>>()), (Some("target"), vec!["target", "lain"]));
        let t = ask(id, Some("lain")).await;
        assert_eq!((t.value, t.error), (Some(json!(9.5)), None));
        // Yang tidak ada angkanya menyebut alasannya.
        for (card, col, why) in [
            (id, Some("dulu"), "The chosen column is no longer in this peek."),
            (save("SELECT 'a' AS nama"), None, "This peek has no number to use."),
            (save("SELECT goal FROM t"), None, "This peek has no rows right now."),
            (save("SELECT CAST(NULL AS INTEGER) AS n"), None, "The number in this peek is empty right now."),
            (999, None, "This peek was deleted."),
        ] {
            let t = ask(card, col).await;
            assert_eq!((t.value, t.error.as_deref()), (None, Some(why)));
        }
        let _ = std::fs::remove_dir_all(&at);
    }

    #[tokio::test]
    async fn a_table_is_studied_once_when_it_is_used() {
        let at = std::env::temp_dir().join(format!("tilik-study-{}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        let path = at.join("data.duckdb");
        duckdb::Connection::open(&path).unwrap().execute_batch("CREATE TABLE t AS SELECT range AS n FROM range(1000)").unwrap();
        let app = Arc::new(App::new(Store::memory().unwrap(), Last::none(), at.clone()));
        let spec = ConnSpec { path: Some(path.to_string_lossy().into_owned()), ..Default::default() };
        let db = app.store.add_source("Uji", Dialect::Duckdb, &spec, "user").unwrap();
        app.sync(db).await.unwrap();
        let id = *app.store.meta().tables.keys().next().unwrap();
        // Berkas di komputer ini sudah dikenali waktu disinkronkan.
        assert!(!app.study(id).await);
        app.store.conn().execute("UPDATE field SET stats = NULL", []).unwrap();
        app.store.reload_meta().unwrap();
        let known = || app.store.meta().table(id).unwrap().fields[0].stats.is_some();
        assert!(!known());
        // Dua yang meminta bersamaan menunggu pemeriksaan yang sama.
        assert_eq!(tokio::join!(app.study(id), app.study(id)), (true, true));
        assert!(known() && !app.study(id).await && !app.study(-1).await);
        // Pembagian otomatis menunggu isinya dikenali, supaya lebar rentangnya pas.
        app.studies.lock().unwrap().clear();
        app.store.conn().execute("UPDATE field SET stats = NULL", []).unwrap();
        app.store.reload_meta().unwrap();
        let f = app.store.meta().table(id).unwrap().fields[0].id;
        let ask: Ask = serde_json::from_value(json!({ "query": { "db": db, "source": { "table": id }, "groups": [{ "col": { "field": f }, "bin": { "count": 10 } }], "aggs": [{ "fn": "count" }] } })).unwrap();
        assert_eq!(app.run(&ask, &Extra::default()).await.unwrap().rows.rows.len(), 10);
        let _ = std::fs::remove_dir_all(at);
    }

    #[tokio::test]
    async fn uploads_that_are_never_saved_are_let_go() {
        let app = Arc::new(App::new(Store::memory().unwrap(), Last::none(), std::env::temp_dir()));
        let held = || {
            let mut k: Vec<String> = app.pending.lock().unwrap().keys().cloned().collect();
            k.sort();
            k
        };
        let long = Duration::from_secs(600);
        let it = |file: &str| Held { file: file.into(), ..Default::default() };
        app.hold_for(Duration::from_millis(50), "short".into(), it("a.csv"));
        app.hold_for(long, "b".into(), it("b.csv"));
        assert_eq!(held(), ["b", "short"]);
        // Tidak ada unggahan lain sesudahnya, tapi yang waktunya habis tetap dibuang.
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(held(), ["b"]);

        app.drop_held("b");
        app.drop_held("unknown");
        assert!(held().is_empty());

        for (i, k) in ["1", "2", "3", "4"].into_iter().enumerate() {
            app.hold_for(long + Duration::from_secs(i as u64), k.into(), it("c.csv"));
        }
        assert_eq!(held(), ["2", "3", "4"]);
        let failed = app.take_held("3").unwrap();
        assert_eq!(failed.file, "c.csv");
        assert_eq!(held(), ["2", "4"]);

        // Gagal disimpan sementara tempatnya sudah terisi: yang lain tidak boleh hilang.
        app.hold_for(long * 2, "5".into(), it("d.csv"));
        app.put_back("3".into(), failed);
        assert_eq!(held(), ["2", "3", "4", "5"]);
        app.hold_for(long * 2, "6".into(), it("e.csv"));
        assert_eq!(held(), ["3", "5", "6"]);

        // Folder yang dibaca ulang memakai nomor yang sama, jadi unggahan lain tidak perlu mengalah.
        app.hold_for(long, "5".into(), it("f.csv"));
        assert_eq!(held(), ["3", "5", "6"]);
    }

    #[test]
    fn a_moved_data_folder_finds_its_own_files() {
        let dir = std::env::temp_dir().join(format!("tilik-settle-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mine.db"), "").unwrap();
        let app = App::new(Store::memory().unwrap(), Last::none(), dir.clone());
        let add = |kind: &str, path: &str| app.store.add_source("x", Dialect::Sqlite, &ConnSpec { path: Some(path.into()), ..Default::default() }, kind).unwrap();
        let ids = [add("uploads", "/before/mine.db"), add("sample", "/before/other.db"), add("user", "/before/mine.db")];
        app.settle().unwrap();
        let at = ids.map(|i| app.store.source(i).unwrap().spec.path.unwrap());
        assert_eq!(at, [dir.join("mine.db").to_string_lossy().into_owned(), "/before/other.db".into(), "/before/mine.db".into()]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
