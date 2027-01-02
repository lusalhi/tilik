//! Penyunting satu saringan, untuk jenis kolom apa pun.
use crate::app::Shell;
use crate::data::{Fail, escape, get};
use crate::frame::guest;
use crate::format::{DAYS, MONTHS, iso, json_num, num, number, part, pieces, prefs, read_num, show, stamp};
use crate::hunt::{rule, tap};
use crate::look::*;
use crate::over::{Go, away, select};
use crate::query::{Pick, both, rel_text};
use crate::ui::*;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::rc::Rc;
use std::time::Duration;

/// Dipanggil dengan {op, args}.
pub type Save = Rc<dyn Fn(Value)>;

const TEXT: [(&str, &str); 8] = [("=", "is"), ("!=", "is not"), ("contains", "contains"), ("not_contains", "doesn't contain"), ("starts", "starts with"), ("ends", "ends with"), ("is_empty", "is empty"), ("not_empty", "is not empty")];
const NUM: [(&str, &str); 9] = [("=", "equal to"), ("!=", "not equal to"), ("between", "between"), (">", "greater than"), (">=", "at least"), ("<", "less than"), ("<=", "at most"), ("is_null", "is empty"), ("not_null", "is not empty")];
fn all(list: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    list.iter().map(|(k, l)| (*k, l.to_string())).collect()
}
fn known(list: &[(&'static str, &str)], op: &str) -> Option<&'static str> {
    list.iter().find(|o| o.0 == op).map(|o| o.0)
}

/// Kolom yang filternya dipilih dari daftar isi, bukan dari kalender atau batas angka.
pub fn has_list(c: &Pick) -> bool {
    !c.is_time() && c.ty != "bool" && (!c.is_num() || c.means(&["pk", "fk", "category"]))
}

/// old: saringan yang sedang disunting, kosong kalau baru. gone: hapus saringannya.
pub fn editor(sh: Shell, item: Pick, old: Value, save: Save, gone: Option<Go>) -> View {
    let quick = |name: &'static str, op: &'static str, args: Value| {
        let save = save.clone();
        tap("", name, None, move || save(json!({ "op": op, "args": args })))
    };
    if item.is_time() {
        return view().child(dates(sh, old, item.ty == "datetime", true, save)).when_some(gone, |v, go| v.child(row().px(p(14.0)).pb(p(12.0)).child(button(Kind::Bare, "trash", "Delete filter").on_press(move || away(&go)))));
    }
    if item.ty == "bool" {
        return view().p(p(5.0)).child(quick("Yes", "=", json!([true]))).child(quick("No", "=", json!([false]))).child(quick("Empty", "is_null", json!([]))).child(quick("Not empty", "not_null", json!([])))
            .when_some(gone, |v, go| v.child(rule()).child(tap("trash", "Delete filter", None, move || go())));
    }
    if has_list(&item) { words(sh, item, old, save, gone) } else { numbers(sh, item, old, save, gone) }
}
/// Tombol di bawah penyunting. ok: isiannya sudah lengkap.
fn foot(gone: Option<Go>, ok: impl Fn() -> bool + Clone + 'static, go: Go) -> View {
    let may = ok.clone();
    row().gap(p(8.0))
        .when_some(gone, |v, go| v.child(button(Kind::Bare, "trash", "Remove").on_press(move || away(&go))))
        .child(view().flex_1())
        .child(wait(button(Kind::Main, "", "Apply"), ok).on_press(move || if untracked(&may) { away(&go) }))
}

// Angka

/// Isian angka menjadi saringan. None: belum lengkap atau bukan angka.
fn number_cond(op: &str, a: &str, b: &str) -> Option<Value> {
    let args = match op {
        "is_null" | "not_null" => vec![],
        "=" | "!=" => {
            let list = a.split(';').map(read_num).collect::<Result<Vec<_>, _>>().ok()?;
            let list: Vec<Value> = list.into_iter().flatten().map(json_num).collect();
            if list.is_empty() {
                return None;
            }
            list
        }
        "between" => {
            let of = |v: Option<f64>| v.map_or(Value::Null, json_num);
            match (read_num(a).ok()?, read_num(b).ok()?) {
                (None, None) => return None,
                (Some(a), Some(b)) if a > b => vec![json_num(b), json_num(a)],
                (a, b) => vec![of(a), of(b)],
            }
        }
        _ => vec![json_num(read_num(a).ok()??)],
    };
    Some(json!({ "op": op, "args": args }))
}
fn numbers(sh: Shell, item: Pick, old: Value, save: Save, gone: Option<Go>) -> View {
    let args = old["args"].as_array().cloned().unwrap_or_default();
    let text = |v: Option<&Value>| v.and_then(number).map_or(String::new(), |n| num(n, 0, 8).replace('\u{2212}', "-"));
    let was = old["op"].as_str().unwrap_or("between");
    let (from, to) = match was {
        "bin" => (text(args.first()), text(Some(&Value::from(args.iter().filter_map(number).sum::<f64>())))),
        "=" | "!=" => (args.iter().map(|v| text(Some(v))).collect::<Vec<_>>().join("; "), String::new()),
        _ => (text(args.first()), text(args.get(1))),
    };
    let (op, a, b) = (signal(known(&NUM, was).unwrap_or("between")), signal(from), signal(to));
    let made = move || number_cond(op.get(), &a.get(), &b.get());
    let go: Go = Rc::new(move || if let Some(f) = untracked(made) {
        save(f);
    });
    let enter = go.clone();
    let edge = |v: Option<&Value>, or: &str| v.and_then(number).map_or(or.to_string(), |n| num(n, 0, 2));
    let stats = item.field.as_ref().and_then(|f| f.stats.as_ref());
    let (least, most) = (edge(stats.map(|s| &s.min), "From"), edge(stats.map(|s| &s.max), "To"));
    let box_ = move |t: Signal<String>, hold: String, first: bool| {
        let go = enter.clone();
        boxed(line(t, "", first).placeholder(hold).on_submit(move |_: &str| away(&go))).flex_1()
    };
    view().p(p(14.0)).gap(p(13.0))
        .child(select(sh, "Condition", move || op.get(), all(&NUM), move |v| op.set(v)))
        .child(dynamic(move || match op.get() {
            "is_null" | "not_null" => None,
            "between" => Some(row().gap(p(8.0)).child(box_(a, least.clone(), true)).child(say("to", 450, 14.0, 21.0)).child(box_(b, most.clone(), false))),
            o => Some(row().child(box_(a, if o == "=" || o == "!=" { "Separate with semicolons" } else { "Number" }.into(), true))),
        }))
        .child(foot(gone, move || made().is_some(), go))
}

// Tulisan dan pilihan

fn words(sh: Shell, item: Pick, old: Value, save: Save, gone: Option<Go>) -> View {
    let args: Vec<Value> = old["args"].as_array().into_iter().flatten().filter(|v| !v.is_null()).cloned().collect();
    let many = item.field.as_ref().and_then(|f| f.stats.as_ref()).is_some_and(|s| s.distinct > 2000.0) && item.ty == "text";
    let was = match old["op"].as_str() {
        Some("is_null") => "is_empty",
        Some("not_null") => "not_empty",
        o => o.and_then(|o| known(&TEXT, o)).unwrap_or(if many && item.within.is_none() || item.means(&["long_text"]) { "contains" } else { "=" }),
    };
    let lists = |o: &str| o == "=" || o == "!=";
    let typed = if lists(was) { String::new() } else { args.iter().map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)).collect::<Vec<_>>().join("; ") };
    let (op, picked, text) = (signal(was), signal(Rc::new(if lists(was) { args } else { Vec::new() })), signal(typed));
    let made = move || {
        let o = op.get();
        let args = match o {
            "is_empty" | "not_empty" => Vec::new(),
            _ if lists(o) => Some(picked.get().to_vec()).filter(|l| !l.is_empty())?,
            _ => Some(text.with(|t| t.split(';').map(str::trim).filter(|s| !s.is_empty()).map(Value::from).collect::<Vec<_>>())).filter(|l| !l.is_empty())?,
        };
        Some(json!({ "op": o, "args": args }))
    };
    let go: Go = Rc::new(move || if let Some(f) = untracked(made) {
        save(f);
    });
    let enter = go.clone();
    // Berganti dari "is" ke "is not" tidak memuat ulang daftarnya.
    let mode = computed(move || match op.get() {
        o if lists(o) => 0,
        "is_empty" | "not_empty" => 2,
        _ => 1,
    });
    view().p(p(14.0)).gap(p(13.0))
        .child(select(sh, "Condition", move || op.get(), all(&TEXT), move |v| op.set(v)))
        .child(dynamic(move || match mode.get() {
            0 => Some(values(item.clone(), picked)),
            1 => {
                let go = enter.clone();
                Some(typed_words(text, move || away(&go)))
            }
            _ => None,
        }))
        .child(foot(gone, move || made().is_some(), go))
}
fn typed_words(text: Signal<String>, done: impl Fn() + 'static) -> View {
    crate::ui::typed(text, "Text to find", true, done)
}
fn same(a: &Value, b: &Value) -> bool {
    let t = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_string);
    t(a) == t(b)
}
#[derive(Clone, Default)]
struct Got {
    list: Vec<Value>,
    more: bool,
    busy: bool,
    bad: Option<Fail>,
}
/// Isi unik sebuah kolom, dan apakah masih ada yang lain. within membatasinya ke isi yang cocok dengan filter lain.
pub async fn load_values(field: i64, q: &str, within: Option<&Value>) -> Result<(Vec<Value>, bool), Fail> {
    let only = within.map_or(String::new(), |w| format!("&within={}", escape(&w.to_string())));
    let v = if guest() { crate::guest::choices(field, q, within).await? } else { get::<Value>(format!("/api/fields/{field}/values?q={}{only}", escape(q))).await? };
    Ok((v["values"].as_array().cloned().unwrap_or_default(), v["more"] == true))
}
/// Pilih satu atau banyak nilai dari isi kolomnya, atau ketik sendiri.
fn values(item: Pick, picked: Signal<Rc<Vec<Value>>>) -> View {
    let field = item.field.as_ref().map(|f| f.id);
    let within = item.within.clone();
    let named = within.as_ref().map(|w| both(&w.names));
    let (q, turn) = (signal(String::new()), signal(0u32));
    let got = signal_with(Got { busy: field.is_some(), ..Got::default() }, SignalEquals::Never);
    effect(move || {
        let (Some(f), t) = (field, q.get()) else { return };
        let n = turn.get_untracked() + 1;
        turn.set(n);
        got.update(|g| g.busy = true);
        let within = within.clone();
        spawn(async move {
            if !t.is_empty() {
                timer(Duration::from_millis(180)).await;
                if turn.get_untracked() != n {
                    return;
                }
            }
            let new = match load_values(f, &t, within.as_ref().map(|w| &w.from)).await {
                Ok((list, more)) => Got { list, more, ..Got::default() },
                Err(e) => Got { bad: Some(e), ..Got::default() },
            };
            if turn.get_untracked() == n {
                got.set(new);
            }
        });
    });
    let flip = move |v: &Value| picked.update(|l| {
        let mut next = l.to_vec();
        match next.iter().position(|x| same(x, v)) {
            Some(i) => _ = next.remove(i),
            None => next.push(v.clone()),
        }
        *l = Rc::new(next);
    });
    // Yang diketik, sebagai nilai kolomnya.
    let numeric = item.is_num();
    let read = move |t: &str| match t.trim() {
        "" => None,
        t if numeric => read_num(t).ok().flatten().map(json_num),
        t => Some(Value::from(t)),
    };
    let hit = move |t: &str| got.with(|g| g.list.iter().find(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string).eq_ignore_ascii_case(t.trim())).cloned());
    let clear = move || q.set(String::new());
    let enter = move |t: &str| if let Some(v) = untracked(|| hit(t)).or_else(|| read(t)) {
        flip(&v);
        clear();
    };
    let (col, none) = (item.col(), named.clone());
    let body = dynamic(move || {
        let (g, t, on) = (got.get(), q.get(), picked.get());
        let has = |v: &Value| on.iter().any(|x| same(x, v));
        let mut out: Vec<AnyElement> = Vec::new();
        if let Some(v) = read(&t).filter(|v| hit(&t).is_none() && !has(v)) {
            out.push(tap("plus", format!("Use \"{}\"", t.trim()), None, move || {
                flip(&v);
                clear();
            }).into_element());
        }
        // Yang sudah dipilih tetap terlihat walau tidak ada di daftarnya.
        let far: Vec<Value> = if t.is_empty() { on.iter().filter(|v| !g.list.iter().any(|x| same(x, v))).cloned().collect() } else { Vec::new() };
        for v in far.into_iter().chain(g.list.iter().cloned()) {
            let (mine, name) = (v.clone(), if v == "" { "(empty text)".into() } else { show(&v, &col, &crate::format::Fmt::default()) });
            out.push(check(name, move || picked.with(|l| l.iter().any(|x| same(x, &mine))), move |_| flip(&v)).into_element());
        }
        let tell = |t: &str| say(t.to_string(), 450, 13.0, 19.5).text_color(INK2).p(p(12.0)).into_element();
        if out.is_empty() && !g.busy {
            out.push(tell(&match (&g.bad, &none) {
                (Some(e), _) => e.message.clone(),
                (_, Some(m)) if t.is_empty() => format!("No values match {m}."),
                _ => if field.is_some() { "No matching values." } else { "No values yet." }.into(),
            }));
        }
        if g.more {
            out.push(tell("Only the first 200 values. Type to find others."));
        }
        out
    });
    view().rounded(p(8.0)).border(p(1.0)).border_color(LINE).overflow_hidden()
        .child(row().h(p(43.0)).px(p(14.0)).gap(p(9.0)).border_b(p(1.0)).border_b_color(LINE2).text_color(INK3).child(icon("search", 16.0)).child(bound(q, if field.is_some() { "Search or type a value" } else { "Type a value, then Enter" }, true).on_submit(move |t: &str| enter(t))).child(when(move || got.with(|g| g.busy), || spinner(14.0))))
        .child(vertical_scroll().max_h(p(230.0)).child(view().min_h(p(43.0)).p(p(5.0)).child(body)))
        .when_some(named, |v, m| v.child(when(move || got.with(|g| !g.list.is_empty()), move || say(format!("Only values that match {m}."), 450, 12.5, 18.75).text_color(INK2).px(p(14.0)).py(p(8.0)).border_t(p(1.0)).border_t_color(LINE2))))
}

