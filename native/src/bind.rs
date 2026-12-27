//! Hubungan filter dashboard dengan kartu dan dengan filter lain, dihitung dari isi dashboardnya saja.
//! Berkas ini juga dipakai mesinnya. Penerima tautan dashboard hanya mengirim nomor kartu dan isi filternya, lalu mesinnya yang menyusun permintaannya.
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Isi filter dashboard, menurut nama filternya.
pub type Picked = BTreeMap<String, Value>;
pub fn filled(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::String(s) => !s.is_empty(),
        Value::Object(o) => o.get("op").is_some(),
        _ => true,
    }
}
pub fn text<'a>(p: &'a Value, k: &str) -> &'a str {
    p[k].as_str().unwrap_or_default()
}
fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map_or(&[], Vec::as_slice)
}

/// Pertanyaan yang angkanya jadi garis target, dan kolomnya.
pub fn wanted(viz: &Value) -> Option<Value> {
    let (g, plot) = (&viz["goal"], viz["type"].as_str().is_none_or(|t| ["line", "area", "bar", "combo", "number", "gauge"].contains(&t)));
    (plot && g["card"].is_i64()).then(|| json!({ "card": g["card"], "col": g["col"] }))
}

/// Cara sebuah filter sampai ke satu kartu.
pub enum Reach<'a> {
    /// Satuan waktu sumbunya.
    Unit,
    Col(&'a Value),
    /// Variabel SQL yang menyaring sebuah kolom.
    Field(&'a str),
    Var(&'a str),
    /// Tidak berpengaruh, dan tidak perlu diberitahukan.
    Idle,
}
/// None: filternya tidak dihubungkan ke kartu ini.
pub fn reach<'a>(ask: &Value, maps: &'a Value, p: &Value) -> Option<Reach<'a>> {
    if p["type"] == "unit" {
        let running = list(&ask["query"], "groups").iter().any(|g| g["bucket"].as_str().is_some_and(|b| !b.contains("_of_")));
        return Some(if running { Reach::Unit } else { Reach::Idle });
    }
    let map = &maps[text(p, "id")];
    if !map["col"].is_null() {
        return Some(Reach::Col(&map["col"]));
    }
    let name = map["var"].as_str()?;
    Some(match ask["native"]["vars"][name]["type"].as_str() {
        Some("field") => Reach::Field(name),
        Some(_) => Reach::Var(name),
        None => Reach::Idle,
    })
}
/// Permintaan untuk satu kartu, lengkap dengan saringan dashboard yang berlaku untuknya.
/// Yang kedua: nama filter yang tidak berpengaruh ke kartu ini.
pub fn asked(ask: &Value, viz: &Value, maps: &Value, params: &[Value], picked: &Picked) -> (Value, Vec<String>) {
    let (mut filters, mut vars, mut unit, mut missed) = (Vec::new(), Map::new(), None, Vec::new());
    for p in params {
        let Some(v) = picked.get(text(p, "id")).filter(|v| filled(v)) else { continue };
        match reach(ask, maps, p) {
            None => missed.push(text(p, "name").to_string()),
            Some(Reach::Idle) => {}
            Some(Reach::Unit) => unit = Some(v.clone()),
            Some(Reach::Col(col)) => filters.push(json!({ "col": col, "op": v["op"], "args": v["args"] })),
            Some(Reach::Field(name)) => _ = vars.insert(name.into(), v.clone()),
            Some(Reach::Var(name)) => match list(v, "args") {
                [a, ..] if a.is_object() || a.is_array() => {}
                [] => {}
                [a] => _ = vars.insert(name.into(), a.clone()),
                all => _ = vars.insert(name.into(), all.into()),
            },
        }
    }
    let mut body = json!({ "ask": ask, "filters": filters, "vars": vars });
    if let Some(g) = wanted(viz) {
        body["goal"] = g;
    }
    if let Some(u) = unit {
        body["unit"] = u;
    }
    (body, missed)
}

