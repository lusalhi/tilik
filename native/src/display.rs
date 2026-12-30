//! Panel pengaturan tampilan: bentuk, sumbu, warna, dan format nilainya.
use crate::ask::Desk;
use crate::atlas;
use crate::bind::wanted;
use crate::data::{Card, Col, Res, Target, post};
use crate::edit::saved;
use crate::format::{Fmt, is_pct, json_num, prefs, read_num};
use crate::hunt::link;
use crate::look::*;
use crate::model::{additive, blocked, chart, extra, forget, is_key, is_kpi, roles, shape_of, timely, together};
use crate::over::select;
use crate::query::{list, unset};
use crate::rules;
use crate::soft::*;
use crate::steps::WAYS;
use crate::ui::*;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::rc::Rc;

pub const SHAPES: [(&str, &str, &str); 19] = [("table", "Table", "table"), ("number", "Number", "number"), ("trend", "Trend", "trend"), ("gauge", "Gauge", "gauge"), ("line", "Line", "line"), ("area", "Area", "area"), ("bar", "Bar", "bar"), ("combo", "Bar + line", "combo"), ("row", "Horizontal bar", "row"), ("share", "Composition", "stacked"), ("pie", "Pie", "pie"), ("waterfall", "Waterfall", "waterfall"), ("scatter", "Scatter", "scatter"), ("box", "Box plot", "spread"), ("funnel", "Funnel", "funnel"), ("flow", "Flow", "flow"), ("heat", "Heatmap", "heat"), ("map", "Map", "map"), ("pivot", "Pivot table", "pivot")];
const GLYPHS: [&str; 15] = ["trend", "money", "receipt", "bag", "users", "box", "store", "truck", "star", "heart", "percent", "target", "number", "clock", "calendar"];
const HUES: [&str; 6] = ["Blue", "Orange", "Teal", "Yellow", "Plum", "Sky"];

impl Desk {
    /// Ubah beberapa pilihan. Null berarti kembali ke bawaannya.
    fn show(&self, patch: Value) {
        let mut v = self.viz.get_untracked();
        for (k, x) in patch.as_object().into_iter().flatten() {
            if x.is_null() { unset(&mut v, k) } else { v[k] = x.clone() }
        }
        self.set_viz(v);
    }
}
fn section(title: &'static str, inside: Vec<View>) -> View {
    view().pt(p(15.0)).gap(p(12.0)).child(say(title, 700, 13.0, 19.5)).children(inside)
}
/// Pilihan yang bawaannya menyala atau mati. Hanya yang berbeda dari bawaannya yang disimpan.
fn flag(d: Desk, name: &'static str, k: &'static str, or: bool) -> View {
    switch(name, move || d.viz.with(|v| v[k].as_bool().unwrap_or(or)), move |on| d.show(json!({ k: if on == or { Value::Null } else { on.into() } })))
}
fn pick(d: Desk, name: &'static str, now: String, all: Vec<(String, String)>, go: impl Fn(String) + Clone + 'static) -> View {
    field(name, select(d.sh, name, move || now.clone(), all, go))
}
fn named(cols: &[Col], list: impl IntoIterator<Item = usize>) -> Vec<(String, String)> {
    list.into_iter().map(|i| (cols[i].name.clone(), cols[i].label.clone())).collect()
}
fn seg_field(name: &'static str, inside: View) -> View {
    view().gap(p(5.0)).child(say(name, 600, 12.5, 18.75).text_color(INK2)).child(view().flex_row().child(inside.flex_shrink(1.0)))
}

