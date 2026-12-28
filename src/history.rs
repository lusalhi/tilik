//! Riwayat versi pertanyaan, dashboard, dan presentasi. Setiap simpanan yang mengubah isinya menyisakan keadaan sebelumnya.
use crate::store::Store;
use crate::types::{Fail, Res};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

/// Tabel ini ditambahkan belakangan tanpa menaikkan versi penyimpanan, karena Tilik lama tetap bisa membuka datanya.
pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS version(
  id INTEGER PRIMARY KEY, kind TEXT NOT NULL, item_id INTEGER NOT NULL, at TEXT NOT NULL, body TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS version_item ON version(kind, item_id);
";
/// Banyaknya versi lama yang disimpan untuk satu pertanyaan atau dashboard.
const KEEP: i64 = 50;

/// Isi sebuah pertanyaan atau dashboard, dan kapan disimpannya.
pub struct Body {
    at: String,
    pub v: Value,
}

fn parsed(s: String) -> Value {
    serde_json::from_str(&s).unwrap_or(Value::Null)
}

/// Isi yang sedang berlaku. None kalau itemnya tidak ada.
pub fn body(c: &Connection, kind: &str, id: i64) -> Res<Option<Body>> {
    match kind {
        "card" => Ok(c
            .query_row("SELECT name, description, ask, viz, cols, updated_at FROM card WHERE id = ?1", [id], |r| {
                let v = json!({
                    "name": r.get::<_, String>(0)?, "description": r.get::<_, Option<String>>(1)?,
                    "ask": parsed(r.get(2)?), "viz": parsed(r.get(3)?), "cols": parsed(r.get(4)?),
                });
                Ok(Body { at: r.get(5)?, v })
            })
            .optional()?),
        "board" => {
            let head = c.query_row("SELECT name, description, params, updated_at FROM board WHERE id = ?1", [id], |r| {
                Ok(Body { at: r.get(3)?, v: json!({ "name": r.get::<_, String>(0)?, "description": r.get::<_, Option<String>>(1)?, "params": parsed(r.get(2)?) }) })
            });
            let Some(mut b) = head.optional()? else { return Ok(None) };
            // Nomor pertanyaan yang dihapus permanen bisa dipakai lagi, jadi waktu pembuatannya ikut dicatat.
            let mut st = c.prepare(
                "SELECT t.card_id, t.kind, t.x, t.y, t.w, t.h, t.opts, c.created_at, c.name
                 FROM tile t LEFT JOIN card c ON c.id = t.card_id WHERE t.board_id = ?1 ORDER BY t.y, t.x, t.id",
            )?;
            let tiles = st.query_map([id], |r| {
                Ok(json!({
                    "card_id": r.get::<_, Option<i64>>(0)?, "kind": r.get::<_, String>(1)?,
                    "x": r.get::<_, i64>(2)?, "y": r.get::<_, i64>(3)?, "w": r.get::<_, i64>(4)?, "h": r.get::<_, i64>(5)?,
                    "opts": parsed(r.get(6)?), "made": r.get::<_, Option<String>>(7)?, "called": r.get::<_, Option<String>>(8)?,
                }))
            })?;
            b.v["tiles"] = Value::Array(tiles.collect::<Result<_, _>>()?);
            Ok(Some(b))
        }
        "deck" => Ok(c
            .query_row("SELECT name, description, body, updated_at FROM deck WHERE id = ?1", [id], |r| {
                Ok(Body { at: r.get(3)?, v: json!({ "name": r.get::<_, String>(0)?, "description": r.get::<_, Option<String>>(1)?, "body": parsed(r.get(2)?) }) })
            })
            .optional()?),
        _ => Err(Fail::new("Unknown item type.")),
    }
}

/// Catat keadaan lama kalau isinya memang berubah. Dipanggil di transaksi yang sama dengan simpanannya. Benar kalau jadi dicatat.
pub fn record(c: &Connection, kind: &str, id: i64, old: &Body) -> Res<bool> {
    let Some(now) = body(c, kind, id)? else { return Ok(false) };
    if changes(&old.v, &now.v).is_empty() {
        return Ok(false);
    }
    c.execute("INSERT INTO version(kind, item_id, at, body) VALUES(?1, ?2, ?3, ?4)", params![kind, id, old.at, old.v.to_string()])?;
    c.execute(
        "DELETE FROM version WHERE kind = ?1 AND item_id = ?2 AND id NOT IN (SELECT id FROM version WHERE kind = ?1 AND item_id = ?2 ORDER BY id DESC LIMIT ?3)",
        params![kind, id, KEEP],
    )?;
    Ok(true)
}

/// Bagian apa saja yang berbeda di antara dua versi, sebagai kata kunci untuk antarmuka.
fn changes(a: &Value, b: &Value) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = vec![];
    let mut add = |on: bool, what| {
        if on && !out.contains(&what) {
            out.push(what);
        }
    };
    add(a["name"] != b["name"], "name");
    add(a["description"].as_str().unwrap_or("") != b["description"].as_str().unwrap_or(""), "description");
    if a["body"].is_object() || b["body"].is_object() {
        for what in slides(&a["body"], &b["body"]) {
            add(true, what);
        }
        return out;
    }
    // Pertanyaan
    let (x, y) = (&a["ask"], &b["ask"]);
    if x.get("query").is_some() && y.get("query").is_some() {
        for (part, what) in [("db", "data"), ("source", "data"), ("joins", "data"), ("columns", "data"), ("custom", "formulas"), ("filters", "filters"), ("having", "filters"), ("aggs", "summary"), ("groups", "summary"), ("compare", "summary"), ("sort", "sorting"), ("limit", "sorting")] {
            add(x["query"][part] != y["query"][part], what);
        }
    } else if x.get("native").is_some() && y.get("native").is_some() {
        for (part, what) in [("db", "data"), ("sql", "sql"), ("vars", "variables")] {
            add(x["native"][part] != y["native"][part], what);
        }
    } else {
        add(x != y, "data");
    }
    add(a["viz"] != b["viz"], "display");
    // Dashboard
    add(a["params"] != b["params"], "filters");
    let (p, q) = (tiles(a), tiles(b));
    let (gone, new) = moved(&p, &q);
    let (m, n) = (tabs(&p), tabs(&q));
    let named = |l: &[&Value]| l.iter().map(|t| t["opts"].clone()).collect::<Vec<_>>();
    add(named(&m) != named(&n), "tabs");
    let is_tab = |t: &Value| m.iter().chain(&n).any(|x| std::ptr::eq(*x, t));
    // Tanda tab pada judul yang tinggal satu tidak berarti apa-apa, jadi tidak ikut dibandingkan.
    let words = |t: &Value| {
        let mut o = t["opts"].clone();
        if let Some(m) = o.as_object_mut() {
            m.remove("tab");
        }
        o
    };
    let texts = |l: &[&Value]| {
        let mut v: Vec<_> = l.iter().filter(|t| t["kind"] != "card" && !is_tab(t)).map(|t| format!("{} {}", t["kind"], words(t))).collect();
        v.sort();
        v
    };
    let written = texts(&p) != texts(&q);
    let cards = |l: &[&Value]| {
        let mut v: Vec<_> = l.iter().filter(|t| t["kind"] == "card").map(|t| (t["card_id"].as_i64(), t["opts"].clone())).collect();
        v.sort_by_key(|x| x.0);
        v
    };
    // Penghuninya ikut dibandingkan, supaya dua kartu seukuran yang bertukar tempat tetap tercatat.
    let who = |t: &Value| if t["kind"] == "card" { t["card_id"].clone() } else { json!([t["kind"], if written { Value::Null } else { words(t) }]) };
    // Letak dihitung dari atas tabnya, supaya mengubah satu tab tidak dianggap menggeser isi tab lain.
    let y = |t: &Value| t["y"].as_i64().unwrap_or(0);
    let place = |l: &[&Value], own: &[&Value], other: &[&Value]| {
        let mut v = vec![];
        for t in l.iter().filter(|t| !is_tab(t)) {
            // Sama dengan `split`: kotak di atas tab pertama ikut tab pertama, dan letaknya tetap.
            let i = own.iter().rposition(|h| y(h) <= y(t)).unwrap_or(0);
            let top = own.get(i).map_or(0, |h| if y(t) < y(h) { 0 } else { y(h) + h["h"].as_i64().unwrap_or(1) });
            // Dashboard yang baru dibagi: isinya yang lama ada di tab pertama.
            let tab = own.get(i).filter(|_| i > 0 || !other.is_empty()).map(|h| h["opts"]["tab"].to_string());
            v.push((tab, (y(t) - top).max(0), ["x", "w", "h"].map(|k| t[k].clone()), who(t)));
        }
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    };
    add(!gone.is_empty() || !new.is_empty(), "cards");
    if gone.is_empty() && new.is_empty() {
        let (c, d) = (cards(&p), cards(&q));
        add(c.iter().zip(&d).any(|(m, n)| m.1["maps"] != n.1["maps"]), "filters");
        add(c.iter().zip(&d).any(|(m, n)| m.1["title"] != n.1["title"]), "titles");
        add(c.iter().zip(&d).any(|(m, n)| m.1["jump"] != n.1["jump"]), "clicks");
        add(place(&p, &m, &n) != place(&q, &n, &m), "layout");
    }
    add(written, "text");
    out
}

