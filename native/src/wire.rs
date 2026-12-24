//! Hubungan filter dashboard: ke kolom tiap kartu, ke filter lain, dan ke dashboard yang dibuka saat kartunya diklik.
//! Pasangannya di web: guess di board.js, meet di model.js, dan jump.js.
use crate::data::{Card, Col, Picked, Res, Tile, filled};
use crate::drill::{day_of, same_ref};
use crate::query::{Book, Pick, columns_of, list};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub type Books = HashMap<i64, Rc<Book>>;

fn text<'a>(p: &'a Value, k: &str) -> &'a str {
    p[k].as_str().unwrap_or_default()
}

/// Tebak kolom yang disaring untuk sebuah kartu: {col} atau {var}.
pub fn guess(p: &Value, card: &Card, b: &Book) -> Option<Value> {
    let (field, date) = (p["field"].as_i64(), p["type"] == "date");
    if p["type"] == "unit" {
        return None;
    }
    if let Some(vars) = card.ask["native"].as_object().map(|n| &n["vars"]) {
        let vars: Vec<(&String, &Value)> = vars.as_object().into_iter().flatten().collect();
        let of = |v: &Value| v["field"].as_i64().filter(|_| v["type"] == "field").and_then(|f| b.field(f)).map(|(_, f)| f);
        let named = |k: &str, v: &Value| [k, v["label"].as_str().unwrap_or(k)].iter().any(|s| s.to_lowercase() == text(p, "name").to_lowercase());
        let at = vars.iter().find(|(_, v)| field.is_some() && v["type"] == "field" && v["field"].as_i64() == field)
            .or_else(|| vars.iter().find(|(_, v)| date && of(v).is_some_and(|f| Pick::of(Value::Null, f).is_time())))
            .or_else(|| vars.iter().find(|(k, v)| !date && v["type"] != "date" && named(k, v)))?;
        return Some(json!({ "var": at.0 }));
    }
    let q = &card.ask["query"];
    let groups = columns_of(q, b, &Default::default());
    let col = if field.is_some() {
        let all = || groups.iter().flat_map(|g| &g.items).filter(|c| c.r["field"].as_i64() == field);
        all().find(|c| c.r["via"].is_null()).or_else(|| all().next())?.r.clone()
    } else if date {
        let used = list(q, "groups").iter().find(|g| !g["bucket"].is_null()).map(|g| g["col"].clone());
        used.or_else(|| {
            let near = groups.iter().take(1).chain(groups.iter().filter(|g| !g.linked));
            near.flat_map(|g| &g.items).find(|c| c.is_time()).map(|c| c.r.clone())
        })?
    } else {
        return None;
    };
    Some(json!({ "col": col }))
}

