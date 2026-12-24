//! Tabel dan tabel silang. Hanya sel yang terlihat yang digambar, jadi tetap ringan untuk ribuan baris. Pasangannya di web: grid.js.
use crate::app::Shell;
use crate::board::Click;
use crate::data::{Col, Res};
use crate::format::{Fmt, is_pct, num, number, show};
use crate::look::*;
use crate::model::*;
use crate::plot::{Dot, mood_colors};
use crate::rules;
use crate::ui::*;
use nsh_base::text_view::PartStyle;
use nsh_base::{DataTableAlign, DataTableCell, DataTableColumn, DataTableColumnPress, DataTableElement, DataTableEvent, DataTableHeaderCell, DataTablePress, DataTableRange, DataTableRows, DataTableStyles, data_table};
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
fn styles(size: f64, line: f64) -> DataTableStyles {
    let mut s = DataTableStyles::default();
    s.header = part(|s| s.bg(TILE).border_b(p(1.0)).border_color(LINE));
    s.header_cell = part(|s| s.px(p(0.0)).py(p(0.0)));
    s.row = part(|s| s.border_b(p(1.0)).border_color(LINE2));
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

/// Tabel biasa. Klik judul kolom mengurutkan hasilnya di layar, kecuali kalau ada kaitnya.
pub fn table(sh: Shell, c: &Rc<Chart>, w: f64, h: f64, click: Option<Click>, hooks: Option<Hooks>) -> View {
    let (acts, sized) = hooks.map_or((None, None), |h| (h.acts.map(Rc::new), Some(h.wide)));
    let free = sized.is_some();
    // Kolom kecil di paling kiri untuk membuka satu baris.
    let lead = acts.as_ref().is_some_and(|h| h.open.is_some()) as usize;
    let (res, size) = (c.res.clone(), 12.5);
    let vis = shown(&res, &c.viz);
    let titles = c.viz["formats"].clone();
    let title = move |c: &Col| titles[&c.name]["title"].as_str().filter(|s| !s.is_empty()).unwrap_or(&c.label).to_string();
    let rules: Vec<Vec<Value>> = vis.iter().map(|&i| c.viz["rules"].as_array().into_iter().flatten().filter(|r| r["col"].as_str() == Some(&res.cols[i].name) && rules::ready(r, &res.cols[i])).cloned().collect()).collect();
    // Lebar kolom dikira dari isi 80 baris pertama. Sel berwarna ditebalkan, jadi butuh tempat lebih.
    let fit: Vec<f64> = vis.iter().zip(&rules).map(|(&i, rules)| {
        let col = &res.cols[i];
        if let Some(w) = c.viz["widths"][&col.name].as_f64() {
            return w;
        }
        let (f, weight) = (c.opts.fmt(col), if rules.is_empty() { 450 } else { 600 });
        let cells = res.rows.iter().take(80).filter(|r| !r[i].is_null()).map(|r| wide(&show(&r[i], col, f).chars().take(80).collect::<String>(), weight, 13.0) + if col.role("change") { 42.0 } else { 28.0 });
        cells.fold(wide(&title(col), 650, 12.5) + 28.0, f64::max).clamp(64.0, 320.0).round()
    }).collect();
    let wide_ = fill(&fit, w - lead as f64 * LEAD);
    let align: Vec<bool> = vis.iter().map(|&i| right(&res.cols[i], c.opts.fmt(&res.cols[i]))).collect();
    let mut cols = columns(&wide_, &align);
    let own: Signal<Option<(usize, bool)>> = signal(None);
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
            let (res, down) = (&chart.res, chart.text("good") == "down");
            let col = &res.cols[i];
            let f = chart.opts.fmt(col);
            let Some(v) = order.with(|o| o.get(at.row as usize).map(|&r| res.rows[r][i].clone())) else { return view() };
            let tone = rules.iter().find(|r| rules::fits(r, &v, col)).and_then(|r| rules::tone(r["tone"].as_str()?));
            let (bg, ink) = (tone.map(|t| t.0), tone.map(|t| t.1));
            let one = |t: String, weight: u16, color: AdaptiveColor| say(t, if ink.is_some() { 600 } else { weight }, size, 33.0).text_color(ink.unwrap_or(color));
            if v.is_null() {
                return cell(one(NONE.into(), 450, INK3), bg, end);
            }
            if col.role("change") && is_pct(col, f) {
                let n = number(&v).unwrap_or(0.0);
                let color = match verdict(Some(n), down) {
                    Mood::Flat => INK,
                    m => mood_colors(m).1,
                };
                let sign = crate::format::grew_mark(n);
                return row().size_full().px(p(12.0)).justify_end().gap(p(2.0)).text_color(ink.unwrap_or(color)).when_some(bg, |v, c| v.bg(c))
                    .when(!sign.is_empty(), |v| v.child(icon_bold(sign, 12.0)))
                    .child(one(show(&Value::from(n.abs()), col, f), 600, color).tabular_nums());
            }
            let t = show(&v, col, f);
            if v.is_boolean() || col.ty == "bool" {
                return if t == "Yes" { cell(one(t, 600, GOOD), bg, end) } else { cell(one(t, 450, INK2), bg, end) };
            }
            let raw = v.as_str().unwrap_or_default().to_string();
            let link = if (col.means("url")) && (raw.starts_with("http://") || raw.starts_with("https://")) { Some(raw) } else if col.means("email") && !raw.is_empty() { Some(format!("mailto:{raw}")) } else { None };
            match link {
                Some(to) => cell(one(t, 450, LINK).cursor_pointer().on_press(move || drop(open_url(to.clone()))), bg, end),
                None => cell(one(t, 450, INK), bg, end),
            }
        }));
    }
    if free {
        for c in &mut cols {
            (c.min_width, c.max_width) = (Some(p(48.0)), Some(p(1200.0)));
        }
    }
    if lead > 0 {
        let mut c = columns(&[LEAD], &[false]).remove(0);
        c.key = "lead".into();
        c.resizable = Some(false);
        c.cell_class = Some("p-0".into());
        c.render_cell = Some(Renderer::new(move |_: &DataTableCell| row().size_full().justify_center().text_color(INK3).cursor_pointer().hover(|s| s.text_color(LINK)).accessible(true).label("Open row").child(icon("expand", 13.0))));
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
    let heads: Rc<Vec<(String, bool, bool)>> = Rc::new(vis.iter().zip(&align).map(|(&i, r)| (title(&res.cols[i]), *r, res.cols[i].is_num())).collect());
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
        let Some(&i) = vis.get(k - lead) else { return };
        if let Some(h) = &on {
            return (h.cell)(i, row, at.get());
        }
        let Some(click) = &click else { return };
        let dims = (0..cols.len()).filter(|&i| cols[i].role("dim")).map(|i| (i, row[i].clone())).collect();
        click(&Dot { dims, metric: cols[i].role("metric").then(|| (i, number(&row[i]))) }, Some(row), at.get());
    });
    follow(view(), spot).w(p(w)).h(p(h)).child(
        bare().when_some(press, |v, press| v.on_row_press(press)).w(p(w)).h(p(h)).row_height(p(ROW)).header_height(Some(p(HEAD))).font_size(p(size)).styles(styles(size, 33.0)).columns(cols).data(data)
            .resizable_columns(free)
            .on_column_resize(move |e: &DataTableEvent| {
                let DataTableEvent::ColumnResize(key, w) = e else { return };
                if let (Some(wide), Some(name)) = (&sized, key.parse::<usize>().ok().and_then(|k| names.get(k))) {
                    wide(name, w.0 as f64);
                }
            })
            .render_header_cell(move |at: &DataTableHeaderCell| {
                let Some(k) = (at.column as usize).checked_sub(lead) else { return row() };
                let (t, right, _) = heads[k].clone();
                let sort = marks.as_ref().map(|h| (h.sort)(sorts[k]));
                row().size_full().px(p(12.0)).pb(p(1.0)).gap(p(6.0)).cursor_pointer().hover(|s| s.bg(WASH)).when(right, |v| v.justify_end())
                    .child(say(t, 650, 12.5, 34.0).truncate().flex_shrink(1.0))
                    .child(dynamic(move || sort.unwrap_or_else(|| own.get().filter(|o| o.0 == k).map(|o| o.1)).map(|desc| icon(if desc { "arrowDown" } else { "arrowUp" }, 12.0).text_color(INK3))))
            })
            .on_column_press(move |e: &DataTableColumnPress| {
                let Some(k) = (e.column as usize).checked_sub(lead) else { return };
                if let Some(h) = &acts {
                    return (h.head)(heads_at[k], tip.get());
                }
                let first = presses[k].2;
                own.update(|o| *o = match *o {
                    Some((at, desc)) if at == k => (desc == first).then_some((k, !desc)),
                    _ => Some((k, first)),
                });
            })
            .on_visible_rows_change(move |_: &DataTableRange| sh.hint.set(None)),
    ).when(none, |v| v.child(row().absolute().left(p(0.0)).right(p(0.0)).top(p(HEAD + 34.0)).justify_center().child(say("No matching rows.", 450, 13.0, 19.5).text_color(INK2))))
}

