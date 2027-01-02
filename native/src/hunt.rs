//! Daftar yang bisa dicari di dalam kotak melayang: kolom, tabel, dan pertanyaan tersimpan.
use crate::look::*;
use crate::over::{Go, away};
use crate::query::{Group, Pick};
use crate::soft::*;
use crate::ui::*;
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use std::rc::Rc;

#[derive(Clone)]
pub struct Entry {
    pub icon: &'static str,
    pub name: String,
    /// Baris kecil di bawah namanya.
    pub sub: String,
    /// Kata lain yang juga dicari.
    pub more: String,
    pub hint: String,
    pub go: Go,
}
impl Entry {
    pub fn new(icon: &'static str, name: impl Into<String>, go: impl Fn() + 'static) -> Entry {
        Entry { icon, name: name.into(), sub: String::new(), more: String::new(), hint: String::new(), go: Rc::new(go) }
    }
}
#[derive(Clone)]
pub struct Section {
    pub title: String,
    pub sub: String,
    pub items: Vec<Entry>,
}
#[derive(Clone)]
pub enum Line {
    Title(String, String),
    Item(Entry),
}
impl Line {
    fn tall(&self) -> f64 {
        match self {
            Line::Title(..) => 31.0,
            Line::Item(e) if e.sub.is_empty() => 33.0,
            Line::Item(_) => 48.0,
        }
    }
}
/// Yang cocok dengan semua kata yang diketik. Paling banyak 400, supaya tetap ringan.
pub fn sift(all: &[Section], q: &str) -> Vec<Line> {
    let words: Vec<String> = q.to_lowercase().split_whitespace().map(str::to_string).collect();
    let (mut out, mut left) = (Vec::new(), 400);
    for s in all {
        let hit: Vec<&Entry> = s.items.iter().filter(|e| {
            let t = format!("{} {} {}", e.name, e.more, s.title).to_lowercase();
            words.iter().all(|w| t.contains(w))
        }).take(left).collect();
        left -= hit.len();
        if !hit.is_empty() && !s.title.is_empty() {
            out.push(Line::Title(s.title.clone(), s.sub.clone()));
        }
        out.extend(hit.into_iter().cloned().map(Line::Item));
    }
    out
}

/// tall: tinggi daftarnya paling banyak. foot: isi tetap di bawah daftar.
pub fn hunt(all: Vec<Section>, hold: &'static str, none: &'static str, tall: f64, foot: Option<View>) -> View {
    let first = |l: &[Line]| l.iter().position(|l| matches!(l, Line::Item(_)));
    let start = sift(&all, "");
    let at = signal(first(&start));
    let shown = signal_with(Rc::new(start), SignalEquals::Never);
    let (q, list) = (signal(String::new()), element_ref());
    let step = {
        let list = list.clone();
        move |by: isize| {
            let rows = shown.get_untracked();
            let items: Vec<usize> = (0..rows.len()).filter(|i| matches!(rows[*i], Line::Item(_))).collect();
            let Some(here) = at.get_untracked().and_then(|a| items.iter().position(|i| *i == a)) else { return };
            let to = items[(here as isize + by).rem_euclid(items.len() as isize) as usize];
            at.set(Some(to));
            let y: f64 = rows[..to].iter().map(Line::tall).sum();
            list.scroll_to(point(px(0.0), p((y - tall / 2.0).max(0.0))), false);
        }
    };
    let take = move || if let Some(Line::Item(e)) = at.get_untracked().and_then(|i| shown.with_untracked(|r| r.get(i).cloned())) {
        away(&e.go);
    };
    let always = || KeyOptions { when: When::Always, ..KeyOptions::default() };
    let down = step.clone();
    on_key_with("up", always(), move |_| step(-1));
    on_key_with("down", always(), move |_| down(1));
    on_key_with("enter", always(), move |_| take());
    let mouse = Rc::new(std::cell::Cell::new(None::<(f32, f32)>));
    let body = dynamic(move || {
        let rows = shown.get();
        if rows.is_empty() {
            return vec![say(none, 450, 13.0, 19.5).text_color(INK2).p(p(12.0)).into_element()];
        }
        rows.iter().enumerate().map(|(k, l)| match l {
            Line::Title(t, sub) => row().h(p(31.0)).px(p(10.0)).pt(p(5.0)).gap(p(6.0)).flex_none().child(say(t.clone(), 650, 12.0, 18.0).text_color(INK2).truncate().flex_shrink(1.0)).when(!sub.is_empty(), |v| v.child(say(sub.clone(), 500, 12.0, 18.0).text_color(INK3).truncate().flex_shrink(1.0))).into_element(),
            Line::Item(e) => {
                let (go, mouse) = (e.go.clone(), mouse.clone());
                row().h(p(l.tall())).px(p(10.0)).gap(p(10.0)).rounded(p(8.0)).flex_none().cursor_pointer().accessible(true).role(AccessibilityRole::Menuitem).label(e.name.clone())
                    .bg(move || if at.get() == Some(k) { WASH } else { fade(RAISE, 0.0, 0.0) })
                    .on_mouse_move(move |e: &MouseEvent| {
                        // Daftar yang bergeser di bawah tetikus yang diam tidak mengubah pilihan.
                        let now = (e.page_position.x.0, e.page_position.y.0);
                        if mouse.replace(Some(now)).is_some_and(|m| m != now) && at.get_untracked() != Some(k) {
                            at.set(Some(k));
                        }
                    })
                    .on_press(move || away(&go))
                    .when(!e.icon.is_empty(), |v| v.child(icon(e.icon, 16.0).text_color(INK3)))
                    .child(view().flex_1().min_w(p(0.0)).child(say(e.name.clone(), 550, 13.5, 20.0).truncate()).when(!e.sub.is_empty(), |v| v.child(say(e.sub.clone(), 450, 12.0, 16.0).text_color(INK2).truncate())))
                    .when(!e.hint.is_empty(), |v| v.child(say(e.hint.clone(), 500, 12.0, 18.0).text_color(INK3).truncate().flex_none().max_w(p(130.0))))
                    .into_element()
            }
        }).collect()
    });
    let h = move || shown.with(|r| r.iter().map(Line::tall).sum::<f64>().max(43.0) + 10.0).min(tall);
    view()
        .child(row().h(p(43.0)).flex_none().px(p(14.0)).gap(p(9.0)).border_b(p(1.0)).border_b_color(LINE2).text_color(INK3).child(icon("search", 16.0)).child(line(q, hold, true).on_change(move |t: &str| {
            let rows = sift(&all, t);
            at.set(first(&rows));
            shown.set(Rc::new(rows));
        })))
        .child(vertical_scroll().element_ref(&list).h(move || p(h())).child(view().p(p(5.0)).child(body)))
        .when_some(foot, |v, f| v.child(view().border_t(p(1.0)).border_t_color(LINE2).p(p(5.0)).child(f)))
}

