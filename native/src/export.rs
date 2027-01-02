//! Ekspor presentasi ke PowerPoint atau PDF, dengan data terbaru.
use crate::data::post;
use crate::deck::{Deck, Dress, H, Slide, W};
use crate::format::{ago_ms, count, moment, past};
use crate::frame::guest;
use crate::look::*;
use crate::pack::{Pack, name_of, shaped};
use crate::pane::{about, flag};
use crate::saves::work;
use crate::slides::Show;
use crate::soft::*;
use crate::stage::{Got, sized, stamp};
use crate::tile::done;
use crate::ui::*;
use nsh_core::prelude::*;
use serde_json::Value;
use std::rc::Rc;

/// Lebar contoh slidenya, dan banyaknya yang ditampilkan.
const SMALL: f64 = 228.0;
const MOST: usize = 6;
/// Kiriman terbesar dari halaman tamu, dalam bita. Mesinnya menolak yang lebih besar.
pub const SENT: usize = 24 << 20;

#[derive(Clone, Copy)]
struct Pick {
    ppt: Signal<bool>,
    only: Signal<bool>,
    arial: Signal<bool>,
    notes: Signal<bool>,
    date: Signal<bool>,
    /// Pengguna setuju memakai angka lama, kalau datanya gagal dibaca lagi.
    old: Signal<bool>,
}

pub fn dialog(s: Show) {
    s.finish();
    // Angkanya dibaca lagi, supaya yang dikirim yang terbaru.
    if s.now.with_untracked(|f| !f.deck.cards().is_empty()) {
        s.tick.update(|n| *n += 1);
    }
    let noted = s.now.with_untracked(|f| f.deck.slides.iter().any(|x| !x.notes.trim().is_empty()));
    let k = Pick { ppt: signal(true), only: signal(false), arial: signal(false), notes: signal(noted), date: signal(false), old: signal(false) };
    s.sh.dialog("Export slides", 900.0, move || {
        // Pemiliknya bisa mencabut izinnya selagi dialog ini terbuka. Yang sedang dibuat ditunggu dulu, karena mesinnya sendiri yang menolaknya.
        effect(move || if !s.leaves() && !s.busy.get() {
            s.sh.dialog.set(None);
            s.sh.toast("The person who shared these slides turned off exporting.", true, None);
        });
        (body(s, k, noted), foot(s, k))
    });
}

/// Slide yang ikut diekspor.
fn chosen<'a>(d: &'a Deck, at: &str, only: bool) -> Vec<&'a Slide> {
    d.slides.iter().filter(|x| !only || x.id == at).collect()
}
fn dress(s: Show, k: Pick) -> Memo<Rc<Dress>> {
    computed(move || {
        let d = s.dress.get();
        if k.ppt.get() && k.arial.get() { Rc::new(Dress { theme: d.theme.arial(), ..(*d).clone() }) } else { d }
    })
}
/// Kapan datanya dibaca, untuk ditulis di slide.
fn read_at(s: Show) -> Option<String> {
    let uses = s.now.with(|f| !f.deck.cards().is_empty());
    // Kalau ada angka lama, yang ditulis waktu yang paling lama.
    let old = s.state().1.filter(|_| s.stale()).and_then(|t| past(&t)).map(|p| nsh_core::time::unix_ms() - p as f64 * 1000.0);
    old.or(s.read.get()).filter(|_| uses).map(|t| format!("Data read {}", moment(t)))
}

