//! Bahasa rumus kecil untuk kolom khusus dan hitungan khusus,
//! misalnya `round([Total] / [Jumlah], 2)` atau `sum([Total]) / distinct([Member ID])`.
use super::dates;
use super::sql::{Dialect, Sql, WeekStart, like_escape};
use crate::types::{Fail, Res, Ty};
use chrono::NaiveDateTime;

#[derive(Clone, Debug, PartialEq)]
pub enum E {
    Num(String),
    Str(String),
    Bool(bool),
    Null,
    Col(String),
    Call(String, Vec<E>),
    Bin(&'static str, Box<E>, Box<E>),
    Neg(Box<E>),
    Not(Box<E>),
}

#[derive(Clone, Debug, PartialEq)]
enum T {
    Num(String),
    Str(String),
    Col(String),
    Id(String),
    Op(&'static str),
}

const MAX_DEPTH: usize = 80;

fn lex(src: &str) -> Res<Vec<T>> {
    let c: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch.is_ascii_digit() || (ch == '.' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let s = i;
            let mut dot = false;
            while i < c.len() && (c[i].is_ascii_digit() || (c[i] == '.' && !dot)) {
                dot |= c[i] == '.';
                i += 1;
            }
            let mut t: String = c[s..i].iter().collect();
            if t.starts_with('.') {
                t.insert(0, '0');
            }
            if t.ends_with('.') {
                t.push('0');
            }
            out.push(T::Num(t));
        } else if ch == '"' || ch == '\'' {
            let mut t = String::new();
            i += 1;
            loop {
                match c.get(i) {
                    None => return Err(Fail::new("A quotation mark is not closed.")),
                    Some(&q) if q == ch => {
                        if c.get(i + 1) == Some(&ch) {
                            t.push(ch);
                            i += 2;
                        } else {
                            i += 1;
                            break;
                        }
                    }
                    Some(&x) => {
                        t.push(x);
                        i += 1;
                    }
                }
            }
            out.push(T::Str(t));
        } else if ch == '[' {
            let mut t = String::new();
            i += 1;
            loop {
                match c.get(i) {
                    None => return Err(Fail::new("A column bracket is not closed with ].")),
                    Some(']') if c.get(i + 1) == Some(&']') => {
                        t.push(']');
                        i += 2;
                    }
                    Some(']') => {
                        i += 1;
                        break;
                    }
                    Some(&x) => {
                        t.push(x);
                        i += 1;
                    }
                }
            }
            out.push(T::Col(t.trim().to_string()));
        } else if ch.is_alphabetic() || ch == '_' {
            let s = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            out.push(T::Id(c[s..i].iter().collect::<String>().to_lowercase()));
        } else {
            let two: String = c[i..(i + 2).min(c.len())].iter().collect();
            let op = match two.as_str() {
                "<=" => Some("<="),
                ">=" => Some(">="),
                "!=" | "<>" => Some("<>"),
                "==" => Some("="),
                _ => None,
            };
            if let Some(op) = op {
                out.push(T::Op(op));
                i += 2;
                continue;
            }
            let op = match ch {
                '+' => "+",
                '-' => "-",
                '*' => "*",
                '/' => "/",
                '%' => "%",
                '=' => "=",
                '<' => "<",
                '>' => ">",
                '(' => "(",
                ')' => ")",
                ',' | ';' => ",",
                _ => return Err(Fail::new(format!("The character \"{ch}\" isn't allowed in a formula."))),
            };
            out.push(T::Op(op));
            i += 1;
        }
    }
    Ok(out)
}

struct P {
    t: Vec<T>,
    i: usize,
    depth: usize,
}

impl P {
    fn op(&mut self, s: &str) -> bool {
        if matches!(self.t.get(self.i), Some(T::Op(o)) if *o == s) {
            self.i += 1;
            return true;
        }
        false
    }
    fn word(&mut self, words: &[&str]) -> bool {
        if matches!(self.t.get(self.i), Some(T::Id(w)) if words.contains(&w.as_str()))
            && !matches!(self.t.get(self.i + 1), Some(T::Op("(")) if words[0] != "not" && words[0] != "and" && words[0] != "or")
        {
            self.i += 1;
            return true;
        }
        false
    }
    fn or(&mut self) -> Res<E> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(Fail::new("The formula is nested too deeply."));
        }
        let mut a = self.and()?;
        while self.word(&["or", "atau"]) {
            a = E::Bin("OR", Box::new(a), Box::new(self.and()?));
        }
        self.depth -= 1;
        Ok(a)
    }
    fn and(&mut self) -> Res<E> {
        let mut a = self.not()?;
        while self.word(&["and", "dan"]) {
            a = E::Bin("AND", Box::new(a), Box::new(self.not()?));
        }
        Ok(a)
    }
    fn not(&mut self) -> Res<E> {
        let mut n = 0;
        while self.word(&["not", "bukan", "tidak"]) {
            n += 1;
        }
        let e = self.cmp()?;
        Ok(if n % 2 == 1 { E::Not(Box::new(e)) } else { e })
    }
    fn cmp(&mut self) -> Res<E> {
        let a = self.add()?;
        for op in ["=", "<>", "<=", ">=", "<", ">"] {
            if self.op(op) {
                return Ok(E::Bin(op, Box::new(a), Box::new(self.add()?)));
            }
        }
        Ok(a)
    }
    fn add(&mut self) -> Res<E> {
        let mut a = self.mul()?;
        loop {
            let op = if self.op("+") {
                "+"
            } else if self.op("-") {
                "-"
            } else {
                return Ok(a);
            };
            a = E::Bin(op, Box::new(a), Box::new(self.mul()?));
        }
    }
    fn mul(&mut self) -> Res<E> {
        let mut a = self.unary()?;
        loop {
            let op = if self.op("*") {
                "*"
            } else if self.op("/") {
                "/"
            } else if self.op("%") {
                "%"
            } else {
                return Ok(a);
            };
            a = E::Bin(op, Box::new(a), Box::new(self.unary()?));
        }
    }
    fn unary(&mut self) -> Res<E> {
        let mut n = 0;
        while self.op("-") {
            n += 1;
        }
        let e = self.primary()?;
        Ok(if n % 2 == 1 { E::Neg(Box::new(e)) } else { e })
    }
    fn primary(&mut self) -> Res<E> {
        let t = self.t.get(self.i).cloned().ok_or_else(|| Fail::new("The formula is incomplete."))?;
        self.i += 1;
        Ok(match t {
            T::Num(n) => E::Num(n),
            T::Str(s) => E::Str(s),
            T::Col(c) => E::Col(c),
            T::Op("(") => {
                let e = self.or()?;
                if !self.op(")") {
                    return Err(Fail::new("A closing parenthesis ) is missing."));
                }
                e
            }
            T::Id(w) => {
                if self.op("(") {
                    let mut args = Vec::new();
                    if !self.op(")") {
                        loop {
                            args.push(self.or()?);
                            if self.op(")") {
                                break;
                            }
                            if !self.op(",") {
                                return Err(Fail::new(format!("The arguments of {w}() must be separated by commas and closed with ).")));
                            }
                        }
                    }
                    E::Call(w, args)
                } else {
                    match w.as_str() {
                        "true" | "benar" => E::Bool(true),
                        "false" | "salah" => E::Bool(false),
                        "null" | "kosong" => E::Null,
                        "count" => E::Call(w, vec![]),
                        _ => {
                            return Err(Fail::new(format!(
                                "\"{w}\" is unknown. Write column names in square brackets, for example [Total]."
                            )));
                        }
                    }
                }
            }
            T::Op(o) => return Err(Fail::new(format!("\"{o}\" is in the wrong place."))),
        })
    }
}

