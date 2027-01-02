//! Koleksi: isi satu folder, dan tempat sampahnya.
use crate::app::{Page, Shell};
use crate::data::{Item, del, post, put};
use crate::format::{ago, count};
use crate::home::{badge, kind};
use crate::look::*;
use crate::over::{Go, Row, away, choice, groups, item, risky, select};
use crate::soft::*;
use crate::ui::*;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cmp::Ordering;
use std::rc::Rc;

/// Banding nama tanpa membedakan huruf besar, dan angka di dalamnya sebagai angka: "Tabel 2" sebelum "Tabel 10".
fn natural(a: &str, b: &str) -> Ordering {
    let cut = |s: &str| {
        let mut out: Vec<(Option<u64>, String)> = Vec::new();
        for c in s.to_lowercase().chars() {
            let digit = c.is_ascii_digit();
            match out.last_mut() {
                Some((n, t)) if n.is_some() == digit => t.push(c),
                _ => out.push((digit.then_some(0), c.to_string())),
            }
        }
        out.into_iter().map(|(n, t)| (n.map(|_| t.parse().unwrap_or(u64::MAX)), t)).collect::<Vec<_>>()
    };
    for (x, y) in cut(a).iter().zip(cut(b).iter()) {
        let o = match (x.0, y.0) {
            (Some(m), Some(n)) => m.cmp(&n),
            _ => x.1.cmp(&y.1),
        };
        if o != Ordering::Equal {
            return o;
        }
    }
    a.chars().count().cmp(&b.chars().count())
}
/// Urutan jenisnya: folder, dashboard, slide, lalu peek.
fn rank(x: &Item) -> usize {
    ["folder", "board", "deck"].iter().position(|k| *k == x.kind).unwrap_or(3)
}
/// Kolom yang menentukan urutan daftarnya.
#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Kind,
    Name,
    Updated,
}
/// Kolomnya, dan apakah dibalik. Folder tidak ikut, karena selalu menurut namanya.
type Order = (By, bool);
/// Semua urutan: nama yang disimpan di pengaturan, dan tulisannya di menu.
const ORDERS: [(Order, &str, &str); 6] = [
    ((By::Kind, false), "kind", "Kind"),
    ((By::Kind, true), "kind-desc", "Kind, peeks first"),
    ((By::Name, false), "name", "Name, A to Z"),
    ((By::Name, true), "name-desc", "Name, Z to A"),
    ((By::Updated, true), "updated-desc", "Newest first"),
    ((By::Updated, false), "updated", "Oldest first"),
];
fn order_of(name: &str) -> Order {
    ORDERS.iter().find(|o| o.1 == name).map_or(ORDERS[0].0, |o| o.0)
}
/// Urutan setelah judul kolomnya ditekan. Tanggal mulai dari yang terbaru, yang lain dari awal.
fn turned((by, desc): Order, to: By) -> Order {
    (to, if by == to { !desc } else { to == By::Updated })
}
/// Yang sama tetap menurut jenis, lalu namanya, seperti susunan dari `within`.
fn arrange(all: &mut [Item], (by, desc): Order) {
    all.sort_by(|a, b| {
        let o = match by {
            By::Kind => rank(a).cmp(&rank(b)),
            By::Name => natural(&a.name, &b.name),
            By::Updated => a.updated_at.cmp(&b.updated_at),
        };
        if desc { o.reverse() } else { o }
    });
}
/// Isi satu folder. Kalau ada yang dicari, seluruh koleksi ikut dilihat.
fn within(lib: &[Item], id: Option<i64>, q: &str) -> Vec<Item> {
    let q = q.trim().to_lowercase();
    let mut out: Vec<Item> = lib.iter().filter(|x| x.trashed_at.is_none() && if q.is_empty() { x.folder_id == id } else { format!("{} {}", x.name, x.description.as_deref().unwrap_or_default()).to_lowercase().contains(&q) }).cloned().collect();
    out.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| natural(&a.name, &b.name)));
    out
}
/// Folder dari yang paling luar sampai yang sedang dibuka.
fn path(lib: &[Item], id: Option<i64>) -> Vec<Item> {
    let find = |id: Option<i64>| lib.iter().find(|x| x.kind == "folder" && Some(x.id) == id);
    let mut out: Vec<Item> = std::iter::successors(find(id), |f| find(f.folder_id)).take(20).cloned().collect();
    out.reverse();
    out
}
/// Letak satu isi koleksi, misalnya "Finance / Taxes".
fn place(lib: &[Item], x: &Item) -> String {
    let ups = path(lib, x.folder_id);
    if ups.is_empty() { "Library".into() } else { ups.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(" / ") }
}
/// Semua folder sebagai pilihan bertingkat. Folder tidak bisa dipindah ke dalam dirinya sendiri.
pub fn places(lib: &[Item], skip: Option<i64>) -> Vec<(Option<i64>, String)> {
    fn walk(lib: &[Item], up: Option<i64>, skip: Option<i64>, deep: usize, out: &mut Vec<(Option<i64>, String)>) {
        for f in lib.iter().filter(|x| x.kind == "folder" && x.trashed_at.is_none() && x.folder_id == up && Some(x.id) != skip) {
            out.push((Some(f.id), "\u{2003}".repeat(deep) + &f.name));
            if deep < 12 {
                walk(lib, Some(f.id), skip, deep + 1, out);
            }
        }
    }
    let mut out = vec![(None, "Library (top level)".to_string())];
    walk(lib, None, skip, 1, &mut out);
    out
}