/// Tabel dan relasi yang sudah dipakai kartu, supaya filter yang saling terhubung ikut jalan yang sama.
#[derive(Default)]
pub struct Like {
    tables: HashSet<i64>,
    vias: HashSet<i64>,
}
pub fn like(tiles: &[Tile]) -> Like {
    let mut out = Like::default();
    for t in tiles {
        if let Some(c) = &t.card {
            let q = &c.ask["query"];
            out.tables.extend(std::iter::once(&q["source"]).chain(list(q, "joins").iter().map(|j| &j["source"])).filter_map(|s| s["table"].as_i64()));
        }
        out.vias.extend(t.opts["maps"].as_object().into_iter().flatten().filter_map(|(_, m)| m["col"]["via"].as_i64()));
    }
    out
}
#[derive(Debug, PartialEq)]
pub struct Meet {
    table: i64,
    joins: Vec<Value>,
    cols: Vec<Value>,
}
/// Tabel tempat beberapa kolom bertemu lewat relasi, misalnya pesanan untuk nama cabang dan kota pelanggan.
/// Tabel milik kolom pertama didahulukan karena isinya paling lengkap, lalu yang jalannya paling pendek.
pub fn meet(b: &Book, ids: &[i64], like: &Like) -> Option<Meet> {
    let want: Vec<i64> = ids.iter().map(|id| b.field(*id).map(|x| x.0.id)).collect::<Option<_>>()?;
    let links: HashMap<i64, Vec<(i64, i64)>> = b.tables.iter().map(|t| {
        let mut out: Vec<(i64, i64)> = t.fields.iter().filter_map(|f| Some((f.id, b.field(f.fk_field?)?.0.id))).collect();
        out.sort_by_key(|(f, _)| !like.vias.contains(f));
        (t.id, out)
    }).collect();
    // Jalan terpendek dari satu tabel ke tabel lain, berupa deretan kolom relasinya.
    let reach = |from: i64| {
        let mut ways: HashMap<i64, Vec<i64>> = HashMap::from([(from, vec![])]);
        let (mut line, mut i) = (vec![from], 0);
        while i < line.len() {
            let way = ways[&line[i]].clone();
            for (f, to) in links[&line[i]].iter().filter(|_| way.len() < 3) {
                if !ways.contains_key(to) {
                    ways.insert(*to, way.iter().copied().chain([*f]).collect());
                    line.push(*to);
                }
            }
            i += 1;
        }
        want.iter().all(|t| ways.contains_key(t)).then_some(ways)
    };
    let (table, ways) = match reach(*want.first()?) {
        Some(w) => (want[0], w),
        None => {
            // Dua kali lipat supaya setengah langkah bisa dihitung tanpa pecahan.
            let cost = |t: i64, ways: &HashMap<i64, Vec<i64>>| want.iter().map(|w| ways[w].len() as i64 * 2).sum::<i64>() - like.tables.contains(&t) as i64;
            b.tables.iter().filter_map(|t| Some((t.id, reach(t.id)?))).min_by_key(|(t, w)| cost(*t, w))?
        }
    };
    let mut joins: Vec<Value> = Vec::new();
    // Relasi terakhir digabung sendiri oleh mesin lewat `via`. Yang sebelumnya harus digabung di sini.
    let mut join = |way: &[i64]| {
        let mut last = None::<String>;
        for (i, f) in way.iter().enumerate() {
            let alias = format!("j{}", way[..=i].iter().map(i64::to_string).collect::<Vec<_>>().join("_"));
            if !joins.iter().any(|j| j["alias"] == alias.as_str())
                && let Some((t, key)) = b.field(*f).and_then(|x| b.field(x.1.fk_field?)) {
                let mut left = json!({ "field": f });
                if let Some(l) = &last {
                    left["join"] = l.as_str().into();
                }
                joins.push(json!({ "alias": alias, "source": { "table": t.id }, "kind": "left", "on": [{ "left": left, "right": { "field": key.id } }], "show": false }));
            }
            last = Some(alias);
        }
        last
    };
    let cols = ids.iter().zip(&want).map(|(id, t)| {
        let mut col = json!({ "field": id });
        if let Some((via, rest)) = ways[t].split_last() {
            col["via"] = (*via).into();
            if let Some(j) = join(rest) {
                col["join"] = j.into();
            }
        }
        col
    }).collect();
    Some(Meet { table, joins, cols })
}

