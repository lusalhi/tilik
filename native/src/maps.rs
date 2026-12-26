//! Grafik peta: wilayah yang diwarnai menurut angkanya, titik di letak aslinya, dan kisi kalau letaknya dikelompokkan.
use crate::atlas::{Area, Flat, Land, Plan, Room, View, area, drawn, holds, plain, plan, room, span};
use crate::cells::{Levels, between};
use crate::data::{Col, Res};
use crate::format::{Fmt, brief, num, number, show};
use crate::look::*;
use crate::model::*;
use crate::plot::*;
use crate::sketch::{Op, Side, Sketch, circle};
use nsh_core::prelude::AdaptiveColor;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::rc::Rc;

/// Sejauh apa petanya diperbesar, dan pusatnya bergeser berapa kali lebar isinya.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    pub by: f64,
    pub x: f64,
    pub y: f64,
    /// Bagian peta yang kelihatan: tengah, lebar, dan tingginya di peta datarnya.
    view: (Flat, [f64; 4]),
}
impl Zoom {
    /// Yang disimpan bersama pertanyaannya. Bagian petanya, bukan perbesarannya, supaya bagian yang sama tetap kelihatan utuh di
    /// kotak yang bentuknya lain, dan saat datanya bertambah.
    pub fn kept(&self) -> Value {
        let r = |v: f64| (v * 1e3).round() / 1e3;
        let (flat, [x, y, w, h]) = self.view;
        json!([flat.id(), r(x), r(y), r(w), r(h)])
    }
}
/// Yang dibutuhkan untuk menggeser dan memperbesar petanya.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pan {
    pub now: Zoom,
    /// Lebar isinya di layar sebelum diperbesar.
    span: f64,
    /// Perbesaran terkecil, yaitu saat seluruh petanya kelihatan.
    least: f64,
    /// Sejauh apa pusatnya boleh bergeser.
    reach: Room,
    /// Tengah tempatnya di layar.
    mid: (f64, f64),
    /// Tengah dan lebar isinya di peta datarnya.
    home: (Flat, f64, f64, f64),
}
const MOST: f64 = 60.0;
impl Pan {
    /// Perbesaran dan pusat ini, dijaga supaya petanya tidak hilang dari pandangan.
    fn held(&self, by: f64, x: f64, y: f64) -> Zoom {
        let (by, x, y) = (by.clamp(self.least, MOST), x.clamp(self.reach.0, self.reach.2), y.clamp(self.reach.1, self.reach.3));
        let ((flat, cx, cy, wide), one) = (self.home, self.home.3 / self.span / by);
        Zoom { by, x, y, view: (flat, [cx + x * wide, cy + y * wide, self.mid.0 * 2.0 * one, self.mid.1 * 2.0 * one]) }
    }
    /// Perbesaran yang membuat bagian peta itu kelihatan utuh, kalau peta datarnya masih yang sama.
    fn onto(&self, flat: &str, [x, y, w, h]: [f64; 4]) -> Option<Zoom> {
        let (my, cx, cy, wide) = self.home;
        (flat == my.id() && w > 0.0 && h > 0.0).then(|| self.held((self.mid.0 * 2.0 / w).min(self.mid.1 * 2.0 / h) * wide / self.span, (x - cx) / wide, (y - cy) / wide))
    }
    fn saved(&self, v: &Value) -> Option<Zoom> {
        let at = |i: usize| v[i].as_f64();
        self.onto(v[0].as_str()?, [at(1)?, at(2)?, at(3)?, at(4)?])
    }
    pub fn drag(&self, from: Zoom, dx: f64, dy: f64) -> Zoom {
        self.held(from.by, from.x - dx / self.span / from.by, from.y - dy / self.span / from.by)
    }
    pub fn grow(&self, by: f64) -> Zoom {
        self.grow_at(by, self.mid)
    }
    /// Yang ada di titik itu tetap di sana setelah diperbesar.
    pub fn grow_at(&self, by: f64, (x, y): (f64, f64)) -> Zoom {
        let to = (self.now.by * by).clamp(self.least, MOST);
        let k = (1.0 / self.now.by - 1.0 / to) / self.span;
        self.held(to, self.now.x + (x - self.mid.0) * k, self.now.y + (y - self.mid.1) * k)
    }
    pub fn can(&self, by: f64) -> bool {
        (self.grow(by).by - self.now.by).abs() > 1e-6
    }
}

/// Lintang dan bujur sebuah baris. Nol koma nol biasanya berarti letaknya tidak pernah diisi.
pub fn place(lat: &Value, lon: &Value) -> Option<(f64, f64)> {
    let (lat, lon) = (number(lat)?, number(lon)?);
    (lat.abs() <= 90.0 && lon.abs() <= 180.0 && (lat != 0.0 || lon != 0.0)).then_some((lat, lon))
}
/// Sesuaikan peran kolomnya. Hasilnya kolom lintang dan bujur kalau yang digambar titik.
pub fn pick(res: &Res, viz: &Value, pick: &mut Pick) -> Option<(usize, usize)> {
    let cols = &res.cols;
    let at = |v: &Value| v.as_str().and_then(|n| cols.iter().position(|c| c.name == n));
    let asked: Vec<usize> = viz["y"].as_array().into_iter().flatten().filter_map(at).filter(|&i| cols[i].is_num()).take(1).collect();
    let tagged = cols.iter().any(|c| c.role("dim") || c.role("metric"));
    let nums = |but: [usize; 2]| cols.iter().enumerate().filter(move |(i, c)| c.is_num() && !extra(c) && !but.contains(i) && if tagged { c.role("metric") } else { !is_key(c) }).map(|p| p.0).collect::<Vec<_>>();
    match plan(res, viz) {
        Ok(Plan::Lands(x, _)) => {
            (pick.x, pick.by) = (Some(x), None);
            pick.ys = if asked.is_empty() { nums([x; 2]).into_iter().take(1).collect() } else { asked };
            None
        }
        Ok(Plan::Spots(lat, lon)) => {
            (pick.x, pick.by) = (None, at(&viz["by"]));
            let free = nums([lat, lon]);
            pick.nums.retain(|i| *i != lat && *i != lon);
            pick.ys = if viz["y"].is_array() { asked } else if tagged || free.len() == 1 { free.into_iter().take(1).collect() } else { Vec::new() };
            Some((lat, lon))
        }
        Err(_) => None,
    }
}

