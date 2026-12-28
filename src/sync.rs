//! Baca struktur database, kenali isi kolomnya, dan simpan sebagai metadata.
use crate::drivers::{Engine, Job, RawTable, collect, oracle, refine};
use crate::query::sql::{Dialect, Sql, Use};
use crate::store::Store;
use crate::types::{Fail, Res, Stats, Table, Ty};
use rusqlite::{OptionalExtension, params};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

const SAMPLE: usize = 10_000;

/// `total_harga` menjadi "Total Harga", `userID` menjadi "User ID".
pub fn humanize(name: &str) -> String {
    // Nama yang sudah memakai spasi ditulis orang, jadi dibiarkan. Hanya huruf pertamanya yang dibesarkan.
    if name.trim().contains(' ') {
        let mut it = name.trim().chars();
        return it.next().map(|f| f.to_uppercase().chain(it).collect()).unwrap_or_default();
    }
    let c: Vec<char> = name.chars().collect();
    let mut words: Vec<String> = vec![];
    let mut cur = String::new();
    for (i, ch) in c.iter().enumerate() {
        if matches!(ch, '_' | '-' | ' ' | '.') {
            words.push(std::mem::take(&mut cur));
            continue;
        }
        let split = ch.is_uppercase()
            && i > 0
            && (c[i - 1].is_lowercase() || c[i - 1].is_ascii_digit() || (c[i - 1].is_uppercase() && c.get(i + 1).is_some_and(|n| n.is_lowercase())));
        if split {
            words.push(std::mem::take(&mut cur));
        }
        cur.push(*ch);
    }
    words.push(cur);
    let out: Vec<String> = words
        .into_iter()
        .filter(|w| !w.is_empty())
        .map(|w| {
            let low = w.to_lowercase();
            if matches!(low.as_str(), "id" | "url" | "sku" | "ip" | "nik" | "npwp" | "ktp" | "hp" | "wa" | "api" | "pdf" | "uuid" | "vat" | "ppn") {
                return low.to_uppercase();
            }
            let mut it = w.chars();
            it.next().map(|f| f.to_uppercase().collect::<String>() + it.as_str()).unwrap_or_default()
        })
        .collect();
    if out.is_empty() { name.to_string() } else { out.join(" ") }
}

/// Nama di Oracle biasanya huruf besar semua. `ORDER_ITEMS` menjadi "Order Items".
fn calm(name: &str) -> String {
    if name.chars().any(char::is_lowercase) { humanize(name) } else { humanize(&name.to_lowercase()) }
}

/// Tebak arti kolom dari nama dan isinya, dalam bahasa Inggris maupun Indonesia.
pub fn guess_semantic(name: &str, ty: Ty, st: &Stats, texts: &[&str]) -> Option<&'static str> {
    let n = name.to_lowercase();
    let words: HashSet<&str> = n.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let any = |list: &[&str]| list.iter().any(|w| words.contains(w) || n == *w);
    let most = |f: &dyn Fn(&str) -> bool| !texts.is_empty() && texts.iter().filter(|t| f(t)).count() * 10 >= texts.len() * 9;
    if ty.is_temporal() {
        if n.starts_with("created") || n.starts_with("dibuat") || any(&["created", "createdat", "dibuat", "tanggal_daftar", "tgl_daftar"]) {
            return Some("created_at");
        }
        if n.starts_with("updated") || n.starts_with("diubah") || any(&["updated", "modified", "diperbarui"]) {
            return Some("updated_at");
        }
        return None;
    }
    if ty == Ty::Float && any(&["lat", "latitude", "lintang"]) {
        return Some("latitude");
    }
    if ty == Ty::Float && any(&["lon", "lng", "long", "longitude", "bujur"]) {
        return Some("longitude");
    }
    if ty.is_number() {
        if any(&["rating", "score", "skor"]) {
            return Some("score");
        }
        return any(&["qty", "quantity", "kuantitas"]).then_some("quantity");
    }
    if ty == Ty::Bool {
        return Some("category");
    }
    if ty != Ty::Text {
        return None;
    }
    if most(&|t| t.starts_with("http://") || t.starts_with("https://")) {
        let pic = |t: &str| [".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg"].iter().any(|e| t.to_lowercase().split(['?', '#']).next().unwrap_or("").ends_with(e));
        return Some(if most(&pic) { "image" } else { "url" });
    }
    if most(&|t| t.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !t.contains(' '))) {
        return Some("email");
    }
    if any(&["phone", "telp", "telepon", "hp", "whatsapp", "wa", "mobile"]) {
        return Some("phone");
    }
    if any(&["city", "kota", "kabupaten", "kab", "town"]) {
        return Some("city");
    }
    if any(&["province", "provinsi", "propinsi", "state", "region", "wilayah"]) {
        return Some("state");
    }
    if any(&["country", "negara"]) {
        return Some("country");
    }
    if any(&["name", "nama", "title", "judul", "fullname", "username"]) {
        return Some("name");
    }
    if st.avg_len.unwrap_or(0.0) > 80.0 {
        return Some("long_text");
    }
    let busy = st.sampled >= 5 && st.distinct > 0 && st.distinct <= 50 && (st.distinct as f64) < st.sampled as f64 * 0.5;
    (busy || any(&["status", "category", "kategori", "type", "tipe", "jenis"])).then_some("category")
}

