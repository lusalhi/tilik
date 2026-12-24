//! Dari titik yang diklik ke data di baliknya, atau ke dashboard lain. Pasangannya di web: model.js dan jump.js.
use crate::data::{Card, Col, Picked, Res, filled};
use crate::plot::Dot;
use serde_json::{Map, Value, json};

const FINER: [(&str, &str); 6] = [("year", "quarter"), ("quarter", "month"), ("month", "week"), ("week", "day"), ("day", "hour"), ("hour", "minute")];

/// Rujukan kolom yang sama, walau ada bagian yang tidak ditulis.
pub fn same_ref(a: &Value, b: &Value) -> bool {
    let low = |v: &Value| v["custom"].as_str().map(str::to_lowercase);
    a.is_object() && b.is_object() && ["field", "via", "join", "src"].iter().all(|k| a[*k] == b[*k]) && low(a) == low(b)
}
/// Filter yang menunjuk tepat ke satu nilai kelompok.
pub fn pin(c: &Col, v: &Value) -> Value {
    let (op, args) = match (&c.bucket, c.bin_width) {
        _ if v.is_null() => ("is_null", json!([])),
        (Some(b), _) if b.contains("_of_") => ("part", json!([b, [v]])),
        (Some(b), _) => ("bucket", json!([b, v])),
        (_, Some(w)) => ("bin", json!([crate::format::number(v), w])),
        _ if c.is_time() => {
            let t: String = v.as_str().unwrap_or_default().replace(' ', "T").chars().take(16).collect();
            ("between", json!([t, t]))
        }
        _ => ("=", json!([v])),
    };
    json!({ "col": c.r, "op": op, "args": args })
}

/// Pertanyaan sebuah kartu, lengkap dengan saringan dashboard yang berlaku untuknya.
pub fn merged(card: &Card, body: &Value) -> Value {
    if !card.ask["query"].is_object() {
        return card.ask.clone();
    }
    let mut q = card.ask["query"].clone();
    let more = body["filters"].as_array().cloned().unwrap_or_default();
    if !more.is_empty() {
        add_filters(&mut q, more);
    }
    if let Some(u) = body["unit"].as_str() {
        for g in q["groups"].as_array_mut().into_iter().flatten() {
            if g["bucket"].as_str().is_some_and(|b| !b.contains("_of_")) {
                g["bucket"] = u.into();
            }
        }
    }
    json!({ "query": q })
}
fn add_filters(q: &mut Value, more: Vec<Value>) {
    let had = q["filters"].as_array().cloned().unwrap_or_default();
    q["filters"] = had.into_iter().chain(more).collect();
}

pub struct Way {
    pub name: String,
    pub icon: &'static str,
    pub ask: Value,
    pub viz: Value,
}
/// Pilihan penelusuran untuk satu titik.
pub fn ways(ask: &Value, res: &Res, dot: &Dot) -> Vec<Way> {
    if !ask["query"].is_object() {
        return Vec::new();
    }
    let dims: Vec<(&Col, &Value)> = dot.dims.iter().map(|(i, v)| (&res.cols[*i], v)).collect();
    let mut base = ask["query"].clone();
    add_filters(&mut base, dims.iter().filter(|d| d.0.r.is_object()).map(|d| pin(d.0, d.1)).collect());
    let mut rows = base.clone();
    if let Some(o) = rows.as_object_mut() {
        ["aggs", "groups", "having", "sort", "limit", "columns", "compare"].iter().for_each(|k| _ = o.remove(*k));
    }
    let mut out = vec![Way { name: "View the rows".into(), icon: "rows", ask: json!({ "query": rows }), viz: json!({ "type": "table" }) }];
    let finer = |c: &Col| FINER.iter().find(|f| Some(f.0) == c.bucket.as_deref()).map(|f| f.1);
    if let Some((c, finer)) = dims.iter().filter(|d| !d.1.is_null()).find_map(|d| Some((d.0, finer(d.0)?)))
        && !(c.ty == "date" && finer == "hour")
    {
        for g in base["groups"].as_array_mut().into_iter().flatten() {
            if same_ref(&g["col"], &c.r) && g["bucket"].as_str() == c.bucket.as_deref() {
                g["bucket"] = finer.into();
            }
        }
        out.push(Way { name: format!("Break down by {finer}"), icon: "zoom", ask: json!({ "query": base }), viz: json!({}) });
    }
    out
}

