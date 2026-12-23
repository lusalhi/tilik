//! Penyusun SQL dari kueri visual.
use super::expr::{self, Env};
use super::native;
use super::sql::{Dialect, Sql, Use, WeekStart, like_escape};
use super::{Ask, Bin, CardDef, ColRef, Filter, Group, Query, Source, dates};
use crate::types::{Fail, Field, Meta, OutCol, Res, Table, Ty};
use chrono::NaiveDateTime;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const MAX_NESTING: u8 = 6;

pub struct Ctx<'a> {
    pub meta: &'a Meta,
    pub d: Dialect,
    pub now: NaiveDateTime,
    pub week: WeekStart,
    pub card: &'a dyn Fn(i64) -> Res<CardDef>,
}

pub struct Compiled {
    pub sql: Sql,
    pub cols: Vec<OutCol>,
}

#[derive(Clone)]
pub struct ColX {
    pub sql: Sql,
    pub ty: Ty,
    pub label: String,
    pub name: String,
    pub field: Option<Field>,
    pub semantic: Option<String>,
    /// Tipe asli kolomnya di database. Kosong kalau bukan kolom tabel langsung.
    pub db_type: String,
}

impl ColX {
    fn shape(&self, d: Dialect, how: Use) -> Sql {
        let s = d.shape(&self.sql, &self.db_type, how);
        if how == Use::Key { d.short(&s, self.ty) } else { s }
    }
}

enum Rel {
    Table(Arc<Table>),
    Sub { sql: Sql, cols: Vec<OutCol> },
}

struct Joined {
    key: String,
    alias: String,
    rel: Rel,
    kind: &'static str,
    on: Sql,
}

struct Implied {
    via: i64,
    join: Option<String>,
    alias: String,
    table: Arc<Table>,
    on: Sql,
}

struct Builder<'a> {
    ctx: &'a Ctx<'a>,
    q: &'a Query,
    alias: String,
    rel: Rel,
    joins: Vec<Joined>,
    implied: Vec<Implied>,
    used: HashSet<String>,
    stack: Vec<String>,
}

pub fn bucket_label(b: &str) -> &'static str {
    match b {
        "minute" => "minute",
        "hour" => "hour",
        "day" => "day",
        "week" => "week",
        "month" => "month",
        "quarter" => "quarter",
        "year" => "year",
        "minute_of_hour" => "minute of hour",
        "hour_of_day" => "hour of day",
        "day_of_week" => "day of week",
        "day_of_month" => "day of month",
        "month_of_year" => "month of year",
        "quarter_of_year" => "quarter of year",
        _ => "time",
    }
}

pub fn is_extract(b: &str) -> bool {
    b.contains("_of_")
}

pub fn unique(used: &mut HashSet<String>, want: &str) -> String {
    let base: String = if want.trim().is_empty() { "column".into() } else { want.trim().chars().take(55).collect() };
    let mut name = base.clone();
    let mut i = 2;
    while !used.insert(name.to_lowercase()) {
        name = format!("{base}_{i}");
        i += 1;
    }
    name
}

/// Nama untuk ditulis di dalam SQL. Sebelum versi 12.2, nama di Oracle paling panjang 30 byte.
fn unique_in(d: Dialect, used: &mut HashSet<String>, want: &str) -> String {
    if d != Dialect::Oracle {
        return unique(used, want);
    }
    let cut = |s: &str, max: usize| s[..s.floor_char_boundary(max)].trim_end().to_string();
    let base = if want.trim().is_empty() { "column".into() } else { cut(want.trim(), 30) };
    let mut name = base.clone();
    let mut i = 2;
    while !used.insert(name.to_lowercase()) {
        let tail = format!("_{i}");
        name = cut(&base, 30 - tail.len()) + &tail;
        i += 1;
    }
    name
}

/// Nama hasil penjumlahan.
pub fn sum_label(column: &str) -> String {
    format!("Sum of {column}")
}

/// Kelompok untuk total berjalan. Yang pertama jadi urutannya, sisanya memecah totalnya.
/// Urutannya waktu dengan satuan terhalus. Kalau tidak ada kelompok waktu, kelompok terakhir.
fn running_order(groups: &[(Sql, OutCol)]) -> Vec<Sql> {
    let rank = |c: &OutCol| {
        Some(match (c.bucket.as_deref(), c.ty) {
            (Some("minute"), _) => 1,
            (Some("minute_of_hour"), _) => 2,
            (Some("hour"), _) => 3,
            (Some("hour_of_day"), _) => 4,
            (Some("day"), _) | (None, Ty::Date) => 5,
            (Some("day_of_week"), _) => 6,
            (Some("day_of_month"), _) => 7,
            (Some("week"), _) => 9,
            (Some("month"), _) => 11,
            (Some("month_of_year"), _) => 12,
            (Some("quarter"), _) => 13,
            (Some("quarter_of_year"), _) => 14,
            (Some("year"), _) => 15,
            (None, Ty::Datetime | Ty::Time) => 0,
            _ => return None,
        })
    };
    let axis = groups.iter().enumerate().filter_map(|(i, g)| Some((rank(&g.1)?, i))).min().map_or(groups.len().saturating_sub(1), |x| x.1);
    let mut out: Vec<Sql> = groups.iter().map(|g| g.0.clone()).collect();
    if axis > 0 {
        let first = out.remove(axis);
        out.insert(0, first);
    }
    out
}