pub fn measure(vals: &[&Value], ty: Ty) -> Stats {
    let mut seen: HashSet<String> = HashSet::new();
    let (mut nulls, mut sum, mut nums, mut len, mut strs) = (0usize, 0f64, 0usize, 0usize, 0usize);
    let (mut lo, mut hi): (Option<&Value>, Option<&Value>) = (None, None);
    let num = |v: &Value| v.as_f64().or_else(|| v.as_str()?.parse::<f64>().ok());
    let less = |a: &Value, b: &Value| if ty.is_number() { num(a) < num(b) } else { a.as_str().unwrap_or("") < b.as_str().unwrap_or("") };
    for v in vals {
        if v.is_null() {
            nulls += 1;
            continue;
        }
        seen.insert(v.to_string());
        if ty.is_number()
            && let Some(x) = num(v)
        {
            sum += x;
            nums += 1;
        }
        if let Some(s) = v.as_str() {
            len += s.chars().count();
            strs += 1;
        }
        if ty.is_number() || ty.is_temporal() {
            if lo.is_none_or(|l| less(v, l)) {
                lo = Some(v);
            }
            if hi.is_none_or(|h| less(h, v)) {
                hi = Some(v);
            }
        }
    }
    let n = vals.len();
    Stats {
        sampled: n as i64,
        distinct: seen.len() as i64,
        nulls: if n == 0 { 0.0 } else { nulls as f64 / n as f64 },
        min: lo.cloned().unwrap_or(Value::Null),
        max: hi.cloned().unwrap_or(Value::Null),
        avg: (nums > 0).then(|| sum / nums as f64),
        avg_len: (strs > 0).then(|| len as f64 / strs as f64),
    }
}

