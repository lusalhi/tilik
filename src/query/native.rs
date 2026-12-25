//! SQL tulisan tangan dengan variabel `{{nama}}`, pertanyaan tersimpan `{{#12-nama}}`, dan bagian opsional `[[ ... ]]`.
use super::compile::{self, Ctx, field_condition, number};
use super::sql::Sql;
use super::{Native, Var, dates};
use crate::types::{Fail, Res};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, PartialEq)]
enum Tok {
    Raw(String),
    Var(String),
    Card(i64),
    Opt(Vec<Tok>),
}

fn is_name(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | ' ' | '.'))
}

/// Nomor pertanyaan dari `#12` atau `#12-omzet-per-cabang`. Setelah nomornya hanya keterangan untuk pembaca.
fn card_id(s: &str) -> Option<i64> {
    let s = s.strip_prefix('#')?;
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    (s[end..].is_empty() || s[end..].starts_with(['-', ' '])).then(|| s[..end].parse().ok()).flatten()
}

/// true kalau sisanya hanya spasi, komentar, dan titik koma.
fn is_end(c: &[char]) -> bool {
    let s: String = c.iter().collect();
    let mut s = s.trim_start_matches(|c: char| c.is_whitespace() || c == ';');
    // Titik koma di ujung bagian opsional yang terakhir juga penutup.
    while let Some(rest) = s.strip_prefix("--").map(|r| r.split_once('\n').map_or("", |x| x.1)).or_else(|| s.strip_prefix("/*").map(|r| r.split_once("*/").map_or("", |x| x.1))).or_else(|| s.strip_prefix("]]")) {
        s = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ';');
    }
    s.is_empty()
}

fn scan(src: &str) -> Res<Vec<Tok>> {
    let c: Vec<char> = src.chars().collect();
    let at = |i: usize, s: &str| s.chars().enumerate().all(|(k, x)| c.get(i + k) == Some(&x));
    let mut stack: Vec<Vec<Tok>> = vec![vec![]];
    let mut raw = String::new();
    let mut i = 0;
    let flush = |raw: &mut String, stack: &mut Vec<Vec<Tok>>| {
        if !raw.is_empty() {
            if let Some(top) = stack.last_mut() {
                top.push(Tok::Raw(std::mem::take(raw)));
            }
        }
    };
    while i < c.len() {
        // Komentar dilewati apa adanya supaya variabel di dalamnya tidak wajib diisi.
        if at(i, "--") {
            while i < c.len() && c[i] != '\n' {
                raw.push(c[i]);
                i += 1;
            }
        } else if at(i, "/*") {
            while i < c.len() && !at(i, "*/") {
                raw.push(c[i]);
                i += 1;
            }
            if i < c.len() {
                raw.push_str("*/");
                i += 2;
            }
        } else if matches!(c[i], '\'' | '"' | '`') {
            let q = c[i];
            let start = i;
            raw.push(q);
            i += 1;
            while i < c.len() && c[i] != q {
                raw.push(c[i]);
                i += 1;
            }
            if i < c.len() {
                raw.push(q);
                i += 1;
            }
            let body: String = c[start..i.min(c.len())].iter().collect();
            if let Some(p) = body.find("{{") {
                let name: String = body[p + 2..].chars().take_while(|x| *x != '}').collect();
                if q == '\'' && body.contains("}}") && is_name(name.trim()) {
                    let n = name.trim();
                    return Err(Fail::new(format!("Don't put quotation marks around the variable {{{{{n}}}}}. Tilik adds them for you.")));
                }
            }
        } else if at(i, "{{") {
            let end = (i + 2..c.len()).find(|k| at(*k, "}}")).ok_or_else(|| Fail::new("A variable {{ is not closed with }}."))?;
            let name: String = c[i + 2..end].iter().collect::<String>().trim().to_string();
            let tok = if name.starts_with('#') {
                Tok::Card(card_id(&name).ok_or_else(|| Fail::new(format!("{{{{{name}}}}} is not a saved question. Write its number after the #, for example {{{{#12}}}}.")))?)
            } else if is_name(&name) {
                Tok::Var(name)
            } else {
                return Err(Fail::new(format!("The variable name \"{name}\" is not valid. Use letters, numbers, or underscores.")));
            };
            flush(&mut raw, &mut stack);
            if let Some(top) = stack.last_mut() {
                top.push(tok);
            }
            i = end + 2;
        } else if c[i] == ';' && is_end(&c[i + 1..]) {
            // Titik koma penutup dibuang supaya bisa dibungkus sebagai subkueri, juga kalau masih ada komentar di belakangnya.
            i += 1;
        } else if at(i, "[[") {
            if stack.len() > 1 {
                return Err(Fail::new("Optional parts [[ ]] can't be nested."));
            }
            flush(&mut raw, &mut stack);
            stack.push(vec![]);
            i += 2;
        } else if at(i, "]]") && stack.len() > 1 {
            flush(&mut raw, &mut stack);
            let inner = stack.pop().unwrap_or_default();
            if let Some(top) = stack.last_mut() {
                top.push(Tok::Opt(inner));
            }
            i += 2;
        } else {
            raw.push(c[i]);
            i += 1;
        }
    }
    flush(&mut raw, &mut stack);
    if stack.len() > 1 {
        return Err(Fail::new("An optional part [[ is not closed with ]]."));
    }
    Ok(stack.pop().unwrap_or_default())
}

