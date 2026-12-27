//! Model kueri visual dan kueri SQL milik Tilik.
pub mod compile;
pub mod dates;
pub mod expr;
pub mod native;
pub mod past;
pub mod sql;

use crate::types::OutCol;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Rujukan kolom: milik tabel utama (`field`), lewat relasi (`field` + `via`),
/// dari tabel gabungan (`join`), rumus (`custom`), atau dari pertanyaan lain (`src`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ColRef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub src: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Table(i64),
    Card(i64),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Custom {
    pub name: String,
    pub expr: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Filter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col: Option<ColRef>,
    #[serde(default)]
    pub op: String,
    #[serde(default)]
    pub args: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expr: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Agg {
    #[serde(rename = "fn")]
    pub func: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col: Option<ColRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expr: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bin {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub col: ColRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bin: Option<Bin>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Having {
    pub agg: usize,
    pub op: String,
    #[serde(default)]
    pub args: Vec<Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sort {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agg: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col: Option<ColRef>,
    /// Bersama `agg`: urutkan menurut nilai pembandingnya ("before") atau perubahannya ("change").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    #[serde(default)]
    pub desc: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct JoinOn {
    pub left: ColRef,
    pub right: ColRef,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Join {
    pub alias: String,
    pub source: Source,
    #[serde(default = "left")]
    pub kind: String,
    pub on: Vec<JoinOn>,
    /// Ikutkan kolom tabel gabungan di tampilan baris.
    #[serde(default = "yes")]
    pub show: bool,
}
fn left() -> String {
    "left".into()
}
fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Query {
    pub db: i64,
    pub source: Source,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joins: Vec<Join>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom: Vec<Custom>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<Filter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aggs: Vec<Agg>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Group>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub having: Vec<Having>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sort: Vec<Sort>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<ColRef>>,
    /// Bandingkan dengan masa sebelumnya: "period", "step", atau "year". Lihat `past::look_back`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Var {
    /// "text", "number", "date", atau "field" (filter kolom)
    #[serde(rename = "type", default)]
    pub ty: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub default: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Native {
    pub db: i64,
    pub sql: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub vars: BTreeMap<String, Var>,
}

/// Isi sebuah pertanyaan: disusun visual atau ditulis SQL.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ask {
    Query(Query),
    Native(Native),
}

impl Ask {
    pub fn db(&self) -> i64 {
        match self {
            Ask::Query(q) => q.db,
            Ask::Native(n) => n.db,
        }
    }
}

/// Definisi pertanyaan tersimpan yang dipakai sebagai sumber data.
#[derive(Clone, Debug)]
pub struct CardDef {
    pub name: String,
    pub ask: Ask,
    pub cols: Vec<OutCol>,
    /// Nomor sumber "My files", tempat salinan pertanyaan dari database lain bisa dibaca.
    pub files: Option<i64>,
    /// Nama tabel salinannya di sana, kalau ada.
    pub copy: Option<String>,
}
