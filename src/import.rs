//! Baca CSV dan Excel, tebak tipe tiap kolom, lalu simpan sebagai tabel SQLite.
use crate::types::{Fail, Res};
use calamine::{Data, Reader, open_workbook_auto_from_rs};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use rusqlite::{Connection, types::Value as Sq};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Empty,
    Text(String),
    Int(i64),
    Num(f64),
    Bool(bool),
    Moment(NaiveDateTime),
}

pub struct Sheet {
    pub name: String,
    pub head: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
}

/// Cara membaca isi kolom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// 1234.5
    Number,
    /// 1.234,5
    NumberDot,
    /// 1,234.5
    NumberComma,
    Date,
    /// Hari dulu: 31/12/2024
    DateDmy,
    /// Bulan dulu: 12/31/2024
    DateMdy,
    Bool,
    Text,
    Skip,
}

#[derive(Clone, Debug, Serialize)]
pub struct ColPlan {
    pub name: String,
    pub kind: Kind,
    /// Pilihan lain yang juga cocok untuk seluruh isi kolom.
    pub options: Vec<Kind>,
    pub samples: Vec<String>,
    pub blanks: usize,
    pub note: Option<&'static str>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ColPick {
    pub name: String,
    pub kind: Kind,
}

const CP1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

fn decode(b: &[u8]) -> String {
    let wide = |b: &[u8], le: bool| {
        let u: Vec<u16> = b.chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        String::from_utf16_lossy(&u)
    };
    match b {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, rest @ ..] => wide(rest, true),
        [0xFE, 0xFF, rest @ ..] => wide(rest, false),
        _ => match std::str::from_utf8(b) {
            Ok(s) => s.to_string(),
            // Bukan UTF-8 berarti hampir pasti ekspor Windows lama.
            Err(_) => b.iter().map(|c| if (0x80..0xA0).contains(c) { CP1252[*c as usize - 0x80] } else { *c as char }).collect(),
        },
    }
}

fn delimiter(text: &str) -> u8 {
    let head: String = text.lines().take(30).collect::<Vec<_>>().join("\n");
    let mut best = (0usize, b',');
    for d in [b',', b';', b'\t', b'|'] {
        let mut r = csv::ReaderBuilder::new().has_headers(false).flexible(true).delimiter(d).from_reader(head.as_bytes());
        let n: Vec<usize> = r.records().flatten().map(|x| x.len()).collect();
        let Some(first) = n.first().copied() else { continue };
        let steady = n.iter().filter(|x| **x == first).count();
        let score = if first < 2 { 0 } else { steady * 100 / n.len().max(1) * 100 + first };
        if score > best.0 {
            best = (score, d);
        }
    }
    best.1
}

fn header(raw: Vec<String>, width: usize) -> Vec<String> {
    let mut used = HashSet::new();
    (0..width)
        .map(|i| {
            let n = raw.get(i).map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|s| !s.is_empty()).unwrap_or_else(|| format!("Column {}", i + 1));
            crate::query::compile::unique(&mut used, &n)
        })
        .collect()
}

fn read_csv(bytes: &[u8], name: &str) -> Res<Vec<Sheet>> {
    let text = decode(bytes);
    let mut r = csv::ReaderBuilder::new().has_headers(false).flexible(true).delimiter(delimiter(&text)).from_reader(text.as_bytes());
    let mut rows: Vec<Vec<String>> = vec![];
    for x in r.records() {
        let x = x.map_err(|e| Fail::with("The CSV can't be read.", e))?;
        if x.iter().any(|c| !c.trim().is_empty()) {
            rows.push(x.iter().map(|c| c.trim().to_string()).collect());
        }
    }
    if rows.is_empty() {
        return Err(Fail::new("The file is empty."));
    }
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let head = header(rows.remove(0), width);
    let rows = rows
        .into_iter()
        .map(|r| (0..width).map(|i| r.get(i).filter(|c| !c.is_empty()).map(|c| Cell::Text(c.clone())).unwrap_or(Cell::Empty)).collect())
        .collect();
    Ok(vec![Sheet { name: name.into(), head, rows }])
}

