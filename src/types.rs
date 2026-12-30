//! Tipe bersama: jenis kolom, metadata tabel, dan hasil kueri.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ty {
    Int,
    Float,
    Text,
    Bool,
    Date,
    Datetime,
    Time,
    Json,
    Binary,
    Other,
    Unknown,
}

impl Ty {
    pub fn is_number(self) -> bool {
        matches!(self, Ty::Int | Ty::Float)
    }
    pub fn is_temporal(self) -> bool {
        matches!(self, Ty::Date | Ty::Datetime)
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Ty::Int => "int",
            Ty::Float => "float",
            Ty::Text => "text",
            Ty::Bool => "bool",
            Ty::Date => "date",
            Ty::Datetime => "datetime",
            Ty::Time => "time",
            Ty::Json => "json",
            Ty::Binary => "binary",
            Ty::Other => "other",
            Ty::Unknown => "unknown",
        }
    }
    pub fn parse(s: &str) -> Ty {
        serde_json::from_value(Value::String(s.to_string())).unwrap_or(Ty::Unknown)
    }
}

/// Ringkasan isi sebuah kolom, dihitung waktu sinkronisasi.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Stats {
    #[serde(default)]
    pub sampled: i64,
    #[serde(default)]
    pub distinct: i64,
    #[serde(default)]
    pub nulls: f64,
    #[serde(default)]
    pub min: Value,
    #[serde(default)]
    pub max: Value,
    #[serde(default)]
    pub avg: Option<f64>,
    #[serde(default)]
    pub avg_len: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Field {
    pub id: i64,
    pub table_id: i64,
    pub name: String,
    pub label: String,
    pub description: Option<String>,
    pub ty: Ty,
    pub db_type: String,
    pub semantic: Option<String>,
    pub fk_field: Option<i64>,
    pub coerce: Option<String>,
    pub hidden: bool,
    pub pos: i64,
    pub stats: Option<Stats>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Table {
    pub id: i64,
    pub db_id: i64,
    pub schema: Option<String>,
    pub name: String,
    pub label: String,
    pub description: Option<String>,
    pub kind: String,
    pub hidden: bool,
    pub row_count: Option<i64>,
    pub fields: Vec<Field>,
}

impl Table {
    pub fn field(&self, id: i64) -> Option<&Field> {
        self.fields.iter().find(|f| f.id == id)
    }
    pub fn pk(&self) -> Option<&Field> {
        self.fields.iter().find(|f| f.semantic.as_deref() == Some("pk"))
    }
}

/// Potret metadata yang dipakai penyusun kueri.
#[derive(Default, Debug)]
pub struct Meta {
    pub tables: HashMap<i64, Arc<Table>>,
    pub field_table: HashMap<i64, i64>,
}

impl Meta {
    pub fn table(&self, id: i64) -> Option<&Arc<Table>> {
        self.tables.get(&id)
    }
    pub fn field(&self, id: i64) -> Option<(&Arc<Table>, &Field)> {
        let t = self.tables.get(self.field_table.get(&id)?)?;
        Some((t, t.field(id)?))
    }
}

/// Keterangan satu kolom hasil kueri. `r` adalah rujukan yang bisa dipakai
/// antarmuka untuk menelusuri lebih dalam (drill-down).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OutCol {
    pub name: String,
    pub label: String,
    pub ty: Ty,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic: Option<String>,
    /// Boleh dijumlahkan setelah dipakai sebagai sumber peek lain. None untuk angka biasa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_sum: Option<bool>,
    /// "raw", "dim" (kelompok), "metric" (hitungan), atau pendamping sebuah hitungan:
    /// "before" (nilai masa sebelumnya) dan "change" (perubahannya, 0.1 berarti naik 10%)
    #[serde(default)]
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bin_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r: Option<Value>,
    /// Nama hitungan yang didampingi kolom "before" atau "change".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
}

