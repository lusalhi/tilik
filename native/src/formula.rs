//! Penulisan rumus: saran kolom dan fungsi, dan pemeriksaan langsung oleh mesin. Pasangannya di web: formula.js.
use crate::data::post;
use crate::hunt::link;
use crate::look::*;
use crate::over::{Go, away};
use crate::query::{Group, tidy};
use crate::soft::*;
use crate::source::type_name;
use crate::ui::*;
use nsh_core::element::input;
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::rc::Rc;
use std::time::Duration;

/// Nama, cara menulisnya, kegunaannya, dan contoh yang dipasang kalau berbeda.
type Fun = (&'static str, &'static str, &'static str, &'static str);
const ROWS: [Fun; 41] = [
    ("if", "if(condition, result, otherwise)", "Pick a value based on a condition", "if([Total] > 100000, \"large\", \"small\")"), ("coalesce", "coalesce(a, b)", "First value that isn't empty", ""),
    ("isnull", "isnull(x)", "True if empty", ""), ("notnull", "notnull(x)", "True if filled", ""), ("between", "between(x, a, b)", "True if between a and b", ""), ("in", "in(x, a, b, ...)", "True if it matches one of them", ""),
    ("round", "round(x, decimals)", "Round", ""), ("floor", "floor(x)", "Round down", ""), ("ceil", "ceil(x)", "Round up", ""), ("abs", "abs(x)", "Absolute value", ""), ("sqrt", "sqrt(x)", "Square root", ""),
    ("power", "power(x, n)", "Power", ""), ("ln", "ln(x)", "Natural logarithm", ""), ("log", "log(x)", "Base 10 logarithm", ""), ("exp", "exp(x)", "e to the power of x", ""), ("min", "min(a, b)", "Smallest of several columns", ""),
    ("max", "max(a, b)", "Largest of several columns", ""), ("concat", "concat(a, b, ...)", "Join text", ""), ("upper", "upper(x)", "Uppercase", ""), ("lower", "lower(x)", "Lowercase", ""),
    ("trim", "trim(x)", "Remove spaces at both ends", ""), ("length", "length(x)", "Number of characters", ""), ("left", "left(x, n)", "First n characters", ""), ("right", "right(x, n)", "Last n characters", ""),
    ("substring", "substring(x, start, n)", "Part of the text", ""), ("replace", "replace(x, find, replacement)", "Replace text", ""), ("contains", "contains(x, text)", "True if it contains the text", ""),
    ("startswith", "startswith(x, text)", "True if it starts with the text", ""), ("endswith", "endswith(x, text)", "True if it ends with the text", ""), ("today", "today()", "Today's date", ""), ("now", "now()", "Current time", ""),
    ("datediff", "datediff(start, end, \"day\")", "Difference between times", ""), ("dateadd", "dateadd(x, n, \"month\")", "Shift a time", ""), ("datetrunc", "datetrunc(x, \"month\")", "Start of the time unit", ""),
    ("year", "year(x)", "Year", ""), ("quarter", "quarter(x)", "Quarter", ""), ("month", "month(x)", "Month", ""), ("day", "day(x)", "Day of the month", ""), ("weekday", "weekday(x)", "Day, 1 = Monday", ""), ("hour", "hour(x)", "Hour", ""),
    ("minute", "minute(x)", "Minute", ""),
];
const AGGS: [Fun; 11] = [
    ("count", "count()", "Number of rows", ""), ("countif", "countif(condition)", "Number of rows that meet the condition", "countif([Rating] >= 4)"), ("sum", "sum(x)", "Sum", ""),
    ("sumif", "sumif(x, condition)", "Sum of rows that meet the condition", ""), ("avg", "avg(x)", "Average", ""), ("min", "min(x)", "Minimum", ""), ("max", "max(x)", "Maximum", ""),
    ("distinct", "distinct(x)", "Number of distinct values", ""), ("median", "median(x)", "Median", ""), ("stddev", "stddev(x)", "Standard deviation", ""), ("share", "share(condition)", "Share of rows that meet the condition, 0 to 1", ""),
];

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    /// Kolom baru di tiap baris.
    Row,
    /// Hitungan dari banyak baris.
    Agg,
    /// Syarat untuk menyaring baris.
    Filter,
}
#[derive(Clone)]
pub struct Formula {
    pub mode: Mode,
    pub groups: Vec<Group>,
    pub expr: String,
    pub name: String,
    /// Nama yang sudah dipakai kolom rumus lain.
    pub taken: Vec<String>,
    /// Pertanyaan kecil untuk diperiksa mesin, dari rumus dan namanya.
    pub probe: Rc<dyn Fn(&str, &str) -> Value>,
    /// Dipanggil dengan rumus dan namanya.
    pub save: Rc<dyn Fn(String, String)>,
    pub gone: Option<Go>,
}

