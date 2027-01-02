//! Pengaturan. Semuanya disimpan di komputer ini.
use crate::app::{Shell, slim};
use crate::data::post;
use crate::folder::title;
use crate::format::{count, date, iso, moment, num, stamp};
use crate::frame::framed;
use crate::look::*;
use crate::over::select;
use crate::saves::work;
use crate::soft::*;
use crate::ui::*;
use nsh_core::prelude::*;
use serde_json::{Value, json};

/// Bagian halaman ini. Namanya juga dipakai di alamatnya.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Section {
    General,
    Data,
    Updates,
}
impl Section {
    pub const ALL: [Section; 3] = [Section::General, Section::Data, Section::Updates];
    pub fn name(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Data => "Data",
            Section::Updates => "Updates",
        }
    }
    fn sign(self) -> &'static str {
        match self {
            Section::General => "sliders",
            Section::Data => "database",
            Section::Updates => "refresh",
        }
    }
    fn id(self) -> String {
        self.name().to_lowercase()
    }
    pub fn of(id: &str) -> Option<Section> {
        Section::ALL.into_iter().find(|s| s.id() == id)
    }
    /// Isinya, supaya bisa dicari dari kotak pencarian.
    pub fn words(self) -> &'static str {
        match self {
            Section::General => "theme dark light number format currency time zone week size zoom quit",
            Section::Data => "time limit query timeout remember dashboard results storage folder location backup network share link shared dashboards move onedrive sync",
            Section::Updates => "version github release notes what's new licenses",
        }
    }
}

/// Satu kotak berisi beberapa pengaturan. Judulnya boleh kosong.
pub fn group(name: &'static str, rows: Vec<View>) -> View {
    view().bg(TILE).border(p(1.0)).border_color(LINE).rounded(p(12.0)).px(p(18.0)).py(p(5.0)).mb(p(14.0)).when(!name.is_empty(), |v| v.pt(p(16.0)).child(head2(name)))
        .children(rows.into_iter().enumerate().map(|(i, r)| r.when(i > 0, |r| r.border_t(p(1.0)).border_t_color(LINE2))))
}
fn line_with(name: impl IntoReactive<SharedString>, note: Option<Text>, side: impl IntoElement) -> View {
    // Di jendela sempit pilihannya turun ke bawah keterangannya. Nama saja tidak butuh tempat selebar itu.
    let least = if note.is_some() { 150.0 } else { 100.0 };
    row().flex_wrap().justify_between().gap_x(p(22.0)).gap_y(p(10.0)).py(p(13.0)).child(view().flex_1().min_w(p(least)).child(say(name, 650, 14.0, 21.0)).when_some(note, |v, t| v.child(t))).child(view().flex_none().max_w_full().child(side))
}
pub fn line_of(name: impl IntoReactive<SharedString>, note: impl IntoReactive<SharedString>, side: impl IntoElement) -> View {
    line_with(name, Some(say(note, 450, 13.0, 19.5).text_color(INK2)), side)
}
/// Yang sudah jelas dari namanya.
pub fn bare_line(name: &'static str, side: impl IntoElement) -> View {
    line_with(name, None, side)
}
/// Batas waktu yang ditawarkan, ditambah yang sedang dipakai kalau tidak ada di daftar.
fn limits(now: i64) -> Vec<(i64, String)> {
    let mut all = vec![30, 60, 120, 300, 600, 1800, 3600, now];
    all.sort_unstable();
    all.dedup();
    all.into_iter().map(|n| (n, if n < 60 { format!("{n} seconds") } else { count(n / 60, "minute") })).collect()
}
/// Contoh nilai uang dengan mata uang yang sedang dipakai.
fn money(c: &str) -> String {
    let gap = if c.ends_with(|x: char| x.is_ascii_alphabetic()) { "\u{a0}" } else { "" };
    format!("{c}{gap}{}", num(1250000.0, 0, 2))
}
/// Minggu yang sedang berjalan.
fn week(now: &str, sunday: bool) -> String {
    // Hari ke-0 adalah Kamis, 1 Januari 1970.
    let Some(day) = stamp(now).map(|t| t.div_euclid(86400)) else { return String::new() };
    let first = day - (day + if sunday { 4 } else { 3 }).rem_euclid(7);
    date(&iso(first * 86400, false), Some("week"), false)
}