pub fn display(d: Desk) -> View {
    // Isian yang diketik menyimpan sendiri keadaannya, jadi panelnya hanya dibuat ulang kalau susunannya memang berubah.
    let viz = computed(move || {
        let mut v = d.viz.get();
        for k in ["widths", "min", "max", "colors", "goal", "formats", "rules"] {
            unset(&mut v, k);
        }
        v["goal"] = d.viz.with(|v| json!([v["goal"]["card"], v["goal"]["col"]]));
        v
    });
    let (fmt, rule) = (signal(None::<String>), signal(None::<usize>));
    view().px(p(16.0)).pt(p(4.0)).pb(p(20.0)).child(dynamic(move || {
        viz.get();
        let Some(res) = d.res.get() else { return Vec::new() };
        let viz = d.viz.get_untracked();
        let all = panel(d, &res, &viz, fmt, rule);
        let n = all.len();
        all.into_iter().enumerate().map(|(i, v)| if i == 0 || i + 1 > n { v } else { v.mt(p(if i > 1 { 16.0 } else { 0.0 })).when(i > 1, |v| v.border_t(p(1.0)).border_t_color(LINE2)) }).collect::<Vec<View>>()
    }))
}
fn panel(d: Desk, res: &Rc<Res>, viz: &Value, open: Signal<Option<String>>, rule: Signal<Option<usize>>) -> Vec<View> {
    let (kind, cols) = (shape_of(res, viz), &res.cols);
    let ask = crate::query::tidy(&d.ask.get_untracked());
    let made = chart(res.clone(), &Card { viz: viz.clone(), ask: ask.clone(), ..Card::default() }, &d.name());
    let r = roles(res, viz, &kind);
    let is = |l: &[&str]| l.contains(&kind.as_str());
    let duo = kind == "combo";
    let plot = is(&["line", "area", "bar", "combo"]);
    let metric = |i: usize| cols[i].role("metric");
    let y = r.ys.first().copied();
    let x = r.x;
    let clocked = |i: Option<usize>| i.is_some_and(|i| cols[i].unit().is_some());
    let adds = kind == "waterfall" && y.is_none_or(|i| !metric(i) || additive(&ask, cols, i));
    let rises = kind == "waterfall" && (!adds || viz["steps"] == "change");
    let over = clocked(r.by) && x.is_some() && !clocked(x);
    let shift = kind == "row" && viz["stack"] == "change" && clocked(r.by);
    let numeric: Vec<usize> = (0..cols.len()).filter(|&i| cols[i].is_num()).collect();
    let name = |i: Option<usize>| i.map_or(String::new(), |i| cols[i].name.clone());
    let find = |v: &Value| v.as_str().and_then(|n| cols.iter().position(|c| c.name == n));

    let mut out = vec![shapes(d, res, &kind)];

    // Sumbu dan ukuran
    if plot || is(&["row", "share", "pie", "funnel", "scatter", "flow", "waterfall", "box"]) {
        let mut l = Vec::new();
        let dot = kind == "scatter";
        let base = if dot { find(&viz["x"]).filter(|i| numeric.contains(i)).or(numeric.first().copied()) } else { x };
        let axes: Vec<usize> = if dot { numeric.clone() } else { (0..cols.len()).filter(|&i| !(r.nums.contains(&i) && metric(i)) && !extra(&cols[i])).collect() };
        l.push(pick(d, if dot { "Horizontal axis" } else if kind == "flow" { "From" } else if is(&["share", "pie", "funnel"]) { "Parts" } else { "Axis" }, name(base), named(cols, axes), move |v| d.show(json!({ "x": v }))));
        if is(&["scatter", "share", "pie", "funnel", "flow", "waterfall", "box"]) || r.by.is_some() {
            let now = if dot { list(viz, "y").iter().find_map(find).or(numeric.get(1).copied()) } else { y };
            let can = numeric.iter().copied().filter(|&i| dot || Some(i) != x && !extra(&cols[i]));
            l.push(pick(d, "Measures", name(now), named(cols, can), move |v| d.show(json!({ "y": [v] }))));
        } else if r.nums.len() > 1 {
            let ys = r.ys.clone();
            let clash = ys.iter().skip(duo as usize).any(|&i| !together(res, ys[0], i));
            let boxes = r.nums.iter().copied().filter(|&i| Some(i) != x).map(|i| {
                let (ys, res) = (ys.clone(), res.clone());
                let on = ys.contains(&i);
                check(cols[i].label.clone(), move || on, move |on| {
                    let mut n: Vec<usize> = ys.iter().copied().filter(|&k| k != i).chain(on.then_some(i)).collect();
                    // Di grafik gabungan yang pertama digambar sebagai batang, jadi urutannya dijaga.
                    if !duo {
                        n.sort();
                    }
                    if n.len() > duo as usize {
                        d.show(json!({ "y": n.iter().map(|&k| res.cols[k].name.clone()).collect::<Vec<_>>() }));
                    }
                })
            }).collect::<Vec<_>>();
            l.push(seg_field("Measures", view().flex_1().child(view().mx(p(-9.0)).children(boxes)).when(clash, |v| v.child(note("alert", "The values are far apart, so the small ones are barely visible. Two separate charts would be clearer.", false).mt(p(6.0))))));
        }
        if duo && let Some(y) = y {
            let all: Vec<String> = r.ys.iter().map(|&i| cols[i].name.clone()).collect();
            l.push(pick(d, "Drawn as bars", cols[y].name.clone(), named(cols, r.ys.clone()), move |v| d.show(json!({ "y": std::iter::once(v.clone()).chain(all.iter().filter(|n| **n != v).cloned()).collect::<Vec<_>>() }))));
        }
        let split: Vec<usize> = (0..cols.len()).filter(|&i| Some(i) != x && !metric(i) && !extra(&cols[i])).collect();
        if (plot && !duo || kind == "row" || dot) && split.iter().any(|i| !r.ys.contains(i)) {
            let can = split.into_iter().filter(|&i| !(cols[i].is_num() && cols[i].role("raw")));
            l.push(pick(d, "Color by", name(r.by), std::iter::once((String::new(), "None".to_string())).chain(named(cols, can)).collect(), move |v| d.show(json!({ "by": v }))));
        }
        out.push(section("Axes and measures", l));
    }

    if kind == "map" {
        out.extend(map(d, res, viz, &made));
    }

    let labels = || seg_field("Numbers on chart", seg("Numbers on chart", move || d.viz.with(|v| v["labels"].as_str().unwrap_or("auto").to_string()), vec![("auto".to_string(), "Automatic", ""), ("all".into(), "All", ""), ("none".into(), "None", "")], move |v| d.show(json!({ "labels": v }))));
    if plot || kind == "row" {
        let mut l = Vec::new();
        if kind != "line" && !duo && (r.by.is_some() || r.ys.len() > 1) {
            let row = kind == "row";
            let now = if viz["stack"] == true || row && !viz["stack"].is_string() || viz["stack"] == "change" && !shift { "stack" } else { viz["stack"].as_str().unwrap_or("none") }.to_string();
            let mut all = vec![("stack".to_string(), "Stacked", ""), ("full".into(), "100%", "")];
            if !row {
                all.insert(0, ("none".into(), "None", ""));
            } else if over {
                all.push(("change".into(), "Change", ""));
            }
            l.push(seg_field("Stacking", seg("Stacking", move || now.clone(), all, move |v| d.show(json!({ "stack": v })))));
        }
        l.push(labels());
        if kind == "line" {
            l.push(flag(d, "Always start the axis at zero", "zero", false));
        }
        if plot && x.is_some_and(|x| timely(&cols[x])) && (kind == "line" || duo || viz["stack"] != "full") {
            l.push(flag(d, "Trend line", "trendline", false));
        }
        if plot && kind != "bar" {
            l.push(pick(d, "Times with no data", viz["missing"].as_str().unwrap_or_default().into(), vec![(String::new(), "Zero for sums, connected for the rest".into()), ("gap".into(), "Leave a gap".into())], move |v| d.show(json!({ "missing": if v.is_empty() { Value::Null } else { v.into() } }))));
        }
        if plot {
            l.extend(goal(d, viz, "Goal line"));
        }
        out.push(section("Display", l));
    }
    if kind == "waterfall" {
        out.push(section("Waterfall", vec![
            match y {
                Some(y) if !adds => view().child(say(format!("{} can't be added up, so each bar shows the change from the one before.", cols[y].label), 450, 12.5, 18.75).text_color(INK2)),
                _ => seg_field("Each bar shows", seg("Each bar shows", move || d.viz.with(|v| v["steps"] == "change"), vec![(false, "The value", ""), (true, "The change", "")], move |on| d.show(json!({ "steps": if on { json!("change") } else { Value::Null } })))),
            },
            labels(),
            flag(d, if rises { "End bar" } else { "Total bar" }, "totals", true),
        ]));
    }
    if kind == "box" {
        out.push(section("Box plot", vec![flag(d, "Show far-off values as dots", "far", true), flag(d, "Always start the axis at zero", "zero", false)]));
    }
    let says = is(&["line", "area", "bar", "share", "pie", "funnel", "heat", "flow", "waterfall", "box"]);
    let alone = kind == "bar" && r.by.is_none() && r.ys.len() == 1 && x.is_none_or(|x| cols[x].bin_width.is_none()) && res.versus.as_ref().is_none_or(|v| v.how == "step");
    let lands = made.map.as_ref().is_some_and(|m| m.area().is_some());
    let says = says || lands;
    let spots = made.map.as_ref().is_some_and(|m| m.is_spots());
    if says || alone || kind == "map" && !spots {
        out.push(section("Emphasis", [says.then(|| flag(d, "Headline above the chart", "head", true)), (alone || kind == "heat" || kind == "map").then(|| flag(d, "Highlight the highest value", "spot", true))].into_iter().flatten().collect()));
    }
    if is_kpi(&kind) {
        out.push(section("Icon on dashboards", vec![glyphs(d, viz["icon"].as_str())]));
    }
    let hues = painted(&made, viz, &kind);
    if !hues.is_empty() {
        out.push(colors(d, hues, viz["paint"].is_object()));
    }
    let compared = kind == "gauge" && viz["goal"]["card"].is_i64() || res.versus.is_some() && is(&["table", "number", "gauge", "row", "line", "area", "bar"]);
    if kind == "trend" || shift || rises || compared || viz["head"] != false && plot && !duo && clocked(x) {
        out.push(section("Good direction", vec![direction(d)]));
    }
    if kind == "gauge" {
        let one = |name: &'static str, k: &'static str, or: f64| number(d, name, "", viz[k].as_f64().or(Some(or)), move |n| d.show(json!({ k: n })));
        // Batas atas dari pertanyaan lain menggantikan yang diketik.
        out.push(section("Bounds", if viz["goal"]["card"].is_i64() {
            std::iter::once(one("Lowest", "min", 0.0)).chain(goal(d, viz, "Highest")).collect()
        } else {
            vec![row().items_start().gap(p(12.0)).child(one("Lowest", "min", 0.0).flex_1()).child(one("Highest", "max", viz["goal"]["value"].as_f64().unwrap_or(100.0)).flex_1()), aim_link(d)]
        }));
    }
    if kind == "number" {
        let (mut l, some) = (goal(d, viz, "Number to reach"), aimed_at(d));
        if !compared {
            l.push(view().child(dynamic(move || some.get().then(|| seg_field("Good direction", direction(d))))));
        }
        out.push(section("Goal", l));
    }
    if is(&["heat", "pivot"]) && !r.dims.is_empty() {
        let now = viz["pivotCol"].as_str().map_or_else(|| name(r.dims.last().copied()), String::from);
        let across = if kind == "pivot" && !d.hand.get_untracked() {
            row().child(small("pivot", "Arrange rows and columns").on_press(move || {
                glide();
                batch(|| {
                    d.side.set(true);
                    d.cross.set(true);
                });
            }))
        } else {
            pick(d, "Columns across", now, named(cols, r.dims.clone()), move |v| d.show(json!({ "pivotCol": v, "across": null })))
        };
        out.push(if kind == "heat" {
            section("Heatmap", vec![across])
        } else {
            // Tanpa kelompok di dalam kelompok, tidak ada yang bisa dijumlahkan per kelompok.
            let some = made.cross().0.len() > 1 && made.measures().iter().any(|&i| viz["totals"].as_bool().unwrap_or(additive(&ask, cols, i)));
            section("Pivot table", [Some(across), some.then(|| flag(d, "Total for each group", "subtotals", true)), Some(flag(d, "Color cells by value", "heat", true))].into_iter().flatten().collect())
        });
    }
    if is(&["table", "pivot"]) && !cols.is_empty() {
        out.push(table_style(d, &made));
    }
    if kind == "table" {
        let boxes = cols.iter().map(|c| {
            let (a, b) = (c.name.clone(), c.name.clone());
            check(c.label.clone(), move || d.viz.with(|v| !list(v, "hide").iter().any(|n| *n == a)), move |on| {
                let v = d.viz.get_untracked();
                let rest = list(&v, "hide").iter().filter(|n| **n != b).cloned();
                d.show(json!({ "hide": if on { rest.collect::<Vec<_>>() } else { rest.chain([b.clone().into()]).collect() } }));
            })
        }).collect::<Vec<_>>();
        out.push(section("Visible columns", vec![view().mx(p(-9.0)).children(boxes)]));
        if !cols.is_empty() {
            out.push(section("Cell colors", vec![painter(d, res.clone(), rule)]));
        }
    }
    let shown: Vec<usize> = match kind.as_str() {
        "table" => (0..cols.len()).collect(),
        "pivot" => made.measures(),
        "map" => made.pick.ys.clone(),
        _ => r.ys.clone(),
    };
    out.push(section("Value format", vec![formats(d, res.clone(), shown, open, kind == "table" && made.on("totalRow", false))]));
    out
}

