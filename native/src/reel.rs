//! Halaman presentasi: bilah alatnya, daftar slide, catatan, dan tampilan layar penuh.
use crate::app::{Page, Shell};
use crate::ask::old_bar;
use crate::clip;
use crate::data::{Card, Fail, get, post};
use crate::deck::{Dress, El, Sign, Slide, T, Template, W, H};
use crate::easel::easel;
use crate::format::{ago, count};
use crate::frame::guest;
use crate::live::{Line, Person, Save};
use crate::look::*;
use crate::over::{Row, groups, item, risky};
use crate::pane::pane;
use crate::picks;
use crate::quill::Wear;
use crate::saves::{Meta, history, save_form, work};
use crate::sketch::Sketch;
use crate::slides::{File, Show, Zone};
use crate::soft::*;
use crate::stage::sized;
use crate::ui::*;
use nsh_core::element::input;
use nsh_core::keymap::When;
use nsh_core::keymap::OverFocused;
use nsh_core::prelude::*;
use serde_json::Value;
use std::rc::Rc;
use std::time::Duration;

pub const LINE_BOX: AdaptiveColor = AdaptiveColor::rgb(0xcfd5da, 0x3a4147);
const SMALL: f64 = 146.0;
/// Lebar daftarnya di luar gambar slidenya.
const EDGES: f64 = 50.0;

/// Isi halaman yang dibaca dari mesin: berkasnya, kartunya, dan semua template buatan sendiri.
type Read = (File, Vec<Card>, Vec<Template>, Value);
pub async fn own_templates() -> Vec<Template> {
    if guest() {
        return Vec::new();
    }
    // Satu template yang tidak terbaca tidak boleh menghilangkan yang lain.
    let all: Vec<Value> = get("/api/templates").await.unwrap_or_default();
    all.into_iter().filter_map(|t| serde_json::from_value(t).ok()).collect()
}
fn load(sh: Shell, what: (&'static str, &'static str), read: impl Fn() -> std::pin::Pin<Box<dyn Future<Output = Result<Read, Fail>>>> + 'static, id: Option<i64>, tpl: bool) -> View {
    let got: Signal<Option<Rc<Result<Read, Fail>>>> = signal_with(None, SignalEquals::Never);
    let load = Rc::new(move || {
        got.set(None);
        let f = read();
        spawn(async move { got.set(Some(Rc::new(f.await))) });
    });
    load();
    view().flex_1().child(dynamic(move || match got.get().as_deref() {
        None => loading(),
        Some(Err(e)) if e.code == 404 => empty(what.0, what.1, "It may have been deleted, or the address is wrong."),
        Some(Err(e)) => {
            let load = load.clone();
            view().p(p(24.0)).child(problem(e, Some(Box::new(move || load()))))
        }
        Some(Ok((file, cards, own, v))) => untracked(|| show(sh, file.clone(), id, tpl, cards.clone(), own.clone(), Line::read(v))),
    }))
}
pub fn slides(sh: Shell, id: i64) -> View {
    load(sh, ("layers", "Slides not found"), move || Box::pin(async move {
        let v: Value = get(if guest() { "/api/deck".to_string() } else { format!("/api/decks/{id}") }).await?;
        let cards = serde_json::from_value(v["cards"].clone()).unwrap_or_default();
        Ok((File::read(&v), cards, own_templates().await, v))
    }), Some(id), false)
}
pub fn template(sh: Shell, id: Option<i64>) -> View {
    load(sh, ("palette", "Template not found"), move || Box::pin(async move {
        let own = own_templates().await;
        let file = match id {
            Some(id) => own.iter().find(|t| t.id == id).map(crate::maker::opened).ok_or(Fail { message: "Template not found.".into(), detail: None, code: 404 })?,
            None => crate::maker::fresh(),
        };
        Ok((file, Vec::new(), own, Value::Null))
    }), id, true)
}

