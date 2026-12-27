//! Alamat tiap halaman, dipakai saat Tilik dibuka di browser. Sampai versi 0.6, /peek bernama /ask dan /library bernama /collection. Keduanya masih dibaca, jadi penanda lama tetap bisa dibuka.
use crate::app::{Page, Stay};
use crate::data::{Picked, escape};
use crate::settings::Section;
use serde_json::{Value, json};
use std::rc::Rc;

/// Garis bawah di depan dipakai supaya tidak pernah sama dengan nama filter.
const TAB: &str = "_tab";

/// Alamat halaman ini, beserta filter, tab, dan isi yang belum disimpan.
pub fn path_of(page: &Page, stay: &Stay) -> String {
    let kept = || {
        let picks = stay.odd.iter().map(|(k, v)| (k.as_str(), v.to_string()));
        let all: Vec<String> = picks.chain(stay.turned.iter().map(|t| (TAB, t.clone()))).map(|(k, v)| format!("{}={}", escape(k), escape(&v))).collect();
        if all.is_empty() { String::new() } else { format!("?{}", all.join("&")) }
    };
    match page {
        Page::Home => "/".into(),
        Page::Board(id, _) => format!("/dashboard/{id}{}", kept()),
        Page::Shared(token) => format!("/s/{token}{}", kept()),
        Page::NewBoard => "/dashboard/new".into(),
        Page::Slides(id) => format!("/slides/{id}"),
        Page::NewSlides(None) => "/slides/new".into(),
        Page::NewSlides(Some(board)) => format!("/slides/new?dashboard={board}"),
        Page::Template(None) => "/slides/template/new".into(),
        Page::Template(Some(id)) => format!("/slides/template/{id}"),
        Page::Summary(id) => format!("/summary/{id}{}", kept()),
        Page::Folder(None) => "/library".into(),
        Page::Folder(Some(id)) => format!("/library/{id}"),
        Page::Trash => "/trash".into(),
        Page::Data => "/data".into(),
        Page::Source(id) => format!("/data/{id}"),
        Page::Table(id) => format!("/table/{id}"),
        Page::Settings => stay.turned.as_deref().filter(|t| Section::of(t) != Some(Section::General)).map_or("/settings".into(), |t| format!("/settings/{t}")),
        Page::Ask(draft) => {
            let d = draft.borrow();
            let at = match d["id"].as_i64() {
                Some(id) => format!("/peek/{id}"),
                None if d["ask"].is_object() => "/peek/new".into(),
                None if d["sql"] == true => return d["db"].as_i64().map_or("/sql".into(), |db| format!("/sql?db={db}")),
                None => return "/peek".into(),
            };
            let own: serde_json::Map<String, Value> = ["ask", "viz", "vars"].into_iter().filter(|k| !d[*k].is_null()).map(|k| (k.to_string(), d[k].clone())).collect();
            if own.is_empty() { at } else { format!("{at}#{}", pack(&own.into())) }
        }
    }
}

/// Halaman di alamat ini. Kosong: tidak ada halaman seperti itu.
pub fn page_of(path: &str) -> Option<(Page, Stay)> {
    let (rest, hash) = path.split_once('#').unwrap_or((path, ""));
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    let query: Vec<(String, String)> = query.split('&').filter_map(|x| x.split_once('=')).map(|(k, v)| (plain(k), plain(v))).collect();
    let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty()).collect();
    let id = |t: &str| t.parse::<i64>().ok();
    let page = match parts[..] {
        [] => Page::Home,
        ["data"] => Page::Data,
        ["data", n] => Page::Source(id(n)?),
        ["table", n] => Page::Table(id(n)?),
        ["library" | "collection"] => Page::Folder(None),
        ["library" | "collection", n] => Page::Folder(Some(id(n)?)),
        ["trash"] => Page::Trash,
        ["settings"] => Page::Settings,
        ["settings", t] => {
            Section::of(t)?;
            return Some((Page::Settings, Stay { tab: Some(t.into()), ..Stay::default() }));
        }
        ["dashboard", "new"] => Page::NewBoard,
        ["dashboard", n] => Page::Board(id(n)?, Rc::default()),
        ["s", token] => Page::Shared(token.into()),
        ["summary", n] => Page::Summary(id(n)?),
        ["slides", "new"] => Page::NewSlides(query.iter().find(|(k, _)| k == "dashboard").and_then(|(_, v)| id(v))),
        ["slides", "template", "new"] => Page::Template(None),
        ["slides", "template", n] => Page::Template(Some(id(n)?)),
        ["slides", n] => Page::Slides(id(n)?),
        ["sql"] => Page::sql(query.iter().find(|(k, _)| k == "db").and_then(|(_, v)| id(v))),
        ["peek" | "ask"] => Page::query(Value::Null, Value::Null),
        ["peek" | "ask", n] => {
            let had = unpack(hash).unwrap_or_default();
            // Hanya isinya yang dibaca. SQL dari sebuah tautan tidak pernah jalan sendiri.
            let mut d = json!({});
            for k in ["ask", "viz", "vars"] {
                if had[k].is_object() {
                    d[k] = had[k].clone();
                }
            }
            if n != "new" {
                d["id"] = id(n)?.into();
            }
            Page::draft(d)
        }
        _ => return None,
    };
    let mut stay = Stay::default();
    if matches!(page, Page::Board(..) | Page::Shared(_) | Page::Summary(_)) {
        stay.tab = query.iter().find(|(k, _)| k == TAB).map(|(_, v)| v.clone());
        stay.odd = query.iter().filter(|(k, _)| k != TAB).filter_map(|(k, v)| Some((k.clone(), serde_json::from_str(v).ok()?))).collect::<Picked>();
    }
    Some((page, stay))
}

