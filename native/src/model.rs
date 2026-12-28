//! Dari hasil kueri menjadi sumbu, deret, dan kalimat utama.
use crate::data::{Card, Col, Res, Target, Versus};
use crate::format::{Fmt, MONTHS, between, brief, date, iso, next_bucket, num, number, pieces, prefs, running, show, show_n, stamp};
use crate::look::COLORS;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

/// Warna menempel ke nama deret, bukan urutannya, supaya tidak berganti saat disaring.
pub type Slots = HashMap<String, usize>;
/// Warna satu kartu yang dicatat sebuah presentasi, menurut kolom yang menentukan warnanya.
pub type Held = BTreeMap<String, BTreeMap<String, usize>>;

#[derive(Clone, Debug, Default)]
pub struct Series {
    pub key: String,
    pub name: String,
    pub ci: usize,
    pub add: bool,
    pub values: Vec<Option<f64>>,
    pub rest: bool,
    pub slot: Option<usize>,
    /// Isi kolom pemecahnya, kalau deretnya berasal dari sana.
    pub raw: Option<Value>,
}
#[derive(Clone, Debug, Default)]
pub struct Axis {
    pub col: Col,
    pub keys: Vec<Value>,
    pub ordered: bool,
}
/// Nilai masa sebelumnya di tiap titik sumbu.
#[derive(Clone, Debug, Default)]
pub struct Past {
    pub values: Vec<Option<f64>>,
    pub name: String,
    pub lean: String,
    pub how: String,
    pub of: Vec<String>,
}
#[derive(Clone, Debug, Default)]
pub struct Moves {
    pub title: String,
    pub of: Vec<Option<f64>>,
}
#[derive(Clone, Debug, Default)]
pub struct Model {
    pub x: Axis,
    pub series: Vec<Series>,
    pub hidden: usize,
    pub past: Option<Past>,
    pub moves: Option<Moves>,
}

/// Kuncinya tidak boleh berubah, karena warna yang disimpan memakai kunci itu.
pub fn key_of(v: &Value) -> String {
    match v {
        Value::Null => "\0".into(),
        Value::String(s) => format!("string:{s}"),
        Value::Bool(b) => format!("boolean:{b}"),
        Value::Number(n) => format!("number:{}", n.as_f64().unwrap_or(0.0)),
        v => format!("object:{v}"),
    }
}
pub fn by_value(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Null, Value::Null) => Ordering::Equal,
        (Value::Null, _) => Ordering::Greater,
        (_, Value::Null) => Ordering::Less,
        (Value::Number(_), Value::Number(_)) => number(a).partial_cmp(&number(b)).unwrap_or(Ordering::Equal),
        (Value::String(a), Value::String(b)) => a.cmp(b),
        _ => a.to_string().cmp(&b.to_string()),
    }
}
/// Isi yang berbeda dari satu kolom, menurut urutan datangnya.
fn distinct(rows: &[Vec<Value>], i: usize) -> Vec<Value> {
    let mut seen = HashSet::new();
    rows.iter().map(|r| &r[i]).filter(|v| seen.insert(key_of(v))).cloned().collect()
}

pub fn fill_keys(col: &Col, keys: Vec<Value>) -> Vec<Value> {
    let has: Vec<Value> = keys.iter().filter(|k| !k.is_null()).cloned().collect();
    let blank = (has.len() != keys.len()).then_some(Value::Null);
    let (Some(first), Some(last)) = (has.first(), has.last()) else { return keys };
    if let Some(unit) = col.unit() {
        let (Some(first), Some(last)) = (first.as_str(), last.as_str()) else { return keys };
        let (mut out, mut k) = (Vec::new(), first.to_string());
        while out.len() < 3000 {
            out.push(Value::from(k.clone()));
            if k.as_str() >= last {
                out.extend(blank);
                return out;
            }
            let Some(n) = next_bucket(&k, unit) else { return keys };
            k = n;
        }
        return keys;
    }
    if let Some(b) = &col.bucket {
        let ns = has.iter().filter_map(number).map(|n| n as i64);
        let (lo, hi) = match b.as_str() {
            "day_of_week" => (1, 7),
            "month_of_year" => (1, 12),
            "quarter_of_year" => (1, 4),
            _ => (ns.clone().min().unwrap_or(0), ns.max().unwrap_or(0)),
        };
        let mut all: Vec<i64> = (lo..=hi).collect();
        if b == "day_of_week" && prefs().sunday {
            all.rotate_right(1);
        }
        return all.into_iter().map(Value::from).chain(blank).collect();
    }
    if let (Some(w), Some(lo), Some(hi)) = (col.bin_width, number(first), number(last)) {
        let n = ((hi - lo) / w).round();
        if n > 400.0 {
            return keys;
        }
        return (0..=n as i64).map(|i| Value::from(tidy(lo + i as f64 * w))).chain(blank).collect();
    }
    keys
}
/// Buang sisa hitungan seperti 0,30000000000000004.
fn tidy(v: f64) -> f64 {
    format!("{v:.11e}").parse().unwrap_or(v)
}

pub struct Pick {
    pub x: Option<usize>,
    pub ys: Vec<usize>,
    pub by: Option<usize>,
    pub dims: Vec<usize>,
    pub nums: Vec<usize>,
}

