//! Angka-angka yang bisa diambil dari sebuah hasil, untuk dipasang di dalam tulisan sebuah slide.
use crate::data::Col;
use crate::deck::Link;
use crate::format::{Fmt, brief, num, number, running, show, show_n};
use crate::model::{Chart, additive, by_value, earlier, key_of, past_name, shift, small};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    pub id: String,
    pub name: String,
    pub full: String,
    pub short: String,
}
impl Fact {
    pub fn text(&self, how: &str) -> &str {
        if how == "short" { &self.short } else { &self.full }
    }
}

/// Satu titik di sumbunya, dan nilai yang jadi pembandingnya.
struct Spot {
    key: Value,
    name: String,
    now: Option<f64>,
    old: Option<f64>,
}
fn plus(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    b.map_or(a, |b| Some(a.unwrap_or(0.0) + b))
}

/// Yang pertama adalah angka utamanya. Hasil yang belum ada isinya tidak punya angka.
pub fn facts(c: &Chart) -> Vec<Fact> {
    let mut out = Vec::new();
    if c.res.rows.is_empty() {
        return out;
    }
    let ys: Vec<usize> = c.pick.ys.iter().copied().filter(|&y| c.res.rows.iter().any(|r| number(&r[y]).is_some())).take(4).collect();
    for (n, &y) in ys.iter().enumerate() {
        out.extend(of(c, y).into_iter().map(|f| Fact { id: if n == 0 { f.id } else { format!("{}:{}", f.id, c.res.cols[y].name) }, ..f }));
    }
    out
}
fn of(c: &Chart, y: usize) -> Vec<Fact> {
    let (res, cols) = (&c.res, &c.res.cols);
    let (col, f, low) = (&cols[y], c.opts.fmt(&cols[y]), small(&cols[y].label));
    let fact = |id: &str, name: String, v: f64| Fact { id: id.into(), name, full: show_n(Some(v), col, f), short: brief(v, col, f, 1) };
    let word = |id: &str, name: String, t: String| Fact { id: id.into(), name, full: t.clone(), short: t };
    // Naik atau turunnya, dengan tanda yang jelas.
    let grown = |name: String, p: f64| {
        let sign = if p > 0.0 { "+" } else if p < 0.0 { "\u{2212}" } else { "" };
        let of = |most: usize| format!("{sign}{}%", num(p.abs() * 100.0, 0, most));
        Fact { id: "grow".into(), name, full: of(1), short: of(0) }
    };
    let past = res.versus.as_ref().and_then(|v| Some((earlier(cols, y)?, past_name(v, false))));
    // Kartu angka dan meteran hanya menampilkan baris pertamanya, jadi angka di tulisan juga dari sana.
    let first = matches!(c.opts.kind.as_str(), "number" | "gauge");
    let Some(x) = c.pick.x.filter(|_| res.rows.len() > 1 && !first || c.opts.kind == "trend") else {
        let at = |i: usize| number(&res.rows[0][i]);
        let mut out: Vec<Fact> = at(y).map(|v| fact("now", col.label.clone(), v)).into_iter().collect();
        if let Some((i, name)) = past {
            out.extend(shift(at(y), at(i)).map(|p| grown(format!("Change in {low} from {name}"), p)));
            out.extend(at(i).map(|v| fact("was", format!("{}, {name}", col.label), v)));
        }
        return out;
    };
    let (xc, adds) = (&cols[x], additive(&c.ask, cols, y) && !res.truncated);
    let time = xc.is_time() || xc.bucket.is_some();
    // Kolom waktu cukup disebut satuannya: "Month", bukan "Ordered At: month".
    let axis = match xc.unit() {
        Some(u) => format!("{}{}", u[..1].to_uppercase(), &u[1..]),
        // "Branches → Name" adalah cabangnya sendiri, dan "Branches → City" cukup "City".
        _ => match xc.label.strip_suffix(" \u{2192} Name") {
            Some(t) => t.to_string(),
            None => xc.label.rsplit(" \u{2192} ").next().unwrap_or_default().to_string(),
        },
    };
    let named = |k: &Value, c2: &Col| if k.is_null() { "(empty)".to_string() } else { show(k, c2, &Fmt::default()) };
    let mut spots: Vec<Spot> = Vec::new();
    let mut at = std::collections::HashMap::new();
    for r in &res.rows {
        // Ukuran yang tidak boleh dijumlahkan dibiarkan per baris, dan namanya menyebut kedua kelompoknya.
        let by = c.pick.by.filter(|_| !adds);
        let key = (key_of(&r[x]), by.map(|b| key_of(&r[b])));
        let name = match by {
            Some(b) => format!("{}, {}", named(&r[x], xc), named(&r[b], &cols[b])),
            None => named(&r[x], xc),
        };
        let i = *at.entry(key).or_insert_with(|| {
            spots.push(Spot { key: r[x].clone(), name, now: None, old: None });
            spots.len() - 1
        });
        spots[i].now = plus(spots[i].now, number(&r[y]));
        spots[i].old = plus(spots[i].old, past.as_ref().and_then(|(p, _)| number(&r[*p])));
    }
    let mut out = Vec::new();
    if adds {
        out.extend(spots.iter().fold(None, |t, s| plus(t, s.now)).map(|v| fact("sum", format!("Total {low}"), v)));
    }
    if time && (adds || c.pick.by.is_none()) {
        let mut line: Vec<&Spot> = spots.iter().filter(|s| !s.key.is_null()).collect();
        line.sort_by(|a, b| by_value(&a.key, &b.key));
        if let [.., last] = line[..] {
            let latest: Vec<Fact> = last.now.map(|v| fact("last", format!("Latest {low}"), v)).into_iter().collect();
            let (old, whole) = (if past.is_some() { last.old } else { line.iter().rev().nth(1).and_then(|s| s.now) }, !running(&last.key, xc.unit()));
            let change = shift(last.now, old).filter(|_| whole || past.is_some()).map(|p| grown(format!("Latest change in {low}"), p));
            // Kartu tren menampilkan nilai terakhirnya, jadi angka utamanya juga yang terakhir.
            if c.opts.kind == "trend" { drop(out.splice(0..0, latest)) } else { out.extend(latest) }
            out.extend(change);
            out.push(word("when", format!("Latest {}", small(&axis)), last.name.clone()));
        }
    }
    let ends = |up: bool| {
        let all = spots.iter().filter_map(|s| s.now.map(|v| (v, s)));
        if up { all.reduce(|a, b| if b.0 > a.0 { b } else { a }) } else { all.reduce(|a, b| if b.0 < a.0 { b } else { a }) }
    };
    for (up, id, of, most) in [(true, "max", "top", "Highest"), (false, "min", "low", "Lowest")] {
        if let Some((v, s)) = ends(up) {
            out.push(fact(id, format!("{most} {low}"), v));
            out.push(word(of, format!("{axis} with the {} {low}", small(most)), s.name.clone()));
        }
    }
    out
}
/// Tulisan angka yang ditunjuk. Kosong: datanya belum ada, atau angkanya tidak ada lagi di sana.
pub fn tell(c: &Chart, l: &Link) -> Option<String> {
    let all = facts(c);
    let one = if l.what.is_empty() { all.first() } else { all.iter().find(|f| f.id == l.what) };
    one.map(|f| f.text(&l.how).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{Card, Res};
    use crate::model::chart;
    use serde_json::json;
    use std::rc::Rc;

    fn made(cols: Value, rows: Value, agg: &str, kind: &str) -> Chart {
        let res: Res = serde_json::from_value(json!({ "cols": cols, "rows": rows })).unwrap();
        let card = Card { ask: json!({ "query": { "aggs": [{ "fn": agg }] } }), viz: json!({ "type": kind }), ..Card::default() };
        chart(Rc::new(res), &card, "facts")
    }
    fn told(c: &Chart) -> Vec<(String, String, String)> {
        facts(c).into_iter().map(|f| (f.id, f.name, f.full)).collect()
    }

    #[test]
    fn a_grouped_result_offers_its_total_and_its_ends() {
        let cols = json!([{ "name": "b", "label": "Branch", "ty": "text", "role": "dim" }, { "name": "r", "label": "Revenue", "ty": "int", "role": "metric" }]);
        let rows = json!([["Bandung", 1500], ["Depok", 2500], ["Bogor", 500]]);
        let c = made(cols.clone(), rows.clone(), "sum", "bar");
        let all = told(&c);
        let has = |a: &str, b: &str, v: &str| all.contains(&(a.into(), b.into(), v.into()));
        assert_eq!(all[0], ("sum".into(), "Total revenue".into(), "4,500".into()));
        assert!(has("max", "Highest revenue", "2,500") && has("top", "Branch with the highest revenue", "Depok") && has("low", "Branch with the lowest revenue", "Bogor"));
        assert_eq!(tell(&c, &Link { card: 1, what: "sum".into(), how: "short".into() }).unwrap(), "4,500");
        assert_eq!(tell(&c, &Link { card: 1, what: "top".into(), how: String::new() }).unwrap(), "Depok");
        assert_eq!(tell(&c, &Link { card: 1, what: "gone".into(), how: String::new() }), None);
        // Rata-rata tidak boleh dijumlahkan.
        assert!(told(&made(cols, rows, "avg", "bar")).iter().all(|f| f.0 != "sum"));
    }

    #[test]
    fn one_number_and_a_trend_lead_with_what_the_card_shows() {
        let one = made(json!([{ "name": "r", "label": "Revenue", "ty": "int", "role": "metric" }]), json!([[118000]]), "sum", "number");
        assert_eq!(told(&one), [("now".into(), "Revenue".into(), "118,000".into())]);
        assert_eq!(facts(&one)[0].short, "118K");
        // Kartu angka hanya menampilkan baris pertama, jadi itu juga yang ditawarkan.
        let many = made(json!([{ "name": "r", "label": "Revenue", "ty": "int", "role": "metric" }]), json!([[700], [300]]), "sum", "number");
        assert_eq!(told(&many), [("now".into(), "Revenue".into(), "700".into())]);
        let cols = json!([{ "name": "m", "label": "Month", "ty": "date", "role": "dim", "bucket": "month" }, { "name": "r", "label": "Revenue", "ty": "int", "role": "metric" }]);
        let rows = json!([["2020-02-01", 300], ["2020-01-01", 200]]);
        let t = told(&made(cols.clone(), rows.clone(), "sum", "trend"));
        assert_eq!((t[0].0.as_str(), t[0].2.as_str()), ("last", "300"));
        assert!(t.contains(&("grow".into(), "Latest change in revenue".into(), "+50%".into())));
        assert_eq!(told(&made(cols.clone(), rows, "sum", "line"))[0].0, "sum");
        assert!(told(&made(cols, json!([]), "sum", "line")).is_empty());
    }
}