pub fn parse(src: &str) -> Res<E> {
    if src.len() > 10_000 {
        return Err(Fail::new("The formula is too long."));
    }
    let t = lex(src)?;
    if t.is_empty() {
        return Err(Fail::new("The formula is empty."));
    }
    let mut p = P { t, i: 0, depth: 0 };
    let e = p.or()?;
    if p.i < p.t.len() {
        return Err(Fail::new("Part of the formula isn't connected. Check the operators and commas."));
    }
    Ok(e)
}

pub fn is_aggregate(name: &str) -> bool {
    matches!(
        name,
        "count" | "countif" | "sum" | "sumif" | "avg" | "min" | "max" | "distinct" | "median" | "stddev" | "share"
    )
}

pub struct Env<'a> {
    pub d: Dialect,
    pub week: WeekStart,
    pub now: NaiveDateTime,
    pub col: &'a mut dyn FnMut(&str) -> Res<(Sql, Ty)>,
}

/// Terjemahkan rumus menjadi SQL. `agg` menandakan rumus hitungan, yang kolomnya
/// wajib berada di dalam fungsi seperti sum() atau count().
pub fn compile(e: &E, env: &mut Env, agg: bool) -> Res<(Sql, Ty)> {
    Ok(match e {
        E::Num(n) => (Sql::raw(n.clone()), if n.contains('.') { Ty::Float } else { Ty::Int }),
        E::Str(s) => (Sql::bind(s.clone()), Ty::Text),
        E::Bool(b) => (Sql::raw(bool_lit(env.d, *b)), Ty::Bool),
        E::Null => (Sql::raw("NULL"), Ty::Unknown),
        E::Col(name) => {
            if agg {
                return Err(Fail::new(format!("[{name}] must be calculated first, for example sum([{name}]).")));
            }
            (env.col)(name)?
        }
        E::Neg(x) => {
            let (s, t) = compile(x, env, agg)?;
            let mut o = Sql::raw("(-");
            o.sql(&s).add(")");
            (o, t)
        }
        E::Not(x) => {
            let (s, _) = compile(x, env, agg)?;
            let mut o = Sql::raw("NOT (");
            o.sql(&s).add(")");
            (o, Ty::Bool)
        }
        E::Bin(op, a, b) => {
            // Perbandingan dengan null memakai IS NULL, seperti yang diharapkan orang.
            if matches!(*op, "=" | "<>") && (**b == E::Null || **a == E::Null) {
                let x = if **b == E::Null { a } else { b };
                let mut o = Sql::raw("(");
                o.sql(&compile(x, env, agg)?.0).add(if *op == "=" { " IS NULL)" } else { " IS NOT NULL)" });
                return Ok((o, Ty::Bool));
            }
            let (sa, ta) = compile(a, env, agg)?;
            let (sb, tb) = compile(b, env, agg)?;
            let mut o = Sql::raw("(");
            let ty = match *op {
                "/" => {
                    o.sql(&env.d.to_float(&sa)).add(" / NULLIF(").sql(&sb).add(", 0)");
                    Ty::Float
                }
                "%" => {
                    if env.d == Dialect::Postgres {
                        o.add("MOD(CAST(").sql(&sa).add(" AS NUMERIC), NULLIF(CAST(").sql(&sb).add(" AS NUMERIC), 0))");
                    } else {
                        o.sql(&sa).add(" % NULLIF(").sql(&sb).add(", 0)");
                    }
                    ta
                }
                "+" | "-" | "*" => {
                    if ta.is_temporal() || tb.is_temporal() {
                        return Err(Fail::new("To shift a date use dateadd(), and for a difference use datediff()."));
                    }
                    if ta == Ty::Text || tb == Ty::Text {
                        return Err(Fail::new("Text can't be used in calculations. To join text use concat()."));
                    }
                    o.sql(&sa).add(&format!(" {op} ")).sql(&sb);
                    if ta == Ty::Int && tb == Ty::Int { Ty::Int } else { Ty::Float }
                }
                _ => {
                    o.sql(&sa).add(&format!(" {op} ")).sql(&sb);
                    Ty::Bool
                }
            };
            o.add(")");
            (o, ty)
        }
        E::Call(name, args) => return call(name, args, env, agg),
    })
}

