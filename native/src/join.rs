//! Ikut menyunting presentasi orang lain lewat tautannya: menyebut nama, lalu menunggu disetujui. Di sisi pemiliknya: siapa yang sedang
//! minta masuk, dan siapa saja yang sudah di dalam.
use crate::app::Shell;
use crate::data::{Boot, get, post, put};
use crate::look::*;
use crate::saves::work;
use crate::share::{Caller, Shares};
use crate::soft::*;
use crate::ui::*;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::rc::Rc;
use std::time::Duration;

/// Jarak antara dua pertanyaan, baik dari yang menunggu maupun dari pemiliknya.
const OFTEN: Duration = Duration::from_millis(2500);
/// Dan selama belum ada presentasi yang dibagikan.
const SELDOM: Duration = Duration::from_secs(20);

/// Isi halaman sebuah tautan presentasi.
pub fn door(sh: Shell) -> View {
    match untracked(|| sh.boot.with(|b| b.joined.clone())).as_deref() {
        Some("in") => crate::reel::slides(sh, 0),
        Some("asking") => waiting(sh),
        was => form(sh, was == Some("refused")),
    }
}
fn sheet(sh: Shell, title: &'static str) -> View {
    let name = sh.boot.with_untracked(|b| b.name.clone()).unwrap_or_default();
    view().w_full().max_w(p(420.0)).gap(p(12.0)).p(p(24.0)).rounded(p(14.0)).bg(CARD).border(p(1.0)).border_color(LINE)
        .child(say(name, 600, 13.0, 19.5).text_color(INK2).truncate()).child(say(title, 700, 20.0, 27.0).role(AccessibilityRole::Header))
}
fn middle(v: View) -> View {
    view().flex_1().items_center().justify_center().p(p(18.0)).child(v)
}
fn form(sh: Shell, refused: bool) -> View {
    let (name, busy) = (signal(String::new()), signal(false));
    let ready = move || name.with(|n| !n.trim().is_empty()) && !busy.get();
    let go = move || {
        if !untracked(ready) {
            return;
        }
        busy.set(true);
        work(async move {
            match post::<Value>("/api/join", json!({ "name": name.get_untracked().trim() })).await {
                Ok(v) => {
                    crate::net::admit(v["key"].as_str().unwrap_or_default());
                    sh.start();
                }
                Err(e) => {
                    busy.set(false);
                    sh.failed(&e);
                }
            }
        });
    };
    middle(sheet(sh, "Edit these slides together").when(refused, |v| v.child(note("alert", "The person who shared these slides didn't let you in, or removed you. You can ask again.", false)))
        .child(say("Enter your name, so the others know who you are. The person who shared the slides lets you in.", 450, 14.0, 21.0).text_color(INK2))
        .child(field("Your name", typed(name, "", true, go)))
        .child(row().justify_end().child(wait(button(Kind::Main, "", "Ask to join"), ready).on_press(go))))
}
fn waiting(sh: Shell) -> View {
    set_interval(OFTEN, move || {
        spawn(async move {
            if get::<Boot>("/api/boot").await.is_ok_and(|b| b.joined.as_deref() != Some("asking")) {
                // Di luar halaman ini, yang langsung diganti begitu dimulai.
                work(async move { sh.start() });
            }
        });
    });
    middle(sheet(sh, "Waiting to be let in").child(row().gap(p(10.0)).child(spinner(16.0)).child(say("The person who shared these slides sees your name now. This page opens by itself once they let you in.", 450, 14.0, 21.0).text_color(INK2).flex_1())))
}

impl Shell {
    fn let_in(self, id: u64, on: bool) {
        work(async move {
            match put(format!("/api/guests/{id}"), json!({ "let": on })).await {
                Ok(v) => if let Ok(s) = serde_json::from_value::<Shares>(v) {
                    self.shares.set(Rc::new(s));
                },
                // Orangnya sudah pergi.
                Err(e) => {
                    self.failed(&e);
                    self.read_shares().await;
                }
            }
        });
    }
}
fn answers(sh: Shell, id: u64) -> View {
    row().flex_none().gap(p(6.0)).child(button(Kind::Bare, "", "Refuse").on_press(move || sh.let_in(id, false))).child(button(Kind::Main, "", "Let in").on_press(move || sh.let_in(id, true)))
}
/// Yang sedang menunggu di luar, di sudut halaman mana pun yang terbuka.
pub fn knock(sh: Shell) -> AnyElement {
    let open = computed(move || sh.shares.with(|s| s.edits()));
    // Tautannya bisa juga dibuat di jendela lain.
    effect(move || drop(set_interval(if open.get() { OFTEN } else { SELDOM }, move || drop(spawn(sh.read_shares())))));
    let asking = computed(move || sh.shares.with(|s| s.people.iter().filter(|g| g.asking).map(|g| (g.clone(), s.name_of(g.deck))).collect::<Vec<_>>()));
    dynamic(move || {
        let all = asking.get();
        (!all.is_empty() && !sh.full.get()).then(|| view().absolute().bottom(p(18.0)).right(p(16.0)).w(p(330.0)).gap(p(8.0)).pointer_events(PointerEvents::BoxNone)
            .children(all.into_iter().take(4).map(|(g, deck)| {
                view().enter(RISE).gap(p(10.0)).p(p(14.0)).rounded(p(12.0)).bg(CARD).border(p(1.0)).border_color(LINE).shadow(float()).accessible(true).role(AccessibilityRole::Alert).label(format!("{} wants to edit {deck}", g.name))
                    .child(view().gap(p(2.0)).child(say(format!("{} wants to edit", g.name), 650, 14.0, 21.0)).child(say(deck, 450, 13.0, 19.5).text_color(INK2).truncate()))
                    .child(row().justify_end().child(answers(sh, g.id)))
            })))
    })
}
/// Semua yang masuk lewat tautan sebuah presentasi, di dalam dialognya.
pub fn people(sh: Shell, deck: i64) -> AnyElement {
    let all = computed(move || sh.shares.with(|s| s.people.iter().filter(|g| g.deck == deck).cloned().collect::<Vec<Caller>>()));
    dynamic(move || {
        let all = all.get();
        (!all.is_empty()).then(|| view().gap(p(6.0)).pt(p(4.0)).child(say("People", 600, 12.5, 19.0).text_color(INK2)).children(all.into_iter().map(|g| {
            let id = g.id;
            row().min_h(p(36.0)).gap(p(8.0)).child(say(g.name, 550, 14.0, 21.0).flex_1().truncate())
                .child(if g.asking { answers(sh, id) } else { button(Kind::Bare, "", "Remove").on_press(move || sh.let_in(id, false)) })
        })))
    })
}