/// Alamat halaman pertanyaan sementara di antarmuka web. Isinya ikut di alamatnya.
pub fn ask_url(ask: &Value, viz: &Value) -> String {
    let mut ask = ask.clone();
    if let Some(q) = ask.get_mut("query").and_then(Value::as_object_mut) {
        q.retain(|k, v| match k.as_str() {
            "joins" | "custom" | "filters" | "aggs" | "groups" | "having" | "sort" => v.as_array().is_some_and(|a| !a.is_empty()),
            "limit" => v.as_f64().is_some_and(|n| n > 0.0),
            "columns" | "compare" => !v.is_null(),
            _ => true,
        });
    }
    format!("/ask/new#{}", pack(&json!({ "ask": ask, "viz": if viz.is_null() { json!({}) } else { viz.clone() } })))
}
pub fn pack(v: &Value) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    v.to_string().as_bytes().chunks(3).flat_map(|c| {
        let n = c.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - c.len()));
        (0..=c.len()).map(move |i| ABC[(n >> (18 - 6 * i) & 63) as usize] as char)
    }).collect()
}

/// Filter dashboard yang bisa diisi dengan titik yang diklik: nomor filternya, namanya, dan isinya.
pub fn fills(params: &[Value], maps: &Value, res: &Res, dot: &Dot) -> Vec<(String, String, Value)> {
    dot.dims.iter().flat_map(|(i, v)| {
        let c = &res.cols[*i];
        params.iter().filter(move |p| {
            let map = &maps[p["id"].as_str().unwrap_or_default()]["col"];
            p["type"] != "unit" && if p["field"].is_null() { p["type"] == "date" && same_ref(map, &c.r) } else { p["field"].as_i64() == c.field_id && c.field_id.is_some() }
        }).map(move |p| {
            let f = pin(c, v);
            (p["id"].as_str().unwrap_or_default().to_string(), p["name"].as_str().unwrap_or_default().to_string(), json!({ "op": f["op"], "args": f["args"] }))
        })
    }).collect()
}