/// Nama variabel dan nomor pertanyaan yang dipakai, sesuai urutan kemunculan.
pub fn uses(src: &str) -> (Vec<String>, Vec<i64>) {
    fn walk(t: &[Tok], out: &mut (Vec<String>, Vec<i64>)) {
        for x in t {
            match x {
                Tok::Var(n) if !out.0.contains(n) => out.0.push(n.clone()),
                Tok::Card(id) if !out.1.contains(id) => out.1.push(*id),
                Tok::Opt(v) => walk(v, out),
                _ => {}
            }
        }
    }
    let mut out = Default::default();
    if let Ok(t) = scan(src) {
        walk(&t, &mut out);
    }
    out
}

fn filled(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::String(s) => !s.trim().is_empty(),
        Value::Array(a) => a.iter().any(filled),
        Value::Object(o) => {
            let op = o.get("op").and_then(Value::as_str).unwrap_or_default();
            matches!(op, "is_null" | "not_null" | "is_empty" | "not_empty")
                || o.get("args").is_some_and(|a| a.as_array().is_some_and(|a| a.iter().any(|x| x.is_object() || filled(x))))
        }
        _ => true,
    }
}

/// Hasil sebuah pertanyaan tersimpan sebagai subkueri. Variabelnya memakai nilai bawaannya sendiri.
fn saved(id: i64, n: &Native, ctx: &Ctx, depth: u8) -> Res<Sql> {
    let c = (ctx.card)(id).map_err(|e| if e.status == 404 { Fail::new(format!("Question #{id} no longer exists. Remove {{{{#{id}}}}} from the SQL or use another question.")) } else { e })?;
    if c.ask.db() != n.db {
        let here = c.files == Some(n.db);
        if let Some(t) = c.copy.as_ref().filter(|_| here) {
            // Skemanya ikut ditulis supaya tidak tertukar dengan nama buatan WITH.
            return Ok(Sql::raw(format!("(\nSELECT * FROM main.{}\n)", ctx.d.ident(t))));
        }
        let tip = if here { " Keep a copy of it on this computer first, then it can be used here." } else { "" };
        return Err(Fail::new(format!("\"{}\" uses another database, so it can't be used in this SQL.{tip}", c.name)));
    }
    let (sql, _) = compile::saved(&c, ctx, depth + 1).map_err(|e| Fail { message: format!("In the question \"{}\": {}", c.name, e.message), ..e })?;
    let mut out = Sql::raw("(\n");
    // Baris baru di ujungnya supaya komentar di akhir pertanyaan itu tidak menelan kurung tutupnya.
    out.sql(&sql).add("\n)");
    Ok(out)
}