/// Lebar kelompok yang enak dibaca: 1, 1.25, 2, 2.5, 3, 5, 7.5 dikali pangkat sepuluh.
pub fn nice_width(span: f64, count: f64, whole: bool) -> f64 {
    if !(span.is_finite() && span > 0.0) {
        return 1.0;
    }
    let raw = span / count.max(1.0);
    let mag = 10f64.powf(raw.log10().floor());
    // Bilangan bulat tidak dibagi ke rentang pecahan seperti 12,5.
    let fits = |w: &f64| *w >= raw * 0.999_999 && (!whole || w.fract() == 0.0);
    let w = [1.0, 1.25, 2.0, 2.5, 3.0, 5.0, 7.5, 10.0].iter().map(|s| s * mag).find(fits).unwrap_or(10.0 * mag);
    if whole { w.round().max(1.0) } else { w }
}

fn table_sql(d: Dialect, t: &Table) -> String {
    match &t.schema {
        Some(s) if !s.is_empty() => format!("{}.{}", d.ident(s), d.ident(&t.name)),
        _ => d.ident(&t.name),
    }
}

fn ref_json(r: &ColRef) -> Value {
    serde_json::to_value(r).unwrap_or(Value::Null)
}

pub fn compile(q: &Query, ctx: &Ctx, cap: Option<u64>, depth: u8) -> Res<Compiled> {
    if depth > MAX_NESTING {
        return Err(Fail::new("These questions refer to each other too deeply."));
    }
    let mut used = HashSet::new();
    let (rel, alias) = relation(&q.source, ctx, q.db, depth, &mut used, None)?;
    let mut b = Builder { ctx, q, alias, rel, joins: vec![], implied: vec![], used, stack: vec![] };
    for j in &q.joins {
        b.add_join(j, depth)?;
    }
    b.build(cap)
}

fn relation(s: &Source, ctx: &Ctx, db: i64, depth: u8, used: &mut HashSet<String>, alias: Option<&str>) -> Res<(Rel, String)> {
    match s {
        Source::Table(id) => {
            let t = ctx.meta.table(*id).ok_or_else(|| Fail::not_found("The table"))?.clone();
            if t.db_id != db {
                return Err(Fail::new("The table comes from another database."));
            }
            let a = unique_in(ctx.d, used, alias.unwrap_or(&t.name));
            Ok((Rel::Table(t), a))
        }
        Source::Card(id) => {
            let c = (ctx.card)(*id)?;
            if c.ask.db() != db {
                return Err(Fail::new("The source question uses another database."));
            }
            let (sql, cols) = match &c.ask {
                Ask::Query(inner) => {
                    let x = compile(inner, ctx, None, depth + 1)?;
                    (x.sql, x.cols)
                }
                Ask::Native(n) => {
                    if c.cols.is_empty() {
                        return Err(Fail::new(format!("Run and save \"{}\" first so its columns are known.", c.name)));
                    }
                    (native::expand(n, &HashMap::new(), ctx)?, c.cols.clone())
                }
            };
            let a = unique_in(ctx.d, used, alias.unwrap_or(&c.name));
            Ok((Rel::Sub { sql, cols }, a))
        }
    }
}

impl<'a> Builder<'a> {
    fn d(&self) -> Dialect {
        self.ctx.d
    }

    fn add_join(&mut self, j: &super::Join, depth: u8) -> Res<()> {
        if self.joins.iter().any(|x| x.key == j.alias) || j.alias.trim().is_empty() {
            return Err(Fail::new("Joined table names must be filled in and unique."));
        }
        let (rel, alias) = relation(&j.source, self.ctx, self.q.db, depth, &mut self.used, Some(&j.alias))?;
        let kind = match j.kind.as_str() {
            "left" => "LEFT JOIN",
            "inner" => "INNER JOIN",
            "right" => "RIGHT JOIN",
            "full" if self.d() == Dialect::Mysql => {
                return Err(Fail::new("MySQL doesn't support full joins."));
            }
            "full" => "FULL JOIN",
            _ => return Err(Fail::new("Unknown join type.")),
        };
        if j.on.is_empty() {
            return Err(Fail::new("Pick the columns that connect the two tables."));
        }
        self.joins.push(Joined { key: j.alias.clone(), alias, rel, kind, on: Sql::new() });
        let mut on = Vec::new();
        for c in &j.on {
            let l = self.col(&c.left)?;
            let r = self.col(&ColRef { join: Some(j.alias.clone()), ..c.right.clone() })?;
            let mut s = Sql::new();
            s.sql(&l.sql).add(" = ").sql(&r.sql);
            on.push(s);
        }
        if let Some(last) = self.joins.last_mut() {
            last.on = Sql::join(&on, " AND ");
        }
        Ok(())
    }

    fn field_col(&self, alias: &str, f: &Field, prefix: Option<&str>) -> ColX {
        let d = self.d();
        let mut sql = Sql::raw(format!("{}.{}", d.ident(alias), d.ident(&f.name)));
        let mut ty = f.ty;
        let mut db_type = f.db_type.clone();
        if let Some(c) = f.coerce.as_deref().and_then(|how| d.coerce(how, &sql)) {
            sql = c;
            ty = Ty::Datetime;
            db_type.clear();
        }
        ColX {
            sql,
            ty,
            label: match prefix {
                Some(p) => format!("{p} → {}", f.label),
                None => f.label.clone(),
            },
            name: f.name.clone(),
            field: Some(f.clone()),
            semantic: f.semantic.clone(),
            db_type,
        }
    }