/// Yang berbeda di antara dua isi presentasi. Slide dikenali dari nomornya, jadi yang hanya pindah tempat tidak dianggap baru.
fn slides(a: &Value, b: &Value) -> Vec<&'static str> {
    let of = |v: &Value| v["slides"].as_array().cloned().unwrap_or_default();
    let (p, q) = (of(a), of(b));
    let ids = |l: &[Value]| l.iter().map(|s| s["id"].clone()).collect::<Vec<_>>();
    let (m, n) = (ids(&p), ids(&q));
    let mut out = vec![];
    if a["template"] != b["template"] || a["look"] != b["look"] {
        out.push("template");
    }
    if m.iter().any(|x| !n.contains(x)) || n.iter().any(|x| !m.contains(x)) {
        out.push("slides");
    } else if m != n {
        out.push("order");
    }
    let both: Vec<(&Value, &Value)> = p.iter().filter_map(|s| Some((s, q.iter().find(|t| t["id"] == s["id"])?))).collect();
    let but = |s: &Value, skip: &[&str]| {
        let mut s = s.clone();
        if let Some(m) = s.as_object_mut() {
            skip.iter().for_each(|k| drop(m.shift_remove(*k)));
        }
        s
    };
    if both.iter().any(|(s, t)| but(s, &["notes", "picked"]) != but(t, &["notes", "picked"])) || but(a, &["slides", "template", "look", "params", "colors"]) != but(b, &["slides", "template", "look", "params", "colors"]) {
        out.push("content");
    }
    if a["params"] != b["params"] || both.iter().any(|(s, t)| s["picked"] != t["picked"]) {
        out.push("filters");
    }
    if both.iter().any(|(s, t)| s["notes"].as_str().unwrap_or_default() != t["notes"].as_str().unwrap_or_default()) {
        out.push("notes");
    }
    out
}

