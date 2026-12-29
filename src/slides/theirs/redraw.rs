//! Tabel, SmartArt, dan grafik dari slide PowerPoint, masing-masing digambar ulang menjadi satu gambar.
use super::open::Page;
use super::words::{Base, Block, written};
use super::*;

/// Gaya tabel yang paling sering dipakai, untuk berkas yang tidak membawanya. {A}: warna utamanya.
const MEDIUM: &str = r#"<s xmlns:a="a"><wholeTbl><tcTxStyle><a:schemeClr val="dk1"/></tcTxStyle><tcStyle><tcBdr>{L}</tcBdr><fill><a:solidFill><a:schemeClr val="{A}"><a:tint val="20000"/></a:schemeClr></a:solidFill></fill></tcStyle></wholeTbl><band1H><tcStyle><fill><a:solidFill><a:schemeClr val="{A}"><a:tint val="40000"/></a:schemeClr></a:solidFill></fill></tcStyle></band1H><band1V><tcStyle><fill><a:solidFill><a:schemeClr val="{A}"><a:tint val="40000"/></a:schemeClr></a:solidFill></fill></tcStyle></band1V>{H}</s>"#;
const HEADS: [&str; 4] = ["lastCol", "firstCol", "lastRow", "firstRow"];
const SIDES: [&str; 4] = ["left", "right", "top", "bottom"];
/// Nomor gaya "Medium Style 2" untuk tiap aksen.
const ACCENTS: [(&str, &str); 7] = [
    ("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}", "accent1"), ("{21E4AEA4-8DFA-4A89-87EB-49C32662AFE0}", "accent2"), ("{F5AB1C69-6EDB-4FF4-983F-18BD219EF322}", "accent3"),
    ("{00A15C55-8517-42AA-B614-E9B94910E393}", "accent4"), ("{7DF18680-E054-41AD-8BC1-D1AEF772440D}", "accent5"), ("{93296810-A885-4BE3-A3E7-6D5BEEA58F35}", "accent6"),
    ("{073A0DAA-6AF3-43AB-8588-CEC1D06C72B9}", "dk1"),
];
const GRID: &str = "{5940675A-B579-460E-94D1-54222C63F5DA}";
fn ready(id: &str) -> Option<String> {
    let lines = |w: u32, c: &str| SIDES.iter().chain(&["insideH", "insideV"]).map(|s| format!(r#"<{s}><ln w="{w}"><a:solidFill><a:schemeClr val="{c}"/></a:solidFill></ln></{s}>"#)).collect::<String>();
    if id == GRID {
        return Some(format!(r#"<s xmlns:a="a"><wholeTbl><tcStyle><tcBdr>{}</tcBdr></tcStyle></wholeTbl></s>"#, lines(12700, "tx1")));
    }
    let accent = ACCENTS.iter().find(|a| a.0 == id)?.1;
    let heads: String = HEADS.iter().map(|h| format!(r#"<{h}><tcTxStyle b="on"><a:schemeClr val="lt1"/></tcTxStyle><tcStyle><fill><a:solidFill><a:schemeClr val="{accent}"/></a:solidFill></fill></tcStyle></{h}>"#)).collect();
    Some(MEDIUM.replace("{L}", &lines(12700, "lt1")).replace("{H}", &heads).replace("{A}", accent))
}
struct Cell {
    area: Rect,
    blocks: Vec<Block>,
    inner: Rect,
    lean: &'static str,
    back: Option<Dye>,
    ink: Rgb,
    /// Garis di kiri, kanan, atas, dan bawahnya.
    edges: [Option<(Dye, f64)>; 4],
}

impl Reader<'_> {
    pub fn table(&mut self, p: &Page, t: N, r: Rect) -> Option<Drawing> {
        let pr = kid(t, "tblPr");
        let on = |k: &str| pr.is_some_and(|p| yes(p, k));
        let id = pr.and_then(|p| kid(p, "tableStyleId")).and_then(|i| i.text()).unwrap_or_default().trim();
        let own = p.tables.and_then(|t| t.children().find(|s| attr(*s, "styleId") == Some(id)));
        let spare = if own.is_none() { ready(id) } else { None };
        let spare = spare.as_deref().and_then(|s| Document::parse(s).ok());
        let wide: Vec<f64> = kid(t, "tblGrid")?.children().filter(|c| c.is_element()).filter_map(|c| num(c, "w")).collect();
        let whole: f64 = wide.iter().sum();
        let rows: Vec<N> = t.children().filter(|c| c.tag_name().name() == "tr").collect();
        if wide.is_empty() || whole <= 0.0 || rows.is_empty() || wide.len() * rows.len() > 5000 {
            return None;
        }
        let kx = r[2] / whole;
        let xs: Vec<f64> = std::iter::once(0.0).chain(wide.iter().scan(0.0, |s, w| {
            *s += w * kx;
            Some(*s)
        })).map(|x| x + r[0]).collect();
        let (nr, nc) = (rows.len(), wide.len());

        let mut cells: Vec<(usize, usize, usize, Cell)> = Vec::new();
        let mut tall: Vec<f64> = rows.iter().map(|r| num(*r, "h").unwrap_or(0.0).max(0.0) / 12700.0 * self.pt).collect();
        for (i, row) in rows.iter().enumerate() {
            for (j, c) in row.children().filter(|c| c.tag_name().name() == "tc").enumerate().take(nc) {
                if yes(c, "hMerge") || yes(c, "vMerge") {
                    continue;
                }
                let span = |k: &str, most: usize| num(c, k).unwrap_or(1.0).clamp(1.0, most as f64) as usize;
                let (cols, deep) = (span("gridSpan", nc - j), span("rowSpan", nr - i));
                // Bagian gaya yang berlaku di sel ini, dari yang paling umum.
                let (di, dj) = (i - on("firstRow") as usize * (i > 0) as usize, j - on("firstCol") as usize * (j > 0) as usize);
                let is = [
                    ("wholeTbl", true),
                    ("band1V", on("bandCol") && dj % 2 == 0), ("band2V", on("bandCol") && dj % 2 == 1),
                    ("band1H", on("bandRow") && di % 2 == 0), ("band2H", on("bandRow") && di % 2 == 1),
                    ("lastCol", on("lastCol") && j + cols == nc), ("firstCol", on("firstCol") && j == 0),
                    ("lastRow", on("lastRow") && i + deep == nr), ("firstRow", on("firstRow") && i == 0),
                ];
                let style = |k: &str| own.or(spare.as_ref().map(|d| d.root_element())).and_then(|s| kid(s, k));
                let (mut back, mut tone, mut bold, mut edges) = (None, None, None, [const { None }; 4]);
                for part in is.iter().filter(|x| x.1).filter_map(|x| style(x.0)) {
                    if let Some(tx) = kid(part, "tcTxStyle") {
                        tone = p.s.p.dye(tx, None).or(tone);
                        bold = attr(tx, "b").map(|b| b == "on").or(bold);
                    }
                    let Some(look) = kid(part, "tcStyle") else { continue };
                    if let Some(f) = kid(look, "fill").and_then(|f| fill(p.s.p, f, None)).or_else(|| {
                        let f = kid(look, "fillRef")?;
                        styled(&p.s, num(f, "idx")? as usize, p.s.p.dye(f, None).as_ref())
                    }) {
                        back = first(f);
                    }
                    let outer = [j == 0, j + cols == nc, i == 0, i + deep == nr];
                    for (k, side) in SIDES.iter().enumerate() {
                        // Bagian yang hanya satu baris atau kolom memakai garis luarnya sendiri.
                        let inner = if k < 2 { "insideV" } else { "insideH" };
                        let edge = outer[k] || part.tag_name().name().ends_with(if k < 2 { "Col" } else { "Row" });
                        let line = kid(look, "tcBdr").and_then(|b| kid(b, if edge { side } else { inner }).or_else(|| if edge { None } else { kid(b, side) }));
                        if let Some(l) = line {
                            edges[k] = self.border(p, kid(l, "ln"), kid(l, "lnRef"));
                        }
                    }
                }
                let look = kid(c, "tcPr");
                match look.and_then(|l| fill(p.s.p, l, None)) {
                    Some(Fill::No) => back = None,
                    Some(f) => back = first(f),
                    None => {}
                }
                for (k, name) in ["lnL", "lnR", "lnT", "lnB"].into_iter().enumerate() {
                    if let Some(l) = look.and_then(|l| kid(l, name)) {
                        edges[k] = self.border(p, Some(l), None);
                    }
                }
                let gap = |k: &str, or: f64| look.and_then(|l| num(l, k)).unwrap_or(or) / 12700.0 * self.pt;
                let gaps = [gap("marL", 91440.0), gap("marT", 45720.0), gap("marR", 91440.0), gap("marB", 45720.0)];
                let base = Base { lists: kid(c, "txBody").and_then(|b| kid(b, "lstStyle")).into_iter().chain(p.plain).collect(), c: tone.clone(), b: bold, size: 18.0 };
                let blocks = kid(c, "txBody").map(|b| Self::blocks(self.pars(p.s.p, b, &base), false)).unwrap_or_default();
                let w = xs[j + cols] - xs[j];
                let inner = [xs[j] + gaps[0], gaps[1], (w - gaps[0] - gaps[2]).max(4.0), gaps[3]];
                if deep == 1 {
                    // Tingginya di berkas sudah pas untuk huruf aslinya. Yang tumbuh hanya yang memang kurang.
                    let need = self.seat(&blocks, [0.0, 0.0, inner[2], 0.0], "", false).0.last().map_or(0.0, |r| r[1] + r[3]) * 0.88 + gaps[1] + gaps[3];
                    tall[i] = tall[i].max(need);
                }
                let lean = match look.and_then(|l| attr(l, "anchor")) {
                    Some("ctr") => "ctr",
                    Some("b") => "b",
                    _ => "",
                };
                let ink = tone.map_or(p.s.p.get("tx1", [0; 3]), |t| t.c);
                cells.push((i, i + deep, j, Cell { area: [xs[j], 0.0, w, 0.0], blocks, inner, lean, back, ink, edges }));
            }
        }
        let ys: Vec<f64> = std::iter::once(0.0).chain(tall.iter().scan(0.0, |s, h| {
            *s += h;
            Some(*s)
        })).map(|y| y + r[1]).collect();
        let (mut under, mut over, mut lines) = (String::new(), String::new(), String::new());
        for (i, end, _, mut c) in cells {
            (c.area[1], c.area[3]) = (ys[i], ys[end] - ys[i]);
            let [x, y, w, h] = c.area;
            if let Some(d) = &c.back {
                let _ = write!(under, r#"<rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}" fill="{}" fill-opacity="{:.2}"/>"#, hex(d.c), d.a);
            }
            let ends = [(x, y, x, y + h), (x + w, y, x + w, y + h), (x, y, x + w, y), (x, y + h, x + w, y + h)];
            for ((x1, y1, x2, y2), e) in ends.into_iter().zip(&c.edges) {
                if let Some((d, w)) = e {
                    let _ = write!(lines, r#"<path d="M{x1:.2} {y1:.2}L{x2:.2} {y2:.2}" stroke="{}" stroke-opacity="{:.2}" stroke-width="{w:.2}"/>"#, hex(d.c), d.a);
                }
            }
            let [ix, top, iw, low] = c.inner;
            over += &self.typeset(&c.blocks, [ix, y + top, iw, (h - top - low).max(1.0)], c.lean, c.ink);
        }
        let bottom = ys[nr];
        Some(Drawing { body: under + &lines + &over, area: Some([r[0] - 1.0, r[1] - 1.0, r[2] + 2.0, bottom - r[1] + 2.0]), name: "Table".into(), n: 1 })
    }
    fn border(&self, p: &Page, ln: Option<N>, style: Option<N>) -> Option<(Dye, f64)> {
        let c = match ln.map(|l| fill(p.s.p, l, None)) {
            Some(Some(f)) => first(f)?,
            Some(None) => return None,
            None => style.filter(|s| num(*s, "idx").unwrap_or(0.0) > 0.0).and_then(|s| p.s.p.dye(s, None))?,
        };
        let w = ln.and_then(|l| num(l, "w")).unwrap_or(12700.0) / 12700.0 * self.pt;
        (w > 0.0).then_some((c, w))
    }

    /// SmartArt. PowerPoint menyimpan hasil susunannya sebagai bentuk biasa.
    pub fn diagram(&mut self, p: &Page, ids: N, r: Rect) -> Option<Drawing> {
        let data = p.s.links.get(ids.attributes().find(|a| a.name() == "dm")?.value())?.1.clone();
        let data = self.book.text(&data)?;
        let data = Document::parse(&data).ok()?;
        let id = data.descendants().find(|n| n.tag_name().name() == "dataModelExt").and_then(|n| attr(n, "relId"))?;
        let path = p.s.links.get(id).filter(|l| l.0 == "diagramDrawing")?.1.clone();
        let text = self.book.text(&path)?;
        let doc = Document::parse(&text).ok()?;
        let links = self.book.links(&path);
        let tree = kid(doc.root_element(), "spTree")?;
        let page = Page { s: Sheet { p: p.s.p, links: &links, theme: p.s.theme }, ups: [doc.root_element(); 2], plain: None, tables: None };
        let at_ = Frame { x: r[0], y: r[1], ..self.base };
        let mut d = Drawing { name: "Diagram".into(), ..Drawing::default() };
        for n in tree.children().filter(|c| c.tag_name().name() == "sp").take(400) {
            let Some(sp) = kid(n, "spPr") else { continue };
            let Some((area, turn, flip)) = kid(sp, "xfrm").and_then(|x| at_.put(x)) else { continue };
            let look = fill(page.s.p, sp, None).or_else(|| {
                let f = at(n, "style/fillRef")?;
                styled(&page.s, num(f, "idx")? as usize, page.s.p.dye(f, None).as_ref())
            }).unwrap_or(Fill::No);
            // Gambar di dalam SmartArt tidak ikut tergambar, jadi lebih baik tidak setengah-setengah.
            if matches!(look, Fill::Photo(_)) {
                return None;
            }
            let edge = self.edge(&page.s, sp, at(n, "style/lnRef")).filter(|e| e.w > 0.0);
            if let Some(path) = outline(sp, area[2].max(0.01), area[3].max(0.01)) {
                d.add(area, &path, &look, edge.as_ref(), (turn, flip.0, flip.1), "Diagram");
            }
            let Some(tb) = kid(n, "txBody") else { continue };
            let base = Base { lists: kid(tb, "lstStyle").into_iter().collect(), c: at(n, "style/fontRef").and_then(|f| page.s.p.dye(f, None)), b: None, size: 18.0 };
            let blocks = Self::blocks(self.pars(page.s.p, tb, &base), false);
            let body = kid(tb, "bodyPr");
            let gap = |k: &str, or: f64| body.and_then(|b| num(b, k)).unwrap_or(or) / 12700.0 * self.pt;
            let [x, y, w, h] = kid(n, "txXfrm").and_then(|x| at_.rect(x)).unwrap_or(area);
            let (l, t) = (gap("lIns", 91440.0), gap("tIns", 45720.0));
            let inner = [x + l, y + t, (w - l - gap("rIns", 91440.0)).max(4.0), (h - t - gap("bIns", 45720.0)).max(1.0)];
            let lean = body.and_then(|b| attr(b, "anchor")).unwrap_or("t");
            let ink = page.s.p.get("tx1", [0; 3]);
            d.body += &self.typeset(&blocks, inner, lean, ink);
        }
        d.area.is_some().then_some(d)
    }

    /// Grafik, dari angka yang tersimpan di berkasnya.
    pub fn chart(&mut self, p: &Page, c: N, r: Rect) -> Option<Drawing> {
        let path = p.s.links.get(link(c)?)?.1.clone();
        let text = self.book.text(&path)?;
        let doc = Document::parse(&text).ok()?;
        let root = doc.root_element();
        let body = self.plot(p, root, r)?;
        Some(Drawing { body, area: Some(r), name: "Chart".into(), n: 1 })
    }
    fn plot(&mut self, p: &Page, root: N, r: Rect) -> Option<String> {
        let chart = kid(root, "chart")?;
        let area = kid(chart, "plotArea")?;
        let groups: Vec<Group> = area.children().filter(|n| n.tag_name().name().ends_with("Chart")).map(|n| Group::read(p.s.p, n)).collect::<Option<_>>()?;
        let all: Vec<&Line> = groups.iter().flat_map(|g| &g.lines).collect();
        if all.is_empty() || all.iter().all(|l| l.v.iter().all(Option::is_none)) || all.len() > 60 || all.iter().any(|l| l.v.len() > 4000) {
            return None;
        }
        let pie = groups.iter().any(|g| g.form == "pie");
        if pie && groups.len() > 1 {
            return None;
        }
        // Ukuran dan warna tulisannya.
        fn tx(n: Option<N>) -> Option<N> {
            kid(n?, "txPr")?.descendants().find(|c| c.tag_name().name() == "defRPr")
        }
        let size = |n: Option<N>, or: f64| tx(n).and_then(|d| num(d, "sz")).map_or(or, |s| s / 100.0 * self.pt);
        let whole = size(Some(root), 12.0 * self.pt);
        let ink = |n: Option<N>, or: Rgb| tx(n).and_then(|d| p.s.p.dye(kid(d, "solidFill")?, None)).map_or(or, |d| d.c);
        let plain = p.s.p.get("tx1", [0x40; 3]);
        let soft = ink(Some(root), plain);
        let mut out = String::new();
        if let Some(Fill::Flat(d)) = kid(root, "spPr").and_then(|s| fill(p.s.p, s, None)) {
            let _ = write!(out, r#"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="{}" fill-opacity="{:.2}"/>"#, r[0], r[1], r[2], r[3], hex(d.c), d.a);
        }
        let [mut x, mut y, mut w, mut h] = [r[0] + 6.0, r[1] + 6.0, r[2] - 12.0, r[3] - 12.0];

        // Judulnya: yang ditulis sendiri, atau nama deretnya kalau hanya satu.
        let auto = kid(chart, "autoTitleDeleted").is_none_or(|a| matches!(attr(a, "val"), Some("0" | "false")));
        let title = kid(chart, "title").map(|t| (t, t.descendants().filter(|c| c.tag_name().name() == "t").filter_map(|c| c.text()).collect::<String>()));
        let one = || if all.len() == 1 && groups.len() == 1 { all[0].name.clone() } else { String::new() };
        let title = title.map_or_else(|| (None, one()), |(t, s)| (Some(t), if s.trim().is_empty() { one() } else { s }));
        let title = Some(title).filter(|t| auto && !t.1.trim().is_empty());
        if let Some((n, s)) = title {
            let mark = n.and_then(|n| n.descendants().find(|c| matches!(c.tag_name().name(), "defRPr" | "rPr") && num(*c, "sz").is_some()));
            let z = mark.and_then(|m| num(m, "sz")).map_or(whole * 1.2, |s| s / 100.0 * self.pt).min(h * 0.15);
            let c = mark.and_then(|m| p.s.p.dye(kid(m, "solidFill")?, None)).map_or(soft, |d| d.c);
            let bold = mark.is_some_and(|m| yes(m, "b"));
            out += &label(&s, x + w / 2.0, y + z, z, "middle", c, bold);
            (y, h) = (y + z * 1.6, h - z * 1.6);
        }

        // Keterangan warnanya.
        let names: Vec<(String, Rgb)> = if pie { all[0].cats.iter().enumerate().map(|(i, c)| (c.clone(), all[0].tone(i))).collect() } else { all.iter().map(|l| (l.name.clone(), l.c)).collect() };
        if let Some(key) = kid(chart, "legend") {
            let z = size(Some(key), whole);
            let c = ink(Some(key), soft);
            let side = kid(key, "legendPos").and_then(|p| attr(p, "val")).unwrap_or("r");
            let long: Vec<f64> = names.iter().map(|n| self.ruler.span(&n.0, z) + z * 2.0).collect();
            let row = z * 1.5;
            let dot = |out: &mut String, x: f64, y: f64, n: &(String, Rgb)| {
                let _ = write!(out, r#"<rect x="{x:.2}" y="{y:.2}" width="{0:.2}" height="{0:.2}" fill="{1}"/>"#, z * 0.6, hex(n.1), y = y - z * 0.6);
                *out += &label(&n.0, x + z * 0.9, y, z, "start", c, false);
            };
            if matches!(side, "t" | "b") {
                // Beberapa baris kalau tidak muat dalam satu baris.
                let mut rows: Vec<(f64, Vec<usize>)> = vec![(0.0, Vec::new())];
                for (i, l) in long.iter().enumerate() {
                    if rows.last().is_some_and(|r| r.0 + l > w && !r.1.is_empty()) {
                        rows.push((0.0, Vec::new()));
                    }
                    if let Some(r) = rows.last_mut() {
                        r.0 += l;
                        r.1.push(i);
                    }
                }
                rows.truncate(((h * 0.3 / row) as usize).max(1));
                let tall = rows.len() as f64 * row;
                let top = if side == "t" { y } else { y + h - tall };
                for (k, (wide, some)) in rows.iter().enumerate() {
                    let mut at = x + (w - wide) / 2.0;
                    for i in some {
                        dot(&mut out, at, top + k as f64 * row + z, &names[*i]);
                        at += long[*i];
                    }
                }
                h -= tall + z * 0.5;
                if side == "t" {
                    y += tall + z * 0.5;
                }
            } else {
                let wide = long.iter().copied().fold(0.0, f64::max).min(w * 0.45);
                let some = names.len().min((h / row) as usize);
                let left = if side == "l" { x } else { x + w - wide };
                let top = y + (h - some as f64 * row) / 2.0;
                (0..some).for_each(|i| dot(&mut out, left, top + i as f64 * row + z, &names[i]));
                w -= wide + z;
                if side == "l" {
                    x += wide + z;
                }
            }
        }
        if w < 20.0 || h < 20.0 {
            return None;
        }
        if pie {
            self.pie(&groups[0], [x, y, w, h], whole, soft, &mut out);
            return Some(out);
        }

        // Sumbunya. Yang kedua ada di sebelah kanan.
        let axis = |id: &str| area.children().find(|n| n.tag_name().name().ends_with("Ax") && kid(*n, "axId").and_then(|a| attr(a, "val")) == Some(id));
        let of = |g: &Group, kinds: &[&str]| g.axes.iter().filter_map(|a| axis(a)).find(|n| kinds.contains(&n.tag_name().name()));
        let dots = groups.iter().any(|g| g.form == "dots");
        if dots && groups.iter().any(|g| g.form != "dots") {
            return None;
        }
        let side = groups.iter().any(|g| g.side);
        if side && groups.iter().any(|g| !g.side) {
            return None;
        }
        let up = |g: &Group| if g.form == "dots" { g.axes.last().and_then(|a| axis(a)) } else { of(g, &["valAx"]) };
        let mut scales: Vec<(Option<N>, Scale)> = Vec::new();
        let mut which: Vec<usize> = Vec::new();
        for g in &groups {
            let n = up(g);
            let i = scales.iter().position(|s| s.0.map(|n| n.id()) == n.map(|n| n.id())).unwrap_or_else(|| {
                scales.push((n, Scale::default()));
                scales.len() - 1
            });
            which.push(i);
            scales[i].1.take(g);
        }
        if scales.len() > 2 {
            return None;
        }
        // Garis angkanya secukupnya tempat yang ada.
        let (down, along) = ((h / (whole * 1.5)).clamp(4.0, 8.0), (w / (whole * 4.0)).clamp(3.0, 8.0));
        scales.iter_mut().for_each(|(n, s)| s.settle(*n, if side { along } else { down }));
        let gone = |n: Option<N>| n.is_none_or(|n| kid(n, "delete").is_some_and(|d| !matches!(attr(d, "val"), Some("0" | "false"))) || kid(n, "tickLblPos").and_then(|t| attr(t, "val")) == Some("none"));
        let cat = groups.iter().find_map(|g| if dots { g.axes.first().and_then(|a| axis(a)) } else { of(g, &["catAx", "dateAx", "serAx"]) });
        let mut across = Scale::default();
        if dots {
            all.iter().flat_map(|l| &l.at).for_each(|v| across.add(*v));
            across.settle(cat, along);
        }
        let cats: &[String] = all.iter().map(|l| l.cats.as_slice()).max_by_key(|c| c.len()).unwrap_or(&[]);
        let n = all.iter().map(|l| l.v.len()).max().unwrap_or(1).max(1);
        let (zv, zc) = (size(scales[0].0, whole), size(cat, whole));
        let marks: Vec<Vec<(f64, String)>> = scales.iter().map(|(n, s)| if gone(*n) { Vec::new() } else { s.marks() }).collect();
        // Judul sumbu.
        let named = |n: Option<N>| n.and_then(|n| kid(n, "title")).map(|t| t.descendants().filter(|c| c.tag_name().name() == "t").filter_map(|c| c.text()).collect::<String>()).filter(|t| !t.trim().is_empty());
        let (low_name, left_name) = if side { (named(scales[0].0), named(cat)) } else { (named(cat), named(scales[0].0)) };
        if let Some(t) = low_name {
            out += &label(&t, x + w / 2.0, y + h - whole * 0.3, whole, "middle", soft, false);
            h -= whole * 1.6;
        }
        if let Some(t) = left_name {
            let (cx, cy) = (x + whole, y + h / 2.0);
            let _ = write!(out, r#"<g transform="rotate(-90 {cx:.2} {cy:.2})">{}</g>"#, label(&t, cx, cy, whole, "middle", soft, false));
            (x, w) = (x + whole * 1.6, w - whole * 1.6);
        }
        let long = |r: &mut Ruler, m: &[(f64, String)], z: f64| m.iter().map(|m| r.span(&m.1, z)).fold(0.0, f64::max);
        let below: Vec<(f64, String)> = if dots { if gone(cat) { Vec::new() } else { across.marks() } } else { Vec::new() };
        let words = if gone(cat) || dots { 0.0 } else { cats.iter().map(|c| self.ruler.span(c, zc)).fold(0.0, f64::max) };
        let (left, right, low);
        let mut folded: Vec<Vec<String>> = Vec::new();
        if side {
            left = if words > 0.0 { words.min(w * 0.4) + 8.0 } else { 0.0 };
            right = long(&mut self.ruler, &marks[0], zv) / 2.0;
            low = if marks[0].is_empty() { 0.0 } else { zv * 1.6 };
        } else {
            left = long(&mut self.ruler, &marks[0], zv) + if marks[0].is_empty() { 0.0 } else { 8.0 };
            right = marks.get(1).map_or(0.0, |m| long(&mut self.ruler, m, zv) + 8.0);
            // Nama yang tidak muat sebaris dilipat, asal tiap katanya muat.
            let most = (w - left - right) / n as f64 - zc * 0.4;
            if words > most && cats.iter().flat_map(|c| c.split_whitespace()).all(|c| self.ruler.span(c, zc) <= most) {
                for c in cats {
                    let mut all: Vec<String> = Vec::new();
                    for t in c.split_whitespace() {
                        match all.last_mut() {
                            Some(l) if self.ruler.span(&format!("{l} {t}"), zc) <= most => *l = format!("{l} {t}"),
                            _ => all.push(t.into()),
                        }
                    }
                    folded.push(all);
                }
            }
            let rows = folded.iter().map(Vec::len).max().unwrap_or(1) as f64;
            if rows > 3.0 || rows * zc * 1.2 > h * 0.4 {
                folded.clear();
            }
            low = if words > 0.0 || !below.is_empty() { zc * if folded.is_empty() { 1.7 } else { 0.5 + rows * 1.2 } } else { 0.0 };
        }
        let top = zv * 0.5;
        (x, y, w, h) = (x + left, y + top, w - left - right, h - low - top);
        if w < 10.0 || h < 10.0 {
            return None;
        }
        // Garis bantunya.
        let line = |n: Option<N>, k: &str, or: Rgb| n.and_then(|n| at(n, k)).and_then(|s| fill(p.s.p, s, None)).map_or(Some(or), |f| first(f).map(|d| d.c));
        let faint = mixed(plain, 0.45, 1.0);
        let grid = |n: Option<N>| n.is_some_and(|n| kid(n, "majorGridlines").is_some());
        let mut rule = |x1: f64, y1: f64, x2: f64, y2: f64, c: Rgb| {
            let _ = write!(out, r#"<path d="M{x1:.2} {y1:.2}L{x2:.2} {y2:.2}" stroke="{}" stroke-width=".75"/>"#, hex(c));
        };
        for (i, (n, s)) in scales.iter().enumerate().filter(|(_, s)| grid(s.0)) {
            if let Some(c) = line(*n, "majorGridlines/spPr/ln", faint) {
                for (v, _) in s.marks() {
                    let k = s.at(v);
                    if side { rule(x + w * k, y, x + w * k, y + h, c) } else { rule(x, y + h * (1.0 - k), x + w, y + h * (1.0 - k), c) }
                }
            }
            if i > 0 {
                break;
            }
        }
        if dots && grid(cat) && let Some(c) = line(cat, "majorGridlines/spPr/ln", faint) {
            across.marks().iter().for_each(|(v, _)| rule(x + w * across.at(*v), y, x + w * across.at(*v), y + h, c));
        }
        // Urutan kategorinya bisa dibalik.
        let back = cat.and_then(|n| attr(at(n, "scaling/orientation")?, "val")) == Some("maxMin");
        let slot = |i: usize| (if back != side { n - 1 - i } else { i } as f64 + 0.5) / n as f64;
        for (g, i) in groups.iter().zip(&which) {
            let s = &scales[*i].1;
            let spot = |k: f64, v: f64| if side { (x + w * s.at(v), y + h * k) } else { (x + w * k, y + h * (1.0 - s.at(v))) };
            g.draw(&mut out, &spot, &|i| slot(i), &across, s.base(), 1.0 / n as f64, side);
            for t in g.says(s) {
                let z = whole.min(g.size.map_or(whole, |s| s * self.pt));
                let (px, py) = spot(t.0.map_or(t.4, slot) + t.1, t.2);
                let far = if t.2 < 0.0 { -1.0 } else { 1.0 };
                match (t.5, side) {
                    (true, _) => {
                        let (qx, qy) = spot(t.0.map_or(t.4, slot) + t.1, t.6);
                        out += &label(&t.3, (px + qx) / 2.0, (py + qy) / 2.0 + z * 0.35, z, "middle", t.7.unwrap_or(soft), false);
                    }
                    (_, true) => out += &label(&t.3, px + 4.0 * far, py + z * 0.35, z, if far > 0.0 { "start" } else { "end" }, t.7.unwrap_or(soft), false),
                    _ => out += &label(&t.3, px, if far > 0.0 { py - z * 0.4 } else { py + z * 1.1 }, z, "middle", t.7.unwrap_or(soft), false),
                }
            }
        }
        // Garis dan tulisan sumbunya.
        let zero = scales[0].1.at(scales[0].1.base());
        if let Some(c) = cat.filter(|_| !gone(cat)).and_then(|_| line(cat, "spPr/ln", mixed(plain, 0.6, 1.0))) {
            let (a, b) = if side { ((x + w * zero, y), (x + w * zero, y + h)) } else { ((x, y + h * (1.0 - zero)), (x + w, y + h * (1.0 - zero))) };
            let _ = write!(out, r#"<path d="M{:.2} {:.2}L{:.2} {:.2}" stroke="{}" stroke-width=".75"/>"#, a.0, a.1, b.0, b.1, hex(c));
        }
        for (i, (m, (node, s))) in marks.iter().zip(&scales).enumerate() {
            let c = ink(*node, soft);
            for (v, t) in m {
                let k = s.at(*v);
                out += &if side { label(t, x + w * k, y + h + zv * 1.3, zv, "middle", c, false) } else if i == 0 { label(t, x - 6.0, y + h * (1.0 - k) + zv * 0.35, zv, "end", c, false) } else { label(t, x + w + 6.0, y + h * (1.0 - k) + zv * 0.35, zv, "start", c, false) };
            }
        }
        let c = ink(cat, soft);
        for (v, t) in &below {
            out += &label(t, x + w * across.at(*v), y + h + zc * 1.3, zc, "middle", c, false);
        }
        for (i, all) in folded.iter().enumerate() {
            for (j, t) in all.iter().enumerate() {
                out += &label(t, x + w * slot(i), y + h + zc * (1.3 + 1.2 * j as f64), zc, "middle", c, false);
            }
        }
        if words > 0.0 && folded.is_empty() {
            // Nama yang terlalu rapat ditulis berselang.
            let room = if side { h / n as f64 / (zc * 1.2) } else { w / n as f64 / (words + zc * 0.4) };
            // Nama yang panjang boleh dipotong kalau tempatnya cukup untuk sebagian besarnya.
            let skip = if side { (1.0 / room).ceil().max(1.0) as usize } else if room > 0.55 { 1 } else { (0.75 / room).ceil().max(1.0) as usize };
            let most = if side { left - 8.0 } else { w / n as f64 * skip as f64 - zc * 0.3 };
            for (i, t) in cats.iter().enumerate().step_by(skip) {
                let mut t = t.clone();
                if self.ruler.span(&t, zc) > most {
                    while !t.is_empty() && self.ruler.span(&t, zc) + zc * 0.7 > most {
                        t.pop();
                    }
                    t = format!("{}\u{2026}", t.trim_end());
                }
                let k = slot(i);
                out += &if side { label(&t, x - 8.0, y + h * k + zc * 0.35, zc, "end", c, false) } else { label(&t, x + w * k, y + h + zc * 1.3, zc, "middle", c, false) };
            }
        }
        Some(out)
    }
    fn pie(&mut self, g: &Group, [x, y, w, h]: Rect, size: f64, soft: Rgb, out: &mut String) {
        let l = &g.lines[0];
        let v: Vec<f64> = l.v.iter().map(|v| v.unwrap_or(0.0).abs()).collect();
        let sum: f64 = v.iter().sum();
        let (cx, cy, big) = (x + w / 2.0, y + h / 2.0, w.min(h) / 2.0 * 0.94);
        let small = big * g.hole;
        let mut from = g.turn.to_radians() - std::f64::consts::FRAC_PI_2;
        let at = |a: f64, r: f64| (cx + r * a.cos(), cy + r * a.sin());
        for (i, one) in v.iter().enumerate().filter(|(_, v)| **v > 0.0) {
            // Lingkaran penuh dipotong sedikit, supaya lengkungnya tetap punya dua ujung.
            let by = (one / sum * std::f64::consts::TAU).min(std::f64::consts::TAU - 1e-4);
            let (a, b, big_one) = (at(from, big), at(from + by, big), (by > std::f64::consts::PI) as u8);
            let (c, d) = (at(from + by, small), at(from, small));
            let _ = write!(out, r##"<path d="M{:.2} {:.2}A{big:.2} {big:.2} 0 {big_one} 1 {:.2} {:.2}L{:.2} {:.2}A{small:.2} {small:.2} 0 {big_one} 0 {:.2} {:.2}Z" fill="{}" stroke="#ffffff" stroke-width="1"/>"##, a.0, a.1, b.0, b.1, c.0, c.1, d.0, d.1, hex(l.tone(i)));
            if let Some(say) = &g.say {
                let mut t: Vec<String> = Vec::new();
                if say.name {
                    t.extend(l.cats.get(i).cloned());
                }
                if say.value {
                    t.push(number(say.code.as_deref().unwrap_or(&l.code), *one));
                }
                if say.part {
                    t.push(number(say.code.as_deref().filter(|c| c.contains('%')).unwrap_or("0%"), one / sum));
                }
                let z = size.min(g.size.map_or(size, |s| s * self.pt));
                let p = at(from + by / 2.0, if g.hole > 0.0 { (big + small) / 2.0 } else { big * 0.65 });
                let c = g.ink.unwrap_or(soft);
                *out += &label(&t.join(" "), p.0, p.1 + z * 0.35, z, "middle", c, false);
            }
            from += by;
        }
    }
}
fn first(f: Fill) -> Option<Dye> {
    match f {
        Fill::Flat(d) => Some(d),
        Fill::Blend(all, _) | Fill::Glow(all, _) => all.into_iter().next().map(|x| x.1),
        _ => None,
    }
}
fn label(s: &str, x: f64, y: f64, size: f64, end: &str, c: Rgb, bold: bool) -> String {
    written(s, x, y, size, end, &format!(r#"fill="{}" font-weight="{}""#, hex(c), if bold { 700 } else { 500 }))
}

/// Satu deret angka.
struct Line {
    name: String,
    cats: Vec<String>,
    v: Vec<Option<f64>>,
    /// Letak mendatarnya, untuk sebaran.
    at: Vec<f64>,
    code: String,
    c: Rgb,
    /// Warna titik yang berbeda.
    own: HashMap<usize, Rgb>,
    w: f64,
    /// Titik-titiknya terlihat, dan garisnya terlihat.
    dots: bool,
    drawn: bool,
}
impl Line {
    fn tone(&self, i: usize) -> Rgb {
        self.own.get(&i).copied().unwrap_or(self.c)
    }
}
/// Angka yang ditulis di grafiknya.
struct Say {
    name: bool,
    value: bool,
    part: bool,
    code: Option<String>,
    middle: bool,
}
/// Deret-deret dengan bentuk yang sama.
struct Group {
    /// "bar", "line", "area", "pie", atau "dots".
    form: &'static str,
    side: bool,
    stack: bool,
    full: bool,
    lines: Vec<Line>,
    gap: f64,
    overlap: f64,
    hole: f64,
    turn: f64,
    axes: Vec<String>,
    say: Option<Say>,
    size: Option<f64>,
    ink: Option<Rgb>,
}
/// Isi sebuah daftar angka atau nama yang tersimpan, menurut nomornya.
fn cached(n: Option<N>) -> (Vec<Option<String>>, Option<String>) {
    let Some(c) = n.and_then(|n| n.descendants().find(|c| matches!(c.tag_name().name(), "numCache" | "strCache" | "numLit" | "strLit" | "multiLvlStrCache"))) else { return (Vec::new(), None) };
    let many = kid(c, "ptCount").and_then(|p| num(p, "val")).unwrap_or(0.0).clamp(0.0, 5000.0) as usize;
    let mut out = vec![None; many];
    // Kategori bertingkat: yang dipakai tingkat terdalamnya.
    let from = kid(c, "lvl").unwrap_or(c);
    for p in from.children().filter(|p| p.tag_name().name() == "pt") {
        if let (Some(i), Some(v)) = (num(p, "idx"), kid(p, "v").and_then(|v| v.text()))
            && let Some(at) = out.get_mut(i as usize)
        {
            *at = Some(v.to_string());
        }
    }
    (out, kid(c, "formatCode").and_then(|f| f.text()).map(String::from))
}
impl Group {
    /// Kosong kalau bentuknya tidak bisa digambar ulang.
    fn read(p: &Palette, n: N) -> Option<Group> {
        let val = |k: &str| kid(n, k).and_then(|v| attr(v, "val"));
        let form = match n.tag_name().name() {
            "barChart" | "bar3DChart" => "bar",
            "lineChart" | "line3DChart" => "line",
            "areaChart" | "area3DChart" => "area",
            "pieChart" | "pie3DChart" | "doughnutChart" => "pie",
            "scatterChart" => "dots",
            _ => return None,
        };
        let on = |n: N, k: &str| kid(n, k).is_some_and(|v| !matches!(attr(v, "val"), Some("0" | "false")));
        let many = val("varyColors").is_some_and(|v| v != "0" && v != "false");
        let accent = |i: usize| {
            let c = p.get(&format!("accent{}", i % 6 + 1), [0x44, 0x72, 0xc4]);
            // Setelah enam warna, warnanya diulang lebih gelap.
            if i < 6 { c } else { mixed(c, 0.55, 0.0) }
        };
        let paint = |s: Option<N>, k: &str| s.and_then(|s| fill(p, if k.is_empty() { s } else { kid(s, k)? }, None)).and_then(first).map(|d| d.c);
        let mut lines = Vec::new();
        for (i, s) in n.children().filter(|c| c.tag_name().name() == "ser").enumerate() {
            let order = kid(s, "idx").and_then(|o| num(o, "val")).unwrap_or(i as f64).clamp(0.0, 1000.0) as usize;
            let look = kid(s, "spPr");
            let (v, code) = cached(kid(s, if form == "dots" { "yVal" } else { "val" }));
            let v: Vec<Option<f64>> = v.into_iter().map(|v| v?.trim().parse().ok().filter(|v: &f64| v.is_finite())).collect();
            let (cats, cat_code) = cached(kid(s, if form == "dots" { "xVal" } else { "cat" }));
            let at = cats.iter().enumerate().map(|(i, c)| c.as_deref().and_then(|c| c.trim().parse().ok()).unwrap_or(i as f64 + 1.0)).collect();
            let dates = kid(s, "cat").is_some_and(|c| c.descendants().any(|c| c.tag_name().name() == "numCache"));
            let cats = cats.into_iter().map(|c| {
                let c = c.unwrap_or_default();
                match (dates, c.trim().parse::<f64>()) {
                    (true, Ok(v)) => number(cat_code.as_deref().unwrap_or("General"), v),
                    _ => c,
                }
            }).collect();
            let stroke = matches!(form, "line" | "dots");
            let none = kid(s, "spPr").and_then(|s| kid(s, "ln")).is_some_and(|l| kid(l, "noFill").is_some());
            let c = if stroke { paint(look, "ln") } else { paint(look, "") }.or_else(|| if form == "dots" { paint(s.children().find(|c| c.tag_name().name() == "marker").and_then(|m| kid(m, "spPr")), "") } else { None }).unwrap_or_else(|| accent(order));
            let mut own: HashMap<usize, Rgb> = HashMap::new();
            if form == "pie" || many && form == "bar" && n.children().filter(|c| c.tag_name().name() == "ser").count() == 1 && paint(look, "").is_none() {
                own.extend((0..v.len()).map(|i| (i, accent(i))));
            }
            for d in s.children().filter(|c| c.tag_name().name() == "dPt") {
                if let (Some(i), Some(c)) = (kid(d, "idx").and_then(|i| num(i, "val")), paint(kid(d, "spPr"), "")) {
                    own.insert(i as usize, c);
                }
            }
            let mark = kid(s, "marker").and_then(|m| attr(kid(m, "symbol")?, "val"));
            lines.push(Line {
                name: cached(kid(s, "tx")).0.into_iter().flatten().collect::<Vec<_>>().join(" "),
                cats, v, at, code: code.unwrap_or_else(|| "General".into()), c, own,
                w: look.and_then(|s| num(kid(s, "ln")?, "w")).map_or(2.25, |w| w / 12700.0).clamp(0.25, 20.0),
                dots: if form == "dots" { mark != Some("none") } else { form == "line" && (none || mark.map_or(val("marker") == Some("1"), |m| m != "none")) },
                drawn: !none,
            });
        }
        let told = kid(n, "dLbls").into_iter().chain(n.children().filter(|c| c.tag_name().name() == "ser").filter_map(|s| kid(s, "dLbls"))).find(|d| ["showVal", "showCatName", "showPercent"].iter().any(|k| on(*d, k)));
        let mark = told.and_then(|d| d.descendants().find(|c| c.tag_name().name() == "defRPr"));
        let group = val("grouping").unwrap_or_default();
        Some(Group {
            form, side: val("barDir") == Some("bar"),
            stack: matches!(group, "stacked" | "percentStacked"), full: group == "percentStacked",
            lines,
            gap: val("gapWidth").and_then(|v| v.parse().ok()).unwrap_or(150.0_f64).clamp(0.0, 500.0) / 100.0,
            overlap: val("overlap").and_then(|v| v.parse().ok()).unwrap_or(0.0_f64).clamp(-100.0, 100.0) / 100.0,
            hole: if n.tag_name().name() == "doughnutChart" { val("holeSize").and_then(|v| v.parse().ok()).unwrap_or(50.0_f64).clamp(1.0, 90.0) / 100.0 } else { 0.0 },
            turn: val("firstSliceAng").and_then(|v| v.parse().ok()).unwrap_or(0.0),
            axes: n.children().filter(|c| c.tag_name().name() == "axId").filter_map(|a| attr(a, "val")).map(String::from).collect(),
            say: told.map(|d| Say {
                name: on(d, "showCatName"), value: on(d, "showVal"), part: on(d, "showPercent"),
                code: kid(d, "numFmt").filter(|f| !yes(*f, "sourceLinked")).and_then(|f| attr(f, "formatCode")).map(String::from),
                middle: matches!(kid(d, "dLblPos").and_then(|p| attr(p, "val")), Some("ctr" | "inEnd" | "inBase")) || matches!(group, "stacked" | "percentStacked") && form == "bar",
            }),
            size: mark.and_then(|m| num(m, "sz")).map(|s| s / 100.0),
            ink: mark.and_then(|m| p.dye(kid(m, "solidFill")?, None)).map(|d| d.c),
        })
    }
    /// Awal dan akhir tiap titik setelah ditumpuk, menurut deretnya.
    fn piled(&self) -> Vec<Vec<Option<(f64, f64)>>> {
        let n = self.lines.iter().map(|l| l.v.len()).max().unwrap_or(0);
        let sums: Vec<f64> = (0..n).map(|i| self.lines.iter().filter_map(|l| *l.v.get(i)?).map(f64::abs).sum::<f64>()).collect();
        let mut ends = vec![(0.0, 0.0); n];
        self.lines.iter().map(|l| l.v.iter().enumerate().map(|(i, v)| {
            let v = (*v)?;
            if !self.stack {
                return Some((0.0, v));
            }
            let v = if self.full { if sums[i] > 0.0 { v / sums[i] } else { 0.0 } } else { v };
            let end = if v < 0.0 { &mut ends[i].1 } else { &mut ends[i].0 };
            *end += v;
            Some((*end - v, *end))
        }).collect()).collect()
    }
    #[expect(clippy::too_many_arguments)]
    fn draw(&self, out: &mut String, spot: &dyn Fn(f64, f64) -> (f64, f64), slot: &dyn Fn(usize) -> f64, across: &Scale, base: f64, one: f64, side: bool) {
        let piled = self.piled();
        let path = |pts: &[(f64, f64)]| pts.iter().enumerate().map(|(i, (x, y))| format!("{}{x:.2} {y:.2}", if i == 0 { "M" } else { "L" })).collect::<String>();
        for (k, (l, v)) in self.lines.iter().zip(&piled).enumerate() {
            match self.form {
                "bar" => {
                    let (off, wide) = self.bar(k, one, side);
                    for (i, (a, b)) in v.iter().enumerate().filter_map(|(i, v)| v.map(|v| (i, v))) {
                        let from = if self.stack { a } else { base };
                        let (p, q) = (spot(slot(i) + off, from), spot(slot(i) + off + wide, b));
                        let _ = write!(out, r#"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="{}"/>"#, p.0.min(q.0), p.1.min(q.1), (p.0 - q.0).abs(), (p.1 - q.1).abs(), hex(l.tone(i)));
                    }
                }
                "area" => {
                    let top: Vec<(f64, f64)> = v.iter().enumerate().map(|(i, v)| spot(slot(i), v.map_or(base, |v| v.1))).collect();
                    let low = v.iter().enumerate().rev().map(|(i, v)| spot(slot(i), v.map_or(base, |v| if self.stack { v.0 } else { base })));
                    let all: Vec<(f64, f64)> = top.into_iter().chain(low).collect();
                    let _ = write!(out, r#"<path d="{}Z" fill="{}"/>"#, path(&all), hex(l.c));
                }
                _ => {
                    // Titik yang kosong memutus garisnya.
                    let mut parts: Vec<Vec<(f64, f64)>> = vec![Vec::new()];
                    for (i, v) in v.iter().enumerate() {
                        match (v, parts.last_mut()) {
                            (Some(v), Some(p)) => p.push(spot(if self.form == "dots" { across.at(l.at.get(i).copied().unwrap_or(0.0)) } else { slot(i) }, v.1)),
                            _ => parts.push(Vec::new()),
                        }
                    }
                    for p in parts.iter().filter(|p| !p.is_empty()) {
                        if l.drawn && p.len() > 1 {
                            let _ = write!(out, r#"<path d="{}" fill="none" stroke="{}" stroke-width="{:.2}" stroke-linejoin="round" stroke-linecap="round"/>"#, path(p), hex(l.c), l.w);
                        }
                        if l.dots || p.len() == 1 {
                            for (x, y) in p {
                                let _ = write!(out, r#"<circle cx="{x:.2}" cy="{y:.2}" r="{:.2}" fill="{}"/>"#, (l.w * 1.3).max(3.0), hex(l.c));
                            }
                        }
                    }
                }
            }
        }
    }
    /// Letak dan lebar batang deret ke-k di dalam satu kategori.
    fn bar(&self, k: usize, one: f64, side: bool) -> (f64, f64) {
        let n = if self.stack { 1 } else { self.lines.len() } as f64;
        let k = if self.stack { 0 } else if side { self.lines.len() - 1 - k } else { k } as f64;
        let wide = one / (n - (n - 1.0) * self.overlap + self.gap);
        let all = wide * (n - (n - 1.0) * self.overlap);
        (-all / 2.0 + k * wide * (1.0 - self.overlap), wide)
    }
    /// Angka yang ditulis: kategorinya, geserannya, nilainya, tulisannya, letak mendatarnya, di tengah batang atau tidak, awalnya, dan warnanya.
    #[expect(clippy::type_complexity)]
    fn says(&self, s: &Scale) -> Vec<(Option<usize>, f64, f64, String, f64, bool, f64, Option<Rgb>)> {
        let Some(say) = &self.say else { return Vec::new() };
        if self.form == "dots" || self.form == "area" {
            return Vec::new();
        }
        let n = self.lines.iter().map(|l| l.v.len()).max().unwrap_or(1).max(1) as f64;
        self.lines.iter().zip(self.piled()).enumerate().flat_map(|(k, (l, v))| {
            let off = if self.form == "bar" { let (o, w) = self.bar(k, 1.0 / n, self.side); o + w / 2.0 } else { 0.0 };
            let middle = say.middle && self.form == "bar";
            v.into_iter().enumerate().filter_map(|(i, v)| v.map(|v| (i, v))).filter_map(|(i, (a, b))| {
                let mut t: Vec<String> = Vec::new();
                if say.name {
                    t.extend(l.cats.get(i).cloned());
                }
                if say.value {
                    t.push(number(say.code.as_deref().unwrap_or(&l.code), l.v[i]?));
                }
                Some((Some(i), off, b, t.join(" "), 0.0, middle, if self.stack { a } else { s.base() }, self.ink))
            }).collect::<Vec<_>>()
        }).collect()
    }
}

/// Batas sebuah sumbu angka.
struct Scale {
    lo: f64,
    hi: f64,
    step: f64,
    code: String,
    zero: bool,
    /// Angkanya berjalan terbalik.
    back: bool,
}
impl Default for Scale {
    fn default() -> Scale {
        Scale { lo: f64::MAX, hi: f64::MIN, step: 1.0, code: String::new(), zero: false, back: false }
    }
}
impl Scale {
    fn add(&mut self, v: f64) {
        (self.lo, self.hi) = (self.lo.min(v), self.hi.max(v));
    }
    fn take(&mut self, g: &Group) {
        for (a, b) in g.piled().into_iter().flatten().flatten() {
            self.add(b);
            if g.stack {
                self.add(a);
            }
        }
        self.zero |= matches!(g.form, "bar" | "area");
        if self.code.is_empty() {
            self.code = if g.full { "0%".into() } else { g.lines.first().map_or_else(String::new, |l| l.code.clone()) };
        }
    }
    /// Batas dan jaraknya dibuat bulat, seperti di PowerPoint.
    fn settle(&mut self, n: Option<N>, most: f64) {
        let set = |k: &str| n.and_then(|n| num(at(n, k)?, "val"));
        if let Some(c) = n.and_then(|n| kid(n, "numFmt")).filter(|f| !yes(*f, "sourceLinked") || self.code.is_empty()).and_then(|f| attr(f, "formatCode")) {
            self.code = c.into();
        }
        if self.lo > self.hi {
            (self.lo, self.hi) = (0.0, 1.0);
        }
        if self.zero || self.lo > 0.0 && self.lo < self.hi * 0.83 || self.hi < 0.0 && self.hi > self.lo * 0.83 {
            (self.lo, self.hi) = (self.lo.min(0.0), self.hi.max(0.0));
        }
        if self.hi - self.lo < 1e-12 {
            self.hi = self.lo + if self.lo == 0.0 { 1.0 } else { self.lo.abs() };
        }
        let whole = self.code.contains('%') && (self.hi - 1.0).abs() < 1e-9 && self.lo == 0.0;
        let (lo, hi) = (set("scaling/min").unwrap_or(self.lo), set("scaling/max").unwrap_or(self.hi));
        let raw = ((hi - lo) / most).max(1e-12);
        let ten = 10f64.powf(raw.log10().floor());
        self.step = set("majorUnit").filter(|s| *s > 0.0 && (hi - lo) / s < 60.0).unwrap_or_else(|| [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * ten).find(|s| *s >= raw * 0.999).unwrap_or(raw));
        self.lo = set("scaling/min").unwrap_or_else(|| (self.lo / self.step).floor() * self.step);
        self.hi = set("scaling/max").unwrap_or_else(|| {
            let top = (self.hi / self.step).ceil() * self.step;
            // Batang tertinggi tidak menyentuh tepi atasnya.
            if !whole && self.hi > 0.0 && top - self.hi < self.step * 0.25 { top + self.step } else { top }
        });
        if self.hi <= self.lo {
            self.hi = self.lo + self.step;
        }
        self.back = n.and_then(|n| attr(at(n, "scaling/orientation")?, "val")) == Some("maxMin");
    }
    fn at(&self, v: f64) -> f64 {
        let k = ((v - self.lo) / (self.hi - self.lo)).clamp(0.0, 1.0);
        if self.back { 1.0 - k } else { k }
    }
    /// Tempat batangnya mulai.
    fn base(&self) -> f64 {
        0f64.clamp(self.lo, self.hi)
    }
    fn marks(&self) -> Vec<(f64, String)> {
        let n = ((self.hi - self.lo) / self.step + 1e-6).floor().clamp(0.0, 60.0) as usize;
        (0..=n).map(|i| self.lo + i as f64 * self.step).map(|v| (v, number(&self.code, if v.abs() < self.step * 1e-6 { 0.0 } else { v }))).collect()
    }
}

/// Angka menurut format Excel. Yang rumit ditulis sederhana.
fn number(code: &str, v: f64) -> String {
    let parts: Vec<&str> = code.split(';').collect();
    let (code, v) = match parts.as_slice() {
        [_, low, ..] if v < 0.0 => (*low, -v),
        [_, _, zero, ..] if v == 0.0 => (*zero, v),
        [one, ..] => (*one, v),
        [] => ("", v),
    };
    let lower = code.to_lowercase();
    if code.trim().is_empty() || lower.contains("general") {
        let t = format!("{:.10}", (v * 1e6).round() / 1e6);
        return t.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    if !code.contains(['0', '#']) && lower.contains(['y', 'd', 'm']) {
        return date(&lower, v);
    }
    // Tulisan di depan dan belakang angkanya, tanpa tanda kutip dan petunjuk jaraknya.
    let (mut front, mut back, mut digits) = (String::new(), String::new(), String::new());
    let mut all = code.chars();
    while let Some(c) = all.next() {
        let text = if digits.is_empty() { &mut front } else { &mut back };
        match c {
            '"' => text.extend(all.by_ref().take_while(|c| *c != '"')),
            '\\' => text.extend(all.next()),
            '_' | '*' => _ = all.next(),
            '[' => {
                // [$Rp-421] menyebut mata uangnya, dan [Red] warnanya.
                let inside: String = all.by_ref().take_while(|c| *c != ']').collect();
                if let Some(s) = inside.strip_prefix('$') {
                    text.push_str(s.split('-').next().unwrap_or_default());
                }
            }
            '0' | '#' | '?' | ',' | '.' => digits.push(c),
            _ => text.push(c),
        }
    }
    let mut v = v;
    if code.contains('%') {
        v *= 100.0;
    }
    let bare = digits.trim_end_matches(',');
    v /= 1000f64.powi((digits.len() - bare.len()) as i32);
    let (whole, part) = bare.split_once('.').unwrap_or((bare, ""));
    let (most, least) = (part.len().min(10), part.chars().filter(|c| *c == '0').count());
    let mut t = format!("{:.*}", most, v.abs());
    while most > least && t.contains('.') && (t.ends_with('0') || t.ends_with('.')) && t.split_once('.').is_some_and(|p| p.1.len() > least) {
        t.pop();
    }
    let t = t.trim_end_matches('.').to_string();
    let (a, b) = t.split_once('.').map_or((t.as_str(), None), |(a, b)| (a, Some(b)));
    let a = if whole.contains(',') { a.as_bytes().rchunks(3).rev().map(|c| std::str::from_utf8(c).unwrap_or_default()).collect::<Vec<_>>().join(",") } else { a.to_string() };
    let sign = if v < 0.0 && (a != "0" || b.is_some()) { "-" } else { "" };
    format!("{sign}{front}{a}{}{back}", b.map_or(String::new(), |b| format!(".{b}")))
}
/// Tanggal dari nomor harinya di Excel.
fn date(code: &str, v: f64) -> String {
    // Hari ke-1 adalah 1 Januari 1900, dan Excel menganggap 29 Februari 1900 ada.
    let z = v.floor() as i64 - 25_569 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + (m <= 2) as i64;
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let month = MONTHS[(m - 1).clamp(0, 11) as usize];
    match (code.contains('y'), code.contains("mmm"), code.contains('d')) {
        (true, true, false) => format!("{month} {}", if code.contains("yyyy") { y } else { y % 100 }),
        (true, false, false) if !code.contains('m') => y.to_string(),
        (false, true, false) => month.into(),
        (false, _, _) if code.contains('d') => format!("{d} {month}"),
        _ => format!("{d} {month} {y}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_on_a_chart_follow_their_excel_format() {
        let all = [("General", 12.5, "12.5"), ("#,##0", 1234567.0, "1,234,567"), ("0.0%", 0.1234, "12.3%"), ("\"Rp\"#,##0", 25000.0, "Rp25,000"), ("[$$-409]#,##0.00", 5.0, "$5.00"), ("0.##", 3.5, "3.5"), ("0.##", 3.0, "3"),
            ("#,##0;(#,##0)", -1200.0, "(1,200)"), ("#,##0,\"K\"", 45000.0, "45K"), ("0", -0.2, "0"), ("mmm-yy", 45658.0, "Jan 25"), ("yyyy", 45658.0, "2025"), ("d/m/yyyy", 45658.0, "1 Jan 2025")];
        for (code, v, say) in all {
            assert_eq!(number(code, v), say, "{code}");
        }
    }
    #[test]
    fn an_axis_ends_on_round_numbers() {
        let of = |lo: f64, hi: f64, zero: bool| {
            let mut s = Scale { lo, hi, zero, code: "0".into(), ..Scale::default() };
            s.settle(None, 6.0);
            (s.lo, s.hi, s.step)
        };
        assert_eq!(of(3.0, 47.0, true), (0.0, 50.0, 10.0));
        assert_eq!(of(-12.0, 30.0, true), (-20.0, 40.0, 10.0));
        assert_eq!(of(980.0, 1000.0, false), (980.0, 1005.0, 5.0));
        assert_eq!(of(5.0, 5.0, true), (0.0, 6.0, 1.0));
    }
}