/// Gabungkan struktur terbaru ke metadata tanpa menimpa suntingan pengguna.
fn merge(store: &Store, source: i64, d: Dialect, raw: &[RawTable]) -> Res<()> {
    let label_of = if d == Dialect::Oracle { calm } else { humanize };
    {
        let mut c = store.conn();
        let t = c.transaction()?;
        t.execute("UPDATE field SET gone = 1 WHERE table_id IN (SELECT id FROM tbl WHERE source_id = ?1)", [source])?;
        t.execute("UPDATE tbl SET gone = 1 WHERE source_id = ?1", [source])?;
        let kept = |edited: &str, k: &str| edited.split(',').any(|e| e == k);
        let mut pks: HashMap<(String, String), i64> = HashMap::new();
        let mut ids: HashMap<(String, String, String), i64> = HashMap::new();
        let mut links = vec![];
        let single = raw.iter().map(|r| r.schema.clone().unwrap_or_default()).collect::<HashSet<_>>().len() <= 1;
        for r in raw {
            let sch = r.schema.clone().unwrap_or_default();
            let old: Option<(i64, String)> = t
                .query_row("SELECT id, edited FROM tbl WHERE source_id = ?1 AND COALESCE(schema, '') = ?2 AND name = ?3", params![source, sch, r.name], |x| Ok((x.get(0)?, x.get(1)?)))
                .optional()?;
            let label = if single || matches!(sch.as_str(), "" | "public") { label_of(&r.name) } else { format!("{} ({sch})", label_of(&r.name)) };
            let tid = match old {
                Some((id, ed)) => {
                    t.execute("UPDATE tbl SET gone = 0, kind = ?2, row_count = COALESCE(?3, row_count) WHERE id = ?1", params![id, r.kind, r.rows])?;
                    if !kept(&ed, "description") {
                        t.execute("UPDATE tbl SET description = COALESCE(?2, description) WHERE id = ?1", params![id, r.description])?;
                    }
                    id
                }
                None => {
                    t.execute(
                        "INSERT INTO tbl(source_id, schema, name, label, description, kind, row_count) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        params![source, r.schema, r.name, label, r.description, r.kind, r.rows],
                    )?;
                    t.last_insert_rowid()
                }
            };
            let key = (sch.to_lowercase(), r.name.to_lowercase());
            for (pos, f) in r.cols.iter().enumerate() {
                let ty = f.ty.unwrap_or(Ty::Unknown);
                let old: Option<(i64, String, String)> = t
                    .query_row("SELECT id, edited, db_type FROM field WHERE table_id = ?1 AND name = ?2", params![tid, f.name], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))
                    .optional()?;
                let sem = if f.pk { Some("pk") } else if f.fk.is_some() { Some("fk") } else { None };
                let fid = match old {
                    Some((id, ed, was)) => {
                        t.execute("UPDATE field SET gone = 0, pos = ?2, db_type = ?3 WHERE id = ?1", params![id, pos as i64, f.db_type])?;
                        if was != f.db_type && !kept(&ed, "ty") {
                            t.execute("UPDATE field SET ty = ?2, coerce = NULL WHERE id = ?1", params![id, ty.as_str()])?;
                        }
                        if let Some(s) = sem.filter(|_| !kept(&ed, "semantic")) {
                            t.execute("UPDATE field SET semantic = ?2 WHERE id = ?1", params![id, s])?;
                        }
                        id
                    }
                    None => {
                        t.execute(
                            "INSERT INTO field(table_id, name, label, description, ty, db_type, semantic, pos) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                            params![tid, f.name, label_of(&f.name), f.description, ty.as_str(), f.db_type, sem, pos as i64],
                        )?;
                        t.last_insert_rowid()
                    }
                };
                if f.pk {
                    pks.insert(key.clone(), fid);
                }
                ids.insert((key.0.clone(), key.1.clone(), f.name.to_lowercase()), fid);
                if let Some((s, tb, col)) = &f.fk {
                    links.push((fid, s.clone().unwrap_or_else(|| sch.clone()).to_lowercase(), tb.to_lowercase(), col.to_lowercase()));
                }
            }
        }
        for (fid, s, tb, col) in links {
            let hit = if col.is_empty() { pks.get(&(s, tb)) } else { ids.get(&(s, tb, col)) };
            let ed: String = t.query_row("SELECT edited FROM field WHERE id = ?1", [fid], |r| r.get(0))?;
            if !kept(&ed, "fk_field") {
                t.execute("UPDATE field SET fk_field = ?2 WHERE id = ?1", params![fid, hit])?;
            }
        }
        t.commit()?;
    }
    store.reload_meta()
}

/// Relasi yang tidak dideklarasikan ditebak dari nama, misalnya `cabang_id` ke `cabang.id`.
fn guess_links(store: &Store, source: i64) -> Res<()> {
    let meta = store.meta();
    let tables: Vec<&Arc<Table>> = meta.tables.values().filter(|t| t.db_id == source).collect();
    let mut named: HashMap<(Option<&str>, String), Vec<&Arc<Table>>> = HashMap::new();
    for t in &tables {
        named.entry((t.schema.as_deref(), t.name.to_lowercase())).or_default().push(t);
    }
    // Di Oracle, jenis pasti sebuah angka baru diketahui setelah isinya dilihat, jadi angka bulat dan desimal dianggap sama.
    let alike = |a: Ty, b: Ty| a == b || (a.is_number() && b.is_number());
    let mut found = vec![];
    for t in &tables {
        for f in &t.fields {
            if f.fk_field.is_some() || matches!(f.semantic.as_deref(), Some("pk" | "fk")) {
                continue;
            }
            let n = f.name.to_lowercase();
            let Some(stem) = n.strip_suffix("_id").or_else(|| n.strip_prefix("id_")).or_else(|| f.name.strip_suffix("Id").map(|_| &n[..n.len() - 2])) else { continue };
            let stem = stem.trim_matches('_');
            if stem.len() < 2 {
                continue;
            }
            let mut names = vec![stem.to_string(), format!("{stem}s"), format!("{stem}es")];
            if let Some(s) = stem.strip_suffix('y') {
                names.push(format!("{s}ies"));
            }
            let hit = names.into_iter().filter_map(|n| named.get(&(t.schema.as_deref(), n))).flatten().find(|x| x.id != t.id);
            if let Some(pk) = hit.and_then(|x| x.pk()).filter(|p| alike(p.ty, f.ty)) {
                found.push((f.id, pk.id));
            }
        }
    }
    if found.is_empty() {
        return Ok(());
    }
    {
        let c = store.conn();
        for (f, pk) in found {
            c.execute(
                "UPDATE field SET fk_field = ?2, semantic = 'fk' WHERE id = ?1 AND ',' || edited || ',' NOT LIKE '%,fk_field,%' AND ',' || edited || ',' NOT LIKE '%,semantic,%'",
                params![f, pk],
            )?;
        }
    }
    store.reload_meta()
}

