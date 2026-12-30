//! Tabel dan tabel silang. Hanya sel yang terlihat yang digambar, jadi tetap ringan untuk ribuan baris.
use crate::app::Shell;
use crate::tile::{Click, Seen};
use crate::data::{Col, Res};
use crate::format::{Fmt, is_pct, num, number, show};
use crate::look::*;
use crate::model::*;
use crate::plot::{Dot, mood_colors};
use crate::rules;
use crate::shot::Shot;
use crate::sketch::{Side, Sketch};
use crate::soft::*;
use crate::ui::*;
use heck::ToSnakeCase;
use nsh_base::text_view::PartStyle;
use nsh_base::{DataTableAlign, DataTableCell, DataTableColumn, DataTableColumnPress, DataTableElement, DataTableEvent, DataTableHeaderCell, DataTablePress, DataTableRows, DataTableStyles, data_table};
use nsh_core::element::StyleRefinement;
use nsh_core::prelude::*;
use serde_json::Value;
use std::cell::Cell;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::rc::Rc;

const ROW: f64 = 34.0;
const HEAD: f64 = 36.0;
/// Lebar kolom pembuka baris.
const LEAD: f64 = 30.0;
const NONE: &str = "\u{2013}";

fn right(c: &Col, f: &Fmt) -> bool {
    c.is_num() && c.bucket.is_none() && f.style.as_deref() != Some("plain") || c.bin_width.is_some()
}
fn part(f: impl Fn(StyleRefinement) -> StyleRefinement) -> Option<PartStyle> {
    Some(PartStyle(f(StyleRefinement::default()).into()))
}
/// Gaya bersama kedua tabel. size: ukuran huruf selnya.
fn styles(size: f64, line: f64, header: Band) -> DataTableStyles {
    let mut s = DataTableStyles::default();
    s.header = part(|s| s.bg(header.bg.unwrap_or(TILE)).border_b(p(1.0)).border_color(LINE));
    s.header_cell = part(|s| s.px(p(0.0)).py(p(0.0)));
    s.row = part(|s| s.group().border_b(p(1.0)).border_color(LINE2));
    s.row_hover = part(|s| s.bg(fade(WASH, 0.6, 0.6)));
    s.cell = part(|s| s.px(p(12.0)).py(p(0.0)).font_weight(FontWeight(450)).text_size(p(size)).line_height(p(line)).text_color(INK).font_family(SANS).tabular_nums());
    s
}
/// Isi sel yang digambar sendiri. Menutupi seluruh selnya supaya latarnya ikut berwarna.
fn cell(t: Text, bg: Option<AdaptiveColor>, right: bool) -> View {
    let v = row().size_full().px(p(12.0)).when_some(bg, |v, c| v.bg(c));
    let t = t.truncate().tabular_nums();
    if right { v.justify_end().child(t) } else { v.child(t) }
}
/// Lebar kolom ditambah bagiannya dari sisa tempat, sebanding dengan isinya, supaya tabelnya mengisi tempatnya.
fn fill(size: &[f64], w: f64) -> Vec<f64> {
    let all: f64 = size.iter().sum();
    let spare = w - all;
    if spare <= 0.0 || all <= 0.0 {
        return size.to_vec();
    }
    // Dibulatkan dari jumlahnya, supaya kolom terakhir selalu berakhir tepat di tepi.
    let mut at = 0.0;
    size.iter().map(|s| {
        let from = f64::round(at);
        at += s * w / all;
        at.round() - from
    }).collect()
}
fn columns(size: &[f64], right: &[bool]) -> Vec<DataTableColumn> {
    size.iter().zip(right).enumerate().map(|(i, (w, r))| {
        let mut c = DataTableColumn::default();
        c.key = i.to_string().into();
        c.width = Some(p(*w));
        c.min_width = Some(p(*w));
        c.max_width = Some(p(*w));
        c.align = if *r { DataTableAlign::End } else { DataTableAlign::Start };
        c
    }).collect()
}
fn bare() -> DataTableElement {
    data_table().row_selectable(false).column_selectable(false).resizable_columns(false).movable_columns(false).font_family(Some(SharedString::from(SANS))).bounces(false)
}

/// Ingat letak tetikusnya, karena tabel hanya menyebut baris dan kolom yang diklik.
fn follow(v: View, spot: Rc<Cell<(f64, f64)>>) -> View {
    v.on_mouse_move(move |e: &MouseEvent| spot.set((e.page_position.x.0 as f64, e.page_position.y.0 as f64 + 4.0)))
}

/// Urutan "2" sebelum "10", tanpa membedakan huruf besar dan kecil.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let run = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.next_if(char::is_ascii_digit) {
                        s.push(c);
                    }
                    s.trim_start_matches('0').to_string()
                };
                let (m, n) = (run(&mut x), run(&mut y));
                match m.len().cmp(&n.len()).then_with(|| m.cmp(&n)) {
                    Ordering::Equal => {}
                    o => return o,
                }
            }
            (Some(p), Some(q)) => {
                let low = |c: char| c.to_lowercase().next().unwrap_or(c);
                match (p.is_alphanumeric(), low(p)).cmp(&(q.is_alphanumeric(), low(q))) {
                    Ordering::Equal => {
                        x.next();
                        y.next();
                    }
                    o => return o,
                }
            }
        }
    }
}
/// Nilai kosong selalu di bawah, ke arah mana pun urutannya.
fn compare(a: &Value, b: &Value, c: &Col) -> Ordering {
    match (a, b) {
        (Value::String(a), Value::String(b)) if !c.is_num() => natural(a, b),
        _ => match (number(a), number(b)) {
            (Some(a), Some(b)) => a.total_cmp(&b),
            _ => by_value(a, b),
        },
    }
}
fn sorted(rows: &[Vec<Value>], i: usize, desc: bool, c: &Col) -> Vec<usize> {
    let mut at: Vec<usize> = (0..rows.len()).collect();
    at.sort_by(|&a, &b| {
        let (x, y) = (&rows[a][i], &rows[b][i]);
        match (x.is_null(), y.is_null()) {
            (false, false) if desc => compare(x, y, c).reverse(),
            (false, false) => compare(x, y, c),
            (a, b) => a.cmp(&b),
        }
    });
    at
}
/// Kolom yang tampil dan urutannya. Tanpa urutan sendiri, pembandingnya diletakkan persis di sebelah ukurannya.
fn shown(res: &Res, viz: &Value) -> Vec<usize> {
    let cols = &res.cols;
    let names = |k: &str| viz[k].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect::<Vec<_>>();
    let (hide, mut order) = (names("hide"), names("order"));
    let extra = |c: &Col| c.role("before") || c.role("change");
    if order.is_empty() {
        order = cols.iter().filter(|c| !extra(c)).flat_map(|c| std::iter::once(c).chain(cols.iter().filter(|o| extra(o) && o.of.as_ref() == Some(&c.name)))).map(|c| c.name.clone()).collect();
    }
    let mut at: Vec<usize> = (0..cols.len()).filter(|&i| !hide.contains(&cols[i].name)).collect();
    at.sort_by_key(|&i| (order.iter().position(|n| *n == cols[i].name).unwrap_or(usize::MAX), i));
    at
}

/// Yang bisa dilakukan di tabel halaman pertanyaan. acts: kosong untuk hasil SQL, yang pertanyaannya tidak bisa diubah dari tabelnya.
pub struct Hooks {
    pub acts: Option<Acts>,
    /// Lebar kolomnya diganti.
    pub wide: Rc<dyn Fn(&str, f64)>,
}
/// Menu judul kolom, klik sel, dan buka barisnya.
pub struct Acts {
    pub head: Rc<dyn Fn(usize, (f64, f64))>,
    /// Urutan sebuah kolom di pertanyaannya. true: dari yang terbesar.
    pub sort: Rc<dyn Fn(usize) -> Option<bool>>,
    pub cell: Rc<dyn Fn(usize, &[Value], (f64, f64))>,
    pub open: Option<Rc<dyn Fn(&[Value])>>,
}

#[derive(Clone, Copy)]
pub struct Band {
    pub bg: Option<AdaptiveColor>,
    pub ink: AdaptiveColor,
}
impl Band {
    fn new(c: &Chart, key: &str, ink: AdaptiveColor) -> Self {
        use crate::hue::{contrast, read, solid};
        let Some(rgb) = read(c.text(key)) else { return Self { bg: None, ink } };
        let text = if contrast(rgb, [255; 3]) >= 4.5 { [255; 3] } else { [0; 3] };
        Self { bg: Some(solid(rgb)), ink: solid(text) }
    }
    fn label(self, text: &str) -> Face {
        Face { bg: self.bg, ..plain(text, 650, self.ink) }
    }
}

/// Peringkat melekat pada baris asal. Nomor urut mengikuti posisi setelah diurutkan.
enum Numbers {
    None,
    Row,
    Rank(Vec<String>),
}
impl Numbers {
    fn new(c: &Chart) -> Self {
        match c.text("numberColumn") {
            "row" => Self::Row,
            "rank" => {
                let Some(i) = c.res.cols.iter().position(|col| col.name == c.text("rankBy")) else { return Self::None };
                let (rows, col) = (&c.res.rows, &c.res.cols[i]);
                let mut ranks = vec![String::new(); rows.len()];
                let mut previous = None;
                let mut rank = 0;
                let order = sorted(rows, i, !c.on("rankAscending", false), col);
                let filled = order.into_iter().filter(|&r| !rows[r][i].is_null() && rows[r][i].as_str().is_none_or(|s| !s.trim().is_empty()));
                for (pos, r) in filled.enumerate() {
                    let value = &rows[r][i];
                    if previous.is_none_or(|v| compare(v, value, col) != Ordering::Equal) {
                        rank = pos + 1;
                    }
                    ranks[r] = rank.to_string();
                    previous = Some(value);
                }
                Self::Rank(ranks)
            }
            _ => Self::None,
        }
    }
    fn text(&self, pos: usize, original: usize) -> String {
        match self {
            Self::None => String::new(),
            Self::Row => (pos + 1).to_string(),
            Self::Rank(ranks) => ranks[original].clone(),
        }
    }
    fn width(&self, rows: usize) -> f64 {
        if matches!(self, Self::None) { 0.0 } else { (24.0 + 9.0 * rows.to_string().len() as f64).max(44.0) }
    }
}

