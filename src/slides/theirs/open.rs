//! Presentasi dari berkas PowerPoint. Tiap isi slidenya menjadi satu elemen, supaya bisa disunting lagi di Tilik. Yang tidak
//! punya padanan menjadi satu gambar, dan yang tidak bisa digambar menjadi tempat kosong dengan keterangannya.
use super::words::{Base, Block, Para, Sign};
use super::*;
use crate::decks::Deck;
use std::collections::BTreeMap;

/// Paling banyak slide, dan paling banyak isi di satu slide. Yang lebih dari ini memberatkan penyuntingnya.
const SLIDES: usize = 300;
const THINGS: usize = 200;

type El = Map<String, Value>;
/// Yang tidak bisa dibawa: jenisnya, dan banyaknya.
pub type Lost = BTreeMap<&'static str, usize>;

/// Slide yang sedang dibaca, beserta jenis dan induknya.
pub struct Page<'a> {
    pub s: Sheet<'a>,
    /// Jenis slidenya, lalu induknya.
    pub ups: [N<'a>; 2],
    /// Gaya tulisan di luar tempat bawaan jenis slide.
    pub plain: Option<N<'a>>,
    pub tables: Option<N<'a>>,
}
impl<'a> Page<'a> {
    /// Tempat yang sama di jenis slidenya dan di induknya.
    fn kin(&self, ph: N) -> Vec<N<'a>> {
        let (kind, idx) = (attr(ph, "type").unwrap_or("obj"), attr(ph, "idx"));
        let group = |k: &str| match k {
            "title" | "ctrTitle" => 0,
            "dt" => 1,
            "ftr" => 2,
            "sldNum" => 3,
            "hdr" => 4,
            _ => 5,
        };
        let find = |page: N<'a>, same: &dyn Fn(N) -> bool| at(page, "cSld/spTree")?.descendants().find(|n| holds(*n).is_some_and(same));
        let [layout, master] = self.ups;
        let exact = |p: N| attr(p, "type").unwrap_or("obj") == kind;
        let first = idx.and_then(|i| find(layout, &|p| attr(p, "idx") == Some(i))).or_else(|| find(layout, &exact)).or_else(|| find(layout, &|p| group(attr(p, "type").unwrap_or("obj")) == group(kind)));
        first.into_iter().chain(find(master, &|p| group(attr(p, "type").unwrap_or("obj")) == group(kind))).collect()
    }
}
/// Tulisan sebuah isi. Di papan klip Office tempatnya satu lapis lebih dalam.
fn worded<'a>(n: N<'a>) -> Option<N<'a>> {
    kid(n, "txBody").or_else(|| at(n, "txSp/txBody"))
}
/// Tanda bahwa sebuah isi mengisi tempat di jenis slidenya.
fn holds<'a>(n: N<'a>) -> Option<N<'a>> {
    if !matches!(n.tag_name().name(), "sp" | "pic" | "graphicFrame") {
        return None;
    }
    at(n.children().find(|c| c.tag_name().name().starts_with("nv"))?, "nvPr/ph")
}
fn light(c: Rgb) -> f64 {
    let f = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}
/// Yang sudah ada di slidenya, untuk tahu apa yang ada di bawah sebuah tulisan.
#[derive(Default)]
pub struct Pile {
    pub els: Vec<El>,
    /// Letak hiasan dari templatenya.
    under: Vec<Rect>,
    /// Warna latarnya, kalau latarnya memang halaman biasa.
    page: Option<Rgb>,
    /// Warna tulisan biasa di tempat asalnya, kalau isinya ditempel ke slide yang lain.
    ink: Option<Rgb>,
}
fn place(e: &El) -> Rect {
    ["x", "y", "w", "h"].map(|k| e.get(k).and_then(Value::as_f64).unwrap_or(0.0))
}
fn meets(a: Rect, b: Rect) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}
impl Pile {
    pub fn pasted(p: &Palette) -> Pile {
        Pile { ink: Some(p.get("tx1", [0; 3])), ..Pile::default() }
    }
    /// Warna tulisan. Tilik mengganti warna template yang tidak terbaca di atas halamannya, padahal di bawahnya bisa saja
    /// ada gambar. "~0" menjaga warnanya tetap seperti di PowerPoint, dan masih mengikuti templatenya.
    fn tone(&self, d: &Dye, r: Rect) -> String {
        if self.ink == Some(d.c) && !self.els.iter().any(|e| e["t"] != "text" && meets(place(e), r)) {
            // Tulisan biasa langsung di atas slidenya mengikuti slide yang ditempeli, supaya tetap terbaca.
            return String::new();
        }
        let Some(name) = &d.name else { return hex(d.c) };
        let clear = self.page.is_some_and(|p| {
            let (a, b) = (light(d.c), light(p));
            (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 3.2
        }) && !self.under.iter().any(|u| meets(*u, r)) && !self.els.iter().any(|e| e["t"] != "text" && meets(place(e), r));
        match (clear, name.as_str()) {
            (true, "ink") => String::new(),
            (true, n) => n.into(),
            (false, n) => format!("{n}~0"),
        }
    }
}

impl Reader<'_> {
    /// Semua isi sebuah slide atau kelompok. group: nama kelompok paling luarnya.
    pub fn open(&mut self, p: &Page, tree: N, at_: Frame, group: &str, out: &mut Pile, lost: &mut Lost) {
        for n in tree.children().filter(|c| c.is_element()) {
            let kind = n.tag_name().name();
            if kind == "AlternateContent" {
                let full = |k: &str| kid(n, k).filter(|c| c.children().any(|c| c.is_element()));
                if let (Some(n), Some(at_)) = (full("Fallback").or_else(|| full("Choice")), at_.deeper()) {
                    self.open(p, n, at_, group, out, lost);
                }
                continue;
            }
            if !matches!(kind, "sp" | "cxnSp" | "pic" | "grpSp" | "graphicFrame" | "contentPart") {
                continue;
            }
            let about = n.children().find(|c| c.is_element() && c.tag_name().name().starts_with("nv"));
            let named = about.and_then(|a| kid(a, "cNvPr"));
            if named.is_some_and(|c| yes(c, "hidden")) {
                continue;
            }
            if out.els.len() >= THINGS {
                *lost.entry("item").or_default() += 1;
                continue;
            }
            let alt = named.and_then(|c| attr(c, "descr")).unwrap_or_default();
            let from = out.els.len();
            match kind {
                "grpSp" => {
                    match at(n, "grpSpPr/xfrm").and_then(|x| at_.inside(x)) {
                        Some(inner) => {
                            let name = if group.is_empty() { self.id() } else { group.to_string() };
                            self.open(p, n, inner, &name, out, lost);
                        }
                        None => *lost.entry("item").or_default() += 1,
                    }
                    continue;
                }
                "sp" | "cxnSp" => self.figure(p, n, alt, at_, out, lost),
                "pic" => self.shot(p, n, alt, at_, out, lost),
                _ => self.framed(p, n, alt, at_, out, lost),
            }
            // Bentuk dan tulisannya dipilih dan digeser bersama, seperti di PowerPoint.
            let new = out.els.len() - from;
            let name = match (group, new) {
                ("", 0 | 1) => continue,
                ("", _) => self.id(),
                (g, _) => g.to_string(),
            };
            out.els[from..].iter_mut().for_each(|e| _ = e.insert("g".into(), name.clone().into()));
        }
    }