impl Shell {
    /// Ubah catatan satu isi koleksi, lalu baca lagi daftarnya.
    pub fn tag(&self, x: &Item, patch: Value, then: impl Fn() + 'static) {
        let (me, path) = (*self, format!("/api/library/{}/{}", x.kind, x.id));
        spawn(async move {
            match put(path, patch).await {
                Ok(_) => {
                    me.load_library();
                    then();
                }
                Err(e) => me.failed(&e),
            }
        });
    }
    pub fn trash(&self, x: &Item, then: impl Fn() + 'static) {
        let (me, x2) = (*self, x.clone());
        self.tag(x, json!({ "trashed": true }), move || {
            let back = x2.clone();
            me.toast(format!("\"{}\" moved to trash.", x2.name), false, Some(("Undo", Rc::new(move || me.tag(&back, json!({ "trashed": false }), || ())))));
            then();
        });
    }
    pub fn move_to(&self, x: &Item) {
        let (me, x) = (*self, x.clone());
        self.dialog(format!("Move \"{}\"", x.name), 400.0, move || {
            let to = signal(x.folder_id);
            let all = untracked(|| me.library.get()).unwrap_or_default();
            let (x, shut) = (x.clone(), move || me.dialog.set(None));
            let skip = (x.kind == "folder").then_some(x.id);
            let go: Go = Rc::new(move || {
                let to = untracked(|| to.get());
                me.tag(&x, json!({ "folder_id": to }), move || me.toast("Moved.", false, None));
            });
            (field("In folder", select(me, "In folder", move || to.get(), places(&all, skip), move |v| to.set(v))), vec![button(Kind::Bare, "", "Cancel").on_press(shut), button(Kind::Main, "", "Move").on_press(move || {
                away(&go);
                shut();
            })])
        });
    }
    /// Folder baru di dalam `up`, atau ganti nama folder yang ada.
    pub fn name_folder(&self, old: Option<Item>, up: Option<i64>) {
        let me = *self;
        self.dialog(if old.is_some() { "Rename folder" } else { "New folder" }, 400.0, move || {
            let (old, shut) = (old.clone(), move || me.dialog.set(None));
            let name = signal(old.as_ref().map_or(String::new(), |f| f.name.clone()));
            let save: Go = Rc::new(move || {
                let t = untracked(|| name.get()).trim().to_string();
                if t.is_empty() {
                    return;
                }
                let old = old.clone();
                spawn(async move {
                    let done = match old {
                        Some(f) => put(format!("/api/folders/{}", f.id), json!({ "name": t, "parent_id": f.folder_id })).await,
                        None => post("/api/folders", json!({ "name": t, "parent_id": up })).await,
                    };
                    match done {
                        Ok(_) => {
                            me.load_library();
                            shut();
                        }
                        Err(e) => me.failed(&e),
                    }
                });
            });
            let (enter, press) = (save.clone(), save);
            let blank = move || name.with(|n| n.trim().is_empty());
            (field("Name", typed(name, "", true, move || away(&enter))), vec![button(Kind::Bare, "", "Cancel").on_press(shut), button(Kind::Main, "", "Save").opacity(move || if blank() { 0.5f32 } else { 1.0 }).on_press(move || away(&press))])
        });
    }
    fn acts(&self, x: &Item, gone: impl Fn() + Clone + 'static) -> Vec<Row> {
        let me = *self;
        let with = |f: fn(&Shell, &Item)| {
            let x = x.clone();
            move || f(&me, &x)
        };
        let mut out = vec![item("star", if x.starred { "Remove star" } else { "Star" }, with(|s, x| s.tag(x, json!({ "starred": !x.starred }), || ())))];
        if x.kind == "folder" {
            out.push(item("pencil", "Rename", with(|s, x| s.name_folder(Some(x.clone()), None))));
        }
        out.push(item("folder", "Move to folder", with(|s, x| s.move_to(x))));
        let x = x.clone();
        groups([out, vec![risky("trash", "Move to trash", move || me.trash(&x, gone.clone()))]])
    }
    pub fn open(&self, x: &Item) {
        match x.kind.as_str() {
            "board" => self.go(Page::Board(x.id, Rc::default())),
            "folder" => self.go(Page::Folder(Some(x.id))),
            "deck" => self.go(Page::Slides(x.id)),
            _ => self.go(Page::card(x.id)),
        }
    }
}

