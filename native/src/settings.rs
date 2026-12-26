//! Pengaturan. Semuanya disimpan di komputer ini.
use crate::app::Shell;
use crate::data::post;
use crate::folder::title;
use crate::format::{count, date, num};
use crate::frame::framed;
use crate::look::*;
use crate::over::select;
use crate::ui::*;
use nsh_core::prelude::*;
use serde_json::{Value, json};

pub fn part(name: &'static str, rows: Vec<View>) -> View {
    view().bg(TILE).border(p(1.0)).border_color(LINE).rounded(p(12.0)).px(p(18.0)).pt(p(16.0)).pb(p(6.0)).mb(p(14.0)).child(head2(name))
        .children(rows.into_iter().enumerate().map(|(i, r)| r.when(i > 0, |r| r.border_t(p(1.0)).border_t_color(LINE2))))
}
pub fn line_of(name: &'static str, note: impl IntoReactive<SharedString>, side: impl IntoElement) -> View {
    // Di jendela sempit pilihannya turun ke bawah keterangannya.
    row().flex_wrap().justify_between().gap_x(p(22.0)).gap_y(p(10.0)).py(p(13.0)).child(view().flex_1().min_w(p(170.0)).child(say(name, 650, 14.0, 21.0)).child(say(note, 450, 13.0, 19.5).text_color(INK2))).child(view().flex_none().child(side))
}
/// Contoh nilai uang dengan mata uang yang sedang dipakai.
fn money(c: &str) -> String {
    let gap = if c.ends_with(|x: char| x.is_ascii_alphabetic()) { "\u{a0}" } else { "" };
    format!("{c}{gap}{}", num(25000.0, 0, 2))
}
/// Batas waktu yang ditawarkan, ditambah yang sedang dipakai kalau tidak ada di daftar.
fn limits(now: i64) -> Vec<(i64, String)> {
    let mut all = vec![30, 60, 120, 300, 600, 1800, 3600, now];
    all.sort_unstable();
    all.dedup();
    all.into_iter().map(|n| (n, if n < 60 { format!("{n} seconds") } else { count(n / 60, "minute") })).collect()
}