/// Angka satu wilayah, dan tulisan di datanya yang menyebut wilayah itu.
struct Held {
    v: Option<f64>,
    raw: Vec<Value>,
}
struct Pin {
    lon: f64,
    lat: f64,
    row: usize,
    /// Nomor kelompok warnanya.
    s: usize,
    v: Option<f64>,
}
enum Body {
    Lands { area: &'static Area, x: usize, held: BTreeMap<usize, Held>, best: Option<usize>, own: bool },
    Spots { pins: Vec<Pin>, title: Option<usize>, most: f64 },
    /// Kotaknya: bujur dan lintang kiri bawahnya, lebarnya, nomor barisnya, dan nilainya.
    Grid { cells: Vec<(f64, f64, usize, f64)>, size: (f64, f64), best: Option<usize> },
}
/// Isi peta yang tidak bergantung pada ukurannya. Disiapkan sekali untuk satu hasil.
pub struct Map {
    body: Body,
    levels: Levels,
    flat: Flat,
    /// Yang dimuatkan ke tempatnya, dan seluruh petanya.
    frame: Room,
    whole: Room,
    /// Keterangan tentang baris yang tidak bisa ditaruh di peta.
    lost: String,
    /// Bentuk ribuan titik yang terakhir digambar, karena petanya digambar ulang setiap kali yang ditunjuk berganti.
    heaps: RefCell<Option<([u64; 5], Heaps)>>,
}
/// Kelompok dan bentuknya, dari yang paling bawah.
type Heaps = Vec<(usize, String)>;

/// Mulai selebar ini, dalam derajat, bentuk benua di peta datar sudah terlalu melar.
const BROAD: f64 = 110.0;
/// Mulai setinggi ini, keterangan di bawah petanya dapat tempat.
const HEAD: f64 = 200.0;
fn all_of(a: &Area, flat: Flat) -> Room {
    room(a.regions.iter().flat_map(|r| &r.rings).flatten().map(|p| flat.at(p.0, p.1))).unwrap_or((0.0, 0.0, 1.0, 1.0))
}
/// Lebarkan sebuah kotak dari tengahnya sampai sedikitnya selebar dan setinggi `least`, lalu beri ruang di sekelilingnya.
fn roomy(r: Room, least: f64) -> Room {
    let side = |a: f64, b: f64| {
        let (mid, half) = ((a + b) / 2.0, (b - a).max(least) / 2.0 * 1.12);
        (mid - half, mid + half)
    };
    let ((l, r), (t, b)) = (side(r.0, r.2), side(r.1, r.3));
    (l, t, r, b)
}
/// "Foo, Bar, and 3 more"
fn listed(names: &[String]) -> String {
    match names {
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b}, and {c}"),
        [a, b, c, rest @ ..] => format!("{a}, {b}, {c}, and {} more", rest.len()),
        [] => String::new(),
    }
}

impl Map {
    pub fn new(c: &Chart) -> Option<Map> {
        match plan(&c.res, &c.viz).ok()? {
            Plan::Lands(x, a) => Some(Map::lands(c, x, a)),
            Plan::Spots(lat, lon) => match (c.res.cols[lat].bin_width, c.res.cols[lon].bin_width, c.pick.ys.first()) {
                (Some(h), Some(w), Some(&y)) => Some(Map::grid(c, (lat, lon), (w, h), y)),
                _ => Some(Map::spots(c, lat, lon)),
            },
        }
    }
    fn lands(c: &Chart, x: usize, area: &'static Area) -> Map {
        let (cols, y) = (&c.res.cols, c.pick.ys.first().copied());
        let (mut held, mut lost, mut own): (BTreeMap<usize, Held>, Vec<String>, bool) = Default::default();
        // Nama yang sama tidak dicari berkali-kali.
        let mut known: HashMap<String, Option<usize>> = HashMap::new();
        for r in &c.res.rows {
            let (raw, v) = (&r[x], y.and_then(|y| number(&r[y])));
            let k = key_of(raw);
            let first = !known.contains_key(&k);
            let Some(i) = *known.entry(k).or_insert_with(|| area.of(raw)) else {
                if first {
                    lost.push(c.opts.name(raw, &cols[x]));
                }
                continue;
            };
            let h = held.entry(i).or_insert(Held { v: None, raw: Vec::new() });
            h.v = match (h.v, v) {
                (Some(a), Some(b)) => Some(a + b),
                (a, b) => a.or(b),
            };
            if first {
                let g = &area.regions[i];
                own |= g.own != g.name && raw.as_str().is_some_and(|s| plain(s).contains(&plain(&g.own)));
                h.raw.push(raw.clone());
            }
        }
        let levels = Levels::apart(&held.values().filter_map(|h| h.v).collect::<Vec<_>>());
        let best = peak(&held.values().map(|h| h.v).collect::<Vec<_>>()).and_then(|k| held.keys().nth(k).copied());
        let lost = match lost.len() {
            0 => String::new(),
            _ if held.is_empty() => format!("None of these names are on this map: {}.", listed(&lost)),
            1 => format!("{} is not on this map.", lost[0]),
            n => format!("{n} names are not on this map: {}.", listed(&lost)),
        };
        let (mut flat, mut whole) = match area.id {
            "us" => (Flat::States, all_of(area, Flat::States)),
            "id" => (Flat::Near, all_of(area, Flat::Near)),
            _ => (Flat::Globe, all_of(area, Flat::Globe)),
        };
        let mut frame = whole;
        // Kalau datanya hanya di sebagian peta, bagian itu yang ditampilkan.
        if flat != Flat::States && !c.on("whole", false) {
            let near = |p: &(f64, f64)| Flat::Near.at(p.0, p.1);
            let some = held.keys().flat_map(|&i| {
                let rings = &area.regions[i].rings;
                // Pulau kecil yang jauh, misalnya milik Prancis dan Spanyol, tidak ikut menentukan.
                let main = span(&rings[0]);
                rings.iter().filter(move |r| span(r) >= main * 0.05)
            });
            if let Some(r) = room(some.flatten().map(near)) {
                let (r, all) = (roomy(r, if area.id == "id" { 5.0 } else { 16.0 }), all_of(area, Flat::Near));
                if r.2 - r.0 <= BROAD && ((all.2 - all.0) / (r.2 - r.0)).min((all.3 - all.1) / (r.3 - r.1)) >= 1.7 {
                    (flat, frame, whole) = (Flat::Near, r, all);
                }
            }
        }
        Map { body: Body::Lands { area, x, held, best, own }, levels, flat, frame, whole, lost, heaps: RefCell::default() }
    }
    /// Kotak yang memuat titik-titiknya. Yang tersebar di banyak benua memakai peta dunia.
    fn around(pts: impl Iterator<Item = (f64, f64)>, least: f64) -> (Flat, Room, Room) {
        let world = area("world");
        let r = room(pts).unwrap_or((-180.0, -60.0, 180.0, 80.0));
        if r.2 - r.0 > BROAD || r.3 - r.1 > 90.0 {
            let all = all_of(world, Flat::Globe);
            return (Flat::Globe, all, all);
        }
        let ((l, b), (r, t)) = (Flat::Near.at(r.0, r.1), Flat::Near.at(r.2, r.3));
        (Flat::Near, roomy((l, t, r, b), least), all_of(world, Flat::Near))
    }
    fn spots(c: &Chart, lat: usize, lon: usize) -> Map {
        let (cols, rows, y) = (&c.res.cols, &c.res.rows, c.pick.ys.first().copied());
        let groups = c.model.as_ref().map(|m| m.series.iter().enumerate().map(|(i, s)| (s.key.clone(), i)).collect::<HashMap<_, _>>()).unwrap_or_default();
        let pins: Vec<Pin> = rows.iter().enumerate().filter_map(|(row, r)| {
            let (lat, lon) = place(&r[lat], &r[lon])?;
            let key = c.pick.by.map(|b| key_of(&r[b])).unwrap_or_default();
            Some(Pin { lon, lat, row, s: groups.get(&key).copied().unwrap_or(groups.len().saturating_sub(1)), v: y.and_then(|y| number(&r[y])) })
        }).collect();
        let lost = unplaced(rows.len() - pins.len());
        // Nama titiknya: kolom nama, kota, lalu tulisan apa pun yang bukan alamat situs.
        let word = |c: &Col| c.ty == "text" && !["url", "image", "long_text", "email", "phone"].iter().any(|s| c.means(s));
        let by = c.pick.by;
        let title = cols.iter().position(|c| c.means("name") && word(c)).or_else(|| cols.iter().position(|c| c.means("city") && word(c))).or_else(|| (0..cols.len()).find(|&i| Some(i) != by && word(&cols[i]))).or(by);
        let (flat, frame, whole) = Map::around(pins.iter().map(|p| (p.lon, p.lat)), 2.5);
        let most = pins.iter().filter_map(|p| p.v).fold(0.0, f64::max);
        Map { body: Body::Spots { pins, title, most }, levels: Levels::default(), flat, frame, whole, lost, heaps: RefCell::default() }
    }
    fn grid(c: &Chart, (lat, lon): (usize, usize), size: (f64, f64), y: usize) -> Map {
        let spot = |r: &[Value]| Some((number(&r[lon])?, number(&r[lat])?)).filter(|p| p.0.abs() <= 180.0 && p.1.abs() <= 90.0);
        let cells: Vec<(f64, f64, usize, f64)> = c.res.rows.iter().enumerate().filter_map(|(i, r)| spot(r).and_then(|p| Some((p.0, p.1, i, number(&r[y])?)))).collect();
        let lost = unplaced(c.res.rows.iter().filter(|r| spot(r).is_none()).count());
        let edge = |lon: f64, lat: f64| (lon.clamp(-180.0, 180.0), lat.clamp(-90.0, 90.0));
        let (flat, frame, whole) = Map::around(cells.iter().flat_map(|p| [edge(p.0, p.1), edge(p.0 + size.0, p.1 + size.1)]), 1.0);
        let vals: Vec<f64> = cells.iter().map(|p| p.3).collect();
        let best = peak(&vals.iter().map(|v| Some(*v)).collect::<Vec<_>>());
        Map { body: Body::Grid { cells, size, best }, levels: Levels::apart(&vals), flat, frame, whole, lost, heaps: RefCell::default() }
    }

