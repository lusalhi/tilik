//! Variabel SQL: pengaturannya di panel kiri, dan isiannya di atas hasil. Pasangannya di web: params.js dan VarPanel di sql.js.
use crate::app::Shell;
use crate::ask::Desk;
use crate::data::filled;
use crate::filter::{dates, day, editor};
use crate::format::{json_num, number, read_num};
use crate::hunt::columns;
use crate::look::*;
use crate::over::{Go, away, select};
use crate::query::{Book, Pick, columns_of, cond_text, unset};
use crate::soft::*;
use crate::ui::*;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::rc::Rc;

const KINDS: [(&str, &str); 4] = [("text", "Text"), ("number", "Number"), ("date", "Date"), ("field", "Column filter")];

/// Isian yang mengikuti nilai di luar, tanpa menimpa ketikan yang artinya sama.
fn kept(now: impl Fn() -> String + 'static, set: impl Fn(&str) + 'static, same: fn(&str, &str) -> bool, hold: String) -> View {
    let (now, set) = (computed(now), Rc::new(set));
    let text = signal(now.get_untracked());
    effect(move || {
        let v = now.get();
        if !text.with_untracked(|t| same(t, &v)) {
            text.set(v);
        }
    });
    boxed(line(text, "", false).placeholder(hold).value(move || text.get()).on_change(move |t: &str| {
        text.set(t.to_string());
        set(t);
    }))
}
fn exact(a: &str, b: &str) -> bool {
    a == b
}
fn as_number(a: &str, b: &str) -> bool {
    a == b || read_num(a).is_ok() && read_num(a) == read_num(b)
}
/// Nilai bawaan sebagai tulisan.
fn plain_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