pub fn can_total(col: &Col) -> bool {
    col.is_num() && col.bucket.is_none() && col.bin_width.is_none()
}

// SQL dan hasil lama bisa tidak punya informasi tentang hitungan asalnya.
fn non_additive_name(name: &str) -> bool {
    let normalized = name.to_snake_case();
    let mut words = normalized.split('_').peekable();
    while let Some(word) = words.next() {
        if word == "no" && words.peek() != Some(&"of") {
            return true;
        }
        if matches!(word,
            "id" | "code" | "kode" | "kd" | "nomor" | "nip" | "npwp" | "year" | "tahun" | "month" | "bulan" |
            "avg" | "average" | "mean" | "median" | "min" | "max" | "stddev" | "distinct" | "ratio" |
            "rate" | "pct" | "percent" | "percentage" | "persen" | "score" | "rating" | "skor")
        {
            return true;
        }
    }
    name.contains('%')
}

fn automatic_sum(c: &Chart, i: usize) -> bool {
    let col = &c.res.cols[i];
    let fmt = c.opts.fmt(col);
    if is_key(col) || col.means("percent") || is_pct(col, fmt) {
        return false;
    }
    if col.role("metric") {
        return additive(&c.ask, &c.res.cols, i);
    }
    if col.role("dim") || extra(col) || col.means("score") || fmt.suffix.contains('%') {
        return false;
    }
    col.auto_sum.unwrap_or_else(|| {
        !["id", "code", "year"].iter().any(|s| col.means(s))
            && !non_additive_name(&col.name) && !non_additive_name(&col.label)
    })
}

fn totals(c: &Chart, vis: &[usize]) -> Vec<String> {
    if !c.on("totalRow", false) || c.res.rows.is_empty() {
        return Vec::new();
    }
    vis.iter().enumerate().map(|(k, &i)| {
        let col = &c.res.cols[i];
        if !can_total(col) {
            return if k == 0 && !col.is_num() { "Total".into() } else { String::new() };
        }
        let average = match c.viz["formats"][&col.name]["total"].as_str() {
            Some("none") => return String::new(),
            Some("average") => true,
            Some("sum") => false,
            _ if automatic_sum(c, i) => false,
            _ => return String::new(),
        };
        let mut count = 0usize;
        let mut sum = 0.0;
        for value in c.res.rows.iter().filter_map(|row| number(&row[i])) {
            count += 1;
            sum += value;
        }
        if count == 0 {
            return String::new();
        }
        let value = if average { sum / count as f64 } else { sum };
        show(&Value::from(value), col, c.opts.fmt(col))
    }).collect()
}

/// Susunan kolom sebuah tabel yang mengisi tempat selebar w.
struct Plan {
    numbers: Numbers,
    foot: Vec<String>,
    /// Kolom hasil yang tampil, menurut urutan tampilnya.
    vis: Vec<usize>,
    titles: Vec<String>,
    rules: Vec<Vec<Value>>,
    size: Vec<f64>,
    right: Vec<bool>,
}
impl Plan {
    fn new(c: &Chart, w: f64) -> Plan {
        let res = &c.res;
        let vis = shown(res, &c.viz);
        let numbers = Numbers::new(c);
        let foot = totals(c, &vis);
        let titles: Vec<String> = vis.iter().map(|&i| c.viz["formats"][&res.cols[i].name]["title"].as_str().filter(|s| !s.is_empty()).unwrap_or(&res.cols[i].label).to_string()).collect();
        let rules: Vec<Vec<Value>> = vis.iter().map(|&i| c.viz["rules"].as_array().into_iter().flatten().filter(|r| r["col"].as_str() == Some(&res.cols[i].name) && rules::ready(r, &res.cols[i])).cloned().collect()).collect();
        // Lebar kolom dikira dari isi 80 baris pertama. Sel berwarna ditebalkan, jadi butuh tempat lebih.
        let fit: Vec<f64> = vis.iter().enumerate().map(|(k, &i)| {
            let col = &res.cols[i];
            if let Some(w) = c.viz["widths"][&col.name].as_f64() {
                return w;
            }
            let (f, weight) = (c.opts.fmt(col), if rules[k].is_empty() { 450 } else { 600 });
            let cells = res.rows.iter().take(80).filter(|r| !r[i].is_null()).map(|r| wide(&show(&r[i], col, f).chars().take(80).collect::<String>(), weight, 13.0) + if col.role("change") { 42.0 } else { 28.0 });
            let total = foot.get(k).map_or(0.0, |t| wide(t, 650, 13.0) + 24.0);
            cells.fold(wide(&titles[k], 650, 12.5) + 28.0, f64::max).max(total).clamp(64.0, 320.0).round()
        }).collect();
        let right = vis.iter().map(|&i| right(&res.cols[i], c.opts.fmt(&res.cols[i]))).collect();
        Plan { size: fill(&fit, w - numbers.width(res.rows.len())), vis, titles, rules, right, numbers, foot }
    }
    fn display(&self, c: &Chart) -> (Vec<f64>, Vec<String>, Vec<bool>, Vec<String>) {
        let (mut size, mut titles, mut right, mut foot) = (self.size.clone(), self.titles.clone(), self.right.clone(), self.foot.clone());
        let width = self.numbers.width(c.res.rows.len());
        if width > 0.0 {
            size.insert(0, width);
            titles.insert(0, "#".into());
            right.insert(0, true);
            if !foot.is_empty() {
                foot.insert(0, String::new());
            }
        }
        (size, titles, right, foot)
    }
    fn face(&self, c: &Chart, k: usize, pos: usize, r: usize) -> Face {
        let offset = usize::from(!matches!(self.numbers, Numbers::None));
        let Some(k) = k.checked_sub(offset) else { return plain(&self.numbers.text(pos, r), 450, INK2) };
        let i = self.vis[k];
        face(c, i, &c.res.rows[r][i], &self.rules[k])
    }
}
/// Rupa isi satu sel: tulisan, tebal, warna, latar, dan panah di depannya.
#[derive(Clone)]
pub struct Face {
    pub text: String,
    pub weight: u16,
    pub ink: AdaptiveColor,
    pub bg: Option<AdaptiveColor>,
    pub sign: &'static str,
    /// Warna yang dipilih pengguna dipakai juga di slide.
    pub custom: bool,
}
fn face(c: &Chart, i: usize, v: &Value, rules: &[Value]) -> Face {
    let col = &c.res.cols[i];
    let f = c.opts.fmt(col);
    let tone = rules.iter().find(|r| rules::fits(r, v, col)).and_then(|r| rules::tone(r["tone"].as_str()?));
    let one = |text: String, weight: u16, ink: AdaptiveColor| Face { text, weight: if tone.is_some() { 600 } else { weight }, ink: tone.map_or(ink, |t| t.1), bg: tone.map(|t| t.0), sign: "", custom: false };
    if v.is_null() {
        return one(NONE.into(), 450, INK3);
    }
    if col.role("change") && is_pct(col, f) {
        let n = number(v).unwrap_or(0.0);
        let ink = match verdict(Some(n), c.text("good") == "down") {
            Mood::Flat => INK,
            m => mood_colors(m).1,
        };
        return Face { sign: crate::format::grew_mark(n), ..one(show(&Value::from(n.abs()), col, f), 600, ink) };
    }
    let t = show(v, col, f);
    if v.is_boolean() || col.ty == "bool" {
        return if t == "Yes" { one(t, 600, GOOD) } else { one(t, 450, INK2) };
    }
    let link = link(col, v).is_some();
    one(t, 450, if link { LINK } else { INK })
}
/// Alamat yang dibuka kalau selnya diklik.
fn link(col: &Col, v: &Value) -> Option<String> {
    let raw = v.as_str().filter(|s| !s.is_empty())?;
    if col.means("url") && (raw.starts_with("http://") || raw.starts_with("https://")) {
        return Some(raw.into());
    }
    col.means("email").then(|| format!("mailto:{raw}"))
}

fn scrolled(sh: Shell, seen: Seen, e: &DataTableEvent) {
    if let DataTableEvent::Scroll(at, ..) = e {
        seen.at.set((at.x.0 as f64, at.y.0 as f64));
        sh.hint.set(None);
    }
}

fn footer(foot: &[String], widths: &[Signal<f64>], align: &[bool], band: Band, w: f64, seen: Seen, fixed: bool) -> View {
    let bg = band.bg.unwrap_or(TILE);
    let one = |k: usize| {
        let width = widths[k];
        view().w(move || p(width.get())).h(p(TALL - 1.0)).flex_none().bg(bg)
            .child(cell(say(foot[k].clone(), 650, 13.0, 33.5).text_color(band.ink), None, align[k]))
    };
    view().w(p(w)).h(p(TALL)).flex_none().border_t(p(1.0)).border_color(LINE).bg(bg).overflow_hidden()
        .child(row().absolute().top(p(0.0)).left(move || p(-seen.at.get().0)).children((0..foot.len()).map(one)))
        .when(fixed, |v| v.child(view().absolute().top(p(0.0)).left(p(0.0)).child(one(0))))
}