fn bool_lit(d: Dialect, b: bool) -> &'static str {
    match (d, b) {
        (d, true) if d.strict() => "TRUE",
        (d, false) if d.strict() => "FALSE",
        (_, true) => "1",
        (_, false) => "0",
    }
}

fn unit_arg(e: Option<&E>, f: &str) -> Res<String> {
    let known = |u: &str| {
        let u = u.to_lowercase();
        let u = match u.trim_end_matches('s') {
            "menit" => "minute",
            "jam" => "hour",
            "hari" => "day",
            "minggu" => "week",
            "bulan" => "month",
            "kuartal" => "quarter",
            "tahun" => "year",
            x => x,
        }
        .to_string();
        dates::UNITS.contains(&u.as_str()).then_some(u)
    };
    match e {
        Some(E::Str(s)) => known(s),
        None => Some("day".to_string()),
        _ => None,
    }
    .ok_or_else(|| Fail::new(format!("The unit for {f}() must be one of \"minute\", \"hour\", \"day\", \"week\", \"month\", \"quarter\", \"year\".")))
}

fn call(name: &str, args: &[E], env: &mut Env, agg: bool) -> Res<(Sql, Ty)> {
    let d = env.d;
    let n = args.len();
    let want = |lo: usize, hi: usize| -> Res<()> {
        if n < lo || n > hi {
            let range = if lo == hi { format!("{lo}") } else { format!("{lo} to {hi}") };
            return Err(Fail::new(format!("{name}() takes {range} arguments, not {n}.")));
        }
        Ok(())
    };

    if is_aggregate(name) && (agg || !matches!(name, "min" | "max")) {
        if !agg {
            return Err(Fail::new(format!("{name}() can only be used in Summarize, not on single rows.")));
        }
        let mut o = Sql::new();
        let mut inner = |i: usize| compile(&args[i], env, false);
        let ty = match name {
            "count" => {
                want(0, 1)?;
                if n == 0 {
                    o.add("COUNT(*)");
                } else {
                    o.add("COUNT(").sql(&inner(0)?.0).add(")");
                }
                Ty::Int
            }
            "countif" => {
                want(1, 1)?;
                o.add("COUNT(CASE WHEN ").sql(&inner(0)?.0).add(" THEN 1 END)");
                Ty::Int
            }
            "sumif" => {
                want(2, 2)?;
                let (x, t) = inner(0)?;
                o.add("SUM(CASE WHEN ").sql(&inner(1)?.0).add(" THEN ").sql(&x).add(" END)");
                t
            }
            "share" => {
                want(1, 1)?;
                o.add("AVG(CASE WHEN ").sql(&inner(0)?.0).add(" THEN 1.0 ELSE 0.0 END)");
                Ty::Float
            }
            _ => {
                want(1, 1)?;
                let (x, t) = inner(0)?;
                return aggregate(d, name, &x, t);
            }
        };
        return Ok((o, ty));
    }

    let mut a: Vec<(Sql, Ty)> = Vec::with_capacity(n);
    let lazy_units = matches!(name, "datediff" | "dateadd" | "datetrunc");
    for (i, x) in args.iter().enumerate() {
        if lazy_units && i + 1 == n && matches!(x, E::Str(_)) && i > 0 {
            break;
        }
        a.push(compile(x, env, agg)?);
    }
    let f1 = |f: &str, x: &Sql| {
        let mut o = Sql::raw(format!("{f}("));
        o.sql(x).add(")");
        o
    };
    let text = |x: &Sql| if d.strict() { d.to_text(x) } else { x.clone() };

    Ok(match name {
        "abs" => {
            want(1, 1)?;
            (f1("ABS", &a[0].0), a[0].1)
        }
        "ceil" | "floor" => {
            want(1, 1)?;
            (f1(&name.to_uppercase(), &a[0].0), Ty::Int)
        }
        "round" => {
            want(1, 2)?;
            let digits = match args.get(1) {
                None => 0,
                Some(E::Num(k)) => k.parse::<i32>().map_err(|_| Fail::new("The number of decimals in round() must be a whole number."))?,
                _ => return Err(Fail::new("The number of decimals in round() must be a whole number.")),
            };
            let mut o = Sql::raw("ROUND(");
            if d == Dialect::Postgres {
                o.add("CAST(").sql(&a[0].0).add(" AS NUMERIC)");
            } else {
                o.sql(&a[0].0);
            }
            o.add(&format!(", {digits})"));
            (o, Ty::Float)
        }
        "sqrt" | "exp" | "ln" | "log" => {
            want(1, 1)?;
            let f = match (name, d) {
                ("log", Dialect::Postgres) => "LOG",
                ("log", _) => "LOG10",
                ("ln", _) => "LN",
                ("exp", _) => "EXP",
                _ => "SQRT",
            };
            (f1(f, &d.to_float(&a[0].0)), Ty::Float)
        }
        "power" => {
            want(2, 2)?;
            let mut o = Sql::raw("POWER(");
            o.sql(&d.to_float(&a[0].0)).add(", ").sql(&a[1].0).add(")");
            (o, Ty::Float)
        }
        "min" | "max" => {
            want(2, 20)?;
            let f = match (d, name) {
                (Dialect::Sqlite, "min") => "MIN",
                (Dialect::Sqlite, _) => "MAX",
                (_, "min") => "LEAST",
                _ => "GREATEST",
            };
            let mut o = Sql::raw(format!("{f}("));
            o.sql(&Sql::join(&a.iter().map(|x| x.0.clone()).collect::<Vec<_>>(), ", ")).add(")");
            (o, a[0].1)
        }
        "concat" => {
            want(1, 50)?;
            let mut o = Sql::new();
            if d == Dialect::Sqlite {
                o.add("(");
            } else {
                o.add("CONCAT(");
            }
            for (i, (x, _)) in a.iter().enumerate() {
                if i > 0 {
                    o.add(if d == Dialect::Sqlite { " || " } else { ", " });
                }
                o.add("COALESCE(").sql(&d.to_text(x)).add(", '')");
            }
            o.add(")");
            (o, Ty::Text)
        }
        "upper" | "lower" | "trim" | "ltrim" | "rtrim" => {
            want(1, 1)?;
            (f1(&name.to_uppercase(), &text(&a[0].0)), Ty::Text)
        }
        "length" => {
            want(1, 1)?;
            (f1(if d == Dialect::Mysql { "CHAR_LENGTH" } else { "LENGTH" }, &text(&a[0].0)), Ty::Int)
        }
        "substring" => {
            want(2, 3)?;
            let mut o = Sql::raw("SUBSTR(");
            o.sql(&text(&a[0].0)).add(", ").sql(&a[1].0);
            if n == 3 {
                o.add(", ").sql(&a[2].0);
            }
            o.add(")");
            (o, Ty::Text)
        }
        "left" | "right" => {
            want(2, 2)?;
            let mut o = Sql::new();
            match (d, name) {
                (Dialect::Sqlite, "left") => o.add("SUBSTR(").sql(&a[0].0).add(", 1, ").sql(&a[1].0).add(")"),
                (Dialect::Sqlite, _) => o.add("SUBSTR(").sql(&a[0].0).add(", -(").sql(&a[1].0).add("))"),
                _ => {
                    let f = name.to_uppercase();
                    o.add(&format!("{f}(")).sql(&text(&a[0].0)).add(", ").sql(&a[1].0).add(")")
                }
            };
            (o, Ty::Text)
        }
        "replace" => {
            want(3, 3)?;
            let mut o = Sql::raw("REPLACE(");
            o.sql(&text(&a[0].0)).add(", ").sql(&text(&a[1].0)).add(", ").sql(&text(&a[2].0)).add(")");
            (o, Ty::Text)
        }
        "contains" | "startswith" | "endswith" => {
            want(2, 2)?;
            let E::Str(needle) = &args[1] else {
                return Err(Fail::new(format!("The second argument of {name}() must be text in quotation marks.")));
            };
            let k = like_escape(needle);
            let p = match name {
                "contains" => format!("%{k}%"),
                "startswith" => format!("{k}%"),
                _ => format!("%{k}"),
            };
            let mut o = Sql::raw("(");
            o.sql(&d.like(&text(&a[0].0), &p, false)).add(")");
            (o, Ty::Bool)
        }
        "isnull" | "notnull" => {
            want(1, 1)?;
            let mut o = Sql::raw("(");
            o.sql(&a[0].0).add(if name == "isnull" { " IS NULL)" } else { " IS NOT NULL)" });
            (o, Ty::Bool)
        }
        "isempty" | "notempty" => {
            want(1, 1)?;
            let x = text(&a[0].0);
            let mut o = Sql::raw("(");
            if name == "isempty" {
                o.sql(&a[0].0).add(" IS NULL OR ").sql(&x).add(" = '')");
            } else {
                o.sql(&a[0].0).add(" IS NOT NULL AND ").sql(&x).add(" <> '')");
            }
            (o, Ty::Bool)
        }
        "between" => {
            want(3, 3)?;
            let mut o = Sql::raw("(");
            o.sql(&a[0].0).add(" BETWEEN ").sql(&a[1].0).add(" AND ").sql(&a[2].0).add(")");
            (o, Ty::Bool)
        }
        "in" => {
            want(2, 200)?;
            let mut o = Sql::raw("(");
            o.sql(&a[0].0)
                .add(" IN (")
                .sql(&Sql::join(&a[1..].iter().map(|x| x.0.clone()).collect::<Vec<_>>(), ", "))
                .add("))");
            (o, Ty::Bool)
        }
        "coalesce" => {
            want(1, 50)?;
            let mut o = Sql::raw("COALESCE(");
            o.sql(&Sql::join(&a.iter().map(|x| x.0.clone()).collect::<Vec<_>>(), ", ")).add(")");
            (o, a.iter().map(|x| x.1).find(|t| *t != Ty::Unknown).unwrap_or(Ty::Unknown))
        }
        "if" | "case" => {
            want(2, 200)?;
            let mut o = Sql::raw("CASE");
            let mut i = 0;
            while i + 1 < n {
                o.add(" WHEN ").sql(&a[i].0).add(" THEN ").sql(&a[i + 1].0);
                i += 2;
            }
            if i < n {
                o.add(" ELSE ").sql(&a[i].0);
            }
            o.add(" END");
            let results = (0..n).filter(|i| i % 2 == 1 || *i + 1 == n).map(|i| a[i].1);
            let mut ty = Ty::Unknown;
            for t in results {
                ty = match (ty, t) {
                    (Ty::Unknown, t) => t,
                    (Ty::Int, Ty::Float) | (Ty::Float, Ty::Int) => Ty::Float,
                    (k, _) => k,
                };
            }
            (o, ty)
        }
        "today" => {
            want(0, 0)?;
            (cast_moment(d, &env.now.format("%Y-%m-%d").to_string(), "date"), Ty::Date)
        }
        "now" => {
            want(0, 0)?;
            (cast_moment(d, &env.now.format("%Y-%m-%d %H:%M:%S").to_string(), "timestamp"), Ty::Datetime)
        }
        "year" | "quarter" | "month" | "day" | "weekday" | "hour" | "minute" => {
            want(1, 1)?;
            let part = match name {
                "year" => "year_num",
                "quarter" => "quarter_of_year",
                "month" => "month_of_year",
                "day" => "day_of_month",
                "weekday" => "day_of_week",
                "hour" => "hour_of_day",
                _ => "minute_of_hour",
            };
            (d.extract(part, &a[0].0).ok_or_else(|| Fail::new("Unknown part of time."))?, Ty::Int)
        }
        "datetrunc" => {
            want(2, 2)?;
            let u = unit_arg(args.get(1), name)?;
            let ty = if matches!(u.as_str(), "minute" | "hour") { Ty::Datetime } else { Ty::Date };
            (d.trunc(&u, &a[0].0, env.week).ok_or_else(|| Fail::new("Unknown time unit."))?, ty)
        }
        "dateadd" => {
            want(2, 3)?;
            let u = unit_arg(args.get(2), name)?;
            date_add(d, &a[0].0, a[0].1, &a[1].0, &u)
        }
        "datediff" => {
            want(2, 3)?;
            let u = unit_arg(args.get(2), name)?;
            (date_diff(d, &a[0].0, &a[1].0, &u), Ty::Int)
        }
        _ => return Err(Fail::new(format!("The function {name}() is unknown."))),
    })
}