// Tabel silang

const MOST_ROWS: usize = 1000;
const MOST_COLS: usize = 200;
const TALL: f64 = 34.5;

struct Line {
    keys: Vec<Value>,
    cells: HashMap<usize, Option<f64>>,
    sum: f64,
}
/// Satu ukuran menurut dua kelompok atau lebih.
struct Cross {
    rows: Vec<usize>,
    col: usize,
    val: usize,
    heads: Vec<(Value, f64)>,
    lines: Vec<Line>,
    lo: f64,
    hi: f64,
}
impl Cross {
    fn new(c: &Chart) -> Cross {
        let (col, val) = (c.across(), c.pick.ys.first().copied().unwrap_or(0));
        let rows: Vec<usize> = c.pick.dims.iter().copied().filter(|i| *i != col).collect();
        let (mut at_head, mut at_line) = (HashMap::new(), HashMap::new());
        let (mut heads, mut lines) = (Vec::<(Value, f64)>::new(), Vec::<Line>::new());
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for r in &c.res.rows {
            let h = *at_head.entry(key_of(&r[col])).or_insert_with(|| {
                heads.push((r[col].clone(), 0.0));
                heads.len() - 1
            });
            let l = *at_line.entry(rows.iter().map(|&i| key_of(&r[i])).collect::<Vec<_>>()).or_insert_with(|| {
                lines.push(Line { keys: rows.iter().map(|&i| r[i].clone()).collect(), cells: HashMap::new(), sum: 0.0 });
                lines.len() - 1
            });
            let v = number(&r[val]);
            lines[l].cells.insert(h, v);
            lines[l].sum += v.unwrap_or(0.0);
            heads[h].1 += v.unwrap_or(0.0);
            if let Some(v) = v {
                (lo, hi) = (lo.min(v), hi.max(v));
            }
        }
        // Kolomnya diurutkan, jadi nomor kolom di tiap baris ikut diterjemahkan.
        let by = |a: &Value, b: &Value, i: usize| match (a.is_null(), b.is_null()) {
            (false, false) => compare(a, b, &c.res.cols[i]),
            (a, b) => a.cmp(&b),
        };
        let mut order: Vec<usize> = (0..heads.len()).collect();
        order.sort_by(|&a, &b| by(&heads[a].0, &heads[b].0, col));
        let now: HashMap<usize, usize> = order.iter().enumerate().map(|(n, &o)| (o, n)).collect();
        for l in &mut lines {
            l.cells = l.cells.drain().map(|(k, v)| (now[&k], v)).collect();
        }
        lines.sort_by(|a, b| rows.iter().enumerate().map(|(k, &i)| by(&a.keys[k], &b.keys[k], i)).find(|o| o.is_ne()).unwrap_or(Ordering::Equal));
        Cross { heads: order.iter().map(|&o| heads[o].clone()).collect(), rows, col, val, lines, lo, hi }
    }
}

