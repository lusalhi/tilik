//! Ringkasan otomatis: pilih kolom yang menarik lalu susun dashboard siap baca.
use crate::query::compile::sum_label;
use crate::query::{Agg, Ask, Bin, ColRef, Group, Query, Sort, Source};
use crate::types::{Fail, Field, Meta, Res, Table, Ty};
use serde_json::{Value, json};

fn at(f: &Field) -> ColRef {
    ColRef { field: Some(f.id), ..Default::default() }
}

struct Draft {
    tiles: Vec<Value>,
    y: i64,
    x: i64,
    tall: i64,
}

impl Draft {
    fn put(&mut self, w: i64, h: i64, mut tile: Value) {
        if self.x + w > 24 {
            self.y += self.tall;
            (self.x, self.tall) = (0, 0);
        }
        tile["x"] = json!(self.x);
        tile["y"] = json!(self.y);
        tile["w"] = json!(w);
        tile["h"] = json!(h);
        self.x += w;
        self.tall = self.tall.max(h);
        self.tiles.push(tile);
    }
    fn heading(&mut self, text: &str) {
        self.y += self.tall;
        (self.x, self.tall) = (0, 0);
        self.put(24, 1, json!({ "kind": "heading", "opts": { "text": text } }));
        self.y += 1;
        (self.x, self.tall) = (0, 0);
    }
    fn card(&mut self, w: i64, h: i64, name: String, q: Query, viz: Value) {
        self.put(w, h, json!({ "kind": "card", "opts": {}, "card": { "name": name, "ask": Ask::Query(q), "viz": viz } }));
    }
}

fn distinct(f: &Field) -> i64 {
    f.stats.as_ref().map(|s| s.distinct).unwrap_or(0)
}

fn sem(f: &Field) -> &str {
    f.semantic.as_deref().unwrap_or("")
}

fn has(name: &str, list: &[&str]) -> bool {
    let n = name.to_lowercase();
    list.iter().any(|w| n.contains(w))
}

fn is_moment(f: &Field) -> bool {
    f.ty.is_temporal() || f.coerce.is_some()
}

/// Seberapa pantas kolom angka jadi ukuran utama.
fn weight(f: &Field) -> i64 {
    let mut s = 0;
    if has(&f.name, &["total", "omzet", "revenue", "amount", "pendapatan", "nilai", "grand", "gross", "nominal", "sales"]) {
        s += 10;
    }
    if sem(f) == "money" {
        s += 5;
    }
    if has(&f.name, &["qty", "quantity", "jumlah", "unit", "volume"]) {
        s += 4;
    }
    if has(&f.name, &["sub", "diskon", "discount", "tax", "pajak", "ongkir"]) {
        s -= 4;
    }
    if has(&f.name, &["umur", "age", "tahun", "year", "no_", "nomor", "kode", "code", "zip", "pos", "urutan"]) {
        s -= 20;
    }
    s
}