fn body(s: Show, k: Pick, noted: bool) -> View {
    let head = |t: &'static str| say(t, 600, 12.5, 19.0).text_color(INK2);
    let own = move || s.dress.with(|d| (d.theme.called().to_string(), d.theme.file.as_ref().is_none_or(|f| f.sent)));
    let part = || view().gap(p(6.0));
    let left = view().w(p(320.0)).flex_none().gap(p(18.0))
        .child(view().flex_row().gap(p(10.0)).child(card(k.ppt, true, "PowerPoint", "To edit further")).child(card(k.ppt, false, "PDF", "To read and print")))
        .child(part().child(head("Slides")).child(seg("Slides", move || k.only.get(), vec![(false, "All slides", ""), (true, "This slide", "")], move |v| k.only.set(v))))
        .child(when(move || k.ppt.get(), move || part().child(head("Fonts"))
            .child(seg("Fonts", move || k.arial.get(), vec![(false, "From the template", ""), (true, "Arial", "")], move |v| k.arial.set(v)))
            .child(dynamic(move || about(match own() {
                _ if k.arial.get() => "Every computer has Arial, so it looks the same for everyone.".to_string(),
                (name, true) => format!("{name} goes with the file. Google Slides and some older versions of PowerPoint may show a different font."),
                (name, false) => format!("PowerPoint can't carry {name} in the file. Computers without it show a different font."),
            })))))
        .child(part().child(dynamic(move || {
            // Tidak ada yang perlu dipilih kalau presentasinya tidak punya catatan atau data.
            let name = if k.ppt.get() { "Speaker notes" } else { "Notes under each slide" };
            let mut all = Vec::new();
            if noted {
                all.push(flag(name, move || k.notes.get(), move |v| k.notes.set(v)));
            }
            if s.now.with(|f| !f.deck.cards().is_empty()) {
                all.push(flag("Date of the data on each slide", move || k.date.get(), move |v| k.date.set(v)));
            }
            if s.stale() {
                all.push(flag("Send the older numbers anyway", move || k.old.get(), move |v| k.old.set(v)));
            }
            all
        })));
    let look = s.dressed(dress(s, k));
    let small = dynamic(move || {
        let slides: Vec<Slide> = s.now.with(|f| s.at.with(|at| chosen(&f.deck, at, k.only.get()).into_iter().take(MOST).cloned().collect()));
        slides.into_iter().map(|x| {
            let h = (SMALL * H / W).round();
            row().w(p(SMALL)).h(p(h)).rounded(p(6.0)).overflow_hidden().child(canvas(move || {
                look.marks(&x);
                let mut g = look.draw(&x, false, None);
                if let Some(t) = read_at(s).filter(|_| k.date.get()) {
                    g.ops.extend(look.dress.with(|d| s.now.with(|f| stamp(&t, &x, d, &f.deck.every).0)).ops);
                }
                sized(g, SMALL / W).painter(false)
            }).w(p(SMALL)).h(p(h)).pointer_events(PointerEvents::None))
        }).collect::<Vec<_>>()
    });
    let more = dynamic(move || {
        let n = s.now.with(|f| f.deck.slides.len()).saturating_sub(MOST);
        (n > 0 && !k.only.get()).then(|| about(format!("and {} more", count(n as i64, "slide"))).text_center())
    });
    let promises = dynamic(move || {
        let ppt = k.ppt.get();
        let when = if s.stale() { "Numbers are written as they were last read." } else { "Numbers are written as they are now." };
        let all: [&str; 3] = if ppt {
            ["Text, shapes and tables can be edited.", "Charts stay charts. They carry only the numbers they show.", when]
        } else {
            ["Looks the same on every computer.", "Text can be selected and searched.", when]
        };
        let odd = if ppt { shaped(&charts(s, k)) } else { 0 };
        view().gap(p(5.0)).children(all.map(|t| view().flex_row().gap(p(9.0)).child(icon("check", 15.0).text_color(GOOD).mt(p(2.0)).flex_none()).child(say(t, 450, 13.5, 20.0).flex_1())))
            .when(odd > 0, |v| v.child(note("info", if odd == 1 { "One chart has no match in PowerPoint, so it is sent as shapes.".to_string() } else { format!("{odd} charts have no match in PowerPoint, so they are sent as shapes.") }, false)))
    });
    let right = view().flex_1().min_w(p(0.0)).rounded(p(12.0)).bg(WELL).p(p(16.0)).gap(p(14.0))
        .child(vertical_scroll().max_h(p(410.0)).child(view().flex_row().flex_wrap().gap(p(12.0)).justify_center().child(small)).child(more)).child(promises);
    view().flex_row().gap(p(22.0)).min_h(p(430.0)).child(left).child(right)
}
fn card(now: Signal<bool>, me: bool, name: &'static str, note: &'static str) -> View {
    let on = move || now.get() == me;
    view().flex_1().basis(p(0.0)).gap(p(1.0)).p(p(14.0)).rounded(p(12.0)).border(p(1.0)).border_color(move || if on() { ACTION } else { LINE }).bg(TILE).soft().hover(|s| s.bg(WASH)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Radio).label(name).on_press(move || now.set(me))
        .child(when(on, || view().absolute().inset(p(-1.0)).rounded(p(12.0)).border(p(2.0)).border_color(ACTION).pointer_events(PointerEvents::None)))
        .child(say(name, 700, 16.0, 24.0)).child(say(note, 450, 13.0, 19.0).text_color(INK2))
}
/// Grafik di slide yang ikut diekspor.
fn charts(s: Show, k: Pick) -> Vec<Rc<crate::model::Chart>> {
    let f = s.now.get();
    let at = s.at.get();
    chosen(&f.deck, &at, k.only.get()).into_iter().flat_map(|x| x.els.iter().filter_map(|e| match s.chart(e.card?, &x.picked, &e.viz) {
        Got::Chart(c) => Some(c),
        _ => None,
    })).collect()
}