fn tiles(v: &Value) -> Vec<&Value> {
    v["tiles"].as_array().map(|l| l.iter().collect()).unwrap_or_default()
}

/// Judul yang menandai awal sebuah tab, seperti `split` di native/src/tabs.rs. Kalau cuma satu, itu judul biasa.
fn tabs<'a>(l: &[&'a Value]) -> Vec<&'a Value> {
    let v: Vec<_> = l.iter().copied().filter(|t| t["kind"] == "heading" && t["opts"]["tab"].is_string()).collect();
    if v.len() > 1 { v } else { vec![] }
}

/// Nama pertanyaan yang hilang dari dashboard dan yang baru ditambahkan.
fn moved(a: &[&Value], b: &[&Value]) -> (Vec<String>, Vec<String>) {
    let key = |t: &Value| (t["card_id"].as_i64(), t["made"].as_str().map(String::from));
    let mut left: Vec<&Value> = a.iter().copied().filter(|t| t["kind"] == "card").collect();
    let mut new = vec![];
    for t in b.iter().filter(|t| t["kind"] == "card") {
        match left.iter().position(|o| key(o) == key(t)) {
            Some(i) => drop(left.remove(i)),
            None => new.push(called(t)),
        }
    }
    (left.into_iter().map(called).collect(), new)
}
fn called(t: &Value) -> String {
    t["called"].as_str().unwrap_or_default().to_string()
}

