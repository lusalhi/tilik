//! Kanvas slide: menggambar, memilih, menggeser, mengubah ukuran, dan mengetik langsung di tempatnya.
use crate::clip;
use crate::data::dropped;
use crate::deck::{Dress, El, Flair, GRIPS, Grip, H, Rect, Run, T, W, slide_to, stretch, told};
use crate::hue::solid;
use crate::look::*;
use crate::over::{Row, choice, item, risky};
use crate::picks;
use crate::quill::code;
use crate::sketch::Sketch;
use crate::slides::{Show, Zone, stroke};
use crate::soft::*;
use crate::stage::{Lines, draw_sign, lay, sized};
use crate::ui::*;
use nsh_base::rich_editor::view::{PartStyles, RichEditorChange, RichEditorSelection, RichEditorStyles, rich_editor};
use nsh_base::text_view::PartStyle;
use nsh_core::prelude::*;
use nsh_core::element::StyleRefinement;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const BACK: AdaptiveColor = AdaptiveColor::rgb(0xeceff1, 0x101214);
const GUIDE: AdaptiveColor = AdaptiveColor::rgb(0xcb4621, 0xcb4621);
const PICK: AdaptiveColor = AdaptiveColor::rgb(0x4355c9, 0x4355c9);
const HALO: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0xffffff);
/// Ruang kosong di sekeliling slide.
const AIR: (f64, f64) = (40.0, 28.0);
const ZOOMS: [f64; 7] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

/// Perbesaran yang sedang berlaku.
pub fn scale(s: Show) -> f64 {
    let (z, (w, h)) = (s.zoom.get(), s.area.get());
    if z > 0.0 { z } else { ((w - AIR.0 * 2.0) / W).min((h - AIR.1 * 2.0) / H).clamp(0.1, 3.0) }
}
pub fn zooms(s: Show) -> View {
    let k = move || format!("{}%", (scale(s) * 100.0).round());
    let me = element_ref();
    row().element_ref(&me).h(p(32.0)).px(p(8.0)).gap(p(5.0)).rounded(p(8.0)).text_color(INK2).cursor_pointer().soft().hover(|s| s.bg(WASH).text_color(INK)).focusable(true).accessible(true).role(AccessibilityRole::Button).label("Zoom").tooltip(hint("Zoom"))
        .child(icon("zoom", 15.0)).child(say(move || SharedString::from(k()), 500, 13.0, 19.5).min_w(p(34.0)))
        .on_press(move || {
            let now = s.zoom.get_untracked();
            let mut rows = vec![choice("Fit", now == 0.0, move || s.zoom.set(0.0)), Row::Line];
            rows.extend(ZOOMS.map(|z| choice(format!("{}%", z * 100.0), now == z, move || s.zoom.set(z))));
            s.sh.menu_by(&me, rows);
        })
}

/// Yang sedang dilakukan tetikus di atas kanvas.
#[derive(Clone)]
enum Hold {
    /// Menggeser yang dipilih: kotak semula, letak semula tiap elemen, dan elemen lain untuk disejajarkan.
    Move { tag: String, frame: Rect, from: Vec<(String, f64, f64)>, others: Vec<Rect>, moved: bool, on: bool, again: bool },
    Size { tag: String, id: String, grip: Grip, was: Rect, others: Vec<Rect>, keep: bool },
    /// Menandai banyak elemen sekaligus dengan menarik kotak di tempat kosong.
    Net { x: f64, y: f64 },
}
struct Drag {
    show: Show,
    scale: Memo<f64>,
    net: Signal<Option<Rect>>,
    hold: RefCell<Option<Hold>>,
    pending: Cell<Option<ResponderEvent>>,
}

impl Drag {
    fn drag(self: &Rc<Self>, e: ResponderEvent) {
        // Tetap dianggap bergeser meski penunjuk kembali ke asal sebelum bingkai berikutnya.
        if let Some(Hold::Move { moved, .. }) = self.hold.borrow_mut().as_mut() {
            let delta = e.gesture.delta;
            if !*moved && delta.x.0.abs() < 3.0 && delta.y.0.abs() < 3.0 {
                return;
            }
            *moved = true;
        }
        if !cfg!(windows) {
            return self.apply(e);
        }
        // Delta dihitung sejak awal tarikan, jadi cukup pakai posisi terakhir.
        if self.pending.replace(Some(e)).is_none() {
            let drag = self.clone();
            request_animation_frame(move |_| drag.flush());
        }
    }