    fn sub_col(&self, alias: &str, cols: &[OutCol], name: &str, prefix: Option<&str>) -> Res<ColX> {
        let c = cols
            .iter()
            .find(|c| c.name == name)
            .or_else(|| cols.iter().find(|c| c.name.eq_ignore_ascii_case(name) || c.label.eq_ignore_ascii_case(name)))
            .ok_or_else(|| Fail::new(format!("Column \"{name}\" no longer exists in the source question.")))?;
        let d = self.d();
        Ok(ColX {
            sql: Sql::raw(format!("{}.{}", d.ident(alias), d.ident(&c.name))),
            ty: c.ty,
            label: match prefix {
                Some(p) => format!("{p} → {}", c.label),
                None => c.label.clone(),
            },
            name: c.name.clone(),
            field: None,
            semantic: c.semantic.clone().filter(|s| !matches!(s.as_str(), "pk" | "fk")),
            db_type: String::new(),
        })
    }

    /// Tabel di seberang relasi, digabung otomatis satu kali saja.
    fn imply(&mut self, via: i64, join: Option<&String>) -> Res<(String, Arc<Table>, String)> {
        if let Some(x) = self.implied.iter().find(|x| x.via == via && x.join.as_ref() == join) {
            return Ok((x.alias.clone(), x.table.clone(), x.table.label.clone()));
        }
        let from = self.col(&ColRef { field: Some(via), join: join.cloned(), ..Default::default() })?;
        let fk = from.field.as_ref().and_then(|f| f.fk_field).ok_or_else(|| Fail::new(format!("Column {} is not linked to another table.", from.label)))?;
        let (t, target) = self.ctx.meta.field(fk).ok_or_else(|| Fail::not_found("The related table"))?;
        let (t, target) = (t.clone(), target.clone());
        let alias = unique_in(self.ctx.d, &mut self.used, &format!("{}_{}", t.name, from.name));
        let d = self.d();
        let mut on = Sql::new();
        on.sql(&from.sql).add(&format!(" = {}.{}", d.ident(&alias), d.ident(&target.name)));
        let label = t.label.clone();
        self.implied.push(Implied { via, join: join.cloned(), alias: alias.clone(), table: t.clone(), on });
        Ok((alias, t, label))
    }

    pub fn col(&mut self, r: &ColRef) -> Res<ColX> {
        if let Some(name) = &r.custom {
            return self.custom(name);
        }
        if let (Some(fid), Some(via)) = (r.field, r.via) {
            let (alias, t, label) = self.imply(via, r.join.as_ref())?;
            let f = t.field(fid).ok_or_else(|| Fail::not_found("The column"))?;
            return Ok(self.field_col(&alias, f, Some(&label)));
        }
        let (rel, alias, prefix) = match &r.join {
            None => (&self.rel, self.alias.as_str(), None),
            Some(k) => {
                let j = self.joins.iter().find(|j| &j.key == k).ok_or_else(|| Fail::new(format!("The joined table \"{k}\" no longer exists.")))?;
                (&j.rel, j.alias.as_str(), Some(j.key.as_str()))
            }
        };
        match (rel, r.field, &r.src) {
            (Rel::Table(t), Some(id), _) => {
                let f = t.field(id).ok_or_else(|| Fail::new(format!("That column doesn't exist in table {}.", t.label)))?;
                Ok(self.field_col(alias, f, prefix))
            }
            (Rel::Sub { cols, .. }, _, Some(name)) => self.sub_col(alias, cols, name, prefix),
            _ => Err(Fail::new("The column reference is incomplete.")),
        }
    }

    fn custom(&mut self, name: &str) -> Res<ColX> {
        let c = self.q.custom.iter().find(|c| c.name.eq_ignore_ascii_case(name)).ok_or_else(|| Fail::new(format!("The custom column \"{name}\" no longer exists.")))?.clone();
        if self.stack.iter().any(|s| s.eq_ignore_ascii_case(name)) {
            return Err(Fail::new(format!("The custom column \"{name}\" refers to itself.")));
        }
        self.stack.push(c.name.clone());
        let out = self.expression(&c.expr, false);
        self.stack.pop();
        let (sql, ty) = out.map_err(|e| Fail { message: format!("Custom column \"{}\": {}", c.name, e.message), ..e })?;
        Ok(ColX { sql: self.d().value(sql), ty, label: c.name.clone(), name: c.name, field: None, semantic: None, db_type: String::new() })
    }

    fn expression(&mut self, src: &str, agg: bool) -> Res<(Sql, Ty)> {
        let e = expr::parse(src)?;
        let (d, week, now) = (self.ctx.d, self.ctx.week, self.ctx.now);
        let mut col = |n: &str| self.by_name(n).map(|c| (c.shape(d, Use::Formula), c.ty));
        expr::compile(&e, &mut Env { d, week, now, col: &mut col }, agg)
    }