fn partial(c: &Chart) -> Option<String> {
    (c.res.truncated && (c.on("totalRow", false) || c.text("numberColumn") == "rank"))
        .then(|| format!("Based on the first {} rows", num(c.res.rows.len() as f64, 0, 0)))
}

fn table_notes(c: &Chart, vis: &[usize], foot: &[String], editor: bool, width: f64) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(text) = partial(c) {
        let rows = num(c.res.rows.len() as f64, 0, 0);
        notes.push(if wide(&text, 450, 12.5) + 24.0 <= width { text } else { format!("First {rows} rows") });
    }
    if editor && !foot.is_empty() && vis.iter().any(|&i| can_total(&c.res.cols[i]))
        && foot.iter().all(|value| value.is_empty() || value == "Total")
    {
        notes.push("Set totals in Display → Value format".into());
    }
    notes
}

/// Tabel biasa. Klik judul kolom mengurutkan hasilnya di layar, kecuali kalau ada kaitnya.
pub fn table(sh: Shell, c: &Rc<Chart>, w: f64, h: f64, click: Option<Click>, hooks: Option<Hooks>, seen: Seen) -> View {
    let (acts, sized) = hooks.map_or((None, None), |h| (h.acts.map(Rc::new), Some(h.wide)));
    let free = sized.is_some();
    // Kolom kecil di paling kiri untuk membuka satu baris.
    let lead = acts.as_ref().is_some_and(|h| h.open.is_some()) as usize;
    let (res, size) = (c.res.clone(), 12.5);
    let Plan { vis, titles, rules, size: wide_, right: align, numbers, mut foot } = Plan::new(c, w - lead as f64 * LEAD);
    let notes = table_notes(c, &vis, &foot, free, w);
    let header = Band::new(c, "headerColor", INK);
    let width = numbers.width(res.rows.len());
    let offset = lead + usize::from(width > 0.0);
    let mut cols = columns(&wide_, &align);
    let own = seen.sort;
    own.set(None);
    seen.at.set((0.0, 0.0));
    let order = {
        let (res, vis) = (res.clone(), vis.clone());
        computed(move || Rc::new(match own.get() {
            Some((k, desc)) => sorted(&res.rows, vis[k], desc, &res.cols[vis[k]]),
            None => (0..res.rows.len()).collect::<Vec<_>>(),
        }))
    };
    for (k, &i) in vis.iter().enumerate() {
        let col = &res.cols[i];
        let special = col.role("change") || col.ty == "bool" || !rules[k].is_empty() || col.means("url") || col.means("email") || res.rows.iter().any(|r| r[i].is_null());
        if !special {
            continue;
        }
        let (chart, rules, end) = (c.clone(), rules[k].clone(), align[k]);
        cols[k].cell_class = Some("p-0".into());
        cols[k].render_cell = Some(Renderer::new(move |at: &DataTableCell| {
            let Some(v) = order.with(|o| o.get(at.row as usize).map(|&r| chart.res.rows[r][i].clone())) else { return view() };
            let f = face(&chart, i, &v, &rules);
            let t = say(f.text, f.weight, size, 33.0).text_color(f.ink);
            if !f.sign.is_empty() {
                return row().size_full().px(p(12.0)).justify_end().gap(p(2.0)).text_color(f.ink).when_some(f.bg, |v, c| v.bg(c)).child(icon_bold(f.sign, 12.0)).child(t.tabular_nums());
            }
            match link(&chart.res.cols[i], &v) {
                Some(to) => cell(t.cursor_pointer().on_press(move || drop(open_url(to.clone()))), f.bg, end),
                None => cell(t, f.bg, end),
            }
        }));
    }
    if free {
        for c in &mut cols {
            (c.min_width, c.max_width) = (Some(p(48.0)), Some(p(1200.0)));
        }
    }
    if width > 0.0 {
        let mut col = columns(&[width], &[true]).remove(0);
        col.key = "number".into();
        col.resizable = Some(false);
        col.cell_class = Some("p-0".into());
        col.render_cell = Some(Renderer::new(move |at: &DataTableCell| {
            let pos = at.row as usize;
            let text = order.with(|o| o.get(pos).map(|&r| numbers.text(pos, r))).unwrap_or_default();
            cell(say(text, 450, size, 33.0).text_color(INK2), None, true)
        }));
        cols.insert(0, col);
    }
    if lead > 0 {
        let mut c = columns(&[LEAD], &[false]).remove(0);
        c.key = "lead".into();
        c.resizable = Some(false);
        c.cell_class = Some("p-0".into());
        // Tombolnya baru terlihat di baris yang ditunjuk.
        c.render_cell = Some(Renderer::new(move |_: &DataTableCell| row().size_full().justify_center().text_color(INK3).cursor_pointer().soft().opacity(0.0).group_hover(|s| s.opacity(1.0)).hover(|s| s.text_color(LINK)).accessible(true).label("Open row").child(icon("expand", 13.0))));
        cols.insert(0, c);
    }
    let data = {
        let (chart, vis) = (c.clone(), vis.clone());
        move || order.with(|o| vis.iter().enumerate().fold(DataTableRows::new(o.len()), |d, (k, &i)| {
            let col = &chart.res.cols[i];
            let f = chart.opts.fmt(col);
            d.texts(&k.to_string(), o.iter().map(|&r| show(&chart.res.rows[r][i], col, f)).collect::<Vec<_>>())
        }))
    };
    let heads: Rc<Vec<(String, bool, bool)>> = Rc::new(vis.iter().zip(&align).zip(titles).map(|((&i, r), t)| (t, *r, res.cols[i].is_num())).collect());
    let presses = heads.clone();
    let none = res.rows.is_empty();
    let (chart, spot) = (c.clone(), Rc::new(Cell::new((0.0, 0.0))));
    let (at, tip) = (spot.clone(), spot.clone());
    let (marks, on, heads_at) = (acts.clone(), acts.clone(), vis.clone());
    let (names, sorts) = (vis.iter().map(|&i| res.cols[i].name.clone()).collect::<Vec<_>>(), vis.clone());
    let hot = click.is_some() || acts.is_some();
    let press = hot.then_some(move |e: &DataTablePress| {
        let (Some(r), Some(k)) = (order.with_untracked(|o| o.get(e.row as usize).copied()), e.column.map(|k| k as usize)) else { return };
        let (cols, row) = (&chart.res.cols, &chart.res.rows[r]);
        if k < lead {
            if let Some(open) = on.as_ref().and_then(|h| h.open.as_ref()) {
                open(row);
            }
            return;
        }
        let Some(&i) = k.checked_sub(offset).and_then(|k| vis.get(k)) else { return };
        if let Some(h) = &on {
            return (h.cell)(i, row, at.get());
        }
        let Some(click) = &click else { return };
        let dims = (0..cols.len()).filter(|&i| cols[i].role("dim")).map(|i| (i, row[i].clone())).collect();
        click(&Dot { dims, metric: cols[i].role("metric").then(|| (i, number(&row[i]))) }, Some(row), at.get());
    });
    let mut widths = Vec::new();
    let low = (!foot.is_empty()).then(|| {
        foot.splice(..0, std::iter::repeat_n(String::new(), offset));
        widths = (lead > 0).then_some(LEAD).into_iter().chain((width > 0.0).then_some(width)).chain(wide_).map(signal).collect();
        let mut right = vec![false; offset];
        right.extend(align);
        footer(&foot, &widths, &right, Band::new(c, "totalColor", INK), w, seen, false)
    });
    let body = h - if low.is_some() { TALL } else { 0.0 } - 26.0 * notes.len() as f64;
    follow(view(), spot).w(p(w)).h(p(h)).child(
        bare().when_some(press, |v, press| v.on_row_press(press)).w(p(w)).h(p(body.max(HEAD))).row_height(p(ROW)).header_height(Some(p(HEAD))).font_size(p(size)).styles(styles(size, 33.0, header)).columns(cols).data(data)
            .resizable_columns(free)
            .on_column_resize(move |e: &DataTableEvent| {
                let DataTableEvent::ColumnResize(key, w) = e else { return };
                if let Some(width) = key.parse::<usize>().ok().and_then(|k| widths.get(offset + k)) {
                    width.set(w.0 as f64);
                }
                if let (Some(wide), Some(name)) = (&sized, key.parse::<usize>().ok().and_then(|k| names.get(k))) {
                    wide(name, w.0 as f64);
                }
            })
            .render_header_cell(move |at: &DataTableHeaderCell| {
                let Some(k) = (at.column as usize).checked_sub(offset) else {
                    let label = if at.column as usize == lead { "#" } else { "" };
                    return cell(say(label, 650, 12.5, 34.0).text_color(header.ink), header.bg, true);
                };
                let (t, right, _) = heads[k].clone();
                let sort = marks.as_ref().map(|h| (h.sort)(sorts[k]));
                row().size_full().px(p(12.0)).pb(p(1.0)).gap(p(6.0)).cursor_pointer().when_some(header.bg, |v, bg| v.bg(bg))
                    .when(header.bg.is_none(), |v| v.hover(|s| s.bg(WASH))).when(right, |v| v.justify_end())
                    .child(say(t, 650, 12.5, 34.0).text_color(header.ink).truncate().flex_shrink(1.0))
                    .child(dynamic(move || sort.unwrap_or_else(|| own.get().filter(|o| o.0 == k).map(|o| o.1)).map(|desc| icon(if desc { "arrowDown" } else { "arrowUp" }, 12.0).text_color(header.bg.map_or(INK3, |_| header.ink)))))
            })
            .on_column_press(move |e: &DataTableColumnPress| {
                let Some(k) = (e.column as usize).checked_sub(offset) else { return };
                if let Some(h) = &acts {
                    return (h.head)(heads_at[k], tip.get());
                }
                let first = presses[k].2;
                own.update(|o| *o = match *o {
                    Some((at, desc)) if at == k => (desc == first).then_some((k, !desc)),
                    _ => Some((k, first)),
                });
            })
            .on_scroll(move |e: &DataTableEvent| scrolled(sh, seen, e)),
    ).when_some(low, |v, b| v.child(b))
        .children(notes.into_iter().map(|t| say(t, 450, 12.5, 19.5).px(p(12.0)).text_color(INK2)))
        .when(none, |v| v.child(row().absolute().left(p(0.0)).right(p(0.0)).top(p(HEAD + 34.0)).justify_center().child(say("No matching rows.", 450, 13.0, 19.5).text_color(INK2))))
}