fn quoted(d: Dialect, t: &Table) -> String {
    match t.schema.as_deref().filter(|s| !s.is_empty()) {
        Some(s) => format!("{}.{}", d.ident(s), d.ident(&t.name)),
        None => d.ident(&t.name),
    }
}

/// Database di server bisa berisi ribuan tabel, dan memeriksa semuanya membebani server. Jadi isinya baru dikenali saat
/// tabelnya dipakai. Berkas di komputer ini cepat dibaca, dan jenis kolom SQLite memang harus dilihat dari isinya.
pub fn on_demand(d: Dialect) -> bool {
    !matches!(d, Dialect::Sqlite | Dialect::Duckdb)
}

/// Kenali isi satu tabel sekarang juga.
pub async fn study(store: &Store, e: &Arc<Engine>, tz: chrono_tz::Tz, t: &Table) -> Res<()> {
    profile(store, e, store.source(t.db_id)?.engine, tz, t).await?;
    store.reload_meta()?;
    guess_links(store, t.db_id)
}

async fn profile(store: &Store, e: &Arc<Engine>, d: Dialect, tz: chrono_tz::Tz, t: &Table) -> Res<()> {
    let job = |sql: String, max_rows, secs| Job { sql, params: vec![], hints: None, max_rows, timeout: Duration::from_secs(secs), tz };
    let from = quoted(d, t);
    let wanted: Vec<_> = t.fields.iter().filter(|f| !matches!(f.ty, Ty::Binary)).collect();
    if wanted.is_empty() {
        return Ok(());
    }
    let col = |name: &str, db_type: &str, how: Use| d.shape(&Sql::raw(d.ident(name)), db_type, how).inline(d);
    let list: Vec<String> = wanted.iter().map(|f| col(&f.name, &f.db_type, Use::Show)).collect();
    // Kolomnya diberi nama, karena hitungan tanpa nama tidak bisa dibungkus lagi.
    let list: Vec<String> = list.iter().enumerate().map(|(i, x)| format!("{x} AS c{i}")).collect();
    let sample = d.first_rows(Sql::raw(format!("SELECT {} FROM {from}", list.join(", "))), SAMPLE as u64);
    let got = collect(e.clone(), job(sample.inline(d), SAMPLE, 30)).await?;

    let whole = got.rows.len() < SAMPLE;
    let mut count = whole.then_some(got.rows.len() as i64);
    // Menghitung seluruh isi view berarti menjalankan semua kuerinya, dan itu bisa sangat berat di server.
    let heavy = t.kind == "view" && on_demand(d);
    if count.is_none() && !heavy && (t.row_count.is_none() || matches!(d, Dialect::Sqlite | Dialect::Duckdb)) {
        count = collect(e.clone(), job(format!("SELECT COUNT(*) FROM {from}"), 1, 15)).await.ok().and_then(|r| r.rows.first()?.first()?.as_i64());
    }

    struct Plan {
        id: i64,
        name: String,
        db_type: String,
        ty: Ty,
        coerce: Option<String>,
        stats: Stats,
        texts: Vec<String>,
    }
    let mut plan: Vec<Plan> = vec![];
    for (i, f) in wanted.iter().enumerate() {
        let vals: Vec<&Value> = got.rows.iter().map(|r| &r[i]).collect();
        let (mut ty, mut coerce) = (f.ty, f.coerce.clone());
        if d == Dialect::Sqlite && coerce.is_none() && vals.iter().any(|v| !v.is_null()) {
            // SQLite boleh menyimpan apa saja di kolom apa saja, jadi isinya yang dipercaya.
            let real = refine(if ty.is_temporal() || ty == Ty::Text { ty } else { Ty::Unknown }, vals.iter().copied());
            if ty.is_temporal() && real.is_number() {
                // Kolom tanggal yang isinya angka berarti detik atau milidetik sejak 1970.
                let top = vals.iter().filter_map(|v| v.as_f64()).fold(0.0, f64::max);
                coerce = Some(if top > 1e11 { "epoch_ms" } else { "epoch_s" }.to_string());
                ty = Ty::Int;
            } else if ty.is_temporal()
                || matches!(ty, Ty::Text | Ty::Unknown)
                || (ty == Ty::Int && real == Ty::Float)
                || (ty.is_number() && real == Ty::Text)
            {
                ty = real;
            }
        }
        if d == Dialect::Oracle {
            ty = match f.db_type.as_str() {
                "NUMBER" => oracle::settle(Ty::Float, vals.iter().copied()),
                "DATE" => oracle::settle(Ty::Datetime, vals.iter().copied()),
                _ => ty,
            };
        }
        if ty == Ty::Unknown {
            ty = Ty::Text;
        }
        let texts = vals.iter().filter_map(|v| v.as_str()).filter(|s| !s.is_empty()).take(200).map(String::from).collect();
        plan.push(Plan { id: f.id, name: f.name.clone(), db_type: f.db_type.clone(), ty, coerce, stats: measure(&vals, ty), texts });
    }

    // Rentang pasti dari seluruh tabel, kalau sampelnya belum mencakup semuanya.
    if !whole && !heavy {
        let span: Vec<usize> = plan.iter().enumerate().filter(|(_, p)| p.ty.is_number() || p.ty.is_temporal()).map(|(i, _)| i).collect();
        if !span.is_empty() {
            let cols: Vec<String> = span
                .iter()
                .map(|i| {
                    let c = col(&plan[*i].name, &plan[*i].db_type, Use::Key);
                    format!("MIN({c}), MAX({c})")
                })
                .collect();
            if let Ok(r) = collect(e.clone(), job(format!("SELECT {} FROM {from}", cols.join(", ")), 1, 15)).await
                && let Some(row) = r.rows.first()
            {
                for (k, i) in span.iter().enumerate() {
                    plan[*i].stats.min = row[k * 2].clone();
                    plan[*i].stats.max = row[k * 2 + 1].clone();
                }
            }
        }
    }

    let mut c = store.conn();
    let tx = c.transaction()?;
    tx.execute("UPDATE tbl SET row_count = COALESCE(?2, row_count) WHERE id = ?1", params![t.id, count])?;
    for Plan { id, name, ty, coerce, stats: st, texts, .. } in plan {
        let (ed, sem): (String, Option<String>) = tx.query_row("SELECT edited, semantic FROM field WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let kept = |k: &str| ed.split(',').any(|e| e == k);
        if !kept("ty") {
            tx.execute("UPDATE field SET ty = ?2 WHERE id = ?1", params![id, ty.as_str()])?;
        }
        if !kept("coerce") {
            tx.execute("UPDATE field SET coerce = ?2 WHERE id = ?1", params![id, coerce])?;
        }
        tx.execute("UPDATE field SET stats = ?2 WHERE id = ?1", params![id, serde_json::to_string(&st)?])?;
        if !kept("semantic") && !matches!(sem.as_deref(), Some("pk" | "fk")) {
            let shown = if coerce.is_some() { Ty::Datetime } else { ty };
            let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
            let mut g = guess_semantic(&name, shown, &st, &refs);
            if g.is_none() && name.eq_ignore_ascii_case("id") && st.distinct == st.sampled && st.sampled > 0 {
                g = Some("pk");
            }
            tx.execute("UPDATE field SET semantic = ?2 WHERE id = ?1", params![id, g])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub async fn run(store: &Store, e: Arc<Engine>, source: i64, tz: chrono_tz::Tz) -> Res<()> {
    let src = store.source(source)?;
    store.source_status(source, "syncing", None)?;
    let out = async {
        store.source_version(source, &e.ping().await?)?;
        let raw = e.describe().await?;
        if raw.is_empty() && src.kind == "user" {
            merge(store, source, src.engine, &raw)?;
            return Err(Fail::new(if src.spec.schemas.is_empty() { "Connected, but this account can't read any tables." } else { "Connected, but there are no tables to read in the chosen schemas." }));
        }
        merge(store, source, src.engine, &raw)?;
        if on_demand(src.engine) {
            return guess_links(store, source);
        }
        let meta = store.meta();
        let mut tables: Vec<Arc<Table>> = meta.tables.values().filter(|t| t.db_id == source).cloned().collect();
        tables.sort_by_key(|t| t.id);
        for t in tables {
            // Satu tabel yang gagal dibaca tidak menghentikan yang lain.
            if let Err(x) = profile(store, &e, src.engine, tz, &t).await {
                eprintln!("  Table {} was skipped while analyzing contents: {x}", t.name);
            }
        }
        store.reload_meta()?;
        guess_links(store, source)
    }
    .await;
    match &out {
        Ok(()) => store.source_status(source, "ready", None)?,
        Err(x) => store.source_status(source, "error", Some(&x.to_string()))?,
    }
    out
}

/// Setelah satu tabel ditambah, diganti, atau dibuang: susunan tabelnya dibaca ulang, tapi yang diperiksa isinya hanya `name`.
pub async fn touch(store: &Store, e: Arc<Engine>, source: i64, name: Option<&str>, tz: chrono_tz::Tz) -> Res<()> {
    let src = store.source(source)?;
    if src.status != "ready" {
        return run(store, e, source, tz).await;
    }
    merge(store, source, src.engine, &e.describe().await?)?;
    let meta = store.meta();
    if let Some(t) = meta.tables.values().find(|t| t.db_id == source && Some(t.name.as_str()) == name)
        && let Err(x) = profile(store, &e, src.engine, tz, t).await
    {
        eprintln!("  Table {} was skipped while analyzing contents: {x}", t.name);
    }
    store.reload_meta()?;
    guess_links(store, source)?;
    // Waktu bacanya ikut maju, supaya halaman yang sedang terbuka tahu susunan tabelnya berubah.
    store.source_status(source, "ready", None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn labels_read_naturally() {
        assert_eq!(humanize("total_harga"), "Total Harga");
        assert_eq!(humanize("userID"), "User ID");
        assert_eq!(humanize("HTTPServerName"), "HTTP Server Name");
        assert_eq!(humanize("id"), "ID");
        assert_eq!(humanize("__"), "__");
        assert_eq!(humanize("harga beli (Rp)"), "Harga beli (Rp)");
        assert_eq!(calm("ORDER_ITEMS"), "Order Items");
        assert_eq!(calm("orderItems"), "Order Items");
    }

    #[test]
    fn meaning_comes_from_names_and_values() {
        let st = Stats { sampled: 100, distinct: 4, ..Default::default() };
        assert_eq!(guess_semantic("status_pesanan", Ty::Text, &st, &["baru"]), Some("category"));
        assert_eq!(guess_semantic("kontak", Ty::Text, &st, &["a@b.co", "c@d.id"]), Some("email"));
        assert_eq!(guess_semantic("foto", Ty::Text, &st, &["https://x.id/a.JPG?s=1"]), Some("image"));
        assert_eq!(guess_semantic("dibuat_pada", Ty::Datetime, &st, &[]), Some("created_at"));
        assert_eq!(guess_semantic("total", Ty::Int, &st, &[]), None);
        assert_eq!(guess_semantic("platform", Ty::Float, &st, &[]), None);
    }

    #[test]
    fn stats_ignore_blanks() {
        let v = [json!(5), json!(null), json!(1), json!(5)];
        let s = measure(&v.iter().collect::<Vec<_>>(), Ty::Int);
        assert_eq!((s.sampled, s.distinct, s.min, s.max), (4, 2, json!(1), json!(5)));
        assert_eq!(s.nulls, 0.25);
        assert_eq!(s.avg, Some(11.0 / 3.0));
    }
}
