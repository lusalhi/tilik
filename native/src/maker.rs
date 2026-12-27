//! Pembuat template: warna, huruf, logo, dan jenis-jenis slidenya. Tiap jenis disusun di kanvas yang sama dengan slide.
use crate::app::Page;
use crate::data::{Fail, choose, escape, file_name, get, post, put, send_file};
use crate::deck::{Deck, Dress, El, Kind as Sort, Slide, Style, T, Template, Worn, H, W};
use crate::hue::{Typeface, hex, read, solid};
use crate::hunt::{link, tap};
use crate::kinds::{kinds, look_of, spots};
use crate::look::*;
use crate::over::{item, select};
use crate::pane::{about, back, flag, heads, sec};
use crate::picks::{Picture, any, picture_for, thumb, wear};
use crate::saves::work;
use crate::slides::{File, Show};
use crate::soft::*;
use crate::ui::*;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::rc::Rc;

/// Tanda untuk logo di antara gambar yang tampil di semua slide.
const LOGO: u8 = 99;

/// Template menjadi berkas yang bisa disusun: tiap jenis slide jadi satu slide.
fn spread(name: &str, s: &Style) -> File {
    let slides = s.kinds.iter().map(|k| Slide { id: k.id.clone(), kind: k.id.clone(), back: k.back.clone(), els: k.els.clone(), ..Slide::default() }).collect();
    let names = s.kinds.iter().map(|k| Sort { els: Vec::new(), ..k.clone() }).collect();
    File { name: name.into(), deck: Deck { look: Some(Style { kinds: names, every: Vec::new(), ..s.clone() }), slides, every: s.every.clone(), seq: s.seq, ..Deck::default() }, ..File::default() }
}
/// Kebalikannya: satu template yang siap disimpan.
fn gather(d: &Deck) -> Style {
    let s = d.look.clone().unwrap_or_default();
    let kinds = d.slides.iter().map(|x| Sort { id: x.id.clone(), name: s.kinds.iter().find(|k| k.id == x.id).map_or_else(|| x.id.clone(), |k| k.name.clone()), back: x.back.clone(), els: x.els.clone() }).collect();
    Style { kinds, every: d.every.clone(), seq: d.seq, ..s }
}
pub fn opened(t: &Template) -> File {
    spread(&t.name, &t.body)
}
pub fn fresh() -> File {
    let look = look_of(&Dress::tilik("nila").theme);
    spread("My template", &numbered(Style { look, kinds: kinds(), ..Style::default() }))
}
/// Beri tiap elemen pengenal yang berbeda di seluruh template.
fn numbered(mut s: Style) -> Style {
    for e in s.kinds.iter_mut().flat_map(|k| &mut k.els).chain(&mut s.every) {
        s.seq += 1;
        e.id = format!("e{}", s.seq);
    }
    s
}
pub fn name_of(s: Show, id: &str) -> String {
    s.now.with(|f| f.deck.look.as_ref().and_then(|l| l.kinds.iter().find(|k| k.id == id).map(|k| k.name.clone()))).unwrap_or_else(|| id.into())
}

pub fn save(s: Show) {
    keep(s, None);
}
/// Simpan, lalu kerjakan yang berikutnya dengan nomor templatenya.
fn keep(s: Show, then: Option<Rc<dyn Fn(i64)>>) {
    s.finish();
    if s.busy.get_untracked() {
        return;
    }
    if let (Some(id), Some(go), false) = (s.id, &then, untracked(|| s.changed.get())) {
        return go(id);
    }
    let f = s.now.get_untracked();
    let body = json!({ "name": if f.name.trim().is_empty() { "My template" } else { &f.name }, "body": gather(&f.deck) });
    s.busy.set(true);
    work(async move {
        let got = match s.id {
            Some(id) => put(format!("/api/templates/{id}"), body).await,
            None => post::<Value>("/api/templates", body).await,
        };
        if !s.home.is_live() {
            return;
        }
        s.busy.set(false);
        let id = match got {
            Ok(v) => v["id"].as_i64().unwrap_or(0),
            Err(e) => return s.sh.failed(&e),
        };
        s.saved.set(f);
        if s.id.is_none() {
            let at = s.at.get_untracked();
            s.sh.swap(Page::Template(Some(id)));
            s.sh.stay().borrow_mut().tab = Some(at);
        }
        match then {
            Some(go) => go(id),
            None => s.sh.toast("Template saved. Your slides follow it.", false, None),
        }
    });
}
/// Buat presentasi baru dengan template ini. Tombol kembali membawa lagi ke pembuatnya.
pub fn try_it(s: Show) {
    keep(s, Some(Rc::new(move |id| crate::begin::with(s.sh, Worn::Own(id)))));
}