/// Filter lain yang menyempitkan pilihan sebuah filter: namanya, dan batas yang dikirim ke mesin.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Within {
    pub names: Vec<String>,
    pub from: Value,
}
/// Database yang punya kolom ini.
pub fn home_of(books: &Books, field: i64) -> Option<&Rc<Book>> {
    books.values().find(|b| b.field(field).is_some())
}
fn by<'a>(p: &Value, params: &'a [Value]) -> Vec<&'a Value> {
    params.iter().filter(|x| list(p, "by").contains(&x["id"])).collect()
}
/// Batas pilihan tiap filter, untuk yang punya filter lain yang sedang terisi.
pub fn within(params: &[Value], picked: &Picked, books: &Books, like: &Like) -> HashMap<String, Rc<Within>> {
    params.iter().filter_map(|p| {
        let by: Vec<&Value> = by(p, params).into_iter().filter(|x| picked.get(text(x, "id")).is_some_and(filled)).collect();
        let field = p["field"].as_i64().filter(|_| !by.is_empty())?;
        let ids: Vec<i64> = std::iter::once(Some(field)).chain(by.iter().map(|x| x["field"].as_i64())).collect::<Option<_>>()?;
        let at = meet(home_of(books, field)?, &ids, like)?;
        let filters: Vec<Value> = by.iter().zip(&at.cols[1..]).map(|(x, col)| {
            let v = &picked[text(x, "id")];
            json!({ "col": col, "op": v["op"], "args": v["args"] })
        }).collect();
        let names = by.iter().map(|x| text(x, "name").to_string()).collect();
        Some((text(p, "id").to_string(), Rc::new(Within { names, from: json!({ "table": at.table, "joins": at.joins, "col": at.cols[0], "filters": filters }) })))
    }).collect()
}
/// Filter lain yang bisa menyempitkan pilihan p: filternya, sudah dipakai, dan kolomnya bertemu di sebuah tabel.
pub fn kin<'a>(p: &Value, params: &'a [Value], books: &Books, like: &Like) -> Vec<(&'a Value, bool, bool)> {
    let Some((field, b)) = p["field"].as_i64().and_then(|f| Some((f, home_of(books, f)?))) else { return Vec::new() };
    let used = by(p, params);
    params.iter().filter(|x| x["id"] != p["id"] && !x["field"].is_null()).map(|x| {
        let on = used.contains(&x);
        let ids: Vec<i64> = std::iter::once(field).chain(used.iter().chain([&x]).filter_map(|x| x["field"].as_i64())).collect();
        (x, on, on || meet(b, &ids, like).is_some())
    }).collect()
}
/// Lepas satu filter dari daftar yang menyempitkan filter lain.
pub fn unlink(p: &mut Value, id: &Value) {
    let left: Vec<Value> = list(p, "by").iter().filter(|x| *x != id).cloned().collect();
    if left.is_empty() { crate::query::unset(p, "by") } else { p["by"] = left.into() }
}

// Klik pada kartu yang membuka dashboard lain