    fn flush(&self) {
        if let Some(e) = self.pending.take() {
            self.apply(e);
        }
    }

    fn finish(&self) -> Option<Hold> {
        self.flush();
        self.show.guides.set(Rc::default());
        self.hold.borrow_mut().take()
    }

    fn apply(&self, e: ResponderEvent) {
        let s = self.show;
        let k = self.scale.get_untracked();
        let mut by = (e.gesture.delta.x.0 as f64 / k, e.gesture.delta.y.0 as f64 / k);
        let free = e.modifiers.alt || e.modifiers.ctrl;
        match self.hold.borrow_mut().as_mut() {
            Some(Hold::Move { tag, frame, from, others, .. }) => {
                if e.modifiers.shift {
                    // Shift: hanya mendatar atau tegak.
                    if by.0.abs() > by.1.abs() { by.1 = 0.0 } else { by.0 = 0.0 }
                }
                let (to, guides) = slide_to(*frame, by, others, free);
                let (dx, dy) = (to.0 - frame.0, to.1 - frame.1);
                s.guides.set(Rc::new(guides));
                let ids: Vec<String> = from.iter().map(|f| f.0.clone()).collect();
                s.change(tag, &ids, |e| if let Some(f) = from.iter().find(|f| f.0 == e.id) {
                    (e.x, e.y) = (f.1 + dx, f.2 + dy);
                });
            }
            Some(Hold::Net { x, y }) => {
                let (x2, y2) = (*x + by.0, *y + by.1);
                self.net.set(Some((x.min(x2), y.min(y2), by.0.abs(), by.1.abs())));
            }
            Some(Hold::Size { tag, id, grip, was, others, keep }) => {
                // Shift membalik: gambar jadi bebas, yang lain jadi terjaga perbandingannya.
                let (r, guides) = stretch(*was, *grip, by, *keep != e.modifiers.shift, others, e.modifiers.alt || e.modifiers.ctrl);
                s.guides.set(Rc::new(guides));
                s.change(tag, std::slice::from_ref(id), |e| (e.x, e.y, e.w, e.h) = r);
            }
            None => {}
        }
    }
}

fn rect(e: &El) -> Rect {
    (e.x, e.y, e.w, e.h)
}
fn others(s: Show, but: &[String]) -> Vec<Rect> {
    let (dress, here, every) = (s.dress.get_untracked(), s.here.get_untracked(), s.every.get_untracked());
    here.els.iter().chain(every.iter()).filter(|e| !but.contains(&e.id)).chain(dress.fixed(&here)).map(rect).collect()
}
/// Letak kursor di sebuah tulisan yang ditunjuk, dalam satuan UTF-16.
fn caret_at(l: &Lines, text: &str, x: f64, y: f64) -> u32 {
    text[..l.caret(x, y)].encode_utf16().count() as u32
}