/// Pilih satu kolom. only: menyaring jenis kolomnya.
pub fn columns(groups: &[Group], only: impl Fn(&Pick) -> bool, go: impl Fn(&Group, &Pick) + 'static, foot: Option<View>) -> View {
    let go = Rc::new(go);
    let all = groups.iter().filter(|g| !g.dup).map(|g| Section {
        title: g.title.clone(),
        sub: g.sub.clone(),
        items: g.items.iter().filter(|c| only(c)).map(|c| {
            let (go, g, one) = (go.clone(), Group { items: Vec::new(), ..g.clone() }, c.clone());
            Entry { more: c.field.as_ref().map_or(String::new(), |f| f.name.clone()), ..Entry::new(c.mark(), c.label.clone(), move || go(&g, &one)) }
        }).collect(),
    }).collect();
    hunt(all, "Search columns", "No matching columns.", 340.0, foot)
}

/// Baris yang bisa diklik di dalam kotak melayang.
pub fn tap(sign: &str, name: impl Into<String>, on: Option<bool>, go: impl Fn() + 'static) -> View {
    let (name, go) = (name.into(), Rc::new(go) as Go);
    row().min_h(p(33.0)).px(p(10.0)).py(p(5.0)).gap(p(10.0)).rounded(p(8.0)).flex_none().cursor_pointer().soft().hover(|s| s.bg(WASH)).focusable(true).accessible(true).role(AccessibilityRole::Menuitem).label(name.clone()).on_press(move || away(&go))
        .when(!sign.is_empty(), |v| v.child(icon(sign, 16.0).text_color(INK3)))
        .child(say(name, 550, 13.5, 20.0).flex_1())
        .when_some(on, |v, on| v.child(view().w(p(16.0)).flex_none().when(on, |v| v.child(icon("check", 16.0)))))
}
pub fn rule() -> View {
    view().h(p(1.0)).mx(p(4.0)).my(p(5.0)).flex_none().bg(LINE2)
}
/// Tulisan yang bisa diklik.
pub fn link(sign: &str, name: impl Into<String>, go: impl Fn() + 'static) -> View {
    let (name, go) = (name.into(), Rc::new(go) as Go);
    row().gap(p(4.0)).flex_none().text_color(LINK).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label(name.clone()).on_press(move || away(&go))
        .when(!sign.is_empty(), |v| v.child(icon(sign, 14.0))).child(say(name, 600, 13.0, 19.5))
}
/// Kepala kotak melayang: tautan untuk kembali kalau ada, lalu judulnya.
pub fn top(back: Option<(&str, Go)>, title: impl Into<String>) -> View {
    row().px(p(14.0)).pt(p(11.0)).pb(p(9.0)).gap(p(10.0)).flex_none()
        .when_some(back, |v, (name, go)| v.child(link("chevLeft", name, move || go())))
        .child(say(title.into(), 700, 14.0, 21.0).truncate().flex_shrink(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searching_also_looks_at_the_group_and_the_real_name() {
        let one = |name: &str, more: &str| Entry { more: more.into(), ..Entry::new("", name, || ()) };
        let all = [Section { title: "Orders".into(), sub: String::new(), items: vec![one("Total", "amount"), one("City", "")] }, Section { title: "Branches".into(), sub: String::new(), items: vec![one("City", "")] }];
        let names = |q: &str| sift(&all, q).iter().map(|l| match l {
            Line::Title(t, _) => format!("# {t}"),
            Line::Item(e) => e.name.clone(),
        }).collect::<Vec<_>>();
        assert_eq!(names("amount"), ["# Orders", "Total"]);
        assert_eq!(names("branches city"), ["# Branches", "City"]);
        assert_eq!(names("").len(), 5);
    }
}