/// Tanggal dari hasil SQL. Banyak database menulisnya sebagai teks, misalnya "2026-12" atau "2026-12-24".
fn day_of(v: &Value) -> Option<String> {
    let s = v.as_str()?;
    let digits = |from: usize, to: usize| s.get(from..to).is_some_and(|t| t.bytes().all(|b| b.is_ascii_digit()));
    if !(digits(0, 4) && s.get(4..5) == Some("-") && digits(5, 7)) {
        return None;
    }
    let long = s.get(7..8) == Some("-") && digits(8, 10);
    let end = if long { 10 } else { 7 };
    (!s[end..].starts_with(|c: char| c.is_ascii_digit())).then(|| if long { s[..10].to_string() } else { format!("{}-01", &s[..7]) })
}
/// Syarat untuk satu nilai yang diklik.
fn only(c: &Col, v: &Value, unit: Option<&str>) -> Option<Value> {
    if v.is_null() || c.r.is_object() && (c.bucket.is_some() || c.bin_width.is_some()) {
        let f = pin(c, v);
        return Some(json!({ "op": f["op"], "args": f["args"] }));
    }
    if unit.is_some() || c.is_time() {
        let d = day_of(v)?;
        return Some(match unit.filter(|u| *u != "day") {
            Some(u) => json!({ "op": "bucket", "args": [u, d] }),
            None => json!({ "op": "on", "args": [d] }),
        });
    }
    Some(json!({ "op": "=", "args": [v] }))
}
/// Isi filter di dashboard tujuan. row: baris tabel yang diklik. Filter yang sedang kosong tetap disebut, supaya nilai bawaan di sana tidak dipakai.
pub fn leap(jump: &Value, dot: &Dot, row: Option<&[Value]>, res: &Res, params: &[Value], picked: &Picked) -> Picked {
    let near: Vec<&[Value]> = match row {
        Some(r) => vec![r],
        None => res.rows.iter().map(Vec::as_slice).filter(|r| dot.dims.iter().all(|(i, v)| r[*i] == *v)).collect(),
    };
    let place = |s: &Value| match s["name"].as_str() {
        Some(n) => res.cols.iter().position(|c| c.name == n),
        None => {
            let of = |exact: bool| res.cols.iter().position(|c| same_ref(&c.r, &s["col"]) && (!exact || c.bucket.as_deref() == s["bucket"].as_str()));
            of(true).or_else(|| of(false))
        }
    };
    let none = Map::new();
    jump["set"].as_object().unwrap_or(&none).iter().filter_map(|(id, s)| {
        let v = if let Some(from) = s["param"].as_str() {
            params.iter().find(|p| p["id"] == from)?;
            picked.get(from).filter(|v| filled(v)).cloned().unwrap_or(Value::Null)
        } else {
            let i = place(s)?;
            let hit = dot.dims.iter().find(|d| d.0 == i).map(|d| &d.1);
            let v = hit.or_else(|| near.first().filter(|f| near.iter().all(|r| r[i] == f[i])).map(|f| &f[i]))?;
            only(&res.cols[i], v, s["unit"].as_str())?
        };
        Some((id.clone(), v))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn res() -> Res {
        serde_json::from_value(json!({ "cols": [{ "name": "m", "ty": "date", "role": "dim", "bucket": "month", "r": { "field": 1 }, "field_id": 1 }, { "name": "c", "ty": "text", "role": "dim", "r": { "field": 2 }, "field_id": 2 }, { "name": "n", "ty": "int", "role": "metric" }],
            "rows": [["2026-01-01", "Bali", 4], ["2026-01-01", "Solo", 1], ["2026-02-01", "Bali", 3]] })).unwrap()
    }

    #[test]
    fn a_clicked_point_leads_to_its_rows() {
        let ask = json!({ "query": { "db": 1, "aggs": [{ "fn": "count" }], "groups": [{ "col": { "field": 1 }, "bucket": "month" }], "filters": [] } });
        let dot = Dot { dims: vec![(0, json!("2026-01-01"))], metric: None };
        let w = ways(&ask, &res(), &dot);
        assert_eq!(w[0].ask, json!({ "query": { "db": 1, "filters": [{ "col": { "field": 1 }, "op": "bucket", "args": ["month", "2026-01-01"] }] } }));
        assert_eq!((w[1].name.as_str(), &w[1].ask["query"]["groups"][0]["bucket"]), ("Break down by week", &json!("week")));
        assert!(ways(&json!({ "native": {} }), &res(), &dot).is_empty());
    }

    #[test]
    fn links_carry_the_clicked_value_and_the_filters() {
        let jump = json!({ "board": 4, "set": { "a": { "col": { "field": 1 }, "bucket": "month" }, "b": { "col": { "field": 2 } }, "c": { "param": "x" }, "d": { "param": "gone" } } });
        let dot = Dot { dims: vec![(0, json!("2026-02-01"))], metric: None };
        let got = leap(&jump, &dot, None, &res(), &[json!({ "id": "x" })], &Picked::new());
        assert_eq!(got, Picked::from([("a".into(), json!({ "op": "bucket", "args": ["month", "2026-02-01"] })), ("b".into(), json!({ "op": "=", "args": ["Bali"] })), ("c".into(), Value::Null)]));
        // Di bulan Januari kotanya ada dua, jadi tidak bisa ditebak.
        let dot = Dot { dims: vec![(0, json!("2026-01-01"))], metric: None };
        assert!(!leap(&jump, &dot, None, &res(), &[], &Picked::new()).contains_key("b"));
    }

    #[test]
    fn addresses_are_read_by_the_web_page() {
        assert_eq!(pack(&json!("a")), "ImEi");
        assert_eq!(pack(&json!("ab")), "ImFiIg");
        assert_eq!(pack(&json!("abc")), "ImFiYyI");
        assert_eq!((day_of(&json!("2026-12")), day_of(&json!("2026-12-24 10:00")), day_of(&json!("2026-123"))), (Some("2026-12-01".into()), Some("2026-12-24".into()), None));
    }
}