// Tabel silang

const MOST_ROWS: usize = 1000;
const MOST_COLS: usize = 200;
const TALL: f64 = 34.5;
/// Tinggi kepala tabel silang.
const TOP: f64 = 33.75;

/// Tinggi tiap baris kepala tambahan, untuk nama kelompok di atas nama ukurannya.
const LEVEL: f64 = 24.0;

struct Line {
    keys: Vec<Value>,
    /// Menurut nomor kolom nilainya.
    cells: HashMap<usize, Option<f64>>,
    /// Jumlah tiap ukuran di baris ini.
    sums: Vec<f64>,
}
/// Satu ukuran atau lebih menurut beberapa kelompok. Setiap kepala punya satu kolom untuk tiap ukuran.
struct Cross {
    rows: Vec<usize>,
    cols: Vec<usize>,
    vals: Vec<usize>,
    heads: Vec<Vec<Value>>,
    /// Baris yang namanya tidak lengkap adalah jumlah semua baris dengan awal nama yang sama.
    lines: Vec<Line>,
    /// Banyaknya baris selain jumlah.
    all: usize,
    /// Jumlah tiap kolom nilai.
    sums: Vec<f64>,
    /// Nilai terkecil dan terbesar tiap ukuran.
    span: Vec<(f64, f64)>,
}
impl Cross {
    fn new(c: &Chart) -> Cross {
        let ((rows, cols), mut vals) = (c.cross(), c.measures());
        if vals.is_empty() {
            vals.push(c.pick.ys.first().copied().unwrap_or(0));
        }
        let w = vals.len();
        let (mut at_head, mut at_line) = (HashMap::new(), HashMap::new());
        let (mut heads, mut lines) = (Vec::<Vec<Value>>::new(), Vec::<Line>::new());
        let mut span = vec![(f64::INFINITY, f64::NEG_INFINITY); w];
        let key = |r: &[Value], at: &[usize]| at.iter().map(|&i| key_of(&r[i])).collect::<Vec<_>>();
        for r in &c.res.rows {
            let h = *at_head.entry(key(r, &cols)).or_insert_with(|| {
                heads.push(cols.iter().map(|&i| r[i].clone()).collect());
                heads.len() - 1
            });
            let l = *at_line.entry(key(r, &rows)).or_insert_with(|| {
                lines.push(Line { keys: rows.iter().map(|&i| r[i].clone()).collect(), cells: HashMap::new(), sums: vec![0.0; w] });
                lines.len() - 1
            });
            for (k, &i) in vals.iter().enumerate() {
                let v = number(&r[i]);
                lines[l].cells.insert(h * w + k, v);
                lines[l].sums[k] += v.unwrap_or(0.0);
                if let Some(v) = v {
                    span[k] = (span[k].0.min(v), span[k].1.max(v));
                }
            }
        }
        // Kolomnya diurutkan, jadi nomor kolom di tiap baris ikut diterjemahkan.
        let by = |a: &[Value], b: &[Value], at: &[usize]| at.iter().enumerate().map(|(k, &i)| match (a[k].is_null(), b[k].is_null()) {
            (false, false) => compare(&a[k], &b[k], &c.res.cols[i]),
            (a, b) => a.cmp(&b),
        }).find(|o| o.is_ne()).unwrap_or(Ordering::Equal);
        let mut order: Vec<usize> = (0..heads.len()).collect();
        order.sort_by(|&a, &b| by(&heads[a], &heads[b], &cols));
        let now: HashMap<usize, usize> = order.iter().enumerate().map(|(n, &o)| (o, n)).collect();
        let mut sums = vec![0.0; heads.len() * w];
        for l in &mut lines {
            l.cells = l.cells.drain().map(|(k, v)| (now[&(k / w)] * w + k % w, v)).collect();
            for (k, v) in &l.cells {
                sums[*k] += v.unwrap_or(0.0);
            }
        }
        lines.sort_by(|a, b| by(&a.keys, &b.keys, &rows));
        Cross { heads: order.iter().map(|&o| heads[o].clone()).collect(), all: lines.len(), rows, cols, vals, lines, sums, span }
    }
    /// Tambahkan jumlah tiap kelompok di bawah baris-barisnya, kecuali yang hanya mengulang angka di dekatnya.
    fn add_up(&mut self) {
        let (w, deep) = (self.vals.len(), self.rows.len().saturating_sub(1));
        // Jumlah yang sedang berjalan di tiap tingkat, dan banyaknya baris yang sudah masuk.
        let mut open: Vec<(Line, usize)> = Vec::new();
        let mut rest = std::mem::take(&mut self.lines).into_iter().peekable();
        while let Some(l) = rest.next() {
            for at in open.len()..deep {
                open.push((Line { keys: l.keys[..=at].to_vec(), cells: HashMap::new(), sums: vec![0.0; w] }, 0));
            }
            for (sum, n) in &mut open {
                *n += 1;
                for (k, v) in l.cells.iter().filter_map(|(k, v)| Some((*k, (*v)?))) {
                    *sum.cells.entry(k).or_default().get_or_insert(0.0) += v;
                }
                sum.sums.iter_mut().zip(&l.sums).for_each(|(a, b)| *a += b);
            }
            self.lines.push(l);
            let next = rest.peek();
            let done = |sum: &Line| next.is_none_or(|l| l.keys[..sum.keys.len()] != sum.keys[..]);
            while let Some((sum, n)) = open.pop_if(|(sum, _)| done(sum)) {
                let again = open.last().is_some_and(|(up, m)| *m == n && done(up));
                if n > 1 && !again {
                    self.lines.push(sum);
                }
            }
        }
    }
    fn is_sum(&self, r: usize) -> bool {
        self.lines[r].keys.len() < self.rows.len()
    }
}

pub fn pivot_totals(c: &Chart) -> (bool, bool) {
    if c.res.rows.is_empty() || !c.measures().iter().any(|&i| c.viz["totals"].as_bool().unwrap_or(additive(&c.ask, &c.res.cols, i))) {
        return (false, false);
    }
    let mut x = Cross::new(c);
    let total = !x.cols.is_empty() || !x.rows.is_empty() && x.all > 1;
    if x.rows.len() > 1 && c.on("subtotals", true) {
        x.add_up();
    }
    (total, x.lines.len() > x.all)
}

