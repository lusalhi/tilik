//! Meringkas dengan menggeser kolom: kolom ditarik ke baris, kolom, nilai, atau filter.
use crate::ask::Desk;
use crate::drill::same_ref;
use crate::hunt::{Entry, Line, Section, sift, tap};
use crate::look::*;
use crate::over::{Row, item};
use crate::query::list;
use crate::query::*;
use crate::recipe::{filter_on, fits, group_edit, new_agg, new_filter, old_agg, old_filter};
use crate::soft::*;
use crate::ui::*;
use nsh_core::prelude::*;
use nsh_core::{CanDrop, DragEvent, DragValue};
use serde_json::{Value, json};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Zone {
    Rows,
    Cols,
    Vals,
    Filters,
}
/// Yang sedang digeser.
#[derive(Clone, PartialEq, Debug)]
pub enum Load {
    /// Sebuah kolom dari daftar.
    Field(Value),
    /// Banyaknya baris.
    Count,
    /// Isi ke-i sebuah tempat.
    Piece(Zone, usize),
}

/// Kelompok mana yang jadi baris dan mana yang jadi kolom, sebagai nomor kelompok di pertanyaannya.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Lay {
    pub rows: Vec<usize>,
    pub cols: Vec<usize>,
}
impl Lay {
    /// named: kelompok yang dulu dipilih jadi kolom menurut namanya.
    pub fn of(q: &Value, viz: &Value, named: Option<usize>) -> Lay {
        let n = list(q, "groups").len();
        let (rows, cols) = match viz["across"].as_u64() {
            Some(k) => {
                let left = (n as u64).saturating_sub(k);
                (0..n).partition(|i| (*i as u64) < left)
            }
            None if n < 2 => ((0..n).collect(), Vec::new()),
            None => {
                let one = named.filter(|i| *i < n).unwrap_or(n - 1);
                (0..n).partition(|i| *i != one)
            }
        };
        Lay { rows, cols }
    }
    fn at(&self, z: Zone) -> &[usize] {
        match z {
            Zone::Rows => &self.rows,
            Zone::Cols => &self.cols,
            _ => &[],
        }
    }
}
/// Banyaknya kelompok yang tetap jadi kolom setelah pertanyaannya diubah di tempat lain.
pub fn kept(old: &Value, new: &Value, across: usize) -> usize {
    let (old, new) = (list(old, "groups"), list(new, "groups"));
    let was = &old[old.len().saturating_sub(across)..];
    new.iter().position(|g| was.iter().any(|w| same_ref(&w["col"], &g["col"]))).map_or(0, |i| new.len() - i)
}

/// Hitungan yang pas untuk sebuah kolom. Yang sudah dipakai diganti dengan yang berikutnya.
fn agg_for(c: &Pick, had: &[Value]) -> Option<Value> {
    let ways: &[&str] = if !fits("sum", c) { &["distinct"] } else if c.means(&["score", "latitude", "longitude"]) { &["avg", "min", "max"] } else { &["sum", "avg", "min", "max"] };
    ways.iter().map(|f| json!({ "fn": f, "col": c.r })).find(|a| !had.iter().any(|h| h["fn"] == a["fn"] && same_ref(&h["col"], &a["col"])))
}
/// Yang boleh dilepas di sebuah tempat.
pub fn takes(q: &Value, what: &Load, to: Zone) -> bool {
    match (what, to) {
        (Load::Field(_), _) => true,
        (Load::Count, z) => z == Zone::Vals,
        (Load::Piece(Zone::Filters, _), _) | (_, Zone::Filters) => false,
        (Load::Piece(Zone::Vals, i), Zone::Rows | Zone::Cols) => list(q, "aggs").get(*i).is_some_and(|a| a["col"].is_object()),
        _ => true,
    }
}

