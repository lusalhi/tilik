//! Panel penyusun pertanyaan, langkah demi langkah tanpa SQL.
use crate::ask::Desk;
use crate::data::{Card, Item, Schema, get};
use crate::filter::editor;
use crate::format::{count, num};
use crate::formula::{Formula, Mode};
use crate::home::sign;
use crate::hunt::{Entry, Section, columns, hunt, link, rule, tap, top};
use crate::look::*;
use crate::over::{Go, away, select};
use crate::pivot::{Load, Zone};
use crate::query::list;
use crate::query::*;
use crate::soft::*;
use crate::ui::*;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::rc::Rc;

/// Pilih tabel atau pertanyaan tersimpan sebagai sumber data. db: hanya dari database ini. go: database dan sumbernya.
pub fn sources(sh: crate::app::Shell, db: Option<i64>, except: Option<i64>, tall: f64, go: impl Fn(i64, Value) + 'static) -> View {
    let all: Signal<Option<Rc<Vec<Schema>>>> = signal(None);
    let go = Rc::new(go);
    spawn(async move {
        let mut out = Vec::new();
        for s in get::<Vec<crate::data::Source>>("/api/sources").await.unwrap_or_default().iter().filter(|s| db.is_none_or(|d| d == s.id)) {
            out.extend(get::<Schema>(format!("/api/sources/{}/schema", s.id)).await.ok());
        }
        all.set(Some(Rc::new(out)));
    });
    view().child(dynamic(move || {
        let Some(all) = all.get() else { return loading() };
        let mut out: Vec<Section> = all.iter().map(|s| Section {
            title: if all.len() > 1 || db.is_none() { s.source.name.clone() } else { "Table".into() },
            sub: String::new(),
            items: s.tables.iter().filter(|t| !t.hidden).map(|t| {
                let (go, from, id) = (go.clone(), s.source.id, t.id);
                let sub = if s.copies.iter().any(|c| c.table == Some(id)) { "Copy of a question".into() } else { t.place().unwrap_or_default() };
                Entry { sub: sub.into(), more: t.name.clone(), hint: t.row_count.map_or(String::new(), |n| num(n as f64, 0, 0)), ..Entry::new("table", t.label.clone(), move || go(from, json!({ "table": id }))) }
            }).collect(),
        }).collect();
        let lib = sh.library.with_untracked(|l| l.clone()).unwrap_or_default();
        let card = |x: &Item| {
            let (go, from, id) = (go.clone(), x.source_id?, x.id);
            let fits = x.kind == "card" && x.trashed_at.is_none() && Some(id) != except && db.is_none_or(|d| d == from);
            fits.then(|| Entry::new(sign(x), x.name.clone(), move || go(from, json!({ "card": id }))))
        };
        out.push(Section { title: "Saved questions".into(), sub: String::new(), items: lib.iter().filter_map(card).collect() });
        hunt(out, "Search tables or questions", "No matches.", tall, None)
    }))
}