/// Isi tabel silang yang siap ditulis, dan lebar kolomnya di tempat selebar w.
struct Weave {
    x: Cross,
    heat: bool,
    header: Band,
    total: Band,
    subtotal: Band,
    /// Banyaknya kolom nama di kiri, baris, dan kolom nilai yang tampil.
    side: usize,
    n: usize,
    m: usize,
    /// Tulisan kepala tiap kolom, dari atas ke bawah.
    titles: Vec<Vec<String>>,
    texts: Vec<Vec<String>>,
    /// Baris jumlah. Kosong kalau tidak ada nilai yang boleh dijumlahkan.
    foot: Vec<String>,
    size: Vec<f64>,
}
impl Weave {
    fn new(c: &Rc<Chart>, w: f64) -> Weave {
        let mut x = Cross::new(c);
        let (cols, each) = (&c.res.cols, x.vals.len());
        // Ukuran yang boleh dijumlahkan, menurut urutannya.
        let adds: Vec<bool> = x.vals.iter().map(|&i| c.viz["totals"].as_bool().unwrap_or(additive(&c.ask, cols, i))).collect();
        let (heat, side) = (c.on("heat", true), x.rows.len());
        let full: Vec<f64> = (0..each).map(|k| x.lines.iter().map(|l| l.sums[k]).sum()).collect();
        if c.on("subtotals", true) && adds.contains(&true) {
            x.add_up();
        }
        let (n, m) = (x.lines.len().min(MOST_ROWS), x.heads.len().min((MOST_COLS / each).max(1)) * each);
        let named = |v: &Value, i: usize| if v.is_null() { "(empty)".into() } else { show(v, &cols[i], &Fmt::default()) };
        let told = |v: f64, k: usize| show(&Value::from(v), &cols[x.vals[k]], c.opts.fmt(&cols[x.vals[k]]));
        // Jumlah tiap baris hanya berguna kalau nilainya memang terbagi ke beberapa kolom.
        let ends: Vec<usize> = (0..each).filter(|&k| adds[k] && !x.cols.is_empty()).collect();
        let measure = each > 1 || x.cols.is_empty();
        let tall = x.cols.len() + usize::from(measure);
        let low = |t: String| (1..tall).map(|_| String::new()).chain([t]).collect::<Vec<_>>();
        let mut titles: Vec<Vec<String>> = x.rows.iter().map(|&i| low(cols[i].label.clone())).collect();
        titles.extend((0..m).map(|k| {
            let (h, last) = (&x.heads[k / each], k.checked_sub(1).map(|k| &x.heads[k / each]));
            let mut t: Vec<String> = h.iter().enumerate().map(|(l, v)| {
                // Nama kelompok yang sama dengan kolom di kirinya tidak ditulis lagi, kecuali di baris kepala yang terakhir.
                let same = l + 1 < tall && last.is_some_and(|last| last[..=l] == h[..=l]);
                if same { String::new() } else { named(v, x.cols[l]) }
            }).collect();
            t.extend(measure.then(|| cols[x.vals[k % each]].label.clone()));
            t
        }));
        titles.extend(ends.iter().enumerate().map(|(n, &k)| {
            if !measure {
                return low("Total".into());
            }
            let mut t = low(cols[x.vals[k]].label.clone());
            if n == 0 {
                t[0] = "Total".into();
            }
            t
        }));
        // Nama yang sama dengan baris di atasnya tidak ditulis lagi, kecuali di kolom nama yang terakhir.
        let text = |r: usize, k: usize| -> String {
            let l = &x.lines[r];
            if k < side {
                let same = k + 1 < side && r > 0 && l.keys.get(..=k).is_some_and(|now| x.lines[r - 1].keys.get(..=k) == Some(now));
                match l.keys.get(k) {
                    Some(v) if x.is_sum(r) && k + 1 == l.keys.len() => format!("{} total", named(v, x.rows[k])),
                    Some(v) if !same => named(v, x.rows[k]),
                    _ => String::new(),
                }
            } else if k < side + m && x.is_sum(r) && !adds[(k - side) % each] {
                String::new()
            } else if k < side + m {
                l.cells.get(&(k - side)).copied().flatten().map_or(NONE.into(), |v| told(v, (k - side) % each))
            } else {
                let k = ends[k - side - m];
                told(l.sums[k], k)
            }
        };
        let texts: Vec<Vec<String>> = (0..titles.len()).map(|k| (0..n).map(|r| text(r, k)).collect()).collect();
        let foot: Vec<String> = if side > 0 && adds.contains(&true) && x.all > 1 {
            (0..titles.len()).map(|k| if k == 0 {
                "Total".into()
            } else if k < side || k < side + m && !adds[(k - side) % each] {
                String::new()
            } else if k < side + m {
                told(x.sums[k - side], (k - side) % each)
            } else {
                let k = ends[k - side - m];
                told(full[k], k)
            }).collect()
        } else {
            Vec::new()
        };
        let header = Band::new(c, "headerColor", INK);
        let total = Band::new(c, "totalColor", INK);
        let subtotal = Band::new(c, "subtotalColor", INK);
        let mut made = Weave { x, heat, side, n, m, titles, texts, foot, size: Vec::new(), header, total, subtotal };
        let fit: Vec<f64> = made.titles.iter().enumerate().map(|(k, t)| {
            let head = t.iter().map(|t| wide(t, 650, 12.5)).fold(0.0, f64::max);
            let long = made.texts[k].iter().enumerate().take(200).map(|(r, t)| wide(t, made.weight(r, k), 13.0)).fold(head, f64::max);
            long.max(made.foot.get(k).map_or(0.0, |t| wide(t, 650, 13.0))) + 24.0
        }).collect();
        made.size = fill(&fit, w);
        made
    }
    fn weight(&self, r: usize, k: usize) -> u16 {
        if self.x.is_sum(r) { 650 } else if k < self.side { 600 } else if k < self.side + self.m { 450 } else { 650 }
    }
    /// Baris terakhir dengan nama yang sama di kolom pertama, atau yang terakhir sebelum jumlahnya.
    fn ends(&self, r: usize) -> bool {
        let l = &self.x.lines;
        self.side < 2 || r + 1 >= self.n || l[r + 1].keys.len() == 1 || l[r].keys[0] != l[r + 1].keys[0]
    }
    /// Baris jumlah punya latar sendiri, mulai dari kolom namanya.
    fn tinted(&self, r: usize, k: usize) -> bool {
        self.x.is_sum(r) && k + 1 >= self.x.lines[r].keys.len()
    }
    fn band(&self, r: usize, k: usize) -> Option<Band> {
        if self.tinted(r, k) && self.subtotal.bg.is_some() {
            Some(self.subtotal)
        } else if k >= self.side + self.m && self.total.bg.is_some() {
            Some(self.total)
        } else {
            None
        }
    }
    /// Tinggi seluruh kepalanya.
    fn top(&self) -> f64 {
        TOP + (self.titles.first().map_or(1, Vec::len) - 1) as f64 * LEVEL
    }
    /// Nama kelompok berdiri di kiri kolom-kolomnya. Yang paling bawah rata kanan seperti nilainya.
    fn right(&self, k: usize, level: usize) -> bool {
        k >= self.side && level + 1 == self.titles[k].len()
    }
    /// Latar dan warna tulisan sebuah nilai.
    fn wash(&self, r: usize, k: usize) -> (Option<AdaptiveColor>, AdaptiveColor) {
        if let Some(band) = self.band(r, k) {
            return (band.bg, band.ink);
        }
        if self.x.is_sum(r) {
            return (self.tinted(r, k).then_some(SUM), INK);
        }
        if k < self.side || k >= self.side + self.m {
            return (None, INK);
        }
        let Some(v) = self.x.lines[r].cells.get(&(k - self.side)).copied().flatten() else { return (None, INK3) };
        let (lo, hi) = self.x.span[(k - self.side) % self.x.vals.len()];
        let a = (0.04 + (v - lo) / (hi - lo) * 0.34) as f32;
        ((self.heat && hi > lo).then(|| fade(SERIES[0], a, a)), INK)
    }
    /// Banyaknya baris selain jumlah di antara n baris pertama.
    fn real(&self, n: usize) -> usize {
        (0..n).filter(|&r| !self.x.is_sum(r)).count()
    }
    fn cut(&self) -> Option<String> {
        let x = &self.x;
        let all = x.heads.len() * x.vals.len();
        (all > self.m || x.lines.len() > MOST_ROWS).then(|| format!("Showing {} of {} rows and {} of {} columns.", num(self.real(self.n) as f64, 0, 0), num(x.all as f64, 0, 0), num(self.m as f64, 0, 0), num(all as f64, 0, 0)))
    }
}

/// Tabel silang. Jumlahnya hanya ditulis kalau nilainya memang boleh dijumlahkan.
pub fn pivot(sh: Shell, c: &Rc<Chart>, w: f64, h: f64, click: Option<Click>, seen: Seen) -> View {
    let t = Rc::new(Weave::new(c, w));
    let (side, n, m) = (t.side, t.n, t.m);
    let size = t.size.clone();
    let align: Vec<bool> = (0..size.len()).map(|k| k >= side).collect();
    seen.at.set((0.0, 0.0));
    let mut made = columns(&size, &align);
    for (k, col) in made.iter_mut().enumerate() {
        col.fixed = (k == 0 && side > 0).into();
        if k < side || k >= side + m {
            col.cell_class = Some("p-0".into());
            let t = t.clone();
            col.render_cell = Some(Renderer::new(move |at: &DataTableCell| {
                let r = at.row as usize;
                let sum = t.tinted(r, k);
                let (bg, ink) = t.wash(r, k);
                let v = cell(say(at.text.clone(), t.weight(r, k), 13.0, 33.5).text_color(ink), bg.or((k == 0).then_some(TILE)), k >= side);
                // Latar yang tidak tembus menutupi garis barisnya, jadi garisnya digambar lagi. Di kolom yang diam hanya di akhir tiap kelompok.
                v.when(k == 0 || bg.is_some(), |v| v.border_b(p(1.0)).border_b_color(if k > 0 || sum || t.ends(r) { LINE2 } else { TILE }))
            }));
        } else if t.heat || t.x.lines.len() > t.x.all || t.x.lines[..n].iter().any(|l| l.cells.get(&(k - side)).copied().flatten().is_none()) {
            let t = t.clone();
            col.cell_class = Some("p-0".into());
            col.render_cell = Some(Renderer::new(move |at: &DataTableCell| {
                let r = at.row as usize;
                let (bg, ink) = t.wash(r, k);
                cell(say(at.text.clone(), t.weight(r, k), 13.0, 33.5).text_color(ink), bg, true).when(t.x.is_sum(r), |v| v.border_b(p(1.0)).border_b_color(LINE2))
            }));
        }
    }
    let data = t.texts.iter().enumerate().fold(DataTableRows::new(n), |d, (k, t)| d.texts(&k.to_string(), t.clone()));
    let (cut, show_foot) = (t.cut(), !t.foot.is_empty());
    let foot_h = if show_foot { TALL } else { 0.0 };
    let top = t.top();
    let body = (top + n as f64 * TALL).min(h - foot_h - if cut.is_some() { 40.0 } else { 0.0 }).max(top);
    let low = show_foot.then(|| footer(&t.foot, &size.into_iter().map(signal).collect::<Vec<_>>(), &align, t.total, w, seen, true));
    let spot = Rc::new(Cell::new((0.0, 0.0)));
    let (t2, at) = (t.clone(), spot.clone());
    let press = click.map(|click| move |e: &DataTablePress| {
        let x2 = &t2.x;
        let (Some(l), Some(k)) = (x2.lines.get(e.row as usize), e.column.map(|k| k as usize)) else { return };
        let Some(k) = k.checked_sub(side).filter(|k| *k < m) else { return };
        let (head, val) = (&x2.heads[k / x2.vals.len()], x2.vals[k % x2.vals.len()]);
        let Some(v) = l.cells.get(&k) else { return };
        let dims = x2.rows.iter().copied().zip(l.keys.iter().cloned()).chain(x2.cols.iter().copied().zip(head.iter().cloned())).collect();
        click(&Dot { dims, metric: Some((val, *v)) }, None, at.get());
    });
    follow(view(), spot).w(p(w)).h(p(h))
        .child(
            bare().when_some(press, |v, press| v.on_row_press(press)).w(p(w)).h(p(body)).flex_none().row_height(p(TALL)).header_height(Some(p(top))).font_size(p(13.0)).styles(styles(13.0, 33.5, t.header)).columns(made).data(data)
                .render_header_cell(move |at: &DataTableHeaderCell| {
                    let k = at.column as usize;
                    let end = t.titles[k].len() - 1;
                    view().size_full().bg(t.header.bg.unwrap_or(TILE)).children(t.titles[k].iter().enumerate().map(|(l, s)| {
                        cell(say(s.clone(), 650, 12.5, if l < end { LEVEL } else { 32.75 }).text_color(t.header.ink), None, t.right(k, l)).h(p(if l < end { LEVEL } else { TOP - 1.0 })).flex_none().pb(p(if l < end { 0.0 } else { 3.0 }))
                    }))
                })
                .on_scroll(move |e: &DataTableEvent| scrolled(sh, seen, e)),
        )
        .when_some(low, |v, b| v.child(b))
        .when_some(cut, |v, t| v.child(say(t, 450, 13.0, 19.5).text_color(INK2).px(p(12.0)).py(p(10.0))))
}

