//! Angka, uang, dan tanggal dalam gaya yang dipilih di Pengaturan.
use crate::data::Col;
use serde_json::{Map, Value};
use std::cell::RefCell;

#[derive(Clone, Debug)]
pub struct Prefs {
    pub indonesian: bool,
    pub currency: String,
    pub sunday: bool,
    pub now: String,
    /// Selisih jam di sini dengan UTC, dalam detik.
    pub ahead: i64,
}
thread_local! {
    static PREFS: RefCell<Prefs> = RefCell::new(Prefs { indonesian: false, currency: "Rp".into(), sunday: false, now: String::new(), ahead: 0 });
}
pub fn prefs() -> Prefs {
    PREFS.with(|p| p.borrow().clone())
}
pub fn set_prefs(now: &str, s: &Map<String, Value>) {
    let text = |k: &str| s.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    // Dibulatkan ke seperempat jam, supaya jeda saat bertanya ke mesin tidak ikut terhitung.
    let ahead = stamp(now).map_or(0, |t| ((t - utc()) as f64 / 900.0).round() as i64 * 900);
    PREFS.with(|p| *p.borrow_mut() = Prefs { ahead, indonesian: text("number_style") == "id", currency: text("currency"), sunday: text("week_start") == "sunday", now: now.into() });
}

const NB: char = '\u{a0}';
const MINUS: char = '\u{2212}';
const DASH: char = '\u{2013}';
pub const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
pub const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// Pilihan format sebuah kolom.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fmt {
    pub style: Option<String>,
    pub decimals: Option<usize>,
    pub prefix: String,
    pub suffix: String,
}
impl Fmt {
    pub fn read(v: Option<&Value>) -> Fmt {
        let text = |k: &str| v.and_then(|v| v.get(k)).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
        Fmt { style: text("style"), decimals: v.and_then(|v| v.get("decimals")).and_then(Value::as_u64).map(|n| n.min(8) as usize), prefix: text("prefix").unwrap_or_default(), suffix: text("suffix").unwrap_or_default() }
    }
    fn is(&self, s: &str) -> bool {
        self.style.as_deref() == Some(s)
    }
}

/// Nilai sel sebagai angka. Angka yang sangat panjang datang sebagai teks.
pub fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok().filter(|n: &f64| n.is_finite()),
        Value::Bool(b) => Some(*b as u8 as f64),
        _ => None,
    }
}

/// Angka yang diketik. Ok(None): kosong. Err: bukan angka.
pub fn read_num(s: &str) -> Result<Option<f64>, ()> {
    let t: String = s.chars().filter(|c| !c.is_whitespace()).collect::<String>().replace(MINUS, "-");
    if t.is_empty() {
        return Ok(None);
    }
    // Gaya Indonesia: "50.000" itu lima puluh ribu, tapi "12.5" dan "0.125" pasti maksudnya desimal.
    let grouped = || {
        let mut parts = t.trim_start_matches('-').split('.');
        let first = parts.next().unwrap_or_default();
        let rest: Vec<&str> = parts.collect();
        let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        (1..=3).contains(&first.len()) && digits(first) && !first.starts_with('0') && !rest.is_empty() && rest.iter().all(|r| r.len() == 3 && digits(r))
    };
    let plain = match prefs().indonesian {
        true if t.contains(',') || grouped() => t.replace('.', "").replacen(',', ".", 1),
        true => t.clone(),
        false => t.replace(',', ""),
    };
    if !plain.bytes().all(|b| b.is_ascii_digit() || b"+-.eE".contains(&b)) {
        return Err(());
    }
    plain.parse().ok().filter(|n: &f64| n.is_finite()).map(Some).ok_or(())
}
/// Angka sebagai JSON, tanpa ".0" kalau bulat.
pub fn json_num(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9e15 { Value::from(n as i64) } else { Value::from(n) }
}