fn step(sign: &str, title: &'static str, inside: Vec<View>, note: Option<&'static str>) -> View {
    view().px(p(14.0)).pt(p(12.0)).pb(p(13.0)).border_b(p(1.0)).border_b_color(LINE2)
        .child(row().gap(p(8.0)).mb(p(8.0)).text_color(INK2).child(icon(sign, 15.0)).child(say(title, 650, 13.5, 20.25).text_color(INK)))
        .child(view().flex_row().flex_wrap().gap(p(6.0)).children(inside))
        .when_some(note, |v, t| v.child(say(t, 450, 12.5, 18.75).text_color(INK2).mt(p(6.0))))
}
/// Satu isi langkah: diklik untuk mengubah, silang untuk menghapus.
fn piece(sign: &str, name: String, open: impl Fn() + 'static, gone: impl Fn() + 'static) -> View {
    row().items_stretch().min_h(p(30.0)).max_w(relative(1.0)).rounded(p(8.0)).bg(WASH)
        .child(row().flex_shrink(1.0).min_w(p(0.0)).gap(p(5.0)).pl(p(11.0)).pr(p(2.0)).py(p(4.0)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label(name.clone()).on_press(open)
            .when(!sign.is_empty(), |v| v.child(icon(sign, 13.0)))
            .child(say(name.clone(), 600, 13.0, 17.55).flex_shrink(1.0)))
        .child(row().w(p(25.0)).flex_none().justify_center().rounded(p(6.0)).text_color(INK2).soft().hover(|s| s.bg(fade(INK, 0.09, 0.09)).text_color(INK)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label(format!("Remove {name}")).on_press(gone).child(icon("x", 12.0)))
}
pub fn chip(d: Desk, name: String, w: f64, make: impl Fn() -> View + 'static, gone: impl Fn() + 'static) -> View {
    let (me, make) = (element_ref(), Rc::new(make));
    let at = me.clone();
    piece("", name, move || {
        let make = make.clone();
        d.sh.panel_by(&at, w, move || make());
    }, gone).element_ref(&me)
}
fn add(d: Desk, name: &'static str, w: f64, make: impl Fn() -> View + 'static) -> View {
    let (me, make) = (element_ref(), Rc::new(make));
    let at = me.clone();
    row().element_ref(&me).h(p(30.0)).px(p(10.0)).gap(p(5.0)).rounded(p(8.0)).border(p(1.0)).border_dashed().border_color(EDGE).text_color(INK2).soft().hover(|s| s.border_color(INK3).text_color(INK)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label(format!("Add: {name}"))
        .on_press(move || {
            let make = make.clone();
            d.sh.panel_by(&at, w, move || make());
        })
        .child(icon("plus", 14.0)).child(say(name, 600, 13.0, 19.5))
}
/// Tombol kecil tanpa bingkai.
pub fn mini(sign: &str, name: impl Into<String>, go: impl Fn() + 'static) -> View {
    let name = name.into();
    row().h(p(28.0)).px(p(9.0)).gap(p(5.0)).rounded(p(8.0)).flex_none().text_color(INK2).soft().hover(|s| s.bg(WASH).text_color(INK)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label(name.clone()).on_press(go)
        .child(icon(sign, 14.0)).child(say(name, 600, 12.5, 18.75))
}

/// Pertanyaan yang diubah lewat fungsi ini selalu yang terbaru, bukan yang tampil saat tombolnya dibuat.
impl Desk {
    fn put(&self, k: &str, v: Value) {
        let Some(b) = self.book() else { return };
        let mut q = self.query();
        q[k] = v;
        self.set_query(repair(q, &b), false);
    }
    pub fn push(&self, k: &str, v: Value) {
        let all: Value = list(&self.query(), k).iter().cloned().chain([v]).collect();
        self.put(k, all);
    }
    fn edit(&self, k: &str, i: usize, v: Value) {
        let mut all = list(&self.query(), k).to_vec();
        if let Some(x) = all.get_mut(i) {
            *x = v;
            self.put(k, all.into());
        }
    }
    pub fn cut(&self, k: &str, i: usize) {
        if let Some(b) = self.book() {
            self.set_query(without(&self.query(), k, i, &b), false);
        }
    }
    /// Bagian pertanyaan yang menentukan kolom apa saja yang ada.
    fn base(&self) -> Value {
        let q = self.query();
        json!({ "db": q["db"], "source": q["source"], "joins": q["joins"], "custom": q["custom"] })
    }
    /// except: kolom rumus yang sedang disunting.
    fn probe_row(&self, except: Option<String>) -> Rc<dyn Fn(&str, &str) -> Value> {
        let base = self.base();
        Rc::new(move |expr, name| {
            let mut q = base.clone();
            let mut all: Vec<Value> = list(&base, "custom").iter().filter(|c| c["name"].as_str() != except.as_deref()).cloned().collect();
            all.push(json!({ "name": name, "expr": expr }));
            (q["custom"], q["columns"]) = (all.into(), json!([{ "custom": name }]));
            q
        })
    }
    fn probe_agg(&self) -> Rc<dyn Fn(&str, &str) -> Value> {
        let (base, groups) = (self.base(), self.query()["groups"].clone());
        Rc::new(move |expr, name| {
            let mut q = base.clone();
            (q["aggs"], q["groups"]) = (json!([{ "fn": "expr", "expr": expr, "name": name }]), groups.clone());
            q
        })
    }
    fn probe_filter(&self) -> Rc<dyn Fn(&str, &str) -> Value> {
        let base = self.base();
        Rc::new(move |expr, _| {
            let mut q = base.clone();
            q["filters"] = json!([{ "expr": expr }]);
            q
        })
    }
    fn names(&self) -> Vec<String> {
        list(&self.query(), "custom").iter().filter_map(|c| c["name"].as_str()).map(String::from).collect()
    }
    fn formula(&self, mode: Mode, probe: Rc<dyn Fn(&str, &str) -> Value>, save: impl Fn(String, String) + 'static) -> Formula {
        Formula { mode, groups: self.columns().to_vec(), expr: String::new(), name: String::new(), taken: Vec::new(), probe, save: Rc::new(save), gone: None }
    }
}

// Kolom

/// Pilih kolom dulu, lalu isi syaratnya di kotak yang sama.
pub fn new_filter(d: Desk) -> View {
    let (item, fx) = (signal_with(None::<Pick>, SignalEquals::Never), signal(false));
    view().child(dynamic(move || {
        if fx.get() {
            return d.formula(Mode::Filter, d.probe_filter(), move |expr, _| {
                d.sh.shut();
                d.push("filters", json!({ "expr": expr }));
            }).view();
        }
        let Some(c) = item.get() else {
            return columns(&d.columns(), |_| true, move |_, c| item.set(Some(c.clone())), Some(tap("formula", "Write a condition with a formula", None, move || fx.set(true))));
        };
        filter_for(d, c, Some(Rc::new(move || item.set(None))))
    }))
}
fn filter_for(d: Desk, c: Pick, back: Option<Go>) -> View {
    let r = c.r.clone();
    view().child(top(back.map(|b| ("Other columns", b)), c.label.clone())).child(editor(d.sh, c, Value::Null, Rc::new(move |mut f| {
        f["col"] = r.clone();
        d.sh.shut();
        d.push("filters", f);
    }), None))
}
/// Syarat baru untuk kolom yang sudah dipilih.
pub fn filter_on(d: Desk, c: Pick) -> View {
    filter_for(d, c, None)
}
pub fn old_filter(d: Desk, i: usize) -> View {
    let f = list(&d.query(), "filters").get(i).cloned().unwrap_or_default();
    let gone: Go = Rc::new(move || {
        d.sh.shut();
        d.cut("filters", i);
    });
    if let Some(e) = f["expr"].as_str() {
        let form = d.formula(Mode::Filter, d.probe_filter(), move |expr, _| {
            d.sh.shut();
            d.edit("filters", i, json!({ "expr": expr }));
        });
        return Formula { expr: e.into(), gone: Some(gone), ..form }.view();
    }
    let (r, all) = (f["col"].clone(), d.columns());
    let c = find_col(&all, &r).map(|c| c.1.clone()).unwrap_or_else(|| Pick { r: r.clone(), ty: "text".into(), ..Pick::default() });
    view().child(top(None, ref_label(&r, &all))).child(editor(d.sh, c, f, Rc::new(move |mut f| {
        f["col"] = r.clone();
        d.sh.shut();
        d.edit("filters", i, f);
    }), Some(gone)))
}

fn column_set(d: Desk) -> View {
    let (q, all) = (d.query(), d.columns());
    let own: Vec<Group> = all.iter().filter(|g| !g.linked).cloned().collect();
    let every: Rc<Vec<Value>> = Rc::new(own.iter().flat_map(|g| g.items.iter().map(|c| c.r.clone())).collect());
    let picked: Signal<Rc<Vec<Value>>> = signal(q["columns"].as_array().map_or(every.clone(), |c| Rc::new(c.clone())));
    let more = signal(false);
    // Kolom dari tabel terkait tetap terdaftar setelah centangnya dilepas, supaya bisa dicentang lagi.
    let extra: Signal<Rc<Vec<Value>>> = signal(Rc::new(picked.with_untracked(|l| l.iter().filter(|r| !r["via"].is_null()).cloned().collect())));
    let has = move |r: &Value| picked.with(|l| l.iter().any(|x| same_col(x, r)));
    let flip = move |r: &Value| picked.update(|l| {
        let mut next: Vec<Value> = l.iter().filter(|x| !same_col(x, r)).cloned().collect();
        if next.len() == l.len() {
            next.push(r.clone());
        }
        *l = Rc::new(next);
    });
    let one = move |r: &Value, name: String| {
        let (a, b) = (r.clone(), r.clone());
        check(name, move || has(&a), move |_| flip(&b))
    };
    let (some, full) = (every.clone(), every.clone());
    let save: Go = Rc::new(move || {
        let l = picked.get_untracked();
        if l.is_empty() {
            return;
        }
        let whole = l.len() == every.len() && every.iter().all(|r| l.iter().any(|x| same_col(x, r)));
        d.sh.shut();
        d.put("columns", if whole { Value::Null } else { l.to_vec().into() });
    });
    let linked: Vec<Group> = all.iter().filter(|g| g.linked).cloned().collect();
    let any = !linked.is_empty();
    view().child(dynamic(move || {
        if more.get() {
            return view().child(top(Some(("Back", Rc::new(move || more.set(false)))), "Columns from related tables")).child(columns(&linked, |_| true, move |_, c| {
                if !untracked(|| has(&c.r)) {
                    flip(&c.r);
                }
                if !extra.with_untracked(|l| l.iter().any(|x| same_col(x, &c.r))) {
                    extra.update(|l| *l = Rc::new(l.iter().cloned().chain([c.r.clone()]).collect()));
                }
                more.set(false);
            }, None));
        }
        let (every, save, groups) = (some.clone(), save.clone(), all.clone());
        let mut rows = Vec::new();
        for g in &own {
            if own.len() > 1 {
                rows.push(view().h(p(31.0)).px(p(10.0)).pt(p(9.0)).flex_none().child(say(g.title.clone(), 650, 12.0, 18.0).text_color(INK2).truncate()));
            }
            rows.extend(g.items.iter().map(|c| one(&c.r, c.label.clone())));
        }
        let far = dynamic(move || extra.get().iter().map(|r| one(r, ref_label(r, &groups)).into_element()).collect::<Vec<_>>());
        view()
            .child(row().justify_between().px(p(14.0)).pt(p(11.0)).pb(p(6.0)).child(link("", "Select all", move || picked.set(every.clone()))).child(link("", "Clear", move || picked.set(Rc::default()))))
            .child(scroll().max_h(p(340.0)).child(view().p(p(5.0)).children(rows).child(far)))
            .when(any, |v| v.child(view().p(p(5.0)).border_t(p(1.0)).border_t_color(LINE2).child(tap("plus", "Add columns from related tables", None, move || more.set(true)))))
            .child(row().px(p(14.0)).pt(p(10.0)).pb(p(12.0)).border_t(p(1.0)).border_t_color(LINE2).child(view().flex_1()).child(wait(button(Kind::Main, "", "Apply"), move || picked.with(|l| !l.is_empty())).on_press(move || away(&save))))
    })).when(full.is_empty(), |v| v.child(say("This table has no visible columns.", 450, 13.0, 19.5).text_color(INK2).p(p(14.0))))
}
fn same_col(a: &Value, b: &Value) -> bool {
    crate::drill::same_ref(a, b)
}

// Hitungan dan kelompok

const AGGS: [(&str, &str, &str); 8] = [("count", "Number of rows", "number"), ("sum", "Sum of\u{2026}", "sigma"), ("avg", "Average of\u{2026}", "trend"), ("median", "Median of\u{2026}", "trend"), ("min", "Minimum of\u{2026}", "arrowDown"), ("max", "Maximum of\u{2026}", "arrowUp"), ("distinct", "Distinct values of\u{2026}", "layers"), ("stddev", "Standard deviation of\u{2026}", "area")];
/// Kolom yang masuk akal untuk sebuah hitungan.
pub fn fits(f: &str, c: &Pick) -> bool {
    match f {
        "distinct" => true,
        "min" | "max" => c.is_num() || c.is_time() || c.ty == "text",
        _ => c.is_num() && !c.means(&["pk", "fk"]),
    }
}
/// old: hitungan yang sedang diganti.
pub fn new_agg(d: Desk, old: Value, save: Rc<dyn Fn(Value)>) -> View {
    let mode = signal(if old["fn"] == "expr" { "expr" } else { "" });
    let done: Rc<dyn Fn(Value)> = Rc::new(move |a| {
        d.sh.shut();
        save(a);
    });
    let engine = d.book().map_or(String::new(), |b| b.source.engine.clone());
    let grouped = !list(&d.query(), "groups").is_empty();
    view().child(dynamic(move || {
        let (done, now) = (done.clone(), mode.get());
        let tell = |k: &str| old[k].as_str().unwrap_or_default().to_string();
        match now {
            "" => {
                let bare = |f: &'static str| {
                    let done = done.clone();
                    move || done(json!({ "fn": f }))
                };
                let mut rows: Vec<View> = AGGS.iter().filter(|a| a.0 != "median" || engine != "mysql").map(|(f, name, sign)| if *f == "count" { tap(sign, *name, None, bare("count")) } else { tap(sign, *name, None, move || mode.set(f)) }).collect();
                if grouped {
                    rows.extend([rule(), tap("area", "Running total of\u{2026}", None, move || mode.set("cum_sum")), tap("area", "Running row count", None, bare("cum_count"))]);
                }
                rows.extend([rule(), tap("formula", "Write your own formula", None, move || mode.set("expr"))]);
                view().p(p(5.0)).children(rows)
            }
            "expr" => Formula { expr: tell("expr"), name: tell("name"), ..d.formula(Mode::Agg, d.probe_agg(), move |expr, name| done(json!({ "fn": "expr", "expr": expr, "name": name }))) }.view(),
            f => view().child(top(Some(("Other calculations", Rc::new(move || mode.set("")))), fn_name(f))).child(columns(&d.columns(), |c| fits(f, c), move |_, c| done(json!({ "fn": f, "col": c.r })), None)),
        }
    }))
}
pub fn old_agg(d: Desk, i: usize) -> View {
    let a = list(&d.query(), "aggs").get(i).cloned().unwrap_or_default();
    let (name, swap) = (signal(a["name"].as_str().unwrap_or_default().to_string()), signal(a["fn"] == "expr"));
    let mut plain = a.clone();
    unset(&mut plain, "name");
    let hold = agg_label(&plain, &d.columns());
    let was = a.clone();
    let go: Go = Rc::new(move || {
        let (mut n, t) = (a.clone(), name.get_untracked().trim().to_string());
        if t.is_empty() { unset(&mut n, "name") } else { n["name"] = t.into() }
        d.sh.shut();
        d.edit("aggs", i, n);
    });
    view().child(dynamic(move || {
        if swap.get() {
            return new_agg(d, was.clone(), Rc::new(move |n| d.edit("aggs", i, n)));
        }
        let (enter, go) = (go.clone(), go.clone());
        view().p(p(14.0)).gap(p(13.0))
            .child(field("Name in the result", boxed(line(name, "", true).placeholder(hold.clone()).on_submit(move |_: &str| away(&enter)))))
            .child(row().gap(p(8.0)).child(button(Kind::Bare, "refresh", "Change calculation").on_press(move || swap.set(true))).child(view().flex_1()).child(button(Kind::Main, "", "Save").on_press(move || away(&go))))
    }))
}

pub fn group_edit(d: Desk, i: usize) -> View {
    let g = list(&d.query(), "groups").get(i).cloned().unwrap_or_default();
    let all = d.columns();
    let c = find_col(&all, &g["col"]).map(|c| c.1.clone()).unwrap_or_default();
    let r = g["col"].clone();
    let set = move |k: &str, v: Value| {
        let mut n = json!({ "col": r });
        if !v.is_null() {
            n[k] = v;
        }
        d.sh.shut();
        d.edit("groups", i, n);
    };
    let one = |name: &str, on: bool, k: &'static str, v: Value| {
        let set = set.clone();
        tap("", name, Some(on), move || set(k, v.clone()))
    };
    let title = |t: &'static str| view().h(p(31.0)).px(p(10.0)).pt(p(9.0)).flex_none().child(say(t, 650, 12.0, 18.0).text_color(INK2));
    if c.is_time() {
        let whole = c.ty == "date";
        let of = |l: &[(&str, &str)]| l.iter().filter(|b| !whole || !["minute", "hour", "hour_of_day"].contains(&b.0)).map(|(k, name)| one(name, g["bucket"] == *k, "bucket", (*k).into())).collect::<Vec<_>>();
        return view().p(p(5.0)).child(title("By time unit")).children(of(&BUCKETS)).child(title("Recurring pattern")).children(of(&EXTRACTS)).child(rule()).child(one("Every value as is", g["bucket"].is_null(), "", Value::Null));
    }
    if c.is_num() {
        let w = signal(g["bin"]["width"].as_f64().map_or(String::new(), |w| num(w, 0, 6)));
        let read = move || w.with(|t| crate::format::read_num(t).ok().flatten()).filter(|n| *n > 0.0);
        let use_: Go = {
            let set = set.clone();
            Rc::new(move || if let Some(n) = untracked(read) {
                set("bin", json!({ "width": crate::format::json_num(n) }));
            })
        };
        let enter = use_.clone();
        return view()
            .child(view().px(p(5.0)).pt(p(5.0)).child(title("Split into ranges")).children([8, 20, 50, 100].map(|n| one(&format!("About {n} ranges"), g["bin"]["count"] == n, "bin", json!({ "count": n })))).child(one("Every value as is", g["bin"].is_null(), "", Value::Null)))
            .child(row().px(p(14.0)).pt(p(6.0)).pb(p(14.0)).gap(p(8.0)).child(boxed(line(w, "Range width", false).on_submit(move |_: &str| away(&enter))).flex_1()).child(wait(button(Kind::Soft, "", "Use"), move || read().is_some()).on_press(move || away(&use_))));
    }
    view().child(say(format!("Each value of {} is its own group.", if c.label.is_empty() { "this column" } else { &c.label }), 450, 14.0, 21.0).text_color(INK2).p(p(14.0)))
}

fn new_having(d: Desk) -> View {
    let (q, all) = (d.query(), d.columns());
    let names: Vec<(usize, String)> = list(&q, "aggs").iter().enumerate().filter(|(_, a)| !a["fn"].as_str().is_some_and(|f| f.starts_with("cum_"))).map(|(i, a)| (i, agg_label(a, &all))).collect();
    let at = signal(if let [(i, _)] = names.as_slice() { Some(*i) } else { None });
    view().child(dynamic(move || match at.get().and_then(|i| names.iter().find(|n| n.0 == i)) {
        None if names.is_empty() => view().child(say("Running totals can't be filtered.", 450, 14.0, 21.0).text_color(INK2).p(p(14.0))),
        None => view().p(p(5.0)).children(names.iter().map(|(i, name)| {
            let i = *i;
            tap("", name.clone(), None, move || at.set(Some(i)))
        })),
        Some((i, name)) => {
            let i = *i;
            view().child(top(None, name.clone())).child(editor(d.sh, metric(name), Value::Null, Rc::new(move |mut f| {
                f["agg"] = i.into();
                d.sh.shut();
                d.push("having", f);
            }), None))
        }
    }))
}
fn metric(name: &str) -> Pick {
    Pick { label: name.into(), ty: "float".into(), ..Pick::default() }
}
fn old_having(d: Desk, i: usize) -> View {
    let (q, all) = (d.query(), d.columns());
    let h = list(&q, "having").get(i).cloned().unwrap_or_default();
    let agg = h["agg"].clone();
    let name = agg_label(&q["aggs"][agg.as_u64().unwrap_or(0) as usize], &all);
    view().child(top(None, name.clone())).child(editor(d.sh, metric(&name), h, Rc::new(move |mut f| {
        f["agg"] = agg.clone();
        d.sh.shut();
        d.edit("having", i, f);
    }), Some(Rc::new(move || {
        d.sh.shut();
        d.cut("having", i);
    }))))
}

// Gabungan tabel

fn join_edit(d: Desk, at: Option<usize>) -> View {
    let q = d.query();
    let old = at.and_then(|i| list(&q, "joins").get(i).cloned());
    // Pasangan kolomnya ditebak dari namanya saja.
    let (now, named) = (signal(old), signal(false));
    view().child(dynamic(move || {
        let q = q.clone();
        if now.with(|n| n.is_none()) {
            return view().child(top(None, "Join with")).child(sources(d.sh, q["db"].as_i64(), None, 340.0, move |_, source| {
                let q = q.clone();
                spawn(async move {
                    if let Some(c) = source["card"].as_i64()
                        && let Err(e) = d.learn(c).await
                    {
                        return d.sh.failed(&e);
                    }
                    let Some(b) = d.book() else { return };
                    let base = source_name(&source, &b);
                    let used: Vec<String> = std::iter::once(source_name(&q["source"], &b)).chain(list(&q, "joins").iter().filter_map(|j| j["alias"].as_str()).map(String::from)).map(|s| s.to_lowercase()).collect();
                    let alias = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base} {n}"))).find(|a| !used.contains(&a.to_lowercase())).unwrap_or_default();
                    let (on, by_name) = guess_on(&q, &b, &source);
                    named.set(by_name);
                    now.set(Some(json!({ "alias": alias, "source": source, "kind": "left", "on": on, "show": true })));
                });
            }));
        }
        join_form(d, at, &q, now, named)
    }))
}
fn join_form(d: Desk, at: Option<usize>, q: &Value, now: Signal<Option<Value>>, named: Signal<bool>) -> View {
    let Some(b) = d.book() else { return view() };
    let j = now.with_untracked(|j| j.clone()).unwrap_or_default();
    let (alias, base) = (j["alias"].as_str().unwrap_or_default().to_string(), source_name(&q["source"], &b));
    // Sebelah kiri hanya boleh memakai tabel yang digabungkan lebih dulu.
    let mut before = q.clone();
    before["joins"] = list(q, "joins").iter().take(at.unwrap_or(usize::MAX)).cloned().collect();
    unset(&mut before, "custom");
    let left: Rc<Vec<Group>> = Rc::new(columns_of(&before, &b, &Types::new()).into_iter().filter(|g| !g.linked).collect());
    let right: Rc<Vec<Group>> = Rc::new(columns_of(&json!({ "source": j["source"] }), &b, &Types::new()).into_iter().take(1).collect());
    let get = move |k: &'static str| now.with(|j| j.as_ref().map_or(Value::Null, |j| j[k].clone()));
    let put = move |k: &'static str, v: Value| now.update(|j| if let Some(j) = j {
        j[k] = v;
    });
    let mut kinds = vec![("left".to_string(), format!("All from {base}, plus matches from {alias}")), ("inner".into(), "Only rows found in both tables".into()), ("right".into(), format!("All from {alias}"))];
    if b.source.engine != "mysql" {
        kinds.push(("full".into(), "All from both tables".into()));
    }
    // Kolomnya dipilih di tempat yang sama, lalu kembali ke isian ini.
    let choose: Signal<Option<(usize, &'static str)>> = signal(None);
    let side = move |i: usize, k: &'static str, groups: Rc<Vec<Group>>| {
        let name = move || get("on")[i].get(k).filter(|r| !r.is_null()).map_or(if k == "left" { "Left column" } else { "Right column" }.to_string(), |r| {
            let mut r = r.clone();
            if k == "right" {
                unset(&mut r, "join");
            }
            find_col(&groups, &r).map_or("Missing column".into(), |c| c.1.label.clone())
        });
        row().h(p(30.0)).px(p(9.0)).flex_1().min_w(p(0.0)).justify_center().rounded(p(8.0)).border(p(1.0)).border_color(EDGE).bg(CARD).soft().hover(|s| s.bg(WASH)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label(if k == "left" { "Left column" } else { "Right column" })
            .on_press(move || choose.set(Some((i, k)))).child(say(move || SharedString::from(name()), 600, 12.5, 18.75).truncate())
    };
    let ok = move || {
        let on = get("on");
        let on = on.as_array().map_or(&[][..], Vec::as_slice);
        !on.is_empty() && on.iter().all(|c| c["left"].is_object() && c["right"].is_object())
    };
    let save: Go = Rc::new(move || if untracked(ok) && let Some(j) = now.get_untracked() {
        d.sh.shut();
        match at {
            Some(i) => d.edit("joins", i, j),
            None => d.push("joins", j),
        }
    });
    let n = computed(move || get("on").as_array().map_or(0, Vec::len));
    view().child(dynamic(move || {
        if let Some((i, k)) = choose.get() {
            let from = if k == "left" { left.clone() } else { right.clone() };
            return view().child(top(Some(("Back", Rc::new(move || choose.set(None)))), if k == "left" { "Left column" } else { "Right column" })).child(columns(&from, |_| true, move |_, c| {
                let mut on = untracked(|| get("on"));
                on[i][k] = c.r.clone();
                put("on", on);
                choose.set(None);
            }, None));
        }
        let (left, right, save) = (left.clone(), right.clone(), save.clone());
        view().p(p(14.0)).gap(p(13.0))
            .child(say(alias.clone(), 700, 14.0, 21.0))
            .child(field("Rows to keep", select(d.sh, "Rows to keep", move || get("kind").as_str().unwrap_or("left").to_string(), kinds.clone(), move |k| put("kind", k.into()))))
            .child(field("Matched on", view().gap(p(8.0)).child(dynamic(move || (0..n.get()).map(|i| {
                row().gap(p(8.0)).child(side(i, "left", left.clone())).child(say("=", 450, 14.0, 21.0)).child(side(i, "right", right.clone())).when(n.get() > 1, |v| v.child(tool("Delete condition", 28.0, icon("x", 13.0)).on_press(move || {
                    let mut on = untracked(|| get("on"));
                    if let Some(l) = on.as_array_mut().filter(|l| i < l.len()) {
                        l.remove(i);
                    }
                    put("on", on);
                })))
            }).collect::<Vec<View>>())).child(row().child(link("plus", "More conditions", move || {
                let mut on = untracked(|| get("on"));
                if let Some(l) = on.as_array_mut() {
                    l.push(json!({}));
                }
                put("on", on);
            }))).when(named.get(), |v| v.child(say("Matched by name. Check before you save.", 450, 12.5, 18.75).text_color(INK2)))))
            .child(switch("Show its columns in the table", move || get("show") != false, move |v| put("show", v.into())))
            .child(row().gap(p(8.0)).when_some(at, |v, i| v.child(button(Kind::Bare, "trash", "Remove").on_press(move || {
                d.sh.shut();
                d.cut("joins", i);
            }))).child(view().flex_1()).child(wait(button(Kind::Main, "", "Save"), ok).on_press(move || away(&save))))
    }))
}

