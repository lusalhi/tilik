//! Halaman untuk memulai presentasi: dari nol atau dari sebuah dashboard, dengan template pilihan.
use crate::app::{Page, Shell};
use crate::data::{Board, Card, Picked, Tile, choose, escape, file_name, filled, get, send_file};
use crate::format::count;
use crate::deck::{Deck, Dress, El, Kind as Sort, Link, Run, Slide, T, Template, W, Worn};
use crate::kinds::{THEMES, kinds};
use crate::look::*;
use crate::over::select;
use crate::picks::sample_of;
use crate::reel::{LINE_BOX, own_templates, show};
use crate::slides::File;
use crate::soft::*;
use crate::stage::sized;
use crate::tabs::split;
use crate::ui::*;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

thread_local! { static TRY: RefCell<Option<Worn>> = const { RefCell::new(None) }; }
/// Buka presentasi baru yang langsung memakai template ini.
pub fn with(sh: Shell, worn: Worn) {
    TRY.set(Some(worn));
    sh.go(Page::NewSlides(None));
}

/// Kartu yang pantas ditulis sebagai angka besar.
fn counts(t: &Tile) -> bool {
    t.card.as_ref().is_some_and(|c| matches!(c.viz["type"].as_str(), Some("number" | "trend" | "gauge")))
}
fn flat(t: &Tile) -> bool {
    t.card.as_ref().is_some_and(|c| matches!(c.viz["type"].as_str(), None | Some("table" | "pivot")))
}
fn title_of(t: &Tile) -> String {
    t.opts["title"].as_str().filter(|t| !t.is_empty()).map(String::from).or_else(|| t.card.as_ref().map(|c| c.name.clone())).unwrap_or_default()
}
/// Filter dashboard yang ikut dibawa.
pub fn bring(d: &mut Deck, params: &[Value]) {
    for x in params {
        if d.params.iter().all(|y| y["id"] != x["id"]) {
            d.params.push(x.clone());
        }
    }
}
fn defaults(d: &Deck) -> Picked {
    d.params.iter().filter(|p| filled(&p["default"])).map(|p| (p["id"].as_str().unwrap_or_default().to_string(), p["default"].clone())).collect()
}
fn kind_of(dress: &Dress, name: &str) -> Sort {
    dress.kinds.iter().find(|k| k.id == name).cloned().or_else(|| kinds().into_iter().find(|k| k.id == name)).unwrap_or_default()
}
/// Isi tulisan pertama yang masih kosong dan cocok.
fn write(s: &mut Slide, only: impl Fn(&El) -> bool, runs: Vec<Run>) {
    if let Some(e) = s.els.iter_mut().find(|e| e.ph && only(e)) {
        e.fill(runs);
    }
}
/// Satu slide dari satu kartu dashboard, atau dari beberapa kartu angka sekaligus.
pub fn slide_of(d: &mut Deck, dress: &Dress, tiles: &[Tile]) -> Option<Slide> {
    let first = tiles.first()?;
    for t in tiles {
        if let (Some(id), Some(m)) = (t.card_id, t.opts["maps"].as_object()) {
            let to = d.maps.entry(id.to_string()).or_insert_with(|| json!({}));
            m.iter().for_each(|(k, v)| to[k] = v.clone());
        }
    }
    let name = match (counts(first), tiles.len()) {
        (true, 1) => "Big number",
        (true, _) => "Four numbers",
        _ if flat(first) => "Table",
        _ => "Chart",
    };
    let mut s = d.slide(&kind_of(dress, name));
    s.picked = defaults(d);
    if !counts(first) {
        let id = first.card_id?;
        write(&mut s, |e| e.f && !e.num, vec![Run::word(&title_of(first))]);
        let spot = s.els.iter().position(|e| e.t == T::Hole && e.want != "picture");
        let viz = if flat(first) { json!({ "type": first.card.as_ref().and_then(|c| c.viz["type"].as_str()).unwrap_or("table") }) } else { Value::Null };
        match spot.map(|i| &mut s.els[i]) {
            Some(e) => {
                (e.t, e.card, e.viz, e.want, e.c) = (T::Chart, Some(id), viz, String::new(), String::new());
                let (id, top) = (e.id.clone(), e.y);
                // Keterangan pertanyaannya jadi catatan di bawah judul. Kalau tidak ada, tempatnya dipakai grafiknya.
                let about = first.card.as_ref().and_then(|c| c.description.clone()).filter(|t| !t.trim().is_empty());
                if let Some(i) = s.els.iter().position(|x| x.ph && x.t == T::Text && !x.f && x.y < top) {
                    match about {
                        Some(t) => (s.els[i].ph, s.els[i].runs) = (false, vec![Run::word(t.trim())]),
                        None => {
                            let up = top - s.els.remove(i).y - 12.0;
                            if let Some(e) = s.els.iter_mut().find(|e| e.id == id) {
                                (e.y, e.h) = (e.y - up, e.h + up);
                            }
                        }
                    }
                }
            }
            None => {
                let e = El { id: d.next(), t: T::Chart, card: Some(id), viz, x: 48.0, y: 120.0, w: 864.0, h: 370.0, ..El::default() };
                s.els.push(e);
            }
        }
        return Some(s);
    }
    for (i, t) in tiles.iter().enumerate() {
        let tag = i as u8 + 1;
        let live = Run::live(Link { card: t.card_id?, what: String::new(), how: "short".into() }, "\u{2026}");
        write(&mut s, |e| e.num && e.tag == tag, vec![live]);
        write(&mut s, |e| !e.num && e.tag == tag, vec![Run::word(&title_of(t))]);
    }
    if name == "Four numbers" && s.els.len() == 16 && tiles.len() < 4 {
        roomy(&mut s, tiles.len());
    }
    Some(s)
}
/// Dua atau tiga angka: kotak yang tidak terpakai dibuang, dan sisanya memenuhi slide.
fn roomy(s: &mut Slide, n: usize) {
    s.els.truncate(n * 4);
    for (i, e) in s.els.iter_mut().enumerate() {
        let (box_, first) = (i / 4, i % 4 == 0);
        if n == 2 {
            if first { e.h = 540.0 } else { e.y += 135.0 }
        } else if box_ == 2 && first {
            e.w = W;
        }
    }
}
/// Buang tanda penulisan catatan, karena di slide hanya tulisannya yang dibutuhkan.
fn plain(t: &str) -> String {
    t.lines().map(|l| l.trim_start_matches(['#', '-', '*', '>', ' ']).replace("**", "")).collect::<Vec<_>>().join("\n").trim().to_string()
}
/// Seluruh dashboard jadi presentasi: sampul, satu slide untuk tiap kartu, dan pembuka untuk tiap bagian.
pub fn from_board(mut b: Board, mut d: Deck, dress: &Dress) -> Deck {
    let tabs = split(&mut b);
    bring(&mut d, &b.params);
    let mut cover = d.slide(&kind_of(dress, "Cover"));
    write(&mut cover, |e| e.f, vec![Run::word(&b.name)]);
    if let Some(t) = b.description.as_ref().filter(|t| !t.trim().is_empty()) {
        write(&mut cover, |e| !e.f, vec![Run::word(t.trim())]);
    }
    d.slides.push(cover);
    let mut part = 0;
    let mut section = |d: &mut Deck, name: &str| {
        part += 1;
        let mut s = d.slide(&kind_of(dress, "Section"));
        if let Some(e) = s.els.iter_mut().find(|e| e.runs == [Run::word("1")]) {
            e.runs = vec![Run::word(&part.to_string())];
        }
        write(&mut s, |e| e.f, vec![Run::word(name)]);
        d.slides.push(s);
    };
    let groups: Vec<(Option<String>, Option<String>)> = if tabs.is_empty() { vec![(None, None)] } else { tabs.into_iter().map(|t| (Some(t.id), Some(t.text))).collect() };
    for (tab, name) in groups {
        let mut mine: Vec<&Tile> = b.tiles.iter().filter(|t| t.tab == tab).collect();
        mine.sort_by_key(|t| (t.y, t.x));
        if let Some(n) = name.filter(|_| !mine.is_empty()) {
            section(&mut d, &n);
        }
        let mut nums: Vec<Tile> = Vec::new();
        let flush = |d: &mut Deck, nums: &mut Vec<Tile>| {
            let s = slide_of(d, dress, nums);
            d.slides.extend(s);
            nums.clear();
        };
        for t in mine {
            let card = t.kind == "card" && t.card_id.is_some() && t.card.as_ref().is_some_and(|c| !c.trashed);
            if card && counts(t) {
                nums.push(t.clone());
                if nums.len() == 4 {
                    flush(&mut d, &mut nums);
                }
                continue;
            }
            flush(&mut d, &mut nums);
            let words = plain(t.opts["text"].as_str().unwrap_or_default());
            if card {
                let s = slide_of(&mut d, dress, std::slice::from_ref(t));
                d.slides.extend(s);
            } else if t.kind == "heading" && !words.is_empty() {
                section(&mut d, &words);
            } else if !words.is_empty() && let Some(s) = d.slides.last_mut() {
                // Catatan di dashboard jadi catatan pembicara di slide sebelumnya.
                s.notes = [s.notes.as_str(), &words].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
            }
        }
        flush(&mut d, &mut nums);
    }
    d
}

