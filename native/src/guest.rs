//! Halaman untuk penerima tautan. Mesinnya hanya menerima nomor kotak dan isi filter dari sini, lalu menyusun kuerinya sendiri.
use crate::app::Shell;
use crate::bind::{by, held, text};
use crate::data::{Fail, Field, Picked, Res, Tile, filled, post};
use crate::wire::Within;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

thread_local! {
    /// Tanda susunan dashboard yang sedang tampil. Mesinnya menolak permintaan dari susunan yang lama.
    static REV: RefCell<String> = const { RefCell::new(String::new()) };
    static SHELL: Cell<Option<Shell>> = const { Cell::new(None) };
}
pub fn enter(sh: Shell) {
    SHELL.set(Some(sh));
}
pub fn drawn(board: &Value) {
    REV.set(text(board, "rev").into());
}
/// Kirim permintaan tentang dashboard ini. Kalau dashboardnya sudah diubah, halamannya dibaca ulang dan jawabannya tidak ditunggu lagi.
async fn call<T: serde::de::DeserializeOwned + Send + 'static>(path: &str, mut body: Value) -> Result<T, Fail> {
    let rev = REV.with_borrow(String::clone);
    body["rev"] = rev.as_str().into();
    let got = post(path, body).await;
    if !matches!(&got, Err(e) if e.code == 409) {
        return got;
    }
    // Beberapa kartu bisa ditolak bersamaan. Cukup yang pertama yang membaca ulang.
    if REV.with_borrow(|now| *now == rev) {
        REV.take();
        if let Some(sh) = SHELL.get() {
            crate::saves::work(async move { sh.start() });
        }
    }
    std::future::pending().await
}

/// Seperti `bind::asked`: permintaan untuk satu kartu, dan nama filter yang tidak berpengaruh ke kartu ini.
pub fn asked(t: &Tile, params: &[Value], picked: &Picked) -> (Value, Vec<String>) {
    let (mut own, mut missed) = (Picked::new(), Vec::new());
    for p in params {
        let id = text(p, "id");
        let Some(v) = picked.get(id).filter(|v| filled(v)) else { continue };
        match t.opts["maps"][id].as_bool() {
            Some(true) => _ = own.insert(id.into(), v.clone()),
            Some(false) => {}
            None => missed.push(text(p, "name").into()),
        }
    }
    (json!({ "tile": t.id, "picked": own }), missed)
}
pub async fn run(body: Value) -> Result<Res, Fail> {
    // Kartu di sebuah presentasi. Susunannya boleh berubah selama dibuka.
    if body["card"].is_i64() {
        return post("/api/deck/run", body).await;
    }
    call("/api/card", body).await
}
/// Filter yang menyempitkan pilihan filter lain. Tabel tempat keduanya bertemu dicari oleh mesinnya.
pub fn within(params: &[Value], picked: &Picked) -> HashMap<String, Rc<Within>> {
    params.iter().filter(|p| !by(p, params).is_empty()).filter_map(|p| {
        let on = held(p, params, picked);
        let own: Picked = on.iter().map(|x| (text(x, "id").to_string(), picked[text(x, "id")].clone())).collect();
        let names = on.iter().map(|x| text(x, "name").to_string()).collect();
        (!on.is_empty()).then(|| (text(p, "id").to_string(), Rc::new(Within { names, from: json!({ "picked": own }) })))
    }).collect()
}
/// Kolom sebuah filter, seperti yang disebut mesinnya: nomornya urutan filter itu.
pub fn field(x: &Value) -> Option<Field> {
    serde_json::from_value(x["field"].clone()).ok()
}
/// Pilihan isi sebuah filter. param: urutannya di dashboard atau presentasinya.
pub async fn choices(param: i64, q: &str, within: Option<&Value>) -> Result<Value, Fail> {
    let mut body = within.cloned().unwrap_or_else(|| json!({}));
    (body["param"], body["q"]) = (param.into(), q.into());
    if SHELL.get().is_some_and(|sh| sh.boot.with_untracked(|b| b.joined.is_some())) {
        return post("/api/deck/choices", body).await;
    }
    call("/api/choices", body).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_filters_a_card_uses_are_sent() {
        let params = ["city", "step", "time"].map(|n| json!({ "id": n, "name": n.to_uppercase(), "by": if n == "city" { json!(["time"]) } else { Value::Null } }));
        let t = Tile { id: 7, opts: json!({ "maps": { "city": true, "step": false } }), ..Tile::default() };
        let solo = json!({ "op": "=", "args": ["Solo"] });
        let picked = Picked::from([("city".into(), solo.clone()), ("step".into(), json!("day")), ("time".into(), solo.clone())]);
        assert_eq!(asked(&t, &params, &picked), (json!({ "tile": 7, "picked": { "city": solo } }), vec!["TIME".into()]));
        let near = within(&params, &picked);
        assert_eq!((near.len(), &near["city"].from), (1, &json!({ "picked": { "time": solo } })));
        assert!(within(&params, &Picked::new()).is_empty());
    }
}