/// Sumbu mendatar yang lengkap (celah waktu ikut diisi) dan paling banyak enam deret.
pub fn shape(res: &Res, x: usize, ys: &[usize], by: Option<usize>, add: impl Fn(usize) -> bool, slots: &mut Slots) -> Model {
    let (cols, rows, xc) = (&res.cols, &res.rows, &res.cols[x]);
    let ordered = xc.bucket.is_some() || xc.bin_width.is_some() || xc.is_time() || xc.is_num() && !xc.role("raw");
    let mut keys = distinct(rows, x);
    if ordered {
        keys.sort_by(by_value);
        keys = fill_keys(xc, keys);
    }
    let n = keys.len();
    let index: HashMap<String, usize> = keys.iter().enumerate().map(|(i, k)| (key_of(k), i)).collect();
    let make = |key: String, name: String, ci: usize, add: bool| Series { key, name, ci, add, values: vec![None; n], ..Series::default() };
    let mut series: Vec<Series> = Vec::new();
    if let Some(by) = by {
        let (y, mut at) = (ys[0], HashMap::new());
        let add = add(y);
        for r in rows {
            let k = key_of(&r[by]);
            let si = *at.entry(k.clone()).or_insert_with(|| {
                let name = if r[by].is_null() { "(empty)".into() } else { show(&r[by], &cols[by], &Fmt::default()) };
                series.push(Series { raw: Some(r[by].clone()), ..make(k, name, y, add) });
                series.len() - 1
            });
            let Some(&i) = index.get(&key_of(&r[x])) else { continue };
            let (cell, v) = (&mut series[si].values[i], number(&r[y]));
            *cell = match *cell {
                Some(old) if add => Some(old + v.unwrap_or(0.0)),
                _ => v,
            };
        }
    } else {
        for &y in ys {
            let mut s = make(format!("m:{}", cols[y].name), cols[y].label.clone(), y, add(y));
            for r in rows {
                let Some(&i) = index.get(&key_of(&r[x])) else { continue };
                // Beberapa baris di titik yang sama dijumlahkan, jangan sampai yang terakhir menimpa yang lain.
                s.values[i] = match (s.values[i], number(&r[y])) {
                    (Some(a), Some(b)) => Some(a + b),
                    (a, b) => a.or(b),
                };
            }
            series.push(s);
        }
    }
    let mut hidden = 0;
    if series.len() > COLORS {
        let sum = |s: &Series| s.values.iter().flatten().map(|v| v.abs()).sum::<f64>();
        let mut rank: Vec<usize> = (0..series.len()).collect();
        rank.sort_by(|&a, &b| sum(&series[b]).partial_cmp(&sum(&series[a])).unwrap_or(Ordering::Equal));
        let add = series[0].add;
        rank.truncate(if add { COLORS - 1 } else { COLORS });
        let (mut keep, mut rest) = (Vec::new(), Vec::new());
        for (i, s) in series.into_iter().enumerate() {
            if rank.contains(&i) { keep.push(s) } else { rest.push(s) }
        }
        series = keep;
        if add {
            let mut o = make("\u{1}rest".into(), format!("Other ({})", rest.len()), rest[0].ci, true);
            for (i, v) in rest.iter().flat_map(|s| s.values.iter().enumerate()) {
                if let Some(v) = v {
                    o.values[i] = Some(o.values[i].unwrap_or(0.0) + v);
                }
            }
            o.rest = true;
            series.push(o);
        } else {
            hidden = rest.len();
        }
    }
    if ordered {
        for v in series.iter_mut().filter(|s| s.add).flat_map(|s| &mut s.values) {
            v.get_or_insert(0.0);
        }
    }
    paint(&mut series, slots);
    Model { x: Axis { col: xc.clone(), keys, ordered }, series, hidden, ..Model::default() }
}

pub fn paint(series: &mut [Series], slots: &mut Slots) {
    let mut used: HashSet<usize> = slots.values().copied().collect();
    for k in 0..series.len() {
        if series[k].rest {
            series[k].slot = None;
            continue;
        }
        if !slots.contains_key(&series[k].key) {
            let now: HashSet<usize> = series.iter().filter_map(|s| slots.get(&s.key).copied()).collect();
            let taken = if used.len() < COLORS { &used } else { &now };
            let i = (0..COLORS).find(|i| !taken.contains(i)).unwrap_or(COLORS - 1);
            slots.insert(series[k].key.clone(), i);
            used.insert(i);
        }
        series[k].slot = slots.get(&series[k].key).copied();
    }
}

/// Kolom waktu yang benar-benar berjalan. "Monday" sampai "Sunday" berputar, jadi tidak punya arah.
pub fn timely(c: &Col) -> bool {
    if c.bucket.is_some() { c.unit().is_some() } else { c.is_time() }
}
/// Garis lurus yang paling dekat ke semua titik. Dua titik belum bisa disebut arah. Hasilnya: nilai di nol dan kemiringan.
pub fn straight(pts: &[(f64, f64)]) -> Option<(f64, f64)> {
    let n = pts.len() as f64;
    let (mx, my) = (pts.iter().map(|p| p.0).sum::<f64>() / n, pts.iter().map(|p| p.1).sum::<f64>() / n);
    let wide = pts.iter().map(|p| (p.0 - mx).powi(2)).sum::<f64>();
    if pts.len() < 3 || wide == 0.0 {
        return None;
    }
    let slope = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>() / wide;
    Some((my - slope * mx, slope))
}

/// Kolom pembanding milik sebuah ukuran.
pub fn earlier(cols: &[Col], i: usize) -> Option<usize> {
    cols.iter().position(|c| c.role("before") && c.of.as_ref() == Some(&cols[i].name))
}
/// Nama masa pembandingnya, misalnya "Nov 2026" atau "a year earlier". lean: tanpa tahun kalau masih tahun ini.
pub fn past_name(v: &Versus, lean: bool) -> String {
    if let (Some(from), Some(to), false) = (&v.from, &v.to, v.open) {
        return between(from, to, if lean { pieces(&prefs().now).map(|p| p.y) } else { None });
    }
    match v.how.as_str() {
        "year" => "a year earlier".into(),
        "step" => {
            let step = match (v.unit.as_str(), v.n) {
                ("day", 7) => "week",
                ("month", 3) => "quarter",
                ("month", 12) => "year",
                ("minute", 60) => "hour",
                (u, _) => u,
            };
            format!("previous {step}")
        }
        _ => "previous period".into(),
    }
}
/// Nama titik yang jadi pasangan sebuah titik di sumbu waktu, misalnya "3 Nov 2026" untuk 3 Dec 2026.
pub fn twin(key: &Value, c: &Col, v: &Versus) -> String {
    let (Some(k), true) = (key.as_str(), timely(c)) else { return String::new() };
    let unit = c.unit().unwrap_or("day");
    let back = |k: &str| match v.unit.as_str() {
        "month" => pieces(k).map(|p| {
            // Tanggal yang tidak ada di bulan tujuannya bergeser ke bulan berikutnya.
            let at = p.y * 12 + p.m - 1 - v.n;
            iso(stamp(&format!("{:04}-{:02}-01", at.div_euclid(12), at.rem_euclid(12) + 1)).unwrap_or(0) + (p.d - 1) * 86400 + p.h * 3600 + p.i * 60, true)
        }),
        u => stamp(k).map(|t| iso(t - v.n * if u == "day" { 86400 } else { 60 }, true)),
    };
    match (back(k), next_bucket(k, unit).and_then(|n| back(&n))) {
        (Some(a), Some(b)) => between(&a, &b, None),
        _ => String::new(),
    }
}
/// add: titik tanpa data berarti nol, kecuali sebelum datanya mulai.
pub fn against(res: &Res, x: usize, y: usize, add: bool) -> Option<Past> {
    let (v, at, xc) = (res.versus.as_ref()?, earlier(&res.cols, y)?, &res.cols[x]);
    let m = shape(res, x, &[at], None, |_| false, &mut Slots::new());
    let mut values = m.series.into_iter().next()?.values;
    if let (true, Some(from)) = (add, values.iter().position(Option::is_some)) {
        values[from..].iter_mut().for_each(|v| *v = Some(v.unwrap_or(0.0)));
    }
    let name = past_name(v, false);
    let of = m.x.keys.iter().map(|k| match twin(k, xc, v) {
        t if t.is_empty() => name.clone(),
        t if v.partial && running(k, xc.unit()) => t + ", to this point",
        t => t,
    });
    Some(Past { of: of.collect(), values, lean: past_name(v, true), name, how: v.how.clone() })
}
/// Perubahan dari old ke now. Kosong kalau tidak ada pembandingnya.
pub fn shift(now: Option<f64>, old: Option<f64>) -> Option<f64> {
    match (now, old) {
        (Some(n), Some(o)) if o != 0.0 => Some((n - o) / o.abs()),
        _ => None,
    }
}
pub fn grew(p: f64) -> String {
    num(p.abs() * 100.0, 0, if p.abs() < 0.01 { 2 } else { 1 }) + "%"
}
/// "Orders" jadi "orders" di tengah kalimat, tapi "SKU" dibiarkan.
pub fn small(s: &str) -> String {
    let mut c = s.chars();
    match (c.next(), c.clone().next()) {
        (Some(a), Some(b)) if a.is_ascii_uppercase() && b.is_ascii_lowercase() => a.to_ascii_lowercase().to_string() + c.as_str(),
        _ => s.into(),
    }
}