fn cast_moment(d: Dialect, v: &str, pg: &str) -> Sql {
    if d.strict() {
        let mut o = Sql::raw("CAST(");
        o.val(v).add(&format!(" AS {pg})"));
        o
    } else {
        Sql::bind(v)
    }
}

pub fn aggregate(d: Dialect, name: &str, x: &Sql, t: Ty) -> Res<(Sql, Ty)> {
    let wrap = |f: &str| {
        let mut o = Sql::raw(format!("{f}("));
        o.sql(x).add(")");
        o
    };
    let number = |t: Ty| {
        if t.is_number() || t == Ty::Unknown || t == Ty::Other { Ok(()) } else { Err(Fail::new(format!("{name}() needs a number column."))) }
    };
    Ok(match name {
        "sum" => {
            number(t)?;
            (wrap("SUM"), t)
        }
        "avg" => {
            number(t)?;
            (wrap("AVG"), Ty::Float)
        }
        "min" => (wrap("MIN"), t),
        "max" => (wrap("MAX"), t),
        "count" => (wrap("COUNT"), Ty::Int),
        "distinct" => {
            let mut o = Sql::raw("COUNT(DISTINCT ");
            o.sql(x).add(")");
            (o, Ty::Int)
        }
        "median" => {
            number(t)?;
            match d {
                Dialect::Sqlite | Dialect::Duckdb => (wrap("median"), Ty::Float),
                Dialect::Postgres => {
                    let mut o = Sql::raw("PERCENTILE_CONT(0.5) WITHIN GROUP (ORDER BY ");
                    o.sql(x).add(")");
                    (o, Ty::Float)
                }
                Dialect::Mysql => return Err(Fail::new("MySQL doesn't have a median function yet.")),
            }
        }
        "stddev" => {
            number(t)?;
            (wrap("STDDEV_POP"), Ty::Float)
        }
        _ => return Err(Fail::new(format!("The calculation \"{name}\" is unknown."))),
    })
}