/// Tambah satu jenis slide, dengan judul yang tinggal digeser.
pub fn new_kind(s: Show) {
    s.insert_slides(|d| {
        let id = d.next();
        let title = El { id: d.next(), ..spots()[0].1.clone() };
        named(d, &id, "New kind");
        vec![Slide { id: id.clone(), kind: id, back: "bg".into(), els: vec![title], ..Slide::default() }]
    });
}
pub fn copy_kind(s: Show, id: &str) {
    let Some(x) = s.now.with_untracked(|f| f.deck.slides.iter().find(|x| x.id == id).cloned()) else { return };
    let name = untracked(|| name_of(s, id));
    s.go(id);
    s.insert_slides(|d| {
        let mut y = d.copy(&x);
        y.kind = y.id.clone();
        named(d, &y.id, &format!("{name} copy"));
        vec![y]
    });
}
fn named(d: &mut Deck, id: &str, name: &str) {
    let l = d.look.get_or_insert_with(Style::default);
    match l.kinds.iter_mut().find(|k| k.id == id) {
        Some(k) => k.name = name.into(),
        None => l.kinds.push(Sort { id: id.into(), name: name.into(), ..Sort::default() }),
    }
}
pub fn spots_menu(s: Show, me: &ElementRef) {
    s.finish();
    const SIGNS: [&str; 6] = ["heading", "text", "number", "bar", "table", "image"];
    s.sh.menu_by(me, spots().into_iter().zip(SIGNS).map(|((name, e), sign)| item(sign, name, move || s.add(vec![e.clone()]))).collect());
}