fn plain(s: &str) -> String {
    let (raw, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < raw.len() {
        let code = (raw[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(code.unwrap_or(if raw[i] == b'+' { b' ' } else { raw[i] }));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
fn pack(v: &Value) -> String {
    let six = |n: u32, i: usize| LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char;
    v.to_string().as_bytes().chunks(3).flat_map(|c| {
        let n = c.iter().enumerate().fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        (0..=c.len()).map(move |i| six(n, i))
    }).collect()
}
fn unpack(s: &str) -> Option<Value> {
    let bits: Option<Vec<u32>> = s.trim_end_matches('=').bytes().map(|b| LETTERS.iter().position(|l| *l == b).map(|i| i as u32)).collect();
    let bytes: Vec<u8> = bits?.chunks(4).flat_map(|c| {
        let n = c.iter().enumerate().fold(0u32, |n, (i, b)| n | b << (18 - 6 * i));
        (0..c.len().saturating_sub(1)).map(move |i| (n >> (16 - 8 * i)) as u8)
    }).collect();
    serde_json::from_slice(&bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_comes_back_from_its_address() {
        for p in ["/", "/data", "/data/3", "/table/12", "/library", "/library/4", "/trash", "/settings", "/settings/updates", "/dashboard/new", "/dashboard/3", "/summary/9", "/slides/new", "/slides/new?dashboard=3", "/slides/4", "/slides/template/new", "/slides/template/2", "/sql", "/sql?db=2", "/peek", "/peek/7", "/dashboard/3?a1=%5B%22Bandung%20%26%20co%22%5D&_tab=t2", "/s/0a9f?a1=%5B1%5D&_tab=t2"] {
            let (page, stay) = page_of(p).unwrap();
            assert_eq!(path_of(&page, &Stay { turned: stay.tab.clone(), ..stay }), p);
        }
        for p in ["/nowhere", "/data/x", "/peek/1/2", "/dashboard/", "/slides", "/slides/x", "/settings/x"] {
            assert!(page_of(p).is_none_or(|(p, _)| p == Page::Home), "{p}");
        }
    }

    #[test]
    fn a_peek_keeps_its_unsaved_contents() {
        for text in ["SELECT 1", "SELECT 'caf\u{e9} \u{1f600}'", "ab", "abc"] {
            let was = json!({ "id": 5, "ask": { "native": { "db": 1, "sql": text } }, "viz": { "kind": "bar" } });
            let (page, _) = page_of(&path_of(&Page::draft(was.clone()), &Stay::default())).unwrap();
            assert_eq!(page, Page::draft(was));
        }
    }

    #[test]
    fn a_link_never_runs_sql_by_itself() {
        let hash = pack(&json!({ "ask": { "native": { "db": 1, "sql": "SELECT 1" } }, "run": true, "again": true, "id": 9 }));
        assert_eq!(page_of(&format!("/peek/new#{hash}")).unwrap().0, Page::draft(json!({ "ask": { "native": { "db": 1, "sql": "SELECT 1" } } })));
        // Alamat yang rusak menjadi pertanyaan kosong.
        assert_eq!(page_of("/peek/new#!!").unwrap().0, Page::draft(json!({})));
    }

    #[test]
    fn old_addresses_still_open() {
        for (old, new) in [("/ask", "/peek"), ("/ask/7", "/peek/7"), ("/collection", "/library"), ("/collection/4", "/library/4")] {
            let (page, stay) = page_of(old).unwrap();
            assert_eq!(path_of(&page, &stay), new);
        }
        let hash = pack(&json!({ "ask": { "native": { "db": 1, "sql": "SELECT 1" } } }));
        assert_eq!(page_of(&format!("/ask/new#{hash}")).unwrap().0, page_of(&format!("/peek/new#{hash}")).unwrap().0);
        // Dibuat oleh btoa() di antarmuka lama.
        assert_eq!(unpack("eyJhc2siOnsibmF0aXZlIjp7ImRiIjoxfX19"), Some(json!({ "ask": { "native": { "db": 1 } } })));
    }
}