    /// Apakah yang digambar titik, bukan wilayah atau kisi.
    pub fn is_spots(&self) -> bool {
        matches!(self.body, Body::Spots { .. })
    }
    pub fn area(&self) -> Option<&'static str> {
        if let Body::Lands { area, .. } = &self.body { Some(area.id) } else { None }
    }
    /// Nama wilayah seperti ditulis di datanya. Kode dan singkatan diganti nama lengkapnya.
    fn name(&self, c: &Chart, i: usize) -> String {
        let Body::Lands { area, x, held, own, .. } = &self.body else { return String::new() };
        let g = &area.regions[i];
        let full = || if *own { g.own.clone() } else { g.name.clone() };
        held.get(&i).and_then(|h| h.raw.first()).and_then(Value::as_str).filter(|s| !area.is_code(i, s)).map_or_else(full, |s| c.opts.name(&Value::from(s), &c.res.cols[*x]))
    }
    pub fn say(&self, c: &Chart) -> Option<Say> {
        let Body::Lands { held, best, .. } = &self.body else { return None };
        let (i, vc) = ((*best)?, &c.res.cols[*c.pick.ys.first()?]);
        Some(Say { big: self.name(c, i), pc: None, note: format!("{} {}, the highest", show_num(held[&i].v?, vc, c), small(&vc.label)) })
    }

    pub fn draw(self: &Rc<Map>, c: &Rc<Chart>, w: f64, tall: f64, act: Option<Act>, zoom: Option<Zoom>) -> Vec<Part> {
        let mut parts = Vec::new();
        let mut top = 0.0;
        // Tempatnya dibagi dari luar: warna kelompok di atas, lalu keterangan ukuran dan baris yang hilang di bawah.
        if let (Body::Spots { .. }, Some(m)) = (&self.body, c.model.as_ref().filter(|m| m.series.len() > 1 && c.opts.legend))
            && let Some((sketch, find, h)) = legend(&m.series.iter().map(|s| Chip::of(s, false)).collect::<Vec<_>>(), None, w, tall, false, None, act)
        {
            parts.push(Part { h, tall: h, sketch, find: Some(find), ..Part::default() });
            top = h + 6.0;
        }
        let mut foot = Sketch::default();
        let low = tall < HEAD;
        let used = if low { 0.0 } else { crate::steps::note(&mut foot, &self.lost, w, tall - top) };
        let largest = (w.min(tall) / 17.0).clamp(8.0, 24.0);
        let key = match &self.body {
            _ if tall < 130.0 || !c.opts.legend => 0.0,
            Body::Spots { most, .. } if *most > 0.0 && !low => (largest * 2.0 + 4.0).max(22.0) + 6.0,
            Body::Spots { .. } => 0.0,
            _ if self.levels.cuts.is_empty() => 0.0,
            _ => 26.0,
        };
        let h = tall - top - used - key;
        if w < 40.0 || h < 30.0 {
            return parts;
        }
        let base = View::fit(self.flat, self.frame, w, h, if self.is_spots() { largest * 0.6 } else { 3.0 });
        let wide = self.frame.2 - self.frame.0;
        let (cx, cy) = ((self.frame.0 + self.frame.2) / 2.0, (self.frame.1 + self.frame.3) / 2.0);
        let mut pan = Pan {
            now: Zoom { by: 1.0, x: 0.0, y: 0.0, view: (self.flat, [0.0; 4]) },
            span: wide * base.by,
            least: (View::fit(self.flat, self.whole, w, h, 3.0).by / base.by).min(1.0),
            reach: ((self.whole.0 - cx) / wide, (self.whole.1 - cy) / wide, (self.whole.2 - cx) / wide, (self.whole.3 - cy) / wide),
            mid: (w / 2.0, h / 2.0),
            home: (self.flat, cx, cy, wide),
        };
        // Bagian yang sedang dilihat tetap sama walau datanya berganti, misalnya karena disaring.
        pan.now = zoom.and_then(|z| pan.onto(z.view.0.id(), z.view.1)).or_else(|| pan.saved(&c.viz["zoom"])).unwrap_or_else(|| pan.held(1.0, 0.0, 0.0));
        let by = base.by * pan.now.by;
        let v = View { by, x: w / 2.0 - (cx + pan.now.x * wide) * by, y: h / 2.0 - (cy + pan.now.y * wide) * by, ..base };
        let size = (w, h);
        let vc = c.pick.ys.first().map(|&i| &c.res.cols[i]);
        let act = act.filter(|a| a.on == On::Mark).map(|a| a.i);
        let mut blank = false;
        let (sketch, find) = match &self.body {
            Body::Lands { .. } => {
                let (g, find, none) = self.paint_lands(c, &v, size, act);
                blank = none;
                (g, find)
            }
            Body::Spots { .. } => self.paint_spots(c, &v, size, largest, act),
            Body::Grid { .. } => self.paint_grid(c, &v, size, act),
        };
        parts.push(Part { y: top, h, tall: h, sketch, find: Some(find), pan: Some(pan) });
        if let (true, Some(vc)) = (key > 0.0, vc) {
            match &self.body {
                Body::Spots { most, .. } => sizes(&mut foot, c, vc, *most, largest, w, h + 6.0),
                _ => self.levels.key(&mut foot, c, vc, w, h + 8.0, blank),
            }
        }
        if !foot.ops.is_empty() {
            // Keterangannya tidak menutupi petanya, supaya petanya tetap bisa ditunjuk.
            let mut under = Sketch::default();
            under.place(foot, 0.0, -h);
            parts.push(Part { y: top + h, h: tall - top - h, tall: tall - top - h, sketch: under, ..Part::default() });
        }
        parts
    }

    fn paint_lands(self: &Rc<Map>, c: &Rc<Chart>, v: &View, (w, h): (f64, f64), act: Option<usize>) -> (Sketch, Find, bool) {
        let Body::Lands { area, x, held, best, .. } = &self.body else { unreachable!() };
        let mut g = Sketch::default();
        let lands = drawn(area, v, w, h);
        let value = |i: usize| held.get(&i).and_then(|h| h.v);
        // Yang sewarna digambar sekaligus.
        let mut dyes: Vec<(AdaptiveColor, String)> = Vec::new();
        for l in lands.iter() {
            let ink = value(l.i).map_or(WASH, |v| self.levels.of(v));
            match dyes.iter_mut().find(|d| d.0 == ink) {
                Some(d) => d.1 += &l.d,
                None => dyes.push((ink, l.d.clone())),
            }
        }
        dyes.sort_by_key(|d| d.0 != WASH);
        if touches(&lands, w, h) {
            g.rect(0.0, 0.0, w, h, 8.0, SEA);
        }
        for (ink, d) in dyes {
            g.fill(d, ink);
        }
        g.stroke(lands.iter().map(|l| l.d.as_str()).collect::<String>(), TILE, if v.by > 40.0 { 1.2 } else { 0.8 });
        // Wilayah yang terlalu kecil untuk kelihatan, misalnya Jakarta dan Singapura, ditandai dengan bulatan.
        let tiny = |l: &Land| (l.room.2 - l.room.0).max(l.room.3 - l.room.1) < 11.0;
        let dots: Vec<(usize, f64, f64)> = lands.iter().filter(|l| tiny(l) && value(l.i).is_some() && l.mid.0 >= 0.0 && l.mid.1 >= 0.0 && l.mid.0 <= w && l.mid.1 <= h).map(|l| (l.i, l.mid.0, l.mid.1)).collect();
        const DOT: f64 = 6.0;
        for (i, x, y) in &dots {
            g.dot(*x, *y, DOT, value(*i).map_or(WASH, |v| self.levels.of(v)));
        }
        if let Some(i) = act.or(best.filter(|_| c.opts.spot)) {
            if let Some((_, x, y)) = dots.iter().find(|d| d.0 == i) {
                g.stroke(circle(*x, *y, DOT + 1.0), SPOT, 2.0);
            } else if let Some(l) = lands.iter().find(|l| l.i == i) {
                // Garisnya dipotong di tepi, karena bentuknya juga berhenti di sana.
                g.ops.push(Op::Clip { x: 0.5, y: 0.5, w: w - 1.0, h: h - 1.0 });
                g.stroke(l.d.as_str(), SPOT, 1.8);
                g.ops.push(Op::Back);
            }
        }
        // Nama wilayahnya, yang angkanya terbesar dulu.
        if c.opts.labels != "none" && h >= 110.0 {
            let mut order: Vec<(&Land, f64)> = lands.iter().filter_map(|l| Some((l, value(l.i)?))).collect();
            order.sort_by(|a, b| b.1.total_cmp(&a.1));
            let mut full = Full { w, h, taken: dots.iter().map(|d| (d.1 - DOT, d.2 - DOT, d.1 + DOT, d.2 + DOT)).collect() };
            let (every, vc) = (c.opts.labels == "all", c.pick.ys.first().map(|&i| &c.res.cols[i]));
            // Kalau yang punya angka hanya sedikit, semuanya diberi nama walau wilayahnya sempit.
            let all = every || order.len() <= 15;
            // Titik-titik yang mewakili sebuah tulisan, cukup rapat supaya wilayah yang sempit tidak terlewat.
            let points = |r: &Room| {
                let (r, n) = (*r, ((r.2 - r.0) / 7.0).ceil().max(1.0));
                (0..=n as usize).flat_map(move |i| [r.1, (r.1 + r.3) / 2.0, r.3].map(|y| (r.0 + (r.2 - r.0) * i as f64 / n, y)))
            };
            // Apakah tempat itu bebas dari wilayah lain, kecuali yang menurut may boleh ditulisi.
            let clear = |me: usize, may: &dyn Fn(usize) -> bool, r: &Room| {
                !lands.iter().any(|l| l.i != me && l.near(r) && !may(l.i) && points(r).any(|p| l.has(p.0, p.1)))
            };
            let deep = |i: usize| value(i).is_some_and(|v| self.levels.deep(v));
            let empty = |i: usize| value(i).is_none();
            let (pale, none) = (|i: usize| !deep(i), |_: usize| false);
            for (l, v) in order {
                let (name, dot) = (self.name(c, l.i), dots.iter().any(|d| d.0 == l.i));
                let (long, own, high) = (cap11(&name), l.room.2 - l.room.0, l.room.3 - l.room.1);
                let (x, y) = l.mid;
                // Tulisan di luar wilayahnya tidak boleh jatuh di wilayah lain, supaya tidak dikira namanya. Yang tanpa data masih boleh.
                let out = |full: &mut Full, half: (f64, f64), at: (f64, f64)| {
                    [&none as &dyn Fn(usize) -> bool, &empty].into_iter().find_map(|may| if dot { full.beside(&name, at, half, |r| clear(l.i, may, r)) } else { full.under(&name, at, half, |r| clear(l.i, may, r)) })
                };
                if dot {
                    if let Some((x, y, side)) = out(&mut full, (DOT, DOT), (x, y)) {
                        g.cap(&name, x, y, side);
                    }
                    continue;
                }
                let told = vc.filter(|_| high > 46.0).map(|vc| brief(v, vc, c.opts.fmt(vc), 1));
                // Di wilayah yang warnanya tua, tulisannya harus muat seluruhnya di dalam. Di yang muda boleh sedikit lewat.
                let dark = deep(l.i);
                let fits = |w: f64, h: f64| {
                    let r = (x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0);
                    if dark { points(&r).all(|p| l.has(p.0, p.1)) } else { long <= own && clear(l.i, &pale, &r) || long <= own * 1.5 && clear(l.i, &none, &r) }
                };
                let mut write = |t: &str, y: f64| if dark { g.text(t, x, y, 600, 11.0, ON_SHADE, Side::Middle) } else { g.cap(t, x, y, Side::Middle) };
                if let Some(t) = told.filter(|t| full.take((x, y), (long.max(w11(t)), 26.0), || fits(long.max(w11(t)), 25.0))) {
                    write(&name, y - 2.0);
                    write(&t, y + 11.0);
                } else if high > 13.0 && full.take((x, y), (long, 13.0), || fits(long, 10.0)) {
                    write(&name, y + 4.0);
                } else if all || dark || long <= own * 1.5 {
                    let mid = ((l.room.0 + l.room.2) / 2.0, (l.room.1 + l.room.3) / 2.0);
                    if let Some((x, y, side)) = out(&mut full, (own / 2.0, high / 2.0), mid) {
                        g.cap(&name, x, y, side);
                    }
                }
            }
        }
        let blank = lands.iter().any(|l| value(l.i).is_none());
        let (me, c, x) = (self.clone(), c.clone(), *x);
        let find: Find = Rc::new(move |px, py| {
            let Body::Lands { held, .. } = &me.body else { return None };
            let near = dots.iter().map(|d| (d.0, (d.1 - px).hypot(d.2 - py))).filter(|d| d.1 <= DOT + 3.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|d| d.0);
            let i = near.or_else(|| lands.iter().find(|l| l.has(px, py)).map(|l| l.i))?;
            let title = me.name(&c, i);
            let act = Act::mark(i, None);
            let (Some(h), Some(&y)) = (held.get(&i), c.pick.ys.first()) else {
                return Some(Hit { act, tip: Some(Tip { title, rows: vec![TipRow::new(None, "No data", "")], foot: String::new() }), dot: None, toggle: None });
            };
            let vc = &c.res.cols[y];
            let row = TipRow::new(h.v.map(|v| me.levels.of(v)), h.v.map_or("No data".into(), |v| show_num(v, vc, &c)), &vc.label);
            // Beberapa sebutan untuk satu wilayah tidak bisa disaring sebagai satu isi.
            let dot = (h.raw.len() == 1).then(|| Dot { dims: vec![(x, h.raw[0].clone())], metric: Some((y, h.v)) });
            let foot = if h.raw.len() > 1 { format!("Adds up {}", listed(&h.raw.iter().map(|r| c.opts.name(r, &c.res.cols[x])).collect::<Vec<_>>())) } else { String::new() };
            Some(Hit { act, tip: Some(Tip { title, rows: vec![row], foot }), dot, toggle: None })
        });
        (g, find, blank)
    }

    /// Daratan di belakang titik dan kisi, dan nama-namanya yang masih muat.
    fn ground(&self, g: &mut Sketch, v: &View, (w, h): (f64, f64), full: &mut Full) {
        let seen = |a: &'static Area| {
            let r = all_of(a, Flat::Near);
            let ((l, t), (r, b)) = (v.on((r.0, r.1)), v.on((r.2, r.3)));
            // Provinsi baru berguna kalau negaranya sendiri sudah mengisi sebagian besar tempatnya.
            v.flat == Flat::Near && r > 0.0 && b > 0.0 && l < w && t < h && r - l > w * 0.6
        };
        let (id, us) = (area("id"), area("us"));
        let (more_id, more_us) = (seen(id), seen(us));
        let world = area("world");
        let lands = drawn(world, v, w, h);
        let whole = |l: &&Land| !(more_id && world.regions[l.i].code == "ID" || more_us && world.regions[l.i].code == "US");
        let base: String = lands.iter().filter(whole).map(|l| l.d.as_str()).collect();
        if touches(&lands, w, h) {
            g.rect(0.0, 0.0, w, h, 8.0, SEA);
        }
        g.fill(base.clone(), WASH);
        g.stroke(base, TILE, 1.0);
        let mut names: Vec<(String, f64, f64, f64)> = Vec::new();
        let mut tell = |a: &'static Area, l: &Land, name: &str| if l.mid.0 > 0.0 && l.mid.0 < w && l.mid.1 > 0.0 && l.mid.1 < h {
            names.push((name.to_string(), l.mid.0, l.mid.1, (l.room.2 - l.room.0) * if a.id == "world" { 1.0 } else { 1.2 }));
        };
        for l in lands.iter().filter(whole) {
            tell(world, l, &world.regions[l.i].name);
        }
        for (a, _) in [(id, more_id), (us, more_us)].into_iter().filter(|p| p.1) {
            let lands = drawn(a, v, w, h);
            let d: String = lands.iter().map(|l| l.d.as_str()).collect();
            g.fill(d.clone(), WASH);
            g.stroke(d, TILE, 1.0);
            for l in lands.iter() {
                tell(a, l, &a.regions[l.i].name);
            }
        }
        if w < 260.0 || h < 140.0 {
            return;
        }
        // Wilayah yang lebih luas didahulukan.
        names.sort_by(|a, b| b.3.total_cmp(&a.3));
        for (name, x, y, own) in names {
            if w11(&name) <= own && full.take((x, y), (w11(&name), 13.0), || true) {
                g.text(&name, x, y + 4.0, 500, 11.0, INK2, Side::Middle);
            }
        }
    }

    fn paint_spots(self: &Rc<Map>, c: &Rc<Chart>, v: &View, (w, h): (f64, f64), largest: f64, act: Option<usize>) -> (Sketch, Find) {
        let Body::Spots { pins, title, most } = &self.body else { unreachable!() };
        let (title, most) = (*title, *most);
        let many = pins.len() > 600;
        let plain = if many { 2.5 } else if pins.len() > 120 { 4.0 } else { 5.5 };
        let size = |p: &Pin| if most > 0.0 { p.v.map_or(2.0, |v| (largest * (v.max(0.0) / most).sqrt()).max(if many { 1.5 } else { 3.0 })) } else { plain };
        // Letak dan jari-jari yang kelihatan. Yang besar digambar dulu supaya tidak menutupi yang kecil.
        let mut on: Vec<(usize, f64, f64, f64)> = pins.iter().enumerate().map(|(i, p)| (i, v.at(p.lon, p.lat), size(p))).filter(|(_, (x, y), r)| x + r > 0.0 && y + r > 0.0 && x - r < w && y - r < h).map(|(i, (x, y), r)| (i, x, y, r)).collect();
        on.sort_by(|a, b| b.3.total_cmp(&a.3));
        let hue = |s: usize| series(c.model.as_ref().and_then(|m| m.series.get(s)).and_then(|s| s.slot));
        let mut top = Sketch::default();
        let mut full = Full { w, h, taken: if on.len() <= 400 { on.iter().map(|p| (p.1 - p.3, p.2 - p.3, p.1 + p.3, p.2 + p.3)).collect() } else { Vec::new() } };
        top.ops.push(Op::Clip { x: 0.0, y: 0.0, w, h });
        if many {
            let key = [v.by, v.x, v.y, w, h].map(f64::to_bits);
            let mut last = self.heaps.borrow_mut();
            if last.as_ref().is_none_or(|l| l.0 != key) {
                *last = Some((key, stacks(&on, |i| pins[i].s)));
            }
            for (s, d) in last.iter().flat_map(|l| l.1.iter()) {
                top.fill(d.as_str(), fade(hue(*s), 0.45, 0.55));
            }
        } else {
            for p in &on {
                top.fill(circle(p.1, p.2, p.3), fade(hue(pins[p.0].s), 0.7, 0.8));
                top.stroke(circle(p.1, p.2, p.3), TILE, 1.0);
            }
        }
        top.ops.push(Op::Back);
        let told = |i: usize| title.map(|t| c.opts.name(&c.res.rows[pins[i].row][t], &c.res.cols[t]));
        if c.opts.labels != "none" && title.is_some() && h >= 110.0 && w >= 220.0 && on.len() <= if c.opts.labels == "all" { 400 } else { 40 } {
            for p in on.iter().filter(|p| p.1 > 0.0 && p.1 < w && p.2 > 0.0 && p.2 < h) {
                let name = clip(&told(p.0).unwrap_or_default(), 160.0, 600, 11.0);
                if let Some((x, y, side)) = full.beside(&name, (p.1, p.2), (p.3, p.3), |_| true) {
                    top.cap(&name, x, y, side);
                }
            }
        }
        if let Some(p) = act.and_then(|i| on.iter().find(|p| p.0 == i)) {
            top.dot(p.1, p.2, p.3 + 1.5, hue(pins[p.0].s));
        }
        let mut g = Sketch::default();
        self.ground(&mut g, v, (w, h), &mut full);
        g.ops.extend(top.ops);
        if pins.is_empty() {
            g.text("None of these rows have a location that fits on a map.", w / 2.0, h / 2.0, 600, 13.0, INK2, Side::Middle);
        }
        let (me, c) = (self.clone(), c.clone());
        let find: Find = Rc::new(move |px, py| {
            let Body::Spots { pins, .. } = &me.body else { return None };
            // Yang menutupi tetikusnya, terkecil dulu. Kalau tidak ada, yang terdekat.
            let far = |p: &&(usize, f64, f64, f64)| {
                let d = (p.1 - px).hypot(p.2 - py) - p.3;
                (d.max(0.0), p.3)
            };
            let hit = on.iter().filter(|p| far(p).0 <= 10.0).min_by(|a, b| far(a).partial_cmp(&far(b)).unwrap_or(std::cmp::Ordering::Equal))?;
            let (p, cols) = (&pins[hit.0], &c.res.cols);
            let r = &c.res.rows[p.row];
            let said = |i: usize| if r[i].is_null() { "(empty)".into() } else { show(&r[i], &cols[i], c.opts.fmt(&cols[i])) };
            let (y, by) = (c.pick.ys.first().copied(), c.pick.by);
            let hue = series(c.model.as_ref().and_then(|m| m.series.get(p.s)).and_then(|s| s.slot));
            let mut rows: Vec<TipRow> = y.map(|y| TipRow::new(Some(hue), said(y), &cols[y].label)).into_iter().collect();
            if let Some(b) = by.filter(|b| Some(*b) != title) {
                rows.push(TipRow::new(y.is_none().then_some(hue), said(b), &cols[b].label));
            }
            let more = (0..cols.len()).filter(|&i| Some(i) != y && Some(i) != by && Some(i) != title && !is_key(&cols[i]) && !extra(&cols[i]) && !["url", "image", "long_text"].iter().any(|s| cols[i].means(s)) && !r[i].is_null());
            let more: Vec<usize> = more.filter(|&i| number(&r[i]) != Some(p.lat) && number(&r[i]) != Some(p.lon)).collect();
            rows.extend(more.into_iter().take(5usize.saturating_sub(rows.len())).map(|i| TipRow::new(None, clip(&said(i), 220.0, 600, 13.0), &cols[i].label)));
            let spot = format!("{}, {}", num(p.lat, 0, 4), num(p.lon, 0, 4));
            let (title, foot) = title.map_or((spot.clone(), String::new()), |t| (said(t), spot));
            Some(Hit { act: Act::mark(hit.0, None), tip: Some(Tip { title, rows, foot }), dot: Some(Dot::row(&c, p.row, y)), toggle: None })
        });
        (g, find)
    }

    fn paint_grid(self: &Rc<Map>, c: &Rc<Chart>, v: &View, (w, h): (f64, f64), act: Option<usize>) -> (Sketch, Find) {
        let Body::Grid { cells, size, best } = &self.body else { unreachable!() };
        let on: Vec<[(f64, f64); 4]> = cells.iter().map(|p| {
            let (x1, y1) = ((p.0 + size.0).min(180.0), (p.1 + size.1).min(90.0));
            [v.at(p.0, p.1), v.at(p.0, y1), v.at(x1, y1), v.at(x1, p.1)]
        }).collect();
        let shape = |k: &[(f64, f64); 4]| crate::sketch::through(k) + "Z";
        let mut g = Sketch::default();
        self.ground(&mut g, v, (w, h), &mut Full { w, h, taken: on.iter().filter_map(|k| room(k.iter().copied())).collect() });
        g.ops.push(Op::Clip { x: 0.0, y: 0.0, w, h });
        for (p, k) in cells.iter().zip(&on) {
            g.fill(shape(k), fade(self.levels.of(p.3), 0.86, 0.86));
        }
        g.stroke(on.iter().map(shape).collect::<String>(), TILE, 1.0);
        if let Some(k) = act.or(best.filter(|_| c.opts.spot)).and_then(|i| on.get(i)) {
            g.stroke(shape(k), SPOT, 2.5);
        }
        g.ops.push(Op::Back);
        let (me, c) = (self.clone(), c.clone());
        let find: Find = Rc::new(move |px, py| {
            let Body::Grid { cells, size, .. } = &me.body else { return None };
            let i = on.iter().position(|k| holds(k, px, py))?;
            let (p, y) = (&cells[i], *c.pick.ys.first()?);
            let vc = &c.res.cols[y];
            let side = |a: f64, by: f64, up: &str, down: &str| {
                let one = |v: f64| format!("{}\u{b0}{}", num(v.abs(), 0, 3), if v == 0.0 { "" } else if v > 0.0 { up } else { down });
                format!("{} to {}", one(a), one(a + by))
            };
            let tip = Tip { title: side(p.1, size.1, "N", "S"), rows: vec![TipRow::new(None, side(p.0, size.0, "E", "W"), ""), TipRow::new(Some(me.levels.of(p.3)), show_num(p.3, vc, &c), &vc.label)], foot: String::new() };
            Some(Hit { act: Act::mark(i, None), tip: Some(tip), dot: Some(Dot::row(&c, p.2, Some(y))), toggle: None })
        });
        (g, find)
    }
}