/// Isi peta: kolom letaknya, ukurannya, dan apa saja yang ditulis di atasnya.
fn map(d: Desk, res: &Rc<Res>, viz: &Value, made: &crate::model::Chart) -> Vec<View> {
    let cols = &res.cols;
    let Some(m) = &made.map else { return Vec::new() };
    let name = |i: Option<usize>| i.map_or(String::new(), |i| cols[i].name.clone());
    let numbers = |but: &[usize]| (0..cols.len()).filter(|i| cols[*i].is_num() && !extra(&cols[*i]) && !but.contains(i)).collect::<Vec<_>>();
    let (y, spots) = (made.pick.ys.first().copied(), atlas::spots(res, viz));
    let mut l = Vec::new();
    // Hasil yang punya letak dan nama wilayah bisa digambar dua-duanya.
    let both = spots.is_some() && matches!(atlas::plan(res, &json!({ "map": "regions" })), Ok(atlas::Plan::Lands(..)));
    if both {
        let on = m.area().is_some();
        l.push(seg_field("Show as", seg("Show as", move || on, vec![(false, "Points", ""), (true, "Regions", "")], move |on| d.show(json!({ "map": if on { json!("regions") } else { Value::Null }, "y": null, "zoom": null })))));
    }
    if let Some(area) = m.area() {
        l.push(pick(d, "Region names", name(made.pick.x), named(cols, atlas::texts(res)), move |v| d.show(json!({ "x": v, "area": null, "zoom": null }))));
        l.push(pick(d, "Map", area.into(), atlas::AREAS.map(|a| (a.0.to_string(), a.1.to_string())).into(), move |v| d.show(json!({ "area": v, "zoom": null }))));
        l.push(pick(d, "Measures", name(y), named(cols, numbers(&[])), move |v| d.show(json!({ "y": [v] }))));
    } else if let Some((lat, lon)) = spots {
        for (say, k, i) in [("Latitude", "lat", lat), ("Longitude", "lon", lon)] {
            l.push(pick(d, say, name(Some(i)), named(cols, numbers(&[])), move |v| d.show(json!({ k: v, "zoom": null }))));
        }
        if m.is_spots() {
            let none = std::iter::once((String::new(), "Same for all".to_string()));
            l.push(pick(d, "Size by", name(y), none.chain(named(cols, numbers(&[lat, lon]))).collect(), move |v| d.show(json!({ "y": if v.is_empty() { json!([]) } else { json!([v]) } }))));
            let can = (0..cols.len()).filter(|&i| !cols[i].role("metric") && !extra(&cols[i]) && !cols[i].is_num());
            l.push(pick(d, "Color by", name(made.pick.by), std::iter::once((String::new(), "None".to_string())).chain(named(cols, can)).collect(), move |v| d.show(json!({ "by": v }))));
        } else {
            l.push(pick(d, "Measures", name(y), named(cols, numbers(&[lat, lon])), move |v| d.show(json!({ "y": [v] }))));
        }
    }
    let mut more = Vec::new();
    if m.area().is_some() || m.is_spots() {
        more.push(seg_field("Names on the map", seg("Names on the map", move || d.viz.with(|v| v["labels"].as_str().unwrap_or("auto").to_string()), vec![("auto".to_string(), "Automatic", ""), ("all".into(), "All", ""), ("none".into(), "None", "")], move |v| d.show(json!({ "labels": v })))));
    }
    if m.area().is_some_and(|a| a != "us") {
        more.push(flag(d, "Always show the whole map", "whole", false));
    }
    // Tampilan yang disimpan juga berlaku di dashboard dan slide.
    let saved = viz["zoom"].is_array();
    more.push(view().child(dynamic(move || match d.seen.zoom.get() {
        Some(z) => Some(view().flex_row().child(link("pin", "Always start from this view", move || {
            d.seen.zoom.set(None);
            d.show(json!({ "zoom": z.kept() }));
        }))),
        None => saved.then(|| view().flex_row().child(link("undo", "Use the automatic view again", move || d.show(json!({ "zoom": null }))))),
    })));
    vec![section("Location", l), section("View", more)]
}