fn date_add(d: Dialect, x: &Sql, t: Ty, n: &Sql, unit: &str) -> (Sql, Ty) {
    let (mult, base) = match unit {
        "week" => (7, "day"),
        "quarter" => (3, "month"),
        u => (1, u),
    };
    let keep_date = t == Ty::Date && !matches!(unit, "minute" | "hour");
    let mut k = Sql::raw("(");
    k.sql(n).add(&if mult == 1 { ")".to_string() } else { format!(") * {mult}") });
    let mut o = Sql::new();
    match d {
        Dialect::Sqlite => {
            o.add(if keep_date { "date(" } else { "datetime(" }).sql(x).add(", (").sql(&k).add(&format!(") || ' {base}s')"));
        }
        Dialect::Postgres | Dialect::Duckdb => {
            if keep_date {
                o.add("CAST(");
            }
            o.add("(").sql(x).add(" + (").sql(&k).add(&format!(") * INTERVAL '1 {base}')"));
            if keep_date {
                o.add(" AS date)");
            }
        }
        Dialect::Mysql => {
            o.add("DATE_ADD(").sql(x).add(", INTERVAL (").sql(&k).add(&format!(") {})", base.to_uppercase()));
        }
    }
    (o, if keep_date { Ty::Date } else { Ty::Datetime })
}