fn show_num(v: f64, vc: &Col, c: &Chart) -> String {
    show(&Value::from(v), vc, c.opts.fmt(vc))
}
/// Catatan tentang baris yang tidak punya letak.
fn unplaced(n: usize) -> String {
    if n == 0 { String::new() } else { format!("{} {} no location that fits on a map.", crate::format::count(n as i64, "row"), if n == 1 { "has" } else { "have" }) }
}
/// Apakah ada daratan yang terpotong di tepi. Kalau ada, lautnya ikut diwarnai supaya tepinya jelas.
fn touches(lands: &[Land], w: f64, h: f64) -> bool {
    lands.iter().flat_map(|l| &l.rings).flatten().any(|p| p.0 <= 0.0 || p.1 <= 0.0 || p.0 >= w || p.1 >= h)
}
/// Ribuan titik digambar sebagai beberapa bentuk per kelompok supaya tetap ringan. Isi satu bentuk tidak saling menimpa, karena
/// PowerPoint melubangi bagian yang bertumpuk. Di tempat yang sudah tertutup beberapa lapis, titik berikutnya tidak akan kelihatan.
fn stacks(on: &[(usize, f64, f64, f64)], of: impl Fn(usize) -> usize) -> Heaps {
    const DEEP: usize = 6;
    let cell = on.iter().fold(1.0, |a: f64, p| a.max(p.3)) * 2.0;
    let mut all: Vec<(usize, usize, HashMap<(i32, i32), Vec<(f64, f64, f64)>>, String)> = Vec::new();
    for &(i, x, y, r) in on {
        let (s, k) = (of(i), ((x / cell).floor() as i32, (y / cell).floor() as i32));
        for n in 0..DEEP {
            let at = all.iter().position(|a| a.0 == n && a.1 == s).unwrap_or_else(|| {
                all.push((n, s, HashMap::new(), String::new()));
                all.len() - 1
            });
            let (_, _, taken, d) = &mut all[at];
            if (-1..=1).flat_map(|a| (-1..=1).map(move |b| (k.0 + a, k.1 + b))).filter_map(|k| taken.get(&k)).flatten().all(|p| (p.0 - x).hypot(p.1 - y) >= p.2 + r) {
                taken.entry(k).or_default().push((x, y, r));
                let _ = d.write_str(&circle(x, y, r));
                break;
            }
        }
    }
    all.sort_by_key(|a| (a.0, a.1));
    all.into_iter().map(|a| (a.1, a.3)).collect()
}
/// Contoh ukuran titik beserta nilainya.
fn sizes(g: &mut Sketch, c: &Chart, vc: &Col, most: f64, largest: f64, w: f64, y: f64) {
    let big = between(most * 0.5, most);
    let small = between(big * 0.1, big * 0.25);
    let mid = y + (largest * 2.0 + 4.0).max(22.0) / 2.0;
    let line = base(mid - 9.0, 18.0, 12.0);
    let name = clip(&vc.label, w * 0.5, 450, 12.0);
    g.text(&name, 0.0, line, 450, 12.0, INK2, Side::Left);
    let mut x = wide(&name, 450, 12.0) + 14.0;
    let f: &Fmt = c.opts.fmt(vc);
    for v in [small, big] {
        let (r, t) = (largest * (v / most).sqrt(), brief(v, vc, f, 1));
        if x + r * 2.0 + 6.0 + wide(&t, 450, 12.0) > w {
            break;
        }
        g.stroke(circle(x + r, mid, r), INK3, 1.2);
        g.text(&t, x + r * 2.0 + 6.0, line, 450, 12.0, INK2, Side::Left);
        x += r * 2.0 + 6.0 + wide(&t, 450, 12.0) + 14.0;
    }
}