/// Apakah sebuah perubahan kabar baik.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mood {
    Flat,
    Good,
    Bad,
}
pub fn verdict(diff: Option<f64>, down: bool) -> Mood {
    match diff {
        Some(d) if d != 0.0 => if (d > 0.0) != down { Mood::Good } else { Mood::Bad },
        _ => Mood::Flat,
    }
}

/// Angka yang paling layak dibaca dulu dari sebuah grafik.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Say {
    pub big: String,
    pub pc: Option<f64>,
    pub note: String,
}

/// Letak nilai tertinggi yang positif.
pub fn peak(vs: &[Option<f64>]) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (i, v) in vs.iter().enumerate().filter_map(|(i, v)| v.map(|v| (i, v))) {
        if v > 0.0 && best.is_none_or(|b| v > b.1) {
            best = Some((i, v));
        }
    }
    best.map(|b| b.0)
}

/// Dua rentang yang adil dibandingkan. Satuan paling awal tidak dipakai karena datanya bisa baru mulai di tengah jalan.
/// Bulan dan triwulan yang belum genap dua tahun dibandingkan dengan bulan yang sama setahun sebelumnya.
fn rivals(keys: &[Value], n: usize, unit: &str) -> Option<(usize, usize, String)> {
    let (most, lag, yearly) = match unit {
        "day" => (30, 30, false),
        "week" => (13, 13, false),
        "month" => (12, 12, true),
        "quarter" => (4, 4, true),
        _ => return None,
    };
    let p = most.min(n.checked_sub(1 + lag)?);
    if p < if yearly { most / 4 } else { most } {
        return None;
    }
    if p == most {
        return Some((p, lag, format!("last {p} {unit}s, against the {p} before")));
    }
    let name = |i: usize| date(keys[i].as_str().unwrap_or_default(), Some(unit), false);
    let (from, to) = (name(n - p), name(n - 1));
    let from = if from[from.len() - 4..] == to[to.len() - 4..] { from[..from.len() - 5].to_string() } else { from };
    Some((p, lag, format!("{from} to {to}, against the same {unit}s a year before")))
}

/// Satuan waktu yang masih berjalan tidak ikut dihitung supaya pembandingnya adil.
pub fn headline(m: &Model, o: &Opts, adds: bool, res: &Res) -> Option<Say> {
    let (keys, col, all) = (&m.x.keys, &m.x.col, &m.series);
    let s = all.first()?;
    if col.bin_width.is_some() {
        return None;
    }
    let (c, f, unit) = (&res.cols[s.ci], o.fmt(&res.cols[s.ci]), col.unit());
    let same = all.iter().all(|x| x.ci == s.ci);
    if let (Some(v), Some(at), true) = (&res.versus, earlier(&res.cols, s.ci), same) {
        let say = |rows: &[&Vec<Value>], note: &dyn Fn(bool) -> String| {
            let sum = |i: usize| rows.iter().filter_map(|r| number(&r[i])).fold(None, |t: Option<f64>, v| Some(t.unwrap_or(0.0) + v));
            let old = sum(at);
            sum(s.ci).map(|now| Say { big: brief(now, c, f, 2), pc: shift(Some(now), old), note: note(old.is_some()) })
        };
        // Seluruh rentang dibanding rentang sebelumnya, asal boleh dijumlahkan. Kalau tidak, titik terakhirnya saja.
        if adds && !v.open && v.how != "step" {
            return say(&res.rows.iter().collect::<Vec<_>>(), &|_| format!("in total, against {}", past_name(v, false)));
        }
        let (xi, last) = (res.cols.iter().position(|c| c == col), keys.iter().rev().find(|k| !k.is_null()));
        if let (Some(xi), Some(last), Some(u), true) = (xi, last, unit, adds || all.len() == 1) {
            let now = running(last, unit);
            let rows: Vec<_> = res.rows.iter().filter(|r| &r[xi] == last).collect();
            return say(&rows, &|had| {
                let against = if had { format!(", against {}{}", if now { "the same point in " } else { "" }, twin(last, col, v)) } else { String::new() };
                format!("for {}{}{against}", date(last.as_str().unwrap_or_default(), Some(u), false), if now { " so far" } else { "" })
            });
        }
    }
    if let Some(u) = unit {
        if all.len() > 1 && (!adds || !same) {
            return None;
        }
        let n = keys.iter().position(|k| k.is_null() || running(k, unit)).unwrap_or(keys.len());
        if n < 2 {
            return None;
        }
        let name = |i: usize| date(keys[i].as_str().unwrap_or_default(), unit, false);
        if adds {
            let sum = |a: usize, b: usize| all.iter().flat_map(|s| &s.values[a..b]).flatten().sum::<f64>();
            if let Some((p, lag, note)) = rivals(keys, n, u) {
                let now = sum(n - p, n);
                return Some(Say { big: brief(now, c, f, 2), pc: shift(Some(now), Some(sum(n - p - lag, n - lag))), note });
            }
            return Some(Say { big: brief(sum(0, n), c, f, 2), pc: None, note: format!("in total, {} to {}", name(0), name(n - 1)) });
        }
        let (now, old) = (s.values[n - 1], s.values[n - 2]);
        let against = if old.is_some() { format!(", against {}", name(n - 2)) } else { String::new() };
        return now.map(|v| Say { big: show(&Value::from(v), c, f), pc: shift(now, old), note: format!("for {}{against}", name(n - 1)) });
    }
    if all.len() > 1 || col.is_time() || keys.len() < 2 {
        return None;
    }
    let i = peak(&s.values)?;
    Some(Say { big: o.name(&keys[i], col), pc: None, note: format!("{} {}, the highest", show_n(s.values[i], c, f), small(&c.label)) })
}