/// Panel rupa template, tampil selama tidak ada yang dipilih.
pub fn look(s: Show) -> Vec<View> {
    let of = move |f: fn(&Style) -> Value| s.now.with(|x| x.deck.look.as_ref().map_or(Value::Null, f));
    let set = move |tag: &str, f: &dyn Fn(&mut Style)| s.edit(tag, |d| f(d.look.get_or_insert_with(Style::default)));
    let well = move |name: String, now: Rc<dyn Fn() -> String>, on: Rc<dyn Fn(&str, String)>, drop: Option<Rc<dyn Fn()>>| {
        let (me, see) = (element_ref(), now.clone());
        let at = me;
        view().w(p(46.0)).items_center().gap(p(4.0))
            .child(view().element_ref(&me).w(p(44.0)).h(p(38.0)).rounded(p(8.0)).border(p(1.0)).border_color(crate::reel::LINE_BOX).bg(move || solid(read(&see()).unwrap_or_default())).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label(name.clone()).on_press(move || {
                let (now, on, drop) = (now.clone(), on.clone(), drop.clone());
                s.sh.panel_by(&at, 248.0, move || {
                    let (now, on, drop) = (now.clone(), on.clone(), drop.clone());
                    view().p(p(14.0)).gap(p(10.0)).child(any(220.0, move || read(&now()).unwrap_or_default(), move |tag, c| on(tag, c.into())))
                        .when_some(drop, |v, drop| v.child(tap("trash", "Remove this color", None, move || {
                            s.sh.shut();
                            drop();
                        })))
                });
            }))
            .child(say(name, 500, 12.0, 16.0).text_center().whitespace_nowrap())
    };
    let base = [("Main", 0), ("Second", 1), ("Accent", 2), ("Page", 3), ("Text", 4)].map(|(name, i)| {
        well(name.into(), Rc::new(move || s.now.with(|x| x.deck.look.as_ref().map(|l| slot(&l.look, i).clone())).unwrap_or_default()), Rc::new(move |tag, c| set(&format!("well {tag}"), &|l| *slot_mut(&mut l.look, i) = c.clone())), None)
    });
    let extra = dynamic(move || {
        let n = of(|l| l.look.extra.len().into()).as_u64().unwrap_or(0) as usize;
        let mut out: Vec<View> = (0..n).map(|i| well(format!("Extra {}", i + 1), Rc::new(move || s.now.with(|x| x.deck.look.as_ref().and_then(|l| l.look.extra.get(i).cloned())).unwrap_or_default()),
            Rc::new(move |tag, c| set(&format!("extra {tag}"), &|l| if let Some(x) = l.look.extra.get_mut(i) {
                *x = c.clone();
            })), Some(Rc::new(move || set("", &|l| _ = l.look.extra.remove(i)))))).collect();
        if n < 4 {
            out.push(view().w(p(46.0)).items_center().gap(p(4.0)).child(row().w(p(44.0)).h(p(38.0)).rounded(p(8.0)).border(p(1.5)).border_dashed().border_color(EDGE).justify_center().cursor_pointer().soft().hover(|s| s.border_color(INK3)).focusable(true).accessible(true).role(AccessibilityRole::Button).label("Add a color").child(icon("plus", 16.0))
                .on_press(move || set("", &|l| l.look.extra.push(hex([0x2f, 0x9e, 0x8f]))))).child(say("Add", 500, 12.0, 16.0)));
        }
        out
    });
    let fonts = own_fonts(s);
    let font = dynamic(move || {
        let all = fonts.get();
        let now = move || s.now.with(|x| x.deck.look.as_ref().map(|l| l.look.face()).unwrap_or_default());
        select(s.sh, "Heading font", now, heads(&all), move |f| set("", &|l| wear_font(&mut l.look, &f, &all)))
    });
    let stays = computed(move || s.now.with(|x| x.deck.look.as_ref().and_then(|l| l.look.file.as_ref()).is_some_and(|f| !f.sent)));
    let kind = computed(move || s.at.get());
    let mine = sec("This kind of slide").child(dynamic(move || {
        let id = kind.get();
        let name = untracked(|| name_of(s, &id));
        let text = signal(name);
        let (one, two) = (id.clone(), id);
        effect(move || {
            let now = name_of(s, &one);
            if text.get_untracked().trim() != now {
                text.set(now);
            }
        });
        boxed(bound(text, "Name", false).label("Name").on_change(move |t: &str| {
            text.set(t.into());
            let t = t.trim();
            if !t.is_empty() && untracked(|| name_of(s, &two)) != t {
                s.edit(&format!("kind name {two}"), |d| named(d, &two, t));
            }
        }))
    }));
    vec![
        sec("Colors").child(row().flex_wrap().items_start().gap(p(8.0)).children(base).child(extra)).child(about("Text on top turns light or dark by itself, so it stays readable.")),
        sec("Heading font").child(font)
            .child(row().child(link("upload", "Add a font file", move || add_font(s, fonts))))
            .child(when(move || stays.get(), || about("PowerPoint can't carry this font in the file. Computers without it show a different font. PDF files always show it."))),
        logo(s),
        mine,
        back(s),
    ]
}
/// Huruf dari berkas yang pernah ditambahkan. Yang sedang dipakai template ini selalu ada.
fn own_fonts(s: Show) -> Signal<Rc<Vec<Typeface>>> {
    let now = s.now.with_untracked(|x| x.deck.look.as_ref().and_then(|l| l.look.file.clone()));
    let all = signal(Rc::new(now.into_iter().collect::<Vec<_>>()));
    spawn(async move {
        let mut got: Vec<Typeface> = get("/api/fonts").await.unwrap_or_default();
        // Yang sudah ada di daftar tetap ada, termasuk yang ditambahkan selama menunggu.
        for f in all.get_untracked().iter() {
            if got.iter().all(|x| x.face != f.face) {
                got.push(f.clone());
            }
        }
        all.set(Rc::new(got));
    });
    all
}
/// Pakai huruf dengan nama ini, dari bawaan Tilik atau dari berkas.
fn wear_font(l: &mut crate::hue::Look, name: &str, own: &[Typeface]) {
    l.file = own.iter().find(|f| Typeface::named(f.face) == name).cloned();
    l.font = l.file.as_ref().map_or_else(|| name.to_string(), |f| f.name.clone());
}
fn add_font(s: Show, all: Signal<Rc<Vec<Typeface>>>) {
    spawn(async move {
        let file = match choose("Fonts", &["ttf", "otf"]).await {
            Ok(Some(f)) => f,
            Ok(None) => return,
            Err(e) => return s.sh.failed(&Fail::new("The file picker can't be opened.", e)),
        };
        let name = file_name(&file);
        match send_file::<Typeface>(format!("/api/fonts?name={}", escape(&name)), file).await {
            Ok(f) => {
                let mut list = (*all.get_untracked()).clone();
                if list.iter().all(|x| x.face != f.face) {
                    list.push(f.clone());
                }
                let key = Typeface::named(f.face);
                s.edit("", |d| wear_font(&mut d.look.get_or_insert_with(Style::default).look, &key, &list));
                all.set(Rc::new(list));
            }
            Err(e) => s.sh.failed(&e),
        }
    });
}
fn slot(l: &crate::hue::Look, i: usize) -> &String {
    [&l.p, &l.s, &l.x, &l.bg, &l.ink][i]
}
fn slot_mut(l: &mut crate::hue::Look, i: usize) -> &mut String {
    match i {
        0 => &mut l.p,
        1 => &mut l.s,
        2 => &mut l.x,
        3 => &mut l.bg,
        _ => &mut l.ink,
    }
}