fn read_excel(bytes: Vec<u8>) -> Res<Vec<Sheet>> {
    let bad = |e: &dyn std::fmt::Display| Fail::with("The Excel file can't be read. If it has a password, remove it first.", e);
    let mut book = open_workbook_auto_from_rs(std::io::Cursor::new(bytes)).map_err(|e| bad(&e))?;
    let mut out = vec![];
    for name in book.sheet_names() {
        let Ok(range) = book.worksheet_range(&name) else { continue };
        let grid: Vec<Vec<Cell>> = range
            .rows()
            .map(|r| {
                r.iter()
                    .map(|c| match c {
                        Data::Empty | Data::Error(_) => Cell::Empty,
                        Data::String(s) if s.trim().is_empty() => Cell::Empty,
                        Data::String(s) => Cell::Text(s.trim().to_string()),
                        Data::Int(n) => Cell::Int(*n),
                        Data::Float(f) if f.fract() == 0.0 && f.abs() < 9e15 => Cell::Int(*f as i64),
                        Data::Float(f) => Cell::Num(*f),
                        Data::Bool(b) => Cell::Bool(*b),
                        Data::DateTime(d) => d.as_datetime().map(Cell::Moment).unwrap_or_else(|| Cell::Num(d.as_f64())),
                        Data::DateTimeIso(s) => crate::query::dates::parse_moment(s).map(|m| Cell::Moment(m.0)).unwrap_or_else(|| Cell::Text(s.clone())),
                        other => Cell::Text(other.to_string()),
                    })
                    .collect()
            })
            .collect();
        let filled = |r: &Vec<Cell>| r.iter().filter(|c| **c != Cell::Empty).count();
        let widest = grid.iter().take(50).map(filled).max().unwrap_or(0);
        if widest == 0 {
            continue;
        }
        // Judul laporan di baris atas dilewati: baris judul kolom biasanya terisi paling penuh.
        let at = grid.iter().position(|r| filled(r) * 10 >= widest * 6).unwrap_or(0);
        let width = grid.iter().map(Vec::len).max().unwrap_or(0);
        let mut rows: Vec<Vec<Cell>> = grid.into_iter().skip(at).collect();
        let head: Vec<String> = rows.remove(0).iter().map(show).collect();
        rows.retain(|r| filled(r) > 0);
        rows.iter_mut().for_each(|r| r.resize(width, Cell::Empty));
        // Kolom tanpa judul dan tanpa isi dibuang.
        let keep: Vec<usize> = (0..width).filter(|i| head.get(*i).is_some_and(|h| !h.is_empty()) || rows.iter().any(|r| r[*i] != Cell::Empty)).collect();
        let head = header(keep.iter().map(|i| head.get(*i).cloned().unwrap_or_default()).collect(), keep.len());
        let rows = rows.into_iter().map(|r| keep.iter().map(|i| r[*i].clone()).collect()).collect();
        out.push(Sheet { name, head, rows });
    }
    if out.is_empty() { Err(Fail::new("None of the sheets contain data.")) } else { Ok(out) }
}

pub fn read(bytes: Vec<u8>, file: &str) -> Res<Vec<Sheet>> {
    let stem = Path::new(file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Data".into());
    let ext = Path::new(file).extension().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "xlsx" | "xls" | "xlsm" | "xlsb" | "ods" => read_excel(bytes),
        "csv" | "tsv" | "txt" => read_csv(&bytes, &stem),
        _ if bytes.starts_with(b"PK") || bytes.starts_with(&[0xD0, 0xCF]) => read_excel(bytes),
        _ => Err(Fail::new("This file type is not supported yet. Use CSV, TSV, XLSX, XLS, or ODS.")),
    }
}

fn show(c: &Cell) -> String {
    match c {
        Cell::Empty => String::new(),
        Cell::Text(s) => s.clone(),
        Cell::Int(n) => n.to_string(),
        Cell::Num(n) => n.to_string(),
        Cell::Bool(b) => if *b { "ya" } else { "tidak" }.into(),
        Cell::Moment(t) if t.time() == NaiveTime::MIN => t.format("%Y-%m-%d").to_string(),
        Cell::Moment(t) => t.format("%Y-%m-%d %H:%M:%S").to_string(),
    }
}

/// Buang simbol mata uang dan persen, sisakan angkanya.
fn bare(s: &str) -> Option<(bool, &str)> {
    let mut t = s.trim();
    let mut neg = false;
    if let Some(x) = t.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        (t, neg) = (x.trim(), true);
    }
    for sign in 0..2 {
        if let Some(x) = t.strip_prefix('-') {
            if neg {
                return None;
            }
            (t, neg) = (x.trim_start(), true);
        }
        if sign == 0 {
            for p in ["Rp.", "Rp", "IDR", "USD", "US$", "$", "€", "£", "¥"] {
                if let Some(x) = t.strip_prefix(p) {
                    t = x.trim_start();
                    break;
                }
            }
        }
    }
    t = t.strip_suffix('%').map(str::trim_end).unwrap_or(t);
    t = t.strip_suffix(",-").unwrap_or(t);
    (t.as_bytes().first()?.is_ascii_digit()).then_some((neg, t))
}

