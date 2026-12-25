//! Pertanyaan sebagai data: kolom yang bisa dipakai, namanya dalam kalimat, dan perapian setelah diubah. Pasangannya di web: model.js.
use crate::data::{Card, Col, Field, Schema, Source, Table};
use crate::drill::same_ref;
use crate::format::{date, num, number, part, stamp};
use crate::wire::Within;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::rc::Rc;

/// Isi satu sumber data, dan pertanyaan tersimpan yang dipakai sebagai sumber.
#[derive(Clone, Default)]
pub struct Book {
    pub source: Source,
    pub tables: Vec<Table>,
    pub cards: HashMap<i64, Card>,
    /// Letak tiap kolom: nomor tabel dan nomor kolomnya di daftar.
    at: HashMap<i64, (usize, usize)>,
}
impl Book {
    pub fn new(s: Schema) -> Book {
        let at = s.tables.iter().enumerate().flat_map(|(i, t)| t.fields.iter().enumerate().map(move |(k, f)| (f.id, (i, k)))).collect();
        Book { source: s.source, tables: s.tables, cards: HashMap::new(), at }
    }
    pub fn table(&self, id: i64) -> Option<&Table> {
        self.tables.iter().find(|t| t.id == id)
    }
    pub fn field(&self, id: i64) -> Option<(&Table, &Field)> {
        self.at.get(&id).map(|(i, k)| (&self.tables[*i], &self.tables[*i].fields[*k]))
    }
}

/// Satu kolom yang bisa dipilih.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pick {
    /// Rujukannya, seperti yang ditulis di pertanyaan.
    pub r: Value,
    pub label: String,
    pub ty: String,
    pub semantic: Option<String>,
    pub field: Option<Field>,
    /// Filter lain yang menyempitkan pilihan isinya.
    pub within: Option<Rc<Within>>,
}
impl Pick {
    pub fn of(r: Value, f: &Field) -> Pick {
        Pick { r, label: f.label.clone(), ty: if f.coerce.is_some() { "datetime".into() } else { f.ty.clone() }, semantic: f.semantic.clone(), field: Some(f.clone()), within: None }
    }
    /// Untuk menulis nilainya sesuai jenis kolomnya.
    pub fn col(&self) -> Col {
        Col { ty: self.ty.clone(), semantic: self.semantic.clone(), label: self.label.clone(), r: self.r.clone(), ..Col::default() }
    }
    pub fn is_num(&self) -> bool {
        self.ty == "int" || self.ty == "float"
    }
    pub fn is_time(&self) -> bool {
        self.ty == "date" || self.ty == "datetime"
    }
    pub fn means(&self, any: &[&str]) -> bool {
        self.semantic.as_deref().is_some_and(|s| any.contains(&s))
    }
    pub fn mark(&self) -> &'static str {
        mark(self.semantic.as_deref(), &self.ty)
    }
}
/// Ikon sebuah kolom, dari arti dan jenis isinya.
pub fn mark(semantic: Option<&str>, ty: &str) -> &'static str {
    match (semantic.unwrap_or_default(), ty) {
        ("pk" | "fk", _) => "key",
        (_, "date" | "datetime") => "calendar",
        ("latitude" | "longitude", "int" | "float") => "pin",
        (_, "int" | "float") => "number",
        (_, "bool") => "bool",
        (_, "json") => "json",
        (_, "binary") => "binary",
        (_, "time") => "clock",
        _ => "text",
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub title: String,
    pub sub: String,
    /// Tabel lain yang dicapai lewat kolom relasi.
    pub linked: bool,
    /// Tabelnya sudah digabungkan lewat kolom yang sama, jadi tidak ditawarkan dua kali.
    pub dup: bool,
    pub own: bool,
    pub items: Vec<Pick>,
}

pub fn list<'a>(q: &'a Value, k: &str) -> &'a [Value] {
    q[k].as_array().map_or(&[], Vec::as_slice)
}
pub fn grouped(q: &Value) -> bool {
    !list(q, "aggs").is_empty() || !list(q, "groups").is_empty()
}
pub type Types = HashMap<String, String>;

