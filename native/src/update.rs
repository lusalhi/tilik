//! Pembaruan Tilik sendiri: keadaannya, tombol di bilah atas, dan pengaturannya.
use crate::app::{Page, Shell};
use crate::data::{Fail, get, post};
use crate::format::date;
use crate::look::*;
use crate::saves::work;
use crate::settings::{line_of, part};
use crate::ui::*;
use nsh_core::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct News {
    pub state: String,
    pub source: String,
    pub folder: Option<String>,
    pub version: String,
    pub percent: i64,
    pub message: String,
    /// Kapan terakhir berhasil diperiksa.
    pub checked: Option<String>,
    /// Versi yang gagal menyala, jadi yang lama dipakai lagi.
    pub back: Option<String>,
    /// Berganti setiap kali Tilik dinyalakan.
    pub run: i64,
}
impl News {
    fn busy(&self) -> bool {
        matches!(self.state.as_str(), "checking" | "getting")
    }
    /// Keterangan di Settings.
    fn text(&self, now: &str) -> String {
        let v = &self.version;
        match self.state.as_str() {
            _ if self.source == "off" => format!("Tilik doesn't look for new versions. This is Tilik {now}."),
            "checking" => "Looking for a new version\u{2026}".into(),
            "getting" if self.percent >= 100 => format!("Checking Tilik {v}\u{2026}"),
            "getting" => format!("Getting Tilik {v}, {}% done. You can keep working.", self.percent),
            "ready" => format!("Tilik {v} is ready. It is installed when you restart Tilik, or the next time you open it."),
            "found" => format!("Tilik {v} is available. On this computer you need to install it yourself."),
            "failed" => self.message.clone(),
            _ => match (&self.back, &self.checked) {
                (Some(b), _) => format!("Tilik {b} could not start here, so Tilik went back to {now}. Your data is as it was before."),
                (_, Some(t)) => format!("Tilik {now} is the newest version. Checked {}.", date(t, None, false)),
                _ => format!("This is Tilik {now}. It has not looked for a new version yet."),
            },
        }
    }
}

impl Shell {
    fn told(&self, got: Result<News, Fail>) {
        match got {
            Ok(n) => self.news.set(Rc::new(n)),
            Err(e) => self.failed(&e),
        }
    }
    /// Baca keadaannya, dan ikuti selama Tilik masih mencari atau mengunduh.
    pub async fn follow(self) {
        let mut tries = 0;
        loop {
            let n = match get::<News>("/api/update").await {
                Ok(n) => n,
                // Satu jawaban yang gagal tidak boleh membuat tombolnya terus terlihat sibuk.
                Err(_) if tries < 30 && untracked(|| self.news.with(|n| n.busy())) => {
                    tries += 1;
                    timer(Duration::from_secs(2)).await;
                    continue;
                }
                Err(_) => return,
            };
            let busy = n.busy();
            if untracked(|| self.news.with(|old| **old != n)) {
                self.news.set(Rc::new(n));
            }
            if !busy {
                return;
            }
            timer(Duration::from_millis(700)).await;
        }
    }
    /// Mesinnya memeriksa sendiri. Di sini hasilnya cukup dilihat sesekali.
    pub fn watch_updates(self) {
        spawn(async move {
            for wait in [0, 20].into_iter().chain(std::iter::repeat(300)) {
                timer(Duration::from_secs(wait)).await;
                self.follow().await;
            }
        });
    }
    /// Tombolnya berganti begitu keadaannya berubah, jadi yang ditunggu tidak boleh ikut berhenti bersamanya.
    pub fn update_do(self, what: &'static str) {
        work(async move {
            self.told(post("/api/update", json!({ "do": what })).await);
            self.follow().await;
        });
    }
    fn update_from(self, from: String) {
        if from == "folder" && untracked(|| self.news.with(|n| n.folder.is_none())) {
            return self.update_do("folder");
        }
        work(async move {
            match crate::data::set(json!({ "update": from })).await {
                Ok(_) => self.follow().await,
                Err(e) => self.failed(&e),
            }
        });
    }
    fn restart(self) {
        self.leave(|sh| {
            work(async move {
                match post::<Value>("/api/update", json!({ "do": "restart" })).await {
                    Ok(v) => {
                        sh.guard.set(None);
                        crate::frame::updating(v["run"].as_i64());
                    }
                    Err(e) => sh.failed(&e),
                }
            });
        });
    }
}