fn foot(s: Show, k: Pick) -> Vec<View> {
    let sh = s.sh;
    let tick = signal(0u32);
    set_interval(std::time::Duration::from_secs(30), move || tick.update(|n| *n += 1));
    let uses = move || s.now.with(|f| !f.deck.cards().is_empty());
    let age = dynamic(move || {
        tick.get();
        if !uses() {
            return row();
        }
        let (busy, _, bad) = s.state();
        let line = |t: String, ink| say(t, 450, 13.0, 19.0).text_color(ink).truncate();
        let again = || crate::hunt::link("", "Try again", move || s.tick.update(|n| *n += 1));
        match (busy, bad) {
            (true, _) => row().gap(p(8.0)).child(spinner(13.0)).child(line("Reading the latest data".into(), INK2)),
            (_, Some(_)) if s.stale() => row().gap(p(7.0)).child(icon("alert", 15.0).text_color(WARN)).child(line("Some numbers are old, because their data could not be read.".into(), WARN)).child(again()),
            (_, Some(e)) => row().gap(p(7.0)).text_color(WARN).child(icon("alert", 15.0)).child(line(format!("Some data could not be read. {}", e.message), WARN)),
            _ => row().child(line(s.read.get().map(|t| format!("With the latest data, read {}", ago_ms(t))).unwrap_or_default(), INK2)),
        }
    });
    // Angka lama tidak dikirim diam-diam seolah-olah yang terbaru.
    let ready = move || !s.busy.get() && !s.state().0 && (!s.stale() || k.old.get());
    let look = s.dressed(dress(s, k));
    let go = move || {
        if !untracked(ready) {
            return;
        }
        let ask = untracked(|| packed(look, k));
        s.busy.set(true);
        work(async move {
            // Mesinnya bisa di komputer lain, dan di sana tidak ada yang disimpan untuk tamu.
            let got = if guest() { crate::net::keep("/api/deck/export", &ask).await.inspect(|kept| if *kept {
                sh.toast("Slides exported.", false, None);
            }) } else { post::<Value>("/api/slides/save", ask).await.map(|v| done(sh, "", &v)).map(|_| true) };
            match got {
                Ok(true) => sh.dialog.set(None),
                Ok(false) => {}
                Err(e) => sh.failed(&e),
            }
            _ = s.busy.try_set(false);
        });
    };
    vec![
        row().flex_1().min_w(p(0.0)).child(age),
        button(Kind::Bare, "", "Cancel").on_press(move || sh.dialog.set(None)),
        view().child(dynamic(move || wait(button(Kind::Main, "", if k.ppt.get() { "Save PowerPoint file" } else { "Save PDF file" }), ready).on_press(go))),
    ]
}
fn packed(s: Show, k: Pick) -> Value {
    let (f, at, dress, every) = (s.now.get(), s.at.get(), s.dress.get(), s.every.get());
    let slides = chosen(&f.deck, &at, k.only.get());
    let all: Vec<&Slide> = f.deck.slides.iter().collect();
    let pack = Pack {
        name: name_of(&f.name, &all), dress: &dress, every: &every, slides, notes: k.notes.get(), stamp: read_at(s).filter(|_| k.date.get()),
        chart: &|x, e| e.card.map_or(Got::Wait, |c| s.chart(c, &x.picked, &e.viz)), live: &|x, l| s.tell(l, &x.picked), called: &|c| s.card(c).map(|c| c.name.clone()).unwrap_or_default(),
    };
    if k.ppt.get() { pack.pptx() } else { pack.pdf() }
}