pub fn settings(sh: Shell) -> View {
    let b = sh.boot;
    let of = move |k: &'static str| move || b.with(|b| b.settings.get(k).and_then(Value::as_str).unwrap_or_default().to_string());
    let put = move |k: &'static str| move |v: String| sh.set(k, v.into());
    let named = |all: &[(&str, &'static str, &'static str)]| all.iter().map(|(v, t, i)| (v.to_string(), *t, *i)).collect::<Vec<_>>();
    // Contohnya ditulis ulang begitu pengaturannya berubah.
    let sample = move || {
        b.with(|_| ());
        SharedString::from(format!("Example: {}", num(1234567.89, 0, 2)))
    };
    let cash = move || SharedString::from(format!("Shown before values in money columns. Example: {}", b.with(|_| money(&of("currency")()))));
    let now = move || SharedString::from(b.with(|b| format!("Decides what \"today\" means and how days are grouped. Now: {}", date(&b.now, None, false))));
    let limit = move || b.with(|b| b.settings.get("timeout").and_then(Value::as_i64).unwrap_or(120));
    let zones = move || {
        let own = b.with(|b| if b.settings.get("timezone").and_then(Value::as_str) == Some("system") { b.timezone.clone() } else { "automatic".into() });
        std::iter::once(("system".to_string(), format!("Same as computer ({own})"))).chain(chrono_tz::TZ_VARIANTS.iter().map(|z| z.name()).filter(|z| z.contains('/') || *z == "UTC").map(|z| (z.to_string(), z.replace('_', " ")))).collect::<Vec<_>>()
    };
    let me = element_ref();
    let cur = signal(untracked(of("currency")));
    me.on_focus_out(move || {
        let t = untracked(|| cur.get()).trim().to_string();
        if t != untracked(of("currency")) {
            sh.set("currency", t.into());
        }
    });
    let folder = move || b.with(|b| b.data_dir.clone());
    let quit = move || sh.confirm("Quit Tilik?", if framed() { "The window closes. Everything you saved is kept." } else { "Tilik stops, and this page can't be used until you open it again. Everything you saved is kept." }, "Quit Tilik", || {
        spawn(async {
            if post::<Value>("/api/quit", json!({})).await.is_ok() {
                crate::frame::quit();
            }
        });
    });
    let licenses = row().flex_wrap().py(p(12.0)).child(say(move || SharedString::from(b.with(|b| format!("Tilik {}. Built with several open source libraries,\u{a0}", b.version))), 450, 12.5, 18.75).text_color(INK2))
        .child(row().cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Link).label("See their licenses").on_press(move || sh.web("/LICENSES.txt")).child(say("see their licenses.", 600, 12.5, 18.75).text_color(LINK)));
    let display = part("Display", vec![
        line_of("Theme", "Can follow your computer's setting.", seg("Theme", of("theme"), named(&[("system", "System", "monitor"), ("light", "Light", "sun"), ("dark", "Dark", "moon")]), put("theme"))),
        line_of("Number format", sample, seg("Number format", of("number_style"), named(&[("en", "1,234.5", ""), ("id", "1.234,5", "")]), put("number_style"))),
        line_of("Currency", cash, boxed(line(cur, "", false).max_length(8u32)).w(p(92.0)).element_ref(&me)),
    ]);
    let time = part("Time", vec![
        line_of("Time zone", now, view().w(p(262.0)).child(dynamic(move || select(sh, "Time zone", of("timezone"), zones(), put("timezone"))))),
        line_of("Start of week", "Used when data is grouped by week.", seg("Start of week", of("week_start"), named(&[("monday", "Monday", ""), ("sunday", "Sunday", "")]), put("week_start"))),
    ]);
    let queries = part("Queries", vec![
        line_of("Time limit", "Queries that take longer than this are stopped so the database isn't overloaded.", view().w(p(262.0)).child(dynamic(move || select(sh, "Time limit", limit, limits(limit()), move |n| sh.set("timeout", n.into()))))),
        line_of("Remember dashboard results", "Dashboards open with the last results right away, then update them. The results are kept on this computer. Turning this off deletes them.", seg("Remember dashboard results", of("remember"), named(&[("on", "On", ""), ("off", "Off", "")]), put("remember"))),
    ]);
    let store = row().flex_wrap().justify_between().gap_x(p(22.0)).gap_y(p(10.0)).py(p(13.0))
        .child(view().flex_1().min_w(p(170.0)).child(say("Storage location", 650, 14.0, 21.0)).child(say(move || SharedString::from(folder()), 450, 13.0, 19.5).font_family(MONO).text_color(INK2).selectable(true)).child(say("To make a backup, quit Tilik first, then copy this folder.", 450, 13.0, 19.5).text_color(INK2)))
        .child(button(Kind::Soft, "copy", "Copy path").on_press(move || {
            drop(set_clipboard_text(untracked(folder)));
            sh.toast("Path copied.", false, None);
        }));
    let app = part("App", vec![store, line_of("Quit Tilik", if framed() { "Same as closing the window." } else { "Closing the browser tab does not stop Tilik." }, button(Kind::Soft, "power", "Quit").on_press(quit))]).child(licenses);
    view().flex_1().child(scroll().flex_1().child(view().w(move || p((window().width.0 as f64 - 48.0).min(672.0))).self_center().pt(p(28.0)).pb(p(80.0)).child(title("Settings", "", Vec::new())).child(display).child(time).child(queries).child(crate::update::updates(sh)).child(app)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unusual_time_limit_is_still_listed() {
        let names = |n| limits(n).into_iter().map(|x| x.1).collect::<Vec<_>>();
        assert_eq!(names(120).len(), 7);
        assert_eq!(names(45)[..3], ["30 seconds", "45 seconds", "1 minute"]);
    }
}