/// Presentasi kosong dengan template ini.
fn blank(worn: &Worn, own: &[Template]) -> (Deck, Dress) {
    let look = match worn {
        Worn::Own(id) => own.iter().find(|t| t.id == *id).map(|t| t.body.clone()),
        Worn::Tilik(_) => None,
    };
    let d = Deck { template: worn.clone(), look, ..Deck::default() };
    let dress = crate::slides::dress_of(&d, own);
    (d, dress)
}

type Made = (File, Vec<Card>, Vec<Template>);
pub fn begin(sh: Shell, board: Option<i64>) -> View {
    let made: Signal<Option<Rc<Made>>> = signal_with(None, SignalEquals::Never);
    let own: Signal<Rc<Vec<Template>>> = signal_with(Rc::default(), SignalEquals::Never);
    let tried = TRY.take();
    let direct = tried.is_some();
    let (reading, home) = (signal(false), Owner::current());
    let (from, at, worn, busy) = (signal(board.is_some() as usize), signal(board), signal(tried.unwrap_or_default()), signal(false));
    sh.load_library();
    let create = move || {
        if busy.get_untracked() {
            return;
        }
        if from.get_untracked() == 2 {
            return open_powerpoint(sh, busy, home);
        }
        let pick = if from.get_untracked() == 1 { at.get_untracked() } else { None };
        busy.set(true);
        // Tombolnya dibuat ulang begitu busy berubah, jadi pekerjaannya ikut halaman ini dan bukan tombolnya.
        home.run(|| _ = spawn(async move {
            let templates = own_templates().await;
            let (mut d, dress) = blank(&worn.get_untracked(), &templates);
            let (mut file, mut cards) = (File::default(), Vec::new());
            if let Some(id) = pick {
                let b = match get::<Board>(format!("/api/boards/{id}")).await {
                    Ok(b) => b,
                    Err(e) => {
                        busy.set(false);
                        return sh.failed(&e);
                    }
                };
                cards = b.tiles.iter().filter_map(|t| t.card.clone()).collect();
                file.name = b.name.clone();
                file.folder = b.folder_id;
                d = from_board(b, d, &dress);
            } else {
                let cover = dress.kinds.first().cloned().unwrap_or_default();
                let s = d.slide(&cover);
                d.slides.push(s);
            }
            file.deck = d;
            made.set(Some(Rc::new((file, cards, templates))));
        }));
    };
    spawn(async move { own.set(Rc::new(own_templates().await)) });
    if direct {
        create();
    }
    view().flex_1().min_h(p(0.0)).child(dynamic(move || {
        if let Some(m) = made.get() {
            let (file, cards, own) = (*m).clone();
            return untracked(|| show(sh, file, None, false, cards, own, Default::default()));
        }
        if direct {
            return loading();
        }
        let wide = window().width.0 as f64;
        let side = wide >= 1080.0;
        let room = if side { wide - 400.0 - 48.0 - 112.0 } else { wide - 64.0 };
        let cols = ((room + 20.0) / 216.0).floor().max(1.0);
        let left = view().gap(p(10.0)).w(p(if side { 400.0 } else { room.min(560.0) })).flex_none()
            .child(say("New slides", 700, 26.0, 34.0).letter_spacing(p(-0.39)).mb(p(14.0)))
            .child(choice(from, 0, "Slides from scratch", "Start with a cover, then add slides one by one."))
            .child(choice(from, 1, "A dashboard", "Its cards become charts and numbers on slides. You can move and change everything afterwards."))
            .child(when(move || from.get() == 1, move || boards(sh, at)))
            .child(choice(from, 2, "Open from PowerPoint", "Text, pictures and shapes stay separate, so you can go on editing. The template comes from the file too."))
            .child(dynamic(move || if busy.get() && from.get() == 2 {
                row().h(p(40.0)).mt(p(16.0)).justify_center().gap(p(10.0)).child(spinner(15.0)).child(say("Reading the file", 500, 14.0, 21.0).text_color(INK2))
            } else {
                let name = if from.get() == 2 { "Choose a file" } else { "Create slides" };
                wait(button(Kind::Main, "", name), move || !busy.get() && (from.get() != 1 || at.get().is_some())).h(p(40.0)).justify_center().mt(p(16.0)).on_press(move || if from.get_untracked() != 1 || at.get_untracked().is_some() {
                    create();
                })
            }));
        let mine = dynamic(move || own.get().iter().map(|t| card(worn, Dress::own(t.id, &t.name, &t.body))).collect::<Vec<_>>());
        let new = view().w(p(196.0)).h(p(147.0)).rounded(p(10.0)).border(p(1.5)).border_dashed().border_color(EDGE).px(p(6.0)).justify_center().gap(p(2.0))
            .child(crate::hunt::tap("plus", "New template", None, move || sh.go(Page::Template(None))))
            .child(dynamic(move || if reading.get() {
                row().h(p(34.0)).px(p(10.0)).gap(p(10.0)).child(spinner(15.0)).child(say("Reading the file", 500, 14.0, 21.0).text_color(INK2))
            } else {
                crate::hunt::tap("upload", "From PowerPoint", None, move || from_powerpoint(sh, reading, home))
            }));
        let grid = move || view().flex_row().flex_wrap().gap_x(p(20.0)).gap_y(p(24.0)).max_w(p(cols * 216.0 - 20.0));
        let right = view().flex_1().min_w(p(0.0)).child(say("Your templates", 700, 16.0, 34.0).mb(p(10.0))).child(grid().child(mine).child(new))
            .child(say("From Tilik", 700, 16.0, 34.0).mt(p(28.0)).mb(p(10.0))).child(grid().children(THEMES.map(|id| card(worn, Dress::tilik(id)))));
        view().flex_1().min_h(p(0.0)).child(vertical_scroll().flex_1().child(view().when(side, |v| v.flex_row()).gap(p(if side { 48.0 } else { 32.0 })).px(p(if side { 56.0 } else { 32.0 })).pt(p(40.0)).pb(p(60.0)).child(left)
            // Berkas PowerPoint membawa templatenya sendiri.
            .child(right.opacity(move || if from.get() == 2 { 0.4f32 } else { 1.0 }).pointer_events(move || if from.get() == 2 { PointerEvents::None } else { PointerEvents::Auto }))))
    }))
}
/// Buat template dari berkas PowerPoint, lalu buka supaya bisa diperiksa.
fn from_powerpoint(sh: Shell, reading: Signal<bool>, home: Owner) {
    spawn(async move {
        let file = match choose("PowerPoint files", &["pptx", "potx", "pptm", "potm"]).await {
            Ok(Some(f)) => f,
            Ok(None) => return,
            Err(e) => return sh.toast(e, true, None),
        };
        reading.set(true);
        let name = file_name(&file);
        let got = send_file::<Value>(format!("/api/templates/read?name={}", escape(&name)), file).await;
        if !home.is_live() {
            return;
        }
        reading.set(false);
        match got {
            Ok(v) => {
                sh.go(Page::Template(v["id"].as_i64()));
                let left = v["left"].as_i64().unwrap_or(0);
                let more = [
                    v["missing"].as_str().map(|f| format!("The font {f} isn't on this computer. Add its file under Heading font.")),
                    (left > 0).then(|| format!("{} can't be shown here and {} left out.", count(left, "item"), if left == 1 { "was" } else { "were" })),
                ];
                sh.toast(["Template made from your file.".to_string()].into_iter().chain(more.into_iter().flatten()).collect::<Vec<_>>().join(" "), false, None);
            }
            Err(e) => sh.failed(&e),
        }
    });
}
/// Buka berkas PowerPoint sebagai presentasi baru, lalu sebutkan yang tidak bisa dibawa.
fn open_powerpoint(sh: Shell, busy: Signal<bool>, home: Owner) {
    // Tombolnya hilang selama berkasnya dibaca, jadi pekerjaannya ikut halaman ini dan bukan tombolnya.
    home.run(|| _ = spawn(async move {
        let file = match choose("PowerPoint files", &["pptx", "pptm", "ppsx", "ppsm"]).await {
            Ok(Some(f)) => f,
            Ok(None) => return,
            Err(e) => return sh.toast(e, true, None),
        };
        busy.set(true);
        let name = file_name(&file);
        let got = send_file::<Value>(format!("/api/decks/read?name={}", escape(&name)), file).await;
        // Halamannya sudah ditinggalkan. Slidenya tetap ada di Library.
        if !home.is_live() {
            return sh.load_library();
        }
        busy.set(false);
        match got {
            Ok(v) => {
                sh.go(Page::Slides(v["id"].as_i64().unwrap_or(0)));
                let (done, lost) = (opened(&v), missed(&v));
                if lost.is_empty() {
                    return sh.toast(done, false, None);
                }
                sh.dialog(done, 460.0, move || {
                    let all = lost.iter().map(|t| note("info", t.clone(), false)).collect::<Vec<_>>();
                    (view().gap(p(10.0)).child(say("Some of it is different here:", 450, 14.0, 21.0)).children(all), vec![button(Kind::Main, "", "OK").on_press(move || sh.dialog.set(None))])
                });
            }
            Err(e) => sh.failed(&e),
        }
    }));
}
fn opened(v: &Value) -> String {
    format!("{} opened from PowerPoint", count(v["slides"].as_i64().unwrap_or(0), "slide"))
}
/// Yang tidak bisa dibawa dari PowerPoint, masing-masing satu kalimat.
pub fn missed(v: &Value) -> Vec<String> {
    let n = |k: &str| v["left"][k].as_i64().unwrap_or(0);
    let is = |n: i64, one: &'static str, more: &'static str| if n == 1 { one } else { more };
    let mut out = Vec::new();
    if n("slide") > 0 {
        out.push(format!("{} {} left out. A presentation can have up to 300 slides when you open it from PowerPoint.", count(n("slide"), "slide"), is(n("slide"), "was", "were")));
    }
    let gaps: Vec<String> = [("chart", "chart"), ("table", "table"), ("diagram", "SmartArt graphic"), ("picture", "picture")].iter().filter(|(k, _)| n(k) > 0).map(|(k, name)| count(n(k), name)).collect();
    if !gaps.is_empty() {
        let all: i64 = ["chart", "table", "diagram", "picture"].iter().map(|k| n(k)).sum();
        out.push(format!("{} couldn't be opened. An empty spot marks {}.", gaps.join(", "), is(all, "its place", "each place")));
    }
    if n("item") > 0 {
        out.push(format!("{} can't be shown here and {} left out.", count(n("item"), "item"), is(n("item"), "was", "were")));
    }
    if n("turned") > 0 {
        out.push(format!("{} with turned text {} a picture.", count(n("turned"), "item"), is(n("turned"), "became", "each became")));
    }
    if n("media") > 0 {
        out.push(is(n("media"), "A video or sound won't play here. Only its picture came along.", "Videos and sounds won't play here. Only their pictures came along.").into());
    }
    if v["moves"] == true {
        out.push("Animations and transitions were left out.".into());
    }
    match v["hidden"].as_i64().unwrap_or(0) {
        0 => {}
        1 => out.push("1 hidden slide is visible now.".into()),
        n => out.push(format!("{n} hidden slides are visible now.")),
    }
    if let Some(f) = v["missing"].as_str() {
        out.push(format!("The heading font {f} isn't on this computer. Add its file in the template, under Heading font."));
    }
    out
}
fn choice(at: Signal<usize>, i: usize, name: &'static str, note: &'static str) -> View {
    let on = move || at.get() == i;
    view().flex_row().items_start().gap(p(13.0)).px(p(16.0)).py(p(15.0)).rounded(p(12.0)).border(p(1.0)).border_color(move || if on() { ACTION } else { LINE }).bg(TILE).soft().hover(|s| s.bg(WASH)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Radio).label(name).on_press(move || at.set(i))
        .child(when(on, || view().absolute().inset(p(-1.0)).rounded(p(12.0)).border(p(2.0)).border_color(ACTION).pointer_events(PointerEvents::None)))
        .child(view().w(p(18.0)).h(p(18.0)).mt(p(2.0)).flex_none().rounded(p(9.0)).border(move || p(if on() { 6.0 } else { 1.5 })).border_color(move || if on() { ACTION } else { EDGE }))
        .child(view().flex_1().child(say(name, 650, 15.0, 22.0)).child(say(note, 450, 14.0, 21.0).text_color(INK2)))
}
fn boards(sh: Shell, at: Signal<Option<i64>>) -> View {
    view().pt(p(10.0)).child(dynamic(move || {
        let Some(lib) = sh.library.get() else { return loading() };
        let mut all: Vec<_> = lib.iter().filter(|x| x.kind == "board" && x.trashed_at.is_none()).collect();
        all.sort_by(|a, b| b.seen_at.cmp(&a.seen_at));
        if all.is_empty() {
            return note("info", "You have no dashboards yet. Start from scratch, or make a dashboard first.", false);
        }
        if untracked(|| at.get()).is_none() {
            at.set(all.first().map(|x| x.id));
        }
        field("Dashboard", select(sh, "Dashboard", move || at.get(), all.iter().map(|x| (Some(x.id), x.name.clone())).collect(), move |v| at.set(v)))
    }))
}
/// Satu template: slide pertamanya, tiga jenis lain di bawahnya, dan namanya.
fn card(worn: Signal<Worn>, d: Dress) -> View {
    let (me, pick) = (d.worn.clone(), d.worn.clone());
    let on = computed(move || worn.with(|w| *w == me));
    let name = d.name.clone();
    let d = Rc::new(d);
    let one = |i: usize, w: f64, h: f64| {
        let (d, s) = (d.clone(), sample_of(&d, i));
        canvas(move || sized(crate::stage::sample(&d, &s, true), w / W).painter(false)).w(p(w)).h(p(h)).pointer_events(PointerEvents::None)
    };
    // Tiga jenis yang paling menunjukkan warnanya.
    let more = [7usize, 8, 2].map(|i| i.min(d.kinds.len().saturating_sub(1)));
    view().w(p(196.0)).gap(p(8.0)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Radio).label(name.clone()).on_press(move || worn.set(pick.clone()))
        .child(view().child(view().rounded(p(10.0)).overflow_hidden().h(p(147.0)).child(one(0, 196.0, 110.0)).child(row().children(more.map(|i| one(i, 196.0 / 3.0, 37.0)))))
            .child(view().absolute().inset(p(0.0)).rounded(p(10.0)).border(p(1.0)).border_color(LINE_BOX).pointer_events(PointerEvents::None))
            .child(when(move || on.get(), || view().absolute().inset(p(-4.0)).rounded(p(14.0)).border(p(3.0)).border_color(NILA).pointer_events(PointerEvents::None))))
        .child(say(name, 650, 14.0, 21.0).truncate())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(kind: &str, y: i32, x: i32, id: i64, viz: &str) -> Tile {
        Tile { kind: "card".into(), x, y, card_id: Some(id), card: Some(Card { id: Some(id), name: format!("{kind} {id}"), viz: json!({ "type": viz }), ..Card::default() }), opts: json!({ "maps": { "time": { "col": id } } }), ..Tile::default() }
    }

    #[test]
    fn a_dashboard_becomes_slides_in_reading_order() {
        let words = |kind: &str, y: i32, t: &str| Tile { kind: kind.into(), y, opts: json!({ "text": t }), ..Tile::default() };
        let b = Board {
            name: "Coffee".into(), description: Some("All branches".into()),
            params: vec![json!({ "id": "time", "name": "Time", "type": "date", "default": "past30" }), json!({ "id": "city", "name": "City", "type": "text" })],
            tiles: vec![tile("Chart", 4, 0, 4, "bar"), tile("Number", 0, 8, 2, "number"), tile("Number", 0, 0, 1, "trend"), tile("Number", 0, 16, 3, "gauge"), words("text", 9, "**Look** at this"), words("heading", 10, "Stock"), tile("Table", 12, 0, 5, "table"), tile("Number", 20, 0, 6, "number")],
            ..Board::default()
        };
        let d = from_board(b, Deck::default(), &Dress::tilik("nila"));
        let kinds: Vec<&str> = d.slides.iter().map(|s| s.kind.as_str()).collect();
        assert_eq!(kinds, ["Cover", "Four numbers", "Chart", "Section", "Table", "Big number"]);
        assert_eq!(d.cards(), [1, 2, 3, 4, 5, 6]);
        // Tiga angka memenuhi slidenya, urut dari kiri.
        let three = &d.slides[1].els;
        assert_eq!((three.len(), three[8].w), (12, 960.0));
        assert_eq!(three.iter().filter(|e| e.num).map(|e| match &e.runs[0] { Run::Live { live, .. } => live.card, _ => 0 }).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(d.slides[2].notes, "Look at this");
        assert!(d.slides[2].picked.contains_key("time") && !d.slides[2].picked.contains_key("city"));
        // Tanpa keterangan, grafiknya naik mengisi tempat catatan.
        let chart = d.slides[2].els.iter().find(|e| e.t == T::Chart).unwrap();
        assert_eq!((d.slides[2].els.len(), chart.y, chart.y + chart.h), (2, 108.0, 490.0));
        assert_eq!(d.maps["4"]["time"]["col"], 4);
        assert_eq!(d.slides[4].els.iter().filter(|e| e.blank() && e.t == T::Hole).count(), 0);
    }

    #[test]
    fn what_powerpoint_loses_is_said_once_each() {
        assert_eq!(opened(&json!({ "slides": 1 })), "1 slide opened from PowerPoint");
        assert!(missed(&json!({ "slides": 3, "hidden": 0, "moves": false, "left": {}, "missing": null })).is_empty());
        let all = missed(&json!({ "hidden": 2, "moves": true, "left": { "chart": 1, "picture": 2, "item": 1 }, "missing": "Garamond" }));
        assert_eq!(all, [
            "1 chart, 2 pictures couldn't be opened. An empty spot marks each place.",
            "1 item can't be shown here and was left out.",
            "Animations and transitions were left out.",
            "2 hidden slides are visible now.",
            "The heading font Garamond isn't on this computer. Add its file in the template, under Heading font.",
        ]);
    }
}