// Waktu

/// Pilihan cepat. n = 0 berarti satuan yang sedang berjalan.
const QUICK: [&[(i64, &str)]; 3] = [&[(0, "day"), (1, "day"), (7, "day"), (30, "day")], &[(0, "week"), (1, "week"), (0, "month"), (1, "month"), (3, "month"), (12, "month")], &[(0, "year"), (1, "year")]];
const PARTS: [(&str, &str); 4] = [("day_of_week", "Day of week"), ("month_of_year", "Month of year"), ("hour_of_day", "Hour of day"), ("quarter_of_year", "Quarter")];
const UNITS: [(&str, &str); 7] = [("minute", "minutes"), ("hour", "hours"), ("day", "days"), ("week", "weeks"), ("month", "months"), ("quarter", "quarters"), ("year", "years")];
fn quick_of(n: i64, unit: &str) -> Value {
    if n == 0 { json!({ "dir": "this", "unit": unit }) } else { json!({ "dir": "past", "n": n, "unit": unit }) }
}
fn same_rel(a: &Value, b: &Value) -> bool {
    a["dir"] == b["dir"] && a["unit"] == b["unit"] && (a["dir"] == "this" || a["n"].as_i64().unwrap_or(1) == b["n"].as_i64().unwrap_or(1)) && (a["current"] == true) == (b["current"] == true)
}
fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |a| a.to_uppercase().collect::<String>() + c.as_str())
}
/// Tanggal yang diketik, dalam bentuk yang dimengerti mesin.
fn day_of(t: &str, clock: bool) -> Option<String> {
    let t = t.trim().replace('T', " ");
    let d = pieces(&t)?;
    // 31 Februari tidak ada.
    let full = iso(stamp(&t)?, true);
    if pieces(&full).is_none_or(|x| (x.m, x.d) != (d.m, d.d)) || d.h > 23 || d.i > 59 {
        return None;
    }
    Some(if clock { full[..16].replace(' ', "T") } else { full[..10].to_string() })
}