    /// Sebuah bentuk, tempat tulisan, atau garis penghubung, beserta tulisannya.
    fn figure(&mut self, p: &Page, n: N, alt: &str, at_: Frame, out: &mut Pile, lost: &mut Lost) {
        let ph = holds(n);
        let kind = ph.map(|p| attr(p, "type").unwrap_or("obj"));
        let kin = ph.map(|h| p.kin(h)).unwrap_or_default();
        let all = || std::iter::once(n).chain(kin.iter().copied());
        let Some((r, turn, flip)) = all().find_map(|n| at_.put(at(n, "spPr/xfrm")?)) else { return };
        let none = kid(n, "spPr");
        let sp = all().filter_map(|n| kid(n, "spPr")).find(|s| kid(*s, "prstGeom").or_else(|| kid(*s, "custGeom")).is_some()).or(none);
        if let Some(sp) = sp {
            let area = all().filter_map(|n| kid(n, "spPr")).find_map(|s| {
                if kid(s, "grpFill").is_some() {
                    return n.ancestors().filter(|a| a.tag_name().name() == "grpSp").find_map(|g| fill(p.s.p, kid(g, "grpSpPr")?, None));
                }
                fill(p.s.p, s, None)
            }).or_else(|| {
                let f = at(n, "style/fillRef")?;
                let i = num(f, "idx")? as usize;
                (i > 0).then(|| styled(&p.s, i, p.s.p.dye(f, None).as_ref())).flatten()
            }).unwrap_or(Fill::No);
            let line = all().filter_map(|n| kid(n, "spPr")).find(|s| kid(*s, "ln").is_some()).unwrap_or(sp);
            let edge = self.edge(&p.s, line, at(n, "style/lnRef")).filter(|e| e.w > 0.0 && e.c.a > 0.01);
            let own = kid(line, "ln").is_some();
            self.body(p, sp, (r, turn, flip), &area, edge, own, alt, out, lost);
        }

        let Some(tb) = worded(n) else { return };
        let title = matches!(kind, Some("title" | "ctrTitle"));
        let small = matches!(kind, Some("dt" | "ftr" | "sldNum" | "hdr"));
        let style = match kind {
            None => p.plain,
            Some(_) if title => at(p.ups[1], "txStyles/titleStyle"),
            Some(_) if small => at(p.ups[1], "txStyles/otherStyle"),
            Some(_) => at(p.ups[1], "txStyles/bodyStyle"),
        };
        let base = Base {
            lists: all().filter_map(|n| kid(worded(n)?, "lstStyle")).chain(style).collect(),
            c: at(n, "style/fontRef").and_then(|f| p.s.p.dye(f, None)).or_else(|| out.ink.map(|c| Dye { c, name: None, a: 1.0 })),
            b: None,
            size: if title { 44.0 } else { 18.0 },
        };
        let pars = self.pars(p.s.p, tb, &base);
        let bodies: Vec<N> = all().filter_map(|n| kid(worded(n)?, "bodyPr")).collect();
        let get = |k: &str| bodies.iter().find_map(|b| attr(*b, k));
        let ask = ph.map(|h| hint(kin.first().copied().unwrap_or(n), kin.first().and_then(|k| holds(*k)).unwrap_or(h), kind.unwrap_or_default()));
        let inner = self.inset(r, sp, &get);
        let lean = get("anchor").unwrap_or("t");
        if pars.is_empty() {
            // Tempat yang masih kosong di PowerPoint juga kosong di Tilik.
            let (Some(kind), Some(ask), false) = (kind, ask, small) else { return };
            let want = match kind {
                "pic" | "clipArt" | "media" => "picture",
                "tbl" => "table",
                "chart" | "dgm" => "chart",
                _ => "",
            };
            if !want.is_empty() {
                let mut e = self.el("hole", r);
                e.insert("want".into(), want.into());
                out.els.push(e);
                return;
            }
            let bit = words::Bit { s: ask.clone(), c: base.lists.iter().find_map(|l| fill(p.s.p, at(*l, "lvl1pPr/defRPr")?, None)).and_then(|f| if let Fill::Flat(d) = f { Some(d) } else { None }), ..Default::default() };
            let size = base.lists.iter().find_map(|l| num(at(*l, "lvl1pPr/defRPr")?, "sz")).map_or(base.size, |s| s / 100.0) * self.pt;
            let side = match base.lists.iter().find_map(|l| attr(kid(*l, "lvl1pPr")?, "algn")) {
                Some("ctr") => "mid",
                Some("r") => "end",
                _ => "",
            };
            let blocks = Self::blocks(vec![Para { bits: vec![bit], size, side, ..Para::default() }], true);
            for mut e in self.said(&blocks, inner, lean, title, &ask, out) {
                e.remove("runs");
                e.insert("ph".into(), true.into());
                out.els.push(e);
            }
            return;
        }
        let blocks = Self::blocks(pars, title);
        // Dibalik tegak berarti tulisannya ikut terbalik.
        let turn = turn + if flip.1 { 180.0 } else { 0.0 };
        let tilt = match get("vert") {
            Some("vert" | "eaVert" | "wordArtVert" | "mongolianVert" | "wordArtVertRtl") => 90.0,
            Some("vert270") => 270.0,
            _ => 0.0,
        };
        let turn: f64 = (turn + tilt).rem_euclid(360.0);
        if turn > 1.0 && turn < 359.0 {
            // Tulisan di Tilik selalu datar, jadi yang miring menjadi gambar.
            let inner = if tilt > 0.0 { swapped(inner) } else { inner };
            let inner = if get("wrap") == Some("none") { self.loose(&blocks, inner, title) } else { inner };
            let ink = p.s.p.get("tx1", [0; 3]);
            let svg = self.typeset(&blocks, inner, lean, ink);
            let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
            let ([x, y, w, h], (s, c)) = (inner, turn.to_radians().sin_cos());
            let spots = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)].map(|(x, y)| (cx + (x - cx) * c - (y - cy) * s, cy + (x - cx) * s + (y - cy) * c));
            let (l, t) = spots.iter().fold((f64::MAX, f64::MAX), |a, b| (a.0.min(b.0), a.1.min(b.1)));
            let (r, b) = spots.iter().fold((f64::MIN, f64::MIN), |a, b| (a.0.max(b.0), a.1.max(b.1)));
            let said = blocks.iter().flat_map(|b| &b.pars).map(Para::plain).collect::<Vec<_>>().join(" ");
            let d = Drawing { body: format!(r#"<g transform="rotate({turn:.3} {cx:.2} {cy:.2})">{svg}</g>"#), area: Some([l, t, r - l, b - t]), name: "Text".into(), n: 1 };
            self.sketch(d, &said, out, lost);
            *lost.entry("turned").or_default() += 1;
            return;
        }
        let inner = if get("wrap") == Some("none") { self.loose(&blocks, inner, title) } else { inner };
        let els = self.said(&blocks, inner, lean, title, ask.as_deref().unwrap_or("Text"), out);
        out.els.extend(els);
    }
    /// Bagian dalam sebuah bentuk yang boleh ditulisi.
    fn inset<'a>(&self, [x, y, w, h]: Rect, sp: Option<N>, get: &dyn Fn(&str) -> Option<&'a str>) -> Rect {
        let form = sp.and_then(|s| attr(kid(s, "prstGeom")?, "prst")).unwrap_or("rect");
        // Tulisan di bentuk yang tidak kotak menempati kotak terbesar di dalamnya.
        let [l, t, r, b] = match form {
            "ellipse" | "flowChartConnector" | "donut" | "teardrop" | "octagon" => [0.146; 4],
            "diamond" | "flowChartDecision" => [0.25; 4],
            "triangle" => [0.25, 0.5, 0.25, 0.0],
            "rtTriangle" => [0.083, 0.583, 0.417, 0.083],
            "homePlate" => [0.0, 0.0, (0.25 * h / w.max(1.0)).min(0.25), 0.0],
            "chevron" => [(0.5 * h / w.max(1.0)).min(0.35), 0.0, (0.5 * h / w.max(1.0)).min(0.35), 0.0],
            "hexagon" | "parallelogram" | "trapezoid" | "flowChartInputOutput" | "flowChartPreparation" => [0.12, 0.05, 0.12, 0.05],
            "rightArrow" => [0.0, 0.25, 0.1, 0.25],
            "leftArrow" => [0.1, 0.25, 0.0, 0.25],
            "leftRightArrow" => [0.1, 0.25, 0.1, 0.25],
            "can" | "flowChartMagneticDisk" => [0.0, 0.25, 0.0, 0.0],
            "star5" => [0.31, 0.38, 0.31, 0.24],
            "heart" => [0.17, 0.25, 0.17, 0.33],
            "cloud" => [0.14, 0.17, 0.2, 0.2],
            _ => [0.0; 4],
        };
        let gap = |k: &str, or: f64| get(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(or) / 12700.0 * self.pt;
        let (l, t, r, b) = (l * w + gap("lIns", 91440.0), t * h + gap("tIns", 45720.0), r * w + gap("rIns", 91440.0), b * h + gap("bIns", 45720.0));
        [x + l, y + t, (w - l - r).max(4.0), (h - t - b).max(1.0)]
    }

    /// Gambar sebuah bentuk, sebagai bentuk yang bisa disunting kalau Tilik punya padanannya.
    #[expect(clippy::too_many_arguments)]
    fn body(&mut self, p: &Page, sp: N, (r, turn, flip): (Rect, f64, (bool, bool)), area: &Fill, edge: Option<Rim>, own: bool, alt: &str, out: &mut Pile, lost: &mut Lost) {
        let form = kid(sp, "prstGeom").and_then(|g| attr(g, "prst")).unwrap_or_default();
        let square = quarter(turn);
        let flat = if square.is_some_and(|q| q % 2 == 1) { swapped(r) } else { r };
        if let Fill::Photo(id) = area {
            let bf = kid(sp, "blipFill");
            let crop = bf.and_then(cropped);
            match self.posed(p.s.links, &[id], crop, (r, turn, flip), form, alt) {
                Some(mut e) => {
                    if matches!(form, "roundRect" | "flowChartAlternateProcess") && square.is_some() {
                        e.insert("r".into(), json!((bend(sp) * r[2].min(r[3])).round()));
                    }
                    out.els.push(e);
                }
                None => self.gap(flat, "picture", out, lost),
            }
            return;
        }
        let wire = wired(form);
        if straight(form) && square.is_some() && (r[2] < 0.5 || r[3] < 0.5) && edge.as_ref().is_none_or(Rim::even) {
            if let Some(e) = edge {
                let mut line = self.el("box", level(flat, e.w));
                line.insert("c".into(), e.c.say().into());
                line.insert("form".into(), "line".into());
                fade(&mut line, e.c.a);
                out.els.push(line);
            }
            return;
        }
        // Garis tepi dari gaya temanya tidak dibawa, supaya bentuk biasa tetap satu elemen.
        let edge = edge.filter(|_| own || wire || matches!(area, Fill::No));
        let simple = match form {
            "rect" | "flowChartProcess" => Some(""),
            "roundRect" | "flowChartAlternateProcess" | "flowChartTerminator" => Some("round"),
            "ellipse" | "flowChartConnector" => Some("circle"),
            _ => None,
        };
        // Gradasi di Tilik selalu dari satu warna ke warna lain dengan kepekatan yang sama.
        let even = match area {
            Fill::Flat(_) => true,
            Fill::Blend(all, _) => {
                let (a, b) = (&all[0].1, &all[all.len() - 1].1);
                (a.a - b.a).abs() < 0.02 && all.iter().all(|(_, d)| d.c == a.c || d.c == b.c)
            }
            _ => false,
        };
        let same = |e: &Rim| matches!(area, Fill::Flat(d) if d.c == e.c.c);
        let rim = edge.as_ref().filter(|e| !same(e));
        if let (Some(simple), true, true, Some((c, a))) = (simple, even, square.is_some(), worn(area))
            && rim.is_none_or(|e| e.even() && e.c.a > 0.99 && a > 0.99 && e.w * 2.0 < flat[2].min(flat[3]))
        {
            let round = match form {
                "flowChartTerminator" => 0.5,
                _ => bend(sp),
            } * flat[2].min(flat[3]);
            let mut one = |r: Rect, c: String, a: f64, round: f64| {
                let mut e = self.el("box", r);
                e.insert("c".into(), c.into());
                fade(&mut e, a);
                match simple {
                    "circle" => _ = e.insert("form".into(), "circle".into()),
                    "round" => _ = e.insert("r".into(), json!(round.round())),
                    _ => {}
                }
                e
            };
            // Bentuk di Tilik tidak punya garis tepi. Yang bertepi menjadi dua bentuk yang bertumpuk.
            let mut back = match rim {
                Some(e) => {
                    let (o, [x, y, w, h]) = (e.w / 2.0, flat);
                    let inner = one([x + o, y + o, w - e.w, h - e.w], c, a, (round - o).max(0.0));
                    let back = one([x - o, y - o, w + e.w, h + e.w], e.c.say(), 1.0, if simple == "round" { round + o } else { 0.0 });
                    vec![back, inner]
                }
                None => vec![one(flat, c, a, round)],
            };
            if at(sp, "effectLst/outerShdw").is_some() {
                back[0].insert("shadow".into(), true.into());
            }
            if !alt.is_empty() {
                back[0].insert("alt".into(), alt.into());
            }
            out.els.extend(back);
            return;
        }
        if matches!(area, Fill::No) && edge.is_none() {
            return;
        }
        let mut d = Drawing::default();
        match outline(sp, r[2].max(0.01), r[3].max(0.01)) {
            Some(path) => {
                d.add(r, &path, if wire || open_ended(form) { &Fill::No } else { area }, edge.as_ref(), (turn, flip.0, flip.1), "Shape");
                self.sketch(d, alt, out, lost);
            }
            None => *lost.entry("item").or_default() += 1,
        }
    }
    /// Satu gambar dari yang sudah disusun.
    pub fn sketch(&mut self, mut d: Drawing, alt: &str, out: &mut Pile, lost: &mut Lost) {
        let (left, mut els) = (self.left, Els::new());
        self.flush(&mut d, &mut els);
        if self.left > left {
            self.left = left;
            *lost.entry("item").or_default() += 1;
        }
        for mut e in els {
            e.insert("alt".into(), alt.into());
            out.els.push(e);
        }
    }
    /// Tempat kosong untuk yang tidak bisa dibawa.
    pub fn gap(&mut self, r: Rect, want: &'static str, out: &mut Pile, lost: &mut Lost) {
        let mut e = self.el("hole", r);
        e.insert("want".into(), if want == "diagram" { "picture" } else { want }.into());
        e.insert("hint".into(), format!("This {want} couldn't be opened").into());
        out.els.push(e);
        *lost.entry(want).or_default() += 1;
    }

    fn shot(&mut self, p: &Page, n: N, alt: &str, at_: Frame, out: &mut Pile, lost: &mut Lost) {
        let kin = holds(n).map(|h| p.kin(h)).unwrap_or_default();
        let Some(put) = std::iter::once(n).chain(kin.iter().copied()).find_map(|n| at_.put(at(n, "spPr/xfrm")?)) else { return };
        let Some(sp) = kid(n, "spPr") else { return };
        if n.descendants().any(|c| matches!(c.tag_name().name(), "videoFile" | "audioFile" | "quickTimeFile")) {
            *lost.entry("media").or_default() += 1;
        }
        match self.pic(&p.s, n, sp, put, alt) {
            Some(e) => out.els.push(e),
            None => {
                let r = if quarter(put.1).is_some_and(|q| q % 2 == 1) { swapped(put.0) } else { put.0 };
                self.gap(r, "picture", out, lost);
            }
        }
    }
    /// Grafik, tabel, SmartArt, dan isi dari aplikasi lain.
    fn framed(&mut self, p: &Page, n: N, alt: &str, at_: Frame, out: &mut Pile, lost: &mut Lost) {
        let Some((r, ..)) = kid(n, "xfrm").and_then(|x| at_.put(x)) else {
            *lost.entry("item").or_default() += 1;
            return;
        };
        let data = at(n, "graphic/graphicData");
        let inside = |k: &str| data.and_then(|d| kid(d, k));
        let (want, made) = if let Some(t) = inside("tbl") {
            ("table", self.table(p, t, r))
        } else if let Some(c) = inside("chart") {
            ("chart", self.chart(p, c, r))
        } else if let Some(ids) = inside("relIds") {
            ("diagram", self.diagram(p, ids, r))
        } else {
            // Isi dari aplikasi lain, misalnya lembar Excel, menyimpan gambarnya di sini.
            let photo = data.and_then(|d| d.descendants().find(|c| c.tag_name().name() == "pic"));
            let e = photo.and_then(|c| self.pic(&p.s, c, kid(c, "spPr")?, (r, 0.0, (false, false)), alt));
            match e {
                Some(e) => out.els.push(e),
                None => self.gap(r, "picture", out, lost),
            }
            return;
        };
        match made {
            Some(d) => self.sketch(d, alt, out, lost),
            None => self.gap(r, want, out, lost),
        }
    }

    /// Elemen tulisan dari kumpulan paragrafnya.
    fn said(&mut self, all: &[Block], area: Rect, lean: &str, head: bool, ask: &str, pile: &Pile) -> Vec<El> {
        let (spots, k) = self.seat(all, area, lean, head);
        // Satu tulisan mengecil sendiri di Tilik kalau tidak muat, jadi ukuran aslinya yang disimpan.
        let k = if all.len() == 1 { 1.0 } else { k };
        all.iter().zip(spots).enumerate().map(|(i, (b, r))| {
            let bits = || b.pars.iter().flat_map(|p| &p.bits).filter(|b| !b.s.trim().is_empty());
            let most = |f: &dyn Fn(&words::Bit) -> bool| bits().filter(|b| f(b)).map(|b| b.s.chars().count()).sum::<usize>();
            let all = most(&|_| true);
            let main = bits().map(|b| b.c.clone()).max_by_key(|c| most(&|b| b.c == *c)).flatten();
            let bold = !head && most(&|b| b.b) * 2 > all;
            let mut e = self.el("text", r);
            let mut runs: Vec<Value> = Vec::new();
            let mut put = |s: &str, look: Map<String, Value>| {
                if let (true, Some(Value::String(l))) = (look.is_empty(), runs.last_mut()) {
                    l.push_str(s);
                } else if look.is_empty() {
                    runs.push(s.into());
                } else {
                    let mut run = look;
                    run.insert("w".into(), s.into());
                    runs.push(run.into());
                }
            };
            let mut signs: Vec<(u8, u8)> = Vec::new();
            let mut count = 0;
            for (i, p) in b.pars.iter().enumerate() {
                if i > 0 {
                    put("\n", Map::new());
                }
                count = match p.sign {
                    Sign::Num(from) if count == 0 => from,
                    Sign::Num(_) => count + 1,
                    _ => 0,
                };
                // Penomoran di Tilik selalu mulai dari satu. Yang lain ditulis apa adanya.
                let typed = matches!(p.sign, Sign::Num(from) if from > 1);
                if typed {
                    put(&format!("{count}. "), Map::new());
                }
                signs.push(match p.sign {
                    Sign::Dot => (1, p.lv),
                    Sign::Num(_) if !typed => (2, p.lv),
                    _ => (0, 0),
                });
                for b in p.bits.iter().filter(|b| !b.s.is_empty()) {
                    let mut look = Map::new();
                    if b.b != bold && !head {
                        look.insert("b".into(), b.b.into());
                    }
                    for (k, on) in [("i", b.i), ("u", b.u)] {
                        if on {
                            look.insert(k.into(), true.into());
                        }
                    }
                    if b.c != main && !b.s.trim().is_empty() {
                        let c = b.c.as_ref().map_or("ink~0".into(), |c| pile.tone(c, r));
                        look.insert("c".into(), if c.is_empty() { "ink".into() } else { c }.into());
                    }
                    put(&b.s, look);
                }
            }
            e.insert("runs".into(), runs.into());
            while signs.last() == Some(&(0, 0)) {
                signs.pop();
            }
            if !signs.is_empty() {
                let one = |(k, lv): (u8, u8)| match k {
                    0 => json!({}),
                    k => json!({ "k": if k == 1 { "dot" } else { "num" }, "lv": lv }),
                };
                e.insert("li".into(), signs.into_iter().map(one).collect::<Vec<_>>().into());
            }
            let size = b.size * k;
            e.insert("s".into(), json!(((if head { size / self.grow } else { size }) * 10.0).round() / 10.0));
            if head {
                e.insert("f".into(), true.into());
            }
            if bold {
                e.insert("b".into(), 700.into());
            }
            if !b.side.is_empty() {
                e.insert("a".into(), b.side.into());
            }
            if let Some(c) = &main {
                let name = pile.tone(c, r);
                if !name.is_empty() {
                    e.insert("c".into(), name.into());
                }
                fade(&mut e, c.a);
            }
            // Yang punya petunjuk mengecil sendiri kalau tidak muat. Hanya yang pertama mengisi tempat di jenis slidenya.
            e.insert("hint".into(), if i == 0 { ask } else { "Text" }.into());
            e
        }).collect()
    }
}
/// Bentuk yang hanya punya garis, tanpa bidang di dalamnya.
fn open_ended(form: &str) -> bool {
    form == "arc" || form.ends_with("Brace") || form.ends_with("Bracket") || form == "bracePair" || form == "bracketPair"
}
fn fade(e: &mut El, a: f64) {
    if a < 0.995 {
        e.insert("o".into(), json!((a * 100.0).round() as u8));
    }
}
/// Catatan pembicara di sebuah slide.
fn notes(book: &mut Book, links: &Links) -> Option<String> {
    let text = book.text(of_kind(links, "notesSlide")?)?;
    let doc = Document::parse(&text).ok()?;
    let body = at(doc.root_element(), "cSld/spTree")?.children().find(|n| holds(*n).is_some_and(|p| attr(p, "type") == Some("body")))?;
    let said = said(kid(body, "txBody")?);
    Some(said.trim().chars().take(20_000).collect())
}