// Tabel sebagai gambar

/// Baris atau kolom yang tampil utuh di tempat sepanjang `room`, kalau gulirannya sudah sejauh `at`. ends: letak ujung tiap bagian.
/// Yang terpotong tidak ikut, karena "Rp 22" yang sebenarnya "Rp 22,500" bisa salah dibaca. slack: jarak tepi yang boleh terpotong.
fn whole(ends: impl Iterator<Item = f64>, at: f64, room: f64, slack: f64) -> std::ops::Range<usize> {
    let (mut from, mut to, mut left) = (None, 0, 0.0);
    for (i, end) in ends.enumerate() {
        if left >= at - slack && from.is_none() {
            from = Some(i);
        }
        if end <= at + room + slack {
            to = i + 1;
        }
        left = end;
    }
    let from = from.unwrap_or(0);
    from..to.max(from)
}
fn ends(size: &[f64]) -> impl Iterator<Item = f64> {
    size.iter().scan(0.0, |at, w| {
        *at += w;
        Some(*at)
    })
}
/// first: hasilnya sendiri sudah dipotong, jadi `all` bukan seluruh datanya.
fn range(what: &std::ops::Range<usize>, all: usize, first: bool) -> Option<String> {
    let one = |n: usize| num(n as f64, 0, 0);
    (!what.is_empty() && what.len() < all).then(|| format!("Rows {} of {}{}", if what.len() == 1 { one(what.end) } else { format!("{}\u{2013}{}", one(what.start + 1), one(what.end)) }, if first { "the first " } else { "" }, one(all)))
}
/// Satu sel. x dan w: letak dan lebar selnya.
fn write(g: &mut Sketch, f: &Face, (x, w): (f64, f64), (y, h): (f64, f64), size: f64, right: bool) {
    if let Some(bg) = f.bg {
        g.rect(x, y, w, h, 0.0, bg);
    }
    let sign = if f.sign.is_empty() { 0.0 } else { 14.0 };
    let t = clip(&f.text, w - 24.0 - sign, f.weight, size);
    let (at, side) = if right { (x + w - 12.0, Side::Right) } else { (x + 12.0, Side::Left) };
    g.text(&t, at, base(y, h, size), f.weight, size, f.ink, side);
    if sign > 0.0 {
        g.mark(f.sign, at - wide(&t, f.weight, size) - sign, y + h / 2.0 - 6.0, 12.0, 2.6, f.ink);
    }
}
fn plain(text: &str, weight: u16, ink: AdaptiveColor) -> Face {
    Face { text: text.into(), weight, ink, bg: None, sign: "", custom: false }
}

/// Isi tabel tanpa letaknya, untuk slide. Lebar kolomnya untuk tulisan berukuran 13.
pub struct Grid {
    /// Kepala tiap kolom, dari atas ke bawah. Semua kolom punya tingkat yang sama banyak.
    pub titles: Vec<Vec<String>>,
    pub size: Vec<f64>,
    pub right: Vec<bool>,
    pub rows: Vec<Vec<Face>>,
    pub foot: Vec<String>,
    pub header: Band,
    pub total: Band,
    /// Banyaknya baris yang ditulis kalau semuanya muat, termasuk jumlah tiap kelompok.
    pub all: usize,
    /// Baris yang hanya jumlah sebuah kelompok, untuk baris yang sudah dibaca, dan banyaknya baris data seluruhnya.
    pub sums: Vec<bool>,
    pub data: usize,
    /// Banyaknya baris hasil pertanyaannya, kalau hasil itu sendiri sudah dipotong.
    pub first: Option<usize>,
}
/// most: baris paling banyak yang perlu dibaca.
pub fn grid(c: &Rc<Chart>, start: usize, most: usize) -> Grid {
    let first = c.res.truncated.then_some(c.res.rows.len());
    if c.opts.kind == "pivot" && !c.res.rows.is_empty() {
        let t = Weave::new(c, 0.0);
        let rows = (0..t.n.min(most)).map(|r| (0..t.titles.len()).map(|k| {
            let (bg, ink) = t.wash(r, k);
            Face { text: t.texts[k][r].clone(), weight: t.weight(r, k), ink, bg, sign: "", custom: t.band(r, k).is_some() }
        }).collect()).collect();
        let sums = (0..t.n.min(most)).map(|r| t.x.is_sum(r)).collect();
        return Grid { right: (0..t.titles.len()).map(|k| k >= t.side).collect(), all: t.x.lines.len(), data: t.x.all, first, sums, rows, titles: t.titles, size: t.size, foot: t.foot, header: Band { ink: if t.header.bg.is_some() { t.header.ink } else { INK2 }, ..t.header }, total: t.total };
    }
    let plan = Plan::new(c, 0.0);
    let (size, titles, right, foot) = plan.display(c);
    let rows: Vec<Vec<Face>> = (start..c.res.rows.len()).take(most).map(|r| (0..size.len()).map(|k| plan.face(c, k, r, r)).collect()).collect();
    let all = c.res.rows.len();
    Grid { titles: titles.into_iter().map(|t| vec![t]).collect(), size, right, sums: vec![false; rows.len()], rows, foot, header: Band::new(c, "headerColor", INK2), total: Band::new(c, "totalColor", INK), all, data: all, first }
}