/// Gambar kecil halaman Tilik dalam satu tema. `half`: hanya separuh kotaknya, jadi isinya lebih rapat.
fn mini(dark: bool, half: bool) -> View {
    let of = move |c: AdaptiveColor| if dark { c.dark } else { c.light };
    let bar = move |h: f64, c| view().flex_1().h(p(h)).rounded_t(p(2.0)).bg(of(c));
    view().flex_1().h_full().bg(of(WELL)).px(p(if half { 6.0 } else { 10.0 })).pt(p(9.0)).gap(p(7.0)).overflow_hidden()
        .child(row().gap(p(5.0)).child(view().w(p(7.0)).h(p(7.0)).rounded(p(3.5)).bg(of(NILA))).child(view().w(p(if half { 12.0 } else { 26.0 })).h(p(5.0)).rounded(p(2.5)).bg(of(INK3))).child(view().flex_1()).child(view().w(p(14.0)).h(p(7.0)).rounded(p(2.5)).bg(of(ACTION))))
        .child(view().flex_1().flex_row().items_end().gap(p(if half { 2.0 } else { 4.0 })).px(p(if half { 4.0 } else { 8.0 })).pt(p(8.0)).rounded_t(p(5.0)).bg(of(CARD)).border(p(1.0)).border_color(of(LINE)).children([(16.0, NILA), (27.0, NILA), (21.0, NILA), (36.0, SPOT), (30.0, NILA)].map(|(h, c)| bar(h, c))))
}
fn themes(now: impl Fn() -> String + Copy + 'static, set: impl Fn(String) + Copy + 'static) -> View {
    let one = move |id: &'static str, name: &'static str, looks: &[bool]| {
        let on = move || now() == id;
        view().flex_1().min_w(p(90.0)).max_w(p(210.0)).gap(p(7.0)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Radio).label(name).on_press(move || set(id.into()))
            // Bingkainya selalu setebal yang terpilih, supaya gambarnya tidak bergeser.
            .child(view().p(p(2.0)).rounded(p(12.0)).border(p(2.0)).border_color(move || if on() { ACTION } else { fade(TILE, 0.0, 0.0) }).soft()
                .child(view().h(p(84.0)).flex_row().rounded(p(8.0)).border(p(1.0)).border_color(LINE).overflow_hidden().children(looks.iter().map(|d| mini(*d, looks.len() > 1)))))
            .child(say(name, 600, 13.0, 19.5).text_center().text_color(move || if on() { INK } else { INK2 }))
    };
    view().flex_row().flex_wrap().gap(p(10.0)).mx(p(-4.0)).accessible(true).label("Theme").child(one("system", "System", &[false, true])).child(one("light", "Light", &[false])).child(one("dark", "Dark", &[true]))
}

pub fn settings(sh: Shell) -> View {
    let (at, stay) = (sh.section, sh.stay());
    let was = stay.borrow().turned.clone().or(stay.borrow().tab.clone());
    if let Some(s) = was.and_then(|t| Section::of(&t)) {
        at.set(s);
    }
    // Alamat dan tombol kembali ikut menyebut bagiannya.
    effect(move || {
        stay.borrow_mut().turned = Some(at.get().id());
        sh.mark();
    });
    let body = move || dynamic(move || match at.get() {
        Section::General => general(sh),
        Section::Data => data(sh),
        Section::Updates => view().child(crate::update::updates(sh)).child(licenses(sh)),
    }.enter(FADE));
    let link = move |s: Section| {
        let on = computed(move || at.get() == s);
        row().h(p(36.0)).px(p(12.0)).gap(p(10.0)).rounded(p(8.0)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Tab).label(s.name()).on_press(move || at.set(s))
            .bg(move || if on.get() { WASH } else { fade(PAGE, 0.0, 0.0) }).text_color(move || if on.get() { INK } else { INK2 }).soft().hover(|s| s.text_color(INK))
            .child(icon(s.sign(), 16.0)).child(say(s.name(), 600, 14.0, 21.0).flex_1())
            .when(s == Section::Updates, |v| v.child(when(move || sh.news.with(|n| n.waiting()), || view().w(p(8.0)).h(p(8.0)).rounded(p(4.0)).bg(ACTION))))
    };
    let narrow = computed(slim);
    let inside = dynamic(move || Some(if narrow.get() {
        view().child(seg("Settings", move || at.get(), Section::ALL.map(|s| (s, s.name(), "")).to_vec(), move |s| at.set(s)).mb(p(14.0))).child(body())
    } else {
        view().flex_row().items_start().gap(p(28.0)).child(view().w(p(184.0)).flex_none().gap(p(2.0)).children(Section::ALL.map(link))).child(view().flex_1().min_w(p(0.0)).child(body()))
    }));
    view().flex_1().child(vertical_scroll().flex_1().child(view().w(move || p((window().width.0 as f64 - 48.0).min(884.0))).self_center().pt(p(28.0)).pb(p(80.0)).child(title("Settings", "", Vec::new())).child(inside)))
}