    /// Cari kolom dari nama yang ditulis di rumus: `[Total]` atau `[Menu → Kategori]`.
    fn by_name(&mut self, name: &str) -> Res<ColX> {
        let same = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
        let in_custom = self.q.custom.iter().find(|c| same(&c.name, name)).map(|c| c.name.clone());
        let shadowed = in_custom.as_ref().is_some_and(|c| self.stack.iter().any(|s| s == c));
        if let Some(c) = in_custom.filter(|_| !shadowed) {
            return self.custom(&c);
        }
        let find = |rel: &Rel, n: &str| -> Option<ColRef> {
            match rel {
                Rel::Table(t) => t
                    .fields
                    .iter()
                    .find(|f| same(&f.label, n))
                    .or_else(|| t.fields.iter().find(|f| same(&f.name, n)))
                    .map(|f| ColRef { field: Some(f.id), ..Default::default() }),
                Rel::Sub { cols, .. } => cols
                    .iter()
                    .find(|c| same(&c.label, n) || same(&c.name, n))
                    .map(|c| ColRef { src: Some(c.name.clone()), ..Default::default() }),
            }
        };
        if let Some(r) = find(&self.rel, name) {
            return self.col(&r);
        }
        let parts = name.split_once('→').or_else(|| name.split_once("->")).or_else(|| name.split_once('.'));
        if let Some((left, right)) = parts {
            if let Some(j) = self.joins.iter().find(|j| same(&j.key, left)) {
                if let Some(r) = find(&j.rel, right) {
                    let key = j.key.clone();
                    return self.col(&ColRef { join: Some(key), ..r });
                }
            }
            if let Rel::Table(t) = &self.rel {
                let hit = t.fields.iter().find_map(|f| {
                    let (tt, _) = self.ctx.meta.field(f.fk_field?)?;
                    if !same(&tt.label, left) && !same(&tt.name, left) && !same(&f.label, left) {
                        return None;
                    }
                    let target = tt.fields.iter().find(|x| same(&x.label, right) || same(&x.name, right))?;
                    Some(ColRef { field: Some(target.id), via: Some(f.id), ..Default::default() })
                });
                if let Some(r) = hit {
                    return self.col(&r);
                }
            }
        }
        if shadowed {
            return Err(Fail::new(format!("[{name}] refers to itself.")));
        }
        Err(Fail::new(format!("Column [{name}] was not found.")))
    }

    fn filter(&mut self, f: &Filter) -> Res<Sql> {
        if let Some(e) = &f.expr {
            let (s, t) = self.expression(e, false)?;
            if t != Ty::Bool && t != Ty::Unknown {
                return Err(Fail::new("A filter formula must return true or false, for example [Total] > 100."));
            }
            return Ok(self.d().check(s));
        }
        let c = self.col(f.col.as_ref().ok_or_else(|| Fail::new("The filter has no column yet."))?)?;
        condition(self.ctx, &c, &f.op, &f.args)
    }

    fn group(&mut self, g: &Group) -> Res<(Sql, OutCol)> {
        let c = self.col(&g.col)?;
        let key = c.shape(self.d(), Use::Key);
        let mut out = OutCol {
            name: c.name.clone(),
            label: c.label.clone(),
            ty: c.ty,
            semantic: c.semantic.clone(),
            role: "dim".into(),
            field_id: c.field.as_ref().map(|f| f.id),
            bucket: None,
            bin_width: None,
            r: Some(ref_json(&g.col)),
        };
        if let Some(b) = g.bucket.as_deref().filter(|b| !b.is_empty()) {
            if !c.ty.is_temporal() {
                return Err(Fail::new(format!("{} is not a time column, so it can't be grouped by {}.", c.label, bucket_label(b))));
            }
            let sql = if is_extract(b) {
                out.ty = Ty::Int;
                self.d().extract(b, &key)
            } else {
                out.ty = if matches!(b, "minute" | "hour") { Ty::Datetime } else { Ty::Date };
                self.d().trunc(b, &key, self.ctx.week)
            }
            .ok_or_else(|| Fail::new("Unknown time grouping."))?;
            out.label = format!("{}: {}", c.label, bucket_label(b));
            out.bucket = Some(b.to_string());
            out.semantic = None;
            return Ok((sql, out));
        }
        if let Some(bin) = &g.bin {
            let w = bin_width(bin, &c)?;
            let mut s = Sql::raw("(FLOOR(");
            s.sql(&key).add(&format!(" / {w:?}) * {w:?})"));
            out.bin_width = Some(w);
            out.ty = Ty::Float;
            return Ok((s, out));
        }
        Ok((key, out))
    }

