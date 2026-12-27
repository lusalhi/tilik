//! Template dari berkas PowerPoint: warnanya, huruf judulnya, gambar dan bentuk di induknya, lalu tiap jenis slidenya.
//! Hasilnya ditulis dengan nama-nama yang sama dengan template buatan sendiri di antarmuka.
use super::{H, W};
use crate::decks::{self, Template};
use crate::fonts;
use crate::store::Store;
use crate::types::{Fail, Res};
use roxmltree::{Document, Node};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::fmt::Write;
use std::io::{Cursor, Read};
use zip::ZipArchive;

type Rgb = [u8; 3];
type Rect = [f64; 4];
type N<'a> = Node<'a, 'a>;

// Membaca berkasnya

struct Book<'a>(ZipArchive<Cursor<&'a [u8]>>);
/// Bagian lain yang disebut sebuah bagian: jenisnya, dan letaknya.
type Links = HashMap<String, (String, String)>;
impl Book<'_> {
    fn part(&mut self, path: &str) -> Option<Vec<u8>> {
        const MOST: u64 = 80 << 20;
        let mut out = Vec::new();
        self.0.by_name(path).ok()?.take(MOST + 1).read_to_end(&mut out).ok()?;
        (out.len() as u64 <= MOST).then_some(out)
    }
    fn text(&mut self, path: &str) -> Option<String> {
        String::from_utf8(self.part(path)?).ok().map(|s| s.trim_start_matches('\u{feff}').to_string())
    }
    fn links(&mut self, path: &str) -> Links {
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        let Some(text) = self.text(&format!("{dir}{}_rels/{name}.rels", if dir.is_empty() { "" } else { "/" })) else { return Links::new() };
        let Ok(doc) = Document::parse(&text) else { return Links::new() };
        doc.root_element().children().filter(|n| n.attribute("TargetMode") != Some("External")).filter_map(|n| {
            let kind = n.attribute("Type")?.rsplit('/').next()?.to_string();
            Some((n.attribute("Id")?.to_string(), (kind, joined(dir, n.attribute("Target")?))))
        }).collect()
    }
}
fn joined(dir: &str, to: &str) -> String {
    if let Some(whole) = to.strip_prefix('/') {
        return whole.into();
    }
    let mut at: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for s in to.split('/') {
        match s {
            ".." => _ = at.pop(),
            "." | "" => {}
            s => at.push(s),
        }
    }
    at.join("/")
}
fn of_kind<'a>(l: &'a Links, kind: &str) -> Option<&'a str> {
    l.values().find(|(k, _)| k == kind).map(|(_, p)| p.as_str())
}

fn kid<'a>(n: N<'a>, name: &str) -> Option<N<'a>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == name)
}
fn at<'a>(n: N<'a>, path: &str) -> Option<N<'a>> {
    path.split('/').try_fold(n, kid)
}
fn attr<'a>(n: N<'a>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name).map(|a| a.value())
}
fn num(n: N, name: &str) -> Option<f64> {
    attr(n, name)?.parse().ok()
}
fn yes(n: N, name: &str) -> bool {
    matches!(attr(n, name), Some("1" | "true"))
}

// Warna