fn shapes(d: Desk, res: &Res, kind: &str) -> View {
    view().flex_row().flex_wrap().mx(p(-5.0)).mt(p(4.0)).gap(p(4.0)).accessible(true).label("Chart type").children(SHAPES.map(|(k, name, sign)| {
        let (no, on) = (blocked(k, res), k == kind);
        view().w(p(69.0)).min_h(p(55.0)).items_center().gap(p(5.0)).px(p(2.0)).pt(p(9.0)).pb(p(7.0)).rounded(p(8.0)).border(p(1.0)).border_color(if on { ACTION } else { fade(TILE, 0.0, 0.0) }).when(on, |v| v.bg(WASH)).text_color(if on { INK } else { INK2 })
            .focusable(true).accessible(true).role(AccessibilityRole::Radio).label(name).tooltip(hint(no.unwrap_or(name)))
            .opacity(if no.is_some() { 0.36f32 } else { 1.0 })
            .when(no.is_none(), |v| v.cursor_pointer().soft().hover(|s| s.bg(WASH).text_color(INK)).on_press(move || d.show(json!({ "type": k }))))
            .child(icon(sign, 18.0)).child(say(name, 600, 11.5, 13.8).text_center())
    }))
}
fn glyphs(d: Desk, now: Option<&str>) -> View {
    let one = |on: bool, name: &'static str, inside: AnyElement, v: Value| {
        row().w(p(32.0)).h(p(32.0)).justify_center().rounded(p(8.0)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Radio).label(name)
            .bg(if on { ACTION } else { fade(TILE, 0.0, 0.0) }).text_color(if on { ON_ACTION } else { INK2 }).soft().when(!on, |v| v.hover(|s| s.bg(WASH).text_color(INK))).on_press(move || d.show(json!({ "icon": v }))).child(inside)
    };
    let now = now.unwrap_or_default().to_string();
    view().flex_row().flex_wrap().gap(p(4.0)).mx(p(-5.0)).child(one(now.is_empty(), "Automatic", say("Auto", 600, 12.0, 18.0).into_element(), Value::Null)).children(GLYPHS.map(|g| one(now == g, g, icon(g, 17.0).into_element(), g.into())))
}

// Warna deret

/// Deret yang sedang tampil dan bisa diganti warnanya: kunci, nama, dan warnanya.
fn painted(c: &crate::model::Chart, viz: &Value, kind: &str) -> Vec<(String, String, usize)> {
    let is = |l: &[&str]| l.contains(&kind);
    if is(&["table", "pivot", "heat", "number"]) {
        return Vec::new();
    }
    if kind == "waterfall" {
        return WAYS.iter().map(|(k, name, slot)| (k.to_string(), name.to_string(), viz["paint"][*k].as_u64().map_or(*slot, |n| n as usize))).collect();
    }
    let (r, cols) = (&c.pick, &c.res.cols);
    let shift = kind == "row" && viz["stack"] == "change" && r.by.is_some_and(|b| cols[b].unit().is_some());
    let by = match kind {
        "share" | "pie" | "flow" => r.x,
        "funnel" | "trend" | "gauge" | "box" => None,
        "scatter" if !viz["by"].as_str().is_some_and(|b| !b.is_empty()) => None,
        "map" if c.map.as_ref().is_none_or(|m| !m.is_spots()) => return Vec::new(),
        _ if shift => None,
        _ => r.by,
    };
    let one = is(&["trend", "gauge", "box"]);
    let all: Vec<(String, String)> = match by {
        Some(b) => {
            let mut seen = HashSet::new();
            c.res.rows.iter().map(|row| &row[b]).filter_map(|v| {
                let k = crate::model::key_of(v);
                seen.insert(k.clone()).then(|| (k, c.opts.name(v, &cols[b])))
            }).collect()
        }
        None if is(&["scatter", "map"]) => vec![(String::new(), "Points".into())],
        None => r.ys.iter().take(if one || kind == "funnel" { 1 } else { usize::MAX }).map(|&i| (format!("m:{}", cols[i].name), cols[i].label.clone())).collect(),
    };
    all.into_iter().filter_map(|(k, name)| {
        let slot = c.slots.get(&k).copied().or(one.then_some(0)).filter(|s| *s < COLORS)?;
        Some((k, name, slot))
    }).take(12).collect()
}
/// Enam warna ini sudah diuji terbedakan, jadi tidak ada warna bebas.
fn table_style(d: Desk, c: &crate::model::Chart) -> View {
    let mut fields = Vec::new();
    let cols = &c.res.cols;
    let (total, groups) = if c.opts.kind == "pivot" {
        crate::table::pivot_totals(c)
    } else {
        fields.push(flag(d, "Total row", "totalRow", false));
        let modes = [("", "None"), ("row", "Row number"), ("rank", "Rank by a column")];
        let default = cols.iter().find(|col| col.is_num()).unwrap_or(&cols[0]).name.clone();
        let choices = modes.map(|(k, label)| (k.into(), label.into())).to_vec();
        fields.push(pick(d, "Number column", c.text("numberColumn").into(), choices, move |mode| {
            d.show(json!({
                "numberColumn": (!mode.is_empty()).then_some(&mode),
                "rankBy": (mode == "rank").then_some(&default),
                "rankAscending": null
            }));
        }));
        if c.text("numberColumn") == "rank" {
            fields.push(pick(d, "Rank by", c.text("rankBy").into(), named(cols, 0..cols.len()), move |name| d.show(json!({ "rankBy": name }))));
            fields.push(flag(d, "Lowest first", "rankAscending", false));
        }
        (c.on("totalRow", false) && !c.res.rows.is_empty(), false)
    };
    for (key, title, active) in [("headerColor", "Header", true), ("totalColor", "Total", total), ("subtotalColor", "Subtotals", groups)] {
        if active {
            fields.push(band_color(d, key, title, c.text(key)));
        }
    }
    section("Style", fields)
}