/// Semua kolom yang bisa dipakai sebuah kueri, dikelompokkan per tabel.
pub fn columns_of(q: &Value, b: &Book, types: &Types) -> Vec<Group> {
    let mut out = Vec::new();
    let mut add = |source: &Value, join: Option<&str>| {
        let with = |mut r: Value| {
            if let Some(j) = join {
                r["join"] = j.into();
            }
            r
        };
        if let Some(t) = source["table"].as_i64() {
            let Some(t) = b.table(t) else { return };
            let shown = || t.fields.iter().filter(|f| !f.hidden);
            out.push(Group { title: join.unwrap_or(&t.label).into(), items: shown().map(|f| Pick::of(with(json!({ "field": f.id })), f)).collect(), ..Group::default() });
            for f in shown() {
                let Some((to, key)) = f.fk_field.and_then(|id| b.field(id)) else { continue };
                if to.id == t.id && key.id == f.id {
                    continue;
                }
                let dup = list(q, "joins").iter().any(|j| {
                    let on = list(j, "on");
                    j["source"]["table"] == to.id && matches!(j["kind"].as_str(), Some("left" | "full")) && on.len() == 1 && on[0]["left"]["field"] == f.id && on[0]["left"]["join"].as_str() == join && on[0]["right"]["field"] == key.id
                });
                let title = join.map_or(String::new(), |j| format!("{j} \u{2192} ")) + &to.label;
                out.push(Group { title, sub: format!("through {}", f.label), linked: true, dup, own: false, items: to.fields.iter().filter(|k| !k.hidden).map(|k| Pick::of(with(json!({ "field": k.id, "via": f.id })), k)).collect() });
            }
        } else if let Some(c) = source["card"].as_i64().and_then(|c| b.cards.get(&c)) {
            let items = c.cols.iter().map(|k| Pick { r: with(json!({ "src": k.name })), label: k.label.clone(), ty: k.ty.clone(), semantic: k.semantic.clone().filter(|s| s != "pk" && s != "fk"), ..Pick::default() }).collect();
            out.push(Group { title: join.unwrap_or(&c.name).into(), items, ..Group::default() });
        }
    };
    add(&q["source"], None);
    list(q, "joins").iter().for_each(|j| add(&j["source"], j["alias"].as_str()));
    let own: Vec<Pick> = list(q, "custom").iter().filter_map(|c| c["name"].as_str()).map(|n| Pick { r: json!({ "custom": n }), label: n.into(), ty: types.get(n).cloned().unwrap_or_else(|| "unknown".into()), ..Pick::default() }).collect();
    if !own.is_empty() {
        out.insert(out.len().min(1), Group { title: "Formula column".into(), own: true, items: own, ..Group::default() });
    }
    out
}
pub fn find_col<'a>(groups: &'a [Group], r: &Value) -> Option<(&'a Group, &'a Pick)> {
    groups.iter().find_map(|g| g.items.iter().find(|i| same_ref(&i.r, r)).map(|i| (g, i)))
}
pub fn ref_label(r: &Value, groups: &[Group]) -> String {
    match find_col(groups, r) {
        Some((g, c)) if !r["via"].is_null() || !r["join"].is_null() => format!("{} \u{2192} {}", g.title, c.label),
        Some((_, c)) => c.label.clone(),
        None => r["custom"].as_str().or(r["src"].as_str()).unwrap_or("Missing column").into(),
    }
}

// Waktu dan pembanding