pub fn easel(s: Show) -> View {
    let net: Signal<Option<Rect>> = signal(None);
    let over: Signal<Option<String>> = signal(None);
    let drop = signal(false);
    let k = computed(move || scale(s));
    let hold = Rc::new(Drag {
        show: s, scale: k, net, hold: RefCell::default(), pending: Cell::default(),
    });
    // Besar bidang yang digulir, dan letak slidenya di situ.
    let room = computed(move || {
        let ((w, h), k) = (s.area.get(), k.get());
        ((W * k + AIR.0 * 2.0).max(w), (H * k + AIR.1 * 2.0).max(h))
    });
    let spot = computed(move || {
        let ((w, h), k) = (room.get(), k.get());
        (((w - W * k) / 2.0).round(), ((h - H * k) / 2.0).round())
    });
    // Letak di layar menjadi letak di slide.
    let to = move |x: f64, y: f64| {
        let ((ox, oy), k) = (spot.get_untracked(), k.get_untracked());
        ((x - ox) / k, (y - oy) / k)
    };

    let marks = computed(move || s.marks(&s.here.get()));
    let paper = canvas(move || {
        marks.with(|_| ());
        let (_keep, here, hide) = ((s.dress.get(), s.every.get()), s.here.get(), s.typing.with(|t| t.as_ref().map(|t| t.id.clone())));
        sized(untracked(|| s.draw(&here, true, hide.as_deref())), k.get()).painter(false)
    }).w(move || p(W * k.get())).h(move || p(H * k.get())).pointer_events(PointerEvents::None);
    let sheet = view().absolute().left(move || p(spot.get().0)).top(move || p(spot.get().1)).pointer_events(PointerEvents::None)
        .shadow(vec![shadow(1.0, 3.0, 0.0, 0x17191c1f), shadow(12.0, 32.0, 0.0, 0x17191c1a)]).child(paper);

    let (h1, h2, h3, h4) = (hold.clone(), hold.clone(), hold.clone(), hold.clone());
    let last: Cell<Option<(String, f64)>> = Cell::new(None);
    let field = element_ref();
    let press = view().element_ref(&field).absolute().inset(p(0.0)).claim_touches(TouchClaim::on_start()).keep_touches(true)
        .focusable(true).accessible(true).label("Slide").on_focus(move || s.zone.set(Zone::Canvas)).on_blur(move || s.zone.set(Zone::Other))
        .cursor(move || match over.get() {
            Some(id) if s.sel.with(|l| **l == [id.clone()]) && s.find(&id).is_some_and(|x| x.1.t == T::Text) => Cursor::Text,
            Some(_) => Cursor::Move,
            None => Cursor::Default,
        })
        .on_mouse_move(move |e: &MouseEvent| {
            let (x, y) = to(e.position.x.0 as f64, e.position.y.0 as f64);
            let now = s.hit(x, y).map(|h| h.1.id);
            if over.with_untracked(|o| *o != now) {
                over.set(now);
            }
        })
        .on_mouse_leave(move |_: &MouseEvent| over.set(None))
        .on_responder_grant(move |e: &ResponderEvent| {
            let (x, y) = to(e.location.x.0 as f64, e.location.y.0 as f64);
            s.sh.shut();
            s.finish();
            s.zone.set(Zone::Canvas);
            let Some((_, el)) = s.hit(x, y) else {
                if !e.modifiers.shift {
                    s.pick(Vec::new());
                }
                *h1.hold.borrow_mut() = Some(Hold::Net { x, y });
                return;
            };
            let was = s.sel.get_untracked();
            let on = was.contains(&el.id);
            let mut all = s.whole(std::slice::from_ref(&el.id));
            if !was.is_empty() && was.len() < all.len() && was.iter().all(|i| all.contains(i)) {
                // Yang dipilih sudah satu anggota kelompok ini, jadi yang lain juga dipilih satu per satu.
                all = vec![el.id.clone()];
            }
            if e.modifiers.shift {
                let mut left: Vec<String> = was.iter().filter(|i| !all.contains(i)).cloned().collect();
                if !on {
                    left.extend(all);
                }
                s.pick(left);
            } else if !on {
                s.pick(all);
            }
            let ids = s.sel.get_untracked();
            let Some(frame) = untracked(|| s.frame()) else { return };
            let from = ids.iter().filter_map(|id| s.find(id).map(|(_, e)| (id.clone(), e.x, e.y))).collect();
            // Klik kedua di tulisan yang sudah dipilih berarti ingin mengetik.
            *h1.hold.borrow_mut() = Some(Hold::Move { tag: stroke(), frame, from, others: others(s, &ids), moved: false, on, again: on && was.len() == 1 && !e.modifiers.shift });
        })
        .on_responder_move(move |e: &ResponderEvent| h2.drag(*e))
        .on_responder_release(move |e: &ResponderEvent| {
            let done = h3.finish();
            match done {
                Some(Hold::Net { .. }) => {
                    let Some(r) = net.get_untracked() else { return };
                    net.set(None);
                    if r.2 > 3.0 || r.3 > 3.0 {
                        // Yang tampil di semua slide tidak ikut, supaya menghapus atau menggesernya tidak mengubah slide lain. Itu dipilih dengan klik.
                        let hit = |e: &&El| e.x < r.0 + r.2 && e.x + e.w > r.0 && e.y < r.1 + r.3 && e.y + e.h > r.1;
                        let ids = s.here.with_untracked(|h| h.els.iter().filter(hit).map(|e| e.id.clone()).collect::<Vec<_>>());
                        s.pick(s.whole(&ids));
                    }
                }
                Some(Hold::Move { moved: false, on, again, from, .. }) if !e.modifiers.shift => {
                    let (x, y) = to(e.location.x.0 as f64, e.location.y.0 as f64);
                    let Some((_, el)) = s.hit(x, y).filter(|h| from.iter().any(|f| f.0 == h.1.id)) else { return };
                    let twice = last.replace(Some((el.id.clone(), e.timestamp))).is_some_and(|l| l.0 == el.id && e.timestamp - l.1 < 450.0);
                    let page = (e.page.x.0 as f64, e.page.y.0 as f64);
                    if el.t == T::Hole || el.num && el.ph {
                        if from.len() > 1 {
                            s.pick(vec![el.id.clone()]);
                        }
                        return if s.tpl || !untracked(|| s.fills(&el)) { } else { picks::fill(s, &el, page) };
                    }
                    if el.t == T::Text && (again || twice || el.ph) {
                        return write(s, &el, x - el.x, y - el.y, page);
                    }
                    if on && from.len() > 1 {
                        // Klik di antara banyak yang dipilih menyisakan kelompoknya, lalu klik berikutnya elemennya saja.
                        let all = s.whole(std::slice::from_ref(&el.id));
                        s.pick(if all.len() == from.len() { vec![el.id] } else { all });
                    }
                }
                _ => {}
            }
        })
        .on_responder_terminate(move |_: &ResponderEvent| {
            h4.finish();
            net.set(None);
        })
        .on_context_menu(move |e: &ContextMenuEvent| {
            let (x, y) = to(e.position.x.0 as f64, e.position.y.0 as f64);
            s.finish();
            match s.hit(x, y) {
                Some((_, el)) if !s.sel.with_untracked(|l| l.contains(&el.id)) => s.pick(s.whole(&[el.id])),
                Some(_) => {}
                None => s.pick(Vec::new()),
            }
            s.sh.pop(e.page_position.x.0 as f64, e.page_position.y.0 as f64, false, menu(s));
        });

    // Kotak sebuah elemen di layar.
    let place = move |r: Rect| {
        let ((ox, oy), k) = (spot.get(), k.get());
        (ox + r.0 * k, oy + r.1 * k, r.2 * k, r.3 * k)
    };
    let boxed = move |r: Rect, wide: f64| {
        let r = place(r);
        view().absolute().left(p(r.0)).top(p(r.1)).w(p(r.2)).h(p(r.3)).pointer_events(PointerEvents::None)
            .child(view().absolute().inset(p(-1.5)).border(p(1.5)).border_color(HALO))
            .child(view().absolute().inset(p(0.0)).border(p(wide)).border_color(PICK))
            .when(wide > 1.6, |v| v.child(view().absolute().inset(p(wide)).border(p(1.0)).border_color(HALO)))
    };
    let picked = dynamic(move || {
        let (ids, here, every) = (s.sel.get(), s.here.get(), s.every.get());
        let typing = s.typing.with(|t| t.as_ref().map(|t| t.id.clone()));
        let hover = over.get().filter(|o| !ids.contains(o) && typing.is_none());
        let all: Vec<&El> = here.els.iter().chain(every.iter()).collect();
        let mut out: Vec<View> = all.iter().filter(|e| ids.contains(&e.id) && typing.as_ref() != Some(&e.id)).map(|e| boxed(rect(e), 2.0)).collect();
        out.extend(all.iter().find(|e| Some(&e.id) == hover.as_ref()).map(|e| boxed(rect(e), 1.0).opacity(0.75)));
        out.extend(s.guides.get().iter().map(|(tall, at)| {
            let r = place(if *tall { (*at, 0.0, 0.0, H) } else { (0.0, *at, W, 0.0) });
            let line = view().absolute().bg(GUIDE).pointer_events(PointerEvents::None);
            if *tall { line.left(p(r.0 - 0.5)).top(p(r.1)).w(p(1.0)).h(p(r.3)) } else { line.left(p(r.0)).top(p(r.1 - 0.5)).w(p(r.2)).h(p(1.0)) }
        }));
        out.extend(net.get().map(|r| {
            let r = place(r);
            view().absolute().left(p(r.0)).top(p(r.1)).w(p(r.2)).h(p(r.3)).border(p(1.0)).border_color(PICK).bg(fade(PICK, 0.1, 0.1)).pointer_events(PointerEvents::None)
        }));
        out
    });
    // Yang sedang dipilih atau diketik orang lain di slide ini.
    let others = dynamic(move || {
        let (all, here, every) = (s.people.get(), s.here.get(), s.every.get());
        let at = s.at.get();
        all.iter().filter(|who| who.here.at == at).flat_map(|who| {
            let c = crate::reel::hue_of(who);
            let mine: Vec<&El> = here.els.iter().chain(every.iter()).filter(|e| who.here.sel.contains(&e.id)).collect();
            mine.into_iter().enumerate().map(move |(i, e)| {
                let r = place(rect(e));
                let writes = who.here.typing.as_ref() == Some(&e.id);
                let name = if writes { format!("{} is writing", who.name()) } else { who.name().to_string() };
                view().absolute().left(p(r.0)).top(p(r.1)).w(p(r.2)).h(p(r.3)).pointer_events(PointerEvents::None)
                    .child(view().absolute().inset(p(-2.0)).border(p(2.0)).border_color(c))
                    .when(i == 0, |v| v.child(row().absolute().left(p(-2.0)).top(p(-20.0)).h(p(18.0)).px(p(6.0)).rounded(p(4.0)).bg(c).child(say(name, 600, 11.5, 16.0).text_color(HALO).whitespace_nowrap())))
            }).collect::<Vec<_>>()
        }).collect::<Vec<_>>()
    });
    let grips = when(move || s.typing.with(Option::is_none) && s.one().is_some(), {
        let hold = hold.clone();
        move || view().absolute().inset(p(0.0)).pointer_events(PointerEvents::BoxNone).children(GRIPS.map(|g| grip(s, g, hold.clone(), k, spot)))
    });
    let write = dynamic(move || {
        let id = s.typing.with(|t| t.as_ref().map(|t| t.id.clone()))?;
        Some(untracked(|| writer(s, id, k, spot)))
    });
    view().flex_1().min_h(p(0.0)).bg(BACK).on_layout(move |b: &Bounds<Points>| {
        let now = (b.size.width.0 as f64, b.size.height.0 as f64);
        if s.area.get_untracked() != now {
            s.area.set(now);
        }
    })
        .on_file_drag_enter(move || drop.set(true)).on_file_drag_leave(move || drop.set(false))
        .on_file_drop(move |e: &FileDropEvent| {
            drop.set(false);
            let Some(f) = dropped(e) else { return };
            let (field, at) = (field.clone(), e.page_position);
            s.home.run(|| spawn(async move {
                // Gambarnya ditaruh di titik jatuhnya, atau di tengah kalau titiknya tidak diketahui.
                let at = match at {
                    Some(at) => field.measure().await.map(|m| to((at.x.0 - m.page.x.0) as f64, (at.y.0 - m.page.y.0) as f64)),
                    None => None,
                };
                picks::take(s, f, at);
            }));
        })
        .child(vertical_scroll().flex_1().child(scroll().horizontal().child(view().w(move || p(room.get().0)).h(move || p(room.get().1)).overflow_hidden()
            .child(sheet).child(press).child(others).child(picked).child(grips).child(write))))
        .child(when(move || drop.get(), || view().absolute().inset(p(12.0)).items_center().justify_center().gap(p(10.0)).rounded(p(16.0)).border(p(2.0)).border_dashed().border_color(FOCUS).bg(fade(PAGE, 0.9, 0.9)).text_color(LINK).pointer_events(PointerEvents::None)
            .child(icon("image", 28.0)).child(say("Drop the picture here", 650, 17.0, 25.5))))
}

