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
    if let Some(theirs) = untracked(|| sh.boot.with(|b| crate::net::unlike(b))) {
        let mine = env!("CARGO_PKG_VERSION");
        let theirs = if theirs.is_empty() { "another version".into() } else { format!("version {theirs}") };
        return elsewhere(sh, "These two versions of Tilik don't match", format!("This computer has version {mine}, and the computer that shares these slides has {theirs}. Edit in your browser instead, or use the same version on both computers."));
    }
    match untracked(|| sh.boot.with(|b| b.joined.clone())).as_deref() {
        Some("in") => crate::reel::slides(sh, 0),
        Some("asking") => waiting(sh),
        Some(was) => form(sh, was == "refused"),
        None => elsewhere(sh, "This link opens in your browser", "It leads to a dashboard. Only slides can be opened in Tilik's window.".into()),
    }
}
/// Pertanyaan sebelum menghubungi komputer lain. Situs mana pun bisa membuka tautan yang sampai ke sini.
pub fn meet(sh: Shell) -> View {
    let Some(i) = crate::net::came() else { return view() };
    middle(frame().child(head("Edit slides on another computer?"))
        .child(say("A link asked Tilik to connect to this address:", 450, 14.0, 21.0).text_color(INK2))
        .child(view().px(p(14.0)).py(p(10.0)).rounded(p(8.0)).bg(NOOK).child(say(i.at.to_string(), 500, 14.0, 21.0).font_family(MONO).selectable(true)))
        .when(!i.near(), |v| v.child(note("alert", "This address is on the internet, not on your own network. Links from Tilik usually aren't.", false)))
        .child(say("Connect only if someone you know sent you this link. They will see your name and what you change on their slides. They can't see your own dashboards, slides, or files.", 450, 14.0, 21.0).text_color(INK2))
        .child(row().justify_end().gap(p(8.0)).child(button(Kind::Bare, "", "Cancel").on_press(crate::frame::close)).child(button(Kind::Main, "", "Connect").on_press(move || {
            sh.meeting.set(false);
            // Di luar pertanyaan ini, yang langsung hilang begitu dijawab.
            work(async move { sh.start() });
        }))))
}
/// Tidak bisa dilanjutkan di jendela Tilik, tapi bisa di browser.
fn elsewhere(sh: Shell, title: &'static str, why: String) -> View {
    middle(sheet(sh, title).child(say(why, 450, 14.0, 21.0).text_color(INK2)).child(row().justify_end().gap(p(8.0)).child(button(Kind::Bare, "", "Close").on_press(crate::frame::close)).child(button(Kind::Main, "external", "Open in browser").on_press(|| if let Some(i) = crate::net::came() {
        drop(open_url(i.web()));
    }))))
}
fn sheet(sh: Shell, title: &'static str) -> View {
    // Namanya bisa datang dari komputer lain, dan yang sangat panjang tidak bisa digambar.
    let name: String = sh.boot.with_untracked(|b| b.name.iter().flat_map(|n| n.chars()).take(200).collect());
    frame().child(say(name, 600, 13.0, 19.5).text_color(INK2).truncate()).child(head(title))
}
fn frame() -> View {
    view().w_full().max_w(p(420.0)).gap(p(12.0)).p(p(24.0)).rounded(p(14.0)).bg(CARD).border(p(1.0)).border_color(LINE)
}
fn head(title: &'static str) -> Text {
    say(title, 700, 20.0, 27.0).role(AccessibilityRole::Header)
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
        .child(row().justify_end().child(wait(button(Kind::Main, "", "Ask to join"), ready).on_press(go)))
        // Terpasang tidaknya Tilik di sini tidak bisa diketahui, jadi cara di browser selalu tetap ada.
        .when(crate::frame::desk(), |v| v.child(view().h(p(1.0)).bg(LINE)).child(row().gap(p(12.0))
            .child(say("If Tilik is installed here, you can use its own window instead. If nothing opens, continue on this page.", 450, 13.0, 19.5).text_color(INK2).flex_1())
            .child(button(Kind::Soft, "monitor", "Open in desktop").on_press(crate::frame::to_desk)))))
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