fn date_diff(d: Dialect, a: &Sql, b: &Sql, unit: &str) -> Sql {
    let mut o = Sql::new();
    let ex = |p: &str, x: &Sql| d.extract(p, x).unwrap_or_default();
    match unit {
        "month" | "quarter" | "year" => {
            let (mul, part) = match unit {
                "month" => (12, "month_of_year"),
                "quarter" => (4, "quarter_of_year"),
                _ => (1, ""),
            };
            o.add("((").sql(&ex("year_num", b)).add(" - ").sql(&ex("year_num", a)).add(&format!(") * {mul}"));
            if !part.is_empty() {
                o.add(" + ").sql(&ex(part, b)).add(" - ").sql(&ex(part, a));
            }
            o.add(")");
        }
        "day" | "week" => {
            let mut days = Sql::new();
            match d {
                Dialect::Sqlite => {
                    days.add("CAST(julianday(date(").sql(b).add(")) - julianday(date(").sql(a).add(")) AS INTEGER)");
                }
                Dialect::Postgres | Dialect::Duckdb => {
                    days.add("(CAST(").sql(b).add(" AS date) - CAST(").sql(a).add(" AS date))");
                }
                Dialect::Mysql => {
                    days.add("DATEDIFF(").sql(b).add(", ").sql(a).add(")");
                }
            }
            if unit == "week" {
                o.add("(").sql(&days).add(match d {
                    Dialect::Mysql => " DIV 7)",
                    // Di DuckDB garis miring tunggal selalu menghasilkan pecahan.
                    Dialect::Duckdb => " // 7)",
                    _ => " / 7)",
                });
            } else {
                o = days;
            }
        }
        _ => {
            let secs = if unit == "hour" { 3600 } else { 60 };
            match d {
                Dialect::Sqlite => {
                    o.add("(CAST(ROUND((julianday(").sql(b).add(") - julianday(").sql(a).add(&format!(")) * 86400.0) AS INTEGER) / {secs})"));
                }
                Dialect::Postgres => {
                    o.add("CAST(TRUNC(EXTRACT(EPOCH FROM (CAST(").sql(b).add(" AS timestamp) - CAST(").sql(a).add(&format!(" AS timestamp))) / {secs}) AS bigint)"));
                }
                Dialect::Duckdb => {
                    o.add(&format!("date_sub('{unit}', CAST(")).sql(a).add(" AS timestamp), CAST(").sql(b).add(" AS timestamp))");
                }
                Dialect::Mysql => {
                    o.add(&format!("TIMESTAMPDIFF({}, ", unit.to_uppercase())).sql(a).add(", ").sql(b).add(")");
                }
            }
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sql(src: &str, d: Dialect, agg: bool) -> Res<String> {
        let mut col = |n: &str| -> Res<(Sql, Ty)> {
            match n {
                "Total" | "Jumlah" => Ok((Sql::raw(d.ident(&n.to_lowercase())), Ty::Int)),
                "Nama" => Ok((Sql::raw(d.ident("nama")), Ty::Text)),
                "Waktu" => Ok((Sql::raw(d.ident("waktu")), Ty::Datetime)),
                _ => Err(Fail::new(format!("Column [{n}] was not found."))),
            }
        };
        let now = dates::parse_moment("2024-05-06 07:08:09").unwrap().0;
        let mut env = Env { d, week: WeekStart::Monday, now, col: &mut col };
        compile(&parse(src)?, &mut env, agg).map(|(s, _)| s.inline(d))
    }

    #[test]
    fn precedence_matches_arithmetic() {
        assert_eq!(sql("[Total] + 2 * 3", Dialect::Sqlite, false).unwrap(), "(\"total\" + (2 * 3))");
        assert_eq!(sql("([Total] + 2) * 3", Dialect::Sqlite, false).unwrap(), "((\"total\" + 2) * 3)");
        assert_eq!(sql("-[Total] - -1", Dialect::Sqlite, false).unwrap(), "((-\"total\") - (-1))");
    }

    #[test]
    fn division_never_truncates_or_crashes_on_zero() {
        assert_eq!(
            sql("[Total] / [Jumlah]", Dialect::Postgres, false).unwrap(),
            "(CAST(\"total\" AS DOUBLE PRECISION) / NULLIF(\"jumlah\", 0))"
        );
    }

    #[test]
    fn text_stays_data() {
        let s = sql("contains([Nama], \"50%' OR 1=1\")", Dialect::Sqlite, false).unwrap();
        assert_eq!(s, "(\"nama\" LIKE '%50!%'' OR 1=1%' ESCAPE '!')");
    }

    #[test]
    fn aggregates_and_row_columns_do_not_mix() {
        assert_eq!(sql("sum([Total]) / count()", Dialect::Sqlite, true).unwrap(), "(CAST(SUM(\"total\") AS REAL) / NULLIF(COUNT(*), 0))");
        assert!(sql("[Total] + count()", Dialect::Sqlite, true).is_err());
        assert!(sql("sum([Total])", Dialect::Sqlite, false).is_err());
        assert!(sql("sum(sum([Total]))", Dialect::Sqlite, true).is_err());
        assert!(sql("sum([Nama])", Dialect::Sqlite, true).is_err());
    }

    #[test]
    fn indonesian_words_and_comparisons() {
        assert_eq!(
            sql("[Total] > 5 dan tidak ([Nama] = \"x\" atau [Nama] = null)", Dialect::Sqlite, false).unwrap(),
            "((\"total\" > 5) AND NOT (((\"nama\" = 'x') OR (\"nama\" IS NULL))))"
        );
    }

    #[test]
    fn broken_formulas_explain_themselves() {
        for bad in ["", "[Total", "[Total] +", "\"abc", "foo", "foo(1)", "round([Total], [Jumlah])", "[Total] [Jumlah]", "(1", "1)", "$"] {
            assert!(sql(bad, Dialect::Sqlite, false).is_err(), "should be rejected: {bad}");
        }
        assert!(parse(&"(".repeat(5000)).is_err());
        assert!(sql("[Waktu] + 1", Dialect::Sqlite, false).unwrap_err().message.contains("dateadd"));
    }
}