/// Jumlah per nama dari semua waktu, ditambah perubahan antara dua waktu terakhir yang sudah lengkap.
/// Ukuran yang tidak boleh dijumlahkan memakai nilai waktu terakhirnya.
fn ranked(res: &Res, x: usize, y: usize, by: usize, adds: bool, slots: &mut Slots) -> Model {
    #[derive(Default)]
    struct Sum {
        k: Value,
        v: Option<f64>,
        now: Option<f64>,
        old: Option<f64>,
    }
    let tc = &res.cols[by];
    let mut times: Vec<Value> = distinct(&res.rows, by).into_iter().filter(|k| !k.is_null() && !running(k, tc.unit())).collect();
    times.sort_by(by_value);
    let two = match times.as_slice() {
        [.., old, now] => Some((now.clone(), old.clone())),
        _ => None,
    };
    let last = times.last();
    let (mut sums, mut at): (Vec<Sum>, HashMap<String, usize>) = Default::default();
    for r in &res.rows {
        let i = *at.entry(key_of(&r[x])).or_insert_with(|| {
            sums.push(Sum { k: r[x].clone(), ..Sum::default() });
            sums.len() - 1
        });
        let (o, v) = (&mut sums[i], number(&r[y]));
        if adds {
            o.v = Some(o.v.unwrap_or(0.0) + v.unwrap_or(0.0));
        }
        if Some(&r[by]) == last {
            o.now = v;
        }
        if two.as_ref().is_some_and(|t| t.1 == r[by]) {
            o.old = v;
        }
    }
    if !adds {
        sums.iter_mut().for_each(|o| o.v = o.now);
    }
    sums.sort_by(|a, b| b.v.unwrap_or(f64::NEG_INFINITY).partial_cmp(&a.v.unwrap_or(f64::NEG_INFINITY)).unwrap_or(Ordering::Equal));
    let rows = sums.iter().map(|o| {
        let mut r = vec![Value::Null; res.cols.len()];
        (r[x], r[y]) = (o.k.clone(), o.v.map_or(Value::Null, Value::from));
        r
    });
    let flat = Res { cols: res.cols.clone(), rows: rows.collect(), ..Res::default() };
    let mut m = shape(&flat, x, &[y], None, |_| adds, slots);
    let tag = |k: &Value| {
        let k = k.as_str().unwrap_or_default();
        match (tc.unit(), pieces(k)) {
            (Some("month"), Some(p)) => MONTHS[p.m as usize - 1].to_string(),
            (u, _) => date(k, u, true),
        }
    };
    m.moves = two.map(|(now, old)| {
        let of: HashMap<String, Option<f64>> = sums.iter().map(|o| (key_of(&o.k), shift(o.now.or(if adds { Some(0.0) } else { o.old }), o.old))).collect();
        Moves { title: format!("{} vs {}", tag(&now), tag(&old)), of: m.x.keys.iter().map(|k| of.get(&key_of(k)).copied().flatten()).collect() }
    });
    m
}