/// Saringan waktu. blanks: boleh memilih yang kosong saja.
pub fn dates(sh: Shell, old: Value, clock: bool, blanks: bool, save: Save) -> View {
    let (op, args) = (old["op"].as_str().unwrap_or_default().to_string(), old["args"].as_array().cloned().unwrap_or_default());
    let first = args.first().cloned().unwrap_or_default();
    let is_quick = op == "rel" && QUICK.iter().flat_map(|g| g.iter()).any(|(n, u)| same_rel(&quick_of(*n, u), &first));
    let tab = signal(match op.as_str() {
        "" | "is_null" | "not_null" => 0,
        "rel" => if is_quick { 0 } else { 1 },
        "part" => 3,
        _ => 2,
    });
    // Isian tiap tab bertahan selama kotaknya terbuka.
    let text = |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or_default().to_string();
    let rel = signal(if op == "rel" { first.clone() } else { json!({ "dir": "past", "n": 14, "unit": "day" }) });
    let many = signal(rel.with_untracked(|r| r["n"].as_i64().unwrap_or(1).to_string()));
    let today = prefs().now.get(..10).unwrap_or_default().to_string();
    let (kind, from, to) = match op.as_str() {
        "bucket" => ("between", text(args.get(1)).chars().take(10).collect(), text(args.get(1)).chars().take(10).collect()),
        "on" => ("on", text(args.first()), String::new()),
        "before" => ("before", text(args.first()), String::new()),
        "after" => ("after", text(args.first()), String::new()),
        "between" => ("between", text(args.first()), text(args.get(1))),
        _ => ("between", String::new(), today),
    };
    let timed = clock && (from.contains('T') || to.contains('T'));
    let cal = Cal { op: signal(kind), a: signal(from.replace('T', " ")), b: signal(to.replace('T', " ")), clock: signal(timed), last: signal(false) };
    let piece = signal(if op == "part" { PARTS.iter().find(|x| first == x.0).map_or("day_of_week", |x| x.0) } else { "day_of_week" });
    let set = signal(Rc::new(if op == "part" { args.get(1).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_i64).collect() } else { Vec::<i64>::new() }));
    let made = move || match tab.get() {
        1 => {
            let mut r = rel.get();
            if r["dir"] == "this" {
                return Some(json!({ "op": "rel", "args": [{ "dir": "this", "unit": r["unit"] }] }));
            }
            r["n"] = many.with(|t| t.trim().parse::<i64>().ok().filter(|n| (1..=9999).contains(n)))?.into();
            Some(json!({ "op": "rel", "args": [r] }))
        }
        2 => cal.cond(),
        3 => set.with(|s| (!s.is_empty()).then(|| json!({ "op": "part", "args": [piece.get(), **s] }))),
        _ => None,
    };
    let go: Go = {
        let save = save.clone();
        Rc::new(move || if let Some(f) = untracked(made) {
            save(f);
        })
    };
    let ready = move || made().is_some();
    view()
        .child(view().px(p(14.0)).pt(p(12.0)).child(seg("How to pick the time", move || tab.get(), vec![(0, "Quick", ""), (1, "Relative", ""), (2, "Calendar", ""), (3, "Recurring", "")], move |t| tab.set(t))))
        .child(dynamic(move || match tab.get() {
            0 => quick(&old, blanks, &save),
            1 => relative(sh, rel, many, clock),
            2 => cal.view(clock),
            _ => recurring(sh, piece, set, clock),
        }))
        .child(when(move || tab.get() != 0, move || view().px(p(14.0)).pb(p(12.0)).child(foot(None, ready, go.clone()))))
}
fn quick(old: &Value, blanks: bool, save: &Save) -> View {
    let one = |name: String, on: bool, v: Value| {
        let save = save.clone();
        tap("", name, Some(on), move || save(v.clone()))
    };
    let mut rows = Vec::new();
    for g in QUICK {
        rows.extend(g.iter().map(|(n, u)| {
            let r = quick_of(*n, u);
            one(cap(&rel_text(&r)), old["op"] == "rel" && same_rel(&r, &old["args"][0]), json!({ "op": "rel", "args": [r] }))
        }));
        rows.push(rule());
    }
    if blanks {
        rows.extend([("not_null", "Not empty"), ("is_null", "Empty")].map(|(op, name)| one(name.into(), old["op"] == op, json!({ "op": op, "args": [] }))));
    } else {
        rows.pop();
    }
    view().child(vertical_scroll().max_h(p(400.0)).child(view().p(p(5.0)).children(rows)))
}
fn relative(sh: Shell, rel: Signal<Value>, many: Signal<String>, clock: bool) -> View {
    let get = move |k: &'static str| rel.with(|r| r[k].as_str().unwrap_or_default().to_string());
    let put = move |k: &'static str, v: Value| rel.update(|r| r[k] = v);
    let list = |l: &[(&str, &str)]| l.iter().map(|(k, n)| (k.to_string(), n.to_string())).collect::<Vec<_>>();
    let running = move || get("dir") == "this";
    view().p(p(14.0)).gap(p(8.0))
        .child(row().gap(p(8.0))
            .child(select(sh, "Direction", move || get("dir"), list(&[("past", "Previous"), ("this", "Current"), ("next", "Next")]), move |v| put("dir", v.into())).flex_1())
            .child(when(move || !running(), move || boxed(line(many, "", false)).w(p(64.0))))
            .child(select(sh, "Unit", move || get("unit"), list(if clock { &UNITS } else { &UNITS[2..] }), move |v| put("unit", v.into())).flex_1()))
        .child(dynamic(move || {
            let unit = get("unit");
            (!running()).then(|| check(format!("Include {}", if unit == "day" { "today".into() } else { format!("this {unit}") }), move || rel.with(|r| r["current"] == true), move |on| rel.update(|r| if on { r["current"] = true.into() } else { crate::query::unset(r, "current") })))
        }))
}
fn recurring(sh: Shell, piece: Signal<&'static str>, set: Signal<Rc<Vec<i64>>>, clock: bool) -> View {
    let kinds: Vec<_> = PARTS.iter().filter(|x| clock || x.0 != "hour_of_day").map(|(k, l)| (*k, l.to_string())).collect();
    view().p(p(14.0)).gap(p(13.0))
        .child(select(sh, "Part of time", move || piece.get(), kinds, move |k| {
            piece.set(k);
            set.set(Rc::default());
        }))
        .child(dynamic(move || {
            let k = piece.get();
            let span = match k {
                "day_of_week" => 1..=DAYS.len() as i64,
                "month_of_year" => 1..=MONTHS.len() as i64,
                "quarter_of_year" => 1..=4,
                _ => 0..=23,
            };
            view().flex_row().flex_wrap().gap(p(6.0)).children(span.map(|n| {
                let on = move || set.with(|s| s.contains(&n));
                let name = part(&n.into(), k);
                row().h(p(28.0)).px(p(9.0)).min_w(p(if k == "hour_of_day" { 45.0 } else { 0.0 })).justify_center().rounded(p(8.0)).border(p(1.0)).border_color(move || if on() { ACTION } else { LINE }).bg(move || if on() { ACTION } else { RAISE }).text_color(move || if on() { ON_ACTION } else { INK })
                    .cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Checkbox).label(name.clone())
                    .on_press(move || set.update(|s| {
                        let mut next: Vec<i64> = s.iter().copied().filter(|x| *x != n).collect();
                        if next.len() == s.len() {
                            next.push(n);
                            next.sort();
                        }
                        *s = Rc::new(next);
                    }))
                    .child(say(name, 600, 12.5, 18.75))
            }))
        }))
}