/// Tabel, kolom, dan relasi sebuah database, secukupnya untuk mencari jalan antar tabel.
pub struct Links {
    /// Nomor tabelnya, lalu tiap kolomnya dan kolom yang dirujuknya.
    tables: Vec<(i64, Vec<(i64, Option<i64>)>)>,
    home: HashMap<i64, i64>,
}
impl Links {
    pub fn new(tables: Vec<(i64, Vec<(i64, Option<i64>)>)>) -> Links {
        let home = tables.iter().flat_map(|(t, all)| all.iter().map(move |(f, _)| (*f, *t))).collect();
        Links { tables, home }
    }
    /// Tabel yang dituju sebuah kolom relasi, dan kolom kuncinya di sana.
    fn goal(&self, field: i64) -> Option<(i64, i64)> {
        let (_, all) = self.tables.iter().find(|(t, _)| Some(t) == self.home.get(&field))?;
        let key = all.iter().find(|(f, _)| *f == field)?.1?;
        Some((*self.home.get(&key)?, key))
    }
}
/// Tabel dan relasi yang sudah dipakai kartu, supaya filter yang saling terhubung ikut jalan yang sama.
#[derive(Default)]
pub struct Like {
    tables: HashSet<i64>,
    vias: HashSet<i64>,
}
impl Like {
    pub fn add(&mut self, ask: &Value, maps: &Value) {
        let q = &ask["query"];
        self.tables.extend(std::iter::once(&q["source"]).chain(list(q, "joins").iter().map(|j| &j["source"])).filter_map(|s| s["table"].as_i64()));
        self.vias.extend(maps.as_object().into_iter().flatten().filter_map(|(_, m)| m["col"]["via"].as_i64()));
    }
}
#[derive(Debug, PartialEq)]
pub struct Meet {
    pub table: i64,
    pub joins: Vec<Value>,
    pub cols: Vec<Value>,
}
/// Tabel tempat beberapa kolom bertemu lewat relasi, misalnya pesanan untuk nama cabang dan kota pelanggan.
/// Tabel milik kolom pertama didahulukan karena isinya paling lengkap, lalu yang jalannya paling pendek.
pub fn meet(b: &Links, ids: &[i64], like: &Like) -> Option<Meet> {
    let want: Vec<i64> = ids.iter().map(|id| b.home.get(id).copied()).collect::<Option<_>>()?;
    let links: HashMap<i64, Vec<(i64, i64)>> = b.tables.iter().map(|(t, all)| {
        let mut out: Vec<(i64, i64)> = all.iter().filter_map(|(f, key)| Some((*f, *b.home.get(&(*key)?)?))).collect();
        out.sort_by_key(|(f, _)| !like.vias.contains(f));
        (*t, out)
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
            b.tables.iter().filter_map(|(t, _)| Some((*t, reach(*t)?))).min_by_key(|(t, w)| cost(*t, w))?
        }
    };
    let mut joins: Vec<Value> = Vec::new();
    // Relasi terakhir digabung sendiri oleh mesin lewat `via`. Yang sebelumnya harus digabung di sini.
    let mut join = |way: &[i64]| {
        let mut last = None::<String>;
        for (i, f) in way.iter().enumerate() {
            let alias = format!("j{}", way[..=i].iter().map(i64::to_string).collect::<Vec<_>>().join("_"));
            if !joins.iter().any(|j| j["alias"] == alias.as_str())
                && let Some((t, key)) = b.goal(*f) {
                let mut left = json!({ "field": f });
                if let Some(l) = &last {
                    left["join"] = l.as_str().into();
                }
                joins.push(json!({ "alias": alias, "source": { "table": t }, "kind": "left", "on": [{ "left": left, "right": { "field": key } }], "show": false }));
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

/// Filter yang dipilih untuk menyempitkan pilihan p.
pub fn by<'a>(p: &Value, params: &'a [Value]) -> Vec<&'a Value> {
    params.iter().filter(|x| list(p, "by").contains(&x["id"])).collect()
}
/// Yang di antaranya sedang terisi.
pub fn held<'a>(p: &Value, params: &'a [Value], picked: &Picked) -> Vec<&'a Value> {
    by(p, params).into_iter().filter(|x| picked.get(text(x, "id")).is_some_and(filled)).collect()
}
/// Batas pilihan sebuah filter, untuk dikirim ke mesin. links: isi database yang punya kolomnya.
pub fn narrow(p: &Value, params: &[Value], picked: &Picked, links: impl FnOnce(i64) -> Option<Links>, like: &Like) -> Option<Value> {
    let by = held(p, params, picked);
    let field = p["field"].as_i64().filter(|_| !by.is_empty())?;
    let ids: Vec<i64> = std::iter::once(Some(field)).chain(by.iter().map(|x| x["field"].as_i64())).collect::<Option<_>>()?;
    let at = meet(&links(field)?, &ids, like)?;
    let filters: Vec<Value> = by.iter().zip(&at.cols[1..]).map(|(x, col)| {
        let v = &picked[text(x, "id")];
        json!({ "col": col, "op": v["op"], "args": v["args"] })
    }).collect();
    Some(json!({ "table": at.table, "joins": at.joins, "col": at.cols[0], "filters": filters }))
}