/// Yang bisa mengisi satu filter di dashboard tujuan. good: pantas dipilih tanpa ditanya.
#[derive(Debug, PartialEq)]
pub struct From {
    pub from: Value,
    pub label: String,
    pub good: bool,
}
const UNITS: [&str; 5] = ["day", "week", "month", "quarter", "year"];
/// Tanggal di satu kolom hasil SQL. None kalau isinya bukan tanggal.
fn days(c: &Col, i: usize, rows: &[Vec<Value>]) -> Option<Vec<String>> {
    let all: Vec<&Value> = rows.iter().map(|r| &r[i]).filter(|v| !v.is_null()).collect();
    let out: Vec<Option<String>> = all.iter().map(|v| day_of(v)).collect();
    if c.is_time() {
        return Some(out.into_iter().flatten().collect());
    }
    (c.ty == "text" && !all.is_empty()).then(|| out.into_iter().collect())?
}
/// Hasil SQL tidak menyebut satuan waktunya, jadi dikira dari isinya: kalau semuanya tanggal 1, itu bulan.
fn unit_in(days: &[String]) -> &'static str {
    let ends = |t: &str| days.iter().all(|d| d.ends_with(t));
    match days.iter().collect::<HashSet<_>>().len() {
        0 | 1 => "day",
        _ if ends("-01-01") => "year",
        _ if ends("-01") => "month",
        _ => "day",
    }
}
pub fn sources(p: &Value, res: Option<&Res>, params: &[Value]) -> Vec<From> {
    let (date, number) = (p["type"] == "date", p["type"] == "number");
    let low = |s: &str| s.trim().to_lowercase();
    let mut out = Vec::new();
    for (res, (i, c)) in res.into_iter().filter(|_| p["type"] != "unit").flat_map(|r| r.cols.iter().enumerate().map(move |c| (r, c))) {
        if !c.role("dim") && !c.role("raw") {
            continue;
        }
        let label = format!("Clicked {}", c.label);
        if c.r.is_object() {
            let fits = if date { c.is_time() } else if number { c.is_num() && c.bucket.is_none() } else { !c.is_time() && c.bucket.is_none() };
            if fits {
                let mut from = json!({ "col": c.r });
                if let Some(b) = &c.bucket {
                    from["bucket"] = b.as_str().into();
                }
                let good = if p["field"].is_null() { date && !c.bucket.as_ref().is_some_and(|b| b.contains("_of_")) } else { p["field"].as_i64() == c.field_id };
                out.push(From { from, label, good });
            }
        } else if let Some(days) = date.then(|| days(c, i, &res.rows)).flatten() {
            let unit = unit_in(&days);
            out.extend(UNITS.iter().map(|u| From { from: json!({ "name": c.name, "unit": u }), label: format!("{label} ({u})"), good: *u == unit }));
        } else if if number { c.is_num() } else { !date && !c.is_time() } {
            out.push(From { from: json!({ "name": c.name }), label, good: [&c.name, &c.label].iter().any(|x| low(x) == low(text(p, "name"))) });
        }
    }
    let same = |x: &Value| date || p["type"] == "unit" || if x["field"].is_null() || p["field"].is_null() { low(text(x, "name")) == low(text(p, "name")) } else { x["field"] == p["field"] };
    out.extend(params.iter().filter(|x| x["type"] == p["type"]).map(|x| From { from: json!({ "param": x["id"] }), label: format!("{} filter from here", text(x, "name")), good: same(x) }));
    out
}
/// Isi awal semua filter di dashboard tujuan.
pub fn carry(goal: &[Value], res: Option<&Res>, params: &[Value]) -> Value {
    let set: Map<String, Value> = goal.iter().filter_map(|p| Some((text(p, "id").to_string(), sources(p, res, params).into_iter().find(|x| x.good)?.from))).collect();
    set.into()
}
/// Asal yang sama, walau urutan tulisannya berbeda.
pub fn same_from(a: &Value, b: &Value) -> bool {
    a == b || a["col"].is_object() && same_ref(&a["col"], &b["col"]) && a["bucket"] == b["bucket"]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Schema;

    /// Pesanan milik cabang dan pelanggan, dan pelanggan tinggal di sebuah kota.
    fn book() -> Book {
        let f = |id: i64, label: &str, ty: &str, fk: Value| json!({ "id": id, "name": label.to_lowercase(), "label": label, "ty": ty, "fk_field": fk });
        let t = |id: i64, label: &str, fields: Vec<Value>| json!({ "id": id, "name": label.to_lowercase(), "label": label, "fields": fields });
        let s: Schema = serde_json::from_value(json!({ "source": { "id": 1 }, "tables": [
            t(1, "Orders", vec![f(10, "ID", "int", json!(null)), f(11, "Date", "date", json!(null)), f(12, "Branch ID", "int", json!(20)), f(13, "Customer ID", "int", json!(30))]),
            t(2, "Branches", vec![f(20, "ID", "int", json!(null)), f(21, "Branch", "text", json!(null))]),
            t(3, "Customers", vec![f(30, "ID", "int", json!(null)), f(31, "Name", "text", json!(null)), f(32, "City ID", "int", json!(40))]),
            t(4, "Cities", vec![f(40, "ID", "int", json!(null)), f(41, "City", "text", json!(null))]),
            t(5, "Notes", vec![f(50, "Note", "text", json!(null))]),
        ] })).unwrap();
        Book::new(s)
    }

    #[test]
    fn a_new_filter_finds_its_column_on_each_card() {
        let b = book();
        let card = |ask: Value| Card { ask, ..Card::default() };
        let orders = card(json!({ "query": { "db": 1, "source": { "table": 1 } } }));
        assert_eq!(guess(&json!({ "type": "date", "name": "Time" }), &orders, &b), Some(json!({ "col": { "field": 11 } })));
        assert_eq!(guess(&json!({ "type": "text", "name": "Branch", "field": 21 }), &orders, &b), Some(json!({ "col": { "field": 21, "via": 12 } })));
        assert_eq!(guess(&json!({ "type": "text", "name": "Note", "field": 50 }), &orders, &b), None);
        assert_eq!(guess(&json!({ "type": "unit", "name": "Time unit" }), &orders, &b), None);
        let sql = card(json!({ "native": { "vars": { "city": { "type": "text", "label": "Kota" }, "when": { "type": "field", "field": 11 }, "x": { "type": "field", "field": 21 } } } }));
        let var = |p: Value| guess(&p, &sql, &b).map(|m| m["var"].as_str().unwrap().to_string());
        assert_eq!(var(json!({ "type": "date", "name": "Time" })).as_deref(), Some("when"));
        assert_eq!(var(json!({ "type": "text", "name": "kota" })).as_deref(), Some("city"));
        assert_eq!(var(json!({ "type": "text", "name": "Branch", "field": 21 })).as_deref(), Some("x"));
    }

    #[test]
    fn two_columns_meet_in_the_table_between_them() {
        let (b, none) = (book(), Like::default());
        assert_eq!(meet(&b, &[21, 41], &none), Some(Meet { table: 1, joins: vec![json!({ "alias": "j13", "source": { "table": 3 }, "kind": "left", "on": [{ "left": { "field": 13 }, "right": { "field": 30 } }], "show": false })], cols: vec![json!({ "field": 21, "via": 12 }), json!({ "field": 41, "via": 32, "join": "j13" })] }));
        // Nama pelanggan dan kotanya sudah bertemu di tabel pelanggan.
        assert_eq!(meet(&b, &[31, 41], &none).map(|m| (m.table, m.joins.len())), Some((3, 0)));
        assert_eq!(meet(&b, &[21, 50], &none), None);
        let params = [json!({ "id": "branch", "name": "Branch", "field": 21, "by": ["city"] }), json!({ "id": "city", "name": "City", "field": 41 }), json!({ "id": "note", "name": "Note", "field": 50 })];
        let books = Books::from([(1, Rc::new(b))]);
        assert!(within(&params, &Picked::new(), &books, &none).is_empty());
        let got = within(&params, &Picked::from([("city".into(), json!({ "op": "=", "args": ["Solo"] }))]), &books, &none);
        assert_eq!((&got["branch"].names, &got["branch"].from["filters"][0]["args"]), (&vec!["City".to_string()], &json!(["Solo"])));
        assert_eq!(kin(&params[0], &params, &books, &none).iter().map(|k| (k.1, k.2)).collect::<Vec<_>>(), [(true, true), (false, false)]);
        let mut p = params[0].clone();
        unlink(&mut p, &json!("city"));
        assert_eq!(p, json!({ "id": "branch", "name": "Branch", "field": 21 }));
    }

    #[test]
    fn a_link_fills_the_filters_that_clearly_match() {
        let res: Res = serde_json::from_value(json!({ "cols": [{ "name": "m", "label": "Month", "ty": "text", "role": "dim" }, { "name": "city", "label": "City", "ty": "text", "role": "dim" }, { "name": "n", "label": "Count", "ty": "int", "role": "metric" }],
            "rows": [["2026-01", "Bali", 4], ["2026-02", "Solo", 1]] })).unwrap();
        let goal = [json!({ "id": "t", "type": "date", "name": "Time" }), json!({ "id": "c", "type": "text", "name": " city" }), json!({ "id": "b", "type": "text", "name": "Branch" })];
        let here = [json!({ "id": "x", "type": "text", "name": "Branch" })];
        assert_eq!(carry(&goal, Some(&res), &here), json!({ "t": { "name": "m", "unit": "month" }, "c": { "name": "city" }, "b": { "param": "x" } }));
        assert_eq!(sources(&goal[0], Some(&res), &here).iter().map(|x| x.label.as_str()).collect::<Vec<_>>()[..2], ["Clicked Month (day)", "Clicked Month (week)"]);
        let col: Res = serde_json::from_value(json!({ "cols": [{ "name": "a", "label": "Date", "ty": "date", "role": "dim", "r": { "field": 11 }, "field_id": 11, "bucket": "month" }] })).unwrap();
        assert_eq!(carry(&goal[..1], Some(&col), &[]), json!({ "t": { "col": { "field": 11 }, "bucket": "month" } }));
    }
}