/// Pilih satu tanggal. save dipanggil dengan null kalau dikosongkan.
pub fn day(old: &str, save: Save) -> View {
    let cal = Cal { op: signal("on"), a: signal(old.to_string()), b: signal(String::new()), clock: signal(false), last: signal(false) };
    let made = move || cal.a.with(|t| if t.trim().is_empty() { Some(Value::Null) } else { day_of(t, false).map(Value::from) });
    let go: Go = Rc::new(move || if let Some(v) = untracked(made) {
        save(v);
    });
    let enter = go.clone();
    view().p(p(14.0)).gap(p(11.0))
        .child(boxed(bound(cal.a, "YYYY-MM-DD", true).on_submit(move |_: &str| away(&enter))))
        .child(cal.grid(cal.month()))
        .child(foot(None, move || made().is_some(), go))
}

/// Rentang yang dipilih di kalender.
#[derive(Clone, Copy)]
struct Cal {
    op: Signal<&'static str>,
    a: Signal<String>,
    b: Signal<String>,
    clock: Signal<bool>,
    /// Klik berikutnya di kalender mengisi tanggal akhirnya.
    last: Signal<bool>,
}
impl Cal {
    fn cond(&self) -> Option<Value> {
        let clock = self.clock.get();
        let of = |s: &Signal<String>| s.with(|t| day_of(t, clock));
        let (op, a) = (self.op.get(), of(&self.a)?);
        let args = if op == "between" {
            let b = of(&self.b)?;
            if a > b { vec![b, a] } else { vec![a, b] }
        } else {
            vec![a]
        };
        Some(json!({ "op": op, "args": args }))
    }
    /// Bulan yang tampil, mulai dari tanggal yang terisi.
    fn month(self) -> Signal<i64> {
        let start = untracked(|| self.a.with(|t| day_of(t, false)).or_else(|| self.b.with(|t| day_of(t, false)))).unwrap_or_else(|| prefs().now.get(..10).unwrap_or("2026-01-01").to_string());
        signal(pieces(&start).map_or(24312, |d| d.y * 12 + d.m - 1))
    }
    fn view(self, clock: bool) -> View {
        let Cal { op, a, b, clock: timed, last } = self;
        let hold = move || if timed.get() { "YYYY-MM-DD HH:MM" } else { "YYYY-MM-DD" };
        let one = move |t: Signal<String>, end: bool| {
            let me = element_ref();
            me.on_focus_in(move || last.set(end));
            dynamic(move || {
                let h = hold();
                boxed(bound(t, h, false)).element_ref(&me).flex_1()
            })
        };
        let two = move || op.get() == "between";
        view().p(p(14.0)).gap(p(11.0))
            .child(seg("Time bounds", move || op.get(), vec![("between", "Range", ""), ("on", "On", ""), ("before", "Before", ""), ("after", "After", "")], move |v| {
                op.set(v);
                last.set(false);
            }))
            .child(row().gap(p(8.0)).child(one(a, false)).child(when(two, move || row().flex_1().gap(p(8.0)).child(say("to", 450, 14.0, 21.0)).child(one(b, true)))))
            .child(self.grid(self.month()))
            .when(clock, |v| v.child(check("Include time", move || timed.get(), move |on| {
                timed.set(on);
                for t in [a, b] {
                    if let Some(d) = untracked(|| t.with(|t| day_of(t, on))) {
                        t.set(d.replace('T', " "));
                    }
                }
            })))
    }
    fn grid(self, month: Signal<i64>) -> View {
        let Cal { op, a, b, last, clock } = self;
        let sunday = prefs().sunday;
        let head = move || month.with(|m| format!("{} {}", MONTHS[m.rem_euclid(12) as usize], m.div_euclid(12)));
        let turn = move |by: i64| move || month.update(|m| *m += by);
        let mut names: Vec<&str> = DAYS.iter().map(|d| &d[..2]).collect();
        if sunday {
            names.rotate_right(1);
        }
        let pick = move |d: String| {
            let two = op.get_untracked() == "between";
            let end = two && last.get_untracked();
            let t = if end { b } else { a };
            // Jam yang sudah diketik tidak hilang.
            let time = t.with_untracked(|t| t.get(10..).unwrap_or_default().to_string());
            t.set(if clock.get_untracked() { d.clone() + if time.is_empty() { " 00:00" } else { &time } } else { d.clone() });
            // Rentang baru: tanggal akhir yang lebih awal ikut dikosongkan.
            if two && !end && b.with_untracked(|b| b.get(..10).is_some_and(|b| b < d.as_str())) {
                b.set(String::new());
            }
            last.set(two && !end);
        };
        view().gap(p(4.0))
            .child(row().child(tool("Previous month", 28.0, icon("chevLeft", 15.0)).on_press(turn(-1))).child(row().flex_1().justify_center().child(say(move || SharedString::from(head()), 650, 13.0, 19.5))).child(tool("Next month", 28.0, icon("chevRight", 15.0)).on_press(turn(1))))
            .child(row().children(names.into_iter().map(|d| row().flex_1().justify_center().child(say(d.to_string(), 600, 11.5, 17.0).text_color(INK3)))))
            .child(dynamic(move || {
                let m = month.get();
                let (y, mm) = (m.div_euclid(12), m.rem_euclid(12) + 1);
                let first = stamp(&format!("{y:04}-{mm:02}-01")).unwrap_or(0) / 86400;
                // 1 Januari 1970 hari Kamis.
                let lead = (first + if sunday { 4 } else { 3 }).rem_euclid(7);
                let now = prefs().now.get(..10).unwrap_or_default().to_string();
                (0..6).map(|w| row().children((0..7).map(|k| {
                    let d = iso((first - lead + w * 7 + k) * 86400, false);
                    let (mine, inside) = (pieces(&d).is_some_and(|x| x.m == mm), d.clone());
                    let state = computed(move || {
                        let day = |s: Signal<String>| s.with(|t| day_of(t, false));
                        let (from, to) = (day(a), if op.get() == "between" { day(b) } else { None });
                        if from.as_ref() == Some(&inside) || to.as_ref() == Some(&inside) { 2 } else if from.is_some_and(|f| f < inside) && to.is_some_and(|t| inside < t) { 1 } else { 0 }
                    });
                    let (today, name) = (d == now, d.get(8..).unwrap_or_default().trim_start_matches('0').to_string());
                    row().flex_1().h(p(29.0)).justify_center().rounded(move || p(if state.get() == 1 { 0.0 } else { 7.0 })).cursor_pointer().accessible(true).role(AccessibilityRole::Button).label(d.clone())
                        .bg(move || match state.get() {
                            2 => ACTION,
                            1 => WASH,
                            _ => fade(RAISE, 0.0, 0.0),
                        })
                        .text_color(move || match state.get() {
                            2 => ON_ACTION,
                            _ if mine => INK,
                            _ => INK3,
                        })
                        .on_press(move || pick(d.clone()))
                        .child(say(name, if today { 800 } else { 500 }, 12.5, 18.0).tabular_nums())
                }))).collect::<Vec<View>>()
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_conditions_wait_until_they_make_sense() {
        assert_eq!(number_cond("between", "50,000", ""), Some(json!({ "op": "between", "args": [50000, null] })));
        assert_eq!(number_cond("between", "9", "2"), Some(json!({ "op": "between", "args": [2, 9] })));
        assert_eq!(number_cond("=", "1; 2.5;", ""), Some(json!({ "op": "=", "args": [1, 2.5] })));
        assert_eq!(number_cond(">", "abc", ""), None);
        assert_eq!(number_cond("between", "", ""), None);
        assert_eq!(number_cond("is_null", "x", ""), Some(json!({ "op": "is_null", "args": [] })));
    }

    #[test]
    fn typed_dates_must_exist() {
        assert_eq!(day_of("2026-02-28", false).as_deref(), Some("2026-02-28"));
        assert_eq!(day_of("2026-02-31", false), None);
        assert_eq!(day_of("2026-02-28 9:30", true).as_deref(), Some("2026-02-28T09:30"));
        assert_eq!(day_of("2026-02-28 09:30", false).as_deref(), Some("2026-02-28"));
        assert_eq!(day_of("28 Feb", false), None);
    }
}
