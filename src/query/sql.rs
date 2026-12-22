//! Potongan SQL dengan nilai terikat, plus perbedaan dialek antar database.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dialect {
    Sqlite,
    Duckdb,
    Postgres,
    Mysql,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Raw(String),
    Bind(String),
}

/// SQL yang nilai teksnya selalu dipisah dari kerangka kueri. Nilai baru
/// disisipkan sebagai parameter saat dijalankan, atau sebagai literal yang
/// sudah diamankan saat ditampilkan.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sql {
    pub parts: Vec<Part>,
}

impl Sql {
    pub fn new() -> Sql {
        Sql::default()
    }
    pub fn raw(s: impl Into<String>) -> Sql {
        Sql { parts: vec![Part::Raw(s.into())] }
    }
    pub fn bind(s: impl Into<String>) -> Sql {
        Sql { parts: vec![Part::Bind(s.into())] }
    }
    pub fn add(&mut self, s: &str) -> &mut Sql {
        if let Some(Part::Raw(last)) = self.parts.last_mut() {
            last.push_str(s);
        } else {
            self.parts.push(Part::Raw(s.to_string()));
        }
        self
    }
    pub fn val(&mut self, s: impl Into<String>) -> &mut Sql {
        self.parts.push(Part::Bind(s.into()));
        self
    }
    pub fn sql(&mut self, other: &Sql) -> &mut Sql {
        for p in &other.parts {
            match p {
                Part::Raw(s) => {
                    self.add(s);
                }
                Part::Bind(v) => self.parts.push(Part::Bind(v.clone())),
            }
        }
        self
    }
    pub fn has_binds(&self) -> bool {
        self.parts.iter().any(|p| matches!(p, Part::Bind(_)))
    }
    pub fn join(items: &[Sql], sep: &str) -> Sql {
        let mut out = Sql::new();
        for (i, s) in items.iter().enumerate() {
            if i > 0 {
                out.add(sep);
            }
            out.sql(s);
        }
        out
    }
    /// Bentuk siap jalan: SQL dengan penanda parameter dan daftar nilainya.
    pub fn render(&self, d: Dialect) -> (String, Vec<String>) {
        let mut out = String::new();
        let mut vals = Vec::new();
        for p in &self.parts {
            match p {
                Part::Raw(s) => out.push_str(s),
                Part::Bind(v) => {
                    vals.push(v.clone());
                    match d {
                        Dialect::Postgres => out.push_str(&format!("${}", vals.len())),
                        _ => out.push('?'),
                    }
                }
            }
        }
        (out, vals)
    }
    /// Bentuk untuk dibaca atau disalin: nilai ditulis sebagai literal.
    pub fn inline(&self, d: Dialect) -> String {
        self.parts
            .iter()
            .map(|p| match p {
                Part::Raw(s) => s.clone(),
                Part::Bind(v) => d.literal(v),
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WeekStart {
    Monday,
    Sunday,
}

impl Dialect {
    /// Database yang membedakan tipe dengan ketat: benar dan salah bukan 1 dan 0, dan angka bukan teks.
    pub fn strict(self) -> bool {
        matches!(self, Dialect::Postgres | Dialect::Duckdb)
    }

    pub fn ident(self, name: &str) -> String {
        match self {
            Dialect::Mysql => format!("`{}`", name.replace('`', "``")),
            _ => format!("\"{}\"", name.replace('"', "\"\"")),
        }
    }

    pub fn literal(self, v: &str) -> String {
        let v = v.replace('\0', "");
        match self {
            Dialect::Mysql => format!("'{}'", v.replace('\\', "\\\\").replace('\'', "''")),
            _ => format!("'{}'", v.replace('\'', "''")),
        }
    }

    /// Bulatkan waktu ke awal satuan (hari, minggu, bulan, dan seterusnya).
    pub fn trunc(self, unit: &str, x: &Sql, week: WeekStart) -> Option<Sql> {
        let w = |pre: &str, post: &str| {
            let mut s = Sql::raw(pre);
            s.sql(x).add(post);
            s
        };
        Some(match self {
            Dialect::Sqlite => match unit {
                "minute" => w("strftime('%Y-%m-%d %H:%M:00', ", ")"),
                "hour" => w("strftime('%Y-%m-%d %H:00:00', ", ")"),
                "day" => w("date(", ")"),
                "week" => match week {
                    WeekStart::Monday => w("date(", ", '-6 days', 'weekday 1')"),
                    WeekStart::Sunday => w("date(", ", '-6 days', 'weekday 0')"),
                },
                "month" => w("date(", ", 'start of month')"),
                "quarter" => {
                    let mut s = Sql::raw("date(");
                    s.sql(x).add(", 'start of month', '-' || ((CAST(strftime('%m', ");
                    s.sql(x).add(") AS INTEGER) - 1) % 3) || ' months')");
                    s
                }
                "year" => w("date(", ", 'start of year')"),
                _ => return None,
            },
            Dialect::Postgres | Dialect::Duckdb => match unit {
                "minute" | "hour" => w(&format!("date_trunc('{unit}', "), ")"),
                "day" => w("CAST(", " AS date)"),
                "week" => match week {
                    WeekStart::Monday => w("CAST(date_trunc('week', ", ") AS date)"),
                    WeekStart::Sunday => {
                        w("(CAST(date_trunc('week', ", " + INTERVAL '1 day') AS date) - 1)")
                    }
                },
                "month" | "quarter" | "year" => {
                    w(&format!("CAST(date_trunc('{unit}', "), ") AS date)")
                }
                _ => return None,
            },
            Dialect::Mysql => match unit {
                "minute" => w("CAST(DATE_FORMAT(", ", '%Y-%m-%d %H:%i:00') AS DATETIME)"),
                "hour" => w("CAST(DATE_FORMAT(", ", '%Y-%m-%d %H:00:00') AS DATETIME)"),
                "day" => w("DATE(", ")"),
                "week" => {
                    let mut s = Sql::raw("DATE_SUB(DATE(");
                    s.sql(x);
                    match week {
                        WeekStart::Monday => s.add("), INTERVAL WEEKDAY(").sql(x).add(") DAY)"),
                        WeekStart::Sunday => {
                            s.add("), INTERVAL (DAYOFWEEK(").sql(x).add(") - 1) DAY)")
                        }
                    };
                    s
                }
                "month" => w("CAST(DATE_FORMAT(", ", '%Y-%m-01') AS DATE)"),
                "quarter" => {
                    let mut s = Sql::raw("DATE_ADD(MAKEDATE(YEAR(");
                    s.sql(x).add("), 1), INTERVAL (QUARTER(").sql(x).add(") - 1) QUARTER)");
                    s
                }
                "year" => w("MAKEDATE(YEAR(", "), 1)"),
                _ => return None,
            },
        })
    }

    /// Ambil bagian waktu sebagai angka. Hari dalam minggu: 1 Senin sampai 7 Minggu.
    pub fn extract(self, part: &str, x: &Sql) -> Option<Sql> {
        let w = |pre: &str, post: &str| {
            let mut s = Sql::raw(pre);
            s.sql(x).add(post);
            s
        };
        Some(match self {
            Dialect::Sqlite => match part {
                "minute_of_hour" => w("CAST(strftime('%M', ", ") AS INTEGER)"),
                "hour_of_day" => w("CAST(strftime('%H', ", ") AS INTEGER)"),
                "day_of_week" => w("((CAST(strftime('%w', ", ") AS INTEGER) + 6) % 7 + 1)"),
                "day_of_month" => w("CAST(strftime('%d', ", ") AS INTEGER)"),
                "month_of_year" => w("CAST(strftime('%m', ", ") AS INTEGER)"),
                "quarter_of_year" => w("((CAST(strftime('%m', ", ") AS INTEGER) + 2) / 3)"),
                "year_num" => w("CAST(strftime('%Y', ", ") AS INTEGER)"),
                _ => return None,
            },
            Dialect::Postgres | Dialect::Duckdb => {
                let p = match part {
                    "minute_of_hour" => "minute",
                    "hour_of_day" => "hour",
                    "day_of_week" => "isodow",
                    "day_of_month" => "day",
                    "month_of_year" => "month",
                    "quarter_of_year" => "quarter",
                    "year_num" => "year",
                    _ => return None,
                };
                w(&format!("CAST(EXTRACT({p} FROM "), ") AS integer)")
            }
            Dialect::Mysql => match part {
                "minute_of_hour" => w("MINUTE(", ")"),
                "hour_of_day" => w("HOUR(", ")"),
                "day_of_week" => w("(WEEKDAY(", ") + 1)"),
                "day_of_month" => w("DAYOFMONTH(", ")"),
                "month_of_year" => w("MONTH(", ")"),
                "quarter_of_year" => w("QUARTER(", ")"),
                "year_num" => w("YEAR(", ")"),
                _ => return None,
            },
        })
    }

    /// Kolom angka berisi epoch dibaca sebagai tanggal.
    pub fn coerce(self, how: &str, x: &Sql) -> Option<Sql> {
        let mut s = Sql::new();
        match (self, how) {
            (Dialect::Sqlite, "epoch_s") => s.add("datetime(").sql(x).add(", 'unixepoch', 'localtime')"),
            (Dialect::Sqlite, "epoch_ms") => {
                s.add("datetime(").sql(x).add(" / 1000, 'unixepoch', 'localtime')")
            }
            (Dialect::Postgres | Dialect::Duckdb, "epoch_s") => s.add("to_timestamp(").sql(x).add(")"),
            (Dialect::Postgres | Dialect::Duckdb, "epoch_ms") => s.add("to_timestamp(").sql(x).add(" / 1000.0)"),
            (Dialect::Mysql, "epoch_s") => s.add("FROM_UNIXTIME(").sql(x).add(")"),
            (Dialect::Mysql, "epoch_ms") => s.add("FROM_UNIXTIME(").sql(x).add(" / 1000)"),
            _ => return None,
        };
        Some(s)
    }

    pub fn to_text(self, x: &Sql) -> Sql {
        let mut s = Sql::raw("CAST(");
        s.sql(x).add(if self == Dialect::Mysql { " AS CHAR)" } else { " AS TEXT)" });
        s
    }

    pub fn to_float(self, x: &Sql) -> Sql {
        // CAST ke DOUBLE belum ada di MySQL sebelum 8.0.17.
        let (pre, post) = match self {
            Dialect::Sqlite => ("CAST(", " AS REAL)"),
            Dialect::Postgres => ("CAST(", " AS DOUBLE PRECISION)"),
            Dialect::Duckdb => ("CAST(", " AS DOUBLE)"),
            Dialect::Mysql => ("(", " + 0e0)"),
        };
        let mut s = Sql::raw(pre);
        s.sql(x).add(post);
        s
    }

    /// Pencocokan teks tanpa membedakan huruf besar dan kecil.
    pub fn like(self, x: &Sql, pattern: &str, negate: bool) -> Sql {
        let mut s = Sql::new();
        let not = if negate { " NOT" } else { "" };
        match self {
            Dialect::Postgres | Dialect::Duckdb => {
                s.sql(x).add(&format!("{not} ILIKE ")).val(pattern).add(" ESCAPE '!'");
            }
            Dialect::Sqlite => {
                s.sql(x).add(&format!("{not} LIKE ")).val(pattern).add(" ESCAPE '!'");
            }
            Dialect::Mysql => {
                s.add("LOWER(").sql(x).add(&format!("){not} LIKE LOWER(")).val(pattern).add(") ESCAPE '!'");
            }
        }
        s
    }
}

/// Amankan karakter khusus LIKE memakai `!` sebagai penanda.
pub fn like_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '!' | '%' | '_') {
            out.push('!');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_cannot_escape_their_quotes() {
        assert_eq!(Dialect::Sqlite.literal("a'b"), "'a''b'");
        assert_eq!(Dialect::Mysql.literal("a\\' OR 1=1 -- "), "'a\\\\'' OR 1=1 -- '");
        assert_eq!(Dialect::Postgres.ident("a\"b"), "\"a\"\"b\"");
        assert_eq!(Dialect::Mysql.ident("a`b"), "`a``b`");
    }

    #[test]
    fn binds_become_numbered_or_positional() {
        let mut s = Sql::raw("a = ");
        s.val("x").add(" AND b = ").val("y'z");
        assert_eq!(s.render(Dialect::Postgres), ("a = $1 AND b = $2".into(), vec!["x".into(), "y'z".into()]));
        assert_eq!(s.render(Dialect::Mysql).0, "a = ? AND b = ?");
        assert_eq!(s.inline(Dialect::Sqlite), "a = 'x' AND b = 'y''z'");
    }

    #[test]
    fn like_special_characters_are_literal() {
        assert_eq!(like_escape("50%_!"), "50!%!_!!");
    }
}