/// Pilihan tampilan sebuah kartu.
#[derive(Clone, Debug, Default)]
pub struct Opts {
    pub kind: String,
    pub formats: HashMap<String, Fmt>,
    pub stack: String,
    pub labels: String,
    pub goal: Option<(f64, String)>,
    /// Batas atas meterannya diambil dari pertanyaan lain, tapi angkanya belum ada.
    pub lost: bool,
    pub trendline: bool,
    pub zero: bool,
    pub missing: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub label: String,
    /// Yang turun justru yang bagus.
    pub down: bool,
    pub exact: bool,
    pub spot: bool,
    pub icon: Option<String>,
    pub head: bool,
    /// Garis skala, keterangan deret, dan nilai di tiap batang. Diatur dari slide.
    pub lines: bool,
    pub legend: bool,
    pub values: bool,
}
thread_local! { static PLAIN: &'static Fmt = Box::leak(Box::default()); }
impl Opts {
    pub fn fmt(&self, c: &Col) -> &Fmt {
        self.formats.get(&c.name).unwrap_or(PLAIN.with(|p| *p))
    }
    pub fn name(&self, k: &Value, c: &Col) -> String {
        if k.is_null() { "(empty)".into() } else { show(k, c, self.fmt(c)) }
    }
}

pub fn is_key(c: &Col) -> bool {
    ["pk", "fk", "latitude", "longitude"].iter().any(|s| c.means(s))
}
pub fn extra(c: &Col) -> bool {
    c.role("before") || c.role("change")
}
/// Dua ukuran masih enak dibaca dalam satu sumbu kalau satuannya sama dan besarnya tidak terpaut jauh.
pub fn together(res: &Res, a: usize, b: usize) -> bool {
    let unit = |i: usize| res.cols[i].semantic.as_deref().filter(|s| ["money", "percent"].contains(s));
    let span = |i: usize| res.rows.iter().filter_map(|r| number(&r[i])).fold(0.0_f64, |m, v| m.max(v.abs()));
    let (x, y) = (span(a), span(b));
    unit(a) == unit(b) && (x == 0.0 || y == 0.0 || x.max(y) / x.min(y) <= 25.0)
}
/// Apakah jumlah dan hitungan di balik sebuah kolom boleh dijumlahkan lagi.
pub fn additive(ask: &Value, cols: &[Col], i: usize) -> bool {
    let nth = cols[..i].iter().filter(|c| c.role("metric")).count();
    let agg = ask.get("query").and_then(|q| q.get("aggs")).and_then(|a| a.get(nth)).and_then(|a| a.get("fn")).and_then(Value::as_str);
    cols[i].role("metric") && matches!(agg, Some("count" | "sum"))
}

/// Kolom mana jadi sumbu, ukuran, dan pembeda warna.
pub fn roles(res: &Res, viz: &Value, kind: &str) -> Pick {
    let cols = &res.cols;
    let at = |v: Option<&Value>| v.and_then(Value::as_str).and_then(|n| cols.iter().position(|c| c.name == n));
    let tagged = cols.iter().any(|c| c.role("dim") || c.role("metric"));
    let (mut dims, mut nums) = (Vec::new(), Vec::new());
    for (i, c) in cols.iter().enumerate().filter(|(_, c)| !extra(c)) {
        if if tagged { c.role("metric") } else { c.is_num() && !is_key(c) } { nums.push(i) } else { dims.push(i) }
    }
    if tagged {
        nums.retain(|&i| cols[i].is_num() || cols[i].ty == "unknown" || cols[i].ty == "bool");
    }
    // Hasil SQL yang semuanya angka: kolom pertama jadi sumbu.
    if !tagged && dims.is_empty() && nums.len() > 1 {
        dims.push(nums.remove(0));
    }
    let time = dims.iter().copied().find(|&i| cols[i].is_time() || cols[i].bucket.is_some());
    let x = at(viz.get("x")).or_else(|| if kind == "box" && !dims.is_empty() { crowd(res, &dims, &nums) } else { time.or(dims.first().copied()) });
    let mut ys: Vec<usize> = viz.get("y").and_then(Value::as_array).into_iter().flatten().filter_map(|v| at(Some(v))).collect();
    let free = |nums: &[usize]| nums.iter().copied().filter(|&i| Some(i) != x).collect::<Vec<_>>();
    if kind == "combo" {
        if ys.len() < 2 {
            for i in free(&nums) {
                if !ys.contains(&i) {
                    ys.push(i);
                }
            }
            ys.truncate(2);
        }
        return Pick { x, ys, by: None, dims, nums };
    }
    if ys.is_empty() {
        ys = free(&nums);
        if let Some(&first) = ys.first() {
            ys.retain(|&i| together(res, first, i));
        }
    }
    let none = viz.get("by").and_then(Value::as_str) == Some("");
    let mut by = if none { None } else { at(viz.get("by")) };
    if by.is_none() && !none && tagged {
        by = dims.iter().copied().find(|&i| Some(i) != x);
    }
    Pick { by: by.filter(|&b| Some(b) != x), x, ys, dims, nums }
}

/// Sumbu bawaan kotak sebaran: kelompok yang tiap namanya punya banyak nilai. Waktu paling akhir, karena biasanya waktulah yang
/// membuat nilainya berubah-ubah. Di hasil SQL, nomor hari atau nomor cabang juga bisa jadi kelompok selama masih ada angka lain.
fn crowd(res: &Res, dims: &[usize], nums: &[usize]) -> Option<usize> {
    let cols = &res.cols;
    let rank = |i: usize| if cols[i].is_time() || cols[i].bucket.is_some() { 2 } else if cols[i].means("pk") || cols[i].means("fk") { 1 } else { 0 };
    let mut list = dims.to_vec();
    list.sort_by_key(|i| rank(*i));
    if cols[list[0]].role("dim") {
        return Some(list[0]);
    }
    let kinds = |i: usize| res.rows.iter().map(|r| key_of(&r[i])).collect::<HashSet<_>>().len();
    let many = |i: usize| kinds(i) * 5 <= res.rows.len();
    list.iter().copied().find(|i| many(*i)).or_else(|| nums.iter().copied().find(|i| nums.len() > 1 && cols[*i].ty == "int" && many(*i))).or_else(|| list.iter().copied().min_by_key(|i| kinds(*i)))
}

/// Baris sebagai titik. Tiga kelompok terbesar punya warnanya sendiri, sisanya jadi satu. y: kolom ukurannya.
fn groups(res: &Res, y: usize, by: Option<usize>, slots: &mut Slots, shown: impl Fn(&[Value]) -> bool) -> Model {
    let cols = &res.cols;
    let mut groups: Vec<(Series, usize)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for r in res.rows.iter().filter(|r| shown(r)) {
        let key = by.map(|b| key_of(&r[b])).unwrap_or_default();
        let i = *at.entry(key.clone()).or_insert_with(|| {
            let name = match by {
                Some(b) if r[b].is_null() => "(empty)".into(),
                Some(b) => show(&r[b], &cols[b], &Fmt::default()),
                None => cols[y].label.clone(),
            };
            groups.push((Series { key, name, ci: y, ..Series::default() }, 0));
            groups.len() - 1
        });
        groups[i].1 += 1;
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g.1));
    let more = groups.len().saturating_sub(3);
    let mut series: Vec<Series> = groups.into_iter().take(3).map(|g| g.0).collect();
    if more > 0 {
        series.push(Series { key: "\u{1}".into(), name: format!("Other ({more})"), ci: y, rest: true, ..Series::default() });
    }
    paint(&mut series, slots);
    Model { series, ..Model::default() }
}
/// Dua ukuran yang berhadapan.
fn dots(res: &Res, viz: &Value, pick: &mut Pick, slots: &mut Slots) -> Model {
    let cols = &res.cols;
    let at = |v: Option<&Value>| v.and_then(Value::as_str).and_then(|n| cols.iter().position(|c| c.name == n));
    let nums: Vec<usize> = (0..cols.len()).filter(|&i| cols[i].is_num() && !is_key(&cols[i])).collect();
    let x = at(viz.get("x")).filter(|&i| cols[i].is_num()).or(nums.first().copied()).unwrap_or(0);
    let y = viz.get("y").and_then(Value::as_array).into_iter().flatten().filter_map(|v| at(Some(v))).find(|&i| i != x).or(nums.iter().copied().find(|&i| i != x)).unwrap_or(1.min(cols.len() - 1));
    let by = at(viz.get("by"));
    (pick.x, pick.ys, pick.by) = (Some(x), vec![y], by);
    groups(res, y, by, slots, |r| number(&r[x]).is_some() && number(&r[y]).is_some())
}

/// Bentuk bawaan kalau pengguna belum memilih sendiri.
fn auto_shape(res: &Res) -> &'static str {
    let (cols, rows) = (&res.cols, &res.rows);
    if !cols.iter().any(|c| c.role("dim") || c.role("metric")) {
        return if cols.len() == 1 && rows.len() == 1 && cols[0].is_num() { "number" } else { "table" };
    }
    let pick = |r: &str| (0..cols.len()).filter(|&i| cols[i].role(r)).collect::<Vec<_>>();
    let (dims, mut nums) = (pick("dim"), pick("metric"));
    nums.retain(|&i| cols[i].is_num());
    if crate::atlas::spots(res, &Value::Null).is_some_and(|(a, b)| dims.contains(&a) && dims.contains(&b)) {
        return "map";
    }
    let time = dims.iter().map(|&i| &cols[i]).find(|c| c.is_time() || c.bucket.is_some());
    match (dims.len(), nums.len()) {
        (_, 0) | (3.., _) => "table",
        (0, n) => if n == 1 { "number" } else { "table" },
        (1, n) => {
            // Dua ukuran yang satuannya beda digambar berdampingan supaya dua-duanya kelihatan.
            if n == 2 && rows.len() > 1 && rows.len() <= 40 && blocked("combo", res).is_none() && !together(res, nums[0], nums[1]) {
                return "combo";
            }
            if let Some(t) = time {
                return if t.unit().is_none() && t.bucket.is_some() || rows.len() < 2 { "bar" } else { "line" };
            }
            if cols[dims[0]].bin_width.is_some() {
                return "bar";
            }
            let long = rows.iter().take(50).map(|r| show(&r[0], &cols[dims[0]], &Fmt::default()).chars().count()).max().unwrap_or(0);
            if rows.len() > 60 { "table" } else if rows.len() > 8 || long > 12 { "row" } else { "bar" }
        }
        (_, n) if time.is_some() => if n == 1 { "line" } else { "table" },
        // Tabel silang tidak punya tempat untuk pembandingnya.
        (_, n) => if n == 1 && !cols.iter().any(extra) { "pivot" } else { "table" },
    }
}
/// Alasan sebuah bentuk belum bisa dipakai untuk hasil ini.
pub fn blocked(kind: &str, res: &Res) -> Option<&'static str> {
    let p = roles(res, &Value::Null, "");
    let grouped = p.dims.first().is_some_and(|&i| res.cols[i].role("dim"));
    match kind {
        "table" => None,
        "map" => crate::atlas::plan(res, &Value::Null).err(),
        _ if p.nums.is_empty() && p.ys.is_empty() => Some("Needs at least one number column."),
        "number" | "gauge" => None,
        "scatter" => (res.cols.iter().filter(|c| c.is_num()).count() < 2).then_some("Needs two number columns."),
        "trend" => (!res.cols.iter().any(|c| c.is_time() || c.bucket.is_some())).then_some("Needs one time group, for example by month."),
        _ if p.x.is_none() => Some("Needs at least one group."),
        "combo" if p.nums.iter().filter(|&&i| Some(i) != p.x).count() < 2 => Some("Needs two measures, for example revenue and number of orders."),
        "combo" | "waterfall" => (p.dims.len() > 1 && grouped).then_some("Needs exactly one group."),
        "box" => (p.dims.len() < 2 && grouped).then_some("Needs two groups, for example city and month. Each box shows how much the second one varies."),
        "pivot" => None,
        "heat" | "flow" => (p.dims.len() < 2).then_some("Needs two groups."),
        _ => None,
    }
}
/// Bentuk yang benar-benar digambar: pilihan pengguna kalau bisa, kalau tidak yang paling dekat.
pub fn shape_of(res: &Res, viz: &Value) -> String {
    match viz.get("type").and_then(Value::as_str) {
        Some(t) if blocked(t, res).is_some() => "table".into(),
        Some(t) => t.into(),
        None => auto_shape(res).into(),
    }
}
/// Kartu yang isinya satu angka.
pub fn is_kpi(kind: &str) -> bool {
    ["number", "trend", "gauge"].contains(&kind)
}

