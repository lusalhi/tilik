//! Tautan ke sebuah dashboard atau presentasi untuk orang lain di jaringan yang sama. Dari sini tautannya dibuat, disalin, dan dimatikan.
use crate::app::Shell;
use crate::data::{Fail, del, get, post, put};
use crate::format::ago;
use crate::frame::guest;
use crate::look::*;
use crate::saves::work;
use crate::settings::{group, line_of};
use crate::soft::*;
use crate::ui::*;
use nsh_core::prelude::*;
use serde::Deserialize;
use serde_json::json;
use std::rc::Rc;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Shares {
    /// Alamat komputer ini di jaringannya. Kosong: sedang tidak tersambung.
    base: Option<String>,
    links: Vec<Share>,
    /// Orang yang membuka tautan presentasinya.
    #[serde(rename = "guests")]
    pub people: Vec<Caller>,
}
/// Orang yang ikut menyunting, atau sedang minta masuk.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Caller {
    pub id: u64,
    pub deck: i64,
    pub name: String,
    pub asking: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Share {
    /// "board" atau "deck", dan nomornya.
    kind: String,
    id: i64,
    name: String,
    path: String,
    at: String,
    /// Tamu presentasinya boleh memasang peek, dan boleh mengekspornya.
    peeks: bool,
    exports: bool,
}
impl Shares {
    fn of(&self, kind: &str, id: i64) -> Option<&Share> {
        self.links.iter().find(|l| l.kind == kind && l.id == id)
    }
    pub fn has(&self, kind: &str, id: i64) -> bool {
        self.of(kind, id).is_some()
    }
    /// Ada presentasi yang boleh disunting lewat tautan.
    pub fn edits(&self) -> bool {
        self.links.iter().any(|l| l.kind == "deck")
    }
    pub fn name_of(&self, deck: i64) -> String {
        self.of("deck", deck).map(|l| l.name.clone()).unwrap_or_default()
    }
}

impl Shell {
    fn shared(&self, got: Result<Shares, Fail>) {
        match got {
            Ok(s) => self.shares.set(Rc::new(s)),
            Err(e) => self.failed(&e),
        }
    }
    pub async fn read_shares(self) {
        if let Ok(s) = get::<Shares>("/api/shares").await {
            self.shares.set(Rc::new(s));
        }
    }
    fn copy_link(&self, path: &str) {
        // Alamatnya bisa sudah berganti sejak terakhir dibaca.
        if let Some(base) = self.shares.with_untracked(|s| s.base.clone()) {
            drop(set_clipboard_text(format!("{base}{path}")));
            self.toast("Link copied.", false, None);
        }
    }
    fn unshare(self, kind: &'static str, id: i64) {
        let why = if kind == "deck" { "Everyone who joined with it leaves the presentation. If you share it again, it gets a new link." } else { "Nobody can open the dashboard with it anymore. If you share this dashboard again, it gets a new link." };
        self.confirm("Turn off this link?", why, "Turn off link", move || work(async move {
            let got = del(format!("/api/shares/{kind}/{id}")).await.and_then(|v| serde_json::from_value(v).map_err(|e| Fail::new("Tilik's engine gave an answer that can't be read.", e)));
            if got.is_ok() {
                self.toast("Link turned off.", false, None);
            }
            self.shared(got);
        }));
    }
    /// what: "peeks" atau "exports".
    fn lend(self, id: i64, what: &'static str, on: bool) {
        work(async move {
            let got = put(format!("/api/shares/deck/{id}"), json!({ what: on })).await.and_then(|v| serde_json::from_value(v).map_err(|e| Fail::new("Tilik's engine gave an answer that can't be read.", e)));
            self.shared(got);
        });
    }
    /// Buat tautannya, atau lihat yang sudah ada.
    pub fn share(self, kind: &'static str, id: i64) {
        spawn(self.read_shares());
        let (busy, peeks, exports) = (signal(false), signal(true), signal(false));
        let make = move || {
            if busy.get_untracked() {
                return;
            }
            busy.set(true);
            work(async move {
                self.shared(post::<Shares>("/api/shares", json!({ "kind": kind, "id": id, "peeks": peeks.get_untracked(), "exports": exports.get_untracked() })).await);
                busy.set(false);
            });
        };
        let mine = computed(move || self.shares.with(|s| s.of(kind, id).cloned()));
        let deck = kind == "deck";
        let what = if deck { "People on the same network can edit this presentation with you in their browser. They can change its text, layout, notes, and slides. They can't open the rest of Tilik, and nobody gets in until you let them." } else { "People on the same network can open this dashboard in their browser, always with the latest data. They can use its filters, but they can't change anything or open the rest of Tilik." };
        self.dialog(if deck { "Edit together" } else { "Share link" }, 540.0, move || {
            let shut = move || self.dialog.set(None);
            let body = view().child(dynamic(move || Some(match mine.get() {
                None => view().gap(p(12.0)).child(say(what, 450, 14.0, 21.0)).when(deck, |v| v.children([
                    lend(&PEEKS, move || peeks.get(), move |on| peeks.set(on)),
                    lend(&EXPORTS, move || exports.get(), move |on| exports.set(on)),
                ])).children(notes(deck)),
                Some(l) => view().gap(p(12.0)).child(address(self, &l.path)).when(deck, |v| v.children([
                    lend(&PEEKS, move || mine.with(|l| l.as_ref().is_some_and(|l| l.peeks)), move |on| self.lend(id, "peeks", on)),
                    lend(&EXPORTS, move || mine.with(|l| l.as_ref().is_some_and(|l| l.exports)), move |on| self.lend(id, "exports", on)),
                ])).children(notes(deck)).when(deck, |v| v.child(crate::join::people(self, id))),
            })));
            let left = view().child(dynamic(move || Some(match mine.get() {
                None => button(Kind::Bare, "", "Cancel").on_press(shut),
                Some(_) => button(Kind::Bare, "", "Turn off link").on_press(move || self.unshare(kind, id)),
            })));
            let right = view().child(dynamic(move || Some(match mine.get() {
                None => wait(button(Kind::Main, "link", "Create link"), move || !busy.get()).on_press(make),
                Some(_) if self.shares.with(|s| s.base.is_none()) => button(Kind::Main, "", "Done").on_press(shut),
                Some(l) => button(Kind::Main, "copy", "Copy link").on_press(move || {
                    shut();
                    self.copy_link(&l.path);
                }),
            })));
            (body, vec![left, right])
        });
    }
}