    fn build(&mut self, cap: Option<u64>) -> Res<Compiled> {
        let q = self.q;
        let aggregated = !q.aggs.is_empty() || !q.groups.is_empty();
        let mut names = HashSet::new();
        let mut select: Vec<(Sql, OutCol)> = Vec::new();

        let mut group_sql = Vec::new();
        let mut running = Vec::new();
        if aggregated {
            for g in &q.groups {
                let (s, mut c) = self.group(g)?;
                c.name = unique_in(self.ctx.d, &mut names, &c.name);
                select.push((s.clone(), c));
                group_sql.push(s);
            }
            running = running_order(&select);
            for a in &q.aggs {
                let (s, mut c) = self.agg(a, &running)?;
                c.name = unique_in(self.ctx.d, &mut names, &c.name);
                select.push((s, c));
            }
        } else {
            for (r, c) in self.raw_columns()? {
                let name = if names.contains(&c.name.to_lowercase()) {
                    match (&r.join, r.via) {
                        (Some(j), _) => format!("{j}_{}", c.name),
                        (None, Some(_)) => c.label.replace(" → ", "_"),
                        _ => c.name.clone(),
                    }
                } else {
                    c.name.clone()
                };
                let out = OutCol {
                    name: unique_in(self.ctx.d, &mut names, &name),
                    label: c.label.clone(),
                    ty: c.ty,
                    semantic: c.semantic.clone(),
                    role: "raw".into(),
                    field_id: c.field.as_ref().map(|f| f.id),
                    bucket: None,
                    bin_width: None,
                    r: Some(ref_json(&r)),
                };
                select.push((c.shape(self.d(), Use::Show), out));
            }
        }
        if select.is_empty() {
            return Err(Fail::new("No columns are selected."));
        }

        let mut wheres = Vec::new();
        for f in &q.filters {
            wheres.push(self.filter(f)?);
        }
        let mut havings = Vec::new();
        for h in &q.having {
            let a = q.aggs.get(h.agg).ok_or_else(|| Fail::new("A result filter refers to a calculation that was removed."))?;
            if a.func.starts_with("cum_") {
                return Err(Fail::new("Running totals can't be filtered."));
            }
            let (s, c) = self.agg(a, &running)?;
            let x = ColX { sql: s, ty: c.ty, label: c.label, name: c.name, field: None, semantic: None, db_type: String::new() };
            havings.push(condition(self.ctx, &x, &h.op, &h.args)?);
        }

        let d = self.d();
        let mut order = Vec::new();
        for s in &q.sort {
            let dir = if s.desc { " DESC" } else { " ASC" };
            let mut o = if let Some(i) = s.agg {
                let c = select.get(q.groups.len() + i).filter(|_| aggregated).ok_or_else(|| Fail::new("The sort refers to a calculation that was removed."))?;
                Sql::raw(d.ident(&c.1.name))
            } else if let Some(i) = s.group {
                let c = select.get(i).filter(|_| aggregated && i < q.groups.len()).ok_or_else(|| Fail::new("The sort refers to a group that was removed."))?;
                Sql::raw(d.ident(&c.1.name))
            } else if let Some(r) = &s.col {
                if aggregated {
                    return Err(Fail::new("Sort by a calculation or group that is in the result."));
                }
                self.col(r)?.shape(d, Use::Key)
            } else {
                continue;
            };
            o.add(dir);
            order.push(o);
        }
        if order.is_empty() && aggregated {
            order = select[..q.groups.len()].iter().map(|(_, c)| Sql::raw(format!("{} ASC", d.ident(&c.name)))).collect();
        }

        let mut s = Sql::raw("SELECT\n  ");
        let items: Vec<Sql> = select
            .iter()
            .map(|(x, c)| {
                let mut i = x.clone();
                i.add(&format!(" AS {}", d.ident(&c.name)));
                i
            })
            .collect();
        s.sql(&Sql::join(&items, ",\n  ")).add("\nFROM ");
        // Oracle menolak kata AS di depan nama lain sebuah tabel.
        let named = |alias: &str| format!("{}{}", if d == Dialect::Oracle { " " } else { " AS " }, d.ident(alias));
        let put = |s: &mut Sql, rel: &Rel, alias: &str| match rel {
            Rel::Table(t) => {
                s.add(&table_sql(d, t));
                if t.schema.as_deref().is_some_and(|x| !x.is_empty()) || alias != t.name {
                    s.add(&named(alias));
                }
            }
            Rel::Sub { sql, .. } => {
                s.add("(\n").sql(sql).add("\n)").add(&named(alias));
            }
        };
        put(&mut s, &self.rel, &self.alias);
        let implied = |s: &mut Sql, x: &Implied| {
            s.add(&format!("\nLEFT JOIN {}{} ON ", table_sql(d, &x.table), named(&x.alias))).sql(&x.on);
        };
        for x in self.implied.iter().filter(|x| x.join.is_none()) {
            implied(&mut s, x);
        }
        for j in &self.joins {
            s.add(&format!("\n{} ", j.kind));
            put(&mut s, &j.rel, &j.alias);
            s.add(" ON ").sql(&j.on);
        }
        for x in self.implied.iter().filter(|x| x.join.is_some()) {
            implied(&mut s, x);
        }
        if !wheres.is_empty() {
            s.add("\nWHERE ").sql(&Sql::join(&wheres, "\n  AND "));
        }
        if !group_sql.is_empty() {
            // Nilai terikat membuat ekspresi SELECT dan GROUP BY dianggap berbeda,
            // jadi pakai nomor urut untuk kasus itu.
            let keys: Vec<Sql> = group_sql
                .iter()
                .enumerate()
                .map(|(i, g)| if g.has_binds() && d != Dialect::Oracle { Sql::raw((i + 1).to_string()) } else { g.clone() })
                .collect();
            s.add("\nGROUP BY ").sql(&Sql::join(&keys, ", "));
        }
        if !havings.is_empty() {
            s.add("\nHAVING ").sql(&Sql::join(&havings, "\n  AND "));
        }
        if !order.is_empty() {
            s.add("\nORDER BY ").sql(&Sql::join(&order, ", "));
        }
        let limit = match (q.limit, cap) {
            (Some(l), Some(c)) => Some(l.min(c)),
            (l, c) => l.or(c),
        };
        if let Some(l) = limit {
            s = d.first_rows(s, l);
        }
        Ok(Compiled { sql: s, cols: select.into_iter().map(|x| x.1).collect() })
    }

    fn raw_columns(&mut self) -> Res<Vec<(ColRef, ColX)>> {
        let mut refs: Vec<ColRef> = Vec::new();
        if let Some(pick) = &self.q.columns {
            refs.extend(pick.iter().cloned());
        } else {
            let all = |rel: &Rel, join: Option<&String>| -> Vec<ColRef> {
                match rel {
                    Rel::Table(t) => t
                        .fields
                        .iter()
                        .filter(|f| !f.hidden)
                        .map(|f| ColRef { field: Some(f.id), join: join.cloned(), ..Default::default() })
                        .collect(),
                    Rel::Sub { cols, .. } => cols
                        .iter()
                        .map(|c| ColRef { src: Some(c.name.clone()), join: join.cloned(), ..Default::default() })
                        .collect(),
                }
            };
            refs.extend(all(&self.rel, None));
            for (j, spec) in self.joins.iter().zip(&self.q.joins) {
                if spec.show {
                    refs.extend(all(&j.rel, Some(&j.key)));
                }
            }
            refs.extend(self.q.custom.iter().map(|c| ColRef { custom: Some(c.name.clone()), ..Default::default() }));
        }
        refs.into_iter().map(|r| Ok((r.clone(), self.col(&r)?))).collect()
    }