pub fn expand(n: &Native, values: &HashMap<String, Value>, ctx: &Ctx, depth: u8) -> Res<Sql> {
    let src = n.sql.trim();
    if src.is_empty() {
        return Err(Fail::new("The SQL is empty."));
    }
    let toks = scan(src)?;
    let plain = Var { ty: "text".into(), ..Default::default() };
    let value = |name: &str| -> (Var, Value) {
        let var = n.vars.get(name).unwrap_or(&plain).clone();
        let v = values.get(name).filter(|v| filled(v)).cloned().unwrap_or_else(|| var.default.clone());
        (var, v)
    };
    fn put(toks: &[Tok], out: &mut Sql, ctx: &Ctx, value: &dyn Fn(&str) -> (Var, Value), card: &dyn Fn(i64) -> Res<Sql>) -> Res<()> {
        for t in toks {
            match t {
                Tok::Raw(s) => {
                    out.add(s);
                }
                Tok::Var(name) => {
                    let (var, v) = value(name);
                    out.sql(&render(name, &var, &v, ctx)?);
                }
                Tok::Card(id) => {
                    out.sql(&card(*id)?);
                }
                Tok::Opt(inner) => {
                    let ready = inner.iter().all(|x| match x {
                        Tok::Var(n) => filled(&value(n).1),
                        _ => true,
                    });
                    if ready {
                        put(inner, out, ctx, value, card)?;
                    }
                }
            }
        }
        Ok(())
    }
    let mut out = Sql::new();
    put(&toks, &mut out, ctx, &value, &|id| saved(id, n, ctx, depth))?;
    if let Some(super::sql::Part::Raw(last)) = out.parts.last_mut() {
        last.truncate(last.trim_end().len());
    }
    Ok(out)
}