fn band_color(d: Desk, key: &'static str, title: &'static str, now: &str) -> View {
    let palette = [("", "Automatic"), ("#e2e8f0", "Mist"), ("#bde9dc", "Mint"), ("#ffc91b", "Gold"),
        ("#212c5f", "Navy"), ("#4355c9", "Blue"), ("#0f6b5f", "Teal"), ("#873e70", "Plum"), ("#222936", "Slate")];
    let choices = palette.into_iter().map(|(code, label)| {
        let button = row().w(p(26.0)).h(p(26.0)).justify_center().rounded(p(13.0)).border(p(2.0))
            .border_color(if code == now { INK } else { fade(TILE, 0.0, 0.0) })
            .cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Radio)
            .label(format!("{title} {label}")).tooltip(hint(label))
            .on_press(move || d.show(json!({ key: (!code.is_empty()).then_some(code) })));
        match crate::hue::read(code) {
            Some(rgb) => button.child(view().w(p(18.0)).h(p(18.0)).rounded(p(9.0)).bg(crate::hue::solid(rgb))),
            None => button.child(say("A", 650, 13.0, 18.0).text_color(INK)),
        }
    }).collect::<Vec<_>>();
    let me = element_ref();
    let picked = crate::hue::read(now).filter(|_| !palette.iter().any(|(code, _)| *code == now));
    let custom = row().element_ref(&me).w(p(26.0)).h(p(26.0)).justify_center().rounded(p(13.0))
        .border(p(2.0)).border_color(if picked.is_some() { INK } else { fade(TILE, 0.0, 0.0) })
        .cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button)
        .label(format!("{title} custom color")).tooltip(hint("Custom color"))
        .child(match picked {
            Some(rgb) => view().w(p(18.0)).h(p(18.0)).rounded(p(9.0)).bg(crate::hue::solid(rgb)),
            None => view().child(icon("palette", 16.0)),
        })
        .on_press(move || d.sh.panel_by(&me, 252.0, move || {
            let current = d.viz.with_untracked(|v| v[key].as_str().and_then(crate::hue::read));
            let draft = signal(current.unwrap_or([67, 85, 201]));
            view().p(p(14.0)).gap(p(10.0))
                .child(crate::picks::any(224.0, move || draft.get(), move |_, code| {
                    if let Some(rgb) = crate::hue::read(code) {
                        draft.set(rgb);
                    }
                }))
                .child(button(Kind::Soft, "", "Apply color").justify_center().on_press(move || {
                    let code = crate::hue::hex(draft.get_untracked());
                    d.sh.shut();
                    d.show(json!({ key: code }));
                }))
        }));
    seg_field(title, row().flex_wrap().gap(p(1.0)).children(choices).child(custom))
}

fn colors(d: Desk, all: Vec<(String, String, usize)>, own: bool) -> View {
    let all = Rc::new(all);
    let rows = all.iter().map(|(key, name, slot)| {
        let (key, slot) = (key.clone(), *slot);
        row().min_h(p(30.0)).gap(p(10.0)).child(say(name.clone(), 550, 14.0, 21.0).truncate().flex_1()).child(row().gap(p(6.0)).children(HUES.iter().enumerate().map(|(i, hue)| {
            let (key, all) = (key.clone(), all.clone());
            row().w(p(26.0)).h(p(26.0)).m(p(-4.0)).justify_center().rounded(p(13.0)).border(p(2.0)).border_color(if slot == i { INK } else { fade(TILE, 0.0, 0.0) }).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Radio).label(*hue).tooltip(hint(hue))
                .child(view().w(p(18.0)).h(p(18.0)).rounded(p(9.0)).bg(series(Some(i))))
                .on_press(move || {
                    let mut paint = crate::ask::plain(&d.viz.get_untracked()["paint"]);
                    // Warna yang sudah dipakai deret lain ditukar, supaya tidak ada dua deret yang kembar.
                    if let Some(twin) = all.iter().find(|o| o.0 != key && o.2 == i) {
                        paint[&twin.0] = slot.into();
                    }
                    paint[&key] = i.into();
                    d.show(json!({ "paint": paint }));
                })
        })))
    }).collect::<Vec<_>>();
    section("Colors", vec![view().children(rows).when(own, |v| v.child(row().mt(p(8.0)).child(link("", "Use automatic colors", move || {
        forget(&d.name());
        d.show(json!({ "paint": null, "colors": null }));
    }))))])
}

// Target dari pertanyaan lain

