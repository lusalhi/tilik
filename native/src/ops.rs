//! Suntingan kecil pada isi presentasi, seperti menggeser satu kotak atau mengganti satu tulisan. Halamannya mengirim ini, bukan seluruh isinya,
//! supaya beberapa halaman bisa menyunting presentasi yang sama. Kalau dua orang mengubah hal yang sama, yang terakhir yang berlaku.
//! Berkas ini juga dipakai mesinnya, jadi keduanya selalu sampai ke isi yang sama.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Isi presentasi, dengan nama dan keterangannya di tempat yang sama.
pub type Doc = Map<String, Value>;

/// `on` menyebut sebuah daftar: kosong untuk daftar slide, `*` untuk yang tampil di semua slide, dan selain itu isi slide bernomor itu.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum Op {
    /// Ubah beberapa sifat satu slide atau elemen. Null membuang sifatnya. Tanpa `id`: sifat presentasinya sendiri.
    Set {
        #[serde(default)]
        on: String,
        #[serde(default)]
        id: String,
        to: Doc,
    },
    /// Taruh yang baru sesudah `after`, atau paling depan.
    Add {
        #[serde(default)]
        on: String,
        what: Value,
        after: Option<String>,
    },
    Drop {
        #[serde(default)]
        on: String,
        id: String,
    },
    Move {
        #[serde(default)]
        on: String,
        id: String,
        after: Option<String>,
    },
}
pub const EVERY: &str = "*";
/// Awalan untuk kolom filter satu kartu. Tiap kartu berdiri sendiri, supaya dua orang bisa menambah grafik bersamaan.
pub const MAPS: &str = "maps/";
/// Yang tidak dibandingkan langsung: kedua daftarnya, `maps`, dan nomor pengenal terakhir, yang hanya berarti di halamannya sendiri.
pub const APART: [&str; 4] = ["slides", "every", "maps", "seq"];

pub fn id_of(v: &Value) -> &str {
    v["id"].as_str().unwrap_or_default()
}
pub fn list<'a>(d: &'a Doc, on: &str) -> &'a [Value] {
    let of = |k: &str| d.get(k).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    match on {
        "" => of("slides"),
        EVERY => of("every"),
        _ => of("slides").iter().find(|s| id_of(s) == on).and_then(|s| s["els"].as_array()).map_or(&[], Vec::as_slice),
    }
}
fn list_mut<'a>(d: &'a mut Doc, on: &str) -> Option<&'a mut Vec<Value>> {
    let key = if on == EVERY { "every" } else { "slides" };
    if on == EVERY && !d.contains_key(key) {
        d.insert(key.into(), Value::Array(Vec::new()));
    }
    let all = d.get_mut(key)?.as_array_mut()?;
    if on.is_empty() || on == EVERY {
        return Some(all);
    }
    all.iter_mut().find(|s| id_of(s) == on)?.get_mut("els")?.as_array_mut()
}
fn spot(l: &[Value], after: &Option<String>) -> usize {
    match after {
        None => 0,
        // Tetangganya bisa sudah dihapus orang lain.
        Some(a) => l.iter().position(|x| id_of(x) == a).map_or(l.len(), |i| i + 1),
    }
}
fn put(to: &mut Doc, key: &str, v: &Value) -> bool {
    if to.get(key).unwrap_or(&Value::Null) == v {
        return false;
    }
    if v.is_null() { _ = to.shift_remove(key) } else { _ = to.insert(key.into(), v.clone()) }
    true
}

impl Op {
    /// Daftar dan pengenal yang diubahnya.
    pub fn target(&self) -> (&str, &str) {
        match self {
            Op::Set { on, id, .. } | Op::Drop { on, id } | Op::Move { on, id, .. } => (on, id),
            Op::Add { on, what, .. } => (on, id_of(what)),
        }
    }
    /// Kerjakan. Salah kalau tidak ada yang berubah, misalnya karena yang diubah sudah dihapus.
    pub fn apply(&self, d: &mut Doc) -> bool {
        match self {
            Op::Set { on, id, to } if id.is_empty() && on.is_empty() => to.iter().fold(false, |did, (k, v)| did | match k.strip_prefix(MAPS) {
                _ if APART.contains(&k.as_str()) => false,
                None => put(d, k, v),
                Some(card) => {
                    let mut maps = d.get("maps").and_then(Value::as_object).cloned().unwrap_or_default();
                    let did = put(&mut maps, card, v);
                    put(d, "maps", &if maps.is_empty() { Value::Null } else { maps.into() }) && did
                }
            }),
            Op::Set { on, id, to } => {
                let Some(x) = list_mut(d, on).and_then(|l| l.iter_mut().find(|x| id_of(x) == id)).and_then(Value::as_object_mut) else { return false };
                to.iter().filter(|(k, _)| !["id", "els"].contains(&k.as_str())).fold(false, |did, (k, v)| did | put(x, k, v))
            }
            Op::Add { on, what, after } => {
                let id = id_of(what);
                let Some(l) = list_mut(d, on).filter(|l| !id.is_empty() && l.iter().all(|x| id_of(x) != id)) else { return false };
                l.insert(spot(l, after), what.clone());
                true
            }
            Op::Drop { on, id } => {
                let Some((l, i)) = list_mut(d, on).and_then(|l| l.iter().position(|x| id_of(x) == id).map(|i| (l, i))) else { return false };
                // Presentasi selalu punya paling sedikit satu slide.
                if on.is_empty() && l.len() < 2 {
                    return false;
                }
                l.remove(i);
                true
            }
            Op::Move { on, id, after } => {
                let Some((l, i)) = list_mut(d, on).and_then(|l| l.iter().position(|x| id_of(x) == id).map(|i| (l, i))) else { return false };
                let x = l.remove(i);
                let to = if after.as_deref() == Some(id) { i } else { spot(l, after) };
                l.insert(to, x);
                to != i
            }
        }
    }
}
pub fn apply(d: &mut Doc, ops: &[Op]) -> bool {
    ops.iter().fold(false, |did, op| did | op.apply(d))
}