thread_local! {
    // Warna tiap kartu diingat selama aplikasi terbuka supaya tetap sama saat disaring.
    // Pemecah yang berbeda punya ingatan sendiri: per kanal dan per kota tidak berebut warna.
    static SLOTS: RefCell<HashMap<(String, String), Slots>> = RefCell::default();
}

/// Lupakan warna satu kartu, supaya warnanya dibagi ulang.
pub fn forget(id: &str) {
    SLOTS.with(|s| s.borrow_mut().retain(|k, _| k.0 != id));
}

/// Semua yang dibutuhkan untuk menggambar satu kartu.
pub struct Chart {
    pub res: Rc<Res>,
    pub opts: Opts,
    pub pick: Pick,
    pub model: Option<Rc<Model>>,
    pub map: Option<Rc<crate::maps::Map>>,
    pub say: Option<Say>,
    pub slots: Slots,
    pub viz: Value,
    pub ask: Value,
    /// Kolom yang isinya menentukan warna. Kosong: warnanya menempel ke ukuran.
    pub by: String,
}
impl Chart {
    /// Warna yang sedang dipakai, untuk disimpan bersama pertanyaannya.
    pub fn colors(&self) -> Option<Value> {
        (self.slots.len() > 1).then(|| serde_json::json!({ "by": self.by, "set": self.slots }))
    }
    /// Warna yang dibagikan menurut isi datanya, dan belum disimpan bersama pertanyaannya. Warna sebuah ukuran selalu sama, jadi tidak ikut.
    pub fn new_colors(&self) -> Vec<(String, usize)> {
        if self.by.is_empty() && !["share", "pie"].contains(&self.opts.kind.as_str()) {
            return Vec::new();
        }
        let has = |v: &Value, k: &str| v.get(k).is_some_and(|n| n.is_u64());
        let saved = &self.viz["colors"];
        let mine = saved["by"].as_str().unwrap_or_default() == self.by;
        self.slots.iter().filter(|(k, _)| !has(&self.viz["paint"], k) && !(mine && has(&saved["set"], k))).map(|(k, n)| (k.clone(), *n)).collect()
    }
    /// Pilihan tampilan yang hanya dipakai satu jenis grafik.
    pub fn on(&self, k: &str, or: bool) -> bool {
        self.viz.get(k).and_then(Value::as_bool).unwrap_or(or)
    }
    pub fn text(&self, k: &str) -> &str {
        self.viz.get(k).and_then(Value::as_str).unwrap_or_default()
    }
    /// Kelompok yang jadi kolom di tabel silang dan peta panas.
    pub fn across(&self) -> usize {
        let (dims, name) = (&self.pick.dims, self.text("pivotCol"));
        dims.iter().copied().find(|&i| self.res.cols[i].name == name).unwrap_or(dims[dims.len() - 1])
    }
    /// Kelompok yang jadi baris, dan yang jadi kolom, di tabel silang.
    pub fn cross(&self) -> (Vec<usize>, Vec<usize>) {
        let dims = &self.pick.dims;
        match self.viz["across"].as_u64() {
            Some(k) => {
                let (rows, cols) = dims.split_at(dims.len().saturating_sub(k as usize));
                (rows.to_vec(), cols.to_vec())
            }
            None if dims.len() < 2 => (dims.clone(), Vec::new()),
            None => {
                let one = self.across();
                (dims.iter().copied().filter(|i| *i != one).collect(), vec![one])
            }
        }
    }
    /// Ukuran yang ditulis di tabel silang: yang dipilih, atau semuanya.
    pub fn measures(&self) -> Vec<usize> {
        if self.viz["y"].is_array() { self.pick.ys.clone() } else { self.pick.nums.iter().copied().filter(|i| !self.pick.dims.contains(i)).collect() }
    }
}

/// Target dari pertanyaan lain ditulis sebagai angka biasa. Selama angkanya belum ada, targetnya tidak digambar.
/// Di meteran, target itu jadi batas atasnya.
pub fn aimed(viz: &Value, t: Option<&Target>) -> Value {
    let mut v = viz.clone();
    if v["goal"]["card"].is_i64() {
        let name = v["goal"]["label"].as_str().filter(|s| !s.is_empty()).map(String::from);
        let gauge = v["type"] == "gauge";
        match t.filter(|t| !t.value.is_null()) {
            Some(t) => {
                v["goal"] = json!({ "value": t.value, "label": name.unwrap_or_else(|| t.name.clone()) });
                if gauge {
                    v["max"] = t.value.clone();
                }
            }
            None if gauge => v["goal"] = json!({ "lost": true }),
            None => crate::query::unset(&mut v, "goal"),
        }
    }
    v
}