// Kolom rumus

fn new_custom(d: Desk) -> View {
    Formula { taken: d.names(), ..d.formula(Mode::Row, d.probe_row(None), move |expr, name| {
        let (mut q, Some(b)) = (d.query(), d.book()) else { return };
        q["custom"] = list(&q, "custom").iter().cloned().chain([json!({ "name": name, "expr": expr })]).collect();
        if let Some(c) = q["columns"].as_array_mut() {
            c.push(json!({ "custom": name }));
        }
        d.sh.shut();
        d.set_query(repair(q, &b), false);
    }) }.view()
}
/// Ganti nama kolom rumus di semua yang memakainya.
fn rename(q: &mut Value, from: &str, to: &str) {
    let ren = |r: &mut Value| if r["custom"] == from {
        r["custom"] = to.into();
    };
    for k in ["filters", "aggs", "groups", "sort"] {
        for x in q[k].as_array_mut().into_iter().flatten() {
            if x["col"].is_object() {
                ren(&mut x["col"]);
            }
        }
    }
    q["columns"].as_array_mut().into_iter().flatten().filter(|r| r.is_object()).for_each(ren);
}
fn old_custom(d: Desk, i: usize) -> View {
    let c = list(&d.query(), "custom").get(i).cloned().unwrap_or_default();
    let tell = |k: &str| c[k].as_str().unwrap_or_default().to_string();
    let was = tell("name");
    let form = d.formula(Mode::Row, d.probe_row(Some(was.clone())), move |expr, name| {
        let (mut q, Some(b)) = (d.query(), d.book()) else { return };
        q["custom"][i] = json!({ "name": name, "expr": expr });
        rename(&mut q, &was, &name);
        d.sh.shut();
        d.set_query(repair(q, &b), false);
    });
    Formula { expr: tell("expr"), name: tell("name"), taken: d.names(), gone: Some(Rc::new(move || {
        d.sh.shut();
        d.cut("custom", i);
    })), ..form }.view()
}