pub fn build(meta: &Meta, id: i64) -> Res<Value> {
    let t = meta.table(id).ok_or_else(|| Fail::not_found("The table"))?;
    let base = || Query {
        db: t.db_id,
        source: Source::Table(t.id),
        joins: vec![],
        custom: vec![],
        filters: vec![],
        aggs: vec![],
        groups: vec![],
        having: vec![],
        sort: vec![],
        limit: None,
        columns: None,
        compare: None,
    };
    let seen: Vec<&Field> = t.fields.iter().filter(|f| !f.hidden).collect();
    let nums: Vec<&Field> = {
        let mut v: Vec<&Field> = seen
            .iter()
            .copied()
            .filter(|f| f.ty.is_number() && f.coerce.is_none() && !matches!(sem(f), "pk" | "fk" | "latitude" | "longitude") && distinct(f) > 1 && weight(f) > -10)
            .collect();
        v.sort_by_key(|f| (-weight(f), f.pos));
        v
    };
    let (rates, sums): (Vec<&Field>, Vec<&Field>) = nums.iter().copied().partition(|f| sem(f) == "score" || has(&f.name, &["harga", "price", "persen", "percent", "rate", "margin"]));
    let when = {
        let mut v: Vec<&Field> = seen.iter().copied().filter(|f| is_moment(f) && distinct(f) > 1 && !has(&f.name, &["lahir", "birth", "dob"])).collect();
        v.sort_by_key(|f| (-((sem(f) == "created_at") as i64) * 5 - (has(&f.name, &["waktu", "tanggal", "tgl", "date", "time"]) as i64) + (sem(f) == "updated_at") as i64 * 9, f.pos));
        v.first().copied()
    };
    let count = || Agg { func: "count".into(), ..Default::default() };
    let sum = |f: &Field| Agg { func: "sum".into(), col: Some(at(f)), ..Default::default() };
    let avg = |f: &Field| Agg { func: "avg".into(), col: Some(at(f)), ..Default::default() };
    let name = &t.label;
    let mut d = Draft { tiles: vec![], x: 0, y: 0, tall: 0 };

    d.heading("At a glance");
    let mut heads = vec![("Number of rows".to_string(), count())];
    heads.extend(sums.iter().take(2).map(|f| (sum_label(&f.label), sum(f))));
    heads.extend(rates.iter().take(4 - heads.len()).map(|f| (format!("Average {}", f.label), avg(f))));
    let w = 24 / heads.len() as i64;
    for (title, a) in heads {
        d.card(w, 3, title, Query { aggs: vec![a], ..base() }, json!({ "type": "number" }));
    }

    if let Some(f) = when {
        let day = |v: &Value| v.as_str().and_then(crate::query::dates::parse_moment).map(|m| m.0);
        let st = f.stats.clone().unwrap_or_default();
        let span = day(&st.max).zip(day(&st.min)).map(|(a, b)| (a - b).num_days()).unwrap_or(365);
        let unit = match span {
            ..=45 => "day",
            46..=200 => "week",
            201..=2200 => "month",
            2201..=7000 => "quarter",
            _ => "year",
        };
        let by = |b: &str| Group { col: at(f), bucket: Some(b.into()), bin: None };
        let per = crate::query::compile::bucket_label(unit);
        d.heading("Over time");
        d.card(if sums.is_empty() { 24 } else { 12 }, 7, format!("{name} by {per}"), Query { aggs: vec![count()], groups: vec![by(unit)], ..base() }, json!({ "type": "line" }));
        if let Some(m) = sums.first() {
            d.card(12, 7, format!("{} by {per}", sum_label(&m.label)), Query { aggs: vec![sum(m)], groups: vec![by(unit)], ..base() }, json!({ "type": "line" }));
        }
        let clock = f.coerce.is_some() || (f.ty == Ty::Datetime && [&st.min, &st.max].iter().any(|v| day(v).is_some_and(|t| t.time() != chrono::NaiveTime::MIN)));
        d.card(if clock { 12 } else { 24 }, 6, format!("{name} by day of week"), Query { aggs: vec![count()], groups: vec![by("day_of_week")], ..base() }, json!({ "type": "bar" }));
        if clock {
            d.card(12, 6, format!("{name} by hour of day"), Query { aggs: vec![count()], groups: vec![by("hour_of_day")], ..base() }, json!({ "type": "bar" }));
        }
    }

    // Kelompok dari tabel ini sendiri, lalu dari tabel yang terhubung.
    let mut cats: Vec<(ColRef, String, i64)> = vec![];
    let good = |f: &Field| (2..=50).contains(&distinct(f)) && (matches!(sem(f), "category" | "city" | "state" | "country") || f.ty == Ty::Bool);
    for f in seen.iter().filter(|f| good(f)) {
        cats.push((at(f), f.label.clone(), distinct(f)));
    }
    for f in seen.iter().filter(|f| f.fk_field.is_some()) {
        let Some((target, _)) = f.fk_field.and_then(|id| meta.field(id)) else { continue };
        if target.id == t.id {
            continue;
        }
        let via = |x: &Field| ColRef { field: Some(x.id), via: Some(f.id), ..Default::default() };
        let named = target.fields.iter().find(|x| sem(x) == "name").filter(|_| target.row_count.is_some_and(|n| (2..=60).contains(&n)));
        if let Some(x) = named {
            cats.push((via(x), target.label.clone(), distinct(x)));
        }
        for x in target.fields.iter().filter(|x| !x.hidden && x.ty == Ty::Text && good(x)).take(2) {
            cats.push((via(x), format!("{} {}", x.label, target.label), distinct(x)));
        }
    }
    if !cats.is_empty() {
        d.heading("By group");
        let main = sums.first();
        for (i, (c, label, n)) in cats.into_iter().take(8).enumerate() {
            // Selang-seling antara jumlah baris dan ukuran utama supaya tidak monoton.
            let (a, title) = match main {
                Some(m) if i % 2 == 1 => (sum(m), format!("{} by {label}", sum_label(&m.label))),
                _ => (count(), format!("{name} by {label}")),
            };
            let q = Query { aggs: vec![a], groups: vec![Group { col: c, bucket: None, bin: None }], sort: vec![Sort { agg: Some(0), desc: true, ..Default::default() }], limit: (n > 12).then_some(12), ..base() };
            let few = n <= 4;
            d.card(12, 6, if n > 12 { format!("{title} (top 12)") } else { title }, q, json!({ "type": if few { "share" } else { "row" } }));
        }
    }

    let spread: Vec<&&Field> = nums.iter().filter(|f| distinct(f) > 12).take(4).collect();
    if !spread.is_empty() {
        d.heading("Number distribution");
        for f in spread {
            let q = Query { aggs: vec![count()], groups: vec![Group { col: at(f), bucket: None, bin: Some(Bin { count: Some(20), width: None }) }], ..base() };
            d.card(12, 6, format!("Distribution of {}", f.label), q, json!({ "type": "bar" }));
        }
    }
    Ok(json!({
        "name": format!("{name} summary"),
        "description": format!("Created automatically from the {name} table."),
        "params": when.map(|f| json!([{ "id": "time", "name": f.label, "type": "date" }])).unwrap_or(json!([])),
        "when": when.map(|f| f.id),
        "tiles": d.tiles,
    }))
}

/// Tabel mana yang paling layak ditawarkan untuk diringkas.
pub fn suggest(tables: &[&Table]) -> Vec<i64> {
    let mut v: Vec<(i64, i64)> = tables
        .iter()
        .filter(|t| !t.hidden && t.row_count.unwrap_or(0) > 0)
        .map(|t| {
            let times = t.fields.iter().filter(|f| is_moment(f)).count().min(1) as i64;
            let nums = t.fields.iter().filter(|f| f.ty.is_number() && !matches!(sem(f), "pk" | "fk")).count().min(4) as i64;
            let size = (t.row_count.unwrap_or(1).max(1) as f64).log10() as i64;
            // Tabel yang isinya cuma beberapa baris jarang menarik untuk diringkas.
            let tiny = if t.row_count.unwrap_or(0) < 20 { 20 } else { 0 };
            (times * 6 + nums * 2 + size - tiny, t.id)
        })
        .collect();
    v.sort_by_key(|x| (-x.0, x.1));
    v.into_iter().map(|x| x.1).collect()
}