impl OutCol {
    pub fn source_sum(&self) -> Option<bool> {
        if matches!(self.semantic.as_deref(), Some("pk" | "fk")) || matches!(self.role.as_str(), "dim" | "before" | "change") {
            Some(false)
        } else {
            self.auto_sum
        }
    }

    pub fn plain(name: &str, ty: Ty) -> OutCol {
        OutCol {
            name: name.into(),
            label: name.into(),
            ty,
            semantic: None,
            auto_sum: None,
            role: "raw".into(),
            field_id: None,
            bucket: None,
            bin_width: None,
            r: None,
            of: None,
        }
    }
}

/// Pesan kesalahan yang aman ditampilkan ke pengguna.
#[derive(Debug, Clone)]
pub struct Fail {
    pub status: u16,
    pub message: String,
    pub detail: Option<String>,
}

impl Fail {
    pub fn new(message: impl Into<String>) -> Fail {
        Fail { status: 400, message: message.into(), detail: None }
    }
    pub fn not_found(what: &str) -> Fail {
        Fail { status: 404, message: format!("{what} was not found."), detail: None }
    }
    pub fn with(message: impl Into<String>, detail: impl std::fmt::Display) -> Fail {
        Fail { status: 400, message: message.into(), detail: Some(detail.to_string()) }
    }
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.detail {
            Some(d) => write!(f, "{} ({d})", self.message),
            None => f.write_str(&self.message),
        }
    }
}
impl std::error::Error for Fail {}

impl From<rusqlite::Error> for Fail {
    fn from(e: rusqlite::Error) -> Fail {
        Fail { status: 500, message: "Tilik's storage has a problem.".into(), detail: Some(e.to_string()) }
    }
}
impl From<duckdb::Error> for Fail {
    fn from(e: duckdb::Error) -> Fail {
        Fail { status: 500, message: "The DuckDB file has a problem.".into(), detail: Some(e.to_string()) }
    }
}
impl From<serde_json::Error> for Fail {
    fn from(e: serde_json::Error) -> Fail {
        Fail::with("The data format isn't recognized.", e)
    }
}
impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Fail {
        Fail { status: 500, message: "A file could not be read or written.".into(), detail: Some(e.to_string()) }
    }
}

pub type Res<T> = Result<T, Fail>;

/// Angka 64-bit di luar jangkauan aman JavaScript dikirim sebagai teks supaya
/// digit terakhirnya (misalnya ID snowflake) tidak berubah.
pub fn json_int(n: i64) -> Value {
    if n.unsigned_abs() <= (1u64 << 53) { Value::from(n) } else { Value::String(n.to_string()) }
}

pub fn json_float(n: f64) -> Value {
    serde_json::Number::from_f64(n).map(Value::Number).unwrap_or(Value::Null)
}

/// Desimal presisi tinggi: angka biasa kalau aman, teks kalau bagian bulatnya
/// terlalu panjang untuk JavaScript.
pub fn json_decimal(s: &str) -> Value {
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    if frac.bytes().all(|b| b == b'0')
        && let Ok(n) = whole.parse::<i64>()
    {
        return json_int(n);
    }
    if whole.trim_start_matches('-').len() <= 15
        && let Ok(n) = s.parse::<f64>()
    {
        return json_float(n);
    }
    Value::String(s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn big_numbers_keep_every_digit() {
        assert_eq!(json_int(9_007_199_254_740_993), json!("9007199254740993"));
        assert_eq!(json_int(-42), json!(-42));
        assert_eq!(json_decimal("12.50"), json!(12.5));
        assert_eq!(json_decimal("7.00"), json!(7));
        assert_eq!(json_decimal("23.4567890123456789"), json!(23.45678901234568));
        assert_eq!(json_decimal("12345678901234567890.5"), json!("12345678901234567890.5"));
        assert_eq!(json_decimal("NaN"), Value::Null);
    }
}