// Panelnya

/// Langkah yang dibuka walau masih kosong.
type Open = Signal<Rc<HashMap<&'static str, bool>>>;

pub fn recipe(d: Desk, card: Option<i64>) -> View {
    let more: Open = signal(Rc::default());
    let open = move |k: &'static str, on: bool| more.update(|m| {
        let mut n = (**m).clone();
        n.insert(k, on);
        *m = Rc::new(n);
    });
    // Batas baris punya isian sendiri di sini, jadi perubahannya tidak membuat ulang isian itu.
    let q = computed(move || {
        let mut q = d.ask.with(|a| a["query"].clone());
        unset(&mut q, "limit");
        q
    });
    let limited = computed(move || d.ask.with(|a| !a["query"]["limit"].is_null()) || more.with(|m| m.get("limit") == Some(&true)));
    let steps = dynamic(move || {
        let (q, all) = (q.get(), d.groups.get());
        let Some(b) = d.book.get().filter(|b| q["db"] == b.source.id) else { return loading() };
        let agg = grouped(&q);
        let some = |k: &'static str| !list(&q, k).is_empty() || more.with(|m| m.get(k) == Some(&true));
        let each = |k: &str, make: &dyn Fn(usize, &Value) -> View| list(&q, k).iter().enumerate().map(|(i, v)| make(i, v)).collect::<Vec<View>>();
        let with = |mut l: Vec<View>, v: View| {
            l.push(v);
            l
        };
        let mut out = view();
        // Sumber datanya
        let (me, cols) = (element_ref(), element_ref());
        let (at, cols_at) = (me.clone(), cols.clone());
        let wide_ = list(&q, "columns").len();
        let shown: usize = all.iter().filter(|g| !g.linked).map(|g| g.items.len()).sum();
        let mut base = vec![row().element_ref(&me).w_full().min_h(p(36.0)).px(p(11.0)).py(p(5.0)).gap(p(8.0)).rounded(p(8.0)).border(p(1.0)).border_color(EDGE).soft().hover(|s| s.border_color(INK3)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label("Data source")
            .on_press(move || d.sh.panel_by(&at, 340.0, move || sources(d.sh, None, card, 340.0, move |db, source| {
                d.sh.shut();
                d.set_query(json!({ "db": db, "source": source }), true);
            })))
            .child(say(source_name(&q["source"], &b), 650, 14.0, 21.0).flex_1()).child(icon("chevDown", 14.0).text_color(INK3))];
        if !agg {
            base.push(mini("columns", if q["columns"].is_array() { count(wide_ as i64, "column") } else { format!("All {}", count(shown as i64, "column")) }, move || d.sh.panel_by(&cols_at, 300.0, move || column_set(d))).element_ref(&cols));
        }
        out = out.child(step("table", "Data", base, None));
        if some("joins") {
            let made = each("joins", &|i, j| {
                let on: Vec<String> = list(j, "on").iter().map(|c| ref_label(&c["left"], &all).rsplit(" \u{2192} ").next().unwrap_or_default().to_string()).collect();
                chip(d, format!("{}, on {}", j["alias"].as_str().unwrap_or_default(), on.join(" and ")), 360.0, move || join_edit(d, Some(i)), move || d.cut("joins", i))
            });
            out = out.child(step("join", "Join", with(made, add(d, "Other table", 360.0, move || join_edit(d, None))), None));
        }
        if some("custom") {
            let made = each("custom", &|i, c| chip(d, c["name"].as_str().unwrap_or_default().into(), 420.0, move || old_custom(d, i), move || d.cut("custom", i)));
            out = out.child(step("formula", "Formula column", with(made, add(d, "Formula column", 420.0, move || new_custom(d))), None));
        }
        let made = each("filters", &|i, f| chip(d, filter_text(f, &all), if f["expr"].is_string() { 420.0 } else { 320.0 }, move || old_filter(d, i), move || d.cut("filters", i)));
        out = out.child(step("filter", "Filter", with(made, add(d, "Filter", 320.0, move || new_filter(d))), None));
        let made = each("aggs", &|i, a| chip(d, agg_label(a, &all), if a["fn"] == "expr" { 420.0 } else { 320.0 }, move || old_agg(d, i), move || d.cut("aggs", i)));
        out = out.child(step("sigma", "Summarize", with(made, add(d, "Calculation", 330.0, move || new_agg(d, Value::Null, Rc::new(move |a| d.push("aggs", a))))), None));
        let made = each("groups", &|i, g| chip(d, group_label(g, &all), 260.0, move || group_edit(d, i), move || d.cut("groups", i)));
        out = out.child(step("group", "Group", with(made, add(d, "Group", 320.0, move || columns(&d.columns(), |_| true, move |_, c| {
            let (mut q, Some(b)) = (d.query(), d.book()) else { return };
            // Grafik yang dulunya tabel silang masih menyimpan susunannya, tapi tetap jadi grafik.
            if d.viz.with_untracked(|v| v["type"] == "pivot" && v["across"].is_u64()) {
                d.sh.shut();
                return d.place(&Load::Field(c.r.clone()), Zone::Rows, usize::MAX);
            }
            q["groups"] = list(&q, "groups").iter().cloned().chain([group_for(c)]).collect();
            if list(&q, "aggs").is_empty() {
                q["aggs"] = json!([{ "fn": "count" }]);
            }
            d.sh.shut();
            d.set_query(repair(q, &b), false);
        }, None))), None));
        if let Some(way) = q["compare"].as_str() {
            let all = compares(&q, &all);
            let now = all.iter().find(|w| w.0 == way).or(all.first()).cloned();
            if let Some((key, name, why)) = now {
                let ways: Vec<(&'static str, String)> = all.into_iter().map(|w| (w.0, w.1)).collect();
                out = out.child(step("compare", "Compare", vec![chip(d, name, 240.0, move || view().p(p(5.0)).children(ways.iter().map(|(k, name)| {
                    let k = *k;
                    tap("", name.clone(), Some(k == key), move || {
                        d.sh.shut();
                        d.put("compare", k.into());
                    })
                })), move || d.put("compare", Value::Null))], why));
            }
        }
        if agg && some("having") {
            let made = each("having", &|i, h| {
                let name = agg_label(&q["aggs"][h["agg"].as_u64().unwrap_or(0) as usize], &all);
                chip(d, format!("{name}: {}", cond_text(h["op"].as_str().unwrap_or_default(), list(h, "args"), true)), 320.0, move || old_having(d, i), move || d.cut("having", i))
            });
            out = out.child(step("filter", "Filter calculated results", with(made, add(d, "Result condition", 320.0, move || new_having(d))), None));
        }
        if some("sort") {
            let made = each("sort", &|i, s| {
                let (mut n, desc) = (s.clone(), s["desc"] == true);
                n["desc"] = (!desc).into();
                piece(if desc { "arrowDown" } else { "arrowUp" }, sort_label(s, &q, &all), move || d.edit("sort", i, n.clone()), move || d.cut("sort", i))
            });
            out = out.child(step("sort", "Sort", with(made, add(d, "Sort", if agg { 260.0 } else { 320.0 }, move || new_sort(d))), None));
        }
        out
    });
    let limit = when(move || limited.get(), move || {
        let text = signal(d.query()["limit"].as_i64().map_or(String::new(), |n| n.to_string()));
        let input = line(text, "Number of rows", false).on_change(move |t: &str| {
            let mut q = d.query();
            match t.trim().parse::<i64>() {
                Ok(n) if n > 0 => q["limit"] = n.into(),
                _ => {
                    // Kotaknya tetap terbuka selama isinya sedang diganti.
                    open("limit", true);
                    unset(&mut q, "limit");
                }
            }
            d.set_query(q, false);
        });
        step("limit", "Limit", vec![row().gap(p(8.0)).child(boxed(input).w(p(130.0)).h(p(32.0))).child(say("first rows", 450, 14.0, 21.0).text_color(INK2)).child(tool("Remove limit", 28.0, icon("x", 13.0)).on_press(move || {
            open("limit", false);
            let mut q = d.query();
            unset(&mut q, "limit");
            d.set_query(q, false);
        }))], None)
    });
    let rest = dynamic(move || {
        let q = q.get();
        let some = |k: &'static str| !list(&q, k).is_empty() || more.with(|m| m.get(k) == Some(&true));
        let aggs = !list(&q, "aggs").is_empty();
        view().flex_row().flex_wrap().gap(p(2.0)).px(p(8.0)).pt(p(9.0)).pb(p(14.0))
            .when(!some("joins"), |v| v.child(mini("join", "Join tables", move || open("joins", true))))
            .when(!some("custom"), |v| v.child(mini("formula", "Formula column", move || open("custom", true))))
            .when(aggs && q["compare"].is_null(), |v| v.child(mini("compare", "Compare", move || d.put("compare", first_compare(&d.query(), &d.columns()).into()))))
            .when(aggs && !some("having"), |v| v.child(mini("filter", "Filter results", move || open("having", true))))
            .when(!some("sort"), |v| v.child(mini("sort", "Sort", move || open("sort", true))))
            .when(!limited.get(), |v| v.child(mini("limit", "Limit", move || open("limit", true))))
    });
    view().child(steps).child(limit).child(rest)
}

fn new_sort(d: Desk) -> View {
    let (q, all) = (d.query(), d.columns());
    let put = move |mut s: Value, desc: bool| {
        s["desc"] = desc.into();
        d.sh.shut();
        d.push("sort", s);
    };
    if !grouped(&q) {
        return columns(&all, |_| true, move |_, c| put(json!({ "col": c.r }), c.is_num() || c.is_time()), None);
    }
    let aggs = 0..list(&q, "aggs").len();
    let mut keys: Vec<Value> = aggs.clone().map(|i| json!({ "agg": i })).collect();
    if q["compare"].is_string() {
        keys.extend(aggs.flat_map(|i| ["change", "before"].map(|part| json!({ "agg": i, "part": part }))));
    }
    keys.extend((0..list(&q, "groups").len()).map(|i| json!({ "group": i })));
    view().p(p(5.0)).children(keys.into_iter().map(|k| tap("", sort_label(&k, &q, &all), None, move || put(k.clone(), !k["agg"].is_null()))))
}

/// Pertanyaan tersimpan yang dipakai sebagai sumber, untuk dibaca kolomnya.
pub async fn card(id: i64) -> Result<Card, crate::data::Fail> {
    get(format!("/api/cards/{id}")).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renaming_a_formula_updates_everything_that_uses_it() {
        let mut q = json!({ "filters": [{ "col": { "custom": "Tax" } }, { "expr": "1" }], "aggs": [{ "fn": "sum", "col": { "custom": "Tax" } }, { "fn": "count" }], "columns": [{ "field": 1 }, { "custom": "Tax" }] });
        rename(&mut q, "Tax", "VAT");
        assert_eq!(q["filters"], json!([{ "col": { "custom": "VAT" } }, { "expr": "1" }]));
        assert_eq!((&q["aggs"], &q["columns"][1]), (&json!([{ "fn": "sum", "col": { "custom": "VAT" } }, { "fn": "count" }]), &json!({ "custom": "VAT" })));
    }

    #[test]
    fn calculations_only_offer_columns_that_make_sense() {
        let c = |ty: &str, s: Option<&str>| Pick { ty: ty.into(), semantic: s.map(String::from), ..Pick::default() };
        assert!(fits("sum", &c("float", None)) && !fits("sum", &c("int", Some("pk"))) && !fits("avg", &c("text", None)));
        assert!(fits("max", &c("date", None)) && fits("distinct", &c("bool", None)) && !fits("min", &c("bool", None)));
    }
}