    fn agg(&mut self, a: &super::Agg, groups: &[Sql]) -> Res<(Sql, OutCol)> {
        let mut semantic = None;
        let (sql, ty, name, label) = match a.func.as_str() {
            "expr" => {
                let src = a.expr.as_deref().unwrap_or_default();
                let (s, t) = self.expression(src, true)?;
                let n = a.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Hitungan khusus".into());
                (self.d().value(s), t, n.clone(), n)
            }
            "count" if a.col.is_none() => (Sql::raw("COUNT(*)"), Ty::Int, "count".into(), "Number of rows".to_string()),
            f @ ("cum_sum" | "cum_count") => {
                if groups.is_empty() {
                    return Err(Fail::new("Running totals need a group, for example by month."));
                }
                let (inner, ty, label) = if f == "cum_count" {
                    (Sql::raw("COUNT(*)"), Ty::Int, "Running row count".to_string())
                } else {
                    let c = self.col(a.col.as_ref().ok_or_else(|| Fail::new("Pick a column to add up."))?)?;
                    semantic = c.semantic.clone();
                    let (s, t) = expr::aggregate(self.d(), "sum", &c.shape(self.d(), Use::Key), c.ty)?;
                    (s, t, format!("Running total of {}", c.label))
                };
                let mut s = Sql::raw("SUM(");
                s.sql(&inner).add(") OVER (");
                if groups.len() > 1 {
                    s.add("PARTITION BY ").sql(&Sql::join(&groups[1..], ", ")).add(" ");
                }
                s.add("ORDER BY ").sql(&groups[0]).add(" ROWS UNBOUNDED PRECEDING)");
                (s, ty, f.to_string(), label)
            }
            f => {
                let c = self.col(a.col.as_ref().ok_or_else(|| Fail::new("Pick a column to calculate."))?)?;
                let (s, t) = expr::aggregate(self.d(), f, &c.shape(self.d(), Use::Key), c.ty)?;
                if !matches!(f, "count" | "distinct") {
                    semantic = c.semantic.clone().filter(|s| !matches!(s.as_str(), "pk" | "fk"));
                }
                let l = &c.label;
                let label = match f {
                    "sum" => sum_label(l),
                    "avg" => format!("Average {l}"),
                    "min" => format!("Min {l}"),
                    "max" => format!("Max {l}"),
                    "count" => format!("Filled {l}"),
                    "distinct" => format!("Distinct {l}"),
                    "median" => format!("Median {l}"),
                    _ => format!("Standard deviation of {l}"),
                };
                (s, t, format!("{f}_{}", c.name), label)
            }
        };
        let label = a.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or(label);
        let out = OutCol { name, label, ty, semantic, role: "metric".into(), field_id: None, bucket: None, bin_width: None, r: None };
        Ok((sql, out))
    }
}

fn bin_width(bin: &Bin, c: &ColX) -> Res<f64> {
    if !c.ty.is_number() {
        return Err(Fail::new(format!("{} is not a number column, so it can't be grouped into ranges.", c.label)));
    }
    if let Some(w) = bin.width {
        return if w.is_finite() && w > 0.0 { Ok(w) } else { Err(Fail::new("The range width must be greater than zero.")) };
    }
    let count = bin.count.unwrap_or(8).clamp(2, 200) as f64;
    let n = |v: &Value| v.as_f64().or_else(|| v.as_str()?.parse().ok());
    let st = c.field.as_ref().and_then(|f| f.stats.as_ref());
    let span = st.and_then(|s| Some(n(&s.max)? - n(&s.min)?)).unwrap_or(100.0);
    Ok(nice_width(span, count, c.ty == Ty::Int))
}

pub fn number(v: &Value) -> Res<String> {
    let bad = || Fail::new(format!("\"{}\" is not a number.", v.as_str().unwrap_or("?")));
    match v {
        Value::Number(n) => Ok(n.to_string()),
        Value::String(s) => {
            let s = s.trim();
            let core = s.strip_prefix('-').unwrap_or(s);
            let (a, b) = core.split_once('.').unwrap_or((core, "0"));
            let ok = |x: &str| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit());
            if ok(a) && ok(b) { Ok(s.to_string()) } else { Err(bad()) }
        }
        _ => Err(bad()),
    }
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        x => x.to_string(),
    }
}