/// Mulai mengetik di titik yang diklik, atau atur angkanya kalau yang diklik angka yang mengikuti data.
fn write(s: Show, el: &El, x: f64, y: f64, page: (f64, f64)) {
    let (dress, picked) = (s.dress.get_untracked(), s.here.get_untracked().picked.clone());
    let said = untracked(|| told(&el.runs, |l| s.tell(l, &picked)));
    let lines = lay(el, &said, &dress.theme);
    let line = lines.face.size * lines.face.line;
    // Yang tidak bisa memilih angka lain menekan angkanya sama dengan menekan tulisannya.
    if !el.ph && untracked(|| s.feeds()) && let Some(n) = number_at(el, &lines, line, x, y) {
        return picks::number(s, &el.id, n, page);
    }
    let caret = if el.ph { 0 } else { caret_at(&lines, &said.s, x, y) };
    s.caret.set(Some((el.id.clone(), caret)));
    s.start(&el.id);
}
/// Urutan bagian tulisan yang berupa angka di titik ini.
fn number_at(el: &El, l: &Lines, line: f64, x: f64, y: f64) -> Option<usize> {
    let i = (y / line).floor().max(0.0) as usize;
    let nth = l.rows.get(i)?.marks.iter().find(|m| x >= m.0 - 2.0 && x <= m.1 + 2.0)?.2;
    el.runs.iter().enumerate().filter(|(_, r)| matches!(r, Run::Live { .. })).nth(nth).map(|(i, _)| i)
}