/// Taruh yang digeser di urutan ke-at sebuah tempat. Hasilnya pertanyaan yang baru dan banyaknya kelompok yang jadi kolom.
/// Kosong kalau tidak ada yang berubah.
pub fn put(q: &Value, lay: &Lay, what: &Load, to: Zone, at: usize, all: &[Group]) -> Option<(Value, usize)> {
    if to == Zone::Filters || !takes(q, what, to) {
        return None;
    }
    // Setiap isi membawa nomor lamanya, supaya urutan dan syarat yang menunjuk ke sana bisa disesuaikan.
    type Held = Vec<(Option<usize>, Value)>;
    let held = |k: &str, at: &[usize]| at.iter().filter_map(|&i| Some((Some(i), list(q, k).get(i)?.clone()))).collect::<Held>();
    let mut now = [held("groups", &lay.rows), held("groups", &lay.cols), held("aggs", &(0..list(q, "aggs").len()).collect::<Vec<_>>())];
    let spot = |z: Zone| match z {
        Zone::Rows => 0,
        Zone::Cols => 1,
        _ => 2,
    };
    let pick = |r: &Value| find_col(all, r).map(|c| c.1.clone());
    let made = |c: &Pick, had: &Held| if to == Zone::Vals { agg_for(c, &had.iter().map(|h| h.1.clone()).collect::<Vec<_>>()) } else { Some(group_for(c)) };
    let mut at = at;
    let mut take = |now: &mut [Held; 3], from: usize, i: usize| {
        if from == spot(to) && i < at {
            at -= 1;
        }
        now[from].remove(i)
    };
    let new = match what {
        Load::Count => match now[2].iter().position(|a| a.1["fn"] == "count" && !a.1["col"].is_object()) {
            Some(i) => take(&mut now, 2, i),
            None => (None, json!({ "fn": "count" })),
        },
        Load::Field(r) => {
            let g = made(&pick(r)?, &now[2])?;
            // Kelompok yang sama persis dipindahkan, bukan ditulis dua kali.
            match (to != Zone::Vals).then(|| (0..2).find_map(|z| Some((z, now[z].iter().position(|h| h.1 == g)?)))).flatten() {
                Some((z, i)) => take(&mut now, z, i),
                None => (None, g),
            }
        }
        Load::Piece(from, i) => {
            if *i >= now[spot(*from)].len() {
                return None;
            }
            let had = take(&mut now, spot(*from), *i);
            if (*from == Zone::Vals) == (to == Zone::Vals) { had } else { (None, made(&pick(&had.1["col"])?, &now[2])?) }
        }
    };
    let into = &mut now[spot(to)];
    into.insert(at.min(into.len()), new);
    let across = now[1].len();
    let [rows, cols, vals] = now;
    let groups: Held = rows.into_iter().chain(cols).collect();
    let mut n = q.clone();
    for (key, now) in [("group", &groups), ("agg", &vals)] {
        for part in ["sort", "having"] {
            let moved: Vec<Value> = list(&n, part).iter().filter_map(|s| {
                let Some(old) = s[key].as_u64() else { return Some(s.clone()) };
                let mut s = s.clone();
                s[key] = now.iter().position(|h| h.0 == Some(old as usize))?.into();
                Some(s)
            }).collect();
            n[part] = moved.into();
        }
    }
    let bare = |l: Held| l.into_iter().map(|h| h.1).collect::<Value>();
    (n["groups"], n["aggs"]) = (bare(groups), bare(vals));
    (tidy(&json!({ "query": n })) != tidy(&json!({ "query": q })) || across != lay.cols.len()).then_some((n, across))
}

// Panelnya

/// Tempat yang sedang dilewati, dan urutannya di sana.
type Mark = Signal<Option<(Zone, usize)>>;

fn load(e: &DragEvent) -> Option<Load> {
    e.value.downcast_ref::<Load>().cloned()
}
fn accept(d: Desk, z: Zone) -> CanDrop {
    CanDrop::new(move |v: &DragValue| v.downcast_ref::<Load>().is_some_and(|l| takes(&d.query(), l, z)))
}
/// Yang mengikuti tetikus selama digeser.
fn ghost(sign: &str, name: &str) -> View {
    row().ml(p(10.0)).mt(p(6.0)).h(p(30.0)).px(p(11.0)).gap(p(7.0)).max_w(p(260.0)).rounded(p(8.0)).bg(RAISE).border(p(1.0)).border_color(EDGE).shadow(float())
        .when(!sign.is_empty(), |v| v.child(icon(sign, 14.0).text_color(INK3))).child(say(name.to_string(), 600, 13.0, 19.5).truncate().flex_shrink(1.0))
}