/// Lebar isi halaman yang tidak memenuhi jendela.
pub fn broad() -> f64 {
    (window().width.0 as f64 - 48.0).min(1032.0)
}
pub fn sheet() -> View {
    view().w(move || p(broad())).self_center().pt(p(28.0)).pb(p(80.0))
}
pub fn title(name: &str, note: impl Into<String>, tools: Vec<View>) -> View {
    let note = note.into();
    header(view().child(say(name.to_string(), 700, 23.0, 28.75).letter_spacing(p(-0.46))).when(!note.is_empty(), |v| v.child(say(note, 450, 14.0, 21.0).text_color(INK2).mt(p(3.0)).max_w(p(560.0)))), tools)
}
/// Judul di kiri dan tombolnya di kanan. Kalau judulnya jadi terlalu sempit, tombolnya turun ke bawahnya.
/// Dua tombol terakhir selalu sebaris, supaya tombol "More" tidak turun sendirian.
pub fn header(words: View, mut tools: Vec<View>) -> View {
    let some = !tools.is_empty();
    let last = tools.split_off(tools.len().saturating_sub(2));
    view().flex_row().flex_wrap().items_start().gap_x(p(8.0)).gap_y(p(12.0)).mb(p(20.0)).child(words.flex_1().min_w(p(150.0)))
        .when(some, |v| v.child(view().flex_row().flex_wrap().items_center().gap(p(8.0)).flex_shrink(1.0).min_w(p(0.0)).children(tools).child(row().flex_none().gap(p(8.0)).children(last))))
}
/// Lebar tiap kotak supaya satu baris pas penuh. Dibulatkan ke bawah sedikit, supaya kotak terakhirnya tidak turun ke baris baru.
pub fn share(w: f64, cols: f64, gap: f64) -> f64 {
    ((w - gap * (cols - 1.0)) / cols * 8.0).floor() / 8.0
}
/// Jalan kembali ke folder di atasnya.
pub fn crumbs(sh: Shell, ups: Vec<(String, Page)>) -> View {
    let mut out = row().gap(p(5.0)).mb(p(7.0)).text_color(INK3);
    for (i, (name, to)) in ups.into_iter().enumerate() {
        out = out.when(i > 0, |v| v.child(icon("chevRight", 13.0))).child(say(name.clone(), 600, 13.0, 19.5).soft().hover(|s| s.text_color(LINK)).cursor_pointer().accessible(true).role(AccessibilityRole::Link).label(name).on_press(move || sh.go(to.clone())));
    }
    out
}
/// Daftar berbingkai. Garis pemisahnya milik baris di bawahnya.
pub fn list(rows: Vec<View>) -> View {
    let n = rows.len();
    view().bg(TILE).border(p(1.0)).border_color(LINE).rounded(p(12.0)).children(rows.into_iter().enumerate().map(move |(i, r)| {
        let (top, end) = (if i == 0 { 11.0 } else { 0.0 }, if i + 1 == n { 11.0 } else { 0.0 });
        r.min_h(p(if i == 0 { 50.0 } else { 51.0 })).pl(p(16.0)).pr(p(12.0)).gap(p(10.0)).rounded_t(p(top)).rounded_b(p(end)).when(i > 0, |r| r.border_t(p(1.0)).border_t_color(LINE2)).soft().hover(|s| s.bg(fade(WASH, 0.55, 0.55)))
    }))
}