/// Terjemahkan satu syarat filter untuk kolom apa pun.
pub fn condition(ctx: &Ctx, c: &ColX, op: &str, args: &[Value]) -> Res<Sql> {
    let d = ctx.d;
    let x = &c.sql;
    let mut o = Sql::new();
    match op {
        "is_null" => {
            o.sql(x).add(" IS NULL");
            return Ok(o);
        }
        "not_null" => {
            o.sql(x).add(" IS NOT NULL");
            return Ok(o);
        }
        "is_empty" | "not_empty" => {
            // Selain teks, isi kosong di Oracle selalu null. Tidak semua tipenya punya bentuk teks.
            if d == Dialect::Oracle && c.ty != Ty::Text {
                o.sql(x).add(if op == "is_empty" { " IS NULL" } else { " IS NOT NULL" });
                return Ok(o);
            }
            let t = if c.ty == Ty::Text { x.clone() } else { d.to_text(x, c.ty) };
            o.add("(").sql(&d.blank(x, &t, op == "is_empty")).add(")");
            return Ok(o);
        }
        _ => {}
    }

    if c.ty.is_temporal() {
        if op == "part" {
            let part = args.first().and_then(Value::as_str).unwrap_or_default();
            let e = d.extract(part, &c.shape(d, Use::Key)).ok_or_else(|| Fail::new("Unknown part of time."))?;
            let vals = args.get(1).and_then(Value::as_array).cloned().unwrap_or_default();
            if vals.is_empty() {
                return Err(Fail::new("Pick at least one value."));
            }
            let list = vals.iter().map(number).collect::<Res<Vec<_>>>()?.join(", ");
            o.sql(&e).add(&format!(" IN ({list})"));
            return Ok(o);
        }
        if op == "=" && args.first().is_some_and(Value::is_null) {
            o.sql(x).add(" IS NULL");
            return Ok(o);
        }
        let op = if op == "=" { "on" } else { op };
        let r = dates::range(op, args, ctx.now, ctx.week)?.ok_or_else(|| Fail::new("This filter doesn't work on time columns."))?;
        // Teks waktu SQLite bisa memakai spasi atau huruf T, jadi samakan dulu
        // kalau batasnya punya jam.
        let has_time = |t: Option<NaiveDateTime>| t.is_some_and(|t| t.time() != chrono::NaiveTime::MIN);
        let y = if d == Dialect::Sqlite && (has_time(r.from) || has_time(r.to)) {
            let mut y = Sql::raw("datetime(");
            y.sql(x).add(")");
            y
        } else {
            x.clone()
        };
        let mut parts = Vec::new();
        if let Some(t) = r.from {
            let mut p = y.clone();
            p.add(" >= ").sql(&d.moment(&dates::fmt(t)));
            parts.push(p);
        }
        if let Some(t) = r.to {
            let mut p = y.clone();
            p.add(" < ").sql(&d.moment(&dates::fmt(t)));
            parts.push(p);
        }
        return Ok(if parts.len() > 1 {
            o.add("(").sql(&Sql::join(&parts, " AND ")).add(")");
            o
        } else {
            parts.pop().ok_or_else(|| Fail::new("The time range is empty."))?
        });
    }

    // Kolom yang isinya sangat panjang tidak selalu bisa dibandingkan utuh.
    let key = c.shape(d, Use::Key);
    let lit = |v: &Value| -> Res<Sql> {
        if c.ty.is_number() {
            return Ok(Sql::raw(number(v)?));
        }
        if c.ty == Ty::Bool {
            let b = match v {
                Value::Bool(b) => *b,
                Value::Number(n) => n.as_f64() != Some(0.0),
                Value::String(s) => matches!(s.to_lowercase().as_str(), "true" | "1" | "ya" | "benar"),
                _ => false,
            };
            return Ok(Sql::raw(match (d, b) {
                (d, true) if d.strict() => "TRUE",
                (d, false) if d.strict() => "FALSE",
                (_, true) => "1",
                (_, false) => "0",
            }));
        }
        Ok(Sql::bind(text(v)))
    };

    match op {
        "=" | "!=" => {
            let has_null = args.iter().any(Value::is_null);
            let vals = args.iter().filter(|v| !v.is_null()).map(lit).collect::<Res<Vec<_>>>()?;
            if vals.is_empty() && !has_null {
                return Err(Fail::new(format!("Enter a filter value for {}.", c.label)));
            }
            let neg = op == "!=";
            let mut parts = Vec::new();
            if vals.len() == 1 {
                let mut p = key.clone();
                p.add(if neg { " <> " } else { " = " }).sql(&vals[0]);
                parts.push(p);
            } else if !vals.is_empty() {
                let mut p = key.clone();
                p.add(if neg { " NOT IN (" } else { " IN (" }).sql(&Sql::join(&vals, ", ")).add(")");
                parts.push(p);
            }
            // "Bukan X" tetap menyertakan baris kosong, kecuali kosong ikut dikecualikan.
            if neg != has_null {
                let mut p = x.clone();
                p.add(" IS NULL");
                parts.push(p);
            } else if neg && has_null {
                let mut p = x.clone();
                p.add(" IS NOT NULL");
                parts.push(p);
            }
            let sep = if neg && has_null { " AND " } else { " OR " };
            if parts.len() == 1 {
                return Ok(parts.remove(0));
            }
            o.add("(").sql(&Sql::join(&parts, sep)).add(")");
        }
        ">" | ">=" | "<" | "<=" => {
            let v = args.first().filter(|v| !v.is_null()).ok_or_else(|| Fail::new(format!("Enter a filter value for {}.", c.label)))?;
            o.sql(&key).add(&format!(" {op} ")).sql(&lit(v)?);
        }
        "between" => {
            let a = args.first().filter(|v| !v.is_null());
            let b = args.get(1).filter(|v| !v.is_null());
            match (a, b) {
                (Some(a), Some(b)) => o.sql(&key).add(" BETWEEN ").sql(&lit(a)?).add(" AND ").sql(&lit(b)?),
                (Some(a), None) => o.sql(&key).add(" >= ").sql(&lit(a)?),
                (None, Some(b)) => o.sql(&key).add(" <= ").sql(&lit(b)?),
                _ => return Err(Fail::new(format!("Enter a range for {}.", c.label))),
            };
        }
        "bin" => {
            let lo = args.first().and_then(Value::as_f64).ok_or_else(|| Fail::new("The range is incomplete."))?;
            let w = args.get(1).and_then(Value::as_f64).unwrap_or(1.0);
            o.add("(").sql(x).add(&format!(" >= {lo:?} AND ")).sql(x).add(&format!(" < {:?})", lo + w));
        }
        "contains" | "not_contains" | "starts" | "ends" => {
            let vals: Vec<String> = args.iter().filter(|v| !v.is_null()).map(text).filter(|s| !s.is_empty()).collect();
            if vals.is_empty() {
                return Err(Fail::new(format!("Enter the text to find in {}.", c.label)));
            }
            let x = c.shape(d, Use::Formula);
            let t = if c.ty == Ty::Text { x } else { d.to_text(&x, c.ty) };
            let neg = op == "not_contains";
            let parts: Vec<Sql> = vals
                .iter()
                .map(|v| {
                    let k = like_escape(v);
                    let p = match op {
                        "starts" => format!("{k}%"),
                        "ends" => format!("%{k}"),
                        _ => format!("%{k}%"),
                    };
                    d.like(&t, &p, neg)
                })
                .collect();
            if neg {
                o.add("((").sql(&Sql::join(&parts, " AND ")).add(") OR ").sql(&c.sql).add(" IS NULL)");
            } else if parts.len() > 1 {
                o.add("(").sql(&Sql::join(&parts, " OR ")).add(")");
            } else {
                o = parts[0].clone();
            }
        }
        _ => return Err(Fail::new(format!("The filter \"{op}\" doesn't work on {}.", c.label))),
    }
    Ok(o)
}

