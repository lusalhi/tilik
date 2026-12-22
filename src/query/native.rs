//! SQL tulisan tangan dengan variabel `{{nama}}` dan bagian opsional `[[ ... ]]`.
use super::compile::{Ctx, field_condition, number};
use super::sql::Sql;
use super::{Native, Var, dates};
use crate::types::{Fail, Res};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, PartialEq)]
enum Tok {
    Raw(String),
    Var(String),
    Opt(Vec<Tok>),
}

fn is_name(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | ' ' | '.'))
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
            if !is_name(&name) {
                return Err(Fail::new(format!("The variable name \"{name}\" is not valid. Use letters, numbers, or underscores.")));
            }
            flush(&mut raw, &mut stack);
            if let Some(top) = stack.last_mut() {
                top.push(Tok::Var(name));
            }
            i = end + 2;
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

/// Nama variabel yang dipakai, sesuai urutan kemunculan.
pub fn names(src: &str) -> Vec<String> {
    fn walk(t: &[Tok], out: &mut Vec<String>) {
        for x in t {
            match x {
                Tok::Var(n) if !out.contains(n) => out.push(n.clone()),
                Tok::Opt(v) => walk(v, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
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

pub fn expand(n: &Native, values: &HashMap<String, Value>, ctx: &Ctx) -> Res<Sql> {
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
    fn put(toks: &[Tok], out: &mut Sql, ctx: &Ctx, value: &dyn Fn(&str) -> (Var, Value)) -> Res<()> {
        for t in toks {
            match t {
                Tok::Raw(s) => {
                    out.add(s);
                }
                Tok::Var(name) => {
                    let (var, v) = value(name);
                    out.sql(&render(name, &var, &v, ctx)?);
                }
                Tok::Opt(inner) => {
                    let ready = inner.iter().all(|x| match x {
                        Tok::Var(n) => filled(&value(n).1),
                        _ => true,
                    });
                    if ready {
                        put(inner, out, ctx, value)?;
                    }
                }
            }
        }
        Ok(())
    }
    let mut out = Sql::new();
    put(&toks, &mut out, ctx, &value)?;
    // Titik koma di ujung dibuang supaya bisa dibungkus sebagai subkueri.
    if let Some(super::sql::Part::Raw(last)) = out.parts.last_mut() {
        let t = last.trim_end().trim_end_matches(';').trim_end().len();
        last.truncate(t);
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