fn render(name: &str, var: &Var, v: &Value, ctx: &Ctx) -> Res<Sql> {
    let label = var.label.clone().filter(|l| !l.is_empty()).unwrap_or_else(|| name.to_string());
    if var.ty == "field" {
        if !filled(v) {
            return Ok(Sql::raw("1 = 1"));
        }
        let field = var.field.ok_or_else(|| Fail::new(format!("The variable \"{label}\" isn't linked to a column yet.")))?;
        let (op, args) = match v {
            Value::Object(o) => (
                o.get("op").and_then(Value::as_str).unwrap_or("=").to_string(),
                o.get("args").and_then(Value::as_array).cloned().unwrap_or_default(),
            ),
            Value::Array(a) => ("=".to_string(), a.clone()),
            x => ("=".to_string(), vec![x.clone()]),
        };
        return field_condition(ctx, field, var.alias.as_deref(), &op, &args);
    }
    if !filled(v) {
        return Err(Fail::new(format!("Enter a value for \"{label}\" first.")));
    }
    let one = |v: &Value| -> Res<Sql> {
        Ok(match var.ty.as_str() {
            "number" => Sql::raw(number(v).map_err(|_| Fail::new(format!("The value of \"{label}\" must be a number.")))?),
            "date" => {
                let s = v.as_str().unwrap_or_default();
                let (t, _) = dates::parse_moment(s).ok_or_else(|| Fail::new(format!("The value of \"{label}\" must be a date in the format YYYY-MM-DD.")))?;
                Sql::bind(dates::fmt(t))
            }
            _ => Sql::bind(match v {
                Value::String(s) => s.clone(),
                x => x.to_string(),
            }),
        })
    };
    match v {
        Value::Array(a) => Ok(Sql::join(&a.iter().filter(|x| filled(x)).map(one).collect::<Res<Vec<_>>>()?, ", ")),
        v => one(v),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::sql::{Dialect, WeekStart};
    use crate::query::{Ask, CardDef};
    use crate::types::Meta;
    use serde_json::json;

    fn card(id: i64) -> Res<CardDef> {
        let native = |name: &str, db: i64, sql: &str, vars: Value| -> Res<CardDef> {
            Ok(CardDef { name: name.into(), ask: Ask::Native(Native { db, sql: sql.into(), vars: serde_json::from_value(vars)? }), cols: vec![], files: Some(1), copy: (name == "Copied").then(|| "it\"s_copied".into()) })
        };
        match id {
            1 => native("Orders", 1, "SELECT 1 AS id, 'Medan' AS city; -- selesai", json!({})),
            2 => native("One city", 1, "SELECT * FROM {{#1-orders}} o WHERE city = {{city}}", json!({ "city": { "type": "text", "default": "Medan" } })),
            3 => native("Needs a city", 1, "SELECT {{city}} AS c", json!({})),
            4 => native("Elsewhere", 2, "SELECT 1", json!({})),
            6 => native("Copied", 2, "SELECT 1", json!({})),
            5 => native("Itself", 1, "SELECT * FROM {{#5}} x", json!({})),
            _ => Err(Fail::not_found("The question")),
        }
    }
    fn run(sql: &str, values: Value) -> Res<Sql> {
        let ctx = Ctx { meta: &Meta::default(), d: Dialect::Sqlite, now: Default::default(), week: WeekStart::Monday, card: &card };
        expand(&Native { db: 1, sql: sql.into(), vars: Default::default() }, &serde_json::from_value(values)?, &ctx, 0)
    }
    fn error(sql: &str) -> String {
        run(sql, json!({})).unwrap_err().message
    }

    #[test]
    fn a_saved_question_becomes_a_subquery() {
        let s = run("WITH a AS {{ #2-one-city }} SELECT city FROM a WHERE id = CAST({{n}} AS INTEGER) AND id IN (SELECT id FROM {{#1}} b)", json!({ "n": "1", "city": "Solo" })).unwrap();
        let (sql, binds) = s.render(Dialect::Sqlite);
        // Isian kota milik pertanyaan nomor 2 tetap nilai bawaannya, bukan isian dengan nama yang sama di luar.
        assert_eq!(binds, ["Medan", "1"]);
        let db = rusqlite::Connection::open_in_memory().unwrap();
        // Komentar di ujung pertanyaan nomor 1 tidak menelan kurung tutup.
        let city: String = db.query_row(&sql, rusqlite::params_from_iter(&binds), |r| r.get(0)).unwrap();
        assert_eq!(city, "Medan");
    }

    #[test]
    fn only_the_last_semicolon_is_dropped() {
        let text = |s: &str| run(s, json!({})).unwrap().render(Dialect::Sqlite).0;
        assert_eq!(text("SELECT 1 ; ; "), "SELECT 1");
        assert_eq!(text("SELECT 1; /* a; b */ -- c;"), "SELECT 1 /* a; b */ -- c;");
        assert_eq!(text("SELECT ';' ; SELECT 2;"), "SELECT ';' ; SELECT 2");
        assert_eq!(text("SELECT 1 -- a; b"), "SELECT 1 -- a; b");
        assert_eq!(text("SELECT 1 [[WHERE 1 = 1;]] ; -- a"), "SELECT 1 WHERE 1 = 1  -- a");
        assert_eq!(text("SELECT 1 [[; SELECT 2]]"), "SELECT 1 ; SELECT 2");
    }

    #[test]
    fn a_question_from_another_database_is_read_from_its_copy() {
        let s = run("SELECT * FROM {{#6-copied}} x", json!({})).unwrap();
        assert_eq!(s.render(Dialect::Duckdb).0, "SELECT * FROM (\nSELECT * FROM main.\"it\"\"s_copied\"\n) x");
    }

    #[test]
    fn a_question_that_cannot_be_used_says_why() {
        assert_eq!(error("SELECT * FROM {{#3-needs-a-city}} x"), "In the question \"Needs a city\": Enter a value for \"city\" first.");
        assert_eq!(error("SELECT * FROM {{#4}} x"), "\"Elsewhere\" uses another database, so it can't be used in this SQL. Keep a copy of it on this computer first, then it can be used here.");
        assert_eq!(error("SELECT * FROM {{#9-old}} x"), "Question #9 no longer exists. Remove {{#9}} from the SQL or use another question.");
        assert_eq!(error("SELECT * FROM {{#orders}} x"), "{{#orders}} is not a saved question. Write its number after the #, for example {{#12}}.");
        assert!(error("SELECT * FROM {{#5}} x").ends_with("These questions refer to each other too deeply."));
    }

    #[test]
    fn questions_and_variables_are_told_apart() {
        let (vars, cards) = uses("SELECT {{a}} FROM {{#12-omzet per cabang}} x JOIN {{# 3}} y -- {{#4}}\n [[WHERE a IN {{#7}} AND b = {{b}}]] {{#12}}");
        assert!(vars.is_empty() && cards.is_empty(), "{{{{# 3}}}} bukan nomor yang benar");
        let (vars, cards) = uses("SELECT {{a}} FROM {{#12-omzet per cabang}} x -- {{#4}}\n [[WHERE a IN {{#7}} AND b = {{b}}]] {{#12}}");
        assert_eq!((vars, cards), (vec!["a".to_string(), "b".into()], vec![12, 7]));
    }
}