pub fn show(sh: Shell, file: File, id: Option<i64>, tpl: bool, cards: Vec<Card>, own: Vec<Template>, line: Line) -> View {
    let s = Show::new(sh, file, id, tpl, cards, own, line);
    s.watch();
    s.connect();
    sh.guard.set(Some(Rc::new(move || s.unsaved())));
    cleanup(move || sh.full.set(false));
    keys(s);
    let tight = computed(crate::app::slim);
    // Setelah memakai bagian lain, Delete tidak lagi menghapus slide. Klik di sebuah tombol tidak selalu memindahkan fokus, jadi tetikusnya ikut dilihat.
    let left = move |_: &MouseEvent| s.zone.set(Zone::Other);
    let (top, low, right) = (element_ref(), element_ref(), element_ref());
    for me in [&top, &low, &right] {
        me.on_focus_in(move || s.zone.set(Zone::Other));
    }
    view().flex_1().min_h(p(0.0))
        .child(head(s).element_ref(&top).on_mouse_up(left))
        .child(dynamic(move || {
            let o = s.old.get()?;
            Some(view().px(p(18.0)).py(p(8.0)).flex_none().border_b(p(1.0)).border_b_color(LINE).child(old_bar(&o.at, "", move || s.leave_old())))
        }))
        .child(view().flex_row().flex_1().min_h(p(0.0))
            .child(dynamic(move || {
                let w = if tight.get() { SMALL * 0.6 } else { SMALL };
                untracked(|| rail(s, w.round()))
            }))
            .child(view().flex_1().min_w(p(0.0)).child(easel(s)).child(foot(s).element_ref(&low).on_mouse_up(left)))
            .child(pane(s).element_ref(&right).on_mouse_up(left)))
        .child(when(move || s.playing.get(), move || play(s)))
}

/// Tombol papan ketik yang berlaku di seluruh halaman, selama tidak ada dialog atau tulisan yang sedang diisi.
fn keys(s: Show) {
    let free = move || s.sh.dialog.with_untracked(Option::is_none) && !s.playing.get_untracked();
    let on = move |key: &'static str, how: KeyOptions, f: fn(Show)| on_key_with(key, how, move |_| if free() {
        f(s);
    });
    let always = || KeyOptions { when: When::Always, ..KeyOptions::default() };
    let calm = || KeyOptions { when: When::NotEditing, ..KeyOptions::default() };
    let hold = || KeyOptions { when: When::NotEditing, repeat: true, ..KeyOptions::default() };
    on("mod+s", always(), |s| if s.tpl { crate::maker::save(s) } else { s.save() });
    on("mod+z", calm(), |s| s.undo());
    on("mod+shift+z", calm(), |s| s.redo());
    if !apple() {
        on("mod+y", calm(), |s| s.redo());
    }
    for key in ["delete", "backspace"] {
        on(key, calm(), |s| if s.sel.with_untracked(|l| l.is_empty()) && s.zone.get_untracked() == Zone::Rail {
            drop_open(s);
        } else {
            s.remove();
        });
    }
    on("ctrl+m", calm(), |s| if s.tpl {
        crate::maker::new_kind(s);
    } else if let Some(k) = s.dress.with_untracked(|d| d.after(&s.here.with_untracked(|h| h.kind.clone())).cloned()) {
        s.new_slide(&k);
    });
    if !s.tpl {
        on("f5", always(), |s| {
            s.finish();
            s.step(-10000);
            present(s);
        });
        on("shift+f5", always(), present);
    }
    on("mod+]", hold(), |s| s.shift(true));
    on("mod+[", hold(), |s| s.shift(false));
    on("mod+shift+]", calm(), |s| s.stack(true));
    on("mod+shift+[", calm(), |s| s.stack(false));
    // Tab berpindah elemen selama kanvas yang dipakai. Di elemen terakhir Tab kembali seperti biasa, supaya tidak ada yang terjebak.
    for (key, by) in [("tab", 1), ("shift+tab", -1)] {
        let to = computed(move || if s.zone.get() == Zone::Canvas && s.typing.with(Option::is_none) { s.beside(by) } else { None });
        effect(move || if let Some(id) = to.get() {
            on_key_with(key, KeyOptions { over_focused: OverFocused::Always, ..hold() }, move |_| if free() {
                s.pick(s.whole(std::slice::from_ref(&id)));
            });
        });
    }
    // Selama mengetik, tombol yang sama diurus penyuntingnya untuk bagian yang ditandai.
    on("mod+b", calm(), |s| style(s, El::bold, Wear::Bold));
    on("mod+i", calm(), |s| style(s, El::slant, Wear::Italic));
    on("mod+u", calm(), |s| style(s, El::line, Wear::Line));
    on("mod+shift+7", calm(), |s| dots(s, Sign::Num));
    on("mod+shift+8", calm(), |s| dots(s, Sign::Dot));
    on("mod+d", calm(), |s| s.twin());
    on("mod+c", calm(), clip::copy);
    on("mod+x", calm(), |s| {
        clip::copy(s);
        s.remove();
    });
    if cfg!(target_arch = "wasm32") {
        // Di browser tombolnya dibiarkan, supaya halamannya menerima isi papan klip tanpa menanyakan izin.
        on_host_event("paste", move |v| if free() {
            clip::handed(s, v);
        });
    } else {
        on("mod+v", calm(), clip::paste);
    }
    on("mod+g", calm(), |s| s.group());
    on("mod+shift+g", calm(), |s| s.ungroup());
    on("mod+a", calm(), |s| {
        let ids = s.here.with_untracked(|h| h.els.iter().map(|e| e.id.clone()).collect());
        s.pick(ids);
    });
    on("enter", calm(), |s| if let [one] = &s.sel.get_untracked()[..] {
        s.start(one);
    });
    on("escape", calm(), |s| s.pick(Vec::new()));
    on("pagedown", hold(), |s| s.step(1));
    on("pageup", hold(), |s| s.step(-1));
    for (key, x, y) in [("left", -1.0, 0.0), ("right", 1.0, 0.0), ("up", 0.0, -1.0), ("down", 0.0, 1.0)] {
        for (key, by) in [(key.to_string(), 1.0), (format!("shift+{key}"), 10.0)] {
            on_key_with(&key, hold(), move |_| if free() {
                if s.sel.with_untracked(|l| l.is_empty()) {
                    // Tanpa yang dipilih, panah berpindah slide.
                    s.step((x + y) as isize);
                } else {
                    s.nudge(x * by, y * by);
                }
            });
        }
    }
}