pub const BUCKETS: [(&str, &str); 7] = [("minute", "Minute"), ("hour", "Hour"), ("day", "Day"), ("week", "Week"), ("month", "Month"), ("quarter", "Quarter"), ("year", "Year")];
pub const EXTRACTS: [(&str, &str); 5] = [("hour_of_day", "Hour of day"), ("day_of_week", "Day of week"), ("day_of_month", "Day of month"), ("month_of_year", "Month of year"), ("quarter_of_year", "Quarter of year")];
fn bucket_name(b: &str) -> String {
    b.replace('_', " ")
}
const RANGED: [&str; 6] = ["rel", "on", "after", "between", "bucket", "="];
/// Satuan terhalus dari kelompok waktu. Hanya kolom waktu pertama yang dihitung, sama seperti di mesin.
fn step_of(q: &Value, groups: &[Group]) -> Option<&'static str> {
    let clocks: Vec<&Value> = list(q, "groups").iter().filter(|g| {
        let c = find_col(groups, &g["col"]).map(|c| c.1);
        match g["bucket"].as_str() {
            Some(b) => c.is_some_and(Pick::is_time) && !b.contains("_of_"),
            None => c.is_some_and(|c| c.ty == "date"),
        }
    }).collect();
    let used: Vec<&str> = clocks.iter().filter(|g| same_ref(&g["col"], &clocks[0]["col"])).map(|g| g["bucket"].as_str().unwrap_or("day")).collect();
    BUCKETS.iter().map(|b| b.0).find(|b| used.contains(b))
}
fn dated(q: &Value, groups: &[Group], before: bool) -> bool {
    list(q, "filters").iter().any(|f| f["col"].is_object() && f["op"].as_str().is_some_and(|o| RANGED.contains(&o) || before && o == "before") && find_col(groups, &f["col"]).is_some_and(|c| c.1.is_time()))
}
/// Pilihan pembanding: kunci, nama, dan alasan kalau belum bisa dipakai.
pub fn compares(q: &Value, groups: &[Group]) -> Vec<(&'static str, String, Option<&'static str>)> {
    let step = step_of(q, groups);
    let wait = |ok: bool| (!ok).then_some("Add a date filter, here or on a dashboard, to see the comparison.");
    let mut out: Vec<_> = step.map(|u| ("step", format!("Previous {u}"), None)).into_iter().collect();
    out.push(("period", "Previous period".into(), wait(dated(q, groups, false))));
    out.push(("year", "Same time last year".into(), wait(step.is_some() || dated(q, groups, true))));
    out
}
/// Yang paling mungkin dimaksud saat Compare baru ditekan.
pub fn first_compare(q: &Value, groups: &[Group]) -> &'static str {
    if dated(q, groups, false) {
        "period"
    } else if step_of(q, groups).is_some() {
        "step"
    } else if dated(q, groups, true) {
        "year"
    } else {
        "period"
    }
}

// Nama dalam kalimat

