//! Baca CSV dan Excel, tebak tipe tiap kolom, lalu simpan sebagai tabel DuckDB.
use crate::drivers::duck;
use crate::types::{Fail, Res};
mod excel;
pub use excel::read_file as read_excel_file;
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use duckdb::types::{TimeUnit, Value as Duck};
use duckdb::{Connection, appender_params_from_iter};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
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
    spool: Option<excel::Spool>,
}

impl Sheet {
    pub fn len(&self) -> usize {
        self.spool.as_ref().map_or(self.rows.len(), |s| s.count)
    }

    pub fn batches(&self, mut visit: impl FnMut(&[Vec<Cell>]) -> Res<()>) -> Res<()> {
        match &self.spool {
            Some(s) => s.batches(visit),
            None => visit(&self.rows),
        }
    }

    pub fn column(&self, i: usize) -> Tally {
        match &self.spool {
            Some(s) => s.tally[i].clone(),
            None => Tally::of(self.rows.iter().map(|r| &r[i])),
        }
    }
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
    /// Angka yang cara menulisnya berbeda di tiap berkas. Hanya untuk isi folder.
    NumberEach,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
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

pub fn delimiter(text: &str) -> u8 {
    let head: String = text.lines().take(30).collect::<Vec<_>>().join("\n");
    let mut best = (0usize, b',');
    for d in *b",;\t|" {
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

pub fn header(raw: Vec<String>, width: usize) -> Vec<String> {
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
    Ok(vec![Sheet { name: name.into(), head, rows, spool: None }])
}

/// Batas berkas selain CSV. CSV besar dibaca bertahap, lihat `long`.
pub const LIMIT: u64 = 300 << 20;
pub const TOO_BIG: &str = "This file is larger than 300 MB, which is too big to read. Save each sheet as CSV instead. CSV files can be any size.";

/// Berkas teks yang kolomnya dipisah tanda baca.
pub fn is_text(file: &str) -> bool {
    Path::new(file).extension().is_some_and(|e| ["csv", "tsv", "txt"].iter().any(|t| e.eq_ignore_ascii_case(t)))
}

pub fn cannot_open(e: std::io::Error) -> Fail {
    match e.kind() {
        std::io::ErrorKind::NotFound => Fail::new("This file is no longer there."),
        std::io::ErrorKind::PermissionDenied => Fail::with("This file can't be opened. Another program may be using it, or you may not have access to it.", e),
        _ => Fail::with("This file can't be opened.", e),
    }
}

/// Baca berkas langsung dari tempatnya di komputer ini.
pub fn read_path(path: &Path) -> Res<Vec<Sheet>> {
    if std::fs::metadata(path).map_err(cannot_open)?.len() > LIMIT {
        return Err(Fail::new(TOO_BIG));
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if !is_text(&name) {
        use std::io::Read;
        let mut prefix = [0; 2];
        let mut file = std::fs::File::open(path).map_err(cannot_open)?;
        let size = file.read(&mut prefix).map_err(cannot_open)?;
        if is_workbook(&name, &prefix[..size]) {
            return excel::read_file(path);
        }
    }
    read(std::fs::read(path).map_err(cannot_open)?, &name)
}

fn is_excel(file: &str) -> bool {
    Path::new(file).extension().is_some_and(|e| ["xlsx", "xls", "xlsm", "xlsb", "ods"].iter().any(|t| e.eq_ignore_ascii_case(t)))
}

/// CSV tetap dibaca sebagai teks meskipun judul kolom pertama diawali PK.
pub fn is_workbook(file: &str, bytes: &[u8]) -> bool {
    is_excel(file) || (!is_text(file) && (bytes.starts_with(b"PK") || bytes.starts_with(&[0xD0, 0xCF])))
}

pub fn read(bytes: Vec<u8>, file: &str) -> Res<Vec<Sheet>> {
    let stem = Path::new(file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Data".into());
    if is_text(file) {
        read_csv(&bytes, &stem)
    } else if is_workbook(file, &bytes) {
        excel::read(bytes)
    } else {
        Err(Fail::new("This file type is not supported yet. Use CSV, TSV, XLSX, XLS, or ODS."))
    }
}

pub fn show(c: &Cell) -> String {
    match c {
        Cell::Empty => String::new(),
        Cell::Text(s) => s.clone(),
        Cell::Int(n) => n.to_string(),
        Cell::Num(n) => n.to_string(),
        Cell::Bool(b) => if *b { "yes" } else { "no" }.into(),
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

pub fn convert(c: &Cell, k: Kind) -> Option<Cell> {
    let k = if k == Kind::NumberEach { Kind::Number } else { k };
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

/// Semua cara membaca isi kolom selain sebagai teks.
pub const READ: [Kind; 7] = [Kind::Number, Kind::NumberDot, Kind::NumberComma, Kind::Date, Kind::DateDmy, Kind::DateMdy, Kind::Bool];

impl Kind {
    /// Cara baca yang menghasilkan jenis isi yang sama, misalnya sesama angka.
    fn family(self) -> Kind {
        match self {
            Kind::NumberDot | Kind::NumberComma | Kind::NumberEach => Kind::Number,
            Kind::DateDmy | Kind::DateMdy => Kind::Date,
            k => k,
        }
    }
}

/// Catatan isi satu kolom. Bisa digabung, supaya kolom yang tersebar di banyak berkas tetap dinilai sebagai satu kolom.
#[derive(Clone, Debug)]
pub struct Tally {
    fits: Vec<Kind>,
    any: bool,
    dot: bool,
    comma: bool,
    /// Setiap titik atau koma di kolom ini berada di tempat pemisah ribuan.
    dots: bool,
    commas: bool,
    /// Titik berarti ribuan di satu berkas, dan desimal di berkas lain.
    clash: bool,
    samples: Vec<String>,
    blanks: usize,
}

impl Tally {
    /// Catatan kolom yang seluruhnya kosong.
    pub fn blank(n: usize) -> Tally {
        Tally { blanks: n, ..Tally::of(std::iter::empty()) }
    }

    pub fn of<'a>(cells: impl Iterator<Item = &'a Cell>) -> Tally {
        Tally::among(cells, &READ)
    }

    /// Sama seperti `of`, tapi hanya mencoba cara baca di `kinds`.
    pub fn among<'a>(cells: impl Iterator<Item = &'a Cell>, kinds: &[Kind]) -> Tally {
        let (mut vals, mut blanks) = (vec![], 0);
        for c in cells {
            if *c == Cell::Empty { blanks += 1 } else { vals.push(c) }
        }
        let texts = || vals.iter().filter_map(|c| if let Cell::Text(t) = c { Some(t.as_str()) } else { None });
        let has = |c: char| texts().any(|t| t.contains(c));
        let grouped = |sep: char| texts().filter(|t| t.contains(sep)).all(|t| bare(t).is_some_and(|(_, b)| b.split(sep).skip(1).all(|p| p.len() == 3 || p.contains([',', '.']))));
        Tally {
            fits: kinds.iter().copied().filter(|k| vals.iter().all(|c| convert(c, *k).is_some())).collect(),
            any: !vals.is_empty(),
            dot: has('.'),
            comma: has(','),
            dots: grouped('.'),
            commas: grouped(','),
            clash: false,
            samples: vals.iter().take(3).map(|c| show(c)).collect(),
            blanks,
        }
    }

    /// Cara baca yang paling cocok menurut catatan ini sendiri. None kalau tidak ada isinya.
    fn lean(&self) -> Option<Kind> {
        self.any.then(|| self.clone().plan("").kind)
    }

    /// Cara baca yang cocok untuk semua isinya.
    pub fn fits(&self) -> &[Kind] {
        &self.fits
    }

    /// Cara membaca kolom yang sudah pernah diatur, dengan aturan yang sama seperti `settle` di bawah.
    pub fn settle(&self, want: Kind) -> Kind {
        if matches!(want, Kind::Text | Kind::Skip) || (want != Kind::NumberEach && (!self.any || self.fits.contains(&want))) {
            return want;
        }
        let now = self.clone().plan("").kind;
        if now.family() == want.family() { now } else { want }
    }

    /// Sambung dengan catatan potongan berikutnya dari kolom yang sama, di berkas yang sama.
    pub fn join(&mut self, o: Tally) {
        self.fits.retain(|k| o.fits.contains(k));
        self.any |= o.any;
        self.dot |= o.dot;
        self.comma |= o.comma;
        self.dots &= o.dots;
        self.commas &= o.commas;
        self.blanks += o.blanks;
        self.samples.extend(o.samples);
        self.samples.truncate(3);
    }

    /// Gabungkan catatan kolom yang sama dari berkas lain.
    pub fn add(&mut self, o: Tally) {
        let (a, b) = (self.lean(), o.lean());
        let (marked, clash) = ((self.dot || self.comma) && (o.dot || o.comma), o.clash);
        self.join(o);
        if let (Some(a), Some(b)) = (a, b)
            && a.family() == b.family()
            && matches!(a.family(), Kind::Number | Kind::Date)
        {
            self.clash |= clash || (marked && a.family() == Kind::Number && (a == Kind::NumberDot) != (b == Kind::NumberDot));
            // Setiap berkasnya bisa dibaca, hanya cara menulisnya yang berbeda. Penyesuaiannya dilakukan per berkas.
            if self.fits.is_empty() {
                self.fits.push(if a.family() == Kind::Number { Kind::NumberEach } else { Kind::DateDmy });
            }
        }
    }

    pub fn plan(self, name: &str) -> ColPlan {
        let mut options = if self.any { self.fits } else { vec![] };
        // "15.000" bisa berarti lima belas ribu atau 15 koma nol.
        let mut note = None;
        let kind = if self.dot && self.dots && options.contains(&Kind::NumberDot) {
            if options.contains(&Kind::Number) {
                note = Some("Dots are read as thousands separators.");
            }
            Kind::NumberDot
        } else if self.comma && self.commas && options.contains(&Kind::NumberComma) {
            if options.contains(&Kind::NumberDot) {
                note = Some("Commas are read as thousands separators.");
            }
            Kind::NumberComma
        } else {
            options.first().copied().unwrap_or(Kind::Text)
        };
        if self.clash {
            note = Some(if kind == Kind::NumberEach { "Files write numbers differently, so each file is read in its own way." } else { "Some files use dots or commas differently. Check these numbers." });
            if !options.contains(&Kind::NumberEach) {
                options.push(Kind::NumberEach);
            }
        }
        if kind == Kind::DateDmy && options.contains(&Kind::DateMdy) {
            note = Some("Dates are read day first, then month.");
        }
        // Tanpa titik atau koma, ketiga cara baca angka sama saja.
        if !self.dot && !self.comma && options.contains(&Kind::Number) {
            options.retain(|k| !matches!(k, Kind::NumberDot | Kind::NumberComma));
        }
        if options.contains(&Kind::Date) {
            options.retain(|k| !matches!(k, Kind::DateDmy | Kind::DateMdy));
        }
        options.extend([Kind::Text, Kind::Skip]);
        ColPlan { name: name.into(), kind, options, samples: self.samples, blanks: self.blanks, note }
    }
}

pub fn tally(s: &Sheet) -> Vec<Tally> {
    (0..s.head.len()).map(|i| s.column(i)).collect()
}

pub fn plan(s: &Sheet) -> Vec<ColPlan> {
    tally(s).into_iter().zip(&s.head).map(|(t, h)| t.plan(h)).collect()
}

/// Isi yang tidak bisa dibaca dengan cara yang diminta: berapa banyak, dan satu contohnya.
#[cfg(test)]
pub type Misfit = Option<(usize, String)>;

/// Cara membaca kolom yang sudah pernah diatur. Kalau penulisannya berubah tapi jenisnya tetap, misalnya dari 1.234,5
/// menjadi 1,234.5, cara bacanya ikut disesuaikan.
#[cfg(test)]
pub fn settle(s: &Sheet, i: usize, want: Kind) -> (Kind, Misfit) {
    let vals = || s.rows.iter().map(|r| &r[i]);
    if want == Kind::NumberEach
        && let now = Tally::of(vals()).plan("").kind
        && now.family() == Kind::Number
    {
        return (now, None);
    }
    let bad = || vals().filter(|c| convert(c, want).is_none());
    let Some(first) = (if want == Kind::Skip { None } else { bad().next() }) else { return (want, None) };
    let now = Tally::of(vals()).plan("").kind;
    if now.family() == want.family() { (now, None) } else { (want, Some((bad().count(), show(first)))) }
}

/// Nama kolom tabelnya, tanpa yang dilewati. Nama yang kembar diberi nomor.
pub fn names(picks: &[ColPick]) -> Vec<Option<String>> {
    let mut used = HashSet::new();
    picks.iter().map(|p| (p.kind != Kind::Skip).then(|| crate::query::compile::unique(&mut used, &p.name))).collect()
}
pub fn unique_names<'a>(all: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut used = HashSet::new();
    all.map(|n| crate::query::compile::unique(&mut used, n)).collect()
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

/// Tipe kolom di berkas unggahan.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Form {
    Bool,
    Int,
    Num,
    Date,
    Moment,
    Text,
}

impl Form {
    pub fn sql(self) -> &'static str {
        match self {
            Form::Bool => "BOOLEAN",
            Form::Int => "BIGINT",
            Form::Num => "DOUBLE",
            Form::Date => "DATE",
            Form::Moment => "TIMESTAMP",
            Form::Text => "VARCHAR",
        }
    }

    fn parse(sql: &str) -> Form {
        [Form::Bool, Form::Int, Form::Num, Form::Date, Form::Moment].into_iter().find(|f| f.sql() == sql).unwrap_or(Form::Text)
    }

    /// Tipe tersempit yang bisa memuat keduanya tanpa mengubah isi.
    fn with(self, other: Form) -> Form {
        match (self, other) {
            (a, b) if a == b => a,
            (Form::Int, Form::Num) | (Form::Num, Form::Int) => Form::Num,
            (Form::Date, Form::Moment) | (Form::Moment, Form::Date) => Form::Moment,
            _ => Form::Text,
        }
    }

    pub fn fit<'a>(self, cells: impl Iterator<Item = &'a Cell>) -> Form {
        cells.fold(self, |f, c| match c {
            Cell::Empty => f,
            Cell::Text(_) => Form::Text,
            Cell::Int(_) => f.with(Form::Int),
            Cell::Num(_) => f.with(Form::Num),
            Cell::Bool(_) => f.with(Form::Bool),
            Cell::Moment(m) => f.with(if m.time() == NaiveTime::MIN { Form::Date } else { Form::Moment }),
        })
    }
}

fn value(c: &Cell, f: Form) -> Duck {
    match (c, f) {
        (Cell::Empty, _) => Duck::Null,
        (Cell::Bool(b), Form::Bool) => Duck::Boolean(*b),
        (Cell::Int(n), Form::Int) => Duck::BigInt(*n),
        (Cell::Int(n), Form::Num) => Duck::Double(*n as f64),
        (Cell::Num(n), Form::Num) => Duck::Double(*n),
        (Cell::Moment(m), Form::Date) => Duck::Date32(m.date().signed_duration_since(NaiveDate::default()).num_days() as i32),
        (Cell::Moment(m), Form::Moment) => Duck::Timestamp(TimeUnit::Microsecond, m.and_utc().timestamp_micros()),
        (c, _) => Duck::Text(show(c)),
    }
}

fn quote(n: &str) -> String {
    format!("\"{}\"", n.replace('"', "\"\""))
}

/// Buat tabel baru yang kosong.
fn create(c: &Connection, name: &str, cols: &[(String, Form)]) -> Res<()> {
    let defs: Vec<String> = cols.iter().map(|(n, f)| format!("{} {}", quote(n), f.sql())).collect();
    Ok(c.execute_batch(&format!("CREATE TABLE {} ({})", quote(name), defs.join(", ")))?)
}

/// Tambahkan baris ke tabel. Urutan dan jumlah isinya harus sama dengan kolom tabelnya.
fn fill(c: &Connection, name: &str, forms: &[Form], rows: impl Iterator<Item = Vec<Cell>>) -> Res<()> {
    let mut to = c.appender(name)?;
    for r in rows {
        to.append_row(appender_params_from_iter(r.iter().zip(forms).map(|(c, f)| value(c, *f)).collect::<Vec<_>>()))?;
    }
    Ok(to.flush()?)
}

/// Satu lembar yang akan disimpan sebagai tabel.
pub struct Job<'a> {
    pub sheet: &'a Sheet,
    pub cols: &'a [ColPick],
    pub want: String,
    pub mode: Mode,
}

/// Simpan lembar-lembar satu berkas. Semua atau tidak sama sekali, supaya aman diulang kalau ada yang gagal.
/// `note` dipanggil dengan nama-nama tabelnya sebelum disahkan.
pub fn store(path: &Path, jobs: &[Job], note: impl FnOnce(&[String]) -> Res<()>) -> Res<Vec<String>> {
    duck::write(path, |c| {
        let names = jobs.iter().map(|j| store_one(c, j)).collect::<Res<Vec<_>>>()?;
        note(&names)?;
        Ok(names)
    })
}

fn store_one(c: &Connection, job: &Job) -> Res<String> {
    let Job { sheet: s, cols: picks, want, mode } = job;
    let mode = *mode;
    if picks.len() != s.head.len() {
        return Err(Fail::new("The column choices don't match the file. Upload it again."));
    }
    let cols: Vec<usize> = (0..picks.len()).filter(|i| picks[*i].kind != Kind::Skip).collect();
    if cols.is_empty() {
        return Err(Fail::new("Pick at least one column."));
    }
    let names: Vec<String> = names(picks).into_iter().flatten().collect();
    let exists = |n: &str| c.query_row("SELECT COUNT(*) > 0 FROM information_schema.tables WHERE lower(table_name) = lower(?)", [n], |r| r.get::<_, bool>(0));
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
    if mode != Mode::Append {
        if mode == Mode::Replace {
            c.execute_batch(&format!("DROP TABLE {}", quote(&name)))?;
        }
        let mut forms: Vec<Form> = cols.iter().map(|i| start(picks[*i].kind)).collect();
        let from: Vec<_> = cols.iter().copied().map(Some).collect();
        fit_columns(s, picks, &from, &mut forms)?;
        create(c, &name, &names.into_iter().zip(forms.iter().copied()).collect::<Vec<_>>())?;
        s.batches(|rows| fill(c, &name, &forms, rows.iter().map(|r| cols.iter().map(|i| cell(r, picks, *i)).collect())))?;
        return Ok(name);
    }
    let mut st = c.prepare("SELECT column_name, data_type FROM information_schema.columns WHERE lower(table_name) = lower(?) ORDER BY ordinal_position")?;
    let have: Vec<(String, String)> = st.query_map([&name], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    if let Some(n) = names.iter().find(|n| !have.iter().any(|h| h.0.eq_ignore_ascii_case(n))) {
        return Err(Fail::new(no_column(n)));
    }
    // Isi baru yang tidak muat di tipe lama membuat kolomnya diperlebar, bukan ditolak.
    let mut forms = vec![];
    let mut from = vec![];
    for (h, ty) in &have {
        let old = Form::parse(ty);
        let i = names.iter().position(|n| n.eq_ignore_ascii_case(h)).map(|k| cols[k]);
        forms.push(old);
        from.push(i);
    }
    fit_columns(s, picks, &from, &mut forms)?;
    for ((h, ty), new) in have.iter().zip(&forms) {
        widen(c, &name, h, Form::parse(ty), *new)?;
    }
    s.batches(|rows| {
        let data = rows.iter().map(|r| from.iter().map(|i| i.map_or(Cell::Empty, |i| cell(r, picks, i))).collect());
        fill(c, &name, &forms, data)
    })?;
    Ok(name)
}

fn cell(r: &[Cell], picks: &[ColPick], i: usize) -> Cell {
    convert(&r[i], picks[i].kind).unwrap_or(Cell::Empty)
}

fn start(k: Kind) -> Form {
    match k {
        Kind::Text | Kind::Skip => Form::Text,
        Kind::Bool => Form::Bool,
        Kind::Number | Kind::NumberDot | Kind::NumberComma | Kind::NumberEach => Form::Int,
        Kind::Date | Kind::DateDmy | Kind::DateMdy => Form::Date,
    }
}

/// Mulai dari tipe yang ada, lalu diperlebar kalau isinya butuh, misalnya bilangan bulat jadi pecahan.
fn fit_columns(s: &Sheet, picks: &[ColPick], from: &[Option<usize>], forms: &mut [Form]) -> Res<()> {
    s.batches(|rows| {
        for (form, i) in forms.iter_mut().zip(from) {
            if let Some(i) = i {
                for row in rows {
                    *form = form.fit(std::iter::once(&cell(row, picks, *i)));
                }
            }
        }
        Ok(())
    })
}

fn widen(c: &Connection, table: &str, col: &str, old: Form, new: Form) -> Res<()> {
    if new == old {
        return Ok(());
    }
    Ok(c.execute_batch(&format!("ALTER TABLE {} ALTER COLUMN {} TYPE {} USING {}", quote(table), quote(col), new.sql(), kept(col, old, new)))?)
}

/// Isi kolom lama sebagai tipe yang lebih lebar.
fn kept(col: &str, old: Form, new: Form) -> String {
    let q = quote(col);
    match (old, new) {
        _ if old == new => q,
        (Form::Num, Form::Text) => format!("regexp_replace(CAST({q} AS VARCHAR), '\\.0$', '')"),
        (Form::Bool, Form::Text) => format!("CASE WHEN {q} THEN 'yes' WHEN NOT {q} THEN 'no' END"),
        _ => format!("CAST({q} AS {})", new.sql()),
    }
}

/// Tambahkan isi tabel `t` di database `part` ke tabel yang sudah ada. Kolom yang tidak muat diperlebar, seperti di `store`.
pub fn extend(c: &Connection, name: &str, part: &str) -> Res<()> {
    let cols = |db: &str, table: &str| -> Res<Vec<(String, Form)>> {
        let mut st = c.prepare("SELECT column_name, data_type FROM information_schema.columns WHERE table_catalog = ? AND lower(table_name) = lower(?) ORDER BY ordinal_position")?;
        Ok(st.query_map([db, table], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?.map(|x| x.map(|(n, t)| (n, Form::parse(&t)))).collect::<Result<_, _>>()?)
    };
    let here: String = c.query_row("SELECT current_database()", [], |r| r.get(0))?;
    let (have, new) = (cols(&here, name)?, cols(part, "t")?);
    if have.is_empty() {
        return Err(Fail::not_found("The target table"));
    }
    if let Some((n, _)) = new.iter().find(|n| !have.iter().any(|h| h.0.eq_ignore_ascii_case(&n.0))) {
        return Err(Fail::new(no_column(n)));
    }
    let (mut to, mut from) = (vec![], vec![]);
    for (h, old) in &have {
        let Some((n, form)) = new.iter().find(|n| n.0.eq_ignore_ascii_case(h)) else { continue };
        // Kolom yang seluruhnya kosong muat di tipe apa pun.
        if c.query_row(&format!("SELECT COUNT({}) = 0 FROM {part}.t", quote(n)), [], |r| r.get::<_, bool>(0))? {
            continue;
        }
        let both = old.with(*form);
        widen(c, name, h, *old, both)?;
        to.push(quote(h));
        from.push(kept(n, *form, both));
    }
    if to.is_empty() {
        // Barisnya tetap ditambahkan, walau semuanya kosong.
        (to, from) = (vec![quote(&have[0].0)], vec!["NULL".into()]);
    }
    Ok(c.execute_batch(&format!("INSERT INTO main.{} ({}) SELECT {} FROM {part}.t", quote(name), to.join(", "), from.join(", ")))?)
}

fn no_column(n: &str) -> String {
    format!("Column \"{n}\" doesn't exist in the target table. Match the column headings, or choose to replace the contents.")
}

/// Baris yang isinya sudah diubah menurut jenis kolomnya, siap ditulis ke tabel.
pub struct Ready {
    pub rows: Vec<Vec<Cell>>,
    forms: Vec<Form>,
}
impl Ready {
    pub fn of(rows: impl Iterator<Item = Vec<Cell>>, kinds: &[Kind]) -> Ready {
        let rows: Vec<Vec<Cell>> = rows.collect();
        let mut forms: Vec<Form> = kinds.iter().map(|k| start(*k)).collect();
        for r in &rows {
            forms.iter_mut().zip(r).for_each(|(f, c)| *f = f.fit(std::iter::once(c)));
        }
        Ready { rows, forms }
    }
}

/// Tabel baru yang diisi lembar demi lembar. Semua lembarnya harus punya susunan kolom yang sama.
/// Tipe kolomnya diingat di sini, karena menanyakannya ke database untuk setiap berkas jauh lebih lama daripada mengisinya.
pub struct Pile<'a> {
    c: &'a Connection,
    name: &'a str,
    cols: Vec<(String, Form)>,
}

impl<'a> Pile<'a> {
    pub fn new(c: &'a Connection, name: &'a str) -> Pile<'a> {
        Pile { c, name, cols: vec![] }
    }

    pub fn push(&mut self, names: &[String], r: Ready) -> Res<()> {
        if names.is_empty() {
            return Err(Fail::new("Pick at least one column."));
        }
        if self.cols.is_empty() {
            self.cols = names.iter().cloned().zip(r.forms).collect();
            create(self.c, self.name, &self.cols)?;
        } else {
            for ((col, old), new) in self.cols.iter_mut().zip(r.forms) {
                let both = old.with(new);
                widen(self.c, self.name, col, *old, both)?;
                *old = both;
            }
        }
        let forms: Vec<Form> = self.cols.iter().map(|c| c.1).collect();
        fill(self.c, self.name, &forms, r.rows.into_iter())
    }
}

pub fn drop_table(path: &Path, name: &str) -> Res<()> {
    duck::write(path, |c| Ok(c.execute_batch(&format!("DROP TABLE IF EXISTS {}", quote(name)))?))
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

    fn store(path: &Path, s: &Sheet, cols: &[ColPick], want: &str, mode: Mode) -> Res<String> {
        super::store(path, &[Job { sheet: s, cols, want: want.into(), mode }], |_| Ok(())).map(|mut n| n.remove(0))
    }

    #[test]
    fn workbook_detection_respects_text_files_and_recognizes_renamed_uploads() {
        assert!(is_workbook("data.bin", b"PK\x03\x04"));
        assert!(is_workbook("data", &[0xD0, 0xCF]));
        assert!(is_workbook("data.XLSX", &[]));
        assert!(!is_workbook("data.csv", b"PK,Name"));
        assert!(!is_workbook("data.bin", b"P"));
        assert!(!is_workbook("data.bin", b"plain text"));
    }

    #[test]
    fn excel_batches_keep_late_columns_and_can_be_saved_again() {
        let mut book = rust_xlsxwriter::Workbook::new();
        let data = book.add_worksheet();
        data.write_string(0, 0, "Report").unwrap();
        data.write_string(2, 1, "Code").unwrap();
        data.write_string(2, 4, "Amount").unwrap();
        for i in 3..103 {
            data.write_string(i, 1, " A ").unwrap();
            data.write_number(i, 4, 1).unwrap();
        }
        data.write_number(105, 4, 0.25).unwrap();
        data.write_boolean(105, 8, true).unwrap();
        book.add_worksheet().write_string(0, 0, "Header only").unwrap();
        let sheets = read(book.save_to_buffer().unwrap(), "report.xlsx").unwrap();
        let s = &sheets[0];
        assert!(s.spool.is_some());
        assert_eq!(s.len(), 101);
        assert_eq!(s.head, ["Code", "Amount", "Column 3"]);
        assert_eq!(sheets[1].len(), 0);
        let plan = plan(s);
        assert_eq!(plan[0].samples, ["A", "A", "A"]);
        assert_eq!(plan[2].blanks, 100);
        assert_eq!(plan[2].kind, Kind::Bool);
        let picks: Vec<_> = plan.into_iter().map(|p| ColPick { name: p.name, kind: p.kind }).collect();
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("excel.duckdb");
        store(&db, s, &picks, "data", Mode::New).unwrap();
        store(&db, s, &picks, "data", Mode::Append).unwrap();
        let got: (i64, f64, i64) = duck::read(&db, |c| {
            Ok(c.query_row(r#"SELECT count(*), sum(Amount), count("Column 3") FROM data"#, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?)
        }).unwrap();
        assert_eq!(got, (202, 200.5, 2));
    }

    #[test]
    fn sheets_are_saved_together_or_not_at_all() {
        let dir = std::env::temp_dir().join(format!("tilik-together-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("u.duckdb");
        let file = |text: &str| {
            let (s, p) = one(text);
            (s, p.iter().map(|c| ColPick { name: c.name.clone(), kind: c.kind }).collect::<Vec<_>>())
        };
        let (whole, part, text) = (file("n\n1\n2\n"), file("n\n2.5\n"), file("n\nabc\n"));
        type Read = (Sheet, Vec<ColPick>);
        let save = |jobs: &[(&Read, &str, Mode)]| super::store(&db, &jobs.iter().map(|(f, want, mode)| Job { sheet: &f.0, cols: &f.1, want: want.to_string(), mode: *mode }).collect::<Vec<_>>(), |_| Ok(()));
        let all = |t: &str| duck::read(&db, |c| Ok(c.query_row(&format!("SELECT string_agg(CAST(n AS VARCHAR), ' ' ORDER BY CAST(n AS VARCHAR)) FROM {t}"), [], |r| r.get::<_, String>(0))?)).unwrap();

        // Lembar kedua gagal, jadi yang pertama juga batal dan bisa diulang tanpa isi atau nama yang dobel.
        assert!(save(&[(&whole, "t", Mode::New), (&part, "missing", Mode::Append)]).is_err());
        assert_eq!(save(&[(&whole, "t", Mode::New), (&part, "t", Mode::New)]).unwrap(), ["t", "t_2"]);
        assert!(save(&[(&whole, "t", Mode::Append), (&part, "missing", Mode::Append)]).is_err());
        assert_eq!(all("t"), "1 2");

        // Beberapa lembar boleh masuk ke tabel yang sama, juga kalau tipe kolomnya berubah di tengah jalan.
        save(&[(&whole, "t", Mode::Append), (&part, "t", Mode::Append), (&text, "t", Mode::Append)]).unwrap();
        assert_eq!(all("t"), "1 1 2 2 2.5 abc");
        save(&[(&whole, "t", Mode::Replace), (&part, "t", Mode::Replace), (&whole, "t", Mode::Append)]).unwrap();
        assert_eq!(all("t"), "1.0 2.0 2.5");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn tables_can_be_created_replaced_and_extended() {
        let dir = std::env::temp_dir().join(format!("tilik-import-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("u.duckdb");
        let (s, p) = one("Tanggal,Kota \"A\",Total\n2024-01-01,Solo,10\n2024-01-02,,2.5\n");
        let picks: Vec<ColPick> = p.iter().map(|c| ColPick { name: c.name.clone(), kind: c.kind }).collect();
        assert_eq!(store(&db, &s, &picks, "Data Toko!", Mode::New).unwrap(), "data_toko");
        assert_eq!(store(&db, &s, &picks, "Data Toko!", Mode::New).unwrap(), "data_toko_2");
        store(&db, &s, &picks, "data_toko", Mode::Append).unwrap();
        let q = |x: &str| -> (i64, f64, i64) { duck::read(&db, |c| Ok(c.query_row(x, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?)).unwrap() };
        assert_eq!(q("SELECT COUNT(*), SUM(Total), COUNT(\"Kota \"\"A\"\"\") FROM data_toko"), (4, 25.0, 2));
        store(&db, &s, &picks, "data_toko", Mode::Replace).unwrap();
        assert_eq!(q("SELECT COUNT(*), SUM(Total), 0 FROM data_toko").0, 2);
        assert!(store(&db, &s, &picks, "tidak_ada", Mode::Append).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn added_rows_widen_the_columns() {
        let dir = std::env::temp_dir().join(format!("tilik-widen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("u.duckdb");
        let save = |text: &str, mode| {
            let (s, p) = one(text);
            let picks: Vec<ColPick> = p.iter().map(|c| ColPick { name: c.name.clone(), kind: c.kind }).collect();
            store(&db, &s, &picks, "t", mode).unwrap();
        };
        let all = |want: &str| {
            let got = duck::read(&db, |c| {
                let types: String = c.query_row("SELECT string_agg(data_type, ' ' ORDER BY ordinal_position) FROM information_schema.columns", [], |r| r.get(0))?;
                let rows: String = c.query_row("SELECT string_agg(concat_ws('|', n, p, d, b, k), '; ' ORDER BY n) FROM t", [], |r| r.get(0))?;
                Ok(format!("{types}: {rows}"))
            });
            assert_eq!(got.unwrap(), want);
        };
        save("n,p,d,b,k\n1,2.5,2024-01-01,ya,7\n2,3,2024-01-02,tidak,8\n", Mode::New);
        all("BIGINT DOUBLE DATE BOOLEAN BIGINT: 1|2.5|2024-01-01|true|7; 2|3.0|2024-01-02|false|8");
        // Kolom yang tidak ada di berkas baru dibiarkan kosong, dan urutannya boleh berbeda.
        save("d,n\n2024-01-03 10:30,3.5\n", Mode::Append);
        all("DOUBLE DOUBLE TIMESTAMP BOOLEAN BIGINT: 1.0|2.5|2024-01-01 00:00:00|true|7; 2.0|3.0|2024-01-02 00:00:00|false|8; 3.5|2024-01-03 10:30:00");
        save("n,p,b,k\n4,abc,x,0812\n", Mode::Append);
        all("DOUBLE VARCHAR TIMESTAMP VARCHAR VARCHAR: 1.0|2.5|2024-01-01 00:00:00|yes|7; 2.0|3|2024-01-02 00:00:00|no|8; 3.5|2024-01-03 10:30:00; 4.0|abc|x|0812");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