/// Naik atau turun yang dianggap bagus.
fn direction(d: Desk) -> View {
    seg("Good direction", move || d.viz.with(|v| v["good"] == "down"), vec![(false, "Up", "arrowUp"), (true, "Down", "arrowDown")], move |down| d.show(json!({ "good": if down { "down" } else { "up" } })))
}
/// Isian target: angka yang diketik, atau angka dari pertanyaan lain. name: tulisan di atas angkanya.
fn goal(d: Desk, viz: &Value, name: &'static str) -> Vec<View> {
    let (now, far) = (move || crate::ask::plain(&d.viz.get_untracked()["goal"]), viz["goal"]["card"].is_i64());
    let mut two = if far { view().gap(p(12.0)).child(aim(d, name)) } else { row().items_start().gap(p(12.0)).child({
        let text = signal(viz["goal"]["value"].as_f64().map_or(String::new(), written));
        // Angka yang berubah tanpa diketik, misalnya karena dibatalkan, ditulis lagi di isiannya.
        effect(move || {
            let v = d.viz.with(|v| v["goal"]["value"].as_f64());
            if text.with_untracked(|t| read_num(t).is_ok_and(|n| n != v)) {
                text.set(v.map_or(String::new(), written));
            }
        });
        typed(name, "None", text, move |n| {
            let mut g = now();
            d.show(json!({ "goal": n.map_or(Value::Null, |n| { g["value"] = n; g }) }));
        }).flex_1()
    }) };
    // Muncul begitu targetnya ada, tanpa membuat ulang isian angka yang sedang diketik.
    let some = aimed_at(d);
    two = two.child(dynamic(move || some.get().then(|| {
        let text = now()["label"].as_str().unwrap_or_default().to_string();
        live("Goal name", if far { "Same as the peek" } else { "Target" }, &text, move |t| {
            let mut g = now();
            g["label"] = t.into();
            d.show(json!({ "goal": g }));
        }).when(!far, |v| v.flex_1())
    })));
    vec![two, if far { aim_more(d) } else { aim_link(d) }]
}
fn aimed_at(d: Desk) -> Memo<bool> {
    computed(move || d.viz.with(|v| v["goal"].is_object()))
}
fn aim_link(d: Desk) -> View {
    let me = element_ref();
    let open = { let me = me.clone(); move || choose(d, &me) };
    view().flex_row().mt(p(-4.0)).child(link("target", "Use a number from a peek", open).element_ref(&me))
}
/// Pertanyaan yang angkanya jadi target. Diklik untuk menggantinya.
fn aim(d: Desk, name: &'static str) -> View {
    let (me, id) = (element_ref(), d.viz.with_untracked(|v| v["goal"]["card"].as_i64()));
    let said = move || {
        let known = d.target.with(|t| t.as_ref().filter(|t| t.0["card"].as_i64() == id).map(|t| t.1.name.clone())).filter(|n| !n.is_empty());
        SharedString::from(known.or_else(|| d.sh.library.with(|l| l.iter().flat_map(|l| l.iter()).find(|x| x.kind == "card" && Some(x.id) == id).map(|x| x.name.clone()))).unwrap_or_default())
    };
    let open = { let me = me.clone(); move || choose(d, &me) };
    field(name, row().h(p(36.0)).pl(p(11.0)).pr(p(3.0)).gap(p(4.0)).rounded(p(8.0)).border(p(1.0)).border_color(EDGE).bg(CARD).soft().hover(|s| s.border_color(INK3))
        .child(row().element_ref(&me).flex_1().min_w(p(0.0)).h(p(34.0)).gap(p(8.0)).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Button).label("Choose another peek").on_press(open)
            .child(icon("target", 15.0).text_color(INK3)).child(say(said, 550, 14.0, 21.0).text_color(INK).truncate().flex_1()))
        .child(tool("Remove goal", 28.0, icon("x", 14.0)).on_press(move || d.show(json!({ "goal": null })))))
}
/// Kolomnya kalau angkanya lebih dari satu, dan keterangan tentang angkanya.
fn aim_more(d: Desk) -> View {
    view().child(dynamic(move || {
        let t = d.target.with(|t| t.as_ref().filter(|t| d.viz.with_untracked(wanted).as_ref() == Some(&t.0)).map(|t| t.1.clone()))?;
        let note = match (&t.error, t.many) {
            (Some(e), _) => Some((e.clone(), DANGER)),
            (_, true) => Some(("This peek has several rows. The goal uses the first one.".to_string(), INK2)),
            _ => None,
        };
        let cols = (t.cols.len() > 1).then(|| pick(d, "Number to use", t.col.clone().unwrap_or_default(), t.cols.clone(), move |c| {
            let mut g = crate::ask::plain(&d.viz.get_untracked()["goal"]);
            g["col"] = c.into();
            d.show(json!({ "goal": g }));
        }));
        Some(view().gap(p(8.0)).children(cols).children(note.map(|(t, ink)| say(t, 450, 12.5, 18.75).text_color(ink))))
    }))
}
/// Pilih pertanyaannya. Yang tidak punya angka tidak jadi dipakai.
fn choose(d: Desk, me: &ElementRef) {
    let (sh, me) = (d.sh, me.clone());
    d.work(async move {
        if sh.library.with_untracked(Option::is_none) {
            sh.read_library().await;
        }
        let mine = d.card.with_untracked(|c| c.as_ref().and_then(|c| c.id));
        sh.panel_by(&me, 340.0, move || saved(sh, mine, None, move |id| d.work(async move {
            let t = match post::<Target>("/api/goal", json!({ "card": id })).await {
                Ok(t) => t,
                Err(e) => return sh.failed(&e),
            };
            if let (None, Some(e)) = (&t.col, &t.error) {
                return sh.toast(format!("{} can't be the goal. {e}", t.name), true, None);
            }
            let mut g = crate::ask::plain(&d.viz.get_untracked()["goal"]);
            unset(&mut g, "value");
            (g["card"], g["col"]) = (id.into(), t.col.clone().into());
            batch(|| {
                d.target.set(Some((json!({ "card": id, "col": t.col }), Rc::new(t))));
                d.show(json!({ "goal": g }));
            });
        })));
    });
}

// Isian yang langsung berlaku saat diketik