/// Baca berkasnya, lalu simpan slidenya sebagai presentasi baru dan rupanya sebagai template baru.
pub fn slides(store: &Store, file: &str, data: &[u8]) -> Res<Value> {
    let Style { mut r, show, links, sources, missing, mut body, kinds } = style(store, data, true)?;
    let bad = || Fail::new("This file can't be read as a PowerPoint presentation. Choose a PPTX file.");
    let show = Document::parse(&show).map_err(|_| bad())?;
    let show = show.root_element();
    let paths: Vec<String> = kid(show, "sldIdLst").into_iter().flat_map(|l| l.children()).filter_map(|s| links.get(link(s)?)).map(|(_, p)| p.clone()).collect();
    if paths.is_empty() {
        return Err(Fail::new("This file has no slides. To use its colors and layouts, make a template from it."));
    }
    let look = body["look"].clone();
    let mut lost = Lost::new();
    if paths.len() > SLIDES {
        lost.insert("slide", paths.len() - SLIDES);
    }

    // Induk dan jenis slidenya dibaca sekali saja.
    let masters: Vec<(Document, Document)> = sources.iter().filter_map(|s| Some((Document::parse(&s.master).ok()?, Document::parse(&s.theme).ok()?))).collect();
    if masters.len() < sources.len() {
        return Err(bad());
    }
    let palettes: Vec<Palette> = masters.iter().map(|(m, t)| {
        let mut p = palette(t.root_element(), m.root_element());
        p.name(&look);
        p
    }).collect();
    let mut texts: HashMap<String, (String, Links)> = HashMap::new();
    let pages: Vec<(Links, Option<String>)> = paths.iter().take(SLIDES).map(|p| {
        let links = r.book.links(p);
        let layout = of_kind(&links, "slideLayout").map(String::from);
        if let Some(l) = layout.as_ref().filter(|l| !texts.contains_key(*l))
            && let Some(text) = r.book.text(l)
        {
            texts.insert(l.clone(), (text, r.book.links(l)));
        }
        (links, layout)
    }).collect();
    let layouts: HashMap<&str, (Document, usize)> = texts.iter().filter_map(|(path, (text, links))| {
        let master = of_kind(links, "slideMaster")?;
        Some((path.as_str(), (Document::parse(text).ok()?, sources.iter().position(|s| s.path == master)?)))
    }).collect();
    let tables = of_kind(&links, "tableStyles").and_then(|p| r.book.text(p));
    let tables = tables.as_deref().and_then(|t| Document::parse(t).ok());
    let bare = Document::parse("<sldLayout/>").map_err(|_| bad())?;

    let (mut out, mut hidden, mut moves) = (Vec::new(), 0, false);
    for (path, (links, layout)) in paths.iter().zip(&pages) {
        let Some(text) = r.book.text(path) else {
            *lost.entry("slide").or_default() += 1;
            continue;
        };
        let Ok(doc) = Document::parse(&text) else {
            *lost.entry("slide").or_default() += 1;
            continue;
        };
        let page = doc.root_element();
        let (layout_doc, i) = layout.as_deref().and_then(|l| layouts.get(l)).map_or((&bare, 0), |(d, i)| (d, *i));
        let (master, theme) = (masters[i].0.root_element(), masters[i].1.root_element());
        let layout_ = layout_doc.root_element();
        let own = [page, layout_].into_iter().find_map(|n| at(n, "clrMapOvr/overrideClrMapping")).map(|m| palettes[i].mapped(m));
        let p = Page { s: Sheet { p: own.as_ref().unwrap_or(&palettes[i]), links, theme }, ups: [layout_, master], plain: kid(show, "defaultTextStyle"), tables: tables.as_ref().map(|t| t.root_element()) };
        let spot = layout.as_ref().and_then(|l| kinds.get(l));
        let kind = spot.and_then(|s| body["kinds"].as_array()?.iter().find(|k| k["id"] == s.id.as_str())).cloned().unwrap_or(Value::Null);
        hidden += matches!(attr(page, "show"), Some("0" | "false")) as usize;
        moves |= page.descendants().any(|n| matches!(n.tag_name().name(), "transition" | "bldLst") || n.tag_name().name() == "childTnLst" && n.descendants().any(|c| c.tag_name().name() == "animEffect" || c.tag_name().name() == "set"));

        let mut pile = Pile::default();
        let fixed: Vec<Els> = {
            let list = |v: &Value| -> Els { v.as_array().into_iter().flatten().filter_map(|e| e.as_object().cloned()).filter(|e| e.contains_key("fix")).collect() };
            let cover = kind["id"] == "Cover";
            let every: Els = list(&body["every"]).into_iter().filter(|e| !cover || e.contains_key("cover")).collect();
            vec![every, list(&kind["els"])]
        };
        let mut plain = matches!(attr(page, "showMasterSp"), Some("0" | "false"));
        let left = std::mem::take(&mut r.left);
        let back = match r.back(&p.s, page) {
            None => kind["back"].as_str().unwrap_or("bg").to_string(),
            Some((back, photo)) => {
                // Latar sendiri harus di bawah hiasan dari jenis slidenya, dan menggantikan gambar latarnya. Hiasannya jadi
                // disalin ke slide ini.
                if photo.is_some() || spot.is_some_and(|s| s.ground) {
                    pile.els.extend(photo.map(|mut e| {
                        e.remove("fix");
                        e.remove("under");
                        e
                    }));
                    if !plain {
                        let skip = spot.is_some_and(|s| s.ground) as usize;
                        for (i, l) in fixed.iter().enumerate() {
                            for mut e in l.iter().skip(if i == 1 { skip } else { 0 }).cloned() {
                                ["fix", "under", "cover", "tag"].iter().for_each(|k| _ = e.remove(*k));
                                e.insert("id".into(), r.id().into());
                                pile.els.push(e);
                            }
                        }
                    }
                    plain = true;
                }
                back
            }
        };
        *lost.entry("picture").or_default() += std::mem::replace(&mut r.left, left);
        if !plain {
            pile.under = fixed.iter().flatten().map(place).collect();
        }
        pile.page = look["bg"].as_str().filter(|_| back == "bg").and_then(|c| unhex(c.trim_start_matches('#')));
        if let Some(tree) = at(page, "cSld/spTree") {
            let base = r.base;
            r.open(&p, tree, base, "", &mut pile, &mut lost);
        }
        let mut els: Vec<El> = pile.els.into_iter().filter_map(|e| r.tidy(e)).collect();
        // Kelompok yang tinggal berisi satu tidak perlu lagi.
        let mut names: HashMap<String, usize> = HashMap::new();
        els.iter().filter_map(|e| e.get("g")?.as_str()).for_each(|g| *names.entry(g.into()).or_default() += 1);
        els.iter_mut().filter(|e| e.get("g").and_then(Value::as_str).is_some_and(|g| names[g] < 2)).for_each(|e| _ = e.remove("g"));
        let mut slide = json!({ "id": r.id(), "kind": kind["id"].as_str().unwrap_or("Empty"), "back": back, "els": els });
        if plain {
            slide["bare"] = true.into();
        }
        if let Some(n) = notes(&mut r.book, links).filter(|n| !n.is_empty()) {
            slide["notes"] = n.into();
        }
        out.push(slide);
    }
    if out.is_empty() {
        return Err(bad());
    }
    lost.retain(|_, n| *n > 0);
    body["seq"] = r.seq.into();
    if body["kinds"].as_array().is_none_or(Vec::is_empty) {
        body["kinds"] = json!([{ "id": "Empty", "name": "Empty", "back": "bg", "els": [] }]);
    }
    let name = called(file).unwrap_or_else(|| "Slides".into());
    let template = store.save_template(&Template { id: 0, name: name.clone(), body: body.clone() })?;
    let n = out.len();
    let deck = json!({ "template": template, "look": body, "slides": out, "seq": r.seq });
    let id = store.add_deck(&Deck { id: 0, name, description: None, folder_id: None, body: deck, created_at: String::new(), updated_at: String::new(), trashed_at: None })?;
    Ok(json!({ "id": id, "slides": n, "hidden": hidden, "moves": moves, "left": lost, "missing": missing }))
}
impl Reader<'_> {
    /// Buang yang letaknya tidak masuk akal. Di slide yang bukan 16:9, yang keluar dari slidenya tidak boleh muncul di sisi kosongnya.
    pub fn tidy(&self, mut e: El) -> Option<El> {
        let mut r = place(&e);
        if r.iter().any(|v| !v.is_finite() || v.abs() > 19_000.0) || r[2] < 0.0 || r[3] < 0.0 {
            return None;
        }
        let [px, py, pw, ph] = self.page;
        if self.page != [0.0, 0.0, W, H] {
            let away = [(0, 2, px, pw), (1, 3, py, ph)];
            for (at, long, from, size) in away {
                if r[at] + r[long] <= from + 0.5 {
                    r[at] -= from;
                } else if r[at] >= from + size - 0.5 {
                    r[at] += from;
                } else if e["t"] == "box" && !e.contains_key("form") && !e.contains_key("r") {
                    let end = (r[at] + r[long]).min(from + size);
                    r[at] = r[at].max(from);
                    r[long] = end - r[at];
                }
            }
            for (k, v) in ["x", "y", "w", "h"].into_iter().zip(r) {
                e.insert(k.into(), json!((v * 100.0).round() / 100.0));
            }
        }
        Some(e)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{holder_of, links, packed, place, shape_of};
    use super::*;

    const FLAT: &str = r#"<a:solidFill><a:srgbClr val="336699"/></a:solidFill>"#;
    fn tree(all: &str) -> String {
        format!("<p:spTree>{all}</p:spTree>")
    }
    fn layouts() -> Vec<(&'static str, &'static str, String)> {
        vec![("obj", "", format!("{}{}", holder_of("title", "", ""), holder_of("body", &place(48, 120, 864, 340), "")))]
    }
    /// Jawabannya, dan isi presentasi yang tersimpan.
    fn read(data: &[u8]) -> (Value, Value) {
        let s = Store::memory().unwrap();
        let said = slides(&s, "folder/Rapat.pptx", data).unwrap();
        let d = s.deck(said["id"].as_i64().unwrap()).unwrap();
        assert_eq!(d.name, "Rapat");
        assert!(tilik_native::fits(d.body.as_object().unwrap()));
        assert_eq!(s.templates().unwrap()[0].id, d.body["template"].as_i64().unwrap());
        (said, d.body)
    }
    /// Isi satu slide 16:9.
    fn one(all: &str) -> (Value, Vec<Value>) {
        let (said, d) = read(&packed(&layouts(), (12_192_000, 6_858_000), &[(&[], "", tree(all))], &[]));
        (said, d["slides"][0]["els"].as_array().unwrap().clone())
    }
    fn at_(e: &Value) -> [f64; 4] {
        ["x", "y", "w", "h"].map(|k| e[k].as_f64().unwrap().round())
    }
    fn text(at: &str, body: &str, pars: &str) -> String {
        format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="T"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{at}</p:spPr><p:txBody><a:bodyPr {body}/>{pars}</p:txBody></p:sp>"#)
    }

    #[test]
    fn each_object_stays_its_own_item() {
        let rim = format!(r#"{FLAT}<a:ln w="25400"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln>"#);
        let line = r#"<a:ln w="38100"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln>"#;
        let photo = format!(r#"<p:pic><p:nvPicPr><p:cNvPr id="5" name="Foto" descr="Kantor"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId50"/><a:srcRect l="50000"/></p:blipFill><p:spPr>{}<a:prstGeom prst="rect"/></p:spPr></p:pic>"#, place(500, 300, 60, 60));
        let (said, els) = one(&[
            shape_of("rect", &place(10, 20, 100, 50), FLAT), shape_of("ellipse", &place(200, 20, 100, 50), FLAT), shape_of("chevron", &place(300, 20, 100, 50), FLAT), shape_of("chevron", &place(400, 20, 100, 50), FLAT),
            shape_of("line", &place(10, 200, 300, 0), line), shape_of("line", &place(10, 220, 300, 100), line), photo, shape_of("roundRect", &place(600, 300, 100, 60), &rim),
        ].concat());
        assert_eq!((said["left"].clone(), said["slides"].as_i64()), (json!({}), Some(1)));
        let kinds: Vec<(&str, &str)> = els.iter().map(|e| (e["t"].as_str().unwrap(), e["form"].as_str().unwrap_or(""))).collect();
        assert_eq!(kinds, [("box", ""), ("box", "circle"), ("pic", ""), ("pic", ""), ("box", "line"), ("pic", ""), ("pic", ""), ("box", ""), ("box", "")]);
        assert_eq!((at_(&els[0]), els[0]["c"].as_str()), ([10.0, 20.0, 100.0, 50.0], Some("#336699")));
        assert_eq!(at_(&els[4]), [10.0, 199.0, 300.0, 3.0]);
        // Fotonya tinggal separuh kanannya.
        assert_eq!((at_(&els[6]), els[6]["pw"].as_f64(), els[6]["alt"].as_str()), ([500.0, 300.0, 60.0, 60.0], Some(20.0), Some("Kantor")));
        // Yang bertepi: dua kotak yang dipilih bersama.
        assert_eq!((els[7]["c"].as_str(), els[8]["c"].as_str(), at_(&els[8])), (Some("#ff0000"), Some("#336699"), [601.0, 301.0, 98.0, 58.0]));
        assert!(els[7]["g"] == els[8]["g"] && els[7]["g"].is_string() && els[6]["g"].is_null());
    }

    #[test]
    fn a_group_stays_a_group_of_separate_items() {
        let inner = |x: i64| shape_of("rect", &place(x, 0, 40, 40), FLAT);
        let group = |at: String, all: String| format!(r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="4" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>{at}</p:grpSpPr>{all}</p:grpSp>"#);
        let at = place(100, 100, 200, 40).replace("</a:xfrm>", r#"<a:chOff x="0" y="0"/><a:chExt cx="1270000" cy="508000"/></a:xfrm>"#);
        let (_, els) = one(&(group(at.clone(), (0..5).map(|i| inner(i * 20)).collect()) + &inner(700)));
        assert_eq!(els.len(), 6);
        assert!(els[..5].iter().all(|e| e["g"] == els[0]["g"] && e["g"].is_string()) && els[5]["g"].is_null());
        assert_eq!((at_(&els[1]), at_(&els[5])), ([140.0, 100.0, 80.0, 40.0], [700.0, 0.0, 40.0, 40.0]));
        // Kelompok yang dibungkus ribuan kali tidak membuat Tilik berhenti.
        let deep = "<p:grpSp><p:nvGrpSpPr/>".repeat(3000) + &format!("<p:grpSpPr>{at}</p:grpSpPr></p:grpSp>").repeat(3000);
        assert!(one(&deep).1.is_empty());
        let other = r#"<mc:AlternateContent xmlns:mc="m"><mc:Fallback>"#.repeat(3000) + "<p:sp/>" + &"</mc:Fallback></mc:AlternateContent>".repeat(3000);
        assert!(one(&other).1.is_empty());
    }

    #[test]
    fn text_keeps_its_styles_lists_and_place() {
        let list = r#"<a:p><a:pPr marL="1" indent="1"><a:buChar char="-"/></a:pPr><a:r><a:rPr sz="2000"/><a:t>Satu </a:t></a:r><a:r><a:rPr sz="2000" b="1" i="1"><a:solidFill><a:srgbClr val="C00000"/></a:solidFill></a:rPr><a:t>dua</a:t></a:r></a:p><a:p><a:pPr lvl="1"><a:buAutoNum type="arabicPeriod"/></a:pPr><a:r><a:rPr sz="1800" u="sng"/><a:t>tiga</a:t></a:r></a:p>"#;
        let (_, els) = one(&text(&place(100, 100, 400, 200), "", list));
        let e = &els[0];
        assert_eq!((els.len(), e["s"].as_f64(), at_(e)), (1, Some(20.0), [107.0, 104.0, 386.0, 194.0]));
        assert_eq!(e["runs"], json!(["Satu ", { "b": true, "i": true, "c": "#c00000", "w": "dua" }, "\n", { "u": true, "w": "tiga" }]));
        assert_eq!(e["li"], json!([{ "k": "dot", "lv": 0 }, { "k": "num", "lv": 1 }]));

        // Angka besar dan namanya punya ukuran sendiri-sendiri, tapi tetap satu kelompok.
        let two = r#"<a:p><a:pPr algn="ctr"/><a:r><a:rPr sz="5400" b="1"/><a:t>45%</a:t></a:r></a:p><a:p><a:pPr algn="ctr"/><a:r><a:rPr sz="1800"/><a:t>Tumbuh</a:t></a:r></a:p>"#;
        let (_, els) = one(&text(&place(100, 100, 200, 160), r#"anchor="ctr""#, two));
        assert_eq!(els.iter().map(|e| (e["s"].as_f64().unwrap(), e["a"].as_str().unwrap(), e["b"].as_i64())).collect::<Vec<_>>(), [(54.0, "mid", Some(700)), (18.0, "mid", None)]);
        assert!(els[0]["g"] == els[1]["g"] && els[0]["g"].is_string());
        let (a, b) = (at_(&els[0]), at_(&els[1]));
        assert!((a[1] - 100.0 - (260.0 - b[1] - b[3])).abs() < 3.0 && b[1] >= a[1] + 70.0, "{a:?} {b:?}");

        // Yang miring menjadi gambar, dan tulisannya tetap terbaca di keterangannya.
        let (said, els) = one(&text(&place(100, 100, 200, 40).replace("<a:xfrm>", r#"<a:xfrm rot="16200000">"#), "", two));
        assert_eq!((els[0]["t"].as_str(), els[0]["alt"].as_str(), said["left"]["turned"].as_i64()), (Some("pic"), Some("45% Tumbuh"), Some(1)));
        assert!(els[0]["h"].as_f64().unwrap() > els[0]["w"].as_f64().unwrap());
    }

    #[test]
    fn placeholders_take_their_place_and_look_from_the_layout() {
        let say = |t: &str| format!("<p:txBody><a:bodyPr/><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:txBody>");
        let (_, d) = read(&packed(&layouts(), (12_192_000, 6_858_000), &[
            (&[], "", tree(&(holder_of("title", "", &say("Judul")) + &holder_of("body", "", "<p:txBody><a:bodyPr/><a:p/></p:txBody>")))),
            (&[], r#"show="0" showMasterSp="0""#, tree("")),
        ], &[]));
        let els = d["slides"][0]["els"].as_array().unwrap();
        let title = &els[0];
        // Letak dan ukurannya dari induk. Warna tulisan biasa tidak disebut, dan petunjuknya sama dengan di jenis slidenya.
        assert_eq!((title["f"].as_bool(), title["runs"].clone(), title["hint"].as_str(), title.get("c"), title["x"].as_f64()), (Some(true), json!(["Judul"]), Some("Write a title"), None, Some(55.2)));
        assert!((title["s"].as_f64().unwrap() * 0.84 - 32.0).abs() < 0.1);
        assert_eq!((els[1]["ph"].as_bool(), els[1]["hint"].as_str(), els.len()), (Some(true), Some("Write here"), 2));
        assert_eq!((d["slides"][0]["kind"].clone(), d["slides"][1]["bare"].as_bool()), (d["look"]["kinds"][0]["id"].clone(), Some(true)));
    }

    #[test]
    fn a_slide_that_is_not_wide_keeps_its_shape() {
        let half = shape_of("ellipse", &place(300, 100, 120, 120), FLAT) + &shape_of("rect", &place(-60, 10, 120, 20), FLAT) + &shape_of("rect", &place(-200, 10, 100, 20), FLAT);
        let (_, d) = read(&packed(&layouts(), (9_144_000, 6_858_000), &[(&[], "", tree(&half))], &[]));
        let els = d["slides"][0]["els"].as_array().unwrap();
        // Lebarnya 720 dari 960, jadi ada 120 yang kosong di tiap sisi.
        assert_eq!(at_(&els[0]), [420.0, 100.0, 120.0, 120.0]);
        // Yang keluar dari slidenya tidak terlihat di sisi kosongnya.
        assert_eq!(at_(&els[1]), [120.0, 10.0, 60.0, 20.0]);
        assert!(at_(&els[2])[0] + 100.0 <= 0.0);
        // Halaman 10 kali 5,625 inci membesar, juga hurufnya.
        let (_, d) = read(&packed(&layouts(), (9_144_000, 5_143_500), &[(&[], "", tree(&text(&place(72, 72, 300, 40), "", r#"<a:p><a:r><a:rPr sz="1800"/><a:t>x</a:t></a:r></a:p>"#)))], &[]));
        assert_eq!((d["slides"][0]["els"][0]["s"].as_f64(), at_(&d["slides"][0]["els"][0])[0]), (Some(24.0), 106.0));
    }

    #[test]
    fn light_text_on_a_picture_stays_light() {
        let photo = format!(r#"<p:pic><p:nvPicPr><p:cNvPr id="5" name="Foto"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId50"/></p:blipFill><p:spPr>{}</p:spPr></p:pic>"#, place(0, 0, 960, 540));
        let say = |c: &str| text(&place(100, 100, 300, 40), "", &format!(r#"<a:p><a:r><a:rPr sz="1800"><a:solidFill><a:schemeClr val="{c}"/></a:solidFill></a:rPr><a:t>x</a:t></a:r></a:p>"#));
        assert_eq!(one(&(photo + &say("bg1"))).1[1]["c"], "bg~0");
        assert_eq!(one(&say("accent1")).1[0]["c"], "p");
        assert!(one(&say("tx1")).1[0].get("c").is_none());
    }

    #[test]
    fn a_picture_behind_a_slide_stays_behind_the_layout() {
        let bar = [("blank", "", shape_of("rect", &place(0, 500, 960, 40), FLAT))];
        let back = format!(r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId50"/></a:blipFill></p:bgPr></p:bg>{}"#, tree(""));
        let (_, d) = read(&packed(&bar, (12_192_000, 6_858_000), &[(&[], "", back)], &[]));
        let s = &d["slides"][0];
        // Hiasannya disalin ke slide ini: logo dari induknya, lalu bilah dari jenis slidenya.
        assert_eq!((s["bare"].as_bool(), s["els"].as_array().unwrap().iter().map(|e| e["t"].as_str().unwrap()).collect::<Vec<_>>()), (Some(true), vec!["pic", "pic", "box"]));
        assert_eq!((at_(&s["els"][0]), s["els"][2]["fix"].is_null()), ([0.0, 0.0, 960.0, 540.0], true));
    }

    fn framed(kind: &str, inside: &str) -> String {
        format!(r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="7" name="F" descr="Isi"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="5080000" cy="2540000"/></p:xfrm><a:graphic><a:graphicData uri="{kind}">{inside}</a:graphicData></a:graphic></p:graphicFrame>"#)
    }
    #[test]
    fn what_cannot_be_drawn_leaves_a_marked_spot() {
        const C: &str = r#"xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart""#;
        let chart = |kind: &str| format!(r#"<c:chartSpace {C}><c:chart><c:plotArea><c:{kind}><c:ser><c:idx val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="2"/><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>5</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:{kind}></c:plotArea></c:chart></c:chartSpace>"#);
        let (bar, radar) = (chart("barChart"), chart("radarChart"));
        let of = |id: &str| framed("chart", &format!(r#"<c:chart {C} r:id="{id}"/>"#));
        let own: &[(&str, &str, &str)] = &[("rId1", "chart", "../charts/bar.xml"), ("rId2", "chart", "../charts/radar.xml"), ("rId3", "chart", "../charts/hilang.xml")];
        let table = framed("table", r#"<a:tbl><a:tblGrid><a:gridCol w="100"/><a:gridCol w="300"/></a:tblGrid><a:tr h="100"><a:tc gridSpan="9"><a:txBody><a:bodyPr/><a:p><a:r><a:t>x</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl>"#);
        let all = tree(&(of("rId1") + &of("rId2") + &of("rId3") + &table + &framed("dgm", r#"<dgm:relIds xmlns:dgm="d" r:dm="rId9"/>"#)));
        let (said, d) = read(&packed(&layouts(), (12_192_000, 6_858_000), &[(own, "", all)], &[("ppt/charts/bar.xml", bar.as_bytes()), ("ppt/charts/radar.xml", radar.as_bytes())]));
        let els = d["slides"][0]["els"].as_array().unwrap();
        assert_eq!(els.iter().map(|e| (e["t"].as_str().unwrap(), e["want"].as_str().unwrap_or(""))).collect::<Vec<_>>(), [("pic", ""), ("hole", "chart"), ("hole", "chart"), ("pic", ""), ("hole", "picture")]);
        assert_eq!((els[0]["alt"].as_str(), at_(&els[0]), els[1]["hint"].as_str()), (Some("Isi"), [100.0, 100.0, 400.0, 200.0], Some("This chart couldn't be opened")));
        assert_eq!(said["left"], json!({ "chart": 2, "diagram": 1 }));
    }

    #[test]
    fn a_huge_file_is_cut_and_says_so() {
        let many: String = (0..THINGS + 7).map(|i| shape_of("rect", &place(i as i64, 0, 5, 5), FLAT)).collect();
        let (said, els) = one(&many);
        assert_eq!((els.len(), said["left"]["item"].as_i64()), (THINGS, Some(7)));
        let all: Vec<(&[(&str, &str, &str)], &str, String)> = (0..SLIDES + 2).map(|_| (&[][..], "", tree(""))).collect();
        let (said, d) = read(&packed(&layouts(), (12_192_000, 6_858_000), &all, &[]));
        assert_eq!((d["slides"].as_array().unwrap().len(), said["left"]["slide"].as_i64()), (SLIDES, Some(2)));
    }

    #[test]
    fn damaged_files_are_refused_and_leave_nothing_behind() {
        let s = Store::memory().unwrap();
        let why = |data: &[u8]| slides(&s, "a.pptx", data).unwrap_err().message;
        assert!(why(b"bukan berkas").contains("Choose a PPTX file"));
        assert!(why(&packed(&layouts(), (1, 1), &[], &[])).contains("no slides"));
        assert!(why(&packed(&layouts(), (12_192_000, 6_858_000), &[(&[], "", "<p:spTree>".into())], &[])).contains("Choose a PPTX file"));
        assert!(s.templates().unwrap().is_empty() && s.library().unwrap().is_empty());
        // Angka yang tidak masuk akal dilewati.
        let wild = r#"<a:xfrm rot="NaN"><a:off x="1e300" y="inf"/><a:ext cx="-5" cy="99999999999999999999"/></a:xfrm>"#;
        assert!(one(&(shape_of("chevron", wild, FLAT) + &shape_of("rect", wild, FLAT) + &text(wild, "", "<a:p><a:r><a:t>x</a:t></a:r></a:p>"))).1.is_empty());
    }

    #[test]
    fn slides_from_tilik_come_back() {
        let s = Store::memory().unwrap();
        let word = |t: &str, y: f64| json!({ "t": "text", "x": 48, "y": y, "w": 600, "h": 60, "s": t, "size": 24, "c": "#111111", "line": 1.0, "head": false });
        let ask = serde_json::from_value(json!({ "form": "pptx", "look": { "head": "Sora", "body": "Arial", "accents": ["#0a5c36"] }, "kinds": [{ "name": "Cover" }], "slides": [
            { "notes": "Ingat\nini", "items": [word("Halo", 40.0), { "t": "shape", "x": 100, "y": 200, "w": 80, "h": 40, "paint": { "a": "#336699" } }] }, { "items": [word("Kedua", 40.0)] }] })).unwrap();
        let (said, d) = read(&crate::slides::file(&s, &ask).unwrap().1);
        assert_eq!((said["slides"].as_i64(), said["left"].clone(), d["slides"][0]["notes"].as_str()), (Some(2), json!({}), Some("Ingat\nini")));
        let els = d["slides"][0]["els"].as_array().unwrap();
        assert_eq!((els[0]["runs"].clone(), els[0]["s"].as_f64(), els[1]["c"].as_str(), at_(&els[1])), (json!(["Halo"]), Some(24.0), Some("#336699"), [100.0, 200.0, 80.0, 40.0]));
        assert_eq!(d["slides"][1]["els"][0]["runs"], json!(["Kedua"]));
        let _ = links(&[]);
    }
}
