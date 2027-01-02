//! Pencarian cepat ke semua yang ada: dashboard, pertanyaan, folder, tabel, dan halaman.
use crate::app::{Page, Shell};
use crate::data::{Schema, Source, get};
use crate::home::sign;
use crate::look::*;
use crate::settings::Section;
use crate::soft::*;
use crate::ui::*;
use nsh_core::element::input;
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use std::rc::Rc;

#[derive(Clone, PartialEq)]
enum Goal {
    Here(Page),
    /// Bagian ini di Settings.
    Set(Section),
}
#[derive(Clone, PartialEq)]
struct Found {
    group: &'static str,
    name: String,
    /// Kata lain yang juga dicari.
    more: String,
    hint: String,
    icon: &'static str,
    goal: Goal,
}
const PAGES: [(&str, &str, &str); 7] = [("New peek", "/peek", "plus"), ("New SQL", "/sql", "sql"), ("New dashboard", "/dashboard/new", "board"), ("New slides", "/slides/new", "layers"), ("Data", "/data", "database"), ("Library", "/library", "folder"), ("Trash", "/trash", "trash")];
/// Baris yang muat ditampilkan tanpa digulir.
const TALL: f64 = 33.0;
const HEAD: f64 = 31.0;

/// Yang cocok dengan semua kata yang diketik.
fn pick(all: &[Found], q: &str) -> Vec<Found> {
    let words: Vec<String> = q.to_lowercase().split_whitespace().map(str::to_string).collect();
    all.iter().filter(|f| {
        let t = format!("{} {} {}", f.name, f.more, f.group).to_lowercase();
        words.iter().all(|w| t.contains(w))
    }).take(200).cloned().collect()
}

fn library(sh: Shell) -> Vec<Found> {
    let lib = sh.library.get().unwrap_or_default();
    let of = |kind: &str, group: &'static str| {
        let mut list: Vec<_> = lib.iter().filter(|x| x.kind == kind && x.trashed_at.is_none()).collect();
        list.sort_by(|a, b| b.seen_at.cmp(&a.seen_at));
        list.into_iter().map(|x| Found {
            group,
            name: x.name.clone(),
            more: x.description.clone().unwrap_or_default(),
            hint: String::new(),
            icon: sign(x),
            goal: match kind {
                "board" => Goal::Here(Page::Board(x.id, Rc::default())),
                "card" => Goal::Here(Page::card(x.id)),
                "deck" => Goal::Here(Page::Slides(x.id)),
                _ => Goal::Here(Page::Folder(Some(x.id))),
            },
        }).collect::<Vec<_>>()
    };
    [of("board", "Dashboards"), of("deck", "Slides"), of("card", "Peeks"), of("folder", "Folders")].concat()
}

pub fn finder(sh: Shell, open: Signal<bool>) -> AnyElement {
    fade_when_shut(move || open.get());
    when(move || open.get(), move || panel(sh, open)).into_element()
}

