//! Potongan SQL dengan nilai terikat, plus perbedaan dialek antar database.
use crate::types::Ty;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dialect {
    Sqlite,
    Duckdb,
    Postgres,
    Mysql,
    Oracle,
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
    /// Isinya syarat seperti `a > 1`. Oracle tidak menganggap syarat sebagai nilai, jadi keduanya dibedakan.
    pub test: bool,
    /// Memuat teks CLOB dari Oracle, yang tidak bisa dibandingkan atau dikelompokkan utuh.
    pub long: bool,
}

impl Sql {
    pub fn new() -> Sql {
        Sql::default()
    }
    pub fn raw(s: impl Into<String>) -> Sql {
        Sql { parts: vec![Part::Raw(s.into())], test: false, long: false }
    }
    pub fn bind(s: impl Into<String>) -> Sql {
        Sql { parts: vec![Part::Bind(s.into())], test: false, long: false }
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
        self.long |= other.long;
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
        // Oracle menganggap dua parameter selalu berbeda, jadi `GROUP BY` tidak akan cocok dengan `SELECT`.
        // Kolom CHAR yang diisi spasi juga hanya cocok dengan literal. Karena itu nilainya ditulis sebagai literal.
        if d == Dialect::Oracle {
            return (self.inline(d), vec![]);
        }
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
        let mut out = String::new();
        for p in &self.parts {
            match p {
                Part::Raw(s) => out.push_str(s),
                Part::Bind(v) => {
                    // Huruf yang menempel di depan tanda kutip mengubah artinya, misalnya q'...' di Oracle.
                    if out.ends_with(|c: char| c.is_alphanumeric()) {
                        out.push(' ');
                    }
                    out.push_str(&d.literal(v));
                }
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WeekStart {
    Monday,
    Sunday,
}

/// Untuk apa sebuah kolom dipakai. Beberapa tipe Oracle butuh bentuk yang berbeda.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Use {
    /// Isinya ditampilkan.
    Show,
    /// Dikelompokkan, diurutkan, dihitung, atau dibandingkan.
    Key,
    /// Dipakai di dalam rumus.
    Formula,
}

impl Dialect {
    /// Bentuk kolom yang cocok untuk keperluannya. Hanya berubah untuk tipe Oracle yang terbatas.
    pub fn shape(self, x: &Sql, db_type: &str, how: Use) -> Sql {
        if self != Dialect::Oracle {
            return x.clone();
        }
        let t = db_type.to_uppercase();
        let key = how == Use::Key;
        let (pre, post) = match t.split('(').next().unwrap_or_default().trim() {
            // Bukan kolom tabel langsung, misalnya hasil rumus.
            "" => return x.clone(),
            // Jam di zona lain disamakan dulu ke zona pengguna, supaya harinya benar.
            _ if t.ends_with("WITH TIME ZONE") => ("CAST(", " AT LOCAL AS TIMESTAMP)"),
            _ if t.ends_with("WITH LOCAL TIME ZONE") => ("CAST(", " AS TIMESTAMP)"),
            // CHAR selalu diisi spasi sampai penuh. Spasinya mengganggu pencarian dan penggabungan teks.
            "CHAR" if how == Use::Formula => ("RTRIM(", ")"),
            // Oracle menolak mencampur teks nasional dengan teks biasa di dalam CASE atau COALESCE.
            "NCHAR" if how == Use::Formula => ("RTRIM(TO_CHAR(", "))"),
            "NVARCHAR2" if how == Use::Formula => ("TO_CHAR(", ")"),
            "ROWID" | "UROWID" if how == Use::Formula => ("CAST(", " AS VARCHAR2(4000))"),
            "CLOB" | "NCLOB" => {
                let mut s = x.clone();
                s.long = true;
                return if key { self.short(&s, Ty::Text) } else { s };
            }
            // Isi yang panjang tidak bisa dikelompokkan atau dibandingkan, jadi yang dipakai 1000 huruf pertamanya.
            "JSON" if key => ("DBMS_LOB.SUBSTR(JSON_SERIALIZE(", " RETURNING CLOB), 1000, 1)"),
            "VECTOR" if key => ("DBMS_LOB.SUBSTR(FROM_VECTOR(", " RETURNING CLOB), 1000, 1)"),
            "XMLTYPE" if key => ("DBMS_LOB.SUBSTR(XMLSERIALIZE(CONTENT ", " AS CLOB), 1000, 1)"),
            "XMLTYPE" => ("XMLSERIALIZE(CONTENT ", " AS CLOB)"),
            // Berkas di dalam database bisa sangat besar, padahal yang ditampilkan hanya awalnya.
            "BLOB" => ("DBMS_LOB.SUBSTR(", ", 33, 1)"),
            // Kolom LONG tidak boleh dipakai bersama batas jumlah baris.
            "LONG" | "LONG RAW" => return Sql::raw("'(can''t be shown)'"),
            "NUMBER" | "INTEGER" | "FLOAT" | "BINARY_FLOAT" | "BINARY_DOUBLE" | "CHAR" | "NCHAR" | "VARCHAR2" | "NVARCHAR2" | "DATE" | "RAW" | "ROWID" | "UROWID" | "JSON" | "BOOLEAN" | "VECTOR" => return x.clone(),
            // Durasi dibandingkan sebagai teks, supaya nilainya bisa dipakai lagi sebagai saringan.
            b if key && b.starts_with("INTERVAL") => ("TO_CHAR(", ")"),
            b if b.starts_with("TIMESTAMP") || b.starts_with("INTERVAL") => return x.clone(),
            // Tipe buatan sendiri, letak peta, dan rujukan berkas. Isinya tidak punya bentuk teks.
            _ => ("CASE WHEN ", " IS NOT NULL THEN '(can''t be shown)' END"),
        };
        let mut s = Sql::raw(pre);
        s.sql(x).add(post);
        s
    }

    /// Database yang membedakan tipe dengan ketat: benar dan salah bukan 1 dan 0, dan angka bukan teks.
    pub fn strict(self) -> bool {
        matches!(self, Dialect::Postgres | Dialect::Duckdb)
    }

    pub fn ident(self, name: &str) -> String {
        match self {
            Dialect::Mysql => format!("`{}`", name.replace('`', "``")),
            // Nama di Oracle tidak bisa memuat tanda kutip ganda sama sekali.
            Dialect::Oracle => format!("\"{}\"", name.replace(['"', '\0'], "'")),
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

    /// Nilai dari sebuah syarat, supaya bisa ditampilkan atau dibandingkan. Hanya perlu diubah di Oracle.
    pub fn value(self, x: Sql) -> Sql {
        if self != Dialect::Oracle || !x.test {
            return x;
        }
        let mut s = Sql::raw("CASE WHEN ");
        s.sql(&x).add(" THEN 1 WHEN NOT (").sql(&x).add(") THEN 0 END");
        s
    }

    /// Syarat dari sebuah nilai benar atau salah, supaya bisa dipakai di WHERE. Hanya perlu diubah di Oracle.
    pub fn check(self, x: Sql) -> Sql {
        if self != Dialect::Oracle || x.test {
            return x;
        }
        let mut s = Sql::raw("(");
        s.sql(&x).add(" = 1)");
        s.test = true;
        s
    }

    /// Bentuk yang bisa dibandingkan, dikelompokkan, dan dihitung. CLOB diwakili 1000 huruf pertamanya.
    pub fn short(self, x: &Sql, t: Ty) -> Sql {
        if !x.long || t != Ty::Text {
            return x.clone();
        }
        let mut s = Sql::raw("DBMS_LOB.SUBSTR(");
        s.sql(x).add(", 1000, 1)");
        s.long = false;
        s
    }

    /// Ambil beberapa baris pertama saja.
    pub fn first_rows(self, mut s: Sql, n: u64) -> Sql {
        if self != Dialect::Oracle {
            s.add(&format!("\nLIMIT {n}"));
            return s;
        }
        // FETCH FIRST baru ada sejak Oracle 12. ROWNUM dihitung sebelum diurutkan, jadi kuerinya dibungkus dulu.
        let mut o = Sql::raw("SELECT * FROM (\n");
        o.sql(&s).add(&format!("\n) WHERE ROWNUM <= {n}"));
        o
    }

    /// Titik waktu sebagai nilai. Bentuknya tetap benar walaupun SQL-nya disalin ke program lain.
    pub fn moment(self, v: &str) -> Sql {
        match (self, v.len()) {
            (Dialect::Oracle, 10) => {
                let mut s = Sql::raw("DATE ");
                s.val(v);
                s
            }
            (Dialect::Oracle, _) => {
                let mut s = Sql::raw("TO_DATE(");
                s.val(v).add(", 'YYYY-MM-DD HH24:MI:SS')");
                s
            }
            _ => Sql::bind(v),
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
            Dialect::Oracle => match unit {
                "minute" => w("TRUNC(", ", 'MI')"),
                "hour" => w("TRUNC(", ", 'HH24')"),
                "day" => w("TRUNC(", ")"),
                "week" => match week {
                    WeekStart::Monday => w("TRUNC(", ", 'IW')"),
                    WeekStart::Sunday => w("(TRUNC(", " + 1, 'IW') - 1)"),
                },
                "month" => w("TRUNC(", ", 'MM')"),
                "quarter" => w("TRUNC(", ", 'Q')"),
                "year" => w("TRUNC(", ", 'YYYY')"),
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
            // EXTRACT tidak bisa mengambil jam dari kolom DATE, dan nomor hari dari TO_CHAR bergantung pada negara.
            Dialect::Oracle => match part {
                "minute_of_hour" => w("TO_NUMBER(TO_CHAR(", ", 'MI'))"),
                "hour_of_day" => w("TO_NUMBER(TO_CHAR(", ", 'HH24'))"),
                "day_of_week" => {
                    let mut s = Sql::raw("(TRUNC(");
                    s.sql(x).add(") - TRUNC(").sql(x).add(", 'IW') + 1)");
                    s
                }
                "day_of_month" => w("EXTRACT(DAY FROM ", ")"),
                "month_of_year" => w("EXTRACT(MONTH FROM ", ")"),
                "quarter_of_year" => w("TO_NUMBER(TO_CHAR(", ", 'Q'))"),
                "year_num" => w("EXTRACT(YEAR FROM ", ")"),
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
            (Dialect::Oracle, "epoch_s") => s.add("CAST(FROM_TZ(CAST(DATE '1970-01-01' + ").sql(x).add(" / 86400 AS TIMESTAMP), 'UTC') AT LOCAL AS DATE)"),
            (Dialect::Oracle, "epoch_ms") => s.add("CAST(FROM_TZ(CAST(DATE '1970-01-01' + FLOOR(").sql(x).add(" / 1000) / 86400 AS TIMESTAMP), 'UTC') AT LOCAL AS DATE)"),
            _ => return None,
        };
        Some(s)
    }

    pub fn to_text(self, x: &Sql, t: Ty) -> Sql {
        if self == Dialect::Oracle {
            let (pre, post) = match t {
                Ty::Text => return x.clone(),
                // TO_CHAR menulis 0,5 sebagai ".5". TM9 mencegah angka besar ditulis seperti "1.0E+020".
                Ty::Int | Ty::Float => ("REGEXP_REPLACE(TO_CHAR(", ", 'TM9'), '^(-?)\\.', '\\10.')"),
                Ty::Date => ("TO_CHAR(", ", 'YYYY-MM-DD')"),
                Ty::Datetime => ("TO_CHAR(", ", 'YYYY-MM-DD HH24:MI:SS')"),
                Ty::Json => ("JSON_SERIALIZE(", ")"),
                Ty::Binary => ("RAWTOHEX(", ")"),
                _ => ("TO_CHAR(", ")"),
            };
            let mut s = Sql::raw(pre);
            s.sql(x).add(post);
            return s;
        }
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
            // Semua angka Oracle sudah desimal.
            Dialect::Oracle => ("", ""),
        };
        let mut s = Sql::raw(pre);
        s.sql(x).add(post);
        s
    }

    /// Syarat kosong atau terisi. `text` adalah bentuk teks dari `x`.
    pub fn blank(self, x: &Sql, text: &Sql, empty: bool) -> Sql {
        let mut s = Sql::new();
        match (self, empty) {
            // Teks kosong di Oracle sudah berupa null, kecuali untuk CLOB. Panjangnya nol di sana.
            (Dialect::Oracle, true) => s.sql(x).add(" IS NULL OR LENGTH(").sql(text).add(") = 0"),
            (Dialect::Oracle, false) => s.add("LENGTH(").sql(text).add(") > 0"),
            (_, true) => s.sql(x).add(" IS NULL OR ").sql(text).add(" = ''"),
            (_, false) => s.sql(x).add(" IS NOT NULL AND ").sql(text).add(" <> ''"),
        };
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
            Dialect::Mysql | Dialect::Oracle => {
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
    fn oracle_values_are_written_into_the_query() {
        let d = Dialect::Oracle;
        let mut s = Sql::raw("a = ");
        s.val("y'z");
        assert_eq!(s.render(d), ("a = 'y''z'".into(), vec![]));
        assert_eq!(d.literal("a\\' OR 1=1 -- "), "'a\\'' OR 1=1 -- '");
        assert!(!d.ident("a\"b").trim_matches('"').contains('"'), "a quote inside a name can't close it");
        assert_eq!(d.ident("Harga Beli"), "\"Harga Beli\"");
    }

    #[test]
    fn row_limits_work_on_every_version() {
        let s = || Sql::raw("SELECT a FROM t ORDER BY a");
        assert_eq!(Dialect::Postgres.first_rows(s(), 5).inline(Dialect::Postgres), "SELECT a FROM t ORDER BY a\nLIMIT 5");
        assert_eq!(Dialect::Oracle.first_rows(s(), 5).inline(Dialect::Oracle), "SELECT * FROM (\nSELECT a FROM t ORDER BY a\n) WHERE ROWNUM <= 5");
    }

    #[test]
    fn oracle_shapes_types_it_cannot_group() {
        let d = Dialect::Oracle;
        let x = Sql::raw("x");
        let say = |t: &str, how: Use| d.shape(&x, t, how).inline(d);
        assert_eq!(say("NUMBER(10)", Use::Show), "x");
        assert_eq!(say("CHAR(5)", Use::Formula), "RTRIM(x)");
        assert!(d.shape(&x, "CLOB", Use::Show).long);
        assert_eq!(say("CLOB", Use::Key), "DBMS_LOB.SUBSTR(x, 1000, 1)");
        assert!(say("MDSYS.SDO_GEOMETRY", Use::Show).contains("can''t be shown"));
        assert_eq!(Dialect::Postgres.shape(&x, "text", Use::Key).inline(Dialect::Postgres), "x");
    }

    #[test]
    fn like_special_characters_are_literal() {
        assert_eq!(like_escape("50%_!"), "50!%!_!!");
    }
}