/// Bulatkan ke sejumlah desimal. Yang tepat di tengah dibulatkan menjauhi nol.
fn fixed(a: f64, dec: usize) -> String {
    // Enam puluh angka tambahan cukup untuk menulis nilai persisnya, jadi yang tepat di tengah bisa dikenali.
    let long = format!("{:.*}", dec + 60, a.abs());
    let cut = long.len() - 60;
    let up = long.as_bytes()[cut] >= b'5';
    let mut d: Vec<u8> = long.as_bytes()[..cut].to_vec();
    if d.last() == Some(&b'.') {
        d.pop();
    }
    if up {
        let mut i = d.len();
        loop {
            if i == 0 {
                d.insert(0, b'1');
                break;
            }
            i -= 1;
            match d[i] {
                b'.' => {}
                b'9' => d[i] = b'0',
                _ => {
                    d[i] += 1;
                    break;
                }
            }
        }
    }
    String::from_utf8(d).unwrap_or_default()
}

pub fn num(v: f64, min: usize, max: usize) -> String {
    if !v.is_finite() {
        return v.to_string();
    }
    let a = v.abs();
    // Angka kecil diberi desimal tambahan supaya tidak terbaca nol.
    let dec = if a > 0.0 && a < 1.0 && max > 0 { (max as i32).max(1 - a.log10().floor() as i32).min(8) as usize } else { max };
    write(v < 0.0, &fixed(a, dec), min, max.max(dec))
}
fn write(neg: bool, digits: &str, min: usize, max: usize) -> String {
    let (int, frac) = digits.split_once('.').unwrap_or((digits, ""));
    let mut frac: String = frac.chars().take(max).collect();
    while frac.len() > min && frac.ends_with('0') {
        frac.pop();
    }
    while frac.len() < min {
        frac.push('0');
    }
    let (group, point) = if prefs().indonesian { ('.', ',') } else { (',', '.') };
    let zero = int.bytes().chain(frac.bytes()).all(|b| b == b'0');
    let mut out = String::new();
    if neg && !zero {
        out.push(MINUS);
    }
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(group);
        }
        out.push(c);
    }
    if !frac.is_empty() {
        out.push(point);
        out += &frac;
    }
    out
}
/// Isi sel sebagai angka lengkap. Angka yang terlalu panjang untuk f64 tetap utuh.
fn full(v: &Value, min: usize, max: usize) -> String {
    if let Value::String(s) = v {
        let t = s.strip_prefix('-').unwrap_or(s);
        let ok = !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit() || b == b'.') && t.matches('.').count() <= 1 && !t.starts_with('.') && !t.ends_with('.');
        return if ok { write(s.starts_with('-'), t, min, max) } else { s.clone() };
    }
    number(v).map_or_else(String::new, |n| num(n, min, max))
}