/// Kotak angka. Selama isinya belum terbaca sebagai angka, tidak ada yang berubah.
fn number(_: Desk, name: &'static str, hold: &'static str, now: Option<f64>, set: impl Fn(Option<Value>) + 'static) -> View {
    typed(name, hold, signal(now.map_or(String::new(), written)), set)
}
fn typed(name: &'static str, hold: &'static str, text: Signal<String>, set: impl Fn(Option<Value>) + 'static) -> View {
    field(name, boxed(bound(text, hold, false).on_change(move |t: &str| {
        text.set(t.to_string());
        if let Ok(n) = read_num(t) {
            set(n.map(json_num));
        }
    })))
}
fn written(v: f64) -> String {
    let t = json_num(v).to_string();
    if prefs().indonesian { t.replace('.', ",") } else { t }
}
fn live(name: &'static str, hold: &'static str, now: &str, set: impl Fn(String) + 'static) -> View {
    let text = signal(now.to_string());
    field(name, boxed(line(text, hold, false).on_change(move |t: &str| set(t.to_string()))))
}

// Format nilai

fn styles(c: &Col) -> Vec<(String, String)> {
    let all: &[(&str, &str)] = if c.role("change") {
        &[("", "Automatic (percent)"), ("number", "Number"), ("plain", "As is")]
    } else if c.is_num() {
        &[("", "Automatic"), ("number", "Number"), ("money", "Money"), ("percent", "Percent"), ("compact", "Compact (K, M)"), ("plain", "As is")]
    } else if c.is_time() {
        &[("", "Readable date"), ("raw", "As is")]
    } else {
        &[("", "Text"), ("link", "Link"), ("email", "Email"), ("image", "Image from its address")]
    };
    all.iter().map(|(k, n)| (k.to_string(), if k.is_empty() && c.is_num() && c.means("money") { "Automatic (money)".into() } else { n.to_string() })).collect()
}
/// Kepala yang bisa dibuka, dan isinya di bawahnya.
fn fold(name: impl IntoReactive<SharedString>, mark: Option<View>, on: bool, flip: impl Fn() + 'static) -> View {
    row().min_h(p(33.0)).px(p(10.0)).py(p(4.0)).gap(p(9.0)).rounded(p(8.0)).cursor_pointer().soft().hover(|s| s.bg(WASH)).focusable(true).accessible(true).role(AccessibilityRole::Button).on_press(flip)
        .when_some(mark, |v, m| v.child(m)).child(say(name, 550, 13.5, 20.0).flex_1()).child(icon(if on { "chevUp" } else { "chevDown" }, 14.0).text_color(INK3))
}
fn formats(d: Desk, res: Rc<Res>, shown: Vec<usize>, open: Signal<Option<String>>, totals: bool) -> View {
    view().mx(p(-9.0)).children(shown.into_iter().map(move |i| {
        let res = res.clone();
        let name = res.cols[i].name.clone();
        let is = computed(move || open.with(|o| o.as_ref() == Some(&name)));
        view().overflow_hidden().child(dynamic(move || {
            let (c, on) = (&res.cols[i], is.get());
            let name = c.name.clone();
            view().child(fold(c.label.clone(), None, on, move || {
                glide();
                open.set((!on).then(|| name.clone()));
            })).when(on, |v| v.child(format_box(d, c, totals).fade(180.0)))
        }))
    }))
}
fn format_box(d: Desk, c: &Col, totals: bool) -> View {
    let name = c.name.clone();
    let now = d.viz.get_untracked()["formats"][&name].clone();
    let text = |k: &str| now[k].as_str().unwrap_or_default().to_string();
    let up = move |k: &'static str, v: Value| {
        let viz = d.viz.get_untracked();
        let (mut all, mut f) = (crate::ask::plain(&viz["formats"]), crate::ask::plain(&viz["formats"][&name]));
        if v.is_null() || v == "" { unset(&mut f, k) } else { f[k] = v }
        all[&name] = f;
        d.show(json!({ "formats": all }));
    };
    let (a, b, e) = (up.clone(), up.clone(), up.clone());
    let style = signal(text("style"));
    view().px(p(10.0)).pt(p(6.0)).pb(p(12.0)).gap(p(10.0))
        .child(field("Style", select(d.sh, "Style", move || style.get(), styles(c), move |v| {
            style.set(v.clone());
            a("style", v.into());
        })))
        .when(c.is_num(), |v| {
            let many = signal(now["decimals"].as_i64());
            let all = std::iter::once((None, "Automatic".to_string())).chain((0..=4).map(|n| (Some(n), n.to_string()))).collect();
            v.child(row().items_start().gap(p(12.0)).child(field("Decimals", select(d.sh, "Decimals", move || many.get(), all, move |v| {
                many.set(v);
                b("decimals", v.map_or(Value::Null, Value::from));
            })).flex_1()).child(live("Suffix", "e.g. kg", &text("suffix"), move |t| e("suffix", t.into())).flex_1()))
        })
        .when(totals && crate::table::can_total(c), |v| {
            let mode = signal(text("total"));
            let choices = [("", "Automatic"), ("sum", "Sum"), ("average", "Average"), ("none", "None")];
            let all = choices.map(|(k, label)| (k.to_string(), label.to_string())).to_vec();
            v.child(field("Total", select(d.sh, "Total", move || mode.get(), all, move |value| {
                mode.set(value.clone());
                up("total", value.into());
            })))
        })
        .child(when(move || style.with(|s| s == "image"), || note("alert", "Images are loaded from their original address on the internet.", false)))
}

// Aturan warna sel