/// Bagian tabel yang sedang tampil, sebagai gambar. card: di dalam kartu, jadi garisnya sampai ke tepi kartunya.
pub fn sheet(c: &Rc<Chart>, w: f64, h: f64, seen: Seen, card: bool) -> Shot {
    let (plan, res, (x, y)) = (Plan::new(c, w), &c.res, seen.at.get_untracked());
    let (size, titles, right, foot) = plan.display(c);
    let order = match seen.sort.get_untracked().filter(|o| o.0 < plan.vis.len()) {
        Some((k, desc)) => sorted(&res.rows, plan.vis[k], desc, &res.cols[plan.vis[k]]),
        None => (0..res.rows.len()).collect(),
    };
    let cols = whole(ends(&size), x, w, 11.0);
    let foot_h = if foot.is_empty() { 0.0 } else { TALL };
    let note = partial(c);
    let rows = whole((1..=order.len()).map(|n| n as f64 * ROW), y, h - HEAD - foot_h - if note.is_some() { 26.0 } else { 0.0 }, 6.0);
    let across: f64 = if cols.len() < size.len() && !card { size[cols.clone()].iter().sum() } else { w };
    let header = Band::new(c, "headerColor", INK);
    let total = Band::new(c, "totalColor", INK);
    let mut g = Sketch::default();
    let mut at = 0.0;
    for k in cols.clone() {
        write(&mut g, &header.label(&titles[k]), (at, size[k]), (0.0, HEAD - 1.0), 12.5, right[k]);
        for (n, r) in rows.clone().enumerate() {
            write(&mut g, &plan.face(c, k, r, order[r]), (at, size[k]), (HEAD + n as f64 * ROW, ROW - 1.0), 12.5, right[k]);
        }
        if let Some(t) = foot.get(k) {
            write(&mut g, &total.label(t), (at, size[k]), (HEAD + rows.len() as f64 * ROW, TALL), 13.0, right[k]);
        }
        at += size[k];
    }
    g.rect(0.0, HEAD - 1.0, across, 1.0, 0.0, LINE);
    for n in 1..=rows.len() {
        g.rect(0.0, HEAD + n as f64 * ROW - 1.0, across, 1.0, 0.0, LINE2);
    }
    let mut tall = HEAD + rows.len() as f64 * ROW + foot_h;
    if order.is_empty() {
        tall += 88.0;
        g.text("No matching rows.", across / 2.0, base(HEAD + 34.0, 19.5, 13.0), 450, 13.0, INK2, Side::Middle);
    }
    let some = (cols.len() < size.len()).then(|| format!("{} of {} columns", num(cols.len() as f64, 0, 0), num(size.len() as f64, 0, 0)));
    Shot { sketch: g, w: across, h: tall, foot: range(&rows, order.len(), res.truncated).into_iter().chain(some).chain(note).collect::<Vec<_>>().join("  \u{b7}  ") }
}
/// Bagian tabel silang yang sedang tampil. Kolom pertama dan baris jumlahnya selalu ikut.
pub fn woven(c: &Rc<Chart>, w: f64, h: f64, seen: Seen, card: bool) -> Shot {
    let (t, (x, y)) = (Weave::new(c, w), seen.at.get_untracked());
    let foot_h = if t.foot.is_empty() { 0.0 } else { TALL };
    let first = t.size[0];
    // Kolom pertama menutupi kolom lain yang tergulir ke bawahnya.
    let cols: Vec<usize> = std::iter::once(0).chain(whole(ends(&t.size[1..]), x, w - first, 11.0).map(|k| k + 1)).collect();
    let top = t.top();
    let rows = whole((1..=t.n).map(|n| n as f64 * TALL), y, h - top - foot_h, 6.0);
    let across: f64 = if cols.len() < t.size.len() && !card { cols.iter().map(|&k| t.size[k]).sum() } else { w };
    let low = top + rows.len() as f64 * TALL;
    let mut g = Sketch::default();
    let mut at = 0.0;
    for k in cols.iter().copied() {
        let (spot, right) = ((at, t.size[k]), k >= t.side);
        let end = t.titles[k].len() - 1;
        for (l, s) in t.titles[k].iter().enumerate() {
            // Nama kelompok yang kolom pertamanya tidak ikut di gambar ditulis di kolom pertama yang ikut.
            let first = l < end && s.is_empty() && k > t.side && k < t.side + t.m && !cols.contains(&(k - 1));
            let s = if first { t.titles[t.side..k].iter().rev().map(|t| &t[l]).find(|s| !s.is_empty()).unwrap_or(s) } else { s };
            write(&mut g, &t.header.label(s), spot, if l < end { (l as f64 * LEVEL, LEVEL) } else { (top - TOP, TOP - 1.0) }, 12.5, t.right(k, l));
        }
        for (n, r) in rows.clone().enumerate() {
            let (bg, ink) = t.wash(r, k);
            // Nama yang dikosongkan karena sama dengan baris di atasnya ditulis lagi di baris paling atas gambar.
            let named = n == 0 && t.texts[k][r].is_empty() && k < t.x.lines[r].keys.len();
            let text = if named { t.texts[k][..r].iter().rev().find(|s| !s.is_empty()).cloned().unwrap_or_default() } else { t.texts[k][r].clone() };
            write(&mut g, &Face { text, weight: t.weight(r, k), ink, bg, sign: "", custom: false }, spot, (top + n as f64 * TALL, TALL - 1.0), 13.0, right);
        }
        if let Some(sum) = t.foot.get(k) {
            write(&mut g, &t.total.label(sum), spot, (low, TALL), 13.0, right);
        }
        at += t.size[k];
    }
    g.rect(0.0, top - 1.0, across, 1.0, 0.0, LINE);
    for n in 1..=rows.len() {
        g.rect(0.0, top + n as f64 * TALL - 1.0, across, 1.0, 0.0, if n == rows.len() && foot_h > 0.0 { LINE } else { LINE2 });
    }
    let (n, m) = (t.x.heads.len() * t.x.vals.len() + t.size.len() - t.m, t.x.all);
    let some = (cols.len() < n).then(|| format!("{} of {} columns", num(cols.len() as f64, 0, 0), num(n as f64, 0, 0)));
    Shot { sketch: g, w: across, h: low + foot_h, foot: range(&(t.real(rows.start)..t.real(rows.end)), m, c.res.truncated).into_iter().chain(some).collect::<Vec<_>>().join("  \u{b7}  ") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Card;
    use serde_json::json;

    fn res(v: Value) -> Rc<Res> {
        Rc::new(serde_json::from_value(v).unwrap())
    }

    #[test]
    fn table_totals_use_all_loaded_rows_and_rank_follows_the_data() {
        let r = res(json!({
            "cols": [
                { "name": "city", "label": "City", "ty": "text", "role": "dim" },
                { "name": "count", "ty": "int", "role": "metric" },
                { "name": "avg", "ty": "float", "role": "metric" },
                { "name": "rate", "ty": "float", "semantic": "percent", "role": "metric" }
            ],
            "rows": [["A", 8, 1.5, 0.05], ["B", 5, 1.5, 0.09], ["C", 5, 2.5, 0.04], ["D", 2, 1.5, 0.01], ["E", null, 2.5, 0.02]],
            "truncated": true
        }));
        let mut card = Card {
            viz: json!({ "type": "table", "totalRow": true, "numberColumn": "rank", "rankBy": "count" }),
            ask: json!({ "query": { "aggs": [{ "fn": "sum" }, { "fn": "avg" }, { "fn": "sum" }] } }),
            ..Card::default()
        };
        let made = Rc::new(chart(r.clone(), &card, "rank"));
        let g = grid(&made, 0, 1);
        assert_eq!(g.titles[0], ["#"]);
        assert_eq!(g.foot, ["", "Total", "20", "", ""]);
        assert_eq!(g.first, Some(5));
        assert_eq!(partial(&made).as_deref(), Some("Based on the first 5 rows"));
        let order = sorted(&r.rows, 0, true, &r.cols[0]);
        let p = Plan::new(&made, 0.0);
        assert_eq!(order.iter().enumerate().map(|(pos, &row)| p.face(&made, 0, pos, row).text).collect::<Vec<_>>(), ["", "4", "2", "2", "1"]);

        card.viz["rankAscending"] = true.into();
        let made = chart(r.clone(), &card, "rank");
        let p = Plan::new(&made, 0.0);
        assert_eq!((0..5).map(|row| p.face(&made, 0, row, row).text).collect::<Vec<_>>(), ["4", "2", "2", "1", ""]);
        card.viz["numberColumn"] = "row".into();
        let made = chart(r, &card, "row");
        let p = Plan::new(&made, 0.0);
        assert_eq!(p.face(&made, 0, 0, order[0]).text, "1");
    }

    #[test]
    fn automatic_totals_and_overrides_follow_column_names() {
        let r = res(json!({
            "cols": [
                {"name":"amount", "ty":"int", "role":"raw"},
                {"name":"joined", "ty":"float", "role":"raw", "auto_sum":true},
                {"name":"sql", "ty":"int"},
                {"name":"ticket", "ty":"float", "role":"raw", "auto_sum":false},
                {"name":"customer_id", "ty":"int"},
                {"name":"Code", "ty":"int"},
                {"name":"year", "ty":"int"},
                {"name":"avg_cost", "ty":"float"},
                {"name":"margin", "ty":"float", "semantic":"percent"},
                {"name":"empty", "ty":"float"}
            ],
            "rows": [[4, 2, 1, 10, 1, 11, 2024, 2, 0.2, null],
                     [9, 3, 0, 20, 2, 12, 2025, 4, 0.4, null],
                     [null, null, null, null, null, null, null, null, null, null]]
        }));
        let mut card = Card { viz: json!({"type":"table", "totalRow":true}), ..Card::default() };
        let made = chart(r.clone(), &card, "raw");
        assert_eq!(Plan::new(&made, 0.0).foot, ["13", "5", "1", "", "", "", "", "", "", ""]);
        card.viz["formats"] = json!({
            "amount":{"total":"average"}, "joined":{"total":"none"}, "ticket":{"total":"sum"},
            "sql":{"total":"average"}, "empty":{"total":"average"}
        });
        card.viz["order"] = json!(["ticket", "sql", "joined", "amount"]);
        let made = Rc::new(chart(r, &card, "raw"));
        assert_eq!(grid(&made, 0, 1).foot, ["30", "0.5", "", "6.5", "", "", "", "", "", ""]);
    }

    #[test]
    fn automatic_totals_skip_identifiers_dates_and_ratings() {
        for name in ["avgCost", "customerId", "customerID", "kd_cabang", "nomor", "nip", "NPWP", "bulan", "month", "no_faktur", "noFaktur", "rating"] {
            assert!(non_additive_name(name), "{name}");
        }
        for name in ["No. of orders", "noOfOrders", "orderCount", "paidAmount", "invoiceTotal", "sales"] {
            assert!(!non_additive_name(name), "{name}");
        }
        let r = res(json!({
            "cols": [{"name":"points", "ty":"int", "semantic":"score", "role":"raw"},
                     {"name":"avgCost", "ty":"float"}, {"name":"customerId", "ty":"int", "role":"raw"},
                     {"name":"No. of orders", "ty":"int"}],
            "rows": [[4, 8, 1, 3], [5, 10, 2, 4]]
        }));
        let card = Card { viz: json!({"type":"table", "totalRow":true}), ..Card::default() };
        let made = chart(r, &card, "ratings");
        assert_eq!(Plan::new(&made, 0.0).foot, ["", "", "", "7"]);
    }

    #[test]
    fn total_advice_requires_a_visible_numeric_column_and_an_editor() {
        let card = Card { viz: json!({"type":"table", "totalRow":true}), ..Card::default() };
        let text = res(json!({"cols":[{"name":"city","ty":"text"}], "rows":[["Solo"]]}));
        let made = chart(text, &card, "text");
        let plan = Plan::new(&made, 0.0);
        assert!(table_notes(&made, &plan.vis, &plan.foot, true, 300.0).is_empty());

        let r = res(json!({"cols":[{"name":"city","ty":"text"}, {"name":"kd_cabang","ty":"int"}],
                           "rows":[["Solo",1], ["Bali",2]], "truncated":true}));
        let made = chart(r, &card, "codes");
        let plan = Plan::new(&made, 0.0);
        assert_eq!(table_notes(&made, &plan.vis, &plan.foot, false, 130.0), ["First 2 rows"]);
        assert_eq!(table_notes(&made, &[0], &plan.foot[..1], true, 300.0), ["Based on the first 2 rows"]);
        assert_eq!(table_notes(&made, &plan.vis, &plan.foot, true, 300.0).len(), 2);
    }

    #[test]
    fn rows_sort_like_the_web_table() {
        assert_eq!(natural("Item 2", "item 10"), Ordering::Less);
        assert_eq!(natural("a", "B"), Ordering::Less);
        assert_eq!(natural("Bali", "Bali "), Ordering::Less);
        let text = Col { ty: "text".into(), ..Col::default() };
        let rows = [json!("Solo"), Value::Null, json!("Bali"), json!("Medan")].map(|v| vec![v]);
        assert_eq!(sorted(&rows, 0, false, &text), [2, 3, 0, 1]);
        assert_eq!(sorted(&rows, 0, true, &text), [0, 3, 2, 1]);
        let int = Col { ty: "int".into(), ..Col::default() };
        assert_eq!(sorted(&[json!("10"), json!(9), json!(-1)].map(|v| vec![v]), 0, false, &int), [2, 1, 0]);
    }

    #[test]
    fn comparison_columns_stand_next_to_their_measure() {
        let r = res(json!({ "cols": [{ "name": "c" }, { "name": "a", "role": "metric" }, { "name": "b", "role": "metric" }, { "name": "a0", "role": "before", "of": "a" }, { "name": "a1", "role": "change", "of": "a" }], "rows": [] }));
        assert_eq!(shown(&r, &json!({})), [0, 1, 3, 4, 2]);
        assert_eq!(shown(&r, &json!({ "hide": ["a0"], "order": ["b", "c"] })), [2, 0, 1, 4]);
    }

    #[test]
    fn crossed_groups_keep_every_value_and_add_up() {
        let r = res(json!({ "cols": [{ "name": "c", "ty": "text", "role": "dim" }, { "name": "m", "ty": "date", "role": "dim", "bucket": "month" }, { "name": "n", "ty": "int", "role": "metric" }],
            "rows": [["Solo", "2026-02-01", 4], ["Bali", "2026-02-01", 1], ["Solo", "2026-01-01", 3], [null, "2026-01-01", 2]] }));
        let card = Card { viz: json!({ "type": "pivot" }), ask: json!({ "query": { "aggs": [{ "fn": "count" }] } }), ..Card::default() };
        let x = Cross::new(&chart(r, &card, "silang"));
        assert_eq!((&x.heads, &x.sums), (&vec![vec![json!("2026-01-01")], vec![json!("2026-02-01")]], &vec![5.0, 5.0]));
        assert_eq!(x.lines.iter().map(|l| (l.keys[0].clone(), l.sums[0])).collect::<Vec<_>>(), [(json!("Bali"), 1.0), (json!("Solo"), 7.0), (Value::Null, 2.0)]);
        assert_eq!((x.lines[1].cells[&0], x.lines[0].cells.get(&0)), (Some(3.0), None));
        assert_eq!(x.span, [(1.0, 4.0)]);
        assert_eq!(fill(&[100.0, 50.0], 300.0), [200.0, 100.0]);
        assert_eq!(fill(&[100.0, 50.0], 120.0), [100.0, 50.0]);
    }

    #[test]
    fn a_cross_table_can_hold_several_groups_and_measures() {
        let dim = |n: &str| json!({ "name": n, "label": n, "ty": "text", "role": "dim" });
        let sum = |n: &str| json!({ "name": n, "label": n, "ty": "int", "role": "metric" });
        let r = res(json!({ "cols": [dim("city"), dim("year"), dim("kind"), sum("Orders"), sum("Average")],
            "rows": [["Solo", "2026", "a", 4, 40], ["Solo", "2025", "b", 1, 10], ["Bali", "2025", "a", 2, 20], ["Bali", "2025", "b", 3, 30]] }));
        let ask = json!({ "query": { "aggs": [{ "fn": "count" }, { "fn": "avg" }] } });
        let made = |across: usize| Weave::new(&Rc::new(chart(r.clone(), &Card { viz: json!({ "type": "pivot", "across": across }), ask: ask.clone(), ..Card::default() }, "silang2")), 100.0);
        // Dua kelompok ke samping: tahun, jenis, lalu ukurannya. Hanya jumlah pesanan yang boleh dijumlahkan.
        let t = made(2);
        let head = |t: &Weave| t.titles.iter().map(|t| t.join("/")).collect::<Vec<_>>();
        assert_eq!(head(&t), ["//city", "2025/a/Orders", "//Average", "/b/Orders", "//Average", "2026/a/Orders", "//Average", "Total//Orders"]);
        assert_eq!(t.texts.iter().map(|c| c.join(" ")).collect::<Vec<_>>(), ["Bali Solo", "2 \u{2013}", "20 \u{2013}", "3 1", "30 10", "\u{2013} 4", "\u{2013} 40", "5 5"]);
        assert_eq!(t.foot, ["Total", "2", "", "4", "", "4", "", "10"]);
        assert_eq!((t.top(), t.x.span.clone()), (TOP + 2.0 * LEVEL, vec![(1.0, 4.0), (10.0, 40.0)]));
        // Tanpa kelompok ke samping, tiap ukuran jadi satu kolom dan tidak perlu jumlah di kanan.
        let t = made(0);
        assert_eq!(head(&t), ["city", "year", "kind", "Orders", "Average"]);
        assert_eq!(t.foot, ["Total", "", "", "10", ""]);
        // Semuanya ke samping: satu baris nilai, tanpa kolom nama.
        let t = made(3);
        assert_eq!((t.side, t.n, t.foot.len(), t.titles[0].len()), (0, 1, 0, 4));
    }

    #[test]
    fn groups_of_several_rows_get_their_own_total() {
        let dim = |n: &str| json!({ "name": n, "label": n, "ty": "text", "role": "dim" });
        let sum = |n: &str| json!({ "name": n, "label": n, "ty": "int", "role": "metric" });
        let r = res(json!({ "cols": [dim("city"), dim("shop"), dim("kind"), sum("Orders"), sum("Average")],
            "rows": [["Bali", "x", "a", 1, 9], ["Bali", "x", "b", 2, 9], ["Bali", "y", "a", null, 9], ["Bali", "z", "a", 4, 9], ["Bali", "z", "b", 5, 9], ["Medan", "x", "a", 6, 9], ["Solo", "x", "a", 7, 9], ["Solo", "x", "b", 8, 9]] }));
        let ask = json!({ "query": { "aggs": [{ "fn": "sum" }, { "fn": "avg" }] } });
        let made = |viz: Value| Weave::new(&Rc::new(chart(r.clone(), &Card { viz, ask: ask.clone(), ..Card::default() }, "silang3")), 100.0);
        let t = made(json!({ "type": "pivot", "across": 0 }));
        let row = |r: usize| t.texts.iter().map(|c| c[r].as_str()).collect::<Vec<_>>().join("/");
        // Medan hanya punya satu baris. Solo hanya punya satu toko, jadi jumlah tokonya sama dengan jumlah kotanya.
        assert_eq!((0..t.n).map(row).collect::<Vec<_>>(), ["Bali/x/a/1/9", "//b/2/9", "/x total//3/", "/y/a/\u{2013}/9", "/z/a/4/9", "//b/5/9", "/z total//9/", "Bali total///12/", "Medan/x/a/6/9", "Solo/x/a/7/9", "//b/8/9", "Solo total///15/"]);
        assert_eq!((t.x.all, t.real(t.n), t.foot.clone()), (8, 8, ["Total", "", "", "33", ""].map(String::from).to_vec()));
        assert_eq!([5, 6, 7, 8].map(|r| t.ends(r)), [false, true, true, true]);
        // Jumlahnya tidak ikut mewarnai sel.
        assert_eq!(t.x.span[0], (1.0, 8.0));
        // Menurut jenis ke samping, jumlahnya ditulis di tiap kolom dan di jumlah kanannya.
        let t = made(json!({ "type": "pivot", "across": 1, "y": ["Orders"] }));
        assert_eq!(t.texts.iter().map(|c| c[3].as_str()).collect::<Vec<_>>(), ["Bali total", "", "5", "7", "12"]);
        let styled = made(json!({ "type": "pivot", "across": 1, "y": ["Orders"], "totalColor": "#222936", "subtotalColor": "#ffe399" }));
        let bg = |r, k| styled.wash(r, k).0.map(crate::graph::ink).unwrap_or_default();
        assert_eq!(bg(0, 4), "#222936ff");
        assert_eq!(bg(3, 2), "#ffe399ff");
        assert_eq!(bg(3, 4), "#ffe399ff");
        assert_eq!(crate::graph::ink(styled.wash(0, 4).1), "#ffffffff");
        assert_eq!(made(json!({ "type": "pivot", "across": 0, "subtotals": false })).n, 8);
    }

    #[test]
    fn a_picture_only_keeps_whole_rows_and_columns() {
        let rows = |at, room| whole((1..=10).map(|n| n as f64 * 34.0), at, room, 6.0);
        assert_eq!([rows(0.0, 110.0), rows(20.0, 108.0), rows(34.0, 102.0), rows(300.0, 40.0)], [0..3, 1..3, 1..4, 9..10]);
        assert_eq!(whole(ends(&[100.0, 80.0, 300.0]), 0.0, 200.0, 11.0), 0..2);
        // Ruang yang terlalu sempit tidak membuat hitungannya terbalik.
        assert_eq!(rows(20.0, 10.0).len(), 0);
        assert_eq!(range(&(0..20), 2000, true).unwrap(), "Rows 1\u{2013}20 of the first 2,000");
        assert_eq!(range(&(4..5), 9, false).unwrap(), "Rows 5 of 9");
        assert_eq!(range(&(0..9), 9, false), None);
    }
}