const ZONES: [(Zone, &str, &str, &str); 4] = [
    (Zone::Rows, "rows", "Rows", "Drop columns here"),
    (Zone::Cols, "columns", "Columns", "Drop columns here"),
    (Zone::Vals, "sigma", "Values", "Drop numbers here"),
    (Zone::Filters, "filter", "Filters", "Drop columns here to filter"),
];

impl Desk {
    /// Kelompok yang jadi baris dan kolom sekarang.
    pub fn lay(&self) -> Lay {
        let viz = self.viz.get_untracked();
        let named = viz["pivotCol"].as_str().and_then(|n| self.res.with_untracked(|r| r.as_ref().and_then(|r| r.cols.iter().filter(|c| c.role("dim")).position(|c| c.name == n))));
        Lay::of(&self.query(), &viz, named)
    }
    pub fn place(&self, what: &Load, to: Zone, at: usize) {
        let Some(b) = self.book() else { return };
        if let Some((q, across)) = put(&self.query(), &self.lay(), what, to, at, &self.columns()) {
            self.set_cross(repair(q, &b), across);
        }
    }
    fn drop_piece(&self, what: &Load) {
        let Load::Piece(z, i) = *what else { return };
        match z {
            Zone::Vals => self.cut("aggs", i),
            Zone::Filters => self.cut("filters", i),
            _ => if let Some(&g) = self.lay().at(z).get(i) {
                self.cut("groups", g);
            },
        }
    }
}

pub fn pivot_panel(d: Desk) -> View {
    let mark: Mark = signal(None);
    let filters = element_ref();
    let at = filters.clone();
    let ask: Rc<dyn Fn(Pick)> = Rc::new(move |c| d.sh.panel_by(&at, 320.0, move || filter_on(d, c.clone())));
    let zones = dynamic(move || {
        let (q, _, all) = (d.ask.with(|a| a["query"].clone()), d.viz.get(), d.groups.get());
        // Nama kolomnya baru diketahui setelah hasilnya ada.
        d.res.with(|_| ());
        if d.book.with(|b| b.as_ref().is_none_or(|b| q["db"] != b.source.id)) {
            return loading();
        }
        let lay = d.lay();
        view().children(ZONES.map(|z| zone(d, z, &q, &lay, &all, mark, ask.clone()).when(z.0 == Zone::Filters, |v| v.element_ref(&filters))))
    });
    view().flex_1().min_h(p(0.0))
        .child(fields(d))
        .child(vertical_scroll().flex_none().max_h(relative(0.62)).border_t(p(1.0)).border_t_color(LINE).child(zones))
}