fn menu(s: Show) -> Vec<Row> {
    let mut out = Vec::new();
    let one = s.sel.with_untracked(|l| if let [id] = &l[..] { s.find(id) } else { None });
    if s.sel.with_untracked(|l| l.is_empty()) {
        out.push(item("clipboard", "Paste", move || clip::paste(s)));
        out.push(item("text", "Add text", move || picks::add_text(s)));
        if !s.tpl {
            out.push(item("copy", "Duplicate slide", move || s.copy_slide(&s.at.get_untracked())));
        }
        return out;
    }
    if let Some((_, e)) = one.filter(|x| x.1.t == T::Text) {
        out.extend([item("pencil", "Edit text", move || s.start(&e.id)), Row::Line]);
    }
    out.extend([
        item("copy", "Copy", move || clip::copy(s)),
        item("scissors", "Cut", move || {
            clip::copy(s);
            s.remove();
        }),
        item("clipboard", "Paste", move || clip::paste(s)),
        item("copyPlus", "Duplicate", move || s.twin()),
        Row::Line,
    ]);
    let (tie, tied) = untracked(|| s.ties());
    if tie {
        out.push(item("group", "Group", move || s.group()));
    }
    if tied {
        out.push(item("ungroup", "Ungroup", move || s.ungroup()));
    }
    if tie || tied {
        out.push(Row::Line);
    }
    out.extend([
        item("front", "Bring to front", move || s.stack(true)),
        item("arrowUp", "Bring forward", move || s.shift(true)),
        item("arrowDown", "Send backward", move || s.shift(false)),
        item("back", "Send to back", move || s.stack(false)),
        Row::Line,
        risky("trash", "Delete", move || s.remove()),
    ]);
    out
}