fn panel(sh: Shell, open: Signal<bool>) -> View {
    let (q, at) = (signal(String::new()), signal(0usize));
    let tables: Signal<Rc<Vec<Found>>> = signal(Rc::new(Vec::new()));
    spawn(async move {
        let mut out = Vec::new();
        for s in get::<Vec<Source>>("/api/sources").await.unwrap_or_default() {
            let all = get::<Schema>(format!("/api/sources/{}/schema", s.id)).await.unwrap_or_default().tables;
            out.extend(all.into_iter().filter(|t| !t.hidden).map(|t| Found { group: "Tables", name: t.label, more: t.name, hint: s.name.clone(), icon: "table", goal: Goal::Here(crate::source::browse(s.id, t.id)) }));
        }
        tables.set(Rc::new(out));
    });
    let shown = computed(move || {
        let pages = PAGES.map(|(name, path, icon)| Found { group: "Pages", name: name.into(), more: String::new(), hint: String::new(), icon, goal: match path {
            "/peek" => Goal::Here(Page::query(serde_json::Value::Null, serde_json::Value::Null)),
            "/sql" => Goal::Here(Page::sql(None)),
            "/slides/new" => Goal::Here(Page::NewSlides(None)),
            "/library" => Goal::Here(Page::Folder(None)),
            "/trash" => Goal::Here(Page::Trash),
            "/data" => Goal::Here(Page::Data),
            _ => Goal::Here(Page::NewBoard),
        } });
        // Yang dicari biasanya nama pengaturannya, misalnya "currency", bukan nama bagiannya.
        let sets = Section::ALL.map(|s| Found { group: "Pages", name: if s == Section::General { "Settings".into() } else { format!("Settings: {}", s.name()) }, more: s.words().into(), hint: String::new(), icon: "settings", goal: Goal::Set(s) });
        let all = [library(sh), tables.get().to_vec(), pages.to_vec(), sets.to_vec()].concat();
        Rc::new(q.with(|q| pick(&all, q)))
    });
    let go = move |f: &Found| {
        open.set(false);
        match &f.goal {
            Goal::Here(p) => sh.go(p.clone()),
            Goal::Set(s) => {
                sh.section.set(*s);
                sh.go(Page::Settings);
            }
        }
    };
    let list = element_ref();
    let step = {
        let list = list.clone();
        move |by: isize| {
            let all = shown.get();
            let n = all.len().max(1) as isize;
            let i = (at.get_untracked().min(all.len().saturating_sub(1)) as isize + by).rem_euclid(n) as usize;
            at.set(i);
            // Baris yang dipilih selalu ikut terlihat.
            let heads = (1..=i).filter(|k| all.get(*k).map(|f| f.group) != all.get(*k - 1).map(|f| f.group)).count() as f64 + 1.0;
            let y = i as f64 * TALL + heads * HEAD;
            list.scroll_to(point(px(0.0), p((y - 160.0).max(0.0))), false);
        }
    };
    // Berlaku juga saat kotak carinya sedang dipakai mengetik.
    let always = || KeyOptions { when: When::Always, ..KeyOptions::default() };
    let down = step.clone();
    on_key_with("escape", always(), move |_| open.set(false));
    on_key_with("up", always(), move |_| step(-1));
    on_key_with("down", always(), move |_| down(1));
    let mouse = Rc::new(std::cell::Cell::new(None::<(f32, f32)>));
    let width = move || p((window().width.0 as f64 - 24.0).min(600.0));
    let rows = dynamic(move || {
        let all = shown.get();
        if all.is_empty() {
            return vec![say("No matches.", 450, 13.0, 19.5).text_color(INK2).p(p(12.0)).into_element()];
        }
        let mut out = Vec::new();
        for (i, f) in all.iter().enumerate() {
            if i == 0 || all[i - 1].group != f.group {
                out.push(say(f.group, 650, 12.0, 18.0).text_color(INK2).h(p(HEAD)).pt(p(9.0)).px(p(10.0)).into_element());
            }
            let mouse = mouse.clone();
            let (one, on) = (f.clone(), move || at.get().min(shown.with(|s| s.len()).saturating_sub(1)) == i);
            out.push(row().h(p(TALL)).px(p(10.0)).gap(p(10.0)).rounded(p(8.0)).cursor_pointer().bg(move || if on() { WASH } else { fade(RAISE, 0.0, 0.0) })
                .on_mouse_move(move |e: &MouseEvent| {
                    // Daftar yang bergeser di bawah tetikus yang diam tidak mengubah pilihan.
                    let now = (e.page_position.x.0, e.page_position.y.0);
                    if mouse.replace(Some(now)).is_some_and(|m| m != now) && at.get_untracked() != i {
                        at.set(i);
                    }
                }).on_press(move || go(&one))
                .child(icon(f.icon, 16.0).text_color(INK3))
                .child(say(f.name.clone(), 550, 13.5, 20.25).truncate().flex_1())
                .when(!f.hint.is_empty(), |v| v.child(say(f.hint.clone(), 500, 12.0, 18.0).text_color(INK3).truncate().max_w(p(240.0)))).into_element());
        }
        out
    });
    view().absolute().left(p(0.0)).top(p(0.0)).size_full().items_center()
        .child(view().absolute().left(p(0.0)).top(p(0.0)).size_full().bg(rgba(0x09141275)).fade(120.0).on_press(move || open.set(false)))
        .child(view().enter(DROP).mt(move || p(window().height.0 as f64 * 0.12)).w(width).max_h(move || p(window().height.0 as f64 * 0.6)).bg(RAISE).border(p(1.0)).border_color(LINE).rounded(p(16.0)).shadow(float()).overflow_hidden()
            .child(row().h(p(55.0)).flex_none().px(p(14.0)).gap(p(9.0)).border_b(p(1.0)).border_b_color(LINE2).text_color(INK3)
                .child(icon("search", 16.0))
                .child(input().flex_1().h(p(54.0)).font_family(SANS).font_weight(FontWeight(450)).text_size(p(16.0)).text_color(INK).placeholder("Search tables, peeks, or dashboards").placeholder_color(move || if dark() { INK3.dark } else { INK3.light }).auto_focus(true)
                    .on_change(move |t: &str| {
                        q.set(t.to_string());
                        at.set(0);
                    })
                    .on_submit(move |_: &str| {
                        let all = shown.get();
                        if let Some(f) = all.get(at.get_untracked().min(all.len().saturating_sub(1))) {
                            go(f);
                        }
                    })))
            .child(vertical_scroll().element_ref(&list).max_h(move || p(window().height.0 as f64 * 0.52)).child(view().p(p(5.0)).child(rows))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_typed_word_must_match() {
        let f = |name: &str, group| Found { group, name: name.into(), more: String::new(), hint: String::new(), icon: "table", goal: Goal::Here(Page::Home) };
        let all = [f("Orders", "Tables"), f("Orders by month", "Peeks"), f("Branches", "Tables")];
        let names = |q: &str| pick(&all, q).iter().map(|f| f.name.clone()).collect::<Vec<_>>();
        assert_eq!(names("ord"), ["Orders", "Orders by month"]);
        assert_eq!(names("orders TAB"), ["Orders"]);
        assert_eq!(names(""), ["Orders", "Orders by month", "Branches"]);
    }
}