fn zone(d: Desk, (z, sign, title, hold): (Zone, &'static str, &'static str, &'static str), q: &Value, lay: &Lay, all: &Rc<Vec<Group>>, mark: Mark, ask: Rc<dyn Fn(Pick)>) -> View {
    let names: Vec<(String, usize)> = match z {
        Zone::Vals => list(q, "aggs").iter().enumerate().map(|(i, a)| (agg_label(a, all), i)).collect(),
        Zone::Filters => list(q, "filters").iter().enumerate().map(|(i, f)| (filter_text(f, all), i)).collect(),
        _ => lay.at(z).iter().map(|&i| (group_label(&q["groups"][i], all), i)).collect(),
    };
    let n = names.len();
    let me = element_ref();
    let by = me.clone();
    let more = tool(match z {
        Zone::Rows => "Add a row group",
        Zone::Cols => "Add a column group",
        Zone::Vals => "Add a calculation",
        Zone::Filters => "Add a filter",
    }, 26.0, icon("plus", 14.0)).element_ref(&me).on_press(move || match z {
        Zone::Vals => d.sh.panel_by(&by, 330.0, move || new_agg(d, Value::Null, Rc::new(move |a| d.push("aggs", a)))),
        Zone::Filters => d.sh.panel_by(&by, 320.0, move || new_filter(d)),
        _ => d.sh.panel_by(&by, 320.0, move || crate::hunt::columns(&d.columns(), |_| true, move |_, c| {
            d.sh.shut();
            d.place(&Load::Field(c.r.clone()), z, n);
        }, None)),
    });
    let land = move |e: &DragEvent, at: usize| {
        mark.set(None);
        let Some(l) = load(e) else { return };
        match (&l, z) {
            (Load::Field(r), Zone::Filters) => if let Some((_, c)) = find_col(&d.columns(), r) {
                ask(c.clone());
            },
            _ => d.place(&l, z, at),
        }
    };
    let land = Rc::new(land);
    let last = land.clone();
    let over = move || mark.with(|m| m.is_some_and(|m| m.0 == z));
    let pieces = names.into_iter().enumerate().map(|(k, (name, i))| {
        let land = land.clone();
        // Lewat separuh lebarnya berarti ditaruh sesudahnya.
        let side = move |e: &DragEvent| k + usize::from(e.position.x.0 * 2.0 > e.size.width.0);
        let line = move |at: usize, right: bool| view().absolute().top(p(0.0)).bottom(p(0.0)).w(p(2.0)).rounded(p(1.0)).bg(ACTION).pointer_events(PointerEvents::None)
            .map(|v| if right { v.right(p(-4.0)) } else { v.left(p(-4.0)) }).opacity(move || if mark.get() == Some((z, at)) { 1.0f32 } else { 0.0 });
        view().max_w(relative(1.0)).cursor(Cursor::Grab)
            .child(chip_of(d, z, i, k, name.clone()))
            .drag_value(DragValue::new(Load::Piece(z, k))).drag_preview(ghost("", &name))
            // Filter tidak punya urutan, jadi yang menerima tetap tempatnya.
            .when(z != Zone::Filters, |v| v.can_drop(accept(d, z)).on_drag_over(move |e: &DragEvent| mark.set(Some((z, side(e))))).on_drag_leave(move |_: &DragEvent| mark.set(None)).on_drop(move |e: &DragEvent| land(e, side(e)))
                .child(line(k, false)).when(k + 1 == n, |v| v.child(line(n, true))))
    });
    view().px(p(12.0)).pt(p(8.0)).pb(p(11.0)).border_b(p(1.0)).border_b_color(LINE2).soft().bg(move || if over() { fade(INK, 0.05, 0.03) } else { fade(INK, 0.0, 0.0) }).accessible(true).label(title)
        .can_drop(accept(d, z)).on_drag_over(move |_: &DragEvent| mark.set(Some((z, n)))).on_drag_leave(move |_: &DragEvent| mark.set(None)).on_drop(move |e: &DragEvent| last(e, n))
        .child(row().gap(p(7.0)).mb(p(5.0)).text_color(INK2).child(icon(sign, 14.0)).child(say(title, 650, 13.0, 19.5).text_color(INK).flex_1()).child(more))
        .child(if n == 0 {
            row().h(p(32.0)).px(p(11.0)).rounded(p(8.0)).border(p(1.0)).border_dashed().border_color(move || if over() { ACTION } else { EDGE }).child(say(hold, 500, 12.5, 18.75).text_color(INK3))
        } else {
            view().flex_row().flex_wrap().gap(p(6.0)).children(pieces)
        })
}
/// k: urutannya di tempat itu, i: nomornya di pertanyaannya.
fn chip_of(d: Desk, z: Zone, i: usize, k: usize, name: String) -> View {
    let moved = move |v: View| view().child(v).children(moves(d, z, k));
    match z {
        Zone::Vals => {
            let w = if list(&d.query(), "aggs").get(i).is_some_and(|a| a["fn"] == "expr") { 420.0 } else { 320.0 };
            crate::recipe::chip(d, name, w, move || moved(old_agg(d, i)), move || d.cut("aggs", i))
        }
        Zone::Filters => {
            let w = if list(&d.query(), "filters").get(i).is_some_and(|f| f["expr"].is_string()) { 420.0 } else { 320.0 };
            crate::recipe::chip(d, name, w, move || old_filter(d, i), move || d.cut("filters", i))
        }
        _ => crate::recipe::chip(d, name, 260.0, move || moved(group_edit(d, i)), move || d.cut("groups", i)),
    }
}
/// Pengganti menggeser untuk papan tombol dan layar sentuh. Yang tidak mengubah apa pun tidak ditawarkan.
fn ways(q: &Value, lay: &Lay, z: Zone, k: usize, all: &[Group]) -> Vec<(&'static str, &'static str, Zone, usize)> {
    let n = if z == Zone::Vals { list(q, "aggs").len() } else { lay.at(z).len() };
    let near = [(k > 0).then(|| ("arrowUp", "Move earlier", z, k - 1)), (k + 1 < n).then_some(("arrowDown", "Move later", z, k + 2))];
    let far = [("rows", "Move to rows", Zone::Rows), ("columns", "Move to columns", Zone::Cols), ("sigma", "Move to values", Zone::Vals)];
    near.into_iter().flatten().chain(far.into_iter().filter(|t| t.2 != z).map(|(sign, name, to)| (sign, name, to, usize::MAX))).filter(|w| put(q, lay, &Load::Piece(z, k), w.2, w.3, all).is_some()).collect()
}
fn moves(d: Desk, z: Zone, k: usize) -> Option<View> {
    let l = ways(&d.query(), &d.lay(), z, k, &d.columns());
    (!l.is_empty()).then(|| view().p(p(5.0)).flex_none().border_t(p(1.0)).border_t_color(LINE2).children(l.into_iter().map(|(sign, name, to, at)| tap(sign, name, None, move || {
        d.sh.shut();
        d.place(&Load::Piece(z, k), to, at);
    }))))
}

/// Daftar kolom yang bisa digeser. Yang dilepas di sini dikeluarkan dari ringkasannya.
fn fields(d: Desk) -> View {
    let (q, over) = (signal(String::new()), signal(false));
    let look = computed(move || q.with(|q| q.trim().to_string()));
    let used = computed(move || d.ask.with(|a| {
        let q = &a["query"];
        ["groups", "aggs"].iter().flat_map(|k| list(q, k)).map(|x| x["col"].clone()).collect::<Vec<Value>>()
    }));
    let body = dynamic(move || {
        let all = d.groups.get();
        let refs: Vec<&Pick> = all.iter().filter(|g| !g.dup).flat_map(|g| g.items.iter()).collect();
        // Nomor barisnya dititipkan supaya kolomnya ditemukan lagi setelah daftarnya disaring.
        let mut n = 0;
        let mut list: Vec<Section> = all.iter().filter(|g| !g.dup).map(|g| Section {
            title: g.title.clone(),
            sub: g.sub.clone(),
            items: g.items.iter().map(|c| {
                n += 1;
                Entry { more: c.field.as_ref().map_or(String::new(), |f| f.name.clone()), hint: (n - 1).to_string(), ..Entry::new(c.mark(), c.label.clone(), || ()) }
            }).collect(),
        }).collect();
        list.insert(0, Section { title: String::new(), sub: String::new(), items: vec![Entry::new("number", "Number of rows", || ())] });
        let rows = sift(&list, &look.get());
        if rows.is_empty() {
            return view().p(p(12.0)).child(say("No matching columns.", 450, 13.0, 19.5).text_color(INK2));
        }
        view().p(p(5.0)).children(rows.into_iter().map(|l| match l {
            Line::Title(t, sub) => row().h(p(29.0)).px(p(10.0)).pt(p(6.0)).gap(p(6.0)).flex_none().child(say(t, 650, 12.0, 18.0).text_color(INK2).truncate().flex_shrink(1.0)).when(!sub.is_empty(), |v| v.child(say(sub, 500, 12.0, 18.0).text_color(INK3).truncate().flex_none().max_w(p(150.0)))),
            Line::Item(e) => source(d, e.icon, e.name, e.hint.parse::<usize>().ok().and_then(|i| refs.get(i)).map(|c| (*c).clone()), used),
        }))
    });
    view().flex_1().min_h(p(120.0)).soft().bg(move || if over.get() { fade(INK, 0.05, 0.03) } else { fade(INK, 0.0, 0.0) })
        .can_drop(CanDrop::new(|v: &DragValue| matches!(v.downcast_ref::<Load>(), Some(Load::Piece(..)))))
        .on_drag_enter(move |_: &DragEvent| over.set(true)).on_drag_leave(move |_: &DragEvent| over.set(false))
        .on_drop(move |e: &DragEvent| {
            over.set(false);
            if let Some(l) = load(e) {
                d.drop_piece(&l);
            }
        })
        .child(row().h(p(43.0)).flex_none().px(p(14.0)).gap(p(9.0)).border_b(p(1.0)).border_b_color(LINE2).text_color(INK3).child(icon("search", 16.0)).child(line(q, "Search columns", false)))
        .child(vertical_scroll().flex_1().child(body))
}
/// Satu kolom di daftar. c kosong: banyaknya baris.
fn source(d: Desk, sign: &'static str, name: String, c: Option<Pick>, used: Memo<Vec<Value>>) -> View {
    let what = c.as_ref().map_or(Load::Count, |c| Load::Field(c.r.clone()));
    let (r, l) = (c.as_ref().map(|c| c.r.clone()), what.clone());
    let on = computed(move || match &r {
        Some(r) => used.with(|u| u.iter().any(|x| same_ref(x, r))),
        None => d.ask.with(|a| list(&a["query"], "aggs").iter().any(|a| a["fn"] == "count" && !a["col"].is_object())),
    });
    let me = element_ref();
    let by = me.clone();
    row().element_ref(&me).h(p(30.0)).px(p(10.0)).gap(p(9.0)).rounded(p(8.0)).flex_none().cursor(Cursor::Grab).soft().hover(|s| s.bg(WASH)).focusable(true).accessible(true).role(AccessibilityRole::Button)
        .label({ let name = name.clone(); move || if on.get() { format!("Add {name}, already used") } else { format!("Add {name}") } })
        .drag_value(DragValue::new(what)).drag_preview(ghost(sign, &name))
        .on_press(move || {
            // Untuk yang memakai papan tombol atau layar sentuh.
            let (q, lay, all) = (d.query(), d.lay(), d.columns());
            let to = |z: Zone, sign: &str, name: &str| {
                let l = l.clone();
                put(&q, &lay, &l, z, usize::MAX, &all).map(|_| item(sign, name, move || d.place(&l, z, usize::MAX)))
            };
            let mut rows: Vec<Row> = Vec::new();
            if let Some(c) = c.clone() {
                let at = by.clone();
                rows.extend([to(Zone::Rows, "rows", "Add to rows"), to(Zone::Cols, "columns", "Add to columns"), to(Zone::Vals, "sigma", "Add to values")].into_iter().flatten());
                if !rows.is_empty() {
                    rows.push(Row::Line);
                }
                rows.push(item("filter", "Filter by this column", move || {
                    let c = c.clone();
                    d.sh.panel_by(&at, 320.0, move || filter_on(d, c.clone()));
                }));
            } else if let Some(i) = list(&q, "aggs").iter().position(|a| a["fn"] == "count" && !a["col"].is_object()) {
                rows.push(item("x", "Remove from values", move || d.cut("aggs", i)));
            } else {
                rows.extend(to(Zone::Vals, "sigma", "Add to values"));
            }
            d.sh.menu_by(&by, rows);
        })
        .child(icon(sign, 15.0).text_color(INK3)).child(say(name, 550, 13.0, 19.5).truncate().flex_1())
        .child(dynamic(move || if on.get() { icon("check", 14.0).text_color(ACTION) } else { icon("grip", 13.0).text_color(INK3) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Field;

    fn cols() -> Vec<Group> {
        let one = |id: i64, ty: &str, means: Option<&str>| Pick { r: json!({ "field": id }), ty: ty.into(), semantic: means.map(String::from), field: Some(Field { id, ..Field::default() }), ..Pick::default() };
        vec![Group { items: vec![one(1, "text", None), one(2, "date", None), one(3, "float", None), one(4, "int", Some("score")), one(5, "text", None)], ..Group::default() }]
    }
    fn go(q: &Value, viz: Value, what: Load, to: Zone, at: usize) -> Option<(Value, usize)> {
        put(q, &Lay::of(q, &viz, None), &what, to, at, &cols())
    }
    fn field(id: i64) -> Load {
        Load::Field(json!({ "field": id }))
    }
    fn ids(q: &Value) -> Vec<i64> {
        list(q, "groups").iter().filter_map(|g| g["col"]["field"].as_i64()).collect()
    }

    #[test]
    fn columns_dropped_one_by_one_build_a_cross_table() {
        let q = json!({ "db": 1, "source": { "table": 1 } });
        let (q, n) = go(&q, json!({}), field(1), Zone::Rows, 0).unwrap();
        assert_eq!((ids(&q), n), (vec![1], 0));
        let (q, n) = go(&q, json!({ "across": n }), field(2), Zone::Cols, 0).unwrap();
        assert_eq!((ids(&q), n, &q["groups"][1]["bucket"]), (vec![1, 2], 1, &json!("month")));
        // Baris baru masuk sebelum kelompok yang jadi kolom.
        let (q, n) = go(&q, json!({ "across": n }), field(5), Zone::Rows, 9).unwrap();
        assert_eq!((ids(&q), n), (vec![1, 5, 2], 1));
        let (q, n) = go(&q, json!({ "across": n }), field(3), Zone::Vals, 0).unwrap();
        let (q, n) = go(&q, json!({ "across": n }), field(3), Zone::Vals, 1).unwrap();
        let (q, _) = go(&q, json!({ "across": n }), field(4), Zone::Vals, 0).unwrap();
        let (q, n) = go(&q, json!({ "across": n }), field(1), Zone::Vals, 9).unwrap();
        let fns: Vec<_> = list(&q, "aggs").iter().map(|a| (a["fn"].as_str().unwrap(), a["col"]["field"].as_i64().unwrap())).collect();
        assert_eq!((fns, n), (vec![("avg", 4), ("sum", 3), ("avg", 3), ("distinct", 1)], 1));
    }

    #[test]
    fn a_piece_can_be_moved_without_dragging() {
        let q = json!({ "groups": [{ "col": { "field": 1 } }, { "col": { "field": 2 } }, { "col": { "field": 5 } }], "aggs": [{ "fn": "count" }, { "fn": "sum", "col": { "field": 3 } }] });
        let lay = Lay::of(&q, &json!({ "across": 1 }), None);
        let of = |z, k| ways(&q, &lay, z, k, &cols()).into_iter().map(|w| (w.1, put(&q, &lay, &Load::Piece(z, k), w.2, w.3, &cols()).map(|(q, n)| (ids(&q), n)).unwrap())).collect::<Vec<_>>();
        assert_eq!(of(Zone::Rows, 0), [("Move later", (vec![2, 1, 5], 1)), ("Move to columns", (vec![2, 5, 1], 2)), ("Move to values", (vec![2, 5], 1))]);
        assert_eq!(of(Zone::Cols, 0), [("Move to rows", (vec![1, 2, 5], 0)), ("Move to values", (vec![1, 2], 0))]);
        // Banyaknya baris bukan kolom, jadi tetap di nilai.
        assert_eq!(ways(&q, &lay, Zone::Vals, 0, &cols()).iter().map(|w| w.1).collect::<Vec<_>>(), ["Move later"]);
        assert_eq!(ways(&q, &lay, Zone::Vals, 1, &cols()).iter().map(|w| w.1).collect::<Vec<_>>(), ["Move earlier", "Move to rows", "Move to columns"]);
        assert!(ways(&q, &lay, Zone::Filters, 0, &cols()).is_empty());
        // Semua hitungan untuk kolom itu sudah ada, jadi tidak bisa jadi nilai lagi.
        let q = json!({ "groups": [{ "col": { "field": 1 } }], "aggs": [{ "fn": "distinct", "col": { "field": 1 } }] });
        assert_eq!(ways(&q, &Lay::of(&q, &json!({ "across": 0 }), None), Zone::Rows, 0, &cols()).iter().map(|w| w.1).collect::<Vec<_>>(), ["Move to columns"]);
    }

    #[test]
    fn moving_a_piece_keeps_its_settings_and_what_points_at_it() {
        let q = json!({ "groups": [{ "col": { "field": 1 } }, { "col": { "field": 2 }, "bucket": "year" }], "aggs": [{ "fn": "count" }, { "fn": "sum", "col": { "field": 3 } }],
            "sort": [{ "group": 1 }, { "agg": 1, "desc": true }], "having": [{ "agg": 1, "op": ">", "args": [5] }] });
        let (a, n) = go(&q, json!({}), Load::Piece(Zone::Cols, 0), Zone::Rows, 0).unwrap();
        assert_eq!((ids(&a), n, &a["groups"][0]["bucket"]), (vec![2, 1], 0, &json!("year")));
        assert_eq!(a["sort"], json!([{ "group": 0 }, { "agg": 1, "desc": true }]));
        let (a, _) = go(&q, json!({}), Load::Piece(Zone::Vals, 1), Zone::Vals, 0).unwrap();
        assert_eq!((&a["aggs"][0]["fn"], &a["sort"][1]["agg"], &a["having"][0]["agg"]), (&json!("sum"), &json!(0), &json!(0)));
        // Nilai yang jadi baris membawa kolomnya, dan syarat untuk hitungannya ikut hilang.
        let (a, n) = go(&q, json!({}), Load::Piece(Zone::Vals, 1), Zone::Rows, 1).unwrap();
        assert_eq!((ids(&a), n, list(&a, "aggs").len(), list(&a, "having").len()), (vec![1, 3, 2], 1, 1, 0));
        assert_eq!(a["sort"], json!([{ "group": 2 }]));
        assert!(go(&q, json!({}), Load::Piece(Zone::Vals, 0), Zone::Rows, 0).is_none() && go(&q, json!({}), Load::Count, Zone::Cols, 0).is_none());
    }

    #[test]
    fn dropping_something_where_it_already_is_changes_nothing() {
        let q = json!({ "groups": [{ "col": { "field": 1 } }, { "col": { "field": 5 } }], "aggs": [{ "fn": "count" }] });
        for (what, to, at) in [(Load::Piece(Zone::Rows, 0), Zone::Rows, 1), (Load::Piece(Zone::Rows, 0), Zone::Rows, 0), (Load::Count, Zone::Vals, 4), (field(5), Zone::Cols, 0)] {
            assert_eq!(go(&q, json!({}), what, to, at), None);
        }
        // Kolom yang sudah dipakai dipindahkan, tidak ditulis dua kali.
        let (a, n) = go(&q, json!({}), field(5), Zone::Rows, 0).unwrap();
        assert_eq!((ids(&a), n), (vec![5, 1], 0));
    }

    #[test]
    fn groups_stay_on_their_side_when_the_peek_changes_elsewhere() {
        let g = |ids: &[i64]| json!({ "groups": ids.iter().map(|i| json!({ "col": { "field": i } })).collect::<Vec<_>>() });
        let old = g(&[1, 5, 2, 3]);
        assert_eq!([kept(&old, &g(&[1, 2, 3]), 2), kept(&old, &g(&[1, 5, 3]), 2), kept(&old, &g(&[1, 5]), 2), kept(&old, &old, 0)], [2, 1, 0, 0]);
        let of = |viz: Value, named| Lay::of(&g(&[1, 2, 3]), &viz, named);
        assert_eq!(of(json!({}), None), Lay { rows: vec![0, 1], cols: vec![2] });
        assert_eq!(of(json!({}), Some(0)), Lay { rows: vec![1, 2], cols: vec![0] });
        assert_eq!(of(json!({ "across": 2 }), Some(0)), Lay { rows: vec![0], cols: vec![1, 2] });
        assert_eq!(of(json!({ "across": 9 }), None).cols.len(), 3);
        assert_eq!(of(json!({ "across": u64::MAX }), None).cols.len(), 3);
        assert_eq!(Lay::of(&g(&[1]), &json!({}), None).rows, [0]);
    }
}