/// Tabel silang. Jumlahnya hanya ditulis kalau nilainya memang boleh dijumlahkan.
pub fn pivot(sh: Shell, c: &Rc<Chart>, w: f64, h: f64, click: Option<Click>) -> View {
    let x = Rc::new(Cross::new(c));
    let cols = &c.res.cols;
    let total = c.viz["totals"].as_bool().unwrap_or(additive(&c.ask, cols, x.val));
    let (heat, side) = (c.on("heat", true) && x.hi > x.lo, x.rows.len());
    let (n, m) = (x.lines.len().min(MOST_ROWS), x.heads.len().min(MOST_COLS));
    let named = |v: &Value, i: usize| if v.is_null() { "(empty)".into() } else { show(v, &cols[i], &Fmt::default()) };
    let told = {
        let c = c.clone();
        let val = x.val;
        move |v: f64| show(&Value::from(v), &c.res.cols[val], c.opts.fmt(&c.res.cols[val]))
    };
    let mut titles: Vec<String> = x.rows.iter().map(|&i| cols[i].label.clone()).collect();
    titles.extend(x.heads[..m].iter().map(|h| named(&h.0, x.col)));
    titles.extend(total.then(|| "Total".to_string()));
    // Nama yang sama dengan baris di atasnya tidak ditulis lagi, kecuali di kolom nama yang terakhir.
    let text = |r: usize, k: usize| -> String {
        let l = &x.lines[r];
        if k < side {
            let same = k + 1 < side && r > 0 && x.lines[r - 1].keys[..=k] == l.keys[..=k];
            if same { String::new() } else { named(&l.keys[k], x.rows[k]) }
        } else if k < side + m {
            l.cells.get(&(k - side)).copied().flatten().map_or(NONE.into(), &told)
        } else {
            told(l.sum)
        }
    };
    let texts: Vec<Vec<String>> = (0..titles.len()).map(|k| (0..n).map(|r| text(r, k)).collect()).collect();
    let all: f64 = x.lines.iter().map(|l| l.sum).sum();
    let foot: Vec<String> = (0..titles.len()).map(|k| if k == 0 { "Total".into() } else if k < side { String::new() } else if k < side + m { told(x.heads[k - side].1) } else { told(all) }).collect();
    let show_foot = total && x.lines.len() > 1;
    let fit: Vec<f64> = titles.iter().enumerate().map(|(k, t)| {
        let weight = if k < side { 600 } else if k < side + m { 450 } else { 650 };
        let long = texts[k].iter().take(200).map(|t| wide(t, weight, 13.0)).fold(wide(t, 650, 12.5), f64::max);
        long.max(if show_foot { wide(&foot[k], 650, 13.0) } else { 0.0 }) + 24.0
    }).collect();
    let size: Vec<f64> = fill(&fit, w);
    let align: Vec<bool> = (0..titles.len()).map(|k| k >= side).collect();
    let mut made = columns(&size, &align);
    for (k, col) in made.iter_mut().enumerate() {
        col.fixed = (k == 0).into();
        if k < side || k >= side + m {
            let weight = if k < side { 600 } else { 650 };
            col.cell_class = Some("p-0".into());
            col.render_cell = Some(Renderer::new(move |at: &DataTableCell| cell(say(at.text.clone(), weight, 13.0, 33.5).text_color(INK), (k == 0).then_some(TILE), k >= side)));
        } else if heat || x.lines[..n].iter().any(|l| l.cells.get(&(k - side)).copied().flatten().is_none()) {
            let x = x.clone();
            col.cell_class = Some("p-0".into());
            col.render_cell = Some(Renderer::new(move |at: &DataTableCell| {
                let v = x.lines[at.row as usize].cells.get(&(k - side)).copied().flatten();
                let wash = v.filter(|_| heat).map(|v| {
                    let a = (0.04 + (v - x.lo) / (x.hi - x.lo) * 0.34) as f32;
                    fade(SERIES[0], a, a)
                });
                cell(say(at.text.clone(), 450, 13.0, 33.5).text_color(if v.is_some() { INK } else { INK3 }), wash, true)
            }));
        }
    }
    let data = texts.iter().enumerate().fold(DataTableRows::new(n), |d, (k, t)| d.texts(&k.to_string(), t.clone()));
    let (head, foot_h) = (33.75, if show_foot { TALL } else { 0.0 });
    let cut = x.heads.len() > MOST_COLS || x.lines.len() > MOST_ROWS;
    let body = (head + n as f64 * TALL).min(h - foot_h - if cut { 40.0 } else { 0.0 }).max(head);
    let slid = signal(0.0_f64);
    let across: f64 = size.iter().sum();
    let bottom = move || {
        let one = |t: &str, k: usize| view().w(p(size[k])).h(p(TALL - 1.0)).flex_none().bg(TILE).child(cell(say(t.to_string(), 650, 13.0, 33.5).text_color(INK), None, k >= side));
        view().w(p(w)).h(p(TALL)).flex_none().border_t(p(1.0)).border_color(LINE).bg(TILE).overflow_hidden()
            .child(row().absolute().top(p(0.0)).left(move || p(-slid.get())).w(p(across)).children(foot.iter().enumerate().map(|(k, t)| one(t, k))))
            .child(view().absolute().top(p(0.0)).left(p(0.0)).child(one(&foot[0], 0)))
    };
    let spot = Rc::new(Cell::new((0.0, 0.0)));
    let (x2, at) = (x.clone(), spot.clone());
    let press = click.map(|click| move |e: &DataTablePress| {
        let (Some(l), Some(k)) = (x2.lines.get(e.row as usize), e.column.map(|k| k as usize)) else { return };
        let Some(&(ref head, _)) = k.checked_sub(side).and_then(|k| x2.heads.get(k)).filter(|_| k < side + m) else { return };
        let Some(v) = l.cells.get(&(k - side)) else { return };
        let dims = x2.rows.iter().copied().zip(l.keys.iter().cloned()).chain([(x2.col, head.clone())]).collect();
        click(&Dot { dims, metric: Some((x2.val, *v)) }, None, at.get());
    });
    follow(view(), spot).w(p(w)).h(p(h))
        .child(
            bare().when_some(press, |v, press| v.on_row_press(press)).w(p(w)).h(p(body)).flex_none().row_height(p(TALL)).header_height(Some(p(head))).font_size(p(13.0)).styles(styles(13.0, 33.5)).columns(made).data(data)
                .render_header_cell(move |at: &DataTableHeaderCell| cell(say(titles[at.column as usize].clone(), 650, 12.5, 32.75).text_color(INK), Some(TILE), at.column as usize >= side).pb(p(3.0)))
                .on_scroll(move |e: &DataTableEvent| {
                    if let DataTableEvent::Scroll(at, ..) = e {
                        slid.set(at.x.0 as f64);
                        sh.hint.set(None);
                    }
                }),
        )
        .when(show_foot, |v| v.child(bottom()))
        .when(cut, |v| v.child(say(format!("Showing {} of {} rows and {} of {} columns.", num(n as f64, 0, 0), num(x.lines.len() as f64, 0, 0), num(m as f64, 0, 0), num(x.heads.len() as f64, 0, 0)), 450, 13.0, 19.5).text_color(INK2).px(p(12.0)).py(p(10.0))))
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
        assert_eq!(x.heads, [(json!("2026-01-01"), 5.0), (json!("2026-02-01"), 5.0)]);
        assert_eq!(x.lines.iter().map(|l| (l.keys[0].clone(), l.sum)).collect::<Vec<_>>(), [(json!("Bali"), 1.0), (json!("Solo"), 7.0), (Value::Null, 2.0)]);
        assert_eq!((x.lines[1].cells[&0], x.lines[0].cells.get(&0)), (Some(3.0), None));
        assert_eq!((x.lo, x.hi), (1.0, 4.0));
        assert_eq!(fill(&[100.0, 50.0], 300.0), [200.0, 100.0]);
        assert_eq!(fill(&[100.0, 50.0], 120.0), [100.0, 50.0]);
    }
}