/// Letak logo di salah satu sudut.
fn corner(e: &mut El, at: (i8, i8)) {
    const EDGE: f64 = 20.0;
    e.x = if at.0 < 0 { EDGE } else { W - EDGE - e.w };
    e.y = if at.1 < 0 { EDGE } else { H - EDGE - e.h };
}
fn logo(s: Show) -> View {
    let now = computed(move || s.every.with(|l| l.iter().find(|e| e.tag == LOGO).cloned()));
    let me = element_ref();
    let choose = move |at: &ElementRef| picture_for(s, at, Rc::new(move |x: Picture| {
        s.edit("", |d| {
            // Logonya paling lebar 140 dan paling tinggi 44.
            let k = (140.0 / x.w).min(44.0 / x.h);
            let (w, h) = ((x.w * k).round().max(8.0), (x.h * k).round().max(8.0));
            let had = d.every.iter().position(|e| e.tag == LOGO);
            let mut e = had.map_or_else(|| El { t: T::Pic, tag: LOGO, fix: true, ..El::default() }, |i| d.every[i].clone());
            let at = if had.is_some() { (if e.x + e.w / 2.0 > W / 2.0 { 1 } else { -1 }, if e.y + e.h / 2.0 > H / 2.0 { 1 } else { -1 }) } else { (1, 1) };
            (e.w, e.h) = (w, h);
            wear(&mut e, &x);
            corner(&mut e, at);
            match had {
                Some(i) => d.every[i] = e,
                None => {
                    e.id = d.next();
                    d.every.push(e);
                }
            }
        });
    }));
    let edit = move |f: &dyn Fn(&mut El)| s.edit("", |d| if let Some(e) = d.every.iter_mut().find(|e| e.tag == LOGO) {
        f(e);
    });
    sec("Logo").child(dynamic(move || {
        let Some(e) = now.get() else {
            return view().items_start().child(button(Kind::Soft, "image", "Choose a logo").element_ref(&me).on_press(move || choose(&me)));
        };
        let at = (if e.x + e.w / 2.0 > W / 2.0 { 1i8 } else { -1 }, if e.y + e.h / 2.0 > H / 2.0 { 1i8 } else { -1 });
        let x = Picture { id: e.pic.unwrap_or(0), name: e.alt.clone(), w: e.pw, h: e.tall };
        let dot = |name: &'static str, to: (i8, i8)| {
            let on = at == to;
            row().w(p(34.0)).h(p(24.0)).rounded(p(5.0)).when(on, |v| v.bg(CARD)).items_end().p(p(4.0)).cursor_pointer().accessible(true).role(AccessibilityRole::Radio).label(name).tooltip(hint(name)).on_press(move || edit(&|e| corner(e, to)))
                .child(view().absolute().w(p(9.0)).h(p(6.0)).rounded(p(2.0)).bg(if on { INK } else { EDGE }).when(to.0 < 0, |v| v.left(p(5.0))).when(to.0 > 0, |v| v.right(p(5.0))).when(to.1 < 0, |v| v.top(p(5.0))).when(to.1 > 0, |v| v.bottom(p(5.0))))
        };
        view().gap(p(9.0))
            .child(row().gap(p(10.0)).child(view().rounded(p(8.0)).border(p(1.0)).border_color(LINE).p(p(4.0)).child(thumb(&x, 44.0, 30.0))).child(say(x.name.clone(), 500, 14.0, 21.0).flex_1().truncate())
                .child(small("", "Change").element_ref(&me).on_press(move || choose(&me)))
                .child(tool("Remove the logo", 28.0, icon("x", 14.0)).on_press(move || s.edit("", |d| d.every.retain(|e| e.tag != LOGO)))))
            .child(row().justify_between().child(say("Corner", 550, 14.0, 21.0)).child(row().gap(p(2.0)).p(p(3.0)).rounded(p(8.0)).bg(WASH).child(dot("Top left", (-1, -1))).child(dot("Top right", (1, -1))).child(dot("Bottom left", (-1, 1))).child(dot("Bottom right", (1, 1)))))
            .child(flag("Also on the cover", move || now.with(|e| e.as_ref().is_some_and(|e| e.cover)), move |on| edit(&|e| e.cover = on)))
    }))
}

// Dari presentasi ke template