pub fn chart(res: Rc<Res>, card: &Card, id: &str) -> Chart {
    chart_with(res, card, id, None)
}
/// held: warna yang sudah dicatat presentasinya. Kalau ada, warnanya sama di semua halaman, apa pun yang lebih dulu dilihat halaman ini.
pub fn chart_with(res: Rc<Res>, card: &Card, id: &str, held: Option<&Held>) -> Chart {
    let (viz, ask, cols) = (&aimed(&card.viz, res.goal.as_ref()), &card.ask, &res.cols);
    let kind = shape_of(&res, viz);
    let get = |k: &str| viz.get(k);
    let text = |k: &str| get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let flag = |k: &str| get(k).and_then(Value::as_bool);
    let mut pick = roles(&res, viz, &kind);
    let adds_at = |i: usize| additive(ask, cols, i);
    // Rata-rata per kota tidak bisa dijumlahkan jadi rata-rata keseluruhan, jadi pemecahnya tetap dipakai.
    let rest: Vec<usize> = pick.dims.iter().copied().filter(|&i| Some(i) != pick.x).collect();
    if let (None, [one]) = (pick.by, rest.as_slice())
        && cols[*one].role("dim") && !pick.ys.iter().all(|&i| adds_at(i))
    {
        pick.by = Some(*one);
    }
    let mut formats: HashMap<String, Fmt> = get("formats").and_then(Value::as_object).into_iter().flatten().map(|(k, v)| (k.clone(), Fmt::read(Some(v)))).collect();
    if let Some(n) = get("decimals").and_then(Value::as_u64) {
        for &i in &pick.ys {
            formats.entry(cols[i].name.clone()).or_default().decimals.get_or_insert(n.min(8) as usize);
        }
    }
    for c in cols.iter().filter(|c| c.role("before")) {
        if let (false, Some(f)) = (formats.contains_key(&c.name), c.of.as_ref().and_then(|n| formats.get(n)).cloned()) {
            formats.insert(c.name.clone(), f);
        }
    }
    let stack = match get("stack") {
        Some(Value::Bool(true)) => "stack".into(),
        v => v.and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("none").to_string(),
    };
    let or = |s: String, d: &str| if s.is_empty() { d.to_string() } else { s };
    let goal = get("goal").and_then(|g| Some((number(g.get("value")?)?, g.get("label").and_then(Value::as_str).unwrap_or_default().to_string())));
    let opts = Opts {
        formats, stack, goal,
        lost: get("goal").is_some_and(|g| g["lost"] == true),
        labels: or(text("labels"), "auto"),
        missing: or(text("missing"), "line"),
        trendline: flag("trendline") == Some(true),
        zero: flag("zero") == Some(true),
        min: get("min").and_then(number),
        max: get("max").and_then(number),
        label: text("label"),
        down: text("good") == "down",
        exact: flag("exact") == Some(true),
        spot: flag("spot") != Some(false),
        icon: Some(text("icon")).filter(|s| !s.is_empty()),
        head: flag("head") != Some(false),
        lines: flag("lines") != Some(false),
        legend: flag("legend") != Some(false),
        values: flag("values") == Some(true),
        kind: kind.clone(),
    };
    // Kolom yang isinya menentukan warna. Kosong berarti warnanya menempel ke ukuran.
    let painter = match kind.as_str() {
        "flow" => pick.x,
        "funnel" | "trend" | "gauge" | "number" | "waterfall" | "box" => None,
        _ => pick.by,
    };
    let key = (id.to_string(), painter.map(|i| cols[i].name.clone()).unwrap_or_default());
    let numbers = |v: Option<&Value>| v.and_then(Value::as_object).into_iter().flatten().filter_map(|(k, n)| Some((k.clone(), n.as_u64()? as usize))).collect::<Slots>();
    let saved = || numbers(get("colors").filter(|c| c.get("by").and_then(Value::as_str).unwrap_or_default() == key.1).and_then(|c| c.get("set")));
    let mut slots = SLOTS.with(|s| s.borrow().get(&key).cloned()).unwrap_or_else(saved);
    if let Some(h) = held {
        slots.extend(h.get(&key.1).into_iter().flatten().map(|(k, n)| (k.clone(), *n)));
        slots.extend(saved());
    }
    slots.extend(numbers(get("paint")));

    let adds = !pick.ys.is_empty() && pick.ys.iter().all(|&i| adds_at(i));
    let whole = ["share", "pie", "funnel", "waterfall"].contains(&kind.as_str());
    let plots = whole || ["line", "area", "bar", "combo", "row"].contains(&kind.as_str());
    let model = match (pick.x, pick.ys.first()) {
        (Some(x), Some(&y)) if plots => Some(match pick.by {
            Some(by) if kind == "row" && opts.stack == "change" && cols[by].unit().is_some() => ranked(&res, x, y, by, adds, &mut slots),
            _ => {
                let add = |i: usize| opts.missing != "gap" && adds_at(i) && !pick.dims.is_empty();
                let (ys, by) = if whole { (&pick.ys[..1], None) } else { (&pick.ys[..], pick.by) };
                let mut fresh = Slots::new();
                let mut m = shape(&res, x, ys, by, add, if whole && kind != "funnel" { &mut fresh } else { &mut slots });
                if !whole && kind != "combo" && ys.len() == 1 && (by.is_none() || adds) {
                    m.past = against(&res, x, y, add(y));
                }
                m
            }
        }),
        _ if kind == "scatter" => Some(dots(&res, viz, &mut pick, &mut slots)),
        _ if kind == "map" => crate::maps::pick(&res, viz, &mut pick).map(|(lat, lon)| {
            let y = pick.ys.first().copied().unwrap_or(lat);
            groups(&res, y, pick.by, &mut slots, |r| crate::maps::place(&r[lat], &r[lon]).is_some())
        }),
        _ => None,
    };
    let say = model.as_ref().filter(|_| opts.head).and_then(|m| match kind.as_str() {
        "combo" | "row" | "funnel" | "waterfall" | "scatter" | "map" => None,
        "share" | "pie" => {
            let vs = &m.series[0].values;
            let (top, all) = (peak(vs)?, vs.iter().flatten().map(|v| v.max(0.0)).sum::<f64>());
            (m.x.keys.len() > 1).then(|| Say { big: opts.name(&m.x.keys[top], &m.x.col), pc: None, note: format!("{}% of {}", (vs[top].unwrap_or(0.0) / all * 100.0).round(), small(&cols[pick.ys[0]].label)) })
        }
        _ => headline(m, &opts, adds, &res),
    });
    let mut c = Chart { by: key.1.clone(), opts, pick, model: model.map(Rc::new), map: None, say, slots, viz: viz.clone(), ask: ask.clone(), res };
    if kind == "map" {
        c.map = crate::maps::Map::new(&c).map(Rc::new);
    }
    let more = crate::cells::dyed(&c);
    c.slots.extend(more);
    SLOTS.with(|s| s.borrow_mut().insert(key, c.slots.clone()));
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bind::wanted;

    fn res(v: Value) -> Rc<Res> {
        Rc::new(serde_json::from_value(v).unwrap())
    }
    fn monthly(n: i64) -> Rc<Res> {
        let rows: Vec<Value> = (0..n).map(|i| json!([format!("{}-{:02}-01", 2025 + i / 12, i % 12 + 1), 100 + i])).collect();
        res(json!({ "cols": [{ "name": "m", "label": "Month", "ty": "date", "role": "dim", "bucket": "month" }, { "name": "n", "label": "Orders", "ty": "int", "role": "metric" }], "rows": rows }))
    }
    fn card(viz: Value) -> Card {
        Card { viz, ask: json!({ "query": { "aggs": [{ "fn": "sum" }] } }), ..Card::default() }
    }

    #[test]
    fn a_goal_from_another_peek_waits_for_its_number() {
        let v = json!({ "type": "bar", "goal": { "card": 7, "col": "n" } });
        assert_eq!(wanted(&v), Some(json!({ "card": 7, "col": "n" })));
        assert_eq!(wanted(&json!({ "goal": { "value": 5 } })), None);
        assert_eq!(wanted(&json!({ "type": "table", "goal": { "card": 7 } })), None);
        let t = |value: Value| Target { name: "Target 2026".into(), value, ..Target::default() };
        assert_eq!(aimed(&v, None), json!({ "type": "bar" }));
        assert_eq!(aimed(&v, Some(&t(Value::Null))), json!({ "type": "bar" }));
        let mut res = (*monthly(3)).clone();
        res.goal = Some(t(json!("12.5")));
        let goal = |v: Value| chart(Rc::new(res.clone()), &card(v), "sasaran").opts.goal;
        assert_eq!(goal(v), Some((12.5, "Target 2026".into())));
        assert_eq!(goal(json!({ "type": "bar", "goal": { "card": 7, "label": "Batas" } })), Some((12.5, "Batas".into())));
        // Di meteran, targetnya jadi batas atas. Tanpa angkanya, batas yang lama tidak dipakai diam-diam.
        let v = json!({ "type": "gauge", "max": 9, "goal": { "card": 7 } });
        let gauge = |v: &Value, value: Value| chart(monthly(3), &card(aimed(v, Some(&t(value)))), "meteran").opts;
        let (had, none) = (gauge(&v, json!(200)), gauge(&v, Value::Null));
        assert_eq!((had.max, had.goal, had.lost), (Some(200.0), Some((200.0, "Target 2026".into())), false));
        assert_eq!((none.goal, none.lost), (None, true));
        // Target yang diketik tidak berubah.
        assert_eq!(goal(json!({ "type": "bar", "goal": { "value": 3 } })), Some((3.0, String::new())));
    }

    #[test]
    fn time_gaps_are_filled_and_headline_compares_fairly() {
        crate::format::set_prefs("2026-12-24 10:00:00", &Default::default());
        let c = chart(monthly(24), &card(json!({ "type": "bar" })), "a");
        // Desember 2026 masih berjalan, jadi yang dihitung sampai November.
        let say = c.say.unwrap();
        assert_eq!(say.note, "Feb to Nov 2026, against the same months a year before");
        assert_eq!(say.big, "1,175");
        let mut gap = (*monthly(5)).clone();
        gap.rows.remove(2);
        let m = chart(Rc::new(gap), &card(json!({})), "b").model.unwrap();
        assert_eq!(m.x.keys.len(), 5);
        assert_eq!(m.series[0].values[2], Some(0.0));
    }

    #[test]
    fn small_series_are_folded_and_keep_their_colors() {
        let rows: Vec<Value> = (0..9).map(|i| json!(["2026-01-01", format!("c{i}"), 10 - i])).collect();
        let r = res(json!({ "cols": [{ "name": "m", "ty": "date", "role": "dim", "bucket": "month" }, { "name": "c", "ty": "text", "role": "dim" }, { "name": "n", "label": "N", "ty": "int", "role": "metric" }], "rows": rows }));
        let m = chart(r.clone(), &card(json!({ "type": "bar", "stack": true })), "c").model.unwrap();
        let names: Vec<_> = m.series.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["c0", "c1", "c2", "c3", "c4", "Other (4)"]);
        assert_eq!(m.series[5].values, [Some(14.0)]);
        let mut less = (*r).clone();
        less.rows.drain(..3);
        let again = chart(Rc::new(less), &card(json!({ "type": "bar", "stack": true })), "c").model.unwrap();
        assert_eq!((again.series[0].name.as_str(), again.series[0].slot), ("c3", Some(3)));
    }

    #[test]
    fn colors_noted_with_the_slides_win_over_what_this_page_saw_first() {
        let r = |names: &[&str]| res(json!({ "cols": [{ "name": "c", "ty": "text", "role": "dim" }, { "name": "n", "label": "N", "ty": "int", "role": "metric" }], "rows": names.iter().map(|n| json!([n, 5])).collect::<Vec<_>>() }));
        let viz = json!({ "type": "share", "colors": { "by": "", "set": { "string:Card": 3 } }, "paint": { "string:Debit": 7 } });
        let held = Held::from([(String::new(), BTreeMap::from([("string:Cash".to_string(), 2)]))]);
        let slots = |id: &str, names: &[&str], held: Option<&Held>| chart_with(r(names), &card(viz.clone()), id, held);
        // Halaman yang satu melihat Cash sesudah QRIS, yang lain langsung keduanya.
        assert_eq!(slots("one", &["QRIS", "Cash"], None).slots["string:Cash"], 1);
        let c = slots("one", &["QRIS", "Cash", "Card", "Debit"], Some(&held));
        assert_eq!(["QRIS", "Cash", "Card", "Debit"].map(|k| c.slots[&format!("string:{k}")]), [0, 2, 3, 7]);
        // Yang disimpan bersama pertanyaannya tidak perlu dicatat lagi.
        let mut new: Vec<_> = c.new_colors().into_iter().map(|x| x.0).collect();
        new.sort();
        assert_eq!(new, ["string:Cash", "string:QRIS"]);
        assert!(chart(monthly(3), &card(json!({ "type": "bar" })), "two").new_colors().is_empty());
    }

    #[test]
    fn ranking_compares_the_last_two_finished_months() {
        crate::format::set_prefs("2026-12-24 10:00:00", &Default::default());
        let r = res(json!({ "cols": [{ "name": "b", "ty": "text", "role": "dim" }, { "name": "m", "ty": "date", "role": "dim", "bucket": "month" }, { "name": "n", "label": "N", "ty": "int", "role": "metric" }],
            "rows": [["x", "2026-10-01", 10], ["x", "2026-11-01", 15], ["x", "2026-12-01", 1], ["y", "2026-10-01", 40], ["y", "2026-11-01", 30]] }));
        let m = chart(r, &card(json!({ "type": "row", "x": "b", "by": "m", "stack": "change" })), "d").model.unwrap();
        assert_eq!(m.x.keys, [json!("y"), json!("x")]);
        let moves = m.moves.clone().unwrap();
        assert_eq!((moves.title.as_str(), moves.of), ("Nov vs Oct", vec![Some(-0.25), Some(0.5)]));
    }

    #[test]
    fn shapes_fall_back_when_the_result_does_not_fit() {
        assert_eq!(shape_of(&monthly(5), &json!({ "type": "flow" })), "table");
        assert_eq!(shape_of(&monthly(5), &json!({})), "line");
        assert_eq!(shape_of(&monthly(1), &json!({})), "bar");
    }
}