/// Nyalakan atau matikan gaya semua tulisan yang dipilih.
fn style(s: Show, now: fn(&El) -> bool, make: fn(bool) -> Wear) {
    let one = crate::deck::blend(&words(s));
    s.wear("", &make(!now(&one)));
}
fn dots(s: Show, k: Sign) {
    let on = crate::deck::blend(&words(s)).sign() == Some(k);
    s.mark(|p| p.sign(if on { Sign::None } else { k }));
}
fn words(s: Show) -> Vec<El> {
    s.chosen().into_iter().filter(|e| e.t == T::Text).collect()
}

/// Tombol di bilah atas. Di jendela yang sempit tinggal ikonnya.
fn act(name: &'static str, sign: &'static str, go: impl Fn(ElementRef) + Clone + 'static) -> View {
    view().child(dynamic(move || {
        let (me, go) = (element_ref(), go.clone());
        let b = if window().width.0 < 1240.0 { tool(name, 34.0, icon(sign, 16.0)) } else { button(Kind::Bare, sign, name) };
        b.element_ref(&me).on_press(move || go(me))
    }))
}
fn rule() -> View {
    view().w(p(1.0)).h(p(20.0)).mx(p(8.0)).bg(LINE).flex_none()
}
fn head(s: Show) -> View {
    let sh = s.sh;
    let name = move || s.now.with(|f| f.name.clone());
    let side = move || row().flex_grow(1.0).flex_shrink(1.0).basis(p(0.0)).min_w(p(0.0)).gap(p(4.0));
    // Yang tidak bisa dipakai tamu: nama, template, dan berkasnya.
    let own = !guest();
    let title = side().gap(p(8.0)).child(if own { rename(name, "Untitled", (700, 17.0, 24.0), move |t| s.edit_file("", |f| f.name = t)).ml(p(-9.0)).into_element() } else { say(move || SharedString::from(name()), 700, 17.0, 24.0).truncate().flex_shrink(1.0).role(AccessibilityRole::Header).into_element() })
        .when(!s.tpl, |v| v.child(crate::share::badge(sh, "deck", s.id)))
        .when(s.tpl, |v| v.child(row().h(p(22.0)).px(p(8.0)).rounded(p(6.0)).flex_none().bg(NOTE_WASH).child(say("Template", 650, 12.0, 18.0).text_color(LINK))));
    let undo = view().child(dynamic(move || {
        let on = s.can_undo();
        tool("Undo", 34.0, icon("undo", 16.0)).opacity(if on { 1.0f32 } else { 0.35 }).on_press(move || s.undo())
    }));
    let tools = row().flex_none().gap(p(2.0))
        .when(s.tpl, |v| v.child(act("Empty spot", "panel", move |me| crate::maker::spots_menu(s, &me))))
        .child(act("Text", "text", move |_| picks::add_text(s)))
        .when(!s.tpl, |v| v.child(when(move || s.feeds(), move || act("Data", "bar", move |me| {
            if guest() {
                // Pemiliknya bisa sudah menyimpan peek baru.
                sh.load_library();
            }
            picks::data(s, &me);
        }))))
        .child(act("Shape", "group", move |me| picks::shapes(s, &me)))
        .child(act("Picture", "image", move |me| picks::pictures(s, &me)))
        .when(!s.tpl && own, |v| v.child(rule()).child(act("Template", "palette", move |me| picks::templates(s, &me))));
    let export = move || button(Kind::Main, "download", "Export").on_press(move || crate::export::dialog(s));
    let end = side().justify_end().child(crowd(s)).child(undo).child(dynamic(move || match (s.tpl, s.old.with(Option::is_some)) {
        (true, _) => vec![
            button(Kind::Soft, "play", "Try it").mx(p(4.0)).on_press(move || crate::maker::try_it(s)),
            wait(button(Kind::Main, "save", "Save template"), move || !s.busy.get()).on_press(move || crate::maker::save(s)),
        ],
        (_, true) => vec![wait(button(Kind::Main, "save", "Restore"), move || !s.busy.get()).on_press(move || s.save())],
        _ if !own => [Some(kept(s)), s.leaves().then(export)].into_iter().flatten().collect(),
        _ => vec![
            tool("More", 34.0, icon("more", 16.0)).on_press(move |e: &PressEvent| sh.menu_under(e, 34.0, 34.0, true, more(s))),
            if s.id.is_none() { wait(button(Kind::Soft, "save", "Save"), move || !s.busy.get()).mx(p(4.0)).on_press(move || s.save()) } else { kept(s) },
            export(),
        ],
    }));
    row().h(p(54.0)).flex_none().pl(p(18.0)).pr(p(16.0)).gap(p(4.0)).border_b(p(1.0)).border_b_color(LINE).child(title).child(tools).child(end)
}
/// Warna orang lain yang membuka presentasi yang sama.
const HUES: [AdaptiveColor; 6] = [AdaptiveColor::rgb(0xc2410c, 0xc2410c), AdaptiveColor::rgb(0x0f766e, 0x0f766e), AdaptiveColor::rgb(0xa21caf, 0xa21caf), AdaptiveColor::rgb(0x1d6fb8, 0x1d6fb8), AdaptiveColor::rgb(0x4d7c0f, 0x4d7c0f), AdaptiveColor::rgb(0xbe123c, 0xbe123c)];
pub fn hue_of(p: &Person) -> AdaptiveColor {
    HUES[p.hue % HUES.len()]
}
/// Tanda bulat satu orang, dengan huruf pertama namanya.
fn face(who: &Person, size: f64) -> View {
    let first = who.name().trim_start_matches("The ").chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    row().w(p(size)).h(p(size)).flex_none().justify_center().rounded(p(size / 2.0)).bg(hue_of(who)).child(say(first, 700, size * 0.5, size * 0.75).text_color(rgb(0xffffff)))
}
/// Semua orang lain yang membukanya. Menekannya membuka slide yang sedang dilihat orang itu.
fn crowd(s: Show) -> View {
    const MOST: usize = 4;
    view().child(dynamic(move || {
        let all = s.people.get();
        let more = all.len().saturating_sub(MOST);
        row().gap(p(4.0)).children(all.iter().take(MOST).map(|who| {
            let at = who.here.at.clone();
            let i = s.now.with(|f| f.deck.slides.iter().position(|x| x.id == at));
            let name = match i {
                Some(i) => format!("{}, on slide {}", who.name(), i + 1),
                None => who.name().to_string(),
            };
            face(who, 26.0).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label(name.clone()).tooltip(hint(&name)).on_press(move || if i.is_some() {
                s.go(&at);
            })
        })).when(more > 0, |v| v.child(say(format!("+{more}"), 600, 12.5, 18.75).text_color(INK2)))
    }))
}
/// Apakah semua perubahannya sudah tersimpan.
fn kept(s: Show) -> View {
    view().mx(p(6.0)).child(dynamic(move || {
        let (sign, t, ink, why) = match s.saving.get() {
            Save::Done => ("check", "Saved", INK2, "Tilik saves every change right away".to_string()),
            Save::Busy => ("refresh", "Saving", INK2, "Tilik saves every change right away".to_string()),
            Save::Bad(e) => ("alert", "Not saved", WARN, format!("{} Tilik keeps trying.", e.message)),
        };
        row().gap(p(5.0)).text_color(ink).label(t).tooltip(hint(&why)).child(icon(sign, 14.0)).when(window().width.0 >= 1240.0 || ink == WARN, |v| v.child(say(t, 500, 13.0, 19.5)))
    }))
}
fn more(s: Show) -> Vec<Row> {
    let sh = s.sh;
    let out = vec![item("layers", "Save as template", move || crate::maker::from_deck(s))];
    let Some(id) = s.id else { return out };
    let own = vec![
        item("link", "Edit together", move || sh.share("deck", id)).note(if sh.shares.with_untracked(|x| x.has("deck", id)) { "On" } else { "" }),
        item("pencil", "Name and description", move || {
            let f = s.now.get_untracked();
            let folder = s.item().map_or(f.folder, |x| x.folder_id);
            save_form(sh, "Name and description", Meta { what: "presentation", name: f.name.clone(), about: f.about.clone(), folder: Some(folder), keep: None }, move |m, _| s.describe(&m));
        }),
        item("copy", "Duplicate", move || {
            s.finish();
            let f = s.now.get_untracked();
            let mut copy = s.packed(&f);
            copy["name"] = format!("{} (copy)", f.name).into();
            copy["folder_id"] = s.item().map_or(copy["folder_id"].clone(), |x| x.folder_id.into());
            work(async move {
                match post::<Value>("/api/decks", copy).await {
                    Ok(v) => {
                        sh.load_library();
                        sh.go(Page::Slides(v["id"].as_i64().unwrap_or(0)));
                        sh.toast("Copy created.", false, None);
                    }
                    Err(e) => sh.failed(&e),
                }
            });
        }),
        item("folder", "Move to folder", move || if let Some(x) = s.item() {
            sh.move_to(&x);
        }),
        item("history", "Version history", move || history(sh, "deck", id, move |v| s.visit(&v))),
    ];
    let gone = risky("trash", "Move to trash", move || if let Some(x) = s.item() {
        sh.trash(&x, move || sh.swap(Page::Folder(None)));
    });
    groups([out, own, vec![gone]])
}