/// Pegangan untuk mengubah ukuran elemen yang dipilih.
fn grip(s: Show, g: Grip, hold: Rc<Drag>, k: Memo<f64>, spot: Memo<(f64, f64)>) -> View {
    let el = computed(move || s.one().and_then(|id| s.find_now(&id)));
    // Tinggi tulisan mengikuti isinya, dan garis hanya punya panjang.
    let on = move || el.with(|e| e.as_ref().is_some_and(|(_, e)| {
        let flat = e.t == T::Text && e.hint.is_empty() || e.t == T::Box && e.form == "line";
        let small = |v: f64, axis: i8| axis != 0 || v * k.get() > 34.0;
        (!flat || g.1 == 0) && (small(e.w, g.0) && small(e.h, g.1) || g.0 != 0 && g.1 != 0 || flat)
    }));
    let at = move || el.with(|e| e.as_ref().map(|(_, e)| {
        let (o, k) = (spot.get(), k.get());
        (o.0 + (e.x + e.w * (g.0 as f64 + 1.0) / 2.0) * k, o.1 + (e.y + e.h * (g.1 as f64 + 1.0) / 2.0) * k)
    })).unwrap_or_default();
    let (h1, h2, h3) = (hold.clone(), hold.clone(), hold.clone());
    // Bidang tangkapnya lebih besar daripada kotak kecilnya.
    view().absolute().w(p(19.0)).h(p(19.0)).left(move || p(at().0 - 9.5)).top(move || p(at().1 - 9.5)).items_center().justify_center()
        .opacity(move || if on() { 1.0f32 } else { 0.0 }).pointer_events(move || if on() { PointerEvents::Auto } else { PointerEvents::None })
        .cursor(match g {
            (-1, -1) | (1, 1) => Cursor::NwseResize,
            (1, -1) | (-1, 1) => Cursor::NeswResize,
            (_, 0) => Cursor::EwResize,
            _ => Cursor::NsResize,
        })
        .claim_touches(TouchClaim::on_start()).keep_touches(true)
        .on_responder_grant(move |_: &ResponderEvent| if let Some((_, e)) = el.get_untracked() {
            s.sh.shut();
            *h1.hold.borrow_mut() = Some(Hold::Size { tag: stroke(), others: others(s, std::slice::from_ref(&e.id)), grip: g, was: rect(&e), keep: matches!(e.t, T::Pic | T::Art), id: e.id });
        })
        .on_responder_move(move |e: &ResponderEvent| h2.drag(*e))
        .on_responder_release(move |_: &ResponderEvent| { h3.finish(); })
        .on_responder_terminate(move |_: &ResponderEvent| { hold.finish(); })
        .child(view().w(p(14.0)).h(p(14.0)).rounded(p(4.5)).bg(HALO).items_center().justify_center().child(view().w(p(11.0)).h(p(11.0)).rounded(p(3.0)).border(p(2.0)).border_color(PICK).bg(HALO)))
}