fn painter(d: Desk, res: Rc<Res>, open: Signal<Option<usize>>) -> View {
    let all = move || d.viz.with_untracked(|v| list(v, "rules").to_vec());
    let put = move |l: Vec<Value>| d.show(json!({ "rules": if l.is_empty() { Value::Null } else { l.into() } }));
    // Aturan untuk kolom yang sedang tidak ada tetap disimpan, hanya tidak ditampilkan.
    let r2 = res.clone();
    let shown = computed(move || d.viz.with(|v| list(v, "rules").iter().enumerate().filter(|(_, r)| r2.cols.iter().any(|c| r["col"] == c.name)).map(|(i, r)| (i, r["col"].clone(), r["op"].clone())).collect::<Vec<_>>()));
    let twice = computed(move || shown.with(|l| l.iter().enumerate().any(|(k, a)| l[k + 1..].iter().any(|b| a.1 == b.1))));
    let add = {
        let res = res.clone();
        move || {
            let hide = d.viz.with_untracked(|v| list(v, "hide").to_vec());
            let free: Vec<&Col> = res.cols.iter().filter(|c| !hide.iter().any(|h| *h == c.name)).collect();
            let Some(c) = free.iter().find(|c| rules::kind(c) == rules::Kind::Num && !is_key(c)).or(free.first()).copied().or(res.cols.first()) else { return };
            let mut l = all();
            l.push(json!({ "col": c.name, "op": rules::ops(rules::kind(c))[0].0, "tone": "bad" }));
            open.set(Some(l.len() - 1));
            put(l);
        }
    };
    view().child(dynamic(move || {
        let (list_, at) = (shown.get(), open.get());
        view().mx(p(-9.0)).children(list_.iter().enumerate().map(|(k, (i, ..))| {
            let (i, res) = (*i, res.clone());
            let head = {
                let res = res.clone();
                move || d.viz.with(|v| {
                    let r = &list(v, "rules")[i.min(list(v, "rules").len().saturating_sub(1))];
                    let c = res.cols.iter().find(|c| r["col"] == c.name).cloned().unwrap_or_default();
                    let f = Fmt::read(Some(&v["formats"][&c.name]));
                    SharedString::from(rules::text(r, &c, &f, v["formats"][&c.name]["title"].as_str().filter(|t| !t.is_empty()).unwrap_or(&c.label)))
                })
            };
            let tone = move || d.viz.with(|v| list(v, "rules").get(i).and_then(|r| rules::tone(r["tone"].as_str()?)).unwrap_or((WASH, EDGE)));
            let mark = view().w(p(14.0)).h(p(14.0)).flex_none().rounded(p(4.0)).border(p(1.5)).bg(move || tone().0).border_color(move || tone().1);
            let on = at == Some(i);
            let above = k.checked_sub(1).map(|k| list_[k].0);
            view().child(fold(head, Some(mark), on, move || open.set((!on).then_some(i)))).when(on, |v| v.child(rule_box(d, res, i, above, open)))
        }))
    }))
        .child(when(move || twice.get(), || say("If several rules fit a cell, the top one is used.", 450, 12.5, 18.75).text_color(INK2).my(p(6.0))))
        .child(row().mt(p(6.0)).child(small("plus", "Add a rule").on_press(add)))
}
/// Penyunting satu aturan. above: aturan yang tampil tepat di atasnya.
fn rule_box(d: Desk, res: Rc<Res>, i: usize, above: Option<usize>, open: Signal<Option<usize>>) -> View {
    let all = move || d.viz.with_untracked(|v| list(v, "rules").to_vec());
    let put = move |l: Vec<Value>| d.show(json!({ "rules": if l.is_empty() { Value::Null } else { l.into() } }));
    let set = move |f: &dyn Fn(&mut Value)| {
        let mut l = all();
        if let Some(r) = l.get_mut(i) {
            f(r);
            put(l);
        }
    };
    let now = all().get(i).cloned().unwrap_or_default();
    let c = res.cols.iter().find(|c| now["col"] == c.name).cloned().unwrap_or_default();
    let kind = rules::kind(&c);
    let pct = kind == rules::Kind::Num && d.viz.with_untracked(|v| is_pct(&c, &Fmt::read(Some(&v["formats"][&c.name]))));
    let text = |k: &str| now[k].as_str().unwrap_or_default().to_string();
    let one = |k: &'static str, name: &'static str| {
        if kind == rules::Kind::Num {
            // Persen ditulis sebagai 12, disimpan sebagai 0.12.
            let had = now[k].as_f64().map(|n| if pct { format!("{:.12}", n * 100.0).parse().unwrap_or(n * 100.0) } else { n });
            return number(d, name, "", had, move |v| set(&|r| match &v {
                None => unset(r, k),
                Some(n) => r[k] = if pct { json_num(n.as_f64().unwrap_or(0.0) / 100.0) } else { n.clone() },
            })).flex_1();
        }
        live(name, if kind == rules::Kind::Time { "YYYY-MM-DD" } else { "" }, &text(k), move |t| set(&|r| if t.trim().is_empty() { unset(r, k) } else { r[k] = t.trim().into() })).flex_1()
    };
    let op = text("op");
    let boxes = match rules::needs(&op) {
        [] => None,
        [_] => Some(row().child(one("a", if kind == rules::Kind::Time { "Date" } else if pct { "Value (%)" } else { "Value" }))),
        _ => Some(row().items_start().gap(p(12.0)).child(one("a", if pct { "From (%)" } else { "From" })).child(one("b", if pct { "To (%)" } else { "To" }))),
    };
    let r2 = res.clone();
    view().px(p(10.0)).pt(p(6.0)).pb(p(12.0)).gap(p(10.0))
        .child(pick(d, "Column", c.name.clone(), named(&res.cols, 0..res.cols.len()), move |v| set(&|r| {
            let to = r2.cols.iter().find(|c| c.name == v).cloned().unwrap_or_default();
            if rules::kind(&to) != kind {
                *r = json!({ "op": rules::ops(rules::kind(&to))[0].0, "tone": r["tone"] });
            }
            r["col"] = v.clone().into();
        })))
        .child(pick(d, "Condition", op, rules::ops(kind).iter().map(|(k, n)| (k.to_string(), n.to_string())).collect(), move |v| set(&|r| r["op"] = v.clone().into())))
        .children(boxes)
        .child(seg_field("Color", row().gap(p(4.0)).children(rules::TONES.map(|(t, name)| {
            let (bg, ink) = rules::tone(t).unwrap_or((WASH, EDGE));
            row().w(p(30.0)).h(p(30.0)).justify_center().rounded(p(15.0)).border(p(2.0)).border_color(move || if d.viz.with(|v| list(v, "rules").get(i).is_some_and(|r| r["tone"] == t)) { INK } else { fade(TILE, 0.0, 0.0) }).cursor_pointer().focusable(true).accessible(true).role(AccessibilityRole::Radio).label(name).tooltip(hint(name))
                .on_press(move || set(&|r| r["tone"] = t.into())).child(view().w(p(22.0)).h(p(22.0)).rounded(p(11.0)).bg(bg).border(p(1.5)).border_color(ink))
        }))))
        .child(row().gap(p(8.0)).when_some(above, |v, up| v.child(small("arrowUp", "Move up").on_press(move || {
            let mut l = all();
            if l.len() > i.max(up) {
                l.swap(i, up);
                open.set(Some(up));
                put(l);
            }
        }))).child(small("trash", "Remove").on_press(move || {
            let mut l = all();
            if i < l.len() {
                l.remove(i);
            }
            open.set(None);
            put(l);
        })))
}