fn number(s: &str, k: Kind) -> Option<Cell> {
    let (neg, t) = bare(s)?;
    let (group, point) = match k {
        Kind::Number => (None, '.'),
        Kind::NumberDot => (Some('.'), ','),
        Kind::NumberComma => (Some(','), '.'),
        _ => return None,
    };
    let (whole, frac) = match t.rsplit_once(point) {
        Some((a, b)) => (a, Some(b)),
        None => (t, None),
    };
    if frac.is_some_and(|f| f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let digits = match group {
        Some(g) if whole.contains(g) => {
            let mut p = whole.split(g);
            let first = p.next()?;
            if first.is_empty() || first.len() > 3 || !p.clone().all(|x| x.len() == 3) {
                return None;
            }
            whole.replace(g, "")
        }
        _ => whole.to_string(),
    };
    // Nol di depan dan deretan panjang berarti kode (telepon, NIK), bukan angka.
    if !digits.bytes().all(|b| b.is_ascii_digit()) || digits.len() > 15 || (digits.len() > 1 && digits.starts_with('0')) {
        return None;
    }
    let sign = if neg { "-" } else { "" };
    match frac {
        Some(f) => format!("{sign}{digits}.{f}").parse().ok().map(Cell::Num),
        None => format!("{sign}{digits}").parse().ok().map(Cell::Int),
    }
}

fn clock(s: &str) -> Option<NaiveTime> {
    let s = s.trim().trim_end_matches('Z').replace('.', ":").to_uppercase();
    let (s, half) = match (s.strip_suffix("AM"), s.strip_suffix("PM")) {
        (Some(x), _) => (x.trim().to_string(), Some(false)),
        (_, Some(x)) => (x.trim().to_string(), Some(true)),
        _ => (s, None),
    };
    let p: Vec<u32> = s.split(':').take(3).map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let h = match (p.first()?, half) {
        (12, Some(false)) => 0,
        (h, Some(true)) if *h < 12 => h + 12,
        (h, _) => *h,
    };
    NaiveTime::from_hms_opt(h, *p.get(1)?, p.get(2).copied().unwrap_or(0))
}

fn month(s: &str) -> Option<u32> {
    let s = s.to_lowercase();
    let all: [&[&str]; 12] = [
        &["jan", "januari", "january"], &["feb", "februari", "february", "peb"], &["mar", "maret", "march"], &["apr", "april"], &["mei", "may"], &["jun", "juni", "june"],
        &["jul", "juli", "july"], &["agu", "agustus", "august", "aug", "ags", "agt"], &["sep", "september", "sept"], &["okt", "oktober", "october", "oct"],
        &["nov", "november", "nop"], &["des", "desember", "december", "dec"],
    ];
    all.iter().position(|m| m.contains(&s.trim_end_matches('.'))).map(|i| i as u32 + 1)
}

fn moment(s: &str, k: Kind) -> Option<NaiveDateTime> {
    if let Some((t, _)) = crate::query::dates::parse_moment(s) {
        return Some(t);
    }
    let s = s.trim();
    let words: Vec<&str> = s.split([' ', ',']).filter(|w| !w.is_empty()).collect();
    let year = |y: &str| -> Option<i32> {
        let n: i32 = y.parse().ok()?;
        match y.len() {
            4 => Some(n),
            2 => Some(if n < 70 { 2000 + n } else { 1900 + n }),
            _ => None,
        }
    };
    // "31 Januari 2024" atau "January 31, 2024"
    if words.len() >= 3 && words[..2].iter().any(|w| month(w).is_some()) {
        let (d, m) = match month(words[1]) {
            Some(m) => (words[0], m),
            None => (words[1], month(words[0])?),
        };
        let date = NaiveDate::from_ymd_opt(year(words[2])?, m, d.parse().ok()?)?;
        let time = if words.len() > 3 { clock(&words[3..].join(" "))? } else { NaiveTime::MIN };
        return Some(date.and_time(time));
    }
    let (date, rest) = s.split_once(' ').unwrap_or((s, ""));
    let p: Vec<&str> = date.split(['/', '-', '.']).collect();
    if p.len() != 3 || p.iter().any(|x| x.is_empty()) {
        return None;
    }
    let d = if p[0].len() == 4 {
        NaiveDate::from_ymd_opt(year(p[0])?, p[1].parse().ok()?, p[2].parse().ok()?)?
    } else {
        let m = p[1].parse().ok().or_else(|| month(p[1]));
        match k {
            Kind::DateDmy => NaiveDate::from_ymd_opt(year(p[2])?, m?, p[0].parse().ok()?)?,
            Kind::DateMdy => NaiveDate::from_ymd_opt(year(p[2])?, p[0].parse().ok()?, p[1].parse().ok()?)?,
            _ => return None,
        }
    };
    Some(d.and_time(if rest.trim().is_empty() { NaiveTime::MIN } else { clock(rest)? }))
}

fn truth(s: &str) -> Option<bool> {
    match s.trim().to_lowercase().as_str() {
        "true" | "ya" | "yes" | "benar" | "y" => Some(true),
        "false" | "tidak" | "no" | "salah" | "n" => Some(false),
        _ => None,
    }
}

fn convert(c: &Cell, k: Kind) -> Option<Cell> {
    match (c, k) {
        (Cell::Empty, _) => Some(Cell::Empty),
        (c, Kind::Text) => Some(Cell::Text(show(c))),
        (Cell::Int(_) | Cell::Num(_), Kind::Number | Kind::NumberDot | Kind::NumberComma) => Some(c.clone()),
        (Cell::Text(s), Kind::Number | Kind::NumberDot | Kind::NumberComma) => number(s, k),
        (Cell::Moment(_), Kind::Date | Kind::DateDmy | Kind::DateMdy) => Some(c.clone()),
        (Cell::Text(s), Kind::Date | Kind::DateDmy | Kind::DateMdy) => moment(s, k).map(Cell::Moment),
        (Cell::Bool(_), Kind::Bool) => Some(c.clone()),
        (Cell::Text(s), Kind::Bool) => truth(s).map(Cell::Bool),
        _ => None,
    }
}

pub fn plan(s: &Sheet) -> Vec<ColPlan> {
    (0..s.head.len())
        .map(|i| {
            let vals: Vec<&Cell> = s.rows.iter().map(|r| &r[i]).filter(|c| **c != Cell::Empty).collect();
            let fits = |k: Kind| !vals.is_empty() && vals.iter().all(|c| convert(c, k).is_some());
            let mut options: Vec<Kind> =
                [Kind::Number, Kind::NumberDot, Kind::NumberComma, Kind::Date, Kind::DateDmy, Kind::DateMdy, Kind::Bool].into_iter().filter(|k| fits(*k)).collect();
            let texts = || vals.iter().filter_map(|c| if let Cell::Text(t) = c { Some(t.as_str()) } else { None });
            let has = |c: char| texts().any(|t| t.contains(c));
            // "15.000" bisa berarti lima belas ribu atau 15 koma nol.
            let grouped = |k: Kind, sep: char| options.contains(&k) && texts().filter(|t| t.contains(sep)).all(|t| bare(t).is_some_and(|(_, b)| b.split(sep).skip(1).all(|p| p.len() == 3 || p.contains([',', '.']))));
            let mut note = None;
            let kind = if has('.') && grouped(Kind::NumberDot, '.') {
                if options.contains(&Kind::Number) {
                    note = Some("Dots are read as thousands separators.");
                }
                Kind::NumberDot
            } else if has(',') && grouped(Kind::NumberComma, ',') {
                if options.contains(&Kind::NumberDot) {
                    note = Some("Commas are read as thousands separators.");
                }
                Kind::NumberComma
            } else {
                options.first().copied().unwrap_or(Kind::Text)
            };
            if kind == Kind::DateDmy && options.contains(&Kind::DateMdy) {
                note = Some("Dates are read day first, then month.");
            }
            // Tanpa titik atau koma, ketiga cara baca angka sama saja.
            if !has('.') && !has(',') && options.contains(&Kind::Number) {
                options.retain(|k| !matches!(k, Kind::NumberDot | Kind::NumberComma));
            }
            if options.contains(&Kind::Date) {
                options.retain(|k| !matches!(k, Kind::DateDmy | Kind::DateMdy));
            }
            options.extend([Kind::Text, Kind::Skip]);
            ColPlan { name: s.head[i].clone(), kind, options, samples: vals.iter().take(3).map(|c| show(c)).collect(), blanks: s.rows.len() - vals.len(), note }
        })
        .collect()
}

pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    let out: String = out.trim_matches('_').chars().take(60).collect();
    if out.is_empty() || out.starts_with("sqlite_") { format!("data_{out}").trim_end_matches('_').into() } else { out }
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    New,
    Replace,
    Append,
}