impl Store {
    /// Semua versi, dari yang sedang berlaku (tanpa id) sampai yang paling lama.
    pub fn versions(&self, kind: &str, id: i64) -> Res<Vec<Value>> {
        let c = self.conn();
        let now = body(&c, kind, id)?.ok_or_else(|| Fail::not_found("The item"))?;
        let mut st = c.prepare("SELECT id, at, body FROM version WHERE kind = ?1 AND item_id = ?2 ORDER BY id DESC")?;
        let old = st.query_map(params![kind, id], |r| Ok((Some(r.get(0)?), Body { at: r.get(1)?, v: parsed(r.get(2)?) })))?;
        let all: Vec<(Option<i64>, Body)> = std::iter::once(Ok((None, now))).chain(old).collect::<Result<_, _>>()?;
        Ok(all
            .iter()
            .enumerate()
            .map(|(i, (id, b))| {
                let before = all.get(i + 1).map(|(_, o)| &o.v);
                let (gone, new) = before.map(|o| moved(&tiles(o), &tiles(&b.v))).unwrap_or_default();
                json!({ "id": id, "at": b.at, "name": b.v["name"], "changes": before.map(|o| changes(o, &b.v)), "added": new, "removed": gone })
            })
            .collect())
    }

    /// Isi satu versi lama. Pertanyaan di dashboard yang sudah dihapus permanen dipisahkan ke `lost`.
    pub fn version(&self, kind: &str, id: i64, version: i64) -> Res<Value> {
        let c = self.conn();
        let found = c.query_row("SELECT at, body FROM version WHERE id = ?1 AND kind = ?2 AND item_id = ?3", params![version, kind, id], |r| {
            Ok((r.get::<_, String>(0)?, parsed(r.get(1)?)))
        });
        let (at, mut v) = found.optional()?.ok_or_else(|| Fail::not_found("This version"))?;
        v["at"] = json!(at);
        if let Some(Value::Array(l)) = v.get_mut("tiles").map(Value::take) {
            let (mut kept, mut lost) = (vec![], vec![]);
            for mut t in l {
                let alive = match t["card_id"].as_i64() {
                    Some(n) => c.query_row("SELECT created_at FROM card WHERE id = ?1", [n], |r| r.get::<_, String>(0)).optional()?.as_deref() == t["made"].as_str(),
                    None => t["kind"] != "card",
                };
                if !alive {
                    lost.push(called(&t));
                    continue;
                }
                if let Some(o) = t.as_object_mut() {
                    o.shift_remove("made");
                    o.shift_remove("called");
                }
                // Nomor dashboard yang sudah dihapus bisa dipakai lagi. Yang dibuat setelah versi ini pasti bukan yang dulu dibuka kartunya.
                if let Some(n) = t["opts"]["jump"]["board"].as_i64() {
                    let there = c.query_row("SELECT 1 FROM board WHERE id = ?1 AND created_at <= ?2", params![n, at], |_| Ok(())).optional()?;
                    if let (None, Some(o)) = (there, t["opts"].as_object_mut()) {
                        o.shift_remove("jump");
                    }
                }
                kept.push(t);
            }
            v["tiles"] = json!(kept);
            v["lost"] = json!(lost);
        }
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::{Ask, Native};
    use crate::store::{Board, Card, Tile};

    fn card(id: i64, name: &str, sql: &str) -> Card {
        let ask = Ask::Native(Native { db: 1, sql: sql.into(), vars: Default::default() });
        Card { id, name: name.into(), description: None, folder_id: None, ask, viz: json!({"type": "bar"}), cols: vec![], created_at: String::new(), updated_at: String::new(), trashed_at: None }
    }
    fn tile(card_id: Option<i64>, x: i64, opts: Value) -> Tile {
        Tile { id: 0, kind: if card_id.is_some() { "card" } else { "text" }.into(), card_id, x, y: 0, w: 6, h: 4, opts }
    }
    fn board(id: i64, tiles: Vec<Tile>) -> Board {
        Board { id, name: "Papan".into(), description: None, folder_id: None, params: json!([]), tiles, created_at: String::new(), updated_at: String::new(), trashed_at: None }
    }

    #[test]
    fn only_real_changes_become_versions() {
        let s = Store::memory().unwrap();
        let id = s.save_card(&card(0, "A", "SELECT 1")).unwrap();
        s.save_card(&card(id, "A", "SELECT 1")).unwrap();
        s.move_item("card", id, None).unwrap();
        assert_eq!(s.versions("card", id).unwrap().len(), 1);
        s.save_card(&card(id, "B", "SELECT 2")).unwrap();
        let l = s.versions("card", id).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!((&l[0]["id"], &l[0]["changes"]), (&Value::Null, &json!(["name", "sql"])));
        assert_eq!((&l[1]["name"], &l[1]["changes"]), (&json!("A"), &Value::Null));
        let old = s.version("card", id, l[1]["id"].as_i64().unwrap()).unwrap();
        assert_eq!(old["ask"]["native"]["sql"], json!("SELECT 1"));
    }

    #[test]
    fn going_back_keeps_the_version_you_left() {
        let s = Store::memory().unwrap();
        let id = s.save_card(&card(0, "A", "SELECT 1")).unwrap();
        s.save_card(&card(id, "A", "SELECT 2")).unwrap();
        s.save_card(&card(id, "A", "SELECT 1")).unwrap();
        let l = s.versions("card", id).unwrap();
        let sql = |v: &Value| s.version("card", id, v["id"].as_i64().unwrap()).unwrap()["ask"]["native"]["sql"].clone();
        assert_eq!((sql(&l[1]), sql(&l[2])), (json!("SELECT 2"), json!("SELECT 1")));
    }

    #[test]
    fn old_versions_are_limited_and_leave_with_their_item() {
        let s = Store::memory().unwrap();
        let (id, other) = (s.save_card(&card(0, "A", "SELECT 0")).unwrap(), s.save_card(&card(0, "Lain", "SELECT 0")).unwrap());
        s.save_card(&card(other, "Lain", "SELECT 1")).unwrap();
        for n in 1..=KEEP + 5 {
            s.save_card(&card(id, "A", &format!("SELECT {n}"))).unwrap();
        }
        let l = s.versions("card", id).unwrap();
        assert_eq!(l.len() as i64, KEEP + 1);
        assert_eq!(s.version("card", id, l[1]["id"].as_i64().unwrap()).unwrap()["ask"]["native"]["sql"], json!(format!("SELECT {}", KEEP + 4)));
        assert_eq!(s.versions("card", other).unwrap().len(), 2);
        // Versi milik pertanyaan lain tidak bisa dibuka lewat nomor pertanyaan ini.
        let theirs = s.versions("card", other).unwrap()[1]["id"].as_i64().unwrap();
        assert!(s.version("card", id, theirs).is_err());
        s.trash("card", other, true).unwrap();
        s.purge("card", other).unwrap();
        assert_eq!(s.conn().query_row("SELECT COUNT(*) FROM version WHERE kind = 'card' AND item_id = ?1", [other], |r| r.get::<_, i64>(0)).unwrap(), 0);
        let next = s.save_card(&card(0, "Baru", "SELECT 9")).unwrap();
        assert_ne!(next, other);
        assert_eq!(s.versions("card", next).unwrap().len(), 1);
        assert!(s.versions("folder", 1).is_err());
    }

    #[test]
    fn a_board_version_knows_what_moved_and_what_is_gone() {
        let s = Store::memory().unwrap();
        let (a, b) = (s.save_card(&card(0, "Omzet", "SELECT 1")).unwrap(), s.save_card(&card(0, "Stok", "SELECT 1")).unwrap());
        let id = s.save_board(&board(0, vec![tile(Some(a), 0, json!({})), tile(Some(b), 6, json!({}))])).unwrap();
        let steps = [
            (vec![tile(Some(a), 0, json!({})), tile(Some(b), 8, json!({}))], json!(["layout"])),
            (vec![tile(Some(a), 0, json!({"maps": {"p": 1}})), tile(Some(b), 8, json!({"title": "Sisa"}))], json!(["filters", "titles"])),
            (vec![tile(Some(a), 0, json!({"maps": {"p": 1}, "jump": {"board": 9}})), tile(Some(b), 8, json!({"title": "Sisa"}))], json!(["clicks"])),
            (vec![tile(Some(a), 0, json!({"maps": {"p": 1}}))], json!(["cards"])),
            (vec![tile(Some(a), 0, json!({"maps": {"p": 1}})), tile(None, 8, json!({"text": "Catatan"}))], json!(["layout", "text"])),
        ];
        for (tiles, want) in steps {
            s.save_board(&board(id, tiles)).unwrap();
            assert_eq!(s.versions("board", id).unwrap()[0]["changes"], want);
        }
        let l = s.versions("board", id).unwrap();
        assert_eq!((l.len(), &l[1]["removed"], &l[1]["added"]), (6, &json!(["Stok"]), &json!([])));
        let first = l[5]["id"].as_i64().unwrap();
        let v = s.version("board", id, first).unwrap();
        assert_eq!((v["tiles"].as_array().unwrap().len(), &v["lost"]), (2, &json!([])));
        // Pertanyaan yang dihapus permanen tidak diganti oleh pertanyaan lain yang kebetulan memakai nomornya.
        s.conn().execute("UPDATE card SET created_at = '2020-01-01 00:00:00' WHERE id = ?1", [b]).unwrap();
        let v = s.version("board", id, first).unwrap();
        assert_eq!((v["tiles"].as_array().unwrap().len(), &v["lost"]), (1, &json!(["Stok"])));
        assert!(v["tiles"][0].get("made").is_none());
    }

    #[test]
    fn an_old_version_never_opens_another_board_by_number() {
        let s = Store::memory().unwrap();
        let c = s.save_card(&card(0, "Omzet", "SELECT 1")).unwrap();
        let from = s.save_board(&board(0, vec![])).unwrap();
        let to = s.save_board(&board(0, vec![])).unwrap();
        let link = json!({ "title": "X", "jump": { "board": to, "set": {} } });
        s.save_board(&board(from, vec![tile(Some(c), 0, link.clone())])).unwrap();
        s.save_board(&board(from, vec![tile(Some(c), 0, json!({ "title": "X" }))])).unwrap();
        let old = s.versions("board", from).unwrap()[1]["id"].as_i64().unwrap();
        let opts = || s.version("board", from, old).unwrap()["tiles"][0]["opts"].clone();
        assert_eq!(opts(), link);
        s.trash("board", to, true).unwrap();
        assert_eq!(opts(), link);
        s.purge("board", to).unwrap();
        assert_eq!(opts(), json!({ "title": "X" }));
        // Dashboard berikutnya mendapat nomor yang sama.
        assert_eq!(s.save_board(&board(0, vec![])).unwrap(), to);
        s.conn().execute("UPDATE board SET created_at = '2999-01-01 00:00:00' WHERE id = ?1", [to]).unwrap();
        assert_eq!(opts(), json!({ "title": "X" }));
    }

    #[test]
    fn swapping_places_is_a_change() {
        let s = Store::memory().unwrap();
        let (a, b) = (s.save_card(&card(0, "Omzet", "SELECT 1")).unwrap(), s.save_card(&card(0, "Stok", "SELECT 1")).unwrap());
        let note = |text: &str, x| tile(None, x, json!({ "text": text }));
        let head = |text: &str, x| Tile { kind: "heading".into(), ..note(text, x) };
        let id = s.save_board(&board(0, vec![tile(Some(a), 0, json!({})), tile(Some(b), 6, json!({})), note("Satu", 12), note("Dua", 18)])).unwrap();
        let steps = [
            (vec![tile(Some(b), 0, json!({})), tile(Some(a), 6, json!({})), note("Satu", 12), note("Dua", 18)], json!(["layout"])),
            (vec![tile(Some(b), 0, json!({})), tile(Some(a), 6, json!({})), note("Dua", 12), note("Satu", 18)], json!(["layout"])),
            (vec![tile(Some(b), 0, json!({})), tile(Some(a), 6, json!({})), note("Dua", 12), note("Tiga", 18)], json!(["text"])),
            (vec![head("Sama", 12), note("Sama", 18)], json!(["cards", "text"])),
            (vec![note("Sama", 12), head("Sama", 18)], json!(["layout"])),
        ];
        for (n, (tiles, want)) in steps.into_iter().enumerate() {
            s.save_board(&board(id, tiles)).unwrap();
            let l = s.versions("board", id).unwrap();
            assert_eq!((l.len(), &l[0]["changes"]), (n + 2, &want));
        }
    }

    #[test]
    fn tabs_are_told_apart_from_the_layout() {
        let s = Store::memory().unwrap();
        let (a, b) = (s.save_card(&card(0, "Omzet", "SELECT 1")).unwrap(), s.save_card(&card(0, "Stok", "SELECT 1")).unwrap());
        let on = |id: i64, y| Tile { y, ..tile(Some(id), 0, json!({})) };
        let tab = |id: &str, text: &str, y| Tile { kind: "heading".into(), y, w: 24, h: 1, ..tile(None, 0, json!({ "text": text, "tab": id })) };
        let id = s.save_board(&board(0, vec![on(a, 0), on(b, 4)])).unwrap();
        let steps = [
            // Dibagi: kartu yang ada jadi isi tab pertama.
            (vec![tab("t1", "Satu", 0), on(a, 1), on(b, 5), tab("t2", "Dua", 9)], json!(["tabs"])),
            (vec![tab("t1", "Satu", 0), on(a, 1), tab("t2", "Dua", 5), on(b, 6)], json!(["layout"])),
            (vec![tab("t1", "Penjualan", 0), on(a, 1), tab("t2", "Dua", 5), on(b, 6)], json!(["tabs"])),
            (vec![tab("t2", "Dua", 0), on(b, 1), tab("t1", "Penjualan", 5), on(a, 6)], json!(["tabs"])),
            // Catatan di tab pertama tidak membuat isi tab kedua tampak bergeser.
            (vec![tab("t2", "Dua", 0), on(b, 1), Tile { y: 5, ..tile(None, 0, json!({ "text": "Catatan" })) }, tab("t1", "Penjualan", 9), on(a, 10)], json!(["layout", "text"])),
            (vec![on(b, 0), Tile { y: 4, ..tile(None, 0, json!({ "text": "Catatan" })) }], json!(["tabs", "cards"])),
            (vec![tab("t1", "Sendiri", 0), on(b, 1), Tile { y: 5, ..tile(None, 0, json!({ "text": "Catatan" })) }], json!(["layout", "text"])),
        ];
        for (n, (tiles, want)) in steps.into_iter().enumerate() {
            s.save_board(&board(id, tiles)).unwrap();
            let l = s.versions("board", id).unwrap();
            assert_eq!((n, l.len(), &l[0]["changes"]), (n, n + 2, &want));
        }
    }

    /// Tilik lama menganggap tab sebagai judul biasa, jadi judulnya bisa digeser, ditinggikan, atau dihapus di sana.
    #[test]
    fn tabs_rearranged_in_an_older_release_read_the_same() {
        let head = |text: &str, tab: &str, y, h| json!({ "kind": "heading", "x": 0, "y": y, "w": 24, "h": h, "opts": { "text": text, "tab": tab } });
        let card = |id, y| json!({ "kind": "card", "card_id": id, "x": 0, "y": y, "w": 6, "h": 4, "opts": {} });
        let of = |tiles: Vec<Value>| json!({ "tiles": tiles });
        let neat = of(vec![head("Satu", "t1", 0, 1), card(1, 1), head("Dua", "t2", 5, 1), card(2, 6)]);
        let tall = of(vec![head("Satu", "t1", 0, 2), card(1, 2), head("Dua", "t2", 6, 1), card(2, 7)]);
        let above = of(vec![card(1, 0), head("Satu", "t1", 4, 1), head("Dua", "t2", 5, 1), card(2, 6)]);
        assert_eq!((changes(&tall, &neat), changes(&above, &neat)), (vec![], vec![]));
    }

    #[test]
    fn a_single_tab_left_by_an_older_release_is_a_plain_heading() {
        let head = |opts: Value, y| json!({ "kind": "heading", "x": 0, "y": y, "w": 24, "h": 1, "opts": opts });
        let left = json!({ "tiles": [head(json!({ "text": "Satu", "tab": "t1" }), 0)] });
        let plain = json!({ "tiles": [head(json!({ "text": "Satu" }), 0)] });
        let split = json!({ "tiles": [head(json!({ "text": "Tab 1", "tab": "t1" }), 0), head(json!({ "text": "Satu" }), 1), head(json!({ "text": "Tab 2", "tab": "t2" }), 2)] });
        assert_eq!((changes(&left, &plain), changes(&left, &split)), (vec![], vec!["tabs"]));
    }

    #[test]
    fn versions_of_slides_tell_what_changed() {
        let slide = |id: &str, text: &str| json!({ "id": id, "els": [{ "t": "text", "runs": [text] }], "notes": "" });
        let of = |l: Vec<Value>| json!({ "name": "Rapat", "body": { "template": "nila", "slides": l } });
        let was = of(vec![slide("a", "Satu"), slide("b", "Dua")]);
        assert_eq!(changes(&was, &of(vec![slide("b", "Dua"), slide("a", "Satu")])), ["order"]);
        assert_eq!(changes(&was, &of(vec![slide("a", "Satu"), slide("b", "Tiga"), slide("c", "")])), ["slides", "content"]);
        let mut now = was.clone();
        now["body"]["slides"][0]["notes"] = json!("Mulai dari sini");
        now["body"]["slides"][1]["picked"] = json!({ "p": { "op": "=", "args": ["Dago"] } });
        now["body"]["template"] = json!("bata");
        assert_eq!(changes(&was, &now), ["template", "filters", "notes"]);
        assert!(changes(&was, &was.clone()).is_empty());
    }

    #[test]
    fn data_from_before_versions_still_opens() {
        let path = std::env::temp_dir().join(format!("tilik-versions-{}.db", std::process::id()));
        let id = {
            let s = Store::open(&path).unwrap();
            s.conn().execute_batch("DROP TABLE version").unwrap();
            s.save_card(&card(0, "A", "SELECT 1")).unwrap()
        };
        let s = Store::open(&path).unwrap();
        s.save_card(&card(id, "A", "SELECT 2")).unwrap();
        assert_eq!(s.versions("card", id).unwrap().len(), 2);
        drop(s);
        for end in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{end}", path.display()));
        }
    }
}