const GAP: f64 = 10.0;
/// Selebar ini ke atas, daftarnya memakai kolom. Di bawahnya, jenis dan waktunya pindah ke bawah nama.
/// Hasil pencarian butuh tempat lebih, karena juga menyebut letaknya.
const WIDE: f64 = 680.0;
const WIDE_FOUND: f64 = 860.0;
/// Baris yang sedang ditunjuk: jenis dan nomornya.
type Hot = Signal<Option<(String, i64)>>;
/// Lebar kolom di sebelah kanan nama: letak, jenis, waktu, lalu kedua tombolnya.
const PLACE: f64 = 190.0;
const KIND: f64 = 92.0;
const TIME: f64 = 108.0;
const TOOL: f64 = 30.0;

fn head_of(t: &'static str) -> Text {
    say(t, 600, 12.5, 18.75).text_color(INK2)
}
/// Urutan yang sedang dipakai. Disimpan sebagai pengaturan, jadi sama di semua folder dan tetap ada saat Tilik dibuka lagi.
fn order(sh: Shell) -> Order {
    sh.boot.with(|b| order_of(b.settings.get("library_sort").and_then(Value::as_str).unwrap_or_default()))
}
fn reorder(sh: Shell, to: Order) {
    if let Some(o) = ORDERS.iter().find(|o| o.0 == to) {
        sh.set("library_sort", o.1.into());
    }
}
/// Judul kolom. Ditekan untuk mengurutkan, ditekan lagi untuk membaliknya.
fn head_by(sh: Shell, name: &'static str, by: By) -> View {
    let now = computed(move || Some(order(sh)).filter(|o| o.0 == by).map(|o| o.1));
    let told = move || SharedString::from(match now.get() {
        Some(desc) => format!("{name}, sorted {}", if desc { "descending" } else { "ascending" }),
        None => format!("Sort by {}", name.to_lowercase()),
    });
    row().child(row().gap(p(4.0)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label(told).on_press(move || reorder(sh, turned(untracked(|| order(sh)), by)))
        .child(say(name, 600, 12.5, 18.75).text_color(move || if now.get().is_some() { INK } else { INK2 }))
        .child(dynamic(move || now.get().map(|desc| icon(if desc { "arrowDown" } else { "arrowUp" }, 12.0).text_color(INK3)))))
}
/// Nama kolom di atas daftarnya. found: hasil pencarian, yang juga menyebut letaknya.
fn heads(sh: Shell, found: bool) -> View {
    row().pl(p(17.0)).pr(p(13.0)).gap(p(12.0)).child(head_by(sh, "Name", By::Name).flex_1())
        .when(found, |v| v.child(head_of("Folder").w(p(PLACE)))).child(head_by(sh, "Kind", By::Kind).w(p(KIND))).child(head_by(sh, "Updated", By::Updated).w(p(TIME)))
        .child(view().w(p(TOOL * 2.0)))
}
/// Pengganti judul kolom di jendela sempit: urutannya dipilih dari menu.
fn sorter(sh: Shell) -> View {
    let me = element_ref();
    let now = move || order(sh);
    let shown = move || SharedString::from(ORDERS.iter().find(|o| o.0 == now()).map_or("", |o| o.2));
    row().justify_between().child(head_of("Items"))
        .child(row().element_ref(&me).gap(p(5.0)).text_color(INK2).soft().hover(|s| s.text_color(INK)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label("Sort")
            .child(icon("sort", 13.0)).child(say(shown, 600, 12.5, 18.75))
            .on_press(move || sh.menu_by(&me, ORDERS.iter().map(|o| choice(o.2, untracked(now) == o.0, move || reorder(sh, o.0))).collect())))
}
/// Bintang di ujung baris. Yang belum berbintang baru terlihat saat barisnya ditunjuk, atau saat tombolnya dipilih dengan Tab.
fn star(sh: Shell, x: &Item, hot: Hot) -> View {
    let (on, me, mine) = (x.starred, x.clone(), Some((x.kind.clone(), x.id)));
    let mark = if on { icon_full("star", 15.0).text_color(KUNYIT) } else { icon("star", 15.0) };
    let seen = computed(move || on || hot.with(|h| *h == mine));
    view().flex_none().soft().opacity(move || if seen.get() { 1.0f32 } else { 0.0 }).pointer_events(move || if seen.get() { PointerEvents::Auto } else { PointerEvents::None }).focus_within(|s| s.opacity(1.0))
        .child(tool(if on { "Remove star" } else { "Star" }, TOOL, mark).on_press(move || sh.tag(&me, json!({ "starred": !on }), || ())))
}
fn more(sh: Shell, x: &Item) -> View {
    let x = x.clone();
    tool("More", TOOL, icon("more", 16.0)).on_press(move |e: &PressEvent| sh.menu_under(e, TOOL, TOOL, true, sh.acts(&x, || ())))
}
/// Bagian yang membuka isinya. Namanya menyala selama ditunjuk. room: tempat untuk namanya, dan yang tidak muat bisa dibaca utuh di keterangannya.
fn door(sh: Shell, x: &Item, over: Signal<bool>, room: f64) -> View {
    let go = x.clone();
    row().flex_1().min_w(p(0.0)).gap(p(12.0)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Link).label(x.name.clone())
        .on_mouse_enter(move |_: &MouseEvent| over.set(true)).on_mouse_leave(move |_: &MouseEvent| over.set(false)).on_press(move || sh.open(&go))
        .when(crate::look::wide(&x.name, 650, 14.0) > room, |v| v.tooltip(hint(&x.name)))
}
/// Satu folder, sebagai kotak. Lebarnya dibagi rata, paling sempit 230.
fn tile(sh: Shell, x: Item, note: String) -> View {
    let over = signal(false);
    let each = || {
        let w = broad();
        let cols = ((w + GAP) / (230.0 + GAP)).floor().max(1.0);
        share(w, cols, GAP)
    };
    let room = untracked(&each) - if x.starred { 124.0 } else { 105.0 };
    row().w(move || p(each())).pl(p(13.0)).pr(p(8.0)).gap(p(6.0)).rounded(p(12.0)).border(p(1.0)).border_color(LINE).bg(TILE).soft().hover(|s| s.bg(fade(WASH, 0.55, 0.55)))
        .child(door(sh, &x, over, room).py(p(11.0)).child(badge(&x))
            .child(view().flex_1().min_w(p(0.0))
                .child(row().gap(p(6.0)).child(say(x.name.clone(), 650, 14.0, 21.0).text_color(move || if over.get() { LINK } else { INK }).truncate().flex_shrink(1.0)).when(x.starred, |v| v.child(icon_full("star", 13.0).text_color(KUNYIT))))
                .child(say(note, 450, 12.5, 18.75).text_color(INK2).truncate())))
        .child(more(sh, &x))
}
/// Satu dashboard, presentasi, atau peek di daftarnya. at: letaknya, untuk hasil pencarian.
fn entry(sh: Shell, x: Item, at: Option<String>, wide: bool, hot: Hot) -> View {
    let (over, mine) = (signal(false), Some((x.kind.clone(), x.id)));
    let still = mine.clone();
    let age = ago(x.updated_at.as_deref().unwrap_or_default());
    let about = x.description.clone().filter(|d| !d.is_empty());
    let told = if wide { about } else { Some([Some(kind(&x).to_string()), at.clone(), Some(age.clone()), about].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ")) };
    let room = untracked(broad) - 148.0 - if wide { KIND + TIME + 24.0 + if at.is_some() { PLACE + 12.0 } else { 0.0 } } else { 0.0 };
    let cell = |t: String, w: f64| say(t, 450, 13.0, 19.5).text_color(INK2).truncate().w(p(w)).flex_none();
    row().on_mouse_enter(move |_: &MouseEvent| hot.set(mine.clone()))
        .on_mouse_leave(move |_: &MouseEvent| if hot.with_untracked(|h| *h == still) {
            hot.set(None);
        })
        .child(door(sh, &x, over, room).py(p(8.0)).child(badge(&x))
            .child(view().flex_1().min_w(p(0.0)).child(say(x.name.clone(), 650, 14.0, 21.0).text_color(move || if over.get() { LINK } else { INK }).truncate())
                .when_some(told, |v, t| v.child(say(t, 450, 12.5, 18.75).text_color(INK2).truncate())))
            .when(wide, |v| v.when_some(at, |v, at| v.child(cell(at, PLACE))).child(cell(kind(&x).into(), KIND)).child(cell(age, TIME))))
        .child(row().gap(p(2.0)).flex_none().child(star(sh, &x, hot)).child(more(sh, &x)))
}

pub fn folder(sh: Shell, id: Option<i64>) -> View {
    let q = signal(String::new());
    sh.load_library();
    let bare = |sign: &str, name: &'static str| button(Kind::Bare, sign, name);
    let head = dynamic(move || {
        let lib = sh.library.get()?;
        let ups = path(&lib, id);
        let me = ups.last().cloned();
        let mut tools = Vec::new();
        if id.is_none() {
            tools.push(bare("trash", "Trash").on_press(move || sh.go(Page::Trash)));
        }
        tools.push(button(Kind::Soft, "folderPlus", "New folder").on_press(move || sh.name_folder(None, id)));
        if let Some(x) = me.clone() {
            tools.push(tool("More", 34.0, icon("more", 16.0)).on_press(move |e: &PressEvent| {
                let up = x.folder_id;
                sh.menu_under(e, 34.0, 34.0, true, sh.acts(&x, move || sh.go(Page::Folder(up))));
            }));
        }
        let note = if id.is_none() { "All saved peeks, dashboards, and slides." } else { "" };
        Some(view().when(id.is_some(), |v| v.child(crumbs(sh, std::iter::once(("Library".to_string(), Page::Folder(None))).chain(ups[..ups.len().saturating_sub(1)].iter().map(|f| (f.name.clone(), Page::Folder(Some(f.id))))).collect()))).child(title(me.as_ref().map_or("Library", |x| &x.name), note, tools)))
    });
    // Koleksi yang masih kosong tidak perlu kotak cari.
    let some = computed(move || sh.library.with(|l| l.as_ref().is_none_or(|l| l.iter().any(|x| x.trashed_at.is_none()))));
    let find = when(move || some.get(), move || row().h(p(40.0)).pl(p(13.0)).pr(p(7.0)).gap(p(9.0)).mb(p(20.0)).rounded(p(8.0)).border(p(1.0)).border_color(EDGE).soft().hover(|s| s.border_color(INK3)).focus_within(|s| s.border_color(FOCUS)).bg(CARD).text_color(INK3)
        .child(icon("search", 16.0)).child(bound(q, "Search the whole library", false))
        .child(when(move || q.with(|q| !q.is_empty()), move || tool("Clear search", 26.0, icon("x", 14.0)).on_press(move || q.set(String::new())))));
    // Diingat di luar daftarnya, karena daftarnya dibuat ulang setiap kali ada yang diberi bintang.
    let hot: Hot = signal(None);
    let wide = computed(move || broad() >= if q.with(|q| q.trim().is_empty()) { WIDE } else { WIDE_FOUND });
    let body = dynamic(move || {
        let Some(lib) = sh.library.get() else { return loading() };
        let look = q.with(|q| q.trim().to_string());
        let (dirs, rest): (Vec<Item>, Vec<Item>) = within(&lib, id, &look).into_iter().partition(|x| x.kind == "folder");
        if dirs.is_empty() && rest.is_empty() {
            return match (look.is_empty(), id) {
                (false, _) => empty("search", "No matches", &format!("Nothing in your library matches \"{}\".", clip(&look, 260.0, 450, 14.0))).child(button(Kind::Soft, "", "Clear search").mt(p(9.0)).on_press(move || q.set(String::new()))),
                (_, Some(_)) => empty("folder", "This folder is empty", "Choose this folder when you save something, or use Move in the menu of an item."),
                _ => empty("folder", "Nothing here yet", "Peeks, dashboards, and slides you save here will appear in this list.").child(button(Kind::Main, "", "Take a peek").mt(p(9.0)).on_press(move || sh.go(Page::query(Value::Null, Value::Null)))),
            };
        }
        let (wide, found) = (wide.get(), !look.is_empty());
        let (some_dirs, some_rest) = (!dirs.is_empty(), !rest.is_empty());
        let dirs = dirs.into_iter().map(|x| {
            let note = if found { place(&lib, &x) } else {
                match lib.iter().filter(|y| y.trashed_at.is_none() && y.folder_id == Some(x.id)).count() {
                    0 => "Empty".into(),
                    n => count(n as i64, "item"),
                }
            };
            tile(sh, x, note)
        }).collect::<Vec<_>>();
        // Hanya barisnya yang dibuat ulang saat urutannya berganti, supaya judul kolom yang baru ditekan tetap terpilih.
        let rows = dynamic(move || {
            let mut rest = rest.clone();
            arrange(&mut rest, order(sh));
            list(rest.into_iter().map(|x| {
                let at = found.then(|| place(&lib, &x));
                entry(sh, x, at, wide, hot)
            }).collect())
        });
        view().gap(p(24.0))
            .when(some_dirs, |v| v.child(view().gap(p(8.0)).child(head_of("Folders")).child(view().flex_row().flex_wrap().gap(p(GAP)).children(dirs))))
            .when(some_rest, |v| v.child(view().gap(p(8.0)).child(if wide { heads(sh, found) } else { sorter(sh) }).child(rows)))
    });
    let lost = move || id.is_some() && sh.library.with(|l| l.as_ref().is_some_and(|l| path(l, id).last().is_none_or(|f| f.trashed_at.is_some())));
    view().flex_1().child(dynamic(move || lost().then(|| empty("folder", "This folder doesn't exist", "").child(button(Kind::Soft, "", "Open Library").mt(p(9.0)).on_press(move || sh.go(Page::Folder(None)))))))
        .child(vertical_scroll().flex_1().child(sheet().child(head).child(find).child(body)))
}

pub fn trash(sh: Shell) -> View {
    sh.load_library();
    let purge = move |all: Vec<Item>| {
        let title = if all.len() > 1 { "Empty the trash?".to_string() } else { format!("Delete \"{}\" forever?", all[0].name) };
        sh.confirm(title, "Deleted items can't be restored.", "Delete forever", move || {
            let all = all.clone();
            spawn(async move {
                for x in all {
                    if let Err(e) = del(format!("/api/library/{}/{}", x.kind, x.id)).await {
                        sh.failed(&e);
                        break;
                    }
                }
                sh.load_library();
            });
        });
    };
    view().flex_1().child(vertical_scroll().flex_1().child(sheet().child(dynamic(move || {
        let Some(lib) = sh.library.get() else { return loading() };
        let mut all: Vec<Item> = lib.iter().filter(|x| x.trashed_at.is_some()).cloned().collect();
        all.sort_by(|a, b| b.trashed_at.cmp(&a.trashed_at));
        let every = all.clone();
        let tools = if all.is_empty() { Vec::new() } else { vec![button(Kind::Danger, "trash", "Empty trash").on_press(move || purge(every.clone()))] };
        let body = if all.is_empty() {
            empty("trash", "The trash is empty", "")
        } else {
            list(all.into_iter().map(|x| {
                let (back, gone) = (x.clone(), x.clone());
                row().child(badge(&x))
                    .child(view().flex_1().min_w(p(0.0)).py(p(5.0)).child(say(x.name.clone(), 650, 14.0, 21.0).truncate()).child(say(format!("{}, trashed {}", kind(&x), ago(x.trashed_at.as_deref().unwrap_or_default())), 450, 12.5, 18.75).text_color(INK2).truncate()))
                    .child(small("restore", "Restore").on_press(move || {
                        let name = back.name.clone();
                        sh.tag(&back, json!({ "trashed": false }), move || sh.toast(format!("\"{name}\" restored."), false, None));
                    }))
                    .child(tool("Delete forever", 28.0, icon("trash", 14.0)).on_press(move || purge(vec![gone.clone()])))
            }).collect())
        };
        view().child(crumbs(sh, vec![("Library".into(), Page::Folder(None))])).child(title("Trash", "You can restore items at any time until they are deleted forever.", tools)).child(body)
    }))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn it(kind: &str, id: i64, name: &str, up: Option<i64>) -> Item {
        Item { kind: kind.into(), id, name: name.into(), folder_id: up, ..Default::default() }
    }

    #[test]
    fn folders_come_first_and_numbers_sort_as_numbers() {
        let lib = [it("card", 1, "Tabel 10", None), it("card", 2, "tabel 2", None), it("board", 3, "Zeta", None), it("folder", 4, "Yudi", None), it("card", 5, "Dalam", Some(4))];
        let names = |id, q: &str| within(&lib, id, q).into_iter().map(|x| x.name).collect::<Vec<_>>();
        assert_eq!(names(None, ""), ["Yudi", "Zeta", "tabel 2", "Tabel 10"]);
        assert_eq!(names(Some(4), ""), ["Dalam"]);
        assert_eq!(names(None, "DAL"), ["Dalam"]);
    }

    #[test]
    fn the_list_can_be_sorted_by_each_column() {
        let at = |x: Item, t: &str| Item { updated_at: Some(t.into()), ..x };
        let all = [at(it("card", 1, "Tabel 10", None), "2026-12-03 10:00:00"), at(it("card", 2, "tabel 2", None), "2026-12-01 10:00:00"), at(it("board", 3, "Zeta", None), "2026-12-02 10:00:00"), at(it("deck", 4, "Alfa", None), "2026-12-01 10:00:00")];
        let names = |o: Order| {
            let mut all = within(&all, None, "");
            arrange(&mut all, o);
            all.into_iter().map(|x| x.name).collect::<Vec<_>>()
        };
        assert_eq!(names((By::Kind, false)), ["Zeta", "Alfa", "tabel 2", "Tabel 10"]);
        assert_eq!(names((By::Kind, true)), ["tabel 2", "Tabel 10", "Alfa", "Zeta"]);
        assert_eq!(names((By::Name, false)), ["Alfa", "tabel 2", "Tabel 10", "Zeta"]);
        assert_eq!(names((By::Name, true)), ["Zeta", "Tabel 10", "tabel 2", "Alfa"]);
        assert_eq!(names((By::Updated, true)), ["Tabel 10", "Zeta", "Alfa", "tabel 2"]);
    }

    #[test]
    fn pressing_a_column_again_turns_it_around() {
        let first = order_of("");
        assert_eq!(first, (By::Kind, false));
        assert_eq!(turned(first, By::Updated), (By::Updated, true));
        assert_eq!(turned((By::Updated, true), By::Updated), (By::Updated, false));
        assert_eq!(turned((By::Name, true), By::Kind), (By::Kind, false));
        // Semua urutan yang bisa dicapai punya nama untuk disimpan.
        for by in [By::Kind, By::Name, By::Updated] {
            for desc in [false, true] {
                let o = ORDERS.iter().find(|o| o.0 == (by, desc)).unwrap();
                assert_eq!(order_of(o.1), (by, desc));
            }
        }
    }

    #[test]
    fn a_folder_cannot_move_into_itself() {
        let lib = [it("folder", 1, "A", None), it("folder", 2, "B", Some(1)), it("folder", 3, "C", None)];
        assert_eq!(places(&lib, Some(1)), [(None, "Library (top level)".to_string()), (Some(3), "\u{2003}C".to_string())]);
        assert_eq!(path(&lib, Some(2)).iter().map(|f| f.id).collect::<Vec<_>>(), [1, 2]);
        assert!(path(&lib, None).is_empty());
    }

    #[test]
    fn a_search_result_tells_where_it_is() {
        let lib = [it("folder", 1, "Finance", None), it("folder", 2, "Taxes", Some(1))];
        assert_eq!(place(&lib, &it("card", 1, "A", Some(2))), "Finance / Taxes");
        assert_eq!(place(&lib, &it("card", 2, "B", None)), "Library");
    }
}