/// Simpan lembar sebagai tabel. Semua atau tidak sama sekali.
pub fn store(path: &Path, s: &Sheet, picks: &[ColPick], want: &str, mode: Mode) -> Res<String> {
    if picks.len() != s.head.len() {
        return Err(Fail::new("The column choices don't match the file. Upload it again."));
    }
    let cols: Vec<usize> = (0..picks.len()).filter(|i| picks[*i].kind != Kind::Skip).collect();
    if cols.is_empty() {
        return Err(Fail::new("Pick at least one column."));
    }
    let q = |n: &str| format!("\"{}\"", n.replace('"', "\"\""));
    let mut c = Connection::open(path)?;
    let t = c.transaction()?;
    let exists = |n: &str| t.query_row("SELECT COUNT(*) > 0 FROM sqlite_master WHERE name = ?1 COLLATE NOCASE", [n], |r| r.get::<_, bool>(0));
    let mut name = if mode == Mode::New { slug(want) } else { want.to_string() };
    if mode == Mode::New {
        let base = name.clone();
        let mut i = 2;
        while exists(&name)? {
            name = format!("{base}_{i}");
            i += 1;
        }
    } else if !exists(&name)? {
        return Err(Fail::not_found("The target table"));
    }
    let mut used = HashSet::new();
    let names: Vec<String> = cols.iter().map(|i| crate::query::compile::unique(&mut used, &picks[*i].name)).collect();
    if mode == Mode::Append {
        let mut st = t.prepare(&format!("SELECT name FROM pragma_table_info({})", q(&name).replace('"', "'")))?;
        let have: Vec<String> = st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        if let Some(n) = names.iter().find(|n| !have.iter().any(|h| h.eq_ignore_ascii_case(n))) {
            return Err(Fail::new(format!("Column \"{n}\" doesn't exist in the target table. Match the column headings, or choose to replace the contents.")));
        }
    } else {
        if mode == Mode::Replace {
            t.execute(&format!("DROP TABLE {}", q(&name)), [])?;
        }
        let defs: Vec<String> = cols
            .iter()
            .zip(&names)
            .map(|(i, n)| {
                let k = picks[*i].kind;
                let part = |f: &dyn Fn(&Cell) -> bool| s.rows.iter().filter_map(|r| convert(&r[*i], k)).any(|c| f(&c));
                let ty = match k {
                    Kind::Text | Kind::Skip => "TEXT",
                    Kind::Bool => "BOOLEAN",
                    Kind::Number | Kind::NumberDot | Kind::NumberComma => if part(&|c| matches!(c, Cell::Num(_))) { "REAL" } else { "INTEGER" },
                    _ => if part(&|c| matches!(c, Cell::Moment(m) if m.time() != NaiveTime::MIN)) { "DATETIME" } else { "DATE" },
                };
                format!("{} {ty}", q(n))
            })
            .collect();
        t.execute(&format!("CREATE TABLE {} ({})", q(&name), defs.join(", ")), [])?;
    }
    {
        let marks = vec!["?"; cols.len()].join(", ");
        let list: Vec<String> = names.iter().map(|n| q(n)).collect();
        let timed: Vec<bool> = cols.iter().map(|i| s.rows.iter().filter_map(|r| convert(&r[*i], picks[*i].kind)).any(|c| matches!(c, Cell::Moment(m) if m.time() != NaiveTime::MIN))).collect();
        let mut st = t.prepare(&format!("INSERT INTO {} ({}) VALUES ({marks})", q(&name), list.join(", ")))?;
        for r in &s.rows {
            let vals = cols.iter().zip(&timed).map(|(i, timed)| match convert(&r[*i], picks[*i].kind) {
                None | Some(Cell::Empty) => Sq::Null,
                Some(Cell::Text(x)) => Sq::Text(x),
                Some(Cell::Int(n)) => Sq::Integer(n),
                Some(Cell::Num(n)) => Sq::Real(n),
                Some(Cell::Bool(b)) => Sq::Integer(b as i64),
                Some(Cell::Moment(m)) => Sq::Text(m.format(if *timed { "%Y-%m-%d %H:%M:%S" } else { "%Y-%m-%d" }).to_string()),
            });
            st.execute(rusqlite::params_from_iter(vals))?;
        }
    }
    t.commit()?;
    Ok(name)
}