pub fn source_name(s: &Value, b: &Book) -> String {
    let name = match (s["table"].as_i64(), s["card"].as_i64()) {
        (Some(t), _) => b.table(t).map(|t| t.label.clone()),
        (_, Some(c)) => b.cards.get(&c).map(|c| c.name.clone()),
        _ => None,
    };
    name.unwrap_or_else(|| "Missing source".into())
}
pub fn fn_name(f: &str) -> &'static str {
    match f {
        "count" => "Number of rows",
        "sum" => "Sum",
        "avg" => "Average",
        "median" => "Median",
        "min" => "Minimum",
        "max" => "Maximum",
        "distinct" => "Distinct values",
        "stddev" => "Standard deviation",
        "cum_sum" => "Running total",
        "cum_count" => "Running row count",
        _ => "Formula",
    }
}
pub fn agg_label(a: &Value, groups: &[Group]) -> String {
    let f = a["fn"].as_str().unwrap_or_default();
    if let Some(n) = a["name"].as_str().filter(|n| !n.is_empty()) {
        return n.into();
    }
    if f == "expr" {
        return "Custom calculation".into();
    }
    if !a["col"].is_object() {
        return fn_name(f).into();
    }
    let word = match f {
        "sum" => "Sum of",
        "min" => "Min",
        "max" => "Max",
        "distinct" => "Distinct",
        "count" => "Filled",
        "stddev" => "Standard deviation of",
        "cum_sum" => "Running total of",
        f => fn_name(f),
    };
    format!("{word} {}", ref_label(&a["col"], groups))
}
pub fn group_label(g: &Value, groups: &[Group]) -> String {
    let tail = match (g["bucket"].as_str(), g["bin"]["width"].as_f64()) {
        (Some(b), _) => format!(": {}", bucket_name(b)),
        (_, Some(w)) => format!(": ranges of {}", num(w, 0, 2)),
        _ if g["bin"].is_object() => ": automatic ranges".into(),
        _ => String::new(),
    };
    ref_label(&g["col"], groups) + &tail
}
/// Judul sebuah urutan: kelompok, hitungan, atau kolom.
pub fn sort_label(s: &Value, q: &Value, groups: &[Group]) -> String {
    if let Some(a) = s["agg"].as_u64() {
        let tail = match s["part"].as_str() {
            Some("before") => " (earlier)",
            Some("change") => " change",
            _ => "",
        };
        return agg_label(&q["aggs"][a as usize], groups) + tail;
    }
    match s["group"].as_u64() {
        Some(g) => group_label(&q["groups"][g as usize], groups),
        None => ref_label(&s["col"], groups),
    }
}
pub fn rel_text(v: &Value) -> String {
    let (dir, n, unit) = (v["dir"].as_str().unwrap_or_default(), v["n"].as_i64().unwrap_or(1), v["unit"].as_str().unwrap_or_default());
    let now = if unit == "day" { "today".to_string() } else { format!("this {unit}") };
    let current = v["current"] == true;
    let word = if dir == "past" { "last" } else { "next" };
    match (dir, n, unit) {
        ("this", ..) => now,
        ("past", 1, "day") if !current => "yesterday".into(),
        (_, 1, "day") if !current => "tomorrow".into(),
        _ => format!("{word} {}{}", if n == 1 { unit.to_string() } else { format!("{n} {unit}s") }, if current { format!(" + {now}") } else { String::new() }),
    }
}
fn value(v: &Value, num_: bool) -> String {
    match v {
        Value::Null => "empty".into(),
        Value::Bool(b) => if *b { "Yes" } else { "No" }.into(),
        v if num_ || v.is_number() => number(v).map_or_else(|| v.to_string(), |n| num(n, 0, 6)),
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}
/// Syarat tanpa nama kolom, misalnya "last 3 months" atau "greater than 50,000".
pub fn cond_text(op: &str, args: &[Value], numeric: bool) -> String {
    let at = |i: usize| args.get(i).unwrap_or(&Value::Null);
    let one = |i: usize| value(at(i), numeric);
    let day = |i: usize| at(i).as_str().map_or(String::new(), |s| date(s, None, false));
    let many = || if args.len() <= 2 { args.iter().map(|v| value(v, numeric)).collect::<Vec<_>>().join(" or ") } else { format!("{} and {} more", one(0), args.len() - 1) };
    let words = || args.iter().map(|v| value(v, false)).collect::<Vec<_>>().join("\" or \"");
    match op {
        "is_null" | "is_empty" => "empty".into(),
        "not_null" | "not_empty" => "not empty".into(),
        "rel" => rel_text(at(0)),
        "on" => day(0),
        "before" => format!("before {}", day(0)),
        "after" => format!("after {}", day(0)),
        "bucket" => at(1).as_str().map_or(String::new(), |s| date(s, at(0).as_str(), false)),
        "part" => at(1).as_array().into_iter().flatten().map(|v| part(v, at(0).as_str().unwrap_or_default())).collect::<Vec<_>>().join(", "),
        "bin" => {
            let (a, w) = (number(at(0)).unwrap_or_default(), number(at(1)).unwrap_or_default());
            format!("{}\u{2013}{}", num(a, 0, 2), num(a + w, 0, 2))
        }
        "between" if at(0).as_str().is_some_and(|s| crate::format::pieces(s).is_some()) => format!("{} \u{2013} {}", day(0), day(1)),
        "between" => match (at(0).is_null(), at(1).is_null()) {
            (true, _) => format!("at most {}", one(1)),
            (_, true) => format!("at least {}", one(0)),
            _ => format!("{} to {}", one(0), one(1)),
        },
        "=" => many(),
        "!=" => format!("not {}", many()),
        ">" => format!("greater than {}", one(0)),
        ">=" => format!("at least {}", one(0)),
        "<" => format!("less than {}", one(0)),
        "<=" => format!("at most {}", one(0)),
        "contains" => format!("contains \"{}\"", words()),
        "not_contains" => format!("doesn't contain \"{}\"", words()),
        "starts" => format!("starts with \"{}\"", words()),
        "ends" => format!("ends with \"{}\"", words()),
        op => op.into(),
    }
}
pub fn filter_text(f: &Value, groups: &[Group]) -> String {
    if let Some(e) = f["expr"].as_str() {
        return e.into();
    }
    let numeric = find_col(groups, &f["col"]).is_some_and(|c| c.1.is_num());
    format!("{}: {}", ref_label(&f["col"], groups), cond_text(f["op"].as_str().unwrap_or_default(), list(f, "args"), numeric))
}
/// "A", "A and B", "A, B, and C".
pub fn both(l: &[String]) -> String {
    match l {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}
pub fn auto_title(ask: &Value, b: &Book, groups: &[Group]) -> String {
    let q = &ask["query"];
    if !q.is_object() {
        return "New SQL query".into();
    }
    let base = source_name(&q["source"], b);
    if !grouped(q) {
        return if list(q, "filters").is_empty() { base } else { format!("{base} (filtered)") };
    }
    let aggs = list(q, "aggs");
    let what = match aggs {
        [] => "List".into(),
        [a] if a["fn"] == "count" && a["name"].as_str().is_none_or(str::is_empty) => format!("Number of {base}"),
        _ => both(&aggs.iter().map(|a| agg_label(a, groups)).collect::<Vec<_>>()),
    };
    let by: Vec<String> = list(q, "groups").iter().map(|g| ref_label(&g["col"], groups) + &g["bucket"].as_str().map_or(String::new(), |b| format!(" ({})", bucket_name(b)))).collect();
    if by.is_empty() { what } else { format!("{what} by {}", both(&by)) }
}

// Merapikan

/// Buang isian kosong supaya dua pertanyaan yang sama artinya terbaca sama.
pub fn tidy(ask: &Value) -> Value {
    let mut ask = ask.clone();
    if let Some(q) = ask.get_mut("query").and_then(Value::as_object_mut) {
        q.retain(|k, v| match k.as_str() {
            "joins" | "custom" | "filters" | "aggs" | "groups" | "having" | "sort" => v.as_array().is_some_and(|a| !a.is_empty()),
            "limit" => v.as_f64().is_some_and(|n| n > 0.0),
            "columns" | "compare" => !v.is_null(),
            _ => true,
        });
        if !q.contains_key("aggs") {
            q.remove("compare");
        }
    }
    ask
}
fn keep(q: &mut Value, k: &str, ok: impl Fn(&Value) -> bool) {
    if let Some(a) = q[k].as_array_mut() {
        a.retain(ok);
    }
}
pub fn unset(q: &mut Value, k: &str) {
    if let Some(o) = q.as_object_mut() {
        o.remove(k);
    }
}
/// Hapus rujukan yang sudah tidak berlaku setelah sebuah langkah diubah.
pub fn repair(mut q: Value, b: &Book) -> Value {
    keep(&mut q, "joins", |j| j["source"]["table"].as_i64().is_none_or(|t| b.table(t).is_some()));
    let known = columns_of(&q, b, &Types::new());
    let ok = |r: &Value| find_col(&known, r).is_some();
    keep(&mut q, "filters", |f| f["expr"].is_string() || ok(&f["col"]));
    keep(&mut q, "aggs", |a| !a["col"].is_object() || ok(&a["col"]));
    keep(&mut q, "groups", |g| ok(&g["col"]));
    keep(&mut q, "columns", ok);
    let (agg, aggs, groups) = (grouped(&q), list(&q, "aggs").len() as u64, list(&q, "groups").len() as u64);
    keep(&mut q, "having", |h| h["agg"].as_u64().is_some_and(|a| a < aggs));
    if aggs == 0 {
        unset(&mut q, "compare");
    }
    // Tanpa kelompok waktu tidak ada "bulan sebelumnya".
    if q["compare"] == "step" && step_of(&q, &known).is_none() {
        q["compare"] = "period".into();
    }
    let compared = q["compare"].is_string();
    keep(&mut q, "sort", |s| match (s["agg"].as_u64(), s["group"].as_u64()) {
        (Some(a), _) => agg && a < aggs && (s["part"].is_null() || compared),
        (_, Some(g)) => agg && g < groups,
        _ => !agg && ok(&s["col"]),
    });
    if agg {
        unset(&mut q, "columns");
    }
    q
}
/// Buang isi ke-i sebuah langkah. Nomor hitungan dan kelompok bergeser, jadi rujukannya ikut disesuaikan.
pub fn without(q: &Value, k: &str, i: usize, b: &Book) -> Value {
    let mut n = q.clone();
    let gone = n[k].as_array_mut().filter(|a| i < a.len()).map(|a| a.remove(i)).unwrap_or_default();
    let mut slide = |list: &str, key: &str| {
        let i = i as u64;
        keep(&mut n, list, |s| s[key].as_u64() != Some(i));
        for s in n[list].as_array_mut().into_iter().flatten() {
            if let Some(at) = s[key].as_u64().filter(|a| *a > i) {
                s[key] = (at - 1).into();
            }
        }
    };
    match k {
        "aggs" => {
            slide("having", "agg");
            slide("sort", "agg");
        }
        "groups" => slide("sort", "group"),
        "custom" => {
            let uses = |r: &Value| r["custom"].is_string() && r["custom"] == gone["name"];
            for k in ["filters", "aggs", "groups", "sort"] {
                keep(&mut n, k, |x| !uses(&x["col"]));
            }
            keep(&mut n, "columns", |c| !uses(c));
        }
        _ => {}
    }
    repair(n, b)
}

/// Satuan waktu yang pas dengan panjang datanya.
fn good_bucket(f: Option<&Field>) -> &'static str {
    let days = f.and_then(|f| f.stats.as_ref()).and_then(|s| Some((stamp(s.max.as_str()?)? - stamp(s.min.as_str()?)?) as f64 / 86400.0));
    match days {
        None => "month",
        Some(d) if d <= 1.5 => "hour",
        Some(d) if d <= 45.0 => "day",
        Some(d) if d <= 200.0 => "week",
        Some(d) if d <= 2200.0 => "month",
        Some(d) if d <= 7000.0 => "quarter",
        _ => "year",
    }
}
/// Kelompok bawaan untuk sebuah kolom yang baru dipilih.
pub fn group_for(c: &Pick) -> Value {
    let mut g = json!({ "col": c.r });
    if c.is_time() {
        g["bucket"] = good_bucket(c.field.as_ref()).into();
    } else if c.is_num() && !c.means(&["pk", "fk", "category", "score"]) && c.field.as_ref().and_then(|f| f.stats.as_ref()).map_or(99.0, |s| s.distinct) > 20.0 {
        g["bin"] = json!({ "count": 8 });
    }
    g
}
/// Nama yang terlalu umum untuk dianggap berisi hal yang sama.
const VAGUE: [&str; 18] = ["id", "no", "number", "nomor", "name", "nama", "title", "judul", "status", "type", "tipe", "jenis", "note", "notes", "catatan", "description", "deskripsi", "keterangan"];
/// Angka hanya dicocokkan kalau berupa kode atau waktu. Jumlah dan harga yang namanya sama bukan penghubung.
const CODE: [&str; 14] = ["id", "code", "kode", "no", "number", "nomor", "year", "tahun", "month", "bulan", "week", "minggu", "quarter", "day"];
const APART: [&str; 9] = ["created_at", "updated_at", "long_text", "url", "image", "score", "quantity", "latitude", "longitude"];

/// Pasangan kolom yang bernama dan berjenis sama di kedua sisi.
fn same_names(q: &Value, b: &Book, source: &Value) -> Vec<Value> {
    let key = |i: &Pick| i.label.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let code = |i: &Pick| {
        let name = i.label.trim().to_lowercase();
        ["kode ", "nomor ", "no "].iter().any(|w| name.starts_with(w)) || name.rsplit(|c: char| !c.is_alphabetic()).next().is_some_and(|w| CODE.contains(&w))
    };
    let fits = |i: &Pick| !VAGUE.contains(&key(i).as_str()) && !i.semantic.as_deref().is_some_and(|s| APART.contains(&s)) && (matches!(i.ty.as_str(), "text" | "date" | "datetime") || i.ty == "int" && code(i));
    let right = columns_of(&json!({ "source": source }), b, &Types::new());
    let left: Vec<Pick> = columns_of(q, b, &Types::new()).into_iter().filter(|g| !g.linked && !g.own).flat_map(|g| g.items).filter(fits).collect();
    let pairs = right.first().into_iter().flat_map(|g| &g.items).filter(|r| fits(r)).filter_map(|r| {
        let l = left.iter().find(|l| key(l) == key(r) && l.ty == r.ty)?;
        Some((r.ty == "datetime", json!({ "left": l.r, "right": r.r })))
    });
    // Tanggal beserta jamnya jarang persis sama, jadi baru dipakai kalau tidak ada pasangan lain.
    let (exact, best): (Vec<_>, Vec<_>) = pairs.partition(|p| p.0);
    if best.is_empty() { exact } else { best }.into_iter().map(|p| p.1).collect()
}
/// Tebak pasangan kolom penghubung: dari relasi yang dikenal, atau dari nama kolomnya. Benar menandai yang kedua.
pub fn guess_on(q: &Value, b: &Book, source: &Value) -> (Value, bool) {
    let from = std::iter::once((&q["source"], None)).chain(list(q, "joins").iter().map(|j| (&j["source"], j["alias"].as_str())));
    let t = source["table"].as_i64().and_then(|t| b.table(t));
    for (s, join) in from {
        let (Some(t), Some(base)) = (t, s["table"].as_i64().and_then(|t| b.table(t))) else { continue };
        let left = |id: i64| match join {
            Some(j) => json!({ "field": id, "join": j }),
            None => json!({ "field": id }),
        };
        let has = |t: &Table, id: Option<i64>| id.filter(|id| t.fields.iter().any(|f| f.id == *id));
        if let Some((f, to)) = base.fields.iter().find_map(|f| Some((f.id, has(t, f.fk_field)?))) {
            return (json!([{ "left": left(f), "right": { "field": to } }]), false);
        }
        if let Some((f, to)) = t.fields.iter().find_map(|f| Some((f.id, has(base, f.fk_field)?))) {
            return (json!([{ "left": left(to), "right": { "field": f } }]), false);
        }
    }
    let same = same_names(q, b, source);
    if same.is_empty() { (json!([{}]), false) } else { (same.into(), true) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> Book {
        Book::new(serde_json::from_value(json!({ "source": { "id": 1, "engine": "sqlite" }, "tables": [
            { "id": 1, "label": "Orders", "fields": [
                { "id": 10, "label": "ID", "ty": "int", "semantic": "pk" }, { "id": 11, "label": "Time", "ty": "datetime", "stats": { "min": "2025-01-01T00:00:00", "max": "2026-06-01T00:00:00" } },
                { "id": 12, "label": "Total", "ty": "float", "semantic": "money", "stats": { "distinct": 500 } }, { "id": 13, "label": "Branch", "ty": "int", "semantic": "fk", "fk_field": 20 }, { "id": 14, "label": "Secret", "ty": "text", "hidden": true }] },
            { "id": 2, "label": "Branches", "fields": [{ "id": 20, "label": "ID", "ty": "int", "semantic": "pk" }, { "id": 21, "label": "City", "ty": "text", "semantic": "city" }] }] })).unwrap())
    }
    fn cols(q: &Value) -> Vec<Group> {
        columns_of(q, &book(), &Types::new())
    }

    #[test]
    fn columns_of_the_same_name_are_matched_when_no_relation_is_known() {
        let b = Book::new(serde_json::from_value(json!({ "source": { "id": 1, "engine": "duckdb" }, "tables": [
            { "id": 1, "label": "Sales", "fields": [
                { "id": 10, "label": "ID", "ty": "int" }, { "id": 11, "label": "Kode Cabang", "ty": "int" }, { "id": 12, "label": "Total", "ty": "int" }, { "id": 13, "label": "City", "ty": "text" },
                { "id": 14, "label": "Paid at", "ty": "datetime" }, { "id": 15, "label": "Name", "ty": "text" }, { "id": 16, "label": "Month", "ty": "int" }, { "id": 17, "label": "Link", "ty": "text", "semantic": "url" }] },
            { "id": 2, "label": "Goals", "fields": [
                { "id": 20, "label": "id", "ty": "int" }, { "id": 21, "label": "kode cabang", "ty": "int" }, { "id": 22, "label": "total", "ty": "int" }, { "id": 23, "label": "city", "ty": "int" },
                { "id": 24, "label": "paid_at", "ty": "datetime" }, { "id": 25, "label": "name", "ty": "text" }, { "id": 26, "label": "month", "ty": "int" }, { "id": 27, "label": "link", "ty": "text" }] },
            { "id": 3, "label": "Visits", "fields": [{ "id": 34, "label": "Paid At", "ty": "datetime" }] }] })).unwrap());
        let mut q = json!({ "db": 1, "source": { "table": 1 } });
        let on = |q: &Value, t: i64| guess_on(q, &b, &json!({ "table": t }));
        // Jumlah, nama yang terlalu umum, dan yang jenisnya berbeda tidak ikut dipasangkan.
        assert_eq!(on(&q, 2), (json!([{ "left": { "field": 11 }, "right": { "field": 21 } }, { "left": { "field": 16 }, "right": { "field": 26 } }]), true));
        // Waktu baru dipakai kalau tidak ada yang lain.
        assert_eq!(on(&q, 3), (json!([{ "left": { "field": 14 }, "right": { "field": 34 } }]), true));
        q["source"] = json!({ "table": 3 });
        q["joins"] = json!([{ "alias": "Goals", "source": { "table": 2 }, "kind": "left", "on": [] }]);
        assert_eq!(on(&q, 1).0[0], json!({ "left": { "field": 21, "join": "Goals" }, "right": { "field": 11 } }));
        q["joins"] = json!([]);
        q["source"] = json!({ "card": 9 });
        assert_eq!(on(&q, 1), (json!([{}]), false));
    }

    #[test]
    fn related_tables_are_offered_until_they_are_joined() {
        let mut q = json!({ "db": 1, "source": { "table": 1 }, "custom": [{ "name": "Tax", "expr": "[Total]*0.1" }] });
        let seen = |q: &Value| cols(q).iter().map(|g| (g.title.clone(), g.items.len(), g.linked && !g.dup)).collect::<Vec<_>>();
        assert_eq!(seen(&q), [("Orders".into(), 4, false), ("Formula column".into(), 1, false), ("Branches".into(), 2, true)]);
        q["joins"] = json!([{ "alias": "Shops", "source": { "table": 2 }, "kind": "left", "on": guess_on(&q, &book(), &json!({ "table": 2 })).0 }]);
        assert_eq!(q["joins"][0]["on"], json!([{ "left": { "field": 13 }, "right": { "field": 20 } }]));
        assert_eq!(seen(&q).iter().filter(|g| g.2).count(), 0);
        assert_eq!(ref_label(&json!({ "field": 21, "join": "Shops" }), &cols(&q)), "Shops \u{2192} City");
    }

    #[test]
    fn questions_get_a_readable_title() {
        let title = |q: Value| auto_title(&json!({ "query": q }), &book(), &cols(&q));
        assert_eq!(title(json!({ "source": { "table": 1 }, "filters": [{ "col": { "field": 12 }, "op": ">", "args": [5] }] })), "Orders (filtered)");
        assert_eq!(title(json!({ "source": { "table": 1 }, "aggs": [{ "fn": "count" }], "groups": [{ "col": { "field": 11 }, "bucket": "month" }] })), "Number of Orders by Time (month)");
        assert_eq!(title(json!({ "source": { "table": 1 }, "aggs": [{ "fn": "sum", "col": { "field": 12 } }, { "fn": "count" }], "groups": [{ "col": { "field": 21, "via": 13 } }] })), "Sum of Total and Number of rows by Branches \u{2192} City");
    }

    #[test]
    fn dropping_a_step_keeps_the_rest_pointing_at_the_right_things() {
        let q = json!({ "source": { "table": 1 }, "aggs": [{ "fn": "count" }, { "fn": "sum", "col": { "field": 12 } }], "groups": [{ "col": { "field": 11 }, "bucket": "month" }], "sort": [{ "agg": 0, "desc": true }, { "agg": 1, "part": "change" }], "having": [{ "agg": 1, "op": ">", "args": [1] }], "compare": "step" });
        let n = without(&q, "aggs", 0, &book());
        assert_eq!((&n["sort"], &n["having"][0]["agg"], &n["compare"]), (&json!([{ "agg": 0, "part": "change" }]), &json!(0), &json!("step")));
        let n = without(&q, "groups", 0, &book());
        assert_eq!(n["compare"], "period");
        let n = without(&without(&q, "aggs", 0, &book()), "aggs", 0, &book());
        assert!(n.get("compare").is_none() && list(&n, "sort").is_empty() && list(&n, "having").is_empty());
    }

    #[test]
    fn removing_a_formula_removes_everything_that_used_it() {
        let q = json!({ "source": { "table": 1 }, "custom": [{ "name": "Tax", "expr": "1" }], "filters": [{ "col": { "custom": "Tax" }, "op": ">", "args": [1] }, { "col": { "field": 12 }, "op": ">", "args": [1] }], "columns": [{ "field": 12 }, { "custom": "Tax" }] });
        let n = tidy(&json!({ "query": without(&q, "custom", 0, &book()) }))["query"].clone();
        assert_eq!(n, json!({ "source": { "table": 1 }, "filters": [{ "col": { "field": 12 }, "op": ">", "args": [1] }], "columns": [{ "field": 12 }] }));
    }

    #[test]
    fn new_groups_fit_the_column() {
        let g = cols(&json!({ "source": { "table": 1 } }));
        let of = |id: i64| group_for(find_col(&g, &json!({ "field": id })).unwrap().1);
        assert_eq!((&of(11)["bucket"], &of(12)["bin"]["count"], of(10).get("bin")), (&json!("month"), &json!(8), None));
    }

    #[test]
    fn conditions_read_as_sentences() {
        assert_eq!(cond_text("between", &[json!(50000), Value::Null], true), "at least 50,000");
        assert_eq!(cond_text("=", &[json!("Bali"), json!("Solo"), json!("Medan")], false), "Bali and 2 more");
        assert_eq!(cond_text("part", &[json!("day_of_week"), json!([1, 2])], false), "Monday, Tuesday");
        assert_eq!(cond_text("contains", &[json!("a"), json!("b")], false), "contains \"a\" or \"b\"");
        assert_eq!(rel_text(&json!({ "dir": "past", "n": 3, "unit": "month", "current": true })), "last 3 months + this month");
    }
}