#[derive(Clone, Debug, PartialEq)]
struct Dye {
    c: Rgb,
    /// Namanya di template Tilik, supaya ikut berganti kalau warna templatenya diganti.
    name: Option<String>,
    a: f64,
}
impl Dye {
    fn say(&self) -> String {
        self.name.clone().unwrap_or_else(|| hex(self.c))
    }
}
fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}
fn unhex(s: &str) -> Option<Rgb> {
    let n = u32::from_str_radix(s.get(..6)?, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}
fn to_hsl(c: Rgb) -> [f64; 3] {
    let [r, g, b] = c.map(|v| v as f64 / 255.0);
    let (top, low) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((top + low) / 2.0, top - low);
    if d == 0.0 {
        return [0.0, 0.0, l];
    }
    let h = if top == r { ((g - b) / d).rem_euclid(6.0) } else if top == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    [h, d / (1.0 - (2.0 * l - 1.0).abs()), l]
}
fn from_hsl([h, s, l]: [f64; 3]) -> Rgb {
    let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match h.rem_euclid(6.0) as u8 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r, g, b].map(|v| ((v + l - c / 2.0) * 255.0).round() as u8)
}
/// Campur ke hitam atau putih menurut terangnya cahaya, seperti PowerPoint.
fn mixed(c: Rgb, keep: f64, to: f64) -> Rgb {
    c.map(|v| {
        let v = v as f64 / 255.0;
        let v = if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        let v = (v * keep + to * (1.0 - keep)).clamp(0.0, 1.0);
        ((if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0).round() as u8
    })
}
#[derive(Clone, Default)]
struct Palette {
    /// Warna temanya: "dk1", "lt1", "accent1", dan seterusnya.
    slots: HashMap<String, Rgb>,
    /// "bg1", "tx1", "bg2", dan "tx2" menunjuk ke warna yang mana.
    map: HashMap<String, String>,
    /// Nama di Tilik untuk warna tema.
    names: HashMap<String, String>,
}
impl Palette {
    fn slot<'a>(&'a self, v: &'a str) -> &'a str {
        self.map.get(v).map_or(v, String::as_str)
    }
    fn mapped(&self, n: N) -> Palette {
        Palette { map: n.attributes().map(|a| (a.name().to_string(), a.value().to_string())).collect(), ..self.clone() }
    }
    /// Warna yang ditulis di dalam n. ph: warna yang dititipkan ke gaya temanya.
    fn dye(&self, n: N, ph: Option<&Dye>) -> Option<Dye> {
        let c = n.children().find(|c| c.is_element() && c.tag_name().name().ends_with("Clr"))?;
        let val = attr(c, "val").unwrap_or_default();
        let plain = |c: Rgb| Dye { c, name: None, a: 1.0 };
        let mut d = match c.tag_name().name() {
            "srgbClr" => plain(unhex(val)?),
            "sysClr" => plain(attr(c, "lastClr").and_then(unhex).unwrap_or(if val == "window" { [255; 3] } else { [0; 3] })),
            "scrgbClr" => plain(["r", "g", "b"].map(|k| mixed([0; 3], 0.0, num(c, k).unwrap_or(0.0) / 100_000.0)[0])),
            "prstClr" => plain(match val {
                "white" => [255; 3],
                "red" => [255, 0, 0],
                "green" => [0, 128, 0],
                "blue" => [0, 0, 255],
                "yellow" => [255, 255, 0],
                "gray" | "grey" => [128; 3],
                _ => [0; 3],
            }),
            "schemeClr" if val == "phClr" => ph?.clone(),
            "schemeClr" => {
                let slot = self.slot(val);
                Dye { c: *self.slots.get(slot)?, name: self.names.get(slot).cloned(), a: 1.0 }
            }
            _ => return None,
        };
        for m in c.children().filter(|m| m.is_element()) {
            let Some(v) = num(m, "val").map(|v| v / 100_000.0) else { continue };
            let was = d.c;
            let hsl = |f: &dyn Fn(&mut [f64; 3])| {
                let mut x = to_hsl(was);
                f(&mut x);
                from_hsl(x)
            };
            match m.tag_name().name() {
                "alpha" => d.a = v.clamp(0.0, 1.0),
                "lumMod" => d.c = hsl(&|x| x[2] *= v),
                "lumOff" => d.c = hsl(&|x| x[2] += v),
                "satMod" => d.c = hsl(&|x| x[1] *= v),
                "satOff" => d.c = hsl(&|x| x[1] += v),
                "shade" => d.c = mixed(was, v, 0.0),
                "tint" => d.c = mixed(was, v, 1.0),
                _ => {}
            }
            if d.c != was {
                d.name = None;
            }
        }
        Some(d)
    }
}

/// Isi sebuah bidang.
#[derive(Clone, Debug)]
enum Fill {
    No,
    Flat(Dye),
    /// Warna-warnanya dari 0 sampai 1, dan arahnya dalam derajat.
    Blend(Vec<(f64, Dye)>, f64),
    /// Menyebar dari satu titik, yang letaknya bagian dari lebar dan tingginya.
    Glow(Vec<(f64, Dye)>, (f64, f64)),
    /// Gambar, menurut nomor sambungannya.
    Photo(String),
}
fn fill(p: &Palette, n: N, ph: Option<&Dye>) -> Option<Fill> {
    n.children().filter(|c| c.is_element()).find_map(|c| one_fill(p, c, ph))
}
fn one_fill(p: &Palette, c: N, ph: Option<&Dye>) -> Option<Fill> {
    Some(match c.tag_name().name() {
        "noFill" => Fill::No,
        "solidFill" => Fill::Flat(p.dye(c, ph)?),
        "gradFill" => {
            let mut stops: Vec<(f64, Dye)> = kid(c, "gsLst")?.children().filter(|g| g.is_element()).filter_map(|g| Some((num(g, "pos")? / 100_000.0, p.dye(g, ph)?))).collect();
            stops.sort_by(|a, b| a.0.total_cmp(&b.0));
            if stops.is_empty() {
                return None;
            }
            if let Some(path) = kid(c, "path") {
                let side = |k: &str| kid(path, "fillToRect").and_then(|r| num(r, k)).unwrap_or(50_000.0) / 100_000.0;
                return Some(Fill::Glow(stops, ((side("l") + 1.0 - side("r")) / 2.0, (side("t") + 1.0 - side("b")) / 2.0)));
            }
            Fill::Blend(stops, kid(c, "lin").and_then(|l| num(l, "ang")).unwrap_or(5_400_000.0) / 60_000.0)
        }
        "pattFill" => Fill::Flat(p.dye(kid(c, "fgClr")?, ph)?),
        "blipFill" => Fill::Photo(attr(kid(c, "blip")?, "embed")?.into()),
        _ => return None,
    })
}
/// Warna dan kepekatannya untuk elemen Tilik. Gradasi memakai kedua ujungnya.
fn worn(f: &Fill) -> Option<(String, f64)> {
    match f {
        Fill::Flat(d) => Some((d.say(), d.a)),
        Fill::Blend(all, _) | Fill::Glow(all, _) => {
            let (a, b) = (&all.first()?.1, &all.last()?.1);
            Some((if a.c == b.c { a.say() } else { format!("{}>{}", a.say(), b.say()) }, a.a.max(b.a)))
        }
        _ => None,
    }
}

// Letak

/// Dari ukuran di berkasnya ke ukuran slide Tilik, termasuk di dalam kelompok.
#[derive(Clone, Copy)]
struct Frame {
    x: f64,
    y: f64,
    kx: f64,
    ky: f64,
    /// Putaran dan balikan dari semua kelompok yang membungkusnya.
    spin: Spin,
}
/// Dibalik dulu, lalu diputar, lalu digeser.
#[derive(Clone, Copy, Default)]
struct Spin {
    turn: f64,
    across: bool,
    down: bool,
    dx: f64,
    dy: f64,
}
impl Spin {
    fn of(n: N, [x, y, w, h]: Rect) -> Spin {
        let s = Spin { turn: num(n, "rot").unwrap_or(0.0) / 60_000.0, across: yes(n, "flipH"), down: yes(n, "flipV"), dx: 0.0, dy: 0.0 };
        // Porosnya di tengah.
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let (a, b) = s.at(cx, cy);
        Spin { dx: cx - a, dy: cy - b, ..s }
    }
    fn at(&self, x: f64, y: f64) -> (f64, f64) {
        let (x, y) = (if self.across { -x } else { x }, if self.down { -y } else { y });
        let (s, c) = self.turn.to_radians().sin_cos();
        (x * c - y * s + self.dx, x * s + y * c + self.dy)
    }
    /// Yang di dalam dikerjakan dulu, baru yang ini.
    fn over(&self, inner: Spin) -> Spin {
        let (dx, dy) = self.at(inner.dx, inner.dy);
        // Di cermin, putarannya ke arah sebaliknya.
        let turn = if self.across != self.down { self.turn - inner.turn } else { self.turn + inner.turn };
        Spin { turn: turn.rem_euclid(360.0), across: self.across != inner.across, down: self.down != inner.down, dx, dy }
    }
}
impl Frame {
    /// Letak sebuah bentuk sebelum diputar di tengahnya, putarannya, dan balikannya, sesudah semua kelompoknya dihitung.
    fn put(&self, n: N) -> Option<(Rect, f64, (bool, bool))> {
        let [x, y, w, h] = self.rect(n)?;
        let all = self.spin.over(Spin::of(n, [x, y, w, h]));
        let (cx, cy) = all.at(x + w / 2.0, y + h / 2.0);
        Some(([cx - w / 2.0, cy - h / 2.0, w, h], all.turn, (all.across, all.down)))
    }
    fn rect(&self, n: N) -> Option<Rect> {
        let (o, e) = (kid(n, "off")?, kid(n, "ext")?);
        Some([self.x + num(o, "x")? * self.kx, self.y + num(o, "y")? * self.ky, num(e, "cx")? * self.kx, num(e, "cy")? * self.ky])
    }
    fn inside(&self, n: N) -> Option<Frame> {
        let [x, y, w, h] = self.rect(n)?;
        let (o, e) = (kid(n, "chOff")?, kid(n, "chExt")?);
        let (cw, ch) = (num(e, "cx")?, num(e, "cy")?);
        let (kx, ky) = (if cw > 0.0 { w / cw } else { self.kx }, if ch > 0.0 { h / ch } else { self.ky });
        Some(Frame { x: x - num(o, "x")? * kx, y: y - num(o, "y")? * ky, kx, ky, spin: self.spin.over(Spin::of(n, [x, y, w, h])) })
    }
}
/// Seperempat putaran yang ke berapa, kalau putarannya memang tegak lurus.
fn quarter(turn: f64) -> Option<u8> {
    let q = (turn / 90.0).round();
    ((turn - q * 90.0).abs() < 0.5).then_some(q.rem_euclid(4.0) as u8)
}
/// Kotak dengan titik tengah yang sama, setelah lebar dan tingginya bertukar.
fn swapped([x, y, w, h]: Rect) -> Rect {
    [x + (w - h) / 2.0, y + (h - w) / 2.0, h, w]
}
/// Di slide yang bukan 16:9, yang kecil tidak ikut melar. Jaraknya ke tepi terdekat yang dijaga.
fn kept([x, y, w, h]: Rect, squash: f64) -> Rect {
    if (squash - 1.0).abs() < 0.01 || w > W * 0.45 {
        return [x, y, w, h];
    }
    let (mid, slim) = (x + w / 2.0, w / squash);
    let x = if mid < W / 3.0 { x / squash } else if mid > W * 2.0 / 3.0 { W - (W - x - w) / squash - slim } else { mid - slim / 2.0 };
    [x, y, slim, h]
}

// Bentuk

/// Rumus di dalam bentuk buatan sendiri.
fn guides(g: N, w: f64, h: f64) -> HashMap<String, f64> {
    let mut all: HashMap<String, f64> = [("l", 0.0), ("t", 0.0), ("r", w), ("b", h), ("w", w), ("h", h), ("hc", w / 2.0), ("vc", h / 2.0), ("wd2", w / 2.0), ("hd2", h / 2.0), ("ss", w.min(h)), ("ls", w.max(h)),
        ("cd2", 10_800_000.0), ("cd4", 5_400_000.0), ("cd8", 2_700_000.0), ("3cd4", 16_200_000.0)].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    let turn = |a: f64| (a / 60_000.0).to_radians();
    for gd in ["avLst", "gdLst"].into_iter().filter_map(|k| kid(g, k)).flat_map(|l| l.children().filter(|c| c.is_element())) {
        let (Some(name), Some(f)) = (attr(gd, "name"), attr(gd, "fmla")) else { continue };
        let mut words = f.split_whitespace();
        let op = words.next().unwrap_or_default();
        let v: Vec<f64> = words.map(|s| value(s, &all).unwrap_or(0.0)).chain([0.0; 3]).collect();
        let (a, b, c) = (v[0], v[1], v[2]);
        let r = match op {
            "*/" => a * b / if c == 0.0 { 1.0 } else { c },
            "+-" => a + b - c,
            "+/" => (a + b) / if c == 0.0 { 1.0 } else { c },
            "?:" => if a > 0.0 { b } else { c },
            "abs" => a.abs(),
            "at2" => b.atan2(a).to_degrees() * 60_000.0,
            "cat2" => a * c.atan2(b).cos(),
            "sat2" => a * c.atan2(b).sin(),
            "cos" => a * turn(b).cos(),
            "sin" => a * turn(b).sin(),
            "tan" => a * turn(b).tan(),
            "max" => a.max(b),
            "min" => a.min(b),
            "mod" => (a * a + b * b + c * c).sqrt(),
            "pin" => b.max(a).min(c.max(a)),
            "sqrt" => a.max(0.0).sqrt(),
            _ => a,
        };
        all.insert(name.into(), r);
    }
    all
}
fn value(s: &str, all: &HashMap<String, f64>) -> Option<f64> {
    s.parse().ok().or_else(|| all.get(s).copied())
}
/// Garis tepi bentuk selebar w dan setinggi h, sebagai jalur SVG. Kosong kalau bentuknya belum dikenal.
fn outline(sp: N, w: f64, h: f64) -> Option<String> {
    if let Some(g) = kid(sp, "custGeom") {
        return custom(g, w, h);
    }
    let g = kid(sp, "prstGeom")?;
    let raw = |i: usize, or: f64| -> f64 { kid(g, "avLst").and_then(|l| l.children().filter(|c| c.is_element()).nth(i)).and_then(|c| attr(c, "fmla")?.strip_prefix("val ")?.parse().ok()).unwrap_or(or) };
    let adj = |i: usize, or: f64| raw(i, or) / 100_000.0;
    // Sepotong tepi elips yang menyusut sebesar d, dari satu sudut ke sudut lain searah jarum jam. Sudutnya dalam derajat.
    let bend = |from: f64, to: f64, d: f64, back: bool| {
        let (a, b) = (w / 2.0 - d, h / 2.0 - d);
        let at = |v: f64| (w / 2.0 + a * v.to_radians().cos(), h / 2.0 + b * v.to_radians().sin());
        let by = (to - from).rem_euclid(360.0);
        let (from, by) = if back { (from + by, -by) } else { (from, by) };
        let ((x, y), (mx, my), (ex, ey), way) = (at(from), at(from + by / 2.0), at(from + by), !back as u8);
        format!("{x:.2} {y:.2}A{a:.2} {b:.2} 0 0 {way} {mx:.2} {my:.2}A{a:.2} {b:.2} 0 0 {way} {ex:.2} {ey:.2}")
    };
    let turns = |a: f64, b: f64| (raw(0, a * 60_000.0) / 60_000.0, raw(1, b * 60_000.0) / 60_000.0);
    let line = |all: &[(f64, f64)]| all.iter().enumerate().map(|(i, (x, y))| format!("{}{x:.2} {y:.2}", if i == 0 { "M" } else { "L" })).collect::<String>() + "Z";
    let round = |[a, b, c, d]: [f64; 4]| {
        let (ax, bx, cx, dx, bt, ct, dt) = (a, w - b, w - c, d, b, h - c, h - d);
        format!("M{ax:.2} 0H{bx:.2}A{b:.2} {b:.2} 0 0 1 {w:.2} {bt:.2}V{ct:.2}A{c:.2} {c:.2} 0 0 1 {cx:.2} {h:.2}H{dx:.2}A{d:.2} {d:.2} 0 0 1 0 {dt:.2}V{a:.2}A{a:.2} {a:.2} 0 0 1 {ax:.2} 0Z")
    };
    let ring = |x: f64, y: f64, a: f64, b: f64, back: u8| {
        let (l, r) = (x - a, x + a);
        format!("M{l:.2} {y:.2}A{a:.2} {b:.2} 0 1 {back} {r:.2} {y:.2}A{a:.2} {b:.2} 0 1 {back} {l:.2} {y:.2}Z")
    };
    let s = w.min(h);
    Some(match attr(g, "prst")? {
        "rect" | "flowChartProcess" | "actionButtonBlank" => line(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]),
        "roundRect" => square(w, h, [adj(0, 16667.0) * s; 4], &round),
        "round1Rect" => square(w, h, [0.0, adj(0, 16667.0) * s, 0.0, 0.0], &round),
        "round2SameRect" => square(w, h, [adj(0, 16667.0) * s, adj(0, 16667.0) * s, adj(1, 0.0) * s, adj(1, 0.0) * s], &round),
        "round2DiagRect" => square(w, h, [adj(0, 16667.0) * s, adj(1, 0.0) * s, adj(0, 16667.0) * s, adj(1, 0.0) * s], &round),
        "ellipse" | "flowChartConnector" => ring(w / 2.0, h / 2.0, w / 2.0, h / 2.0, 1),
        "donut" => {
            let d = adj(0, 25000.0).min(0.5) * s;
            ring(w / 2.0, h / 2.0, w / 2.0, h / 2.0, 1) + &ring(w / 2.0, h / 2.0, w / 2.0 - d, h / 2.0 - d, 0)
        }
        "frame" => {
            let d = adj(0, 12500.0).min(0.5) * s;
            line(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]) + &line(&[(d, d), (d, h - d), (w - d, h - d), (w - d, d)])
        }
        "triangle" | "flowChartExtract" => line(&[(adj(0, 50000.0) * w, 0.0), (w, h), (0.0, h)]),
        "rtTriangle" => line(&[(0.0, 0.0), (w, h), (0.0, h)]),
        "diamond" | "flowChartDecision" => line(&[(w / 2.0, 0.0), (w, h / 2.0), (w / 2.0, h), (0.0, h / 2.0)]),
        "parallelogram" => line(&[((adj(0, 25000.0) * s).min(w), 0.0), (w, 0.0), ((w - adj(0, 25000.0) * s).max(0.0), h), (0.0, h)]),
        "trapezoid" => line(&[(adj(0, 25000.0) * s, 0.0), (w - adj(0, 25000.0) * s, 0.0), (w, h), (0.0, h)]),
        "homePlate" => line(&[(0.0, 0.0), (w - adj(0, 50000.0) * s, 0.0), (w, h / 2.0), (w - adj(0, 50000.0) * s, h), (0.0, h)]),
        "chevron" => line(&[(0.0, 0.0), (w - adj(0, 50000.0) * s, 0.0), (w, h / 2.0), (w - adj(0, 50000.0) * s, h), (0.0, h), (adj(0, 50000.0) * s, h / 2.0)]),
        "hexagon" => line(&[(adj(0, 25000.0) * s, 0.0), (w - adj(0, 25000.0) * s, 0.0), (w, h / 2.0), (w - adj(0, 25000.0) * s, h), (adj(0, 25000.0) * s, h), (0.0, h / 2.0)]),
        "snip1Rect" => line(&[(0.0, 0.0), (w - adj(0, 16667.0) * s, 0.0), (w, adj(0, 16667.0) * s), (w, h), (0.0, h)]),
        "plus" => {
            let d = adj(0, 25000.0).min(0.5) * s;
            line(&[(d, 0.0), (w - d, 0.0), (w - d, d), (w, d), (w, h - d), (w - d, h - d), (w - d, h), (d, h), (d, h - d), (0.0, h - d), (0.0, d), (d, d)])
        }
        "rightArrow" => {
            let (body, tip) = (adj(0, 50000.0).min(1.0) * h, (adj(1, 50000.0) * s).min(w));
            let (t, b) = ((h - body) / 2.0, (h + body) / 2.0);
            line(&[(0.0, t), (w - tip, t), (w - tip, 0.0), (w, h / 2.0), (w - tip, h), (w - tip, b), (0.0, b)])
        }
        "diagStripe" => line(&[(0.0, adj(0, 50000.0) * h), (adj(0, 50000.0) * w, 0.0), (w, 0.0), (0.0, h)]),
        "corner" => {
            let (a, b) = (adj(0, 50000.0) * s, adj(1, 50000.0) * s);
            line(&[(0.0, 0.0), (b, 0.0), (b, h - a), (w, h - a), (w, h), (0.0, h)])
        }
        "halfFrame" => {
            let (a, b) = (adj(0, 33333.0) * s, adj(1, 33333.0) * s);
            line(&[(0.0, 0.0), (w, 0.0), (w - a * w / h.max(0.01), a), (b, a), (b, h - b * h / w.max(0.01)), (0.0, h)])
        }
        "teardrop" => format!("M0 {:.2}A{0:.2} {1:.2} 0 0 1 {0:.2} 0Q{w:.2} 0 {w:.2} {1:.2}A{0:.2} {1:.2} 0 0 1 {0:.2} {h:.2}A{0:.2} {1:.2} 0 0 1 0 {1:.2}Z", w / 2.0, h / 2.0),
        "flowChartDelay" => format!("M0 0H{0:.2}A{0:.2} {1:.2} 0 0 1 {0:.2} {h:.2}H0Z", w / 2.0, h / 2.0),
        "flowChartManualInput" => line(&[(0.0, h / 5.0), (w, 0.0), (w, h), (0.0, h)]),
        "flowChartDocument" => {
            let (low, dip, end, mid) = (h * 0.802, h * 1.1, h * 0.934, w / 2.0);
            format!("M0 0H{w:.2}V{low:.2}C{mid:.2} {low:.2} {mid:.2} {dip:.2} 0 {end:.2}Z")
        }
        "arc" => {
            let (a, b) = turns(270.0, 0.0);
            format!("M{}", bend(a, b, 0.0, false))
        }
        "chord" => {
            let (a, b) = turns(45.0, 270.0);
            format!("M{}Z", bend(a, b, 0.0, false))
        }
        "pie" => {
            let (a, b) = turns(0.0, 270.0);
            format!("M{}L{:.2} {:.2}Z", bend(a, b, 0.0, false), w / 2.0, h / 2.0)
        }
        "blockArc" => {
            let ((a, b), d) = (turns(180.0, 0.0), adj(2, 25000.0).min(0.5) * s);
            format!("M{}L{}Z", bend(a, b, 0.0, false), bend(a, b, d, true))
        }
        "wedgeRectCallout" | "wedgeRoundRectCallout" => {
            // Ujungnya keluar dari sisi yang paling dekat.
            let (dx, dy) = (adj(0, -20833.0), adj(1, 62500.0));
            let (tx, ty) = (w * (0.5 + dx), h * (0.5 + dy));
            let (a, b) = (if dx > 0.0 { 7.0 } else { 2.0 } / 12.0 * w, if dy > 0.0 { 7.0 } else { 2.0 } / 12.0 * h);
            let (a2, b2) = (a + w / 4.0, b + h / 4.0);
            let mut all = vec![(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)];
            match (dy.abs() >= dx.abs(), dx > 0.0, dy > 0.0) {
                (true, _, false) => _ = all.splice(1..1, [(a, 0.0), (tx, ty), (a2, 0.0)]),
                (false, true, _) => _ = all.splice(2..2, [(w, b), (tx, ty), (w, b2)]),
                (true, _, true) => _ = all.splice(3..3, [(a2, h), (tx, ty), (a, h)]),
                (false, false, _) => all.extend([(0.0, b2), (tx, ty), (0.0, b)]),
            }
            line(&all)
        }
        "bentConnector2" => format!("M0 0H{w:.2}V{h:.2}"),
        "bentConnector3" => format!("M0 0H{:.2}V{h:.2}H{w:.2}", adj(0, 50000.0) * w),
        "curvedConnector3" => format!("M0 0C{0:.2} 0 {0:.2} {h:.2} {w:.2} {h:.2}", adj(0, 50000.0) * w),
        "line" | "straightConnector1" => format!("M0 0L{w:.2} {h:.2}"),
        _ => return None,
    })
}
fn square(w: f64, h: f64, r: [f64; 4], draw: &dyn Fn([f64; 4]) -> String) -> String {
    draw(r.map(|r| r.clamp(0.0, w.min(h) / 2.0)))
}
fn custom(g: N, w: f64, h: f64) -> Option<String> {
    let mut out = String::new();
    for path in kid(g, "pathLst")?.children().filter(|c| c.is_element()) {
        let (pw, ph) = (num(path, "w").filter(|v| *v > 0.0), num(path, "h").filter(|v| *v > 0.0));
        // Tanpa ukuran sendiri, angkanya memakai ukuran bentuknya di berkas.
        let (pw, ph) = (pw.unwrap_or(w * 12700.0), ph.unwrap_or(h * 12700.0));
        let all = guides(g, pw, ph);
        let (kx, ky) = (w / pw, h / ph);
        let spot = |n: N| Some((value(attr(n, "x")?, &all)? * kx, value(attr(n, "y")?, &all)? * ky));
        let (mut cur, mut first) = ((0.0, 0.0), (0.0, 0.0));
        for step in path.children().filter(|c| c.is_element()) {
            let pts: Vec<(f64, f64)> = step.children().filter(|c| c.is_element()).map(spot).collect::<Option<_>>()?;
            let kind = step.tag_name().name();
            let sign = match kind {
                "moveTo" => "M",
                "lnTo" => "L",
                "cubicBezTo" => "C",
                "quadBezTo" => "Q",
                "close" => {
                    out.push('Z');
                    cur = first;
                    continue;
                }
                "arcTo" => {
                    let get = |k| value(attr(step, k)?, &all);
                    let (rx, ry) = (get("wR")? * kx, get("hR")? * ky);
                    let (from, by) = ((get("stAng")? / 60_000.0).to_radians(), (get("swAng")? / 60_000.0).to_radians());
                    let mid = (cur.0 - rx * from.cos(), cur.1 - ry * from.sin());
                    // Dibagi dua, supaya lingkaran penuh tidak hilang.
                    for a in [from + by / 2.0, from + by] {
                        cur = (mid.0 + rx * a.cos(), mid.1 + ry * a.sin());
                        let _ = write!(out, "A{:.2} {:.2} 0 0 {} {:.2} {:.2}", rx.abs(), ry.abs(), (by > 0.0) as u8, cur.0, cur.1);
                    }
                    continue;
                }
                _ => return None,
            };
            out += sign;
            for (x, y) in &pts {
                let _ = write!(out, "{x:.2} {y:.2} ");
            }
            cur = *pts.last()?;
            if kind == "moveTo" {
                first = cur;
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Bentuk yang tidak dikenal editor, digambar bersama tetangganya menjadi satu gambar.
#[derive(Default)]
struct Drawing {
    body: String,
    area: Option<Rect>,
    name: String,
    n: usize,
}

// Satu halaman: induk, atau satu jenis slide

struct Reader<'a> {
    book: Book<'a>,
    store: &'a Store,
    /// Seberapa jauh slidenya ditarik melebar untuk menjadi 16:9.
    squash: f64,
    base: Frame,
    /// Penyesuaian ukuran huruf judulnya.
    grow: f64,
    photos: HashMap<String, Option<Value>>,
    seq: u32,
    /// Banyaknya isi yang tidak bisa dibawa.
    left: usize,
}
/// Cara sebuah gambar dipasang: dipotong, dibalik, lalu diputar. `slant`: ukuran kotak, sudut, dan bentuknya kalau miring.
#[derive(Debug)]
struct Pose {
    crop: Option<Rect>,
    flip: (bool, bool),
    quarter: u8,
    slant: Option<((f64, f64), f64, &'static str)>,
}
const PLAIN: Pose = Pose { crop: None, flip: (false, false), quarter: 0, slant: None };
struct Sheet<'a> {
    p: &'a Palette,
    links: &'a Links,
    theme: N<'a>,
}

impl Reader<'_> {
    fn id(&mut self) -> String {
        self.seq += 1;
        format!("e{}", self.seq)
    }
    fn el(&mut self, t: &str, r: Rect) -> Map<String, Value> {
        let near = |v: f64| (v * 100.0).round() / 100.0;
        json!({ "id": self.id(), "t": t, "x": near(r[0]), "y": near(r[1]), "w": near(r[2]), "h": near(r[3]) }).as_object().cloned().unwrap_or_default()
    }
    /// Gambar di dalam berkasnya, sesudah dipotong dan dibalik seperti di sana.
    fn photo(&mut self, links: &Links, id: &str, pose: &Pose, name: &str) -> Option<Value> {
        let path = links.get(id)?.1.clone();
        let key = format!("{path} {pose:?}");
        if let Some(v) = self.photos.get(&key) {
            return v.clone();
        }
        let made = self.book.part(&path).and_then(|data| {
            let mut p = decks::picture(name, &data).ok()?;
            if pose.crop.is_some() || pose.flip != (false, false) || pose.quarter > 0 {
                p = p.cut(pose.crop.unwrap_or([0.0, 0.0, 1.0, 1.0]), pose.flip, pose.quarter).ok()?;
            }
            if let Some((size, angle, form)) = pose.slant {
                p = p.turned(size, angle, form).ok()?;
            }
            self.store.save_picture(&p).ok()
        });
        self.photos.insert(key, made.clone());
        made
    }
    /// Gambar di letak itu, setelah diputar dan dibalik.
    fn posed(&mut self, links: &Links, ids: &[&str], crop: Option<Rect>, (r, turn, flip): (Rect, f64, (bool, bool)), form: &str, name: &str) -> Option<Map<String, Value>> {
        let form = if form == "ellipse" { "ellipse" } else { "" };
        let (pose, r) = match quarter(turn) {
            Some(q) => (Pose { crop, flip, quarter: q, slant: None }, if q % 2 == 1 { swapped(r) } else { r }),
            None => {
                let (s, c) = turn.to_radians().sin_cos();
                let [x, y, w, h] = r;
                let (bw, bh) = ((w * c).abs() + (h * s).abs(), (w * s).abs() + (h * c).abs());
                (Pose { crop, flip, quarter: 0, slant: Some(((w, h), turn, form)) }, [x + (w - bw) / 2.0, y + (h - bh) / 2.0, bw, bh])
            }
        };
        let photo = ids.iter().find_map(|id| self.photo(links, id, &pose, name))?;
        let mut e = self.wear(r, &photo, name);
        if form == "ellipse" && pose.slant.is_none() {
            e.insert("form".into(), "circle".into());
        }
        Some(e)
    }
    fn wear(&mut self, r: Rect, photo: &Value, alt: &str) -> Map<String, Value> {
        let mut e = self.el("pic", r);
        for (k, v) in [("pic", photo["id"].clone()), ("pw", json!(photo["w"].as_f64())), ("tall", json!(photo["h"].as_f64())), ("alt", json!(alt))] {
            e.insert(k.into(), v);
        }
        e
    }
    fn flush(&mut self, d: &mut Drawing, out: &mut Vec<Map<String, Value>>) {
        let Drawing { body, area: Some([x, y, w, h]), name, .. } = std::mem::take(d) else { return };
        // Yang di luar slide tidak perlu ikut digambar.
        let (l, t, r, b) = (x.max(-W * 0.1), y.max(-H * 0.1), (x + w).min(W * 1.1), (y + h).min(H * 1.1));
        if r - l < 0.5 || b - t < 0.5 {
            return;
        }
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{0:.2}" height="{1:.2}" viewBox="{l:.2} {t:.2} {0:.2} {1:.2}">{body}</svg>"#, r - l, b - t);
        match decks::sketched(&name, svg.as_bytes()).ok().and_then(|p| self.store.save_picture(&p).ok()) {
            Some(photo) => {
                let e = self.wear([l, t, r - l, b - t], &photo, "");
                out.push(e);
            }
            None => self.left += 1,
        }
    }
    /// Semua yang bukan tempat kosong, dari yang paling bawah.
    fn things(&mut self, s: &Sheet, tree: N, at_: Frame, small: bool, d: &mut Drawing, out: &mut Vec<Map<String, Value>>) {
        for n in tree.children().filter(|c| c.is_element()) {
            let n = match n.tag_name().name() {
                "AlternateContent" => match kid(n, "Fallback").or_else(|| kid(n, "Choice")) {
                    Some(n) => {
                        self.things(s, n, at_, small, d, out);
                        continue;
                    }
                    None => continue,
                },
                _ => n,
            };
            let about = n.children().find(|c| c.is_element() && c.tag_name().name().starts_with("nv"));
            let named = about.and_then(|a| kid(a, "cNvPr"));
            if named.is_some_and(|c| yes(c, "hidden")) || about.and_then(|a| at(a, "nvPr/ph")).is_some() {
                continue;
            }
            // Slide yang seramai ini berat dibuka. Sisanya dihitung, supaya bisa diberitahukan.
            if out.len() > 80 {
                self.left += matches!(n.tag_name().name(), "sp" | "cxnSp" | "pic" | "grpSp" | "graphicFrame" | "contentPart") as usize;
                continue;
            }
            let name = named.and_then(|c| attr(c, "name")).unwrap_or("Picture");
            match n.tag_name().name() {
                "grpSp" => {
                    let Some(x) = at(n, "grpSpPr/xfrm") else { continue };
                    let Some(inner) = at_.inside(x) else { continue };
                    // Kelompok yang ramai biasanya satu gambar, jadi dibuat satu gambar juga.
                    let many = n.descendants().filter(|c| c.is_element() && matches!(c.tag_name().name(), "sp" | "cxnSp")).count() > 3;
                    self.things(s, n, inner, small || many, d, out);
                }
                "sp" | "cxnSp" => self.shape(s, n, name, at_, small, d, out),
                "pic" => {
                    let Some(sp) = kid(n, "spPr") else { continue };
                    let Some(place) = kid(sp, "xfrm").and_then(|x| at_.put(x)) else { continue };
                    let Some(e) = self.pic(s, n, sp, place, named.and_then(|c| attr(c, "descr")).filter(|t| !t.is_empty()).unwrap_or(name)) else {
                        self.left += 1;
                        continue;
                    };
                    self.flush(d, out);
                    out.push(e);
                }
                "graphicFrame" | "contentPart" => self.left += 1,
                _ => {}
            }
        }
    }
    fn pic(&mut self, s: &Sheet, n: N, sp: N, (r, turn, flip): (Rect, f64, (bool, bool)), alt: &str) -> Option<Map<String, Value>> {
        let bf = kid(n, "blipFill")?;
        let blip = kid(bf, "blip")?;
        let crop = kid(bf, "srcRect").map(|c| ["l", "t", "r", "b"].map(|k| (num(c, k).unwrap_or(0.0) / 100_000.0).clamp(0.0, 1.0))).filter(|c| c.iter().any(|v| *v > 0.0)).map(|[l, t, r, b]| [l, t, 1.0 - l - r, 1.0 - t - b]).filter(|c| c[2] > 0.01 && c[3] > 0.01);
        // Gambar vektor biasanya disertai salinan PNG. Kalau salinannya tidak terbaca, dicoba aslinya.
        let svg = blip.descendants().find(|c| c.tag_name().name() == "svgBlip").and_then(|c| attr(c, "embed"));
        let ids: Vec<&str> = [attr(blip, "embed"), svg].into_iter().flatten().collect();
        let form = kid(sp, "prstGeom").and_then(|g| attr(g, "prst")).unwrap_or_default();
        let mut e = self.posed(s.links, &ids, crop, (kept(r, self.squash), turn, flip), form, alt)?;
        if form == "roundRect" && quarter(turn).is_some() {
            e.insert("r".into(), json!((r[3].min(r[2]) * 0.16667).round()));
        }
        if let Some(a) = kid(blip, "alphaModFix").and_then(|a| num(a, "amt")).filter(|a| *a < 99_000.0) {
            e.insert("o".into(), json!((a / 1000.0).round() as u8));
        }
        Some(e)
    }
    #[expect(clippy::too_many_arguments)]
    fn shape(&mut self, s: &Sheet, n: N, name: &str, at_: Frame, small: bool, d: &mut Drawing, out: &mut Vec<Map<String, Value>>) {
        let Some(sp) = kid(n, "spPr") else { return };
        let Some(x) = kid(sp, "xfrm") else { return };
        let Some((r, turn, flip)) = at_.put(x) else { return };
        let style = |k: &str| at(n, &format!("style/{k}"));
        let area = fill(s.p, sp, None).or_else(|| {
            let f = style("fillRef")?;
            let i = num(f, "idx")? as usize;
            (i > 0).then(|| styled(s, i, s.p.dye(f, None).as_ref())).flatten()
        }).unwrap_or(Fill::No);
        let ln = kid(sp, "ln");
        let edge = match ln.and_then(|l| fill(s.p, l, None)) {
            Some(Fill::Flat(c)) => Some(c),
            Some(Fill::Blend(all, _) | Fill::Glow(all, _)) => all.into_iter().next().map(|x| x.1),
            Some(_) => None,
            None => style("lnRef").filter(|l| num(*l, "idx").unwrap_or(0.0) > 0.0).and_then(|l| s.p.dye(l, None)),
        };
        let thick = ln.and_then(|l| num(l, "w")).unwrap_or(9525.0) / 12700.0;
        let form = kid(sp, "prstGeom").and_then(|g| attr(g, "prst")).unwrap_or_default();
        let square = quarter(turn);
        let aside = square.is_some_and(|q| q % 2 == 1);
        let bar = matches!(form, "line" | "straightConnector1");
        let wire = bar || form.contains("Connector") && !form.starts_with("flow");
        let r = kept(r, self.squash);
        // Bentuk di Tilik tidak punya garis tepi, jadi yang bertepi dengan warna lain digambar.
        let rimmed = ln.is_some() && thick > 0.0 && edge.as_ref().is_some_and(|e| e.a > 0.01 && !matches!(&area, Fill::Flat(c) if c.c == e.c));
        if let Fill::Photo(id) = &area {
            match self.posed(s.links, &[id], None, (r, turn, flip), form, name) {
                Some(mut e) => {
                    self.flush(d, out);
                    e.insert("alt".into(), "".into());
                    out.push(e);
                }
                None => self.left += 1,
            }
        } else if bar && square.is_some() && (r[2] < 0.5 || r[3] < 0.5) {
            if let Some(c) = edge {
                self.flush(d, out);
                let r = if aside { swapped(r) } else { r };
                let r = if r[3] < 0.5 { [r[0], r[1] - thick / 2.0, r[2], thick] } else { [r[0] - thick / 2.0, r[1], thick, r[3]] };
                let mut e = self.el("box", r);
                e.insert("c".into(), c.say().into());
                out.push(e);
            }
        } else if let (true, true, false, Some((c, a))) = (matches!(form, "rect" | "ellipse" | "roundRect") && !matches!(area, Fill::Glow(..)) && !rimmed, square.is_some(), small, worn(&area)) {
            self.flush(d, out);
            let r = if aside { swapped(r) } else { r };
            let mut e = self.el("box", r);
            e.insert("c".into(), c.into());
            if a < 0.995 {
                e.insert("o".into(), json!((a * 100.0).round() as u8));
            }
            match form {
                "ellipse" => _ = e.insert("form".into(), "circle".into()),
                "roundRect" => {
                    let k = at(sp, "prstGeom/avLst/gd").and_then(|g| attr(g, "fmla")?.strip_prefix("val ")?.parse::<f64>().ok()).unwrap_or(16667.0) / 100_000.0;
                    e.insert("r".into(), json!((k.min(0.5) * r[2].min(r[3])).round()));
                }
                _ => {}
            }
            if sp.descendants().any(|c| c.tag_name().name() == "outerShdw") {
                e.insert("shadow".into(), true.into());
            }
            out.push(e);
        } else if !matches!(area, Fill::No) || edge.is_some() {
            match outline(sp, r[2].max(0.01), r[3].max(0.01)) {
                Some(path) => d.add(r, &path, &area, edge.filter(|_| ln.is_some() || wire).map(|c| (c, thick)), (turn, flip.0, flip.1), name),
                None => self.left += 1,
            }
        }
        if let Some(e) = self.words(s, n, r) {
            self.flush(d, out);
            out.push(e);
        }
    }
    /// Tulisan yang memang ada di templatenya, misalnya nama kantor atau "Confidential".
    fn words(&mut self, s: &Sheet, n: N, r: Rect) -> Option<Map<String, Value>> {
        let tb = kid(n, "txBody")?;
        let text = said(tb);
        if text.trim().is_empty() {
            return None;
        }
        let run = tb.descendants().find(|c| c.tag_name().name() == "rPr");
        let own = at(tb, "lstStyle/lvl1pPr/defRPr");
        let size = [run, own].into_iter().flatten().find_map(|c| num(c, "sz")).unwrap_or(1800.0) / 100.0;
        let color = [run, own].into_iter().flatten().find_map(|c| s.p.dye(kid(c, "solidFill")?, None)).or_else(|| s.p.dye(at(n, "style/fontRef")?, None));
        let bold = [run, own].into_iter().flatten().any(|c| yes(c, "b"));
        let side = tb.descendants().find(|c| c.tag_name().name() == "pPr").and_then(|c| attr(c, "algn"));
        let rect = seated(r, tb, None, size * 1.35 * text.lines().count() as f64);
        let mut e = self.el("text", rect);
        e.insert("runs".into(), json!([text]));
        e.insert("s".into(), json!(size));
        Self::toned(&mut e, side, color.as_ref(), bold);
        Some(e)
    }
    fn toned(e: &mut Map<String, Value>, side: Option<&str>, c: Option<&Dye>, bold: bool) {
        match side {
            Some("ctr") => _ = e.insert("a".into(), "mid".into()),
            Some("r") => _ = e.insert("a".into(), "end".into()),
            _ => {}
        }
        // Warna tulisan biasa tidak usah disebut, supaya tetap terbaca di latar mana pun.
        if let Some(c) = c.filter(|c| c.name.as_deref() != Some("ink")) {
            e.insert("c".into(), c.say().into());
        }
        if bold {
            e.insert("b".into(), 700.into());
        }
    }
    /// Latarnya: warna, atau gambar yang memenuhi slide. Kosong kalau mengikuti induknya.
    fn back(&mut self, s: &Sheet, page: N) -> Option<(String, Option<Map<String, Value>>)> {
        let bg = at(page, "cSld/bg")?;
        let (f, links) = match kid(bg, "bgPr") {
            Some(p) => (fill(s.p, p, None)?, true),
            None => {
                let r = kid(bg, "bgRef")?;
                (styled(s, num(r, "idx")? as usize, s.p.dye(r, None).as_ref())?, false)
            }
        };
        match &f {
            Fill::Photo(id) => {
                // Gambar dari gaya temanya disambungkan lewat berkas temanya, yang tidak dibuka di sini.
                let p = links.then(|| self.photo(s.links, id, &PLAIN, "Background")).flatten();
                let Some(p) = p else {
                    self.left += 1;
                    return None;
                };
                let mut e = self.wear([0.0, 0.0, W, H], &p, "");
                e.insert("fix".into(), true.into());
                e.insert("under".into(), true.into());
                Some(("bg".into(), Some(e)))
            }
            f => Some((worn(f)?.0, None)),
        }
    }
    /// Tempat kosong di sebuah jenis slide.
    fn spot<'a>(&mut self, s: &Sheet, n: N<'a>, master: N<'a>) -> Option<Map<String, Value>> {
        let ph = n.children().find(|c| c.tag_name().name().starts_with("nv")).and_then(|c| at(c, "nvPr/ph"))?;
        let kind = attr(ph, "type").unwrap_or("obj");
        let title = matches!(kind, "title" | "ctrTitle");
        if matches!(kind, "dt" | "ftr" | "sldNum" | "hdr") {
            return None;
        }
        let up = holder(master, if title { "title" } else { "body" });
        let xfrm = |n: N| -> Option<Rect> { self.base.rect(at(n, "spPr/xfrm")?) };
        let r = xfrm(n).or_else(|| xfrm(up?))?;
        let want = match kind {
            "pic" | "clipArt" | "media" => "picture",
            "tbl" => "table",
            "chart" | "dgm" => "chart",
            // Tempat untuk isi apa saja paling sering dipakai untuk data di Tilik.
            "obj" if r[2] > 200.0 && r[3] > 120.0 => "chart",
            _ => "",
        };
        if !want.is_empty() {
            let mut e = self.el("hole", r);
            e.insert("want".into(), want.into());
            return Some(e);
        }
        const OWN: &str = "txBody/lstStyle/lvl1pPr";
        let styles = [at(n, OWN), up.and_then(|u| at(u, OWN)), at(master, if title { "txStyles/titleStyle/lvl1pPr" } else { "txStyles/bodyStyle/lvl1pPr" })];
        let styles: Vec<N> = styles.into_iter().flatten().collect();
        let mut marks: Vec<N> = styles.iter().filter_map(|l| kid(*l, "defRPr")).collect();
        // Ada aplikasi yang hanya menulis gayanya di tulisan contohnya.
        let samples: Vec<N> = [Some(n), up].into_iter().flatten().filter_map(|n| kid(n, "txBody")?.children().find(|c| c.tag_name().name() == "p")).collect();
        marks.extend(samples.iter().filter_map(|p| p.descendants().find(|c| matches!(c.tag_name().name(), "rPr" | "endParaRPr"))));
        let size = marks.iter().find_map(|c| num(*c, "sz")).map_or(if title { 44.0 } else { 18.0 }, |v| v / 100.0);
        let color = marks.iter().find_map(|c| s.p.dye(kid(*c, "solidFill")?, None));
        let bold = marks.iter().find_map(|c| attr(*c, "b")).is_some_and(|b| matches!(b, "1" | "true"));
        let side = styles.iter().copied().chain(samples.iter().filter_map(|p| kid(*p, "pPr"))).find_map(|c| attr(c, "algn"));
        let line = if title { size * 1.1 } else { size * 1.35 };
        // Judul yang bersandar ke bawah diberi tempat dua baris, supaya yang panjang tidak menimpa isi di bawahnya.
        let tb = kid(n, "txBody");
        let over = up.and_then(|u| kid(u, "txBody"));
        let low = [tb, over].into_iter().flatten().find_map(|t| attr(kid(t, "bodyPr")?, "anchor")) == Some("b");
        let tall = if title && low && r[3] > line * 2.0 { line * 2.0 } else { line };
        let rect = tb.or(over).map_or(r, |t| seated(r, t, over, tall));
        let mut e = self.el("text", rect);
        let ask = tb.filter(|_| yes(ph, "hasCustomPrompt")).map(said).map(|t| t.lines().next().unwrap_or_default().trim().to_string()).filter(|t| !t.is_empty() && t.chars().count() <= 80);
        let hint = ask.unwrap_or_else(|| match kind {
            _ if title => "Write a title".into(),
            "subTitle" => "Add a short note".into(),
            _ => "Write here".into(),
        });
        e.insert("ph".into(), true.into());
        e.insert("hint".into(), hint.into());
        e.insert("s".into(), json!(if title { (size / self.grow).round() } else { size }));
        if title {
            e.insert("f".into(), true.into());
        }
        Self::toned(&mut e, side, color.as_ref(), bold && !title);
        Some(e)
    }
}
impl Drawing {
    fn add(&mut self, r: Rect, path: &str, area: &Fill, edge: Option<(Dye, f64)>, (turn, fh, fv): (f64, bool, bool), name: &str) {
        self.n += 1;
        let [x, y, w, h] = r;
        let (cx, cy) = (w / 2.0, h / 2.0);
        let paint = |d: &Dye, what: &str| format!(r#" {what}="{}" {what}-opacity="{:.3}""#, hex(d.c), d.a);
        let look = match area {
            Fill::Flat(d) => paint(d, "fill"),
            Fill::Blend(all, _) | Fill::Glow(all, _) => {
                let id = self.n;
                let kind = if let Fill::Blend(_, ang) = area {
                    let (s, c) = ang.to_radians().sin_cos();
                    let _ = write!(self.body, r#"<linearGradient id="g{id}" x1="{:.3}" y1="{:.3}" x2="{:.3}" y2="{:.3}">"#, 0.5 - c / 2.0, 0.5 - s / 2.0, 0.5 + c / 2.0, 0.5 + s / 2.0);
                    "linear"
                } else {
                    let (x, y) = if let Fill::Glow(_, at) = area { *at } else { (0.5, 0.5) };
                    let _ = write!(self.body, r#"<radialGradient id="g{id}" cx="{x:.3}" cy="{y:.3}" r="{:.3}">"#, x.max(1.0 - x).hypot(y.max(1.0 - y)));
                    "radial"
                };
                for (at, d) in all {
                    let _ = write!(self.body, r#"<stop offset="{at:.3}" stop-color="{}" stop-opacity="{:.3}"/>"#, hex(d.c), d.a);
                }
                let _ = write!(self.body, "</{kind}Gradient>");
                format!(r##" fill="url(#g{id})""##)
            }
            _ => r#" fill="none""#.into(),
        };
        let thick = edge.as_ref().map_or(0.0, |e| e.1);
        let edge = edge.map_or(String::new(), |(d, w)| format!(r#"{} stroke-width="{w:.2}""#, paint(&d, "stroke")));
        let _ = write!(self.body, r#"<path d="{path}" fill-rule="evenodd"{look}{edge} transform="translate({x:.2} {y:.2}) rotate({turn:.3} {cx:.2} {cy:.2}) translate({:.2} {:.2}) scale({} {})"/>"#,
            if fh { w } else { 0.0 }, if fv { h } else { 0.0 }, if fh { -1 } else { 1 }, if fv { -1 } else { 1 });
        let (s, c) = turn.to_radians().sin_cos();
        let (hw, hh) = ((cx * c).abs() + (cy * s).abs() + thick, (cx * s).abs() + (cy * c).abs() + thick);
        let mine = [x + cx - hw, y + cy - hh, x + cx + hw, y + cy + hh];
        let [a, b, c, d] = self.area.map_or(mine, |[x, y, w, h]| [x.min(mine[0]), y.min(mine[1]), (x + w).max(mine[2]), (y + h).max(mine[3])]);
        self.area = Some([a, b, c - a, d - b]);
        if self.name.is_empty() {
            self.name = name.into();
        }
    }
}
/// Isi ke-i dari gaya temanya. 1001 dan seterusnya untuk latar.
fn styled(s: &Sheet, i: usize, ph: Option<&Dye>) -> Option<Fill> {
    let (list, i) = if i > 1000 { ("bgFillStyleLst", i - 1001) } else { ("fillStyleLst", i.checked_sub(1)?) };
    let l = at(s.theme, &format!("themeElements/fmtScheme/{list}"))?;
    one_fill(s.p, l.children().filter(|c| c.is_element()).nth(i)?, ph)
}
fn said(tb: N) -> String {
    let lines: Vec<String> = tb.children().filter(|c| c.tag_name().name() == "p").map(|p| p.children().map(|c| match c.tag_name().name() {
        "r" => kid(c, "t").and_then(|t| t.text()).unwrap_or_default(),
        "br" => "\n",
        _ => "",
    }).collect()).collect();
    lines.join("\n").trim_end().to_string()
}
/// Letak tulisannya di dalam kotaknya, menurut jarak tepi dan sandarannya. tall: tinggi tulisannya.
fn seated([x, y, w, h]: Rect, tb: N, up: Option<N>, tall: f64) -> Rect {
    let get = |k: &str| [Some(tb), up].into_iter().flatten().find_map(|t| attr(kid(t, "bodyPr")?, k));
    let gap = |k: &str, or: f64| get(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(or) / 12700.0;
    let (l, t, r, b) = (gap("lIns", 91440.0), gap("tIns", 45720.0), gap("rIns", 91440.0), gap("bIns", 45720.0));
    let (y, h) = (y + t, (h - t - b).max(1.0));
    let down = match get("anchor") {
        Some("ctr") => ((h - tall) / 2.0).max(0.0),
        Some("b") => (h - tall).max(0.0),
        _ => 0.0,
    };
    [x + l, y + down, (w - l - r).max(1.0), h - down]
}
/// Tempat kosong di induknya: judul atau isi.
fn holder<'a>(master: N<'a>, kind: &str) -> Option<N<'a>> {
    at(master, "cSld/spTree")?.children().find(|n| n.children().find(|c| c.tag_name().name() == "nvSpPr").and_then(|c| at(c, "nvPr/ph")).is_some_and(|p| attr(p, "type").unwrap_or("obj") == kind))
}

/// Huruf bawaan Tilik: namanya, dan penyesuaian ukurannya di antarmuka.
const OURS: [(&str, f64); 6] = [("Hanken Grotesk", 1.0), ("Familjen Grotesk", 1.0), ("Young Serif", 0.92), ("Archivo Black", 0.82), ("Sora", 0.84), ("Newsreader", 1.0)];

type Els = Vec<Map<String, Value>>;
/// Satu induk beserta temanya, yang masih berupa tulisan.
struct Source {
    links: Links,
    master: String,
    theme: String,
}
impl Source {
    fn read(book: &mut Book, path: &str) -> Option<Source> {
        let links = book.links(path);
        let theme = book.text(of_kind(&links, "theme")?)?;
        Some(Source { master: book.text(path)?, theme, links })
    }
}
fn palette(theme: N, master: N) -> Palette {
    let mut p = Palette::default();
    for c in at(theme, "themeElements/clrScheme").into_iter().flat_map(|c| c.children()).filter(|c| c.is_element()) {
        if let Some(d) = p.dye(c, None) {
            p.slots.insert(c.tag_name().name().into(), d.c);
        }
    }
    p.map = match kid(master, "clrMap") {
        Some(m) => p.mapped(m).map,
        None => [("bg1", "lt1"), ("tx1", "dk1"), ("bg2", "lt2"), ("tx2", "dk2")].map(|(a, b)| (a.to_string(), b.to_string())).into(),
    };
    p
}
impl Palette {
    fn get(&self, k: &str, or: Rgb) -> Rgb {
        self.slots.get(self.slot(k)).copied().unwrap_or(or)
    }
    /// Beri nama Tilik ke warna tema yang sama dengan warna templatenya.
    fn name(&mut self, look: &Value) {
        const FIVE: [(&str, &str); 5] = [("accent1", "p"), ("accent2", "s"), ("accent3", "x"), ("bg1", "bg"), ("tx1", "ink")];
        let extra: Vec<String> = look["extra"].as_array().into_iter().flatten().filter_map(|c| c.as_str().map(String::from)).collect();
        let named: Vec<(String, String)> = self.slots.iter().filter_map(|(slot, c)| {
            let c = hex(*c);
            let first = FIVE.iter().find(|(k, n)| self.slot(k) == slot && look[*n] == c.as_str());
            let name = first.or_else(|| FIVE.iter().find(|(_, n)| look[*n] == c.as_str())).map(|(_, n)| n.to_string());
            Some((slot.clone(), name.or_else(|| extra.iter().position(|x| *x == c).map(|i| format!("e{i}")))?))
        }).collect();
        self.names.extend(named);
    }
}
/// Latar sebuah induk.
fn ground(s: &Sheet, master: N) -> Option<Fill> {
    let bg = at(master, "cSld/bg")?;
    match kid(bg, "bgPr") {
        Some(f) => fill(s.p, f, None),
        None => {
            let r = kid(bg, "bgRef")?;
            styled(s, num(r, "idx")? as usize, s.p.dye(r, None).as_ref())
        }
    }
}
/// Nama yang dikenal Tilik, supaya dashboard bisa langsung mengisi jenis yang tepat.
fn known(kind: &str, els: &Els, open: bool) -> &'static str {
    let holes: Vec<&str> = els.iter().filter(|e| e["t"] == "hole").filter_map(|e| e["want"].as_str()).collect();
    let texts = els.iter().filter(|e| e.contains_key("ph")).count();
    match kind {
        "title" => "Cover",
        "secHead" => "Section",
        "blank" => "Empty",
        _ if open => "Cover",
        _ => match (holes.as_slice(), texts) {
            (["chart"], 1) => "Chart",
            (["chart"], 2) => "Chart and text",
            (["chart", "chart"], 1) => "Two charts",
            (["table"], 1) => "Table",
            (["picture"], 1 | 2) => "Picture and text",
            _ => "",
        },
    }
}
/// Jenis-jenis slide dari satu induk.
struct Batch {
    kinds: Vec<(Value, Els)>,
    /// Isi induknya disembunyikan di jenis itu.
    hides: Vec<bool>,
    every: Els,
}
impl Reader<'_> {
    fn batch(&mut self, src: &Source, look: &Value) -> Option<Batch> {
        let (master, theme) = (Document::parse(&src.master).ok()?, Document::parse(&src.theme).ok()?);
        let (master, theme) = (master.root_element(), theme.root_element());
        let mut p = palette(theme, master);
        p.name(look);
        let sheet = Sheet { p: &p, links: &src.links, theme };
        let (back, photo) = self.back(&sheet, master).unwrap_or(("bg".into(), None));
        // Warna latar induk pertama sudah menjadi warna halamannya.
        let back = if look["bg"].as_str() == Some(&back) { "bg".to_string() } else { back };
        let mut every = Els::new();
        let mut d = Drawing::default();
        self.things(&sheet, at(master, "cSld/spTree")?, self.base, false, &mut d, &mut every);
        self.flush(&mut d, &mut every);
        lock(&mut every);
        let mut out = Batch { kinds: Vec::new(), hides: Vec::new(), every };
        // Menurut urutannya di PowerPoint.
        let order = kid(master, "sldLayoutIdLst").into_iter().flat_map(|l| l.children()).filter_map(|l| src.links.get(link(l)?)).map(|(_, p)| p.clone());
        for path in order.take(60) {
            let links = self.book.links(&path);
            let Some(text) = self.book.text(&path) else { continue };
            let Ok(doc) = Document::parse(&text) else { continue };
            let page = doc.root_element();
            let kind = attr(page, "type").unwrap_or_default();
            let Some(tree) = at(page, "cSld/spTree") else { continue };
            // Tulisan tegak dari atas ke bawah tidak ada di Tilik.
            if kind.starts_with("vert") {
                continue;
            }
            let own = at(page, "clrMapOvr/overrideClrMapping").map(|m| p.mapped(m));
            let sheet = Sheet { p: own.as_ref().unwrap_or(&p), links: &links, theme };
            let (back, photo) = self.back(&sheet, page).unwrap_or_else(|| (back.clone(), photo.clone()));
            let (mut els, mut d) = (Els::new(), Drawing::default());
            self.things(&sheet, tree, self.base, false, &mut d, &mut els);
            self.flush(&mut d, &mut els);
            lock(&mut els);
            if let Some(mut e) = photo {
                e.insert("id".into(), self.id().into());
                els.insert(0, e);
            }
            let mut open = false;
            for n in tree.children().filter(|c| c.tag_name().name() == "sp") {
                open |= n.descendants().any(|c| c.tag_name().name() == "ph" && matches!(attr(c, "type"), Some("ctrTitle" | "subTitle")));
                els.extend(self.spot(&sheet, n, master));
            }
            let name = at(page, "cSld").and_then(|c| attr(c, "name")).unwrap_or_default().trim();
            out.hides.push(matches!(attr(page, "showMasterSp"), Some("0" | "false")));
            out.kinds.push((json!({ "id": known(kind, &els, open), "name": name, "back": back }), els));
        }
        Some(out)
    }
}
/// Di template, isinya terkunci dan selalu di bawah isi slidenya.
fn lock(els: &mut Els) {
    for e in els {
        e.insert("fix".into(), true.into());
        e.insert("under".into(), true.into());
    }
}
/// Nomor sambungan yang ditulis di daftar, yang namanya sama dengan nomor biasa.
fn link<'a>(n: N<'a>) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == "id" && a.namespace().is_some()).map(|a| a.value())
}

/// Baca berkasnya, lalu simpan sebagai template baru.
pub fn template(store: &Store, file: &str, data: &[u8]) -> Res<Value> {
    let bad = || Fail::new("This file can't be read as a PowerPoint template. Choose a PPTX or POTX file.");
    if data.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
        return Err(Fail::new("This file is from an older PowerPoint, or it has a password. Save it as PPTX without a password, then try again."));
    }
    let mut book = Book(ZipArchive::new(Cursor::new(data)).map_err(|_| bad())?);
    let main = of_kind(&book.links(""), "officeDocument").map(String::from).ok_or_else(bad)?;
    let links = book.links(&main);
    let show = book.text(&main).ok_or_else(bad)?;
    let show = Document::parse(&show).map_err(|_| bad())?;
    let show = show.root_element();
    let size = kid(show, "sldSz").and_then(|s| Some((num(s, "cx")?, num(s, "cy")?))).filter(|(w, h)| *w > 0.0 && *h > 0.0).unwrap_or((12_192_000.0, 6_858_000.0));
    let masters = kid(show, "sldMasterIdLst").into_iter().flat_map(|l| l.children()).filter_map(|m| links.get(link(m)?)).take(8);
    let sources: Vec<Source> = masters.filter_map(|(_, p)| Source::read(&mut book, p)).collect();
    let first = sources.first().ok_or_else(bad)?;

    // Warna dan hurufnya dari induk pertama.
    let (master, theme) = (Document::parse(&first.master).map_err(|_| bad())?, Document::parse(&first.theme).map_err(|_| bad())?);
    let (master, theme) = (master.root_element(), theme.root_element());
    let p = palette(theme, master);
    let bg = match ground(&Sheet { p: &p, links: &first.links, theme }, master) {
        Some(Fill::Flat(d)) => d.c,
        _ => p.get("bg1", [255; 3]),
    };
    let ink = p.get("tx1", [0; 3]);
    let accent = |k: &str| hex(p.get(k, [0x44, 0x55, 0x66]));
    let mut look = json!({ "p": accent("accent1"), "s": accent("accent2"), "x": accent("accent3"), "bg": hex(bg), "ink": hex(ink), "font": "Hanken Grotesk" });
    // Warna lain hanya disebut kalau memang berbeda.
    let mut extra: Vec<String> = Vec::new();
    for c in [accent("accent4"), accent("accent5"), accent("accent6"), hex(p.get("tx2", ink))] {
        if !extra.contains(&c) && ["p", "s", "x", "bg", "ink"].iter().all(|k| look[*k] != c.as_str()) {
            extra.push(c);
        }
    }
    look["extra"] = json!(extra);

    // Huruf judulnya: bawaan Tilik, atau yang terpasang di komputer ini.
    let mark = at(master, "txStyles/titleStyle/lvl1pPr/defRPr");
    let major = at(theme, "themeElements/fontScheme/majorFont/latin").and_then(|f| attr(f, "typeface"));
    let family = mark.and_then(|m| attr(kid(m, "latin")?, "typeface")).filter(|f| !f.starts_with('+')).or(major).unwrap_or_default().trim().to_string();
    let ours = OURS.iter().find(|(n, _)| family.strip_prefix(n).is_some_and(|r| r.is_empty() || r.starts_with(' ')));
    let (mut grow, mut missing) = (1.0, None);
    if let Some((name, by)) = ours {
        look["font"] = json!(if *name == "Newsreader" { "Newsreader SemiBold" } else { name });
        grow = *by;
    } else if !family.is_empty() {
        match fonts::installed(&family, mark.is_some_and(|m| yes(m, "b"))).and_then(|f| store.save_font(&f).ok()) {
            Some(f) => {
                look["font"] = f["name"].clone();
                grow = f["by"].as_f64().unwrap_or(1.0);
                look["file"] = f;
            }
            None => missing = Some(family),
        }
    }

    let (kx, ky) = (W / size.0, H / size.1);
    let mut r = Reader { book, store, squash: kx / ky, base: Frame { x: 0.0, y: 0.0, kx, ky, spin: Spin::default() }, grow, photos: HashMap::new(), seq: 0, left: 0 };
    let mut all: Vec<Batch> = sources.iter().filter_map(|s| r.batch(s, &look)).filter(|b| !b.kinds.is_empty()).collect();
    if all.is_empty() {
        return Err(Fail::new("This file has no slide layouts, so there is nothing to make a template from."));
    }
    // Isi induknya tampil di semua slide. Kalau induknya lebih dari satu, atau ada jenis selain pembuka yang
    // menyembunyikannya, isinya dibagikan ke tiap jenis yang menampilkannya.
    let cover = all[0].kinds.iter().position(|(k, _)| k["id"] == "Cover");
    let mut every = Els::new();
    if all.len() == 1 && all[0].hides.iter().enumerate().all(|(i, h)| !h || Some(i) == cover) {
        every = std::mem::take(&mut all[0].every);
        if cover.is_some_and(|i| !all[0].hides[i]) {
            every.iter_mut().for_each(|e| _ = e.insert("cover".into(), true.into()));
        }
        // Gambar kecil di sudut dianggap logonya, supaya bisa diganti dari panel templatenya.
        let corner = |e: &&mut Map<String, Value>| {
            let v = |k: &str| e[k].as_f64().unwrap_or(0.0);
            e["t"] == "pic" && v("w") <= 260.0 && v("h") <= 110.0 && (v("x") + v("w") < W * 0.4 || v("x") > W * 0.6) && (v("y") + v("h") < H * 0.3 || v("y") > H * 0.7)
        };
        if let Some(e) = every.iter_mut().find(corner) {
            e.insert("tag".into(), 99.into());
        }
    }
    let mut kinds: Vec<Value> = Vec::new();
    for Batch { kinds: some, hides, every } in all {
        for ((mut k, els), hide) in some.into_iter().zip(hides) {
            let mut mine: Els = if hide { Vec::new() } else { every.clone() };
            for e in &mut mine {
                e.insert("id".into(), r.id().into());
            }
            // Gambar latarnya tetap yang paling bawah.
            let ground = els.first().is_some_and(|e| e["t"] == "pic" && e["w"] == json!(W) && e["h"] == json!(H)) as usize;
            mine.splice(0..0, els[..ground].iter().cloned());
            mine.extend(els[ground..].iter().cloned());
            k["els"] = json!(mine);
            let taken = |key: &str, v: &Value| kinds.iter().any(|x| x[key] == *v);
            if k["id"] == "" || taken("id", &k["id"]) {
                k["id"] = json!(format!("k{}", kinds.len() + 1));
            }
            let name = k["name"].as_str().filter(|n| !n.is_empty()).unwrap_or("Kind").to_string();
            let mut n = 1;
            while k["name"] == "" || taken("name", &k["name"]) {
                n += 1;
                k["name"] = json!(format!("{name} {n}"));
            }
            kinds.push(k);
        }
    }
    let name = file.rsplit(['/', '\\']).next().unwrap_or(file);
    let name = name.rsplit_once('.').map_or(name, |n| n.0).trim();
    let body = json!({ "look": look, "kinds": kinds, "every": every, "seq": r.seq });
    let id = store.save_template(&Template { id: 0, name: if name.is_empty() { "My template".into() } else { name.chars().take(80).collect() }, body })?;
    Ok(json!({ "id": id, "left": r.left, "missing": missing }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    fn links(all: &[(&str, &str, &str)]) -> String {
        let all: String = all.iter().map(|(id, kind, to)| format!(r#"<Relationship Id="{id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}" Target="{to}"/>"#)).collect();
        format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{all}</Relationships>"#)
    }
    fn place(x: i64, y: i64, w: i64, h: i64) -> String {
        format!(r#"<a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm>"#, x * 12700, y * 12700, w * 12700, h * 12700)
    }
    fn holder_of(kind: &str, at: &str, text: &str) -> String {
        format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="x"/><p:cNvSpPr/><p:nvPr><p:ph type="{kind}"/></p:nvPr></p:nvSpPr><p:spPr>{at}</p:spPr>{text}</p:sp>"#)
    }
    fn shape_of(form: &str, at: &str, paint: &str) -> String {
        format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="Hiasan"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{at}<a:prstGeom prst="{form}"><a:avLst/></a:prstGeom>{paint}</p:spPr></p:sp>"#)
    }
    /// Berkas PowerPoint kecil: satu induk dengan logo di sudut, dan jenis-jenis slide ini.
    fn deck(layouts: &[(&str, &str, String)]) -> Vec<u8> {
        let png = {
            let mut out = Cursor::new(Vec::new());
            image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let mut add = |path: &str, data: &[u8]| {
            z.start_file(path, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        };
        add("_rels/.rels", links(&[("rId1", "officeDocument", "ppt/presentation.xml")]).as_bytes());
        add("ppt/presentation.xml", format!(r#"<p:presentation {NS}><p:sldMasterIdLst><p:sldMasterId id="1" r:id="rId1"/></p:sldMasterIdLst><p:sldSz cx="12192000" cy="6858000"/></p:presentation>"#).as_bytes());
        add("ppt/_rels/presentation.xml.rels", links(&[("rId1", "slideMaster", "slideMasters/slideMaster1.xml")]).as_bytes());
        let colors: String = [("dk1", "101820"), ("lt1", "FFFFFF"), ("dk2", "203040"), ("lt2", "EEEEEE"), ("accent1", "0A5C36"), ("accent2", "E4B363"), ("accent3", "B23A48"), ("accent4", "0A5C36"), ("accent5", "33658A"), ("accent6", "FFFFFF")].iter().map(|(k, c)| format!(r#"<a:{k}><a:srgbClr val="{c}"/></a:{k}>"#)).collect();
        add("ppt/theme/theme1.xml", format!(r#"<a:theme {NS} name="Kantor"><a:themeElements><a:clrScheme name="x">{colors}</a:clrScheme><a:fontScheme name="x"><a:majorFont><a:latin typeface="Sora"/></a:majorFont><a:minorFont><a:latin typeface="Arial"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#).as_bytes());
        let logo = format!(r#"<p:pic><p:nvPicPr><p:cNvPr id="9" name="Logo" descr="Logo kantor"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId50"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{}<a:prstGeom prst="rect"/></p:spPr></p:pic>"#, place(860, 480, 80, 40));
        let title = holder_of("title", &place(48, 40, 864, 60), "<p:txBody><a:bodyPr/><a:p/></p:txBody>");
        let ids: String = (0..layouts.len()).map(|i| format!(r#"<p:sldLayoutId id="{}" r:id="rId{}"/>"#, i + 5, i + 1)).collect();
        add("ppt/slideMasters/slideMaster1.xml", format!(r#"<p:sldMaster {NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val="bg1"/></a:solidFill></p:bgPr></p:bg><p:spTree>{logo}{title}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6"/><p:sldLayoutIdLst>{ids}</p:sldLayoutIdLst><p:txStyles><p:titleStyle><a:lvl1pPr algn="l"><a:defRPr sz="3200"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:defRPr></a:lvl1pPr></p:titleStyle></p:txStyles></p:sldMaster>"#).as_bytes());
        let names: Vec<(String, String)> = (0..layouts.len()).map(|i| (format!("rId{}", i + 1), format!("../slideLayouts/slideLayout{}.xml", i + 1))).collect();
        let mut all: Vec<(&str, &str, &str)> = names.iter().map(|(a, b)| (a.as_str(), "slideLayout", b.as_str())).collect();
        all.extend([("rId50", "image", "../media/image1.png"), ("rId51", "theme", "../theme/theme1.xml")]);
        add("ppt/slideMasters/_rels/slideMaster1.xml.rels", links(&all).as_bytes());
        add("ppt/media/image1.png", &png);
        for (i, (kind, more, inside)) in layouts.iter().enumerate() {
            add(&format!("ppt/slideLayouts/_rels/slideLayout{}.xml.rels", i + 1), links(&[("rId50", "image", "../media/image1.png")]).as_bytes());
            add(&format!("ppt/slideLayouts/slideLayout{}.xml", i + 1), format!(r#"<p:sldLayout {NS} type="{kind}" {more}><p:cSld name="Jenis {}"><p:spTree>{inside}</p:spTree></p:cSld></p:sldLayout>"#, i + 1).as_bytes());
        }
        z.finish().unwrap().into_inner()
    }
    fn read(data: &[u8]) -> (Value, Value) {
        let s = Store::memory().unwrap();
        let said = template(&s, "Kantor.potx", data).unwrap();
        let t = s.templates().unwrap().into_iter().find(|t| Some(t.id) == said["id"].as_i64()).unwrap();
        assert_eq!(t.name, "Kantor");
        (said, t.body)
    }

    #[test]
    fn a_template_keeps_its_colors_font_logo_and_kinds() {
        let chart = holder_of("chart", &place(48, 120, 864, 340), "");
        let title = || holder_of("title", "", "");
        let (said, t) = read(&deck(&[
            ("title", "", format!("{}{}", holder_of("ctrTitle", &place(100, 180, 760, 90), ""), holder_of("subTitle", &place(100, 300, 760, 60), ""))),
            ("obj", "", format!("{}{chart}{}", title(), holder_of("sldNum", &place(900, 500, 40, 20), ""))),
            ("vertTx", "", title()),
            ("blank", "", String::new()),
        ]));
        assert_eq!((said["left"].as_i64(), said["missing"].is_null()), (Some(0), true));
        let look = &t["look"];
        assert_eq!([&look["p"], &look["s"], &look["x"], &look["bg"], &look["ink"], &look["font"]], ["#0a5c36", "#e4b363", "#b23a48", "#ffffff", "#101820", "Sora"]);
        // Warna yang sama tidak ditawarkan dua kali.
        assert_eq!(look["extra"], json!(["#33658a", "#203040"]));
        let kinds: Vec<(&str, usize)> = t["kinds"].as_array().unwrap().iter().map(|k| (k["id"].as_str().unwrap(), k["els"].as_array().unwrap().len())).collect();
        assert_eq!(kinds, [("Cover", 2), ("Chart", 2), ("Empty", 0)]);
        // Judul tanpa letak sendiri mengikuti induknya, dan warna tulisan biasa tidak disebut.
        let e = &t["kinds"][1]["els"][0];
        assert_eq!((e["x"].as_f64(), e["w"].as_f64(), e["ph"].as_bool(), e.get("c")), (Some(48.0 + 7.2), Some(864.0 - 14.4), Some(true), None));
        assert_eq!(t["kinds"][1]["els"][1]["want"], "chart");
        // Logonya tampil di semua slide, terkunci, dan bisa diganti dari panel template.
        let logo = &t["every"][0];
        assert_eq!((logo["t"].as_str(), logo["tag"].as_i64(), logo["alt"].as_str(), logo["cover"].as_bool()), (Some("pic"), Some(99), Some("Logo kantor"), Some(true)));
        assert_eq!([&logo["x"], &logo["y"], &logo["w"], &logo["h"]].map(|v| v.as_f64().unwrap()), [860.0, 480.0, 80.0, 40.0]);
    }

    #[test]
    fn shapes_come_along_and_hidden_ones_stay_hidden() {
        let paint = r#"<a:solidFill><a:schemeClr val="accent2"/></a:solidFill>"#;
        let (said, t) = read(&deck(&[
            ("titleOnly", "", format!("{}{}", shape_of("rect", &place(0, 0, 960, 20), paint), holder_of("title", "", ""))),
            ("blank", r#"showMasterSp="0""#, shape_of("chevron", &place(700, 100, 200, 100), paint)),
            ("cust", "", shape_of("smileyFace", &place(10, 10, 50, 50), paint)),
        ]));
        // Bentuk yang tidak dikenal dihitung, supaya bisa diberitahukan.
        assert_eq!(said["left"], 1);
        // Satu jenis menyembunyikan isi induknya, jadi logonya dibagikan ke jenis yang lain saja.
        assert_eq!(t["every"], json!([]));
        let types = |i: usize| -> Vec<&str> { t["kinds"][i]["els"].as_array().unwrap().iter().map(|e| e["t"].as_str().unwrap()).collect() };
        assert_eq!((types(0), types(1), types(2)), (vec!["pic", "box", "text"], vec!["pic"], vec!["pic"]));
        let bar = &t["kinds"][0]["els"][1];
        assert_eq!((bar["c"].as_str(), bar["fix"].as_bool(), bar["under"].as_bool()), (Some("s"), Some(true), Some(true)));
        let arrow = &t["kinds"][1]["els"][0];
        assert_eq!((arrow["x"].as_f64(), arrow["w"].as_f64()), (Some(700.0), Some(200.0)));
    }

    #[test]
    fn turned_and_mirrored_things_end_up_where_powerpoint_shows_them() {
        let paint = r#"<a:solidFill><a:schemeClr val="accent2"/></a:solidFill>"#;
        // Kotak di seperempat kiri kelompoknya.
        let group = |how: &str| {
            let at = place(400, 200, 200, 100).replace("<a:xfrm>", &format!("<a:xfrm {how}>")).replace("</a:xfrm>", &format!(r#"<a:chOff x="{0}" y="{1}"/><a:chExt cx="{0}" cy="{2}"/></a:xfrm>"#, 1000, 0, 500));
            let part = r#"<a:xfrm><a:off x="1000" y="0"/><a:ext cx="250" cy="500"/></a:xfrm>"#;
            format!(r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="4" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>{at}</p:grpSpPr>{}</p:grpSp>"#, shape_of("rect", part, paint))
        };
        let photo = |how: &str| format!(r#"<p:pic><p:nvPicPr><p:cNvPr id="5" name="Foto"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId50"/></p:blipFill><p:spPr>{}<a:prstGeom prst="rect"/></p:spPr></p:pic>"#, place(100, 100, 80, 40).replace("<a:xfrm>", &format!("<a:xfrm {how}>")));
        let rim = format!(r#"{paint}<a:ln w="25400"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln>"#);
        let (said, t) = read(&deck(&[
            ("blank", r#"showMasterSp="0""#, group(r#"rot="5400000""#)),
            ("blank", r#"showMasterSp="0""#, group(r#"flipH="1""#)),
            ("blank", r#"showMasterSp="0""#, group("")),
            ("blank", r#"showMasterSp="0""#, photo(r#"rot="5400000""#)),
            ("blank", r#"showMasterSp="0""#, photo(r#"rot="2700000""#)),
            ("blank", r#"showMasterSp="0""#, shape_of("rect", &place(100, 100, 80, 40), &rim)),
        ]));
        assert_eq!(said["left"], 0);
        let one = |i: usize| {
            let e = &t["kinds"][i]["els"][0];
            (e["t"].as_str().unwrap().to_string(), [&e["x"], &e["y"], &e["w"], &e["h"]].map(|v| v.as_f64().unwrap().round()))
        };
        assert_eq!(one(0), ("box".into(), [450.0, 150.0, 100.0, 50.0]));
        // Lebarnya 50, dan pindah dari kiri ke kanan.
        assert_eq!(one(1), ("box".into(), [550.0, 200.0, 50.0, 100.0]));
        assert_eq!(one(2), ("box".into(), [400.0, 200.0, 50.0, 100.0]));
        assert_eq!(one(3), ("pic".into(), [120.0, 80.0, 40.0, 80.0]));
        assert_eq!((t["kinds"][3]["els"][0]["pw"].as_f64(), t["kinds"][3]["els"][0]["tall"].as_f64()), (Some(20.0), Some(40.0)));
        assert_eq!(one(4), ("pic".into(), [98.0, 78.0, 85.0, 85.0]));
        // Garis tepinya ikut digambar, jadi kotaknya sedikit lebih besar.
        assert_eq!(one(5), ("pic".into(), [98.0, 98.0, 84.0, 44.0]));
    }

    #[test]
    fn what_tilik_writes_can_be_read_back() {
        let s = Store::memory().unwrap();
        let ask = serde_json::from_value(json!({ "form": "pptx", "look": { "head": "Sora", "body": "Arial", "accents": ["#0a5c36", "#e4b363", "#b23a48"] }, "kinds": [{ "name": "Cover" }, { "name": "Chart" }], "slides": [{}] })).unwrap();
        let data = crate::slides::file(&s, &ask).unwrap().1;
        let (_, t) = read(&data);
        assert_eq!(t["look"]["font"], "Sora");
        assert_eq!([&t["look"]["p"], &t["look"]["s"], &t["look"]["x"]], ["#0a5c36", "#e4b363", "#b23a48"]);
        assert_eq!(t["kinds"].as_array().unwrap().iter().map(|k| k["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Cover", "Chart"]);
    }

    #[test]
    fn files_that_cannot_be_read_say_why() {
        let s = Store::memory().unwrap();
        let why = |data: &[u8]| template(&s, "a.pptx", data).unwrap_err().message;
        assert!(why(&[0xd0, 0xcf, 0x11, 0xe0, 1, 2, 3]).contains("older PowerPoint"));
        assert!(why(b"bukan berkas").contains("PPTX or POTX"));
        assert!(why(&deck(&[])).contains("no slide layouts"));
        assert!(s.templates().unwrap().is_empty());
    }
}