#[derive(Clone, Debug, PartialEq)]
struct Tip {
    text: String,
    name: String,
    hint: String,
    icon: &'static str,
}
/// Semua kolom sebagai saran. Yang dari tabel lain ditulis lengkap dengan nama tabelnya.
fn columns(groups: &[Group]) -> Vec<Tip> {
    groups.iter().filter(|g| !g.dup).enumerate().flat_map(|(i, g)| g.items.iter().map(move |c| Tip {
        text: if i == 0 || g.own { format!("[{}]", c.label) } else { format!("[{} \u{2192} {}]", g.title, c.label) },
        name: c.label.clone(),
        hint: if i == 0 { String::new() } else { g.title.clone() },
        icon: c.mark(),
    })).collect()
}
/// Letak huruf ke-n menurut hitungan UTF-16, seperti yang dilaporkan kotak isian.
fn byte_at(text: &str, n: usize) -> usize {
    let mut left = n;
    text.char_indices().find(|(_, c)| {
        let stop = left == 0;
        left = left.saturating_sub(c.len_utf16());
        stop
    }).map_or(text.len(), |(i, _)| i)
}
fn units(text: &str) -> usize {
    text.encode_utf16().count()
}
/// Saran untuk kata yang sedang diketik, dan awal kata itu.
fn tips(left: &str, funs: &[Fun], cols: &[Tip]) -> Option<(usize, Vec<Tip>)> {
    let open = left.rfind('[').filter(|o| left.rfind(']').is_none_or(|c| *o > c));
    let (from, mut out) = match open {
        Some(o) => {
            let word = left[o + 1..].to_lowercase();
            (o, cols.iter().filter(|c| c.text.to_lowercase().contains(&word)).cloned().collect::<Vec<_>>())
        }
        None => {
            let mut from = left.char_indices().rev().take_while(|(_, c)| c.is_alphanumeric() || *c == '_').last()?.0;
            // "2total" bukan nama. Katanya dimulai dari huruf pertama.
            from += left[from..].find(|c: char| c.is_alphabetic() || c == '_')?;
            let word = left[from..].to_lowercase();
            let mut all: Vec<Tip> = funs.iter().filter(|f| f.0.starts_with(&word)).map(|f| Tip { text: f.0.to_string() + if f.1.ends_with("()") { "()" } else { "(" }, name: f.1.into(), hint: f.2.into(), icon: "formula" }).collect();
            all.extend(cols.iter().filter(|c| c.name.to_lowercase().contains(&word)).cloned());
            (from, all)
        }
    };
    out.truncate(40);
    (!out.is_empty()).then_some((from, out))
}
/// Pasang sebuah saran. Hasilnya tulisan barunya dan letak kursornya.
fn accept(text: &str, caret: usize, from: usize, tip: &str) -> (String, usize) {
    let inside = text[..caret].rfind('[').is_some_and(|o| text[..caret].rfind(']').is_none_or(|c| o > c));
    let rest = &text[caret..];
    // Sisa nama kolom yang sedang disunting ikut diganti.
    let rest = match rest.find(['[', ']']) {
        Some(i) if inside && tip.starts_with('[') && rest[i..].starts_with(']') => &rest[i + 1..],
        _ => rest,
    };
    let head = text[..from].to_string() + tip;
    let at = units(&head);
    (head + rest, at)
}

#[derive(Clone, Default, PartialEq)]
struct Seen {
    busy: bool,
    ty: Option<String>,
    bad: Option<String>,
}