/// Pengaturan tiap variabel {{nama}} yang muncul di SQL.
pub fn panel(d: Desk) -> View {
    let names = computed(move || d.vars_of().iter().map(|(k, _)| k.clone()).collect::<Vec<_>>());
    view().flex_1().min_h(p(0.0)).child(scroll().flex_1().child(dynamic(move || {
        let all = names.get();
        if all.is_empty() { help() } else { view().children(all.into_iter().map(|k| one(d, k))) }
    })))
}
fn help() -> View {
    let t = |t: &str| text(t.to_string()).font_weight(FontWeight(450)).text_size(p(13.0)).line_height(p(20.0)).text_color(INK2);
    let code = |t: &str| text(t.to_string()).font_family(MONO).text_size(p(12.0)).text_color(INK);
    view().px(p(16.0)).py(p(14.0)).gap(p(9.0))
        .child(t("Write ").child(code("{{name}}")).child(text(" in the SQL to create an input you can change.")))
        .child(t("The part inside ").child(code("[[ ... ]]")).child(text(" is only used when its input is filled in. Example:")))
        .child(view().bg(WASH).rounded(p(8.0)).px(p(12.0)).py(p(10.0)).child(say("SELECT * FROM orders\nWHERE 1 = 1\n[[AND channel = {{channel}}]]", 500, 12.0, 19.2).font_family(MONO).text_color(INK2).selectable(true)))
}
fn one(d: Desk, k: String) -> View {
    let (sh, k) = (d.sh, Rc::<str>::from(k));
    let of = {
        let k = k.clone();
        move |f: &'static str| d.ask.with(|a| a["native"]["vars"][&*k][f].clone())
    };
    let put = {
        let k = k.clone();
        move |f: &'static str, v: Value| d.set_var(&k, f, v)
    };
    let kind = {
        let of = of.clone();
        computed(move || of("type").as_str().and_then(|t| KINDS.iter().find(|x| x.0 == t)).map_or("text", |x| x.0))
    };
    let (label, set_kind, set_label) = (of.clone(), put.clone(), put.clone());
    let rest = {
        let k = k.clone();
        dynamic(move || {
            let (of, put) = (of.clone(), put.clone());
            if kind.get() == "field" {
                return linked(d, &k, of, put);
            }
            let (kind, now) = (kind.get(), move || plain_text(&of("default")));
            let name = match kind {
                "date" => "YYYY-MM-DD",
                _ => "",
            };
            view().child(field("Default value", kept(now, move |t| put("default", typed_as(kind, t)), if kind == "number" { as_number } else { exact }, name.into())))
        })
    };
    view().px(p(16.0)).py(p(14.0)).gap(p(11.0)).border_b(p(1.0)).border_b_color(LINE2)
        .child(say(format!("{{{{{k}}}}}"), 600, 13.0, 19.5).font_family(MONO))
        .child(view().flex_row().gap(p(8.0))
            .child(field("Type", select(sh, "Type", move || kind.get(), KINDS.iter().map(|(k, l)| (*k, l.to_string())).collect(), move |t| set_kind("type", t.into()))).flex_1().min_w(p(0.0)))
            .child(field("Label", kept(move || plain_text(&label("label")), move |t| set_label("label", t.into()), exact, k.to_string())).flex_1().min_w(p(0.0))))
        .child(rest)
}
/// Variabel yang menyaring sebuah kolom.
fn linked(d: Desk, k: &str, of: impl Fn(&'static str) -> Value + Clone + 'static, put: impl Fn(&'static str, Value) + Clone + 'static) -> View {
    let (id, alias, set) = (of.clone(), of, put.clone());
    let shown = move || {
        let id = id("field").as_i64();
        d.book.with(|b| b.as_ref().zip(id).and_then(|(b, id)| b.field(id)).map_or("Pick a column".to_string(), |(t, f)| format!("{} \u{2192} {}", t.label, f.label)))
    };
    let me = element_ref();
    let pick = row().element_ref(&me).h(p(36.0)).pl(p(11.0)).pr(p(10.0)).gap(p(8.0)).rounded(p(8.0)).border(p(1.0)).border_color(EDGE).bg(CARD).soft().hover(|s| s.border_color(INK3)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Combobox).label("Column")
        .child(say(move || SharedString::from(shown()), 550, 14.0, 21.0).text_color(INK).truncate().flex_1()).child(icon("chevDown", 14.0).text_color(INK3))
        .on_press(move || {
            let (Some(b), put) = (d.book(), put.clone()) else { return };
            d.sh.panel_by(&me, 320.0, move || {
                let put = put.clone();
                let all: Vec<_> = b.tables.iter().filter(|t| !t.hidden).filter_map(|t| columns_of(&json!({ "source": { "table": t.id } }), &b, &Default::default()).into_iter().next()).collect();
                columns(&all, |c| c.r["field"].is_i64(), move |_, c| {
                    d.sh.shut();
                    put("field", c.r["field"].clone());
                }, None)
            });
        });
    let note = format!("Fill this in if the table has an alias, such as \"t\". Write {{{{{k}}}}} on its own, without a column name or equals sign.");
    view().gap(p(11.0)).child(field("Column", pick))
        .child(field("Table alias", kept(move || plain_text(&alias("alias")), move |t| set("alias", if t.trim().is_empty() { Value::Null } else { t.into() }), exact, String::new())).child(say(note, 450, 12.0, 18.0).text_color(INK3)))
}
/// Ketikan menjadi nilai menurut jenis variabelnya. Kosong atau belum terbaca: tidak ada nilainya.
fn typed_as(kind: &str, t: &str) -> Value {
    match kind {
        _ if t.trim().is_empty() => Value::Null,
        "number" => read_num(t).ok().flatten().map_or(Value::Null, json_num),
        _ => t.into(),
    }
}

/// Satu isian di atas hasil.
#[derive(Clone, PartialEq)]
struct Slot {
    id: String,
    name: String,
    kind: String,
    /// Kolom asal pilihannya.
    col: Option<Pick>,
}
fn slot(id: &str, v: &Value, b: Option<&Book>) -> Slot {
    let col = v["field"].as_i64().filter(|_| v["type"] == "field").and_then(|f| b?.field(f)).map(|(_, f)| Pick::of(Value::Null, f));
    Slot { id: id.into(), name: v["label"].as_str().filter(|l| !l.is_empty()).unwrap_or(id).into(), kind: v["type"].as_str().unwrap_or("text").into(), col }
}
/// Nilainya dalam beberapa kata.
fn told(s: &Slot, v: &Value) -> String {
    let word = |v: &Value| number(v).filter(|_| v.is_number()).map_or_else(|| plain_text(v), |n| crate::format::num(n, 0, 8));
    match v {
        Value::Object(o) => cond_text(o.get("op").and_then(Value::as_str).unwrap_or_default(), v["args"].as_array().map_or(&[], Vec::as_slice), s.col.as_ref().is_some_and(Pick::is_num)),
        Value::Array(a) => a.iter().map(word).collect::<Vec<_>>().join(", "),
        v => word(v),
    }
}
/// Variabel yang sedang terisi, dalam kata-kata.
pub fn said(d: Desk) -> Vec<String> {
    d.book.with(|b| d.vars_of().iter().filter_map(|(k, v)| {
        let (s, v) = (slot(k, v, b.as_deref()), d.vars.with(|v| v.get(k).cloned()).unwrap_or_else(|| v["default"].clone()));
        is_set(&v).then(|| format!("{}: {}", s.name, told(&s, &v)))
    }).collect())
}
/// Baris isian semua variabel. Tidak ada kalau SQL-nya tidak memakai variabel.
pub fn chips(d: Desk) -> AnyElement {
    let all = computed(move || d.book.with(|b| d.vars_of().iter().map(|(k, v)| slot(k, v, b.as_deref())).collect::<Vec<_>>()));
    dynamic(move || {
        let all = all.get();
        (!all.is_empty()).then(|| view().flex_row().flex_wrap().gap(p(8.0)).px(p(12.0)).py(p(9.0)).flex_none().border_b(p(1.0)).border_b_color(LINE2).children(all.into_iter().map(|s| chip(d, Rc::new(s)))))
    }).into_element()
}
fn chip(d: Desk, s: Rc<Slot>) -> View {
    let (id, gone, see) = (s.id.clone(), s.id.clone(), s.clone());
    let now = computed(move || d.vars.with(|v| v.get(&id).cloned()).unwrap_or_else(|| d.ask.with(|a| a["native"]["vars"][&id]["default"].clone())));
    param(s.name.clone(), false, now, move |v| told(&see, v), move |me| {
        let (s, was) = (s.clone(), now.get_untracked());
        d.sh.panel_by(&me, 320.0, move || {
            let id = s.id.clone();
            let save: Rc<dyn Fn(Value)> = Rc::new(move |v| {
                d.sh.shut();
                d.fill(&id, Some(v).filter(|v| !v.is_null()));
            });
            input_for(d.sh, &s, was.clone(), save)
        });
    }, move || d.fill(&gone, None))
}
/// Satu isian: namanya, isinya dalam beberapa kata, dan tombol untuk mengosongkannya. calm: tanpa garis tepi selama belum diisi.
pub fn param(name: String, calm: bool, now: Memo<Value>, told: impl Fn(&Value) -> String + 'static, open: impl Fn(ElementRef) + 'static, clear: impl Fn() + 'static) -> View {
    let (on, me, clear) = (move || now.with(is_set), element_ref(), Rc::new(clear));
    let at = me.clone();
    row().element_ref(&me).h(p(34.0)).flex_none().rounded(p(8.0)).border(p(1.0)).soft().hover(move |s| if calm { s.bg(WASH) } else { s.border_color(INK3) })
        .bg(move || if calm && !on() { WELL } else { CARD }).border_color(move || if on() { ACTION } else if calm { WELL } else { EDGE })
        .child(row().h_full().pl(p(12.0)).pr(move || p(if on() { 6.0 } else { 10.0 })).gap(p(7.0)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label(name.clone()).on_press(move || open(at.clone()))
            .child(say(name, 600, 14.0, 21.0).text_color(move || if calm && !on() { INK } else { INK2 }).whitespace_nowrap())
            .child(dynamic(move || on().then(|| say(now.with(|v| told(v)), 650, 14.0, 21.0).truncate().max_w(p(300.0)))))
            .child(icon("chevDown", 13.0)))
        .child(when(on, move || {
            let clear = clear.clone();
            tool("Clear", 26.0, icon("x", 12.0)).mr(p(3.0)).on_press(move || clear())
        }))
}
/// Penyunting isinya, menurut jenis kolom asalnya.
pub fn fill(sh: Shell, col: Pick, was: Value, save: Rc<dyn Fn(Value)>) -> View {
    if col.is_time() { dates(sh, was, col.ty == "datetime", false, save) } else { editor(sh, col, was, save, None) }
}
pub fn is_set(v: &Value) -> bool {
    filled(v) && !v.as_array().is_some_and(Vec::is_empty)
}
fn input_for(sh: Shell, s: &Slot, was: Value, save: Rc<dyn Fn(Value)>) -> View {
    match s.kind.as_str() {
        "date" => day(&plain_text(&was), save),
        "field" => fill(sh, s.col.clone().unwrap_or_else(|| Pick { ty: "text".into(), ..Pick::default() }), was, save),
        kind => {
            let (text, kind) = (signal(plain_text(&was)), kind.to_string());
            let ok = {
                let kind = kind.clone();
                move || kind != "number" || text.with(|t| read_num(t).is_ok())
            };
            let may = ok.clone();
            let go: Go = Rc::new(move || if untracked(&may) {
                save(typed_as(&kind, &text.get_untracked()));
            });
            let enter = go.clone();
            view().p(p(14.0)).gap(p(13.0))
                .child(boxed(line(text, "", true).placeholder("Value").on_submit(move |_: &str| away(&enter))))
                .child(row().child(view().flex_1()).child(wait(button(Kind::Main, "", "Apply"), ok).on_press(move || away(&go))))
        }
    }
}
/// Isian yang tetap berlaku setelah SQL-nya diganti: yang jenisnya masih sama.
pub fn carried(from: &Value, to: &Value, vals: &Value) -> Value {
    let mut out = vals.clone();
    let gone: Vec<String> = vals.as_object().into_iter().flatten().map(|(k, _)| k.clone()).filter(|k| to["native"]["vars"][k]["type"].is_null() || to["native"]["vars"][k]["type"] != from["native"]["vars"][k]["type"]).collect();
    gone.iter().for_each(|k| unset(&mut out, k));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_values_follow_the_kind_of_the_variable() {
        assert_eq!([typed_as("number", "1,500"), typed_as("number", "x"), typed_as("text", " "), typed_as("text", "Bali")], [json!(1500), json!(null), json!(null), json!("Bali")]);
        // Ketikan yang belum selesai tidak ditimpa nilai yang sama artinya.
        assert!(as_number("1.", "1") && as_number("", "") && !as_number("2", "1"));
    }

    #[test]
    fn a_filled_variable_is_told_in_a_few_words() {
        let s = |v: Value| slot("city", &v, None);
        assert_eq!((s(json!({ "label": "City" })).name, s(json!({ "label": "" })).name), ("City".into(), "city".into()));
        let t = |v: Value| told(&s(json!({})), &v);
        assert_eq!([t(json!("Bali")), t(json!([1, 2])), t(json!({ "op": "=", "args": ["Bali"] }))], ["Bali", "1, 2", "Bali"]);
    }

    #[test]
    fn values_stay_only_while_their_kind_is_the_same() {
        let of = |a: &str| json!({ "native": { "vars": { "x": { "type": a }, "y": { "type": "text" } } } });
        assert_eq!(carried(&of("number"), &of("text"), &json!({ "x": 1, "y": "a", "z": 2 })), json!({ "y": "a" }));
    }
}