/// Tombol di bilah atas. Hanya ada kalau ada versi baru.
pub fn badge(sh: Shell) -> AnyElement {
    let state = computed(move || sh.news.with(|n| n.state.clone()));
    dynamic(move || {
        let (sign, name) = match state.get().as_str() {
            "ready" => ("refresh", "Restart to update"),
            "found" => ("download", "New version"),
            _ => return None,
        };
        let go = move || if sign == "refresh" { sh.restart() } else { sh.go(Page::Settings) };
        Some(if crate::app::slim() { tool(name, 34.0, icon(sign, 16.0)).on_press(go) } else { button(Kind::Soft, sign, name).on_press(go) })
    })
}

pub fn updates(sh: Shell) -> View {
    let news = sh.news;
    let source = move || news.with(|n| n.source.clone());
    let says = move || SharedString::from(sh.boot.with(|b| news.with(|n| n.text(&b.version))));
    let note = "GitHub is asked once a day, and none of your data is sent. A folder can be on this computer or on your network.";
    let all = [("github", "GitHub", ""), ("folder", "Folder", "folder"), ("off", "Off", "")].map(|(v, t, i)| (v.to_string(), t, i)).to_vec();
    let act = dynamic(move || {
        let n = news.get();
        let b = |sign, name| button(Kind::Soft, sign, name);
        match n.state.as_str() {
            _ if n.source == "off" => None,
            "checking" | "getting" => Some(row().h(p(34.0)).child(spinner(16.0))),
            "ready" => Some(button(Kind::Main, "refresh", "Restart to update").on_press(move || sh.restart())),
            "found" => Some(if n.source == "folder" { b("folder", "Show the file") } else { b("external", "Open the download page") }.on_press(move || sh.update_do("show"))),
            "failed" => Some(b("refresh", "Try again").on_press(move || sh.update_do("check"))),
            _ => Some(b("refresh", "Check now").on_press(move || sh.update_do("check"))),
        }
    });
    let folder = dynamic(move || {
        let n = news.get();
        (n.source == "folder").then(|| line_of("Update folder", format!("{}\nPut the package from Tilik's release page here, without renaming it. Tilik runs what it finds, so use a folder that only people you trust can change.", n.folder.clone().unwrap_or_default()), button(Kind::Soft, "folder", "Change").on_press(move || sh.update_do("folder"))).border_t(p(1.0)).border_t_color(LINE2))
    });
    part("Updates", vec![view().child(line_of("Get updates from", note, seg("Get updates from", source, all, move |v| sh.update_from(v)))).child(folder), line_of("Version", says, act), line_of("Release notes", "What changed in the version you are using.", button(Kind::Soft, "sparkles", "See what's new").on_press(move || sh.whats_new(false)))])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_says_what_happens_next() {
        let n = |state: &str| News { state: state.into(), source: "github".into(), version: "0.7.0".into(), ..News::default() };
        assert!(n("ready").text("0.6.0").starts_with("Tilik 0.7.0 is ready"));
        assert!(n("idle").text("0.6.0").contains("not looked"));
        let back = News { back: Some("0.7.0".into()), checked: Some("2026-01-02T03:04:05".into()), ..n("idle") };
        assert!(back.text("0.6.0").contains("went back to 0.6.0"));
        assert!(News { source: "off".into(), ..n("ready") }.text("0.6.0").contains("doesn't look"));
    }
}