/// Yang bisa diizinkan ke tamu: namanya, lalu keterangannya saat menyala dan saat mati.
const PEEKS: [&str; 3] = ["Let them add your peeks", "They see the names of all your saved peeks, can add any of them to these slides, and can change the filters you set up.", "They can only use the charts, numbers and filters that are already on these slides."];
const EXPORTS: [&str; 3] = ["Let them export", "They can save these slides as PowerPoint or PDF. A PowerPoint file carries the numbers behind its charts, and is easy to pass on.", "Only you can save these slides as a file. A PowerPoint file carries the numbers behind its charts, and is easy to pass on."];
fn lend([name, yes, no]: &'static [&'static str; 3], on: impl Fn() -> bool + Clone + 'static, set: impl Fn(bool) + 'static) -> View {
    let said = on.clone();
    let why = move || SharedString::from(if said() { *yes } else { *no });
    row().gap(p(16.0)).px(p(14.0)).py(p(10.0)).rounded(p(8.0)).border(p(1.0)).border_color(LINE)
        .child(view().flex_1().child(say(*name, 600, 14.0, 21.0)).child(say(why, 450, 13.0, 19.5).text_color(INK2)))
        .child(toggle(name, on, set))
}
/// Alamat yang dikirim ke orang lain.
fn address(sh: Shell, path: &str) -> View {
    let Some(base) = sh.shares.with(|s| s.base.clone()) else {
        return view().px(p(12.0)).py(p(10.0)).rounded(p(8.0)).bg(WARN_WASH).child(point("alert", "This computer isn't connected to a network, so nobody can open the link right now. Connect it, then open this window again."));
    };
    view().px(p(14.0)).py(p(10.0)).rounded(p(8.0)).bg(NOOK).child(say(format!("{base}{path}"), 500, 13.0, 19.5).font_family(MONO).selectable(true))
}
fn point(sign: &str, t: &str) -> View {
    view().flex_row().items_start().gap(p(10.0)).child(icon(sign, 16.0).mt(p(2.5)).text_color(INK2)).child(say(t.to_string(), 450, 14.0, 21.0).flex_1())
}
fn notes(deck: bool) -> Vec<View> {
    let mut all = vec![
        point("monitor", "The link works while Tilik is open on this computer. If this computer gets a new network address, copy the link again."),
        point("lock", if deck { "The people you let in see the slides, the notes, and the results behind the charts. The connection isn't encrypted, so don't use it on public Wi-Fi." } else { "Anyone on the network who has the link can see this dashboard and the results behind its cards. The connection isn't encrypted, so don't use it on public Wi-Fi." }),
    ];
    let who = if cfg!(windows) { "Windows" } else if apple() { "macOS" } else { return all };
    all.push(point("info", &format!("{who} may ask if Tilik can use the network. Choose Allow, or other computers can't open the link.")));
    all
}

/// Tanda di samping nama dashboard atau presentasi yang sedang dibagikan.
pub fn badge(sh: Shell, kind: &'static str, id: Option<i64>) -> AnyElement {
    let on = computed(move || !guest() && id.is_some_and(|id| sh.shares.with(|s| s.has(kind, id))));
    dynamic(move || on.get().then(|| {
        row().h(p(26.0)).px(p(9.0)).gap(p(6.0)).flex_none().rounded(p(13.0)).bg(WASH).text_color(INK2).cursor_pointer().soft().hover(|s| s.text_color(INK)).focusable(true).accessible(true).role(AccessibilityRole::Button).label("Shared with a link")
            .on_press(move || sh.share(kind, id.unwrap_or(0))).child(icon("link", 13.0)).child(say("Shared", 600, 12.5, 18.75))
    }))
}

/// Semua yang sedang dibagikan, di Settings.
pub fn shared(sh: Shell) -> AnyElement {
    spawn(sh.read_shares());
    dynamic(move || {
        let all = sh.shares.get();
        (!all.links.is_empty()).then(|| group("Shared with a link", all.links.iter().map(|l| {
            let (kind, id, path) = (if l.kind == "deck" { "deck" } else { "board" }, l.id, l.path.clone());
            let copy = all.base.is_some().then(|| button(Kind::Soft, "copy", "Copy link").on_press(move || sh.copy_link(&path)));
            line_of(l.name.clone(), format!("{} Shared {}.", if kind == "deck" { "Slides. People you let in can edit them." } else { "Dashboard." }, ago(&l.at)), row().flex_wrap().gap(p(8.0)).child(button(Kind::Bare, "", "Turn off").on_press(move || sh.unshare(kind, id))).children(copy))
        }).collect()))
    })
}