/// Tempat yang sudah terisi, supaya tulisannya tidak saling menimpa.
struct Full {
    w: f64,
    h: f64,
    taken: Vec<Room>,
}
impl Full {
    /// Tempati kotak yang tengahnya di (x, y), kalau masih kosong dan menurut may boleh ditulisi.
    fn take(&mut self, (x, y): (f64, f64), (w, h): (f64, f64), may: impl FnOnce() -> bool) -> bool {
        let r = (x - w / 2.0 - 2.0, y - h / 2.0, x + w / 2.0 + 2.0, y + h / 2.0);
        let free = r.0 >= 0.0 && r.1 >= 0.0 && r.2 <= self.w && r.3 <= self.h && self.taken.iter().all(|t| r.2 <= t.0 || r.0 >= t.2 || r.3 <= t.1 || r.1 >= t.3) && may();
        if free {
            self.taken.push(r);
        }
        free
    }
    /// Tulisan di samping sebuah titik. Dicoba di kanan, kiri, atas, lalu bawahnya. half: setengah lebar dan tingginya.
    /// may: apakah tempat itu boleh ditulisi.
    fn beside(&mut self, t: &str, at: (f64, f64), half: (f64, f64), may: impl Fn(&Room) -> bool) -> Option<(f64, f64, Side)> {
        self.around(t, at, half, [0, 1, 2, 3], may)
    }
    /// Sama, tapi bawah dan atasnya didahulukan.
    fn under(&mut self, t: &str, at: (f64, f64), half: (f64, f64), may: impl Fn(&Room) -> bool) -> Option<(f64, f64, Side)> {
        self.around(t, at, half, [3, 2, 0, 1], may)
    }
    fn around(&mut self, t: &str, (x, y): (f64, f64), (hw, hh): (f64, f64), order: [usize; 4], may: impl Fn(&Room) -> bool) -> Option<(f64, f64, Side)> {
        let (w, dx, dy) = (cap11(t), hw + 4.0, hh + 9.0);
        if t.is_empty() {
            return None;
        }
        let spots = [(x + dx + w / 2.0, y, x + dx, Side::Left), (x - dx - w / 2.0, y, x - dx, Side::Right), (x, y - dy, x, Side::Middle), (x, y + dy, x, Side::Middle)];
        order.map(|i| spots[i]).into_iter().find(|s| self.take((s.0, s.1), (w, 12.0), || may(&(s.0 - w / 2.0, s.1 - 6.0, s.0 + w / 2.0, s.1 + 6.0)))).map(|s| (s.2, s.1 + 4.0, s.3))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Card;

    fn made(cols: Value, rows: Value, viz: Value) -> Rc<Chart> {
        let res: Res = serde_json::from_value(json!({ "cols": cols, "rows": rows })).unwrap();
        let mut viz = viz;
        viz["type"] = "map".into();
        let card = Card { viz, ask: json!({ "query": { "aggs": [{ "fn": "sum" }] } }), ..Card::default() };
        Rc::new(chart(Rc::new(res), &card, "peta"))
    }
    fn provinces(rows: Value, viz: Value) -> Rc<Chart> {
        made(json!([{ "name": "province", "label": "Province", "ty": "text", "role": "dim" }, { "name": "n", "label": "Orders", "ty": "int", "role": "metric" }]), rows, viz)
    }
    fn branches(viz: Value) -> Rc<Chart> {
        let cols = json!([{ "name": "id", "label": "ID", "ty": "int", "semantic": "pk" }, { "name": "name", "label": "Name", "ty": "text", "semantic": "name" }, { "name": "kind", "label": "Kind", "ty": "text" }, { "name": "seats", "label": "Seats", "ty": "int" }, { "name": "lat", "label": "Lat", "ty": "float" }, { "name": "lng", "label": "Lng", "ty": "float" }]);
        made(cols, json!([[1, "Kemang", "Mall", 40, -6.26, 106.81], [2, "Dago", "Street", 90, -6.88, 107.61], [3, "Canggu", "Street", 10, -8.65, 115.13], [4, "Online", "Street", 0, 0, 0], [5, "Baru", null, 5, null, null]]), viz)
    }
    fn words(parts: &[Part]) -> Vec<String> {
        parts.iter().flat_map(|p| &p.sketch.ops).filter_map(|o| if let Op::Text { s, .. } = o { Some(s.clone()) } else { None }).collect()
    }
    fn ground(parts: &[Part]) -> &Part {
        parts.iter().find(|p| p.pan.is_some()).unwrap()
    }

    #[test]
    fn provinces_are_colored_and_unknown_names_are_told() {
        let c = provinces(json!([["Jawa Barat", 900], ["DKI Jakarta", 700], ["Jakarta", 100], ["Bali", 30], ["Lainnya", 5], [null, 2]]), json!({}));
        let m = c.map.clone().unwrap();
        assert_eq!((m.area(), m.is_spots(), m.lost.as_str()), (Some("id"), false, "2 names are not on this map: Lainnya and (empty)."));
        assert_eq!(m.say(&c).unwrap(), Say { big: "Jawa Barat".into(), pc: None, note: "900 orders, the highest".into() });
        let parts = draw(&c, 800.0, 400.0, None, &Off::new(), None);
        assert!(words(&parts).iter().any(|t| t == "Jawa Barat") && words(&parts).iter().any(|t| t == "No data"));
        assert!((parts.last().unwrap().y + parts.last().unwrap().h - 400.0).abs() < 1e-9);
        // Di tempat yang sempit pun warna abu-abunya tetap dijelaskan.
        let small = draw(&c, 300.0, 400.0, None, &Off::new(), None);
        assert!(words(&small).iter().any(|t| t == "No data") && !words(&small).iter().any(|t| t == "Orders"));
        // Dua sebutan untuk Jakarta dijumlahkan, jadi tidak bisa disaring sebagai satu nama.
        let g = ground(&parts);
        let jakarta = area("id").find("Jakarta").unwrap();
        let hits: Vec<Hit> = (0..80).flat_map(|x| (0..40).map(move |y| (x as f64 * 10.0, y as f64 * 10.0))).filter_map(|(x, y)| g.find.as_ref().unwrap()(x, y)).collect();
        let at = |i: usize| hits.iter().find(|h| h.act.i == i).unwrap();
        assert_eq!((at(jakarta).tip.as_ref().unwrap().rows[0].value.as_str(), at(jakarta).tip.as_ref().unwrap().foot.as_str(), &at(jakarta).dot), ("800", "Adds up DKI Jakarta and Jakarta", &None));
        let bali = at(area("id").find("Bali").unwrap());
        assert_eq!(bali.dot, Some(Dot { dims: vec![(0, json!("Bali"))], metric: Some((1, Some(30.0))) }));
        // Provinsi tanpa data disebut dengan bahasa yang sama seperti datanya.
        assert!(hits.iter().any(|h| h.tip.as_ref().is_some_and(|t| t.title == "Jawa Timur" && t.rows[0].value == "No data")));
    }

    #[test]
    fn the_view_follows_the_data_until_the_whole_map_is_asked() {
        let rows = json!([["West Java", 9], ["Bali", 3]]);
        let (near, all) = (provinces(rows.clone(), json!({})).map.clone().unwrap(), provinces(rows, json!({ "whole": true })).map.clone().unwrap());
        assert!(near.frame.2 - near.frame.0 < 15.0 && all.frame == all.whole);
        let spread = provinces(json!([["Aceh", 9], ["Papua", 3]]), json!({})).map.clone().unwrap();
        assert_eq!(spread.frame, spread.whole);
        let world = provinces(json!([["Malaysia", 9], ["Vietnam", 3]]), json!({})).map.clone().unwrap();
        assert_eq!((world.area(), world.flat), (Some("world"), Flat::Near));
        assert_eq!(provinces(json!([["Brazil", 9], ["Vietnam", 3]]), json!({})).map.clone().unwrap().flat, Flat::Globe);
        assert_eq!(provinces(json!([["Texas", 9], ["Ohio", 3]]), json!({})).map.clone().unwrap().flat, Flat::States);
    }

    #[test]
    fn rows_become_points_sized_by_their_only_number() {
        let c = branches(json!({}));
        let m = c.map.clone().unwrap();
        assert_eq!((c.pick.ys.as_slice(), m.lost.as_str()), ([3].as_slice(), "2 rows have no location that fits on a map."));
        let parts = draw(&c, 800.0, 400.0, None, &Off::new(), None);
        let all = words(&parts);
        assert!(["Kemang", "Dago", "Canggu", "East Java", "Seats"].iter().all(|t| all.iter().any(|a| a == t)), "{all:?}");
        let g = ground(&parts);
        let hit = (0..400).flat_map(|x| (0..150).map(move |y| (x as f64 * 2.0, y as f64 * 2.0))).find_map(|(x, y)| g.find.as_ref().unwrap()(x, y).filter(|h| h.act.i == 1)).unwrap();
        let tip = hit.tip.unwrap();
        assert_eq!((tip.title.as_str(), tip.foot.as_str()), ("Dago", "-6.88, 107.61".replace('-', "\u{2212}").as_str()));
        assert_eq!(tip.rows.iter().map(|r| (r.value.as_str(), r.name.as_str())).collect::<Vec<_>>(), [("90", "Seats"), ("Street", "Kind")]);
        // Ukuran dan warnanya bisa dipilih.
        assert!(branches(json!({ "y": [] })).pick.ys.is_empty());
        let by = branches(json!({ "by": "kind" }));
        assert_eq!(by.model.as_ref().unwrap().series.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Street", "Mall"]);
        assert_eq!(draw(&by, 800.0, 400.0, None, &Off::new(), None).iter().filter(|p| p.find.is_some()).count(), 2);
    }

    #[test]
    fn binned_locations_become_a_grid() {
        let cols = json!([{ "name": "latitude", "ty": "float", "role": "dim", "semantic": "latitude", "bin_width": 2.0 }, { "name": "longitude", "ty": "float", "role": "dim", "semantic": "longitude", "bin_width": 2.0 }, { "name": "n", "label": "Orders", "ty": "int", "role": "metric" }]);
        // Yang tidak punya letak disebut. Yang hanya tidak punya angka tidak ikut dihitung.
        let c = made(cols, json!([[-8.0, 106.0, 12], [-8.0, 110.0, 3], [null, null, 7], [-8.0, null, 1], [-8.0, 112.0, null]]), json!({}));
        assert_eq!(c.map.as_ref().unwrap().lost, "2 rows have no location that fits on a map.");
        assert_eq!(shape_of(&c.res, &json!({})), "map");
        let parts = draw(&c, 600.0, 300.0, None, &Off::new(), None);
        assert!(words(&parts).iter().any(|t| t.starts_with("2 rows have no location")));
        let g = ground(&parts);
        let hit = (0..300).find_map(|x| g.find.as_ref().unwrap()(x as f64 * 2.0, g.h / 2.0)).unwrap();
        assert_eq!((hit.tip.unwrap().title.as_str(), hit.dot.unwrap().dims.len()), ("8\u{b0}S to 6\u{b0}S", 2));
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let c = provinces(json!([["Aceh", 9], ["Papua", 3]]), json!({}));
        let pan = ground(&draw(&c, 800.0, 300.0, None, &Off::new(), None)).pan.unwrap();
        assert!(!pan.can(0.5) && pan.can(2.0));
        let z = pan.grow_at(4.0, (200.0, 100.0));
        let at = |z: Zoom, x: f64| z.x + (x - 400.0) / pan.span / z.by;
        assert!((at(pan.now, 200.0) - at(z, 200.0)).abs() < 1e-9 && z.by == 4.0);
        // Digeser 50 titik ke kanan, isinya ikut bergeser 50 titik.
        let d = pan.drag(z, 50.0, 0.0);
        assert!((at(d, 250.0) - at(z, 200.0)).abs() < 1e-9);
        // Bagian yang disimpan kelihatan utuh di kotak yang bentuknya lain, juga setelah datanya berubah.
        let (kept, [x, y, w, h]) = (z.kept(), z.view.1);
        for (rows, w1, h1) in [(json!([["Aceh", 9], ["Papua", 3]]), 300.0, 500.0), (json!([["Bali", 9], ["Papua", 3], ["Aceh", 1]]), 900.0, 200.0), (json!([["Bali", 9]]), 500.0, 300.0)] {
            let again = provinces(rows, json!({ "zoom": kept }));
            let [x2, y2, w2, h2] = ground(&draw(&again, w1, h1, None, &Off::new(), None)).pan.unwrap().now.view.1;
            assert!((x - x2).abs() < 0.01 && (y - y2).abs() < 0.01 && w2 > w - 0.01 && h2 > h - 0.01 && ((w2 - w).abs() < 0.01 || (h2 - h).abs() < 0.01), "{:?}", (x2, y2, w2, h2));
        }
        // Yang tidak terbaca atau dari peta lain diabaikan, dan petanya tidak bisa bergeser sampai hilang.
        let seen = |zoom: Value| ground(&draw(&provinces(json!([["Aceh", 9], ["Papua", 3]]), json!({ "zoom": zoom })), 800.0, 300.0, None, &Off::new(), None)).pan.unwrap().now;
        assert_eq!((seen(json!(["globe", 1, 1, 1, 1])).by, seen(json!([4, 99, 0])).by, seen(json!("x")).by), (1.0, 1.0, 1.0));
        assert!(seen(json!(["near", 9999, 0, 10, 10])).x < 0.6);
    }

    #[test]
    fn dots_in_one_shape_never_overlap() {
        let on: Vec<(usize, f64, f64, f64)> = (0..900).map(|i| (i, 100.0 + (i * 37 % 61) as f64, 100.0 + (i * 53 % 47) as f64, 2.5)).collect();
        let all = stacks(&on, |i| i % 2);
        assert_eq!(all.iter().map(|a| a.0).collect::<Vec<_>>(), [0, 1].repeat(6));
        // Bentuknya sendiri tidak menyimpan pusatnya, jadi yang diperiksa jumlahnya: 60 x 46 tidak muat lebih dari ini.
        assert!(all.iter().all(|a| (30..=150).contains(&a.1.matches('Z').count())), "{:?}", all.iter().map(|a| a.1.matches('Z').count()).collect::<Vec<_>>());
        let apart: Vec<(usize, f64, f64, f64)> = (0..50).map(|i| (i, i as f64 * 6.0, 10.0, 2.5)).collect();
        assert_eq!(stacks(&apart, |_| 0).iter().map(|a| a.1.matches('Z').count()).collect::<Vec<_>>(), [50]);
    }

    #[test]
    fn names_stay_readable_without_an_outline() {
        // PowerPoint tidak punya garis tepi huruf, jadi tulisan gelap tidak boleh ada di atas warna yang tua.
        let rows: Vec<Value> = area("us").regions.iter().enumerate().map(|(i, r)| json!([r.name, (i * i) as i64])).collect();
        let c = provinces(Value::from(rows), json!({ "labels": "all" }));
        let m = c.map.clone().unwrap();
        let parts = draw(&c, 900.0, 460.0, None, &Off::new(), None);
        let g = ground(&parts);
        let (mut light, mut dark) = (0, 0);
        for o in &g.sketch.ops {
            let Op::Text { s, x, y, color, side, .. } = o else { continue };
            let shift = match side { Side::Left => cap11(s) / 2.0, Side::Right => -cap11(s) / 2.0, Side::Middle => 0.0 };
            let under = [-0.45, 0.0, 0.45].into_iter().filter_map(|k| g.find.as_ref().unwrap()(x + shift + k * cap11(s), y - 4.0));
            let deep: Vec<bool> = under.filter_map(|h| h.dot.and_then(|d| d.metric).and_then(|m| m.1)).map(|v| m.levels.deep(v)).collect();
            if *color == ON_SHADE {
                light += 1;
                assert!(deep.len() == 3 && deep.iter().all(|d| *d), "{s} {deep:?}");
            } else {
                dark += 1;
                assert!(!deep.iter().any(|d| *d), "{s} {deep:?}");
            }
        }
        assert!(light >= 6 && dark >= 15, "{light} {dark}");
    }
}