/// Nilai sebuah pengaturan, dan cara menggantinya.
fn of(sh: Shell, k: &'static str) -> impl Fn() -> String + Copy + 'static {
    move || sh.boot.with(|b| b.settings.get(k).and_then(Value::as_str).unwrap_or_default().to_string())
}
fn put(sh: Shell, k: &'static str) -> impl Fn(String) + Copy + 'static {
    move |v| sh.set(k, v.into())
}
fn named(all: &[(&str, &'static str)]) -> Vec<(String, &'static str, &'static str)> {
    all.iter().map(|(v, t)| (v.to_string(), *t, "")).collect()
}

fn general(sh: Shell) -> View {
    let b = sh.boot;
    let zones = move || {
        let own = b.with(|b| if b.settings.get("timezone").and_then(Value::as_str) == Some("system") { b.timezone.clone() } else { "automatic".into() });
        std::iter::once(("system".to_string(), format!("Same as computer ({own})"))).chain(chrono_tz::TZ_VARIANTS.iter().map(|z| z.name()).filter(|z| z.contains('/') || *z == "UTC").map(|z| (z.to_string(), z.replace('_', " ")))).collect::<Vec<_>>()
    };
    let (me, currency) = (element_ref(), of(sh, "currency"));
    let cur = signal(untracked(currency));
    me.on_focus_out(move || {
        let t = untracked(|| cur.get()).trim().to_string();
        if t != untracked(currency) {
            sh.set("currency", t.into());
        }
    });
    // Semua pengaturan di bawahnya terlihat akibatnya di sini.
    let show = |name: &'static str, what: fn(&crate::data::Boot) -> String| view().flex_1().min_w(p(130.0)).child(say(name, 550, 12.0, 18.0).text_color(INK2)).child(say(move || SharedString::from(b.with(|b| what(b))), 650, 14.5, 21.75));
    let sample = view().flex_row().flex_wrap().gap_x(p(16.0)).gap_y(p(10.0)).px(p(14.0)).py(p(11.0)).mt(p(10.0)).mb(p(4.0)).rounded(p(8.0)).bg(SUM)
        .child(show("Number", |_| num(1234567.89, 0, 2)))
        .child(show("Money", |b| money(b.settings.get("currency").and_then(Value::as_str).unwrap_or_default())))
        .child(show("Now", |b| date(&b.now, Some("minute"), false)))
        .child(show("This week", |b| week(&b.now, b.settings.get("week_start").and_then(Value::as_str) == Some("sunday"))));
    let key = if apple() { "\u{2318}" } else { "Ctrl" };
    let size = framed().then(|| line_of("Size", format!("{key} + and {key} \u{2212} work everywhere in Tilik."), row().gap(p(6.0))
        .child(small("minus", "Smaller").on_press(|| crate::frame::zoom(-1))).child(small("plus", "Larger").on_press(|| crate::frame::zoom(1))).child(small("", "Reset").on_press(|| crate::frame::zoom(0)))));
    let look = view().pt(p(10.0)).pb(p(13.0)).child(themes(of(sh, "theme"), put(sh, "theme")));
    let quit = move || sh.confirm("Quit Tilik?", "Tilik stops, and this page can't be used until you open it again. Everything you saved is kept.", "Quit Tilik", || {
        spawn(async {
            if post::<Value>("/api/quit", json!({})).await.is_ok() {
                crate::frame::quit();
            }
        });
    });
    view().child(group("Theme", std::iter::once(look).chain(size).collect()))
        .child(group("Numbers and dates", vec![
            view().child(sample).child(bare_line("Number format", seg("Number format", of(sh, "number_style"), named(&[("en", "1,234.5"), ("id", "1.234,5")]), put(sh, "number_style")))),
            line_of("Currency", "Shown before values in money columns.", boxed(line(cur, "", false).max_length(8u32)).w(p(92.0)).element_ref(&me)),
            line_of("Time zone", "Decides what \"today\" means and how days are grouped.", view().w(move || p((window().width.0 as f64 - 88.0).min(262.0))).child(dynamic(move || select(sh, "Time zone", of(sh, "timezone"), zones(), put(sh, "timezone"))))),
            bare_line("Weeks start on", seg("Weeks start on", of(sh, "week_start"), named(&[("monday", "Monday"), ("sunday", "Sunday")]), put(sh, "week_start"))),
        ]))
        // Jendela Tilik sendiri cukup ditutup.
        .when(!framed(), |v| v.child(group("", vec![line_of("Quit Tilik", "Closing the browser tab does not stop Tilik.", button(Kind::Soft, "power", "Quit").on_press(quit))])))
}

fn data(sh: Shell) -> View {
    let limit = move || sh.boot.with(|b| b.settings.get("timeout").and_then(Value::as_i64).unwrap_or(120));
    let folder = move || sh.boot.with(|b| b.data_dir.clone());
    let keep = of(sh, "remember");
    let open = move || {
        spawn(async move {
            if let Err(e) = post::<Value>("/api/data-folder", json!({})).await {
                sh.failed(&e);
            }
        });
    };
    let path = row().gap(p(8.0)).pl(p(14.0)).pr(p(6.0)).py(p(6.0)).mt(p(10.0)).rounded(p(8.0)).bg(SUM)
        .child(say(move || SharedString::from(folder()), 500, 13.0, 19.5).font_family(MONO).selectable(true).flex_1())
        .child(tool("Copy path", 30.0, icon("copy", 15.0)).on_press(move || {
            drop(set_clipboard_text(untracked(folder)));
            sh.toast("Path copied.", false, None);
        }));
    view().child(group("Queries", vec![
            line_of("Time limit", "Slower queries are stopped, so the database isn't overloaded.", view().w(p(180.0)).child(dynamic(move || select(sh, "Time limit", limit, limits(limit()), move |n| sh.set("timeout", n.into()))))),
            line_of("Remember dashboard results", "Dashboards open right away with the last results, then update. Turning this off deletes the saved results.", toggle("Remember dashboard results", move || keep() == "on", move |on| sh.set("remember", if on { "on" } else { "off" }.into()))),
        ]))
        .child(group("Storage", vec![
            view().child(path).child(line_of("Everything you save is in this folder", "To make a backup, quit Tilik first, then copy the folder.", button(Kind::Soft, "folder", "Open folder").on_press(open))),
            view().child(dynamic(move || Some(location(sh, sh.boot.with(|b| b.place.clone()))))),
        ]))
        .child(crate::share::shared(sh))
}

/// Letak folder datanya, dan cara memindahkannya.
fn location(sh: Shell, at: crate::data::Place) -> View {
    if at.fixed {
        return line_with("Location", Some(say("Set with --data-dir when Tilik was started, so it can't be changed here.", 450, 13.0, 19.5).text_color(INK2)), view());
    }
    let ask = move |what: &'static str| {
        work(async move {
            match post::<Plan>("/api/place", json!({ "do": what })).await {
                Ok(p) if p.to.is_some() => moving(sh, p),
                Ok(_) => {}
                Err(e) => sh.failed(&e),
            }
        });
    };
    let side = row().flex_wrap().gap(p(8.0)).when(at.moved, |v| v.child(button(Kind::Bare, "", "Use this computer").on_press(move || ask("home")))).child(button(Kind::Soft, "", "Change folder").on_press(move || ask("choose")));
    let note = match (&at.synced, at.moved) {
        (Some(who), true) => format!("This folder is synced by {who}. Close Tilik here, and let it finish syncing, before you open it on another computer."),
        (None, true) => "You chose this folder. Only one computer can have it open at a time.".into(),
        _ => "Tilik's own folder on this computer. It can also be on another drive or in a shared folder.".into(),
    };
    view().child(line_of("Location", note, side))
        .when_some(at.failed, |v, why| v.child(view().flex_row().items_start().gap(p(8.0)).pb(p(13.0)).text_color(DANGER).child(icon("alert", 15.0).mt(p(2.0))).child(say(format!("Your data was not moved. {why}"), 550, 13.0, 19.5).selectable(true).flex_1())))
}

/// Folder yang baru dipilih, dan apa yang akan terjadi kalau dipakai.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
struct Plan {
    to: Option<String>,
    /// Sudah ada data Tilik di sana, dan ini terakhir berubahnya (milidetik).
    has: Option<f64>,
    home: bool,
    /// Layanan yang menyalin folder ini ke komputer lain.
    synced: Option<String>,
}
fn moving(sh: Shell, plan: Plan) {
    let from = sh.boot.with_untracked(|b| b.data_dir.clone());
    let when = plan.has.map(|t| if t > 0.0 { format!(", last changed {}", moment(t)) } else { String::new() });
    let to = plan.to.clone().unwrap_or_default();
    // Data milik orang lain hanya bisa dibuka. Yang di folder bawaan milik sendiri, jadi boleh diganti.
    let (open, copy) = (plan.has.is_some(), plan.has.is_none() || plan.home);
    let title = match (plan.home, open) {
        (true, _) => "Use the folder on this computer?",
        (_, true) => "Open the data in this folder?",
        _ => "Move your data to this folder?",
    };
    sh.dialog(title, 500.0, move || {
        let go = move |copy: bool| {
            sh.dialog.set(None);
            sh.again("/api/place", json!({ "do": "use", "copy": copy }));
        };
        let point = |sign: &str, t: String| view().flex_row().items_start().gap(p(10.0)).child(icon(sign, 16.0).mt(p(2.5)).text_color(INK2)).child(say(t, 450, 14.0, 21.0).flex_1());
        let mut told = Vec::new();
        if let Some(when) = &when {
            told.push(point("database", format!("This folder already has Tilik data{when}.")));
        }
        told.push(match (open, copy) {
            (true, true) => point("copy", "You can open that data, or bring your current data along. Then the data that is there now is kept in a folder called before-move.".into()),
            (true, false) => point("folder", format!("Tilik opens that data instead of yours. Yours stays in {from}, and nothing is combined.")),
            _ => point("copy", format!("Tilik copies your data there, then opens again. The data in {from} stays as a backup.")),
        });
        if !plan.home {
            told.push(match &plan.synced {
                Some(who) => view().px(p(12.0)).py(p(10.0)).rounded(p(8.0)).bg(WARN_WASH).child(point("alert", format!("This folder is synced by {who}, so take turns. If two people have Tilik open at the same time, one of them loses their changes. Close Tilik when you are done, and let the folder finish syncing before someone else opens it."))),
                None => point("monitor", "Only one computer can have this folder open at a time. The others are told which computer is using it.".into()),
            });
            told.push(point("lock", "Anyone who can open this folder can also read your data and the database passwords saved in it.".into()));
        }
        // Di layar paling sempit tiga tombol tidak muat. Membatalkannya tetap bisa dengan tanda silang di atas.
        let room = !(open && copy) || window().width.0 >= 440.0;
        let mut keys = Vec::from_iter(room.then(|| button(Kind::Bare, "", "Cancel").on_press(move || sh.dialog.set(None))));
        if open {
            keys.push(button(if copy { Kind::Soft } else { Kind::Main }, "", if copy { "Open that data" } else { "Open and restart" }).on_press(move || go(false)));
        }
        if copy {
            keys.push(button(Kind::Main, "", if open { "Bring my data" } else { "Move and restart" }).on_press(move || go(true)));
        }
        (view().gap(p(12.0)).child(view().px(p(12.0)).py(p(8.0)).rounded(p(8.0)).bg(NOOK).child(say(to.clone(), 500, 13.0, 19.5).font_family(MONO).selectable(true))).children(told), keys)
    });
}

fn licenses(sh: Shell) -> View {
    row().flex_wrap().px(p(4.0)).child(say("Built with several open source libraries,\u{a0}", 450, 12.5, 18.75).text_color(INK2))
        .child(row().cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Link).label("See their licenses").on_press(move || sh.web("/LICENSES.txt")).child(say("see their licenses.", 600, 12.5, 18.75).text_color(LINK)))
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

    #[test]
    fn this_week_follows_its_first_day() {
        // 26 Desember 2026 hari Sabtu, 27 Desember hari Minggu.
        assert_eq!([("2026-12-26T14:00:00", false), ("2026-12-26T14:00:00", true), ("2026-12-27T00:00:00", false), ("2026-12-27T00:00:00", true)].map(|(t, s)| week(t, s)),
            ["21\u{2013}27 Dec 2026", "20\u{2013}26 Dec 2026", "21\u{2013}27 Dec 2026", "27 Dec 2026\u{2013}2 Jan 2027"]);
    }
}