/// Kondisi filter kolom untuk dipakai di dalam SQL tulisan tangan.
pub fn field_condition(ctx: &Ctx, field: i64, alias: Option<&str>, op: &str, args: &[Value]) -> Res<Sql> {
    let (t, f) = ctx.meta.field(field).ok_or_else(|| Fail::not_found("The filter column"))?;
    let d = ctx.d;
    let part = |p: &str| {
        let bare = p.trim_matches(|c| c == '"' || c == '`');
        // Nama yang ditulis tanpa tanda kutip dibaca Oracle sebagai huruf besar.
        if d == Dialect::Oracle && bare == p { d.ident(&p.to_uppercase()) } else { d.ident(bare) }
    };
    let base = match alias.filter(|a| !a.trim().is_empty()) {
        Some(a) => a.trim().split('.').map(part).collect::<Vec<_>>().join("."),
        None => table_sql(d, t),
    };
    let mut sql = Sql::raw(format!("{base}.{}", d.ident(&f.name)));
    let mut ty = f.ty;
    let mut db_type = f.db_type.clone();
    if let Some(c) = f.coerce.as_deref().and_then(|how| d.coerce(how, &sql)) {
        sql = c;
        ty = Ty::Datetime;
        db_type.clear();
    }
    condition(ctx, &ColX { sql, ty, label: f.label.clone(), name: f.name.clone(), field: None, semantic: None, db_type }, op, args)
}

/// Filter dashboard ditambahkan ke kueri tanpa mengubah aslinya.
pub fn with_filters(q: &Query, extra: Vec<Filter>) -> Query {
    let mut q = q.clone();
    q.filters.extend(extra);
    q
}

pub fn set_bucket(q: &mut Query, bucket: &str) {
    for g in q.groups.iter_mut() {
        if g.bucket.as_deref().is_some_and(|b| !is_extract(b)) {
            g.bucket = Some(bucket.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oracle_names_fit_in_30_bytes() {
        let mut used = HashSet::new();
        let mut name = |want: &str| unique_in(Dialect::Oracle, &mut used, want);
        assert_eq!(name("distinct_TANGGAL_TRANSAKSI_TERAKHIR"), "distinct_TANGGAL_TRANSAKSI_TER");
        assert_eq!(name("distinct_TANGGAL_TRANSAKSI_TERBARU"), "distinct_TANGGAL_TRANSAKSI_T_2");
        // Satu huruf bisa lebih dari satu byte, dan tidak boleh terpotong di tengahnya.
        assert_eq!(name("Pendapatan bersih per kafé é"), "Pendapatan bersih per kafé é");
        assert_eq!(name("Pendapatan bersih per bulané"), "Pendapatan bersih per bulané");
        assert_eq!(name("Pendapatan bersih per bulan éé"), "Pendapatan bersih per bulan é");
        assert_eq!(name("  "), "column");
        assert_eq!(unique_in(Dialect::Postgres, &mut HashSet::new(), &"a".repeat(40)).len(), 40);
    }

    fn group(name: &str, ty: Ty, bucket: Option<&str>) -> (Sql, OutCol) {
        let c = OutCol { name: name.into(), label: name.into(), ty, semantic: None, role: "dim".into(), field_id: None, bucket: bucket.map(Into::into), bin_width: None, r: None };
        (Sql::raw(name), c)
    }
    fn order(groups: &[(Sql, OutCol)]) -> Vec<String> {
        running_order(groups).iter().map(|s| s.render(Dialect::Sqlite).0).collect()
    }

    #[test]
    fn running_total_follows_time() {
        let kota = || group("city", Ty::Text, None);
        let kanal = || group("channel", Ty::Text, None);
        let bulan = || group("month", Ty::Date, Some("month"));
        let hari = || group("day", Ty::Date, Some("day"));
        assert_eq!(order(&[bulan(), kota()]), ["month", "city"]);
        assert_eq!(order(&[kota(), bulan()]), ["month", "city"]);
        assert_eq!(order(&[bulan(), kota(), hari()]), ["day", "month", "city"]);
        assert_eq!(order(&[kota(), kanal()]), ["channel", "city"]);
        assert_eq!(order(&[kota()]), ["city"]);
        assert!(order(&[]).is_empty());
    }

    #[test]
    fn widths_are_easy_to_read() {
        for (span, count, whole, want) in [(100.0, 8.0, false, 12.5), (100.0, 8.0, true, 20.0), (80.0, 8.0, true, 10.0), (95.0, 8.0, false, 12.5), (4.0, 8.0, false, 0.5), (4.0, 8.0, true, 1.0), (12.0, 8.0, true, 2.0), (0.0, 8.0, true, 1.0), (590.0, 8.0, true, 75.0), (2200.0, 8.0, true, 300.0)] {
            assert_eq!(nice_width(span, count, whole), want, "range {span} split into {count}");
        }
    }
}