impl Formula {
    pub fn view(self) -> View {
        let Formula { mode, groups, expr: expr0, name: name0, taken, probe, save, gone } = self;
        let funs: Rc<Vec<Fun>> = Rc::new(if mode == Mode::Agg { AGGS.into_iter().chain(ROWS.into_iter().filter(|f| f.0 != "min" && f.0 != "max")).collect() } else { ROWS.to_vec() });
        let cols = Rc::new(columns(&groups));
        let (expr, name, caret, box_) = (signal(expr0.clone()), signal(name0.clone()), signal(units(&expr0)), element_ref());
        let (seen, turn, help) = (signal(Seen::default()), signal(0u32), signal(expr0.is_empty()));
        // Saran baru muncul setelah mengetik, bukan saat kotaknya baru dibuka.
        let sug: Signal<Option<Rc<(usize, Vec<Tip>)>>> = signal(None);
        let cur = signal(0usize);
        effect(move || {
            let t = expr.get();
            let n = turn.get_untracked() + 1;
            turn.set(n);
            if t.trim().is_empty() {
                return seen.set(Seen::default());
            }
            seen.update(|s| s.busy = true);
            let probe = probe.clone();
            spawn(async move {
                _ = blocking(|| std::thread::sleep(Duration::from_millis(260))).await;
                if turn.get_untracked() != n {
                    return;
                }
                let title = name.get_untracked().trim().to_string();
                let got = post::<Value>("/api/check", json!({ "ask": tidy(&json!({ "query": probe(&t, if title.is_empty() { "Formula" } else { &title }) })) })).await;
                if turn.get_untracked() != n {
                    return;
                }
                seen.set(match got {
                    Ok(v) => Seen { ty: Some(if mode == Mode::Filter { "bool".into() } else { v["cols"].as_array().and_then(|c| c.last()).and_then(|c| c["ty"].as_str()).unwrap_or("unknown").into() }), ..Seen::default() },
                    Err(e) => {
                        let m = e.message;
                        let cut = m.strip_prefix("Custom column \"").and_then(|r| r.split_once("\": ")).map(|r| r.1.to_string());
                        Seen { bad: Some(cut.unwrap_or(m)), ..Seen::default() }
                    }
                });
            });
        });
        let look = {
            let (funs, cols) = (funs.clone(), cols.clone());
            move |t: &str, at: usize| {
                cur.set(0);
                sug.set(tips(&t[..byte_at(t, at)], &funs, &cols).map(Rc::new));
            }
        };
        let put = {
            let box_ = box_.clone();
            move |t: String, at: usize| {
                sug.set(None);
                expr.set(t);
                caret.set(at);
                box_.focus();
                box_.set_selection(at as u32, at as u32);
            }
        };
        let take = {
            let put = put.clone();
            move |i: usize| {
                let Some(s) = sug.get_untracked() else { return };
                let Some(tip) = s.1.get(i) else { return };
                let t = expr.get_untracked();
                let (t, at) = accept(&t, byte_at(&t, caret.get_untracked()), s.0, &tip.text);
                put(t, at);
            }
        };
        let insert = move |new: &str| {
            let t = expr.get_untracked();
            let at = byte_at(&t, caret.get_untracked());
            put(format!("{}{new}{}", &t[..at], &t[at..]), units(&t[..at]) + units(new));
        };
        let old = name0.clone();
        let clash = move || name.with(|n| {
            let n = n.trim();
            !n.is_empty() && taken.iter().any(|t| *t != old && t.to_lowercase() == n.to_lowercase())
        });
        let twin = clash.clone();
        let ok = move || seen.with(|s| !s.busy && s.ty.is_some()) && (mode == Mode::Filter || name.with(|n| !n.trim().is_empty()) && !clash());
        let may = ok.clone();
        let go: Go = Rc::new(move || if untracked(&may) {
            save(expr.get_untracked().trim().to_string(), name.get_untracked().trim().to_string());
        });
        let (keys, enter) = (go.clone(), go.clone());
        on_key_with("mod+enter", KeyOptions { when: When::Always, ..KeyOptions::default() }, move |_| away(&keys));
        let hold = match mode {
            Mode::Agg => "sum([Total]) / count()",
            Mode::Filter => "[Total] > 100000 and [Rating] >= 4",
            Mode::Row => "[Price] - [Cost]",
        };
        let typing = look.clone();
        view().p(p(14.0)).gap(p(13.0))
            .when(mode != Mode::Filter, |v| v.child(field("Name", typed(name, if mode == Mode::Agg { "e.g. Average spend" } else { "e.g. Margin" }, name0.is_empty(), move || away(&enter))))
                .child(when(twin, || say("This name is already in use.", 550, 12.5, 18.75).text_color(DANGER))))
            .child(view().gap(p(5.0))
                .child(row().gap(p(7.0)).child(say("Formula", 600, 12.5, 18.75).text_color(INK2)).child(when(move || seen.with(|s| s.busy), || spinner(12.0))))
                .child(view().px(p(11.0)).py(p(8.0)).rounded(p(8.0)).border(p(1.0)).border_color(EDGE).bg(CARD).soft().hover(|s| s.border_color(INK3)).focus_within(|s| s.border_color(FOCUS)).child(
                    input().element_ref(&box_).multiline(true).min_h(p(60.0)).max_h(p(140.0)).font_family(MONO).font_weight(FontWeight(500)).text_size(p(13.0)).line_height(p(20.0)).text_color(INK).placeholder(hold).placeholder_color(move || if dark() { INK3.dark } else { INK3.light }).auto_correct(false).auto_focus(!name0.is_empty() || mode == Mode::Filter)
                        .value(move || expr.get())
                        .on_change(move |t: &str| {
                            // Letak kursornya menyusul lewat laporan pilihannya. Sementara itu dikira dari selisih panjangnya.
                            let grown = units(t) as isize - expr.with_untracked(|e| units(e)) as isize;
                            let at = caret.get_untracked().saturating_add_signed(grown).min(units(t));
                            expr.set(t.to_string());
                            caret.set(at);
                            typing(t, at);
                        })
                        .on_selection_change(move |s: &nsh_core::element::Selection| if caret.get_untracked() != s.end as usize {
                            caret.set(s.end as usize);
                            if s.start == s.end && sug.with_untracked(|s| s.is_some()) {
                                look(&expr.get_untracked(), s.end as usize);
                            }
                        }),
                ))
                .child(dynamic(move || {
                    let s = sug.get()?;
                    Some(choices(s, cur, take.clone(), sug))
                }))
                .child(dynamic(move || {
                    let (s, tell) = (seen.get(), |t: String, c: AdaptiveColor| say(t, 500, 12.5, 18.75).text_color(c).into_element());
                    match (s.bad, s.ty) {
                        (Some(b), _) => tell(b, DANGER),
                        (_, Some(t)) => row().gap(p(5.0)).text_color(GOOD).child(icon("check", 13.0)).child(say(if mode == Mode::Filter { "The condition is valid".to_string() } else { format!("Result type: {}", type_name(&t).to_lowercase()) }, 600, 12.5, 18.75)).into_element(),
                        _ => tell("Type [ to pick a column. You can use + - * / as well as and, or, not.".into(), INK2),
                    }
                })))
            .child(dynamic(move || {
                let on = help.get();
                row().child(link(if on { "chevDown" } else { "chevRight" }, "Function list", move || help.set(!on)))
            }))
            .child(when(move || help.get(), move || {
                let insert = Rc::new(insert.clone());
                view().rounded(p(8.0)).border(p(1.0)).border_color(LINE2).overflow_hidden().child(scroll().max_h(p(190.0)).child(view().p(p(4.0)).children(funs.iter().map(|f| {
                    let (insert, new) = (insert.clone(), if f.3.is_empty() { f.1 } else { f.3 });
                    view().flex_row().items_start().gap(p(10.0)).px(p(8.0)).py(p(5.0)).rounded(p(6.0)).cursor_pointer().soft().hover(|s| s.bg(WASH)).accessible(true).role(AccessibilityRole::Button).label(f.1).on_press(move || insert(new))
                        .child(view().basis(p(0.0)).flex_grow(1.15).child(say(f.1, 500, 12.0, 18.0).font_family(MONO))).child(view().basis(p(0.0)).flex_grow(1.0).child(say(f.2, 450, 12.5, 18.0).text_color(INK2)))
                }))))
            }))
            .child(row().gap(p(8.0)).when_some(gone, |v, go| v.child(button(Kind::Bare, "trash", "Remove").on_press(move || away(&go)))).child(view().flex_1()).child(wait(button(Kind::Main, "", "Save"), ok).on_press(move || away(&go))))
    }
}