/// Gambar kecil sebuah slide. Digambar ulang hanya kalau slidenya, templatenya, atau datanya berubah.
pub fn small_slide(s: Show, slide: Memo<Option<Rc<Slide>>>, w: f64) -> View {
    let marks = computed(move || slide.with(|x| x.as_ref().map(|x| s.marks(x))));
    let every = s.every;
    row().w(p(w)).h(p((w * H / W).round())).child(canvas(move || {
        marks.with(|_| ());
        let _keep = (s.dress.get(), every.get());
        let g = slide.get().map_or_else(Sketch::default, |x| untracked(|| s.draw(&x, true, None)));
        sized(g, w / W).painter(false)
    }).w(p(w)).h(p((w * H / W).round())).pointer_events(PointerEvents::None))
}
/// Slide yang sedang dipindahkan di daftarnya: pengenalnya, dan akan ditaruh sebelum urutan keberapa.
type Carry = Option<(String, usize)>;
fn rail(s: Show, small: f64) -> View {
    let ids = computed(move || s.now.with(|f| f.deck.slides.iter().map(|x| x.id.clone()).collect::<Vec<_>>()));
    let carry: Signal<Carry> = signal(None);
    let step = if s.tpl { (small * H / W).round() + 32.0 } else { (small * H / W).round() + 10.0 };
    let list = element_ref();
    let (tall, down) = (signal(0.0f64), signal(0.0f64));
    // Slide yang terbuka selalu kelihatan di daftarnya.
    let bring = list;
    effect(move || {
        let at = s.at.get();
        untracked(|| {
            let i = ids.with(|l| l.iter().position(|x| *x == at)).unwrap_or(0) as f64;
            let (top, low) = (i * step, (i + 1.0) * step + 10.0);
            if tall.get() > 0.0 && (top < down.get() || low > down.get() + tall.get()) {
                bring.scroll_to(point(px(0.0), p((top - tall.get() / 2.0 + step / 2.0).max(0.0))), false);
            }
        });
    });
    let one = move |id: String, n: ReadSignal<usize>| {
        let mine = id.clone();
        let slide = computed(move || s.now.with(|f| f.deck.slides.iter().find(|x| x.id == mine).cloned().map(Rc::new)));
        let (a, b, c, d, e, f) = (id.clone(), id.clone(), id.clone(), id.clone(), id.clone(), id.clone());
        let on = computed(move || s.at.with(|x| *x == a));
        let line = move |at: usize| when(move || carry.with(|c| c.as_ref().is_some_and(|c| c.1 == at + n.get())), move || view().absolute().left(p(22.0)).right(p(0.0)).top(p(if at == 0 { -6.5 } else { step - 6.5 })).h(p(3.0)).rounded(p(2.0)).bg(NILA));
        let moved = Rc::new(std::cell::Cell::new(false));
        let (m1, m2) = (moved.clone(), moved);
        view().flex_row().items_start().gap(p(8.0)).h(p(step)).flex_none().pb(p(10.0)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label(move || SharedString::from(format!("Slide {}", n.get() + 1)))
            .opacity(move || if carry.with(|c| c.as_ref().is_some_and(|c| c.0 == b)) { 0.5f32 } else { 1.0 })
            .claim_touches(TouchClaim::on_start())
            .on_press(move || {
                s.go(&c);
                s.zone.set(Zone::Rail);
            })
            .on_responder_move(move |e: &ResponderEvent| {
                let by = e.gesture.delta.y.0 as f64;
                if by.abs() < 5.0 && carry.with_untracked(Option::is_none) {
                    return;
                }
                m1.set(true);
                let i = n.get_untracked() as f64;
                let to = (i + 0.5 + by / step).round().clamp(0.0, ids.with_untracked(Vec::len) as f64) as usize;
                let to = Some((d.clone(), to));
                if carry.with_untracked(|c| *c != to) {
                    carry.set(to);
                }
            })
            .on_responder_release(move |_: &ResponderEvent| {
                let was = carry.get_untracked();
                carry.set(None);
                if let Some((id, to)) = was.filter(|_| m2.replace(false)) {
                    s.move_slide(&id, to);
                }
            })
            .on_responder_terminate(move |_: &ResponderEvent| carry.set(None))
            .on_context_menu(move |ev: &ContextMenuEvent| s.sh.pop(ev.page_position.x.0 as f64, ev.page_position.y.0 as f64, false, slide_menu(s, e.clone())))
            .child(line(0)).child(line(1))
            .child(view().w(p(14.0)).items_end().gap(p(3.0)).child(say(move || SharedString::from((n.get() + 1).to_string()), 600, 12.0, 16.0).text_right().text_color(INK2)).child(there(s, f.clone())))
            .child(view().gap(p(4.0))
                .child(view().rounded(p(6.0)).overflow_hidden().child(small_slide(s, slide, small))
                    .child(view().absolute().inset(p(0.0)).rounded(p(6.0)).border(move || p(if on.get() { 2.5 } else { 1.0 })).border_color(move || if on.get() { NILA } else { LINE_BOX }).pointer_events(PointerEvents::None)))
                .when(s.tpl, |v| v.child(say(move || SharedString::from(slide.with(|x| x.as_ref().map_or(String::new(), |x| crate::maker::name_of(s, &x.kind)))), 600, 12.5, 18.0).w(p(small)).truncate())))
    };
    view().w(p(small + EDGES)).flex_none().border_r(p(1.0)).border_r_color(LINE).pt(p(8.0)).pb(p(12.0)).pl(p(10.0)).pr(p(8.0))
        .when(s.tpl, |v| v.child(say("Kinds of slide", 600, 12.5, 19.0).text_color(INK2).pl(p(22.0)).pt(p(6.0))))
        .child(vertical_scroll().element_ref(&list).flex_1().on_scroll(move |e: &ScrollEvent| down.set(e.offset.y.0 as f64)).on_layout(move |b: &Bounds<Points>| tall.set(b.size.height.0 as f64))
            .child(view().pt(p(7.0)).child(each(ids, |id| id.clone(), move |id, n| one(id.get_untracked(), n)))))
        .child({
            let me = element_ref();
            row().element_ref(&me).ml(p(22.0)).mt(p(8.0)).w(p(small)).h(p(32.0)).flex_none().gap(p(7.0)).justify_center().rounded(p(8.0)).border(p(1.0)).border_color(EDGE).bg(CARD).soft().hover(|s| s.bg(WASH)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label(if s.tpl { "New kind of slide" } else { "New slide" })
                .child(icon("plus", 14.0)).child(say(if s.tpl { "Kind" } else { "Slide" }, 600, 13.5, 20.0))
                .on_press(move || if s.tpl { crate::maker::new_kind(s) } else { picks::kinds(s, &me, true) })
        })
}
/// Hapus slide yang terbuka lewat tombol papan ketik. Bisa langsung diurungkan dari pemberitahuannya.
fn drop_open(s: Show) {
    let all = s.now.with_untracked(|f| f.deck.slides.len());
    s.drop_slide(&s.at.get_untracked());
    if s.now.with_untracked(|f| f.deck.slides.len()) < all {
        let did = s.latest();
        // Yang diurungkan hanya penghapusan ini, bukan suntingan sesudahnya.
        s.sh.toast(if s.tpl { "Kind of slide deleted." } else { "Slide deleted." }, false, Some(("Undo", Rc::new(move || if s.home.is_live() && s.latest() == did {
            s.undo();
        }))));
    }
}
/// Siapa saja yang sedang membuka slide ini.
fn there(s: Show, id: String) -> View {
    view().gap(p(2.0)).child(dynamic(move || s.people.with(|l| l.iter().filter(|who| who.here.at == id).take(4).map(|who| {
        let c = hue_of(who);
        view().w(p(10.0)).h(p(10.0)).rounded(p(5.0)).bg(c).label(format!("{} is on this slide", who.name()))
    }).collect::<Vec<_>>())))
}
fn slide_menu(s: Show, id: String) -> Vec<Row> {
    let (a, b, c, d) = (id.clone(), id.clone(), id.clone(), id);
    let i = s.now.with_untracked(|f| f.deck.slides.iter().position(|x| x.id == a)).unwrap_or(0);
    let all = s.now.with_untracked(|f| f.deck.slides.len());
    let mut out = vec![item("copy", "Duplicate", move || if s.tpl { crate::maker::copy_kind(s, &a) } else { s.copy_slide(&a) })];
    if i > 0 {
        out.push(item("arrowUp", "Move up", move || s.move_slide(&b, i - 1)));
    }
    if i + 1 < all {
        out.push(item("arrowDown", "Move down", move || s.move_slide(&c, i + 2)));
    }
    if all > 1 {
        out.extend([Row::Line, risky("trash", if s.tpl { "Delete this kind" } else { "Delete slide" }, move || s.drop_slide(&d))]);
    }
    out
}

/// Catatan pembicara, umur datanya, perbesaran, dan tombol presentasi.
fn foot(s: Show) -> View {
    let notes = view().flex_row().gap(p(14.0)).px(p(18.0)).pt(p(12.0)).child(say("Notes", 600, 12.5, 21.0).text_color(INK2))
        .child(input().multiline(true).flex_1().min_h(p(42.0)).max_h(p(105.0)).font_family(SANS).font_weight(FontWeight(450)).text_size(p(14.0)).line_height(p(21.0)).text_color(INK).placeholder("What do you want to say here?").placeholder_color(move || if dark() { INK3.dark } else { INK3.light })
            .value(move || s.here.with(|h| h.notes.clone())).on_change(move |t: &str| {
                // Isian yang diganti dari luar juga melapor, dan itu bukan ketikan.
                if s.here.with_untracked(|h| h.notes != t) {
                    s.change_slide("notes", |x| x.notes = t.into());
                }
            }));
    let tick = signal(0u32);
    set_interval(Duration::from_secs(30), move || tick.update(|n| *n += 1));
    let age = dynamic(move || {
        tick.get();
        let none = s.now.with(|f| f.deck.cards().is_empty());
        if none {
            return row();
        }
        let (busy, at, bad) = s.state();
        let line = |sign: Option<&str>, a: String, ink: AdaptiveColor, b: String| row().gap(p(6.0)).min_w(p(0.0)).text_color(ink)
            .child(match sign {
                Some(sign) => icon(sign, 15.0).into_element(),
                None => spinner(13.0).into_element(),
            })
            .child(say(a, 600, 13.0, 19.5)).child(say(b, 450, 13.0, 19.5).text_color(INK2).ml(p(4.0)).truncate());
        let since = s.read.get().map(|t| ((nsh_core::time::unix_ms() - t) / 60000.0) as i64);
        match (busy, bad) {
            (true, _) => line(None, "Reading your data".into(), INK2, at.map(|t| format!("Showing results from {}", ago(&t))).unwrap_or_default()),
            (_, Some(e)) => line(Some("alert"), "Some data could not be read".into(), WARN, e.message),
            _ => line(Some("ok"), "Latest data".into(), GOOD, since.map(|m| if m < 1 { "Read just now".into() } else if m < 60 { format!("Read {} ago", count(m, "minute")) } else { format!("Read {} ago", count(m / 60, "hour")) }).unwrap_or_default()),
        }
    });
    let bar = row().h(p(40.0)).pl(p(18.0)).pr(p(10.0)).gap(p(4.0))
        .child(row().flex_1().min_w(p(0.0)).overflow_hidden().child(age))
        .when(!s.tpl, |v| v.child(tool("Read the data again", 32.0, icon("refresh", 15.0)).on_press(move || s.tick.update(|n| *n += 1))))
        .child(crate::easel::zooms(s))
        .when(!s.tpl, |v| v.child(tool("Present full screen", 32.0, icon("expand", 15.0)).on_press(move || present(s))));
    view().flex_none().bg(PAGE).border_t(p(1.0)).border_t_color(LINE).when(!s.tpl, |v| v.child(notes)).child(bar)
}

fn present(s: Show) {
    s.finish();
    s.pick(Vec::new());
    s.sh.shut();
    s.sh.full.set(true);
    s.playing.set(true);
    crate::frame::fill(true);
}
/// Presentasi: satu slide memenuhi layar.
pub fn play(s: Show) -> View {
    let end = move || {
        s.playing.set(false);
        s.sh.full.set(false);
        crate::frame::fill(false);
    };
    let quiet = signal(true);
    let turn = Rc::new(std::cell::Cell::new(0u32));
    let stir = move || {
        // Petunjuknya hilang lagi setelah tetikusnya diam.
        quiet.set(false);
        turn.set(turn.get() + 1);
        let (t, turn) = (turn.get(), turn.clone());
        set_timeout(Duration::from_millis(1800), move || if turn.get() == t {
            quiet.set(true);
        });
    };
    let how = || KeyOptions { when: When::Always, over_focused: OverFocused::Always, repeat: true, ..KeyOptions::default() };
    for key in ["right", "down", "pagedown", "space", "enter"] {
        on_key_with(key, how(), move |_| s.step(1));
    }
    for key in ["left", "up", "pageup", "backspace"] {
        on_key_with(key, how(), move |_| s.step(-1));
    }
    on_key_with("home", how(), move |_| s.step(-10000));
    on_key_with("end", how(), move |_| s.step(s.now.with_untracked(|f| f.deck.slides.len()) as isize - 1 - s.spot() as isize));
    on_key_with("escape", how(), move |_| end());
    let k = computed(move || (window().width.0 as f64 / W).min(window().height.0 as f64 / H));
    let marks = computed(move || s.marks(&s.here.get()));
    let mouse = std::cell::Cell::new(None::<(f32, f32)>);
    let spot = computed(move || s.at.with(|at| s.now.with(|f| (f.deck.slides.iter().position(|x| x.id == *at).unwrap_or(0) + 1, f.deck.slides.len()))));
    let pill = move || row().absolute().right(p(18.0)).bottom(p(18.0)).h(p(38.0)).px(p(6.0)).gap(p(4.0)).rounded(p(10.0)).bg(rgba(0x17191ce6)).fade(120.0)
        .child(turner("chevLeft", "Previous slide", move || s.step(-1)))
        .child(say(move || SharedString::from(format!("{} / {}", spot.get().0, spot.get().1)), 600, 13.0, 19.5).text_color(rgb(0xffffff)).min_w(p(44.0)).text_center())
        .child(turner("chevRight", "Next slide", move || s.step(1)))
        .child(turner("x", "End presentation", end));
    view().absolute().left(p(0.0)).top(p(0.0)).size_full().items_center().justify_center().bg(rgb(0x000000)).cursor(move || if quiet.get() { Cursor::None } else { Cursor::Default }).z_index(20)
        .on_mouse_move(move |e: &MouseEvent| {
            let now = (e.page_position.x.0, e.page_position.y.0);
            // Browser mengirim satu gerakan begitu layarnya berganti, walau tetikusnya diam. Yang pertama hanya dicatat.
            if mouse.replace(Some(now)).is_some_and(|m| m != now) {
                stir();
            }
        })
        .on_press(move || s.step(1))
        .child(canvas(move || {
            marks.with(|_| ());
            let (_keep, here) = ((s.dress.get(), s.every.get()), s.here.get());
            sized(untracked(|| s.draw(&here, false, None)), k.get()).painter(false)
        }).w(move || p(W * k.get())).h(move || p(H * k.get())).pointer_events(PointerEvents::None))
        .child(when(move || !quiet.get(), pill))
}
fn turner(sign: &str, name: &'static str, go: impl Fn() + 'static) -> View {
    row().w(p(28.0)).h(p(28.0)).justify_center().rounded(p(7.0)).text_color(rgb(0xffffff)).cursor_pointer().soft().hover(|s| s.bg(rgba(0xffffff2e))).accessible(true).role(AccessibilityRole::Button).label(name).child(icon(sign, 16.0)).on_press(go)
}

/// Gambar kecil sebuah template atau jenis slide, tanpa data.
pub fn sample(d: &Rc<Dress>, s: Slide, w: f64) -> View {
    let (d, h) = (d.clone(), (w * H / W).round());
    row().w(p(w)).h(p(h)).rounded(p(6.0)).overflow_hidden().flex_none()
        .child(canvas(move || sized(crate::stage::sample(&d, &s, true), w / W).painter(false)).w(p(w)).h(p(h)).pointer_events(PointerEvents::None))
        .child(view().absolute().inset(p(0.0)).rounded(p(6.0)).border(p(1.0)).border_color(LINE_BOX).pointer_events(PointerEvents::None))
}