const UNITS: [(f64, &str); 4] = [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")];
fn unit_for(a: f64) -> (f64, &'static str) {
    UNITS.into_iter().find(|(n, _)| a >= *n).unwrap_or((1.0, ""))
}
/// Angka ringkas: 12.4K, 3.1M, 2B, 1.5T.
pub fn short(n: f64, max: usize) -> String {
    let a = n.abs();
    if a < 1000.0 {
        return num(n, 0, 2);
    }
    let (mut u, mut s) = unit_for(a);
    if fixed(a / u, max).parse::<f64>().unwrap_or(0.0) >= 1000.0 && u < 1e12 {
        (u, s) = unit_for(u * 1000.0);
    }
    num(n / u, 0, max) + s
}

/// Kolom perubahan berisi pecahan (0,1 artinya naik 10%), jadi tampil sebagai persen kecuali diatur lain.
pub fn is_pct(c: &Col, f: &Fmt) -> bool {
    f.is("percent") || f.style.is_none() && c.role("change")
}
fn is_money(c: &Col, f: &Fmt) -> bool {
    f.is("money") || f.style.is_none() && c.means("money")
}
fn money(t: String) -> String {
    let c = prefs().currency;
    if c.is_empty() {
        return t;
    }
    let (sign, body) = t.strip_prefix(MINUS).map_or(("", t.as_str()), |b| ("\u{2212}", b));
    let gap = if c.ends_with(|x: char| x.is_ascii_alphabetic()) { NB.to_string() } else { String::new() };
    format!("{sign}{c}{gap}{body}")
}

/// Satu gaya untuk seluruh label sumbu, dipilih dari nilai terbesarnya.
pub fn axis(top: f64, c: &Col, f: &Fmt) -> impl Fn(f64) -> String + use<> {
    let (pct, (u, s)) = (is_pct(c, f), if top >= 10000.0 { unit_for(top) } else { (1.0, "") });
    let (pre, post) = (if is_money(c, f) { String::new() } else { f.prefix.clone() }, f.suffix.clone());
    move |v| match (pct, v == 0.0) {
        (true, _) => num(v * 100.0, 0, 1) + "%",
        (_, true) => "0".into(),
        _ => format!("{pre}{}{s}{post}", num(v / u, 0, 2)),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Date {
    pub y: i64,
    pub m: i64,
    pub d: i64,
    pub h: i64,
    pub i: i64,
    pub s: i64,
    pub clock: bool,
}
pub fn pieces(s: &str) -> Option<Date> {
    let (day, time) = s.split_at_checked(s.find([' ', 'T']).unwrap_or(s.len()))?;
    let mut p = day.splitn(3, '-').map(|x| x.parse::<i64>());
    let (y, m, d) = (p.next()?.ok()?, p.next()?.ok()?, p.next()?.ok()?);
    if day.len() < 10 || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let mut t = time.trim_start_matches([' ', 'T']).splitn(3, ':').map(|x| x.get(..2).unwrap_or(x).parse::<i64>().ok());
    let h = t.next().flatten();
    Some(Date { y, m, d, h: h.unwrap_or(0), i: t.next().flatten().unwrap_or(0), s: t.next().flatten().unwrap_or(0), clock: h.is_some() })
}
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}
fn date_of(n: i64) -> (i64, i64, i64) {
    let z = n + 719468;
    let (era, doe) = (z.div_euclid(146097), z.rem_euclid(146097));
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1)
}
/// Detik sejak 1970, dibaca sebagai UTC.
pub fn stamp(s: &str) -> Option<i64> {
    pieces(s).map(|p| days(p.y, p.m, p.d) * 86400 + p.h * 3600 + p.i * 60 + p.s)
}
pub fn iso(t: i64, clock: bool) -> String {
    let ((y, m, d), r) = (date_of(t.div_euclid(86400)), t.rem_euclid(86400));
    if clock { format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", r / 3600, r / 60 % 60, r % 60) } else { format!("{y:04}-{m:02}-{d:02}") }
}

/// Awal satuan waktu berikutnya.
pub fn next_bucket(s: &str, unit: &str) -> Option<String> {
    let fixed = match unit {
        "minute" => 60,
        "hour" => 3600,
        "day" => 86400,
        "week" => 604800,
        _ => 0,
    };
    if fixed > 0 {
        return stamp(s).map(|t| iso(t + fixed, unit == "hour" || unit == "minute"));
    }
    let leap = match unit {
        "month" => 1,
        "quarter" => 3,
        "year" => 12,
        _ => return None,
    };
    let p = pieces(s)?;
    let n = p.y * 12 + p.m - 1 + leap;
    Some(format!("{:04}-{:02}-01", n.div_euclid(12), n.rem_euclid(12) + 1))
}
/// Satuan waktu yang sedang berjalan, jadi angkanya belum lengkap.
pub fn running(key: &Value, unit: Option<&str>) -> bool {
    let (Some(k), Some(u)) = (key.as_str(), unit) else { return false };
    let now = stamp(&prefs().now);
    let end = next_bucket(k, u).and_then(|n| stamp(&n));
    matches!((stamp(k), now, end), (Some(a), Some(n), Some(b)) if a <= n && n < b)
}

/// Tanggal yang enak dibaca, mengikuti satuan pengelompokannya.
pub fn date(s: &str, unit: Option<&str>, brief: bool) -> String {
    let Some(p) = pieces(s) else { return s.into() };
    let mon = MONTHS[p.m as usize - 1];
    let (day, clock) = (format!("{} {mon}", p.d), format!("{:02}:{:02}", p.h, p.i));
    let full = format!("{day} {}", p.y);
    match unit {
        Some("year") => p.y.to_string(),
        Some("quarter") => format!("Q{} {}", (p.m + 2) / 3, p.y),
        Some("month") => format!("{mon} {}", p.y),
        Some("week") if !brief => {
            let Some(e) = stamp(s).and_then(|t| pieces(&iso(t + 6 * 86400, false))) else { return full };
            let from = if e.y != p.y { full } else if e.m != p.m { day } else { p.d.to_string() };
            format!("{from}{DASH}{} {} {}", e.d, MONTHS[e.m as usize - 1], e.y)
        }
        Some("week") => day,
        Some("day") => if brief { day } else { full },
        Some("hour" | "minute") => if brief { clock } else { format!("{full} {clock}") },
        _ if p.clock => if p.s > 0 { format!("{full} {clock}:{:02}", p.s) } else { format!("{full} {clock}") },
        _ => full,
    }
}

/// Rentang waktu dalam kata-kata sesingkat mungkin. Tahun yang sama dengan `this_year` tidak ditulis.
pub fn between(from: &str, to: &str, this_year: Option<i64>) -> String {
    let (Some(a), Some(start), Some(end)) = (pieces(from), stamp(from), stamp(to)) else { return String::new() };
    let (Some(b), Some(z)) = (pieces(&iso(end - 1, true)), pieces(&iso(end, true))) else { return String::new() };
    let midnight = |p: Date| p.h == 0 && p.i == 0 && p.s == 0;
    let year = |y: i64| if Some(y) == this_year { String::new() } else { format!(" {y}") };
    let mon = |p: Date| MONTHS[p.m as usize - 1];
    let day = |p: Date| format!("{} {}", p.d, mon(p));
    let clock = |p: Date| format!("{:02}:{:02}", p.h, p.i);
    if midnight(a) && midnight(z) && a.d == 1 && z.d == 1 {
        return match (z.y - a.y) * 12 + z.m - a.m {
            1 => mon(a).to_string() + &year(a.y),
            12 if a.m == 1 => a.y.to_string(),
            3 if a.m % 3 == 1 => format!("Q{}{}", (a.m + 2) / 3, year(a.y)),
            _ if a.y == b.y => format!("{}{DASH}{}{}", mon(a), mon(b), year(a.y)),
            _ => format!("{} {}{DASH}{} {}", mon(a), a.y, mon(b), b.y),
        };
    }
    if (a.y, a.m, a.d) == (b.y, b.m, b.d) {
        if midnight(a) {
            return day(a) + &year(a.y) + &if midnight(z) { String::new() } else { format!(", until {}", clock(z)) };
        }
        let tail = if end - start == 3600 || end - start <= 60 { String::new() } else { format!("{DASH}{}", clock(z)) };
        return format!("{}{} {}{tail}", day(a), year(a.y), clock(a));
    }
    if a.y != b.y {
        return format!("{} {}{DASH}{} {}", day(a), a.y, day(b), b.y);
    }
    let from = if a.m == b.m { a.d.to_string() } else { day(a) };
    format!("{from}{DASH}{}{}", day(b), year(b.y))
}

pub fn part(v: &Value, bucket: &str) -> String {
    let raw = || v.as_str().map_or_else(|| v.to_string(), str::to_string);
    let Some(n) = number(v).map(|n| n as usize) else { return raw() };
    match bucket {
        "day_of_week" => n.checked_sub(1).and_then(|i| DAYS.get(i)).map_or_else(raw, |s| s.to_string()),
        "month_of_year" => n.checked_sub(1).and_then(|i| MONTHS.get(i)).map_or_else(raw, |s| s.to_string()),
        "quarter_of_year" => format!("Q{n}"),
        "hour_of_day" => format!("{n:02}:00"),
        _ => raw(),
    }
}

/// Isi sel sebagai teks, sesuai jenis kolom dan format pilihan pengguna.
pub fn show(v: &Value, c: &Col, f: &Fmt) -> String {
    let raw = || v.as_str().map_or_else(|| v.to_string(), str::to_string);
    if v.is_null() {
        return String::new();
    }
    if let Some(b) = &c.bucket {
        return if b.contains("_of_") { part(v, b) } else { date(&raw(), Some(b), false) };
    }
    if let (Some(w), Some(n)) = (c.bin_width, number(v)) {
        return format!("{}{DASH}{}", num(n, 0, 2), num(n + w, 0, 2));
    }
    if let Value::Bool(b) = v {
        return if *b { "Yes" } else { "No" }.into();
    }
    if c.is_num() || v.is_number() {
        if f.is("plain") || f.style.is_none() && ["pk", "fk", "latitude", "longitude"].iter().any(|s| c.means(s)) {
            return raw();
        }
        let n = number(v).unwrap_or(0.0);
        let (min, max) = (f.decimals.unwrap_or(0), f.decimals);
        let t = if is_pct(c, f) {
            num(n * 100.0, min, max.unwrap_or(1)) + "%"
        } else if f.is("compact") {
            short(n, max.unwrap_or(1))
        } else if is_money(c, f) {
            money(full(v, min, max.unwrap_or(if n.abs() >= 1000.0 { 0 } else { 2 })))
        } else {
            full(v, min, max.unwrap_or(2))
        };
        return format!("{}{t}{}", f.prefix, f.suffix);
    }
    if c.is_time() {
        return if f.is("raw") { raw() } else { date(&raw(), None, false) };
    }
    format!("{}{}{}", f.prefix, raw(), f.suffix)
}
pub fn show_n(v: Option<f64>, c: &Col, f: &Fmt) -> String {
    v.map_or_else(|| DASH.to_string(), |v| show(&Value::from(v), c, f))
}
/// Versi pendek untuk label di atas batang dan kotak angka. Ribuan kecil tetap ditulis utuh.
pub fn brief(v: f64, c: &Col, f: &Fmt, max: usize) -> String {
    if is_pct(c, f) {
        return show(&Value::from(v), c, f);
    }
    let a = v.abs();
    let t = if (1000.0..10000.0).contains(&a) { num(v, 0, 0) } else { short(v, max) };
    if is_money(c, f) { money(t) } else { format!("{}{t}{}", f.prefix, f.suffix) }
}

/// Nama ikon untuk arah perubahan.
pub fn grew_mark(d: f64) -> &'static str {
    if d > 0.0 { "arrowUp" } else if d < 0.0 { "arrowDown" } else { "" }
}
pub fn count(n: i64, word: &str) -> String {
    format!("{} {word}{}", num(n as f64, 0, 0), if n == 1 { "" } else { "s" })
}
fn utc() -> i64 {
    (nsh_core::time::unix_ms() / 1000.0) as i64
}
/// Jam UTC dari mesin sebagai tanggal dan jam di sini.
pub fn when(at: &str) -> String {
    stamp(at).map_or(String::new(), |t| date(&iso(t + prefs().ahead, true), Some("minute"), false))
}
/// Tanggal dan jam di sini untuk sebuah waktu dalam milidetik.
pub fn moment(ms: f64) -> String {
    date(&iso((ms / 1000.0) as i64 + prefs().ahead, true), Some("minute"), false)
}
/// Berapa detik yang lalu, dihitung dari jam UTC komputer ini.
pub fn past(at: &str) -> Option<i64> {
    stamp(at).map(|t| utc() - t)
}
pub fn ago(at: &str) -> String {
    past(at).map(gone).unwrap_or_default()
}
/// Berapa lama yang lalu, untuk waktu dalam milidetik.
pub fn ago_ms(ms: f64) -> String {
    gone(utc() - (ms / 1000.0) as i64)
}
fn gone(s: i64) -> String {
    let steps = [(31536000, "year"), (2592000, "month"), (604800, "week"), (86400, "day"), (3600, "hour"), (60, "minute")];
    steps.into_iter().find(|(n, _)| s >= *n).map_or("just now".into(), |(n, w)| count(s / n, w) + " ago")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn col(ty: &str, semantic: Option<&str>, bucket: Option<&str>) -> Col {
        Col { ty: ty.into(), semantic: semantic.map(Into::into), bucket: bucket.map(Into::into), ..Default::default() }
    }

    #[test]
    fn numbers_read_like_the_web_version() {
        // Pasangan kiri dan kanan diambil dari hasil format.js.
        for (v, want) in [(1234567.891, "1,234,567.89"), (0.125, "0.13"), (2.675, "2.67"), (1.005, "1"), (-0.004, "\u{2212}0.004"), (0.0, "0"), (999.999, "1,000"), (0.00012345, "0.00012")] {
            assert_eq!(num(v, 0, 2), want, "{v}");
        }
        for (v, want) in [(12430.0, "12.4K"), (999950.0, "1M"), (3.1e6, "3.1M"), (1.5e12, "1.5T"), (-2.0e9, "\u{2212}2B"), (42.5, "42.5")] {
            assert_eq!(short(v, 1), want, "{v}");
        }
        assert_eq!(fixed(2.5, 0), "3");
        assert_eq!(fixed(9.996, 2), "10.00");
    }

    #[test]
    fn cells_follow_their_column() {
        let f = Fmt::default();
        assert_eq!(show(&json!(118524000), &col("int", Some("money"), None), &f), "Rp\u{a0}118,524,000");
        assert_eq!(show(&json!("123456789012345678901"), &col("int", None, None), &f), "123,456,789,012,345,678,901");
        assert_eq!(show(&json!(6), &col("int", None, Some("day_of_week")), &f), "Saturday");
        assert_eq!(show(&json!(8), &col("int", None, Some("hour_of_day")), &f), "08:00");
        assert_eq!(show(&json!("2026-11-01"), &col("date", None, Some("month")), &f), "Nov 2026");
        assert_eq!(show(&json!("2026-12-28"), &col("date", None, Some("week")), &f), "28 Dec 2026\u{2013}3 Jan 2027");
        assert_eq!(show(&json!(4.2), &col("float", None, None), &Fmt { decimals: Some(2), ..Fmt::default() }), "4.20");
        assert_eq!(brief(9876.0, &col("int", None, None), &f, 1), "9,876");
        assert_eq!(brief(115734500.0, &col("int", Some("money"), None), &f, 1), "Rp\u{a0}115.7M");
    }

    #[test]
    fn ranges_say_no_more_than_needed() {
        for (from, to, want) in [("2026-10-01", "2026-11-01", "Oct"), ("2025-10-01", "2026-01-01", "Q4 2025"), ("2026-01-01", "2027-01-01", "2026"), ("2025-11-01", "2026-03-01", "Nov 2025\u{2013}Feb 2026"), ("2026-12-01", "2026-12-08", "1\u{2013}7 Dec"), ("2026-12-24", "2026-12-24 09:30:00", "24 Dec, until 09:30"), ("2026-12-24 08:00:00", "2026-12-24 09:00:00", "24 Dec 08:00")] {
            assert_eq!(between(from, to, Some(2026)), want);
        }
    }

    #[test]
    fn dates_move_across_months_and_years() {
        assert_eq!(next_bucket("2026-12-01", "month").as_deref(), Some("2027-01-01"));
        assert_eq!(next_bucket("2024-02-28", "day").as_deref(), Some("2024-02-29"));
        assert_eq!(next_bucket("2026-12-31 23:00:00", "hour").as_deref(), Some("2027-01-01 00:00:00"));
        for t in [0, 951782400, 1798761599, -86400] {
            assert_eq!(stamp(&iso(t, true)), Some(t));
        }
    }
}