/// Daftar saran di bawah kotak rumus. Panah memilih, Enter atau Tab memasang, Escape menutup daftarnya saja.
fn choices(s: Rc<(usize, Vec<Tip>)>, cur: Signal<usize>, take: impl Fn(usize) + Clone + 'static, sug: Signal<Option<Rc<(usize, Vec<Tip>)>>>) -> View {
    let (n, list) = (s.1.len(), element_ref());
    let step = {
        let list = list.clone();
        move |by: isize| {
            cur.update(|c| *c = (*c as isize + by).rem_euclid(n as isize) as usize);
            list.scroll_to(point(px(0.0), p((cur.get_untracked() as f64 * 30.0 - 90.0).max(0.0))), false);
        }
    };
    let always = || KeyOptions { when: When::Always, ..KeyOptions::default() };
    let (down, a, b) = (step.clone(), take.clone(), take.clone());
    on_key_with("up", always(), move |_| step(-1));
    on_key_with("down", always(), move |_| down(1));
    on_key_with("enter", always(), move |_| a(cur.get_untracked()));
    on_key_with("tab", always(), move |_| b(cur.get_untracked()));
    on_key_with("escape", always(), move |_| sug.set(None));
    view().rounded(p(8.0)).border(p(1.0)).border_color(LINE).bg(RAISE).overflow_hidden().child(scroll().element_ref(&list).max_h(p(190.0)).child(view().p(p(4.0)).children(s.1.iter().enumerate().map(|(i, t)| {
        let take = take.clone();
        row().h(p(30.0)).px(p(8.0)).gap(p(8.0)).rounded(p(6.0)).flex_none().cursor_pointer().bg(move || if cur.get() == i { WASH } else { fade(RAISE, 0.0, 0.0) }).soft().hover(|s| s.bg(WASH)).accessible(true).role(AccessibilityRole::Menuitem).label(t.name.clone()).on_press(move || take(i))
            .child(icon(t.icon, 14.0).text_color(INK3)).child(say(t.name.clone(), 550, 13.0, 19.5).truncate().flex_1()).when(!t.hint.is_empty(), |v| v.child(say(t.hint.clone(), 500, 12.0, 18.0).text_color(INK3).truncate().max_w(p(170.0))))
    }))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cols() -> Vec<Tip> {
        ["Total", "Branches \u{2192} City"].map(|n| Tip { text: format!("[{n}]"), name: n.split(' ').next_back().unwrap_or(n).into(), hint: String::new(), icon: "text" }).to_vec()
    }
    fn names(left: &str) -> Option<(usize, Vec<String>)> {
        tips(left, &ROWS, &cols()).map(|(i, l)| (i, l.into_iter().map(|t| t.text).collect()))
    }

    #[test]
    fn columns_and_functions_are_suggested_while_typing() {
        assert_eq!(names("round([to"), Some((6, vec!["[Total]".into()])));
        assert_eq!(names("[Total] + cei"), Some((10, vec!["ceil(".into()])));
        assert_eq!(names("tod"), Some((0, vec!["today()".into()])));
        assert_eq!(names("cit"), Some((0, vec!["[Branches \u{2192} City]".into()])));
        assert_eq!((names("[Total]"), names("1 + "), names("12")), (None, None, None));
    }

    #[test]
    fn accepting_a_suggestion_replaces_only_the_word() {
        assert_eq!(accept("round([to, 2)", 9, 6, "[Total]"), ("round([Total], 2)".into(), 13));
        assert_eq!(accept("[To] * 2", 3, 0, "[Total]"), ("[Total] * 2".into(), 7));
        assert_eq!(accept("\u{e9} + tod", 8, 5, "today()"), ("\u{e9} + today()".into(), 11));
        assert_eq!(byte_at("\u{e9}a\u{1f600}b", 4), 7);
    }

    #[test]
    fn the_function_list_matches_the_web() {
        let web = include_str!("../../web/app/formula.js");
        let used = |f: &Fun| web.contains(&format!("[\"{}\", \"{}\", \"{}\"", f.0, f.1, f.2)) || web.contains(&format!("[\"{}\", '{}', \"{}\"", f.0, f.1, f.2));
        assert!(ROWS.iter().chain(&AGGS).all(used));
        let lists = web.split("/**").next().unwrap_or_default();
        assert_eq!(lists.matches("[\"").count(), ROWS.len() + AGGS.len());
    }
}