/// Penyunting tepat di atas tulisannya, dengan huruf, warna, dan poin yang sama. Poinnya digambar sendiri supaya sama dengan di slidenya.
fn writer(s: Show, id: String, k: Memo<f64>, spot: Memo<(f64, f64)>) -> View {
    let Some(quill) = s.typing.with_untracked(|t| t.as_ref().map(|t| t.quill.clone())) else { return view() };
    let el = computed(move || s.find_now(&id).map(|x| x.1).unwrap_or_default());
    // Yang diketik belum masuk ke elemennya, jadi tandanya juga diambil dari yang sedang diketik.
    let lines = computed(move || el.with(|e| s.typed.with(|t| lay(&El { li: t.1.clone(), ..e.clone() }, &t.0, &s.dress.get().theme))));
    let at = move || el.with(rect);
    // Warna sebenarnya dari sebuah nama warna, di atas alasnya.
    let ink = computed(move || {
        let (here, every, dress) = (s.here.get(), s.every.get(), s.dress.get());
        let below = el.with(|e| crate::deck::layers(&dress, &every, &here).iter().find(|l| l.el.id == e.id).map_or("bg".to_string(), |l| l.below.to_string()));
        Inks { dress, below, own: el.with(|e| e.c.clone()) }
    });
    let looks = move || {
        let (k, ink) = (k.get(), ink.get());
        let part = |f: &dyn Fn(StyleRefinement) -> StyleRefinement| PartStyle(f(StyleRefinement::default()).into());
        lines.with(|l| el.with(|e| {
            let face = &l.face;
            let mut out = RichEditorStyles::default();
            let main = solid(ink.of(""));
            out.root = Some(part(&|x| x.p(p(0.0)).text_color(main)));
            out.content = Some(part(&|x| x.p(p(0.0)).gap(p(0.0))));
            out.caret = Some(part(&|x| x.bg(main)));
            out.selection = Some(part(&|x| x.bg(fade(PICK, 0.28, 0.28))));
            out.placeholder = Some(part(&|x| x.text_color(fade(main, 0.6, 0.6))));
            let par = |pad: f64| {
                let x = StyleRefinement::default().m(p(0.0)).p(p(0.0)).pl(p(pad * k)).font_family(SharedString::from(face.family.clone())).font_weight(FontWeight(face.weight))
                    .text_size(p(face.size * k)).line_height(p(face.size * face.line * k)).text_color(main);
                match e.a.as_str() {
                    "mid" => x.text_center(),
                    "end" => x.text_right(),
                    _ => x,
                }.into()
            };
            let mut nodes = std::collections::BTreeMap::from([("paragraph".to_string(), par(0.0))]);
            let mut marks = std::collections::BTreeMap::new();
            s.typed.with(|t| {
                for (p, pad) in t.1.iter().zip(&l.pads) {
                    nodes.insert(format!("paragraph[li={}]", code(*p)), par(*pad));
                }
                for (_, _, look) in t.0.looks.iter().filter(|x| !x.2.c.is_empty()) {
                    marks.insert(format!("ink[c={}]", look.c), StyleRefinement::default().text_color(solid(ink.of(&look.c))).into());
                }
            });
            for on in [true, false] {
                let bold = face.with(&Flair { b: Some(on), ..Flair::default() }, e.f).weight;
                marks.insert(format!("bold[on={on}]"), StyleRefinement::default().font_weight(FontWeight(bold)).into());
            }
            marks.insert("italic".into(), StyleRefinement::default().italic().into());
            marks.insert("line".into(), StyleRefinement::default().underline().into());
            (out.nodes, out.marks) = (Some(PartStyles(nodes)), Some(PartStyles(marks)));
            out
        }))
    };
    crate::quill::listen(move |what| if what == "save" {
        if s.tpl { crate::maker::save(s) } else { s.save() }
    } else {
        s.finish();
        s.zone.set(Zone::Canvas);
    });
    let tall = move || lines.with(|l| l.tall.max(l.face.size * l.face.line));
    // Tanda poinnya boleh keluar dari kotaknya, misalnya di tulisan yang rata tengah.
    const OUT: f64 = 200.0;
    let signs = canvas(move || {
        let (mut g, ink, k) = (Sketch::default(), ink.get(), k.get());
        lines.with(|l| if l.rows.iter().any(|r| r.sign.is_some()) {
            g.ops.push(crate::sketch::Op::Grow { x: OUT * k, y: 0.0, by: k });
            l.rows.iter().for_each(|r| draw_sign(&mut g, r, &l.face, el.with(|e| e.f), |c| solid(ink.of(c))));
            g.ops.push(crate::sketch::Op::Back);
        });
        g.painter(false)
    });
    view().absolute().left(move || p(spot.get().0 + at().0 * k.get())).top(move || p(spot.get().1 + at().1 * k.get())).w(move || p(at().2 * k.get())).h(move || p(tall() * k.get()))
        .child(view().absolute().inset(p(-5.0)).rounded(p(3.0)).border(p(1.5)).border_color(PICK).pointer_events(PointerEvents::None))
        .child(signs.absolute().left(move || p(-OUT * k.get())).top(p(0.0)).w(move || p((at().2 + OUT) * k.get())).h(move || p(tall() * k.get())).pointer_events(PointerEvents::None))
        .child(rich_editor().editor(quill.pad.clone()).auto_focus(true).accessibility_label("Text on the slide").w_full()
            // Dilebihkan sedikit, supaya pembulatan tingginya tidak memunculkan batang gulir.
            .h(move || p(tall() * k.get() + 8.0))
            .placeholder(el.with_untracked(|e| SharedString::from(if e.hint.is_empty() { "Write here".into() } else { e.hint.clone() })))
            .styles(looks)
            .on_change(move |_: &RichEditorChange| s.heard())
            .on_selection_change(move |_: &RichEditorSelection| s.heard()))
}
/// Warna di tempat tulisannya berada.
#[derive(Clone, PartialEq)]
struct Inks {
    dress: Rc<Dress>,
    below: String,
    own: String,
}
impl Inks {
    fn of(&self, c: &str) -> crate::hue::Rgb {
        self.dress.theme.over(&self.below).text(if c.is_empty() { &self.own } else { c })
    }
}