/// Rupa yang sedang dipakai sebuah presentasi, sebagai template yang berdiri sendiri.
fn style_of(s: Show) -> Style {
    let d = s.dress.get_untracked();
    match &d.worn {
        Worn::Own(id) => s.own.with_untracked(|o| o.iter().find(|t| t.id == *id).map(|t| t.body.clone())).or_else(|| s.now.with_untracked(|f| f.deck.look.clone())).unwrap_or_default(),
        Worn::Tilik(_) => numbered(Style { look: look_of(&d.theme), kinds: (*d.kinds).clone(), ..Style::default() }),
    }
}
/// Yang tampil di semua slide ikut masuk ke template, terkunci di tempatnya.
fn locked(style: &mut Style, e: &El) {
    style.seq += 1;
    style.every.push(El { id: format!("e{}", style.seq), fix: true, kit: false, ..e.clone() });
}
pub fn from_deck(s: Show) {
    s.finish();
    let mut style = style_of(s);
    s.every.with_untracked(|l| l.iter().for_each(|e| locked(&mut style, e)));
    let name = s.now.with_untracked(|f| if f.name.is_empty() { "My template".into() } else { format!("{} template", f.name) });
    let sh = s.sh;
    work(async move {
        match post::<Value>("/api/templates", json!({ "name": name, "body": style })).await {
            Ok(v) => {
                let id = v["id"].as_i64().unwrap_or(0);
                sh.toast("Template saved.", false, Some(("Open it", Rc::new(move || sh.go(Page::Template(Some(id)))))));
                if s.home.is_live() {
                    s.own.update(|o| Rc::make_mut(o).push(Template { id, name: name.clone(), body: style }));
                }
            }
            Err(e) => sh.failed(&e),
        }
    });
}
/// Simpan satu gambar ke sebuah template, supaya tampil di semua slide yang memakainya.
pub fn stash(s: Show, e: El, me: &ElementRef) {
    let sh = s.sh;
    sh.panel_by(me, 264.0, move || {
        let e = e.clone();
        let own = s.own.get_untracked();
        let to = {
            let e = e.clone();
            move |t: Option<Template>| {
                sh.shut();
                let mut t = t.unwrap_or_else(|| Template { id: 0, name: "My template".into(), body: style_of(s) });
                locked(&mut t.body, &e);
                let e = e.clone();
                work(async move {
                    let body = json!({ "name": t.name, "body": t.body });
                    let got = if t.id > 0 { put(format!("/api/templates/{}", t.id), body).await } else { post::<Value>("/api/templates", body).await };
                    let id = match got {
                        Ok(v) => v["id"].as_i64().unwrap_or(t.id),
                        Err(e) => return sh.failed(&e),
                    };
                    sh.toast(format!("Saved to \"{}\". It shows on every slide that uses it.", t.name), false, Some(("Open it", Rc::new(move || sh.go(Page::Template(Some(id)))))));
                    if !s.home.is_live() {
                        return;
                    }
                    t.id = id;
                    batch(|| {
                        s.own.update(|o| {
                            let o = Rc::make_mut(o);
                            o.retain(|x| x.id != id);
                            o.push(t);
                        });
                        // Presentasi yang memakai template ini sudah mendapatkannya dari sana.
                        if s.dress.with_untracked(|d| d.worn == Worn::Own(id)) {
                            s.pick(vec![e.id.clone()]);
                            s.remove();
                        }
                    });
                });
            }
        };
        let new = to.clone();
        view().p(p(6.0)).child(say("Save to", 600, 12.5, 19.0).text_color(INK2).px(p(10.0)).pt(p(6.0)).pb(p(4.0)))
            .children(own.iter().map(|t| {
                let (to, t) = (to.clone(), t.clone());
                tap("palette", t.name.clone(), None, move || to(Some(t.clone())))
            }))
            .child(tap("plus", "New template", None, move || new(None)))
            .child(about("It then shows on every slide that uses the template, in the same place.").px(p(10.0)).py(p(6.0)))
    });
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_survives_being_taken_apart() {
        let f = fresh();
        assert_eq!(f.deck.slides.len(), 12);
        let mut ids: Vec<&String> = f.deck.slides.iter().flat_map(|s| s.els.iter().map(|e| &e.id)).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n);
        let s = gather(&f.deck);
        assert_eq!((s.kinds.len(), s.kinds[2].name.as_str(), s.look.font.as_str()), (12, "Chart", look_of(&Dress::tilik("nila").theme).font.as_str()));
        assert_eq!(spread("x", &s).deck, f.deck);
    }

    #[test]
    fn a_logo_sits_in_its_corner() {
        let mut e = El { w: 100.0, h: 40.0, ..El::default() };
        corner(&mut e, (1, 1));
        assert_eq!((e.x, e.y), (840.0, 480.0));
        corner(&mut e, (-1, -1));
        assert_eq!((e.x, e.y), (20.0, 20.0));
    }
}