pub fn drop_table(path: &Path, name: &str) -> Res<()> {
    Connection::open(path)?.execute(&format!("DROP TABLE IF EXISTS \"{}\"", name.replace('"', "\"\"")), [])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str) -> (Sheet, Vec<ColPlan>) {
        let s = read(text.as_bytes().to_vec(), "Data Toko.csv").unwrap().remove(0);
        let p = plan(&s);
        (s, p)
    }

    #[test]
    fn indonesian_and_english_numbers() {
        let (_, p) = one("a;b;c;d\n1.234.567,89;1,234.5;15.000;12\n10,5;7;950;8\n");
        assert_eq!(p.iter().map(|c| c.kind).collect::<Vec<_>>(), [Kind::NumberDot, Kind::NumberComma, Kind::NumberDot, Kind::Number]);
        assert!(p[2].note.is_some() && p[2].options.contains(&Kind::Number));
        assert_eq!(number("Rp 15.000,-", Kind::NumberDot), Some(Cell::Int(15000)));
        assert_eq!(number("(1,250.50)", Kind::NumberComma), Some(Cell::Num(-1250.5)));
        assert_eq!(number("12,5%", Kind::NumberDot), Some(Cell::Num(12.5)));
    }

    #[test]
    fn codes_stay_text() {
        let (_, p) = one("hp,nik,berat\n081234567890,3174012345678901,0.567\n081298765432,3174019876543210,1.234\n");
        assert_eq!(p.iter().map(|c| c.kind).collect::<Vec<_>>(), [Kind::Text, Kind::Text, Kind::Number]);
    }

    #[test]
    fn dates_in_many_shapes() {
        let d = |s: &str, k| moment(s, k).map(|t| t.to_string());
        assert_eq!(d("31/12/2024", Kind::DateDmy).unwrap(), "2024-12-31 00:00:00");
        assert_eq!(d("12/31/2024 3:05 PM", Kind::DateMdy).unwrap(), "2024-12-31 15:05:00");
        assert_eq!(d("17 Agustus 2024", Kind::Date).unwrap(), "2024-08-17 00:00:00");
        assert_eq!(d("Aug 17, 2024", Kind::Date).unwrap(), "2024-08-17 00:00:00");
        assert_eq!(d("31/12/2024", Kind::DateMdy), None);
        let (_, p) = one("t\n01/02/2024\n03/04/2024\n");
        assert_eq!((p[0].kind, p[0].note.is_some()), (Kind::DateDmy, true));
        let (_, p) = one("t\n01/13/2024\n03/04/2024\n");
        assert_eq!(p[0].kind, Kind::DateMdy);
    }

    #[test]
    fn old_windows_files_and_messy_headers() {
        let s = read(b"nama,nama,\nCaf\xe9 \x96 A,1,2\n".to_vec(), "x.csv").unwrap().remove(0);
        assert_eq!(s.head, ["nama", "nama_2", "Column 3"]);
        assert_eq!(s.rows[0][0], Cell::Text("Café – A".into()));
        assert!(read(b"\n\n".to_vec(), "x.csv").is_err());
        assert!(read(b"%PDF-1.7".to_vec(), "x.pdf").is_err());
    }

    #[test]
    fn tables_can_be_created_replaced_and_extended() {
        let dir = std::env::temp_dir().join(format!("tilik-import-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("u.db");
        let (s, p) = one("Tanggal,Kota \"A\",Total\n2024-01-01,Solo,10\n2024-01-02,,2.5\n");
        let picks: Vec<ColPick> = p.iter().map(|c| ColPick { name: c.name.clone(), kind: c.kind }).collect();
        assert_eq!(store(&db, &s, &picks, "Data Toko!", Mode::New).unwrap(), "data_toko");
        assert_eq!(store(&db, &s, &picks, "Data Toko!", Mode::New).unwrap(), "data_toko_2");
        store(&db, &s, &picks, "data_toko", Mode::Append).unwrap();
        let q = |x: &str| -> (i64, f64, i64) { Connection::open(&db).unwrap().query_row(x, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap() };
        assert_eq!(q("SELECT COUNT(*), SUM(Total), COUNT(\"Kota \"\"A\"\"\") FROM data_toko"), (4, 25.0, 2));
        store(&db, &s, &picks, "data_toko", Mode::Replace).unwrap();
        assert_eq!(q("SELECT COUNT(*), SUM(Total), 0 FROM data_toko").0, 2);
        assert!(store(&db, &s, &picks, "tidak_ada", Mode::Append).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
