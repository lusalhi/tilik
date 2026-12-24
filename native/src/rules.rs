//! Aturan warna sel di tabel: syaratnya dan pencocokannya. Pasangannya di web: rules.js.
use crate::data::Col;
use crate::format::{Fmt, number, show};
use crate::look::*;
use nsh_core::prelude::AdaptiveColor;
use serde_json::Value;

/// Latar dan tulisan tiap warna.
pub fn tone(name: &str) -> Option<(AdaptiveColor, AdaptiveColor)> {
    Some(match name {
        "bad" => (DANGER_WASH, DANGER),
        "warn" => (WARN_WASH, WARN),
        "good" => (GOOD_WASH, GOOD),
        "note" => (NOTE_WASH, LINK),
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Num,
    Time,
    Text,
    Bool,
}
/// Cara sebuah kolom dibandingkan. "Monday" dan sejenisnya dibaca sebagai tulisan yang tampil.
fn kind(c: &Col) -> Kind {
    match &c.bucket {
        Some(b) if b.contains("_of_") => Kind::Text,
        Some(_) => Kind::Time,
        _ if c.ty == "bool" => Kind::Bool,
        _ if c.is_time() => Kind::Time,
        _ if c.is_num() => Kind::Num,
        _ => Kind::Text,
    }
}

/// Aturan yang isiannya belum lengkap, atau tidak cocok lagi dengan jenis kolomnya, tidak mewarnai apa-apa.
pub fn ready(r: &Value, c: &Col) -> bool {
    let (op, kind) = (r["op"].as_str().unwrap_or_default(), kind(c));
    let known = op == "empty" || match kind {
        Kind::Num => ["<", "<=", ">", ">=", "between", "="].contains(&op),
        Kind::Time => ["before", "after", "between"].contains(&op),
        Kind::Text => ["=", "!=", "contains"].contains(&op),
        Kind::Bool => ["yes", "no"].contains(&op),
    };
    let given = |v: &Value| if kind == Kind::Num { v.is_number() } else { v.as_str().is_some_and(|s| !s.trim().is_empty()) };
    let needs: &[&str] = match op {
        "between" => &["a", "b"],
        "empty" | "yes" | "no" => &[],
        _ => &["a"],
    };
    known && tone(r["tone"].as_str().unwrap_or_default()).is_some() && needs.iter().all(|k| given(&r[*k]))
}

/// Apakah isi sel memenuhi aturan. Aturannya harus sudah lolos `ready`.
pub fn fits(r: &Value, v: &Value, c: &Col) -> bool {
    fn inside<T: PartialOrd>(v: T, a: T, b: T) -> bool {
        if a <= b { v >= a && v <= b } else { v >= b && v <= a }
    }
    let op = r["op"].as_str().unwrap_or_default();
    let none = v.is_null() || v.as_str() == Some("");
    if op == "empty" || none {
        return op == "empty" && none;
    }
    let text = |k: &str| r[k].as_str().unwrap_or_default();
    match kind(c) {
        Kind::Bool => (op == "yes") == (v.as_bool().unwrap_or_else(|| number(v).is_some_and(|n| n != 0.0))),
        Kind::Num => {
            let (Some(n), a, b) = (number(v), r["a"].as_f64().unwrap_or(0.0), r["b"].as_f64().unwrap_or(0.0)) else { return false };
            match op {
                "<" => n < a,
                "<=" => n <= a,
                ">" => n > a,
                ">=" => n >= a,
                "between" => inside(n, a, b),
                // 0.1 + 0.2 tetap dianggap sama dengan 0.3, tapi dua nomor besar yang berurutan tidak.
                _ => (n - a).abs() <= (1e-12 * n.abs().max(a.abs())).min(1e-3),
            }
        }
        Kind::Time => {
            // Dibandingkan per hari, sama seperti saringan: jam berapa pun di hari itu bukan "after" hari itu.
            let d: String = v.as_str().unwrap_or_default().chars().take(10).collect();
            match op {
                "before" => d.as_str() < text("a"),
                "after" => d.as_str() > text("a"),
                _ => inside(d.as_str(), text("a"), text("b")),
            }
        }
        Kind::Text => {
            let (t, a) = (show(v, c, &Fmt::default()).trim().to_lowercase(), text("a").trim().to_lowercase());
            if op == "contains" { t.contains(&a) } else { (t == a) == (op == "=") }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rules_match_by_the_kind_of_their_column() {
        let col = |ty: &str, bucket: Option<&str>| Col { ty: ty.into(), bucket: bucket.map(Into::into), ..Col::default() };
        let is = |r: Value, v: Value, c: &Col| ready(&r, c) && fits(&r, &v, c);
        let (n, t, s, b) = (col("float", None), col("datetime", None), col("text", None), col("bool", None));
        assert!(is(json!({ "op": "=", "a": 0.3, "tone": "bad" }), json!(0.1 + 0.2), &n));
        assert!(is(json!({ "op": "between", "a": 9, "b": 2, "tone": "bad" }), json!("5"), &n));
        assert!(!is(json!({ "op": "<", "a": 5, "tone": "bad" }), Value::Null, &n));
        assert!(is(json!({ "op": "empty", "tone": "bad" }), Value::Null, &n));
        assert!(!is(json!({ "op": "after", "a": "2026-12-01", "tone": "good" }), json!("2026-12-01T23:00:00"), &t));
        assert!(is(json!({ "op": "contains", "a": " KOPI", "tone": "note" }), json!("Es kopi susu"), &s));
        assert!(is(json!({ "op": "no", "tone": "note" }), json!(false), &b));
        assert!(!is(json!({ "op": "contains", "a": "x", "tone": "note" }), json!(4), &n));
        assert!(!is(json!({ "op": "yes", "tone": "pink" }), json!(true), &b));
        assert!(is(json!({ "op": "=", "a": "monday", "tone": "note" }), json!(1), &col("int", Some("day_of_week"))));
    }
}
