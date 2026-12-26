//! "What's new": catatan rilis yang muncul sekali setelah Tilik diperbarui, dan bisa dibuka lagi dari Settings.
use crate::app::Shell;
use crate::data::{Fail, get, post};
use crate::look::*;
use crate::saves::work;
use crate::tile::{dotted, marked};
use crate::ui::*;
use nsh_core::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::rc::Rc;
use std::time::Duration;

const SITE: &str = "https://github.com/lusalhi/tilik/releases";

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Part {
    name: String,
    items: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Release {
    version: String,
    parts: Vec<Part>,
}
/// Yang terbaru di depan. unseen: berapa yang belum pernah ditampilkan.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Notes {
    unseen: usize,
    all: Vec<Release>,
}
impl Notes {
    /// Yang ditampilkan: versi yang sekarang, ditambah versi yang terlewat kalau muncul sendiri.
    fn shown(mut self, fresh: bool) -> Vec<Release> {
        self.all.truncate(if fresh { self.unseen } else { 1 });
        self.all
    }
}

impl Shell {
    /// fresh: muncul sendiri setelah diperbarui. Kalau catatannya tidak terbaca, yang sedang bekerja tidak perlu tahu.
    pub fn whats_new(self, fresh: bool) {
        work(async move {
            let all = match get::<Notes>("/api/notes").await {
                Ok(n) => Rc::new(n.shown(fresh)),
                Err(e) if !fresh => return self.failed(&e),
                Err(_) => return,
            };
            let Some(first) = all.first() else { return };
            while fresh && self.dialog.with_untracked(Option::is_some) {
                timer(Duration::from_millis(300)).await;
            }
            self.dialog(format!("What's new in Tilik {}", first.version), 580.0, move || body(self, &all));
            if fresh {
                drop(post::<Value>("/api/notes", json!({})).await as Result<_, Fail>);
            }
        });
    }
}

/// Awalnya hanya ringkasannya, yaitu isi pertama tiap bagian.
fn body(sh: Shell, all: &Rc<Vec<Release>>) -> (View, Vec<View>) {
    let (full, all) = (signal(false), all.clone());
    let shut = move || sh.dialog.set(None);
    let list = dynamic(move || {
        let full = full.get();
        let part = |x: &Part| view().gap(p(3.0)).child(say(x.name.clone(), 700, 14.5, 21.75)).map(|v| match full {
            true => v.gap(p(5.0)).children(x.items.iter().map(|t| dotted(t))),
            false => v.children(x.items.first().map(|t| marked(t, 450, 14.0).text_color(INK2))),
        });
        view().gap(p(if full { 20.0 } else { 14.0 })).children(all.iter().enumerate().flat_map(|(i, r)| {
            // Versi yang terlewat menyusul di bawah versi yang sekarang.
            let head = (i > 0).then(|| say(format!("New in {}", r.version), 700, 16.0, 24.0).pt(p(10.0)).into_element());
            head.into_iter().chain(r.parts.iter().map(|x| part(x).into_element())).collect::<Vec<_>>()
        }))
    });
    // Di layar yang paling sempit tiga tombol tidak muat, jadi yang ini tinggal ikonnya.
    let more = row().flex_1().child(dynamic(|| {
        let b = if window().width.0 < 390.0 { tool("All releases", 34.0, icon("external", 16.0)).ml(p(-9.0)) } else { button(Kind::Bare, "external", "All releases").ml(p(-13.0)) };
        Some(b.on_press(|| drop(open_url(SITE))))
    }));
    let wide = view().child(dynamic(move || Some(if full.get() { button(Kind::Soft, "", "Show less") } else { button(Kind::Soft, "", "Show all changes") }.on_press(move || full.update(|f| *f = !*f)))));
    (view().child(list), vec![more, wide, button(Kind::Main, "", "Got it").on_press(shut)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missed_versions_are_shown_only_after_an_update() {
        let n = |unseen| Notes { unseen, all: ["0.9.0", "0.8.0", "0.7.0"].map(|v| Release { version: v.into(), ..Release::default() }).to_vec() };
        let of = |n: Notes, fresh| n.shown(fresh).into_iter().map(|r| r.version).collect::<Vec<_>>();
        assert_eq!(of(n(2), true), ["0.9.0", "0.8.0"]);
        assert_eq!(of(n(2), false), ["0.9.0"]);
        assert!(of(n(0), true).is_empty());
    }
}
