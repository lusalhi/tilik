//! Presentasi jadi berkas PowerPoint: tulisan, bentuk, tabel, dan grafiknya tetap bisa diubah, dan jenis slidenya
//! ikut jadi tata letak.
use super::draw::{Move, Room, Step, meet, room, steps};
use super::faces::{CARRIED, eot};
use super::{Added, Ask, At, Bit, Cell, Edge, H, Ink, Item, Look, Op, Page, Paint, Par, Photo, Photos, Table, Text, W, Word, graph};
use crate::types::{Fail, Res};
use std::collections::HashMap;
use std::fmt::Write;
use std::io::{Cursor, Write as _};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const SPACES: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// Naiknya huruf badan dari garisnya, dan tinggi sebarisnya, sebagai bagian dari ukurannya.
const RISE: f64 = 1.0;
const TALL: f64 = 1.303;

pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            // XML tidak menerima huruf kendali.
            c if (c as u32) < 32 && !matches!(c, '\n' | '\t') || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}
fn emu(v: f64) -> i64 {
    (v * 12700.0).round() as i64
}
/// Ukuran tidak boleh negatif.
fn size(v: f64) -> i64 {
    emu(v.max(0.0))
}

/// Warna yang sama dengan warna templatenya ditulis sebagai warna template, supaya ikut berganti kalau warnanya diganti.
#[derive(Default)]
pub struct Dyes(HashMap<[u8; 3], String>);
impl Dyes {
    fn new(l: &Look) -> Dyes {
        let mut all = HashMap::new();
        let mut put = |c: Ink, k: String| _ = all.entry([c.0[0], c.0[1], c.0[2]]).or_insert(k);
        put(l.ink, "tx1".into());
        for (i, c) in l.accents.iter().take(6).enumerate() {
            put(*c, format!("accent{}", i + 1));
        }
        put(l.soft, "bg2".into());
        // Tulisan putih di atas warna utama tetap putih walau warna halamannya diganti.
        all.remove(&[l.bg.0[0], l.bg.0[1], l.bg.0[2]]);
        Dyes(all)
    }
    fn color(&self, c: Ink) -> String {
        let alpha = if c.0[3] < 255 { format!(r#"<a:alpha val="{:.0}"/>"#, c.alpha() * 100_000.0) } else { String::new() };
        match self.0.get(&[c.0[0], c.0[1], c.0[2]]) {
            Some(k) => format!(r#"<a:schemeClr val="{k}">{alpha}</a:schemeClr>"#),
            None => format!(r#"<a:srgbClr val="{}">{alpha}</a:srgbClr>"#, c.hex()),
        }
    }
    pub fn solid(&self, c: Ink) -> String {
        if c.0[3] == 0 {
            return "<a:noFill/>".into();
        }
        format!("<a:solidFill>{}</a:solidFill>", self.color(c))
    }
    fn paint(&self, p: &Paint, dim: f64) -> String {
        match p.b {
            Some(b) => format!(r#"<a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0">{}</a:gs><a:gs pos="100000">{}</a:gs></a:gsLst><a:lin ang="2700000" scaled="0"/></a:gradFill>"#, self.color(p.a.dim(dim)), self.color(b.dim(dim))),
            None => self.solid(p.a.dim(dim)),
        }
    }
}

/// Sambungan sebuah bagian ke bagian lain.
#[derive(Default)]
struct Links(Vec<(String, String)>);
impl Links {
    fn to(&mut self, kind: &str, target: impl Into<String>) -> String {
        let one = (kind.to_string(), target.into());
        let i = self.0.iter().position(|l| *l == one).unwrap_or_else(|| {
            self.0.push(one);
            self.0.len() - 1
        });
        format!("rId{}", i + 1)
    }
    fn xml(&self) -> String {
        let mut x = format!(r#"{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#);
        for (i, (k, t)) in self.0.iter().enumerate() {
            let k = if k.starts_with("http") { k.clone() } else { format!("{REL}/{k}") };
            let _ = write!(x, r#"<Relationship Id="rId{}" Type="{k}" Target="{t}"/>"#, i + 1);
        }
        x + "</Relationships>"
    }
}

/// Seluruh berkasnya.
struct Book<'a> {
    zip: ZipWriter<Cursor<Vec<u8>>>,
    /// Bagian dan jenisnya, untuk daftar isi.
    parts: Vec<(String, &'static str)>,
    photos: &'a Photos,
    /// Nama berkas tiap gambar yang sudah ditulis.
    media: HashMap<i64, String>,
    dyes: Dyes,
    charts: usize,
    bg: Ink,
}
fn broken(e: impl std::fmt::Display) -> Fail {
    Fail::with("The PowerPoint file could not be made.", e)
}
impl Book<'_> {
    fn put(&mut self, path: &str, data: &[u8]) -> Res<()> {
        // Gambar sudah dimampatkan, jadi tidak perlu dimampatkan lagi.
        let way = if path.starts_with("ppt/media/") || path.ends_with(".xlsx") { CompressionMethod::Stored } else { CompressionMethod::Deflated };
        self.zip.start_file(path, SimpleFileOptions::default().compression_method(way)).map_err(broken)?;
        self.zip.write_all(data).map_err(broken)
    }
    fn part(&mut self, path: &str, kind: &'static str, data: &str) -> Res<()> {
        self.parts.push((path.into(), kind));
        self.put(path, data.as_bytes())
    }
    /// Bagian beserta sambungannya.
    fn linked(&mut self, path: &str, kind: &'static str, data: &str, links: &Links) -> Res<()> {
        self.part(path, kind, data)?;
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        self.put(&format!("{dir}/_rels/{name}.rels"), links.xml().as_bytes())
    }
    /// Latar yang sama dengan warna halaman templatenya ikut berganti kalau warna itu diganti.
    fn back(&self, p: &Paint) -> String {
        if p.b.is_none() && p.a == self.bg { r#"<a:solidFill><a:schemeClr val="bg1"/></a:solidFill>"#.into() } else { self.dyes.paint(p, 1.0) }
    }
    fn photo(&mut self, id: i64) -> Res<Option<(String, std::sync::Arc<Photo>)>> {
        let Some(p) = self.photos.get(id).cloned() else { return Ok(None) };
        if let Some(n) = self.media.get(&id) {
            return Ok(Some((n.clone(), p)));
        }
        let name = format!("image{}.{}", self.media.len() + 1, if p.jpeg { "jpeg" } else { "png" });
        self.put(&format!("ppt/media/{name}"), &p.data)?;
        self.media.insert(id, name.clone());
        Ok(Some((name, p)))
    }
}

/// Di mana sebuah halaman dipakai. Yang kosong hanya ada di jenis slide.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Master,
    Kind,
    Slide,
}

/// Isi satu halaman yang sedang ditulis.
struct Canvas<'a, 'b> {
    book: &'a mut Book<'b>,
    links: Links,
    place: Place,
    next: u32,
    x: String,
}

/// Bentuk bebas, dengan letaknya di slide.
fn free(all: &[Step], r: Room) -> String {
    let (w, h) = (size(r.2 - r.0), size(r.3 - r.1));
    let at = |x: f64, y: f64| format!(r#"<a:pt x="{}" y="{}"/>"#, emu(x - r.0), emu(y - r.1));
    let mut s = format!(r#"<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/><a:pathLst><a:path w="{w}" h="{h}">"#);
    for step in all {
        s += &match *step {
            Step::Move(x, y) => format!("<a:moveTo>{}</a:moveTo>", at(x, y)),
            Step::Line(x, y) => format!("<a:lnTo>{}</a:lnTo>", at(x, y)),
            Step::Curve(a, b, c, d, x, y) => format!("<a:cubicBezTo>{}{}{}</a:cubicBezTo>", at(a, b), at(c, d), at(x, y)),
            Step::Close => "<a:close/>".into(),
        };
    }
    s + "</a:path></a:pathLst></a:custGeom>"
}
/// Bentuk sebuah kotak, gambar, atau hiasan. Yang ada di PowerPoint memakai bentuk PowerPoint, supaya sudutnya bisa diatur lagi.
fn shape(e: &Edge, w: f64, h: f64) -> String {
    let ready = |name: &str, bend: Option<f64>| {
        let bend = bend.map_or(String::new(), |b| format!(r#"<a:gd name="adj" fmla="val {:.0}"/>"#, b * 100_000.0));
        format!(r#"<a:prstGeom prst="{name}"><a:avLst>{bend}</a:avLst></a:prstGeom>"#)
    };
    let own = |d: String| free(&steps(&d), (0.0, 0.0, w, h));
    match e.form.as_str() {
        "circle" => ready("ellipse", None),
        "pill" | "line" => ready("roundRect", Some(0.5)),
        "half" => own(format!("M0 {h}A{0} {h} 0 0 1 {0} 0A{0} {h} 0 0 1 {w} {h}Z", w / 2.0)),
        "quarter" => own(format!("M{w} 0V{h}H0A{w} {h} 0 0 1 {w} 0Z")),
        "leaf" => own(format!("M0 0A{w} {h} 0 0 1 {w} {h}A{w} {h} 0 0 1 0 0Z")),
        _ if e.r > 0.0 => ready("roundRect", Some((e.r / w.min(h).max(0.01)).min(0.5))),
        _ => ready("rect", None),
    }
}
fn frame(tag: &str, turn: f64, (x, y, w, h): (f64, f64, f64, f64)) -> String {
    let turn = if turn.abs() < 0.01 { String::new() } else { format!(r#" rot="{:.0}""#, turn.rem_euclid(360.0) * 60_000.0) };
    format!(r#"<{tag}{turn}><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></{tag}>"#, emu(x), emu(y), size(w), size(h))
}
const SHADE: &str = r#"<a:effectLst><a:outerShdw blurRad="431800" dist="177800" dir="5400000" algn="t" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="28000"/></a:srgbClr></a:outerShdw></a:effectLst>"#;

impl Canvas<'_, '_> {
    /// Nomor, nama, dan keterangan sebuah isi.
    fn name(&mut self, name: &str, alt: &str) -> String {
        self.next += 1;
        let alt = if alt.is_empty() { String::new() } else { format!(r#" descr="{}""#, esc(alt)) };
        format!(r#"<p:cNvPr id="{}" name="{} {0}"{alt}/>"#, self.next, esc(name))
    }
    fn item(&mut self, i: &Item) -> Res<()> {
        match i {
            Item::Text { at, text } => self.text(at, text),
            Item::Shape { at, edge, paint } => {
                let (id, fill) = (self.name(if at.name.is_empty() { "Shape" } else { &at.name }, &at.alt), self.book.dyes.paint(paint, at.dim.unwrap_or(1.0)));
                let _ = write!(self.x, r#"<p:sp><p:nvSpPr>{id}<p:cNvSpPr/><p:nvPr{}/></p:nvSpPr><p:spPr>{}{}{fill}<a:ln><a:noFill/></a:ln>{}</p:spPr><p:txBody><a:bodyPr rtlCol="0" anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:endParaRPr/></a:p></p:txBody></p:sp>"#,
                    if self.place == Place::Slide { "" } else { r#" userDrawn="1""# }, frame("a:xfrm", 0.0, (at.x, at.y, at.w, at.h)), shape(edge, at.w, at.h), if edge.shadow { SHADE } else { "" });
            }
            Item::Pic { at, edge, id } => {
                let Some((file, p)) = self.book.photo(*id)? else { return Ok(()) };
                let (nv, link) = (self.name("Picture", &at.alt), self.links.to("image", format!("../media/{file}")));
                // Gambarnya memenuhi kotaknya, dan yang lebih dipotong rata dari kedua sisi.
                let k = (at.w / p.w.max(1.0)).max(at.h / p.h.max(1.0));
                let cut = |shown: f64, all: f64| ((1.0 - shown / (all * k)) / 2.0 * 100_000.0).round().max(0.0);
                let (l, t) = (cut(at.w, p.w), cut(at.h, p.h));
                let dim = at.dim.map_or(String::new(), |d| format!(r#"<a:alphaModFix amt="{:.0}"/>"#, d * 100_000.0));
                let _ = write!(self.x, r#"<p:pic><p:nvPicPr>{nv}<p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr{}/></p:nvPicPr><p:blipFill><a:blip r:embed="{link}">{dim}</a:blip><a:srcRect l="{l}" t="{t}" r="{l}" b="{t}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{}{}{}</p:spPr></p:pic>"#,
                    if self.place == Place::Slide { "" } else { r#" userDrawn="1""# }, frame("a:xfrm", 0.0, (at.x, at.y, at.w, at.h)), shape(edge, at.w, at.h), if edge.shadow { SHADE } else { "" });
            }
            Item::Table { at, table } => self.table(at, table),
            Item::Chart { at, graph } => self.chart(at, graph)?,
            Item::Draw { at, ops } => self.draw(at, ops),
            Item::Hole { at, want, spot } => {
                let (kind, say) = match want.as_str() {
                    "table" => ("tbl", "Table"),
                    "picture" => ("pic", "Picture"),
                    _ => ("chart", "Chart"),
                };
                let id = self.name(&format!("{say} Placeholder"), "");
                let _ = write!(self.x, r#"<p:sp><p:nvSpPr>{id}<p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="{kind}" sz="quarter" idx="{spot}"/></p:nvPr></p:nvSpPr><p:spPr>{}</p:spPr><p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr marL="0" indent="0"><a:buNone/><a:defRPr sz="1600"/></a:lvl1pPr></a:lstStyle><a:p><a:endParaRPr/></a:p></p:txBody></p:sp>"#, frame("a:xfrm", 0.0, (at.x, at.y, at.w, at.h)));
            }
        }
        Ok(())
    }
    /// Cara menulis hurufnya. Dipakai untuk tulisannya sendiri dan untuk contoh di jenis slide.
    fn letters(&self, tag: &str, t: &Text, r: &Bit, dim: f64) -> String {
        let under = if r.u { r#" u="sng""# } else { "" };
        format!(r#"<{tag} sz="{:.0}" b="{}" i="{}"{under} dirty="0">{}<a:latin typeface="{}"/></{tag}>"#, (t.size * 100.0).round().clamp(100.0, 400_000.0), r.b as u8, r.i as u8, self.book.dyes.solid(r.c.dim(dim)), if t.head { "+mj-lt" } else { "+mn-lt" })
    }
    fn text(&mut self, at: &At, t: &Text) {
        let dim = at.dim.unwrap_or(1.0);
        let spot = t.spot.filter(|_| self.place != Place::Master);
        let id = self.name(match spot {
            Some(0) => "Title",
            Some(_) => "Text Placeholder",
            None => "Text",
        }, "");
        let (locks, hold) = match spot {
            Some(0) => (r#"<p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr>"#, r#"<p:nvPr><p:ph type="title"/></p:nvPr>"#.to_string()),
            Some(n) => (r#"<p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr>"#, format!(r#"<p:nvPr><p:ph type="body" sz="quarter" idx="{n}"/></p:nvPr>"#)),
            None => (r#"<p:cNvSpPr txBox="1"/>"#, if self.place == Place::Slide { "<p:nvPr/>" } else { r#"<p:nvPr userDrawn="1"/>"# }.to_string()),
        };
        let bare = Bit { b: t.bold, c: t.c, ..Bit::default() };
        let same: Vec<Par> = if t.pars.is_empty() { t.s.split('\n').map(|l| Par { runs: vec![Bit { s: l.into(), ..bare.clone() }], ..Par::default() }).collect() } else { Vec::new() };
        let pars = if t.pars.is_empty() { &same } else { &t.pars };
        let para = |tag: &str, p: &Par, more: &str| {
            let side = ["l", "ctr", "r"][t.a.min(2) as usize];
            let sign = match (p.li.as_str(), p.lv % 3) {
                ("dot", _) => r#"<a:buFont typeface="Arial"/><a:buChar char="&#8226;"/>"#,
                ("num", 0) => r#"<a:buFont typeface="+mj-lt"/><a:buAutoNum type="arabicPeriod"/>"#,
                ("num", 1) => r#"<a:buFont typeface="+mj-lt"/><a:buAutoNum type="alphaLcPeriod"/>"#,
                ("num", _) => r#"<a:buFont typeface="+mj-lt"/><a:buAutoNum type="romanLcPeriod"/>"#,
                _ => "<a:buNone/>",
            };
            let (lv, step) = if p.li.is_empty() { (0, 0) } else { (p.lv.min(8) as i64, emu(t.step)) };
            // Tingkatnya hanya untuk isi tulisannya. Contoh gaya di jenis slide sudah bernama menurut tingkatnya.
            let level = if lv > 0 && tag == "a:pPr" { format!(r#" lvl="{lv}""#) } else { String::new() };
            format!(r#"<{tag} marL="{}" indent="{}"{level} algn="{side}"><a:lnSpc><a:spcPct val="{:.0}"/></a:lnSpc><a:spcBef><a:spcPts val="0"/></a:spcBef>{sign}{more}</{tag}>"#, step * (lv + 1), -step, t.line * 100_000.0)
        };
        // Contoh di jenis slide menentukan gaya tulisan yang nanti diketik di tempat itu.
        let style = if spot.is_some() && self.place == Place::Kind { para("a:lvl1pPr", &pars[0], &self.letters("a:defRPr", t, &bare, dim)) } else { String::new() };
        let _ = write!(self.x, r#"<p:sp><p:nvSpPr>{id}{locks}{hold}</p:nvSpPr><p:spPr>{}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="square" lIns="0" tIns="0" rIns="0" bIns="0" rtlCol="0" anchor="t">{}</a:bodyPr><a:lstStyle>{style}</a:lstStyle>"#,
            frame("a:xfrm", 0.0, (at.x, at.y, at.w, at.h)), if t.fit { "<a:normAutofit/>" } else { "<a:spAutoFit/>" });
        for p in pars {
            let _ = write!(self.x, "<a:p>{}", para("a:pPr", p, ""));
            let mut any = false;
            for r in p.runs.iter().filter(|r| !r.s.is_empty()) {
                any = true;
                let _ = write!(self.x, "<a:r>{}<a:t>{}</a:t></a:r>", self.letters("a:rPr", t, r, dim), esc(&r.s));
            }
            if !any {
                self.x += &self.letters("a:endParaRPr", t, &bare, dim);
            }
            self.x += "</a:p>";
        }
        self.x += "</p:txBody></p:sp>";
    }
    fn table(&mut self, at: &At, t: &Table) {
        let dim = at.dim.unwrap_or(1.0);
        let id = self.name("Table", &at.alt);
        let tall = t.top + t.line * t.rows.len() as f64;
        let mut x = format!(r#"<p:graphicFrame><p:nvGraphicFramePr>{id}<p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>{}<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr firstRow="1"{}/><a:tblGrid>"#,
            frame("p:xfrm", 0.0, (at.x, at.y, at.w, tall)), if t.total { r#" lastRow="1""# } else { "" });
        for w in &t.cols {
            let _ = write!(x, r#"<a:gridCol w="{}"/>"#, size(*w));
        }
        x += "</a:tblGrid>";
        let n = t.cols.len();
        let d = &self.book.dyes;
        let mut line = |cells: &[Cell], h: f64, below: Option<(Ink, f64)>, group: bool| {
            let _ = write!(x, r#"<a:tr h="{}">"#, size(h));
            for (k, c) in cells.iter().take(n).enumerate() {
                let pad = t.pads.get(k).copied().unwrap_or((8.0, 8.0));
                let rule = |tag: &str, r: Option<(Ink, f64)>| match r {
                    Some((c, w)) => format!(r#"<a:{tag} w="{}">{}</a:{tag}>"#, size(w), d.solid(c.dim(dim))),
                    None => format!(r#"<a:{tag} w="0"><a:noFill/></a:{tag}>"#),
                };
                let side = if t.right.get(k) == Some(&true) && !group { "r" } else { "l" };
                let word = |tag: &str| format!(r#"<{tag} sz="{:.0}" b="{}" dirty="0">{}<a:latin typeface="+mn-lt"/></{tag}>"#, t.size * 100.0, c.bold as u8, d.solid(c.c.dim(dim)));
                let said = if c.s.is_empty() { word("a:endParaRPr") } else { format!("<a:r>{}<a:t>{}</a:t></a:r>", word("a:rPr"), esc(&c.s)) };
                let _ = write!(x, r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr algn="{side}"/>{said}</a:p></a:txBody><a:tcPr marL="{}" marR="{}" marT="0" marB="0" anchor="ctr">{}{}{}{}{}</a:tcPr></a:tc>"#,
                    size(pad.0), size(pad.1), rule("lnL", None), rule("lnR", None), rule("lnT", None), rule("lnB", below), c.bg.map_or("<a:noFill/>".into(), |b| d.solid(b.dim(dim))));
            }
            x += "</a:tr>";
        };
        for (l, r) in t.head.iter().enumerate() {
            let group = l + 1 < t.head.len();
            line(r, if group { t.level } else { t.top - t.level * l as f64 }, (!group).then_some((t.ink, 2.0)), group);
        }
        for (i, r) in t.rows.iter().enumerate() {
            let left = t.rows.len() - i;
            line(r, t.line, match (t.total, left) {
                (true, 1) => None,
                (true, 2) => Some((t.edge, 1.0)),
                _ => Some((t.thin, 1.0)),
            }, false);
        }
        x += "</a:tbl></a:graphicData></a:graphic></p:graphicFrame>";
        self.x += &x;
    }
    fn chart(&mut self, at: &At, g: &super::Graph) -> Res<()> {
        self.book.charts += 1;
        let n = self.book.charts;
        self.book.put(&format!("ppt/embeddings/Microsoft_Excel_Sheet{n}.xlsx"), &graph::sheet(g)?)?;
        let mut links = Links::default();
        links.to("package", format!("../embeddings/Microsoft_Excel_Sheet{n}.xlsx"));
        let x = graph::chart(g, &self.book.dyes, at.dim.unwrap_or(1.0));
        self.book.linked(&format!("ppt/charts/chart{n}.xml"), "application/vnd.openxmlformats-officedocument.drawingml.chart+xml", &x, &links)?;
        let (id, link) = (self.name("Chart", &at.alt), self.links.to("chart", format!("../charts/chart{n}.xml")));
        let _ = write!(self.x, r#"<p:graphicFrame><p:nvGraphicFramePr>{id}<p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>{}<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="{link}"/></a:graphicData></a:graphic></p:graphicFrame>"#, frame("p:xfrm", 0.0, (at.x, at.y, at.w, at.h)));
        Ok(())
    }
    /// Coretan jadi sekelompok bentuk dan tulisan.
    fn draw(&mut self, at: &At, ops: &[Op]) {
        let mut inside = String::new();
        let mut stack = vec![(Move::NONE.then(at.x, at.y, 0.0, 1.0), (0.0, 0.0, W, H), at.dim.unwrap_or(1.0))];
        for op in ops {
            let (m, seen, dim) = stack[stack.len() - 1];
            // Yang sebagian besar berada di luar batasnya tidak ikut. Batas itu hanya memotong daftar yang tergulung.
            let kept = |r: Room| {
                let i = meet(r, seen);
                let part = |a: f64, b: f64, c: f64, d: f64| if d - c < 0.01 { b >= a } else { (b - a) / (d - c) >= 0.5 };
                part(i.0, i.2, r.0, r.2) && part(i.1, i.3, r.1, r.3)
            };
            match op {
                Op::Fill { d, c } => {
                    let all = m.path(d);
                    let Some(r) = room(&all).filter(|r| kept(*r)) else { continue };
                    let id = self.name("Shape", "");
                    let _ = write!(inside, r#"<p:sp><p:nvSpPr>{id}<p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}{}{}<a:ln><a:noFill/></a:ln></p:spPr></p:sp>"#, frame("a:xfrm", 0.0, (r.0, r.1, r.2 - r.0, r.3 - r.1)), square(&all).unwrap_or_else(|| free(&all, r)), self.book.dyes.solid(c.dim(dim)));
                }
                Op::Stroke { d, c, w, dash, round } => {
                    let all = m.path(d);
                    let Some(r) = room(&all).filter(|r| kept(*r)) else { continue };
                    let id = self.name("Line", "");
                    let dash = match dash.first() {
                        None => "",
                        Some(v) if *v < 5.0 => r#"<a:prstDash val="sysDot"/>"#,
                        _ => r#"<a:prstDash val="dash"/>"#,
                    };
                    let (cap, join) = if *round { ("rnd", "<a:round/>") } else { ("flat", r#"<a:miter lim="800000"/>"#) };
                    let _ = write!(inside, r#"<p:sp><p:nvSpPr>{id}<p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}{}<a:noFill/><a:ln w="{}" cap="{cap}">{}{dash}{join}</a:ln></p:spPr></p:sp>"#, frame("a:xfrm", 0.0, (r.0, r.1, r.2 - r.0, r.3 - r.1)), free(&all, r), size(w * m.by), self.book.dyes.solid(c.dim(dim)));
                }
                Op::Text(t) => {
                    let at = m.at(t.x, t.y);
                    if at.1 < seen.1 || at.1 > seen.3 {
                        continue;
                    }
                    self.word(&mut inside, t, m, dim);
                }
                Op::Turn { x, y, a } => stack.push((m.then(*x, *y, *a, 1.0), seen, dim)),
                Op::Grow { x, y, by } => stack.push((m.then(*x, *y, 0.0, *by), seen, dim)),
                Op::Clip { x, y, w, h } => {
                    let ((a, b), (c, d)) = (m.at(*x, *y), m.at(x + w, y + h));
                    stack.push((m, meet(seen, (a.min(c) - 0.5, b.min(d) - 0.5, a.max(c) + 0.5, b.max(d) + 0.5)), dim));
                }
                Op::Dim { by } => stack.push((m, seen, dim * by)),
                Op::Cut { .. } | Op::Lift => stack.push((m, seen, dim)),
                Op::Back if stack.len() > 1 => _ = stack.pop(),
                // Gambar dan warna yang menyatu dikirim sebagai isi slide, bukan coretan.
                Op::Back | Op::Blend { .. } | Op::Image { .. } => {}
            }
        }
        if inside.is_empty() {
            return;
        }
        let id = self.name(if at.name.is_empty() { "Drawing" } else { &at.name }, &at.alt);
        let (x, y, w, h) = (emu(at.x), emu(at.y), size(at.w), size(at.h));
        let _ = write!(self.x, r#"<p:grpSp><p:nvGrpSpPr>{id}<p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/><a:chOff x="{x}" y="{y}"/><a:chExt cx="{w}" cy="{h}"/></a:xfrm></p:grpSpPr>{inside}</p:grpSp>"#);
    }
    fn word(&mut self, out: &mut String, t: &Word, m: Move, dim: f64) {
        let id = self.name("Text", "");
        // Kotaknya dilebihkan sedikit ke arah yang kosong, supaya tulisannya tidak bergeser kalau hurufnya berbeda.
        let slack = t.z * 0.6;
        let (x, w) = (t.x - [0.0, slack / 2.0, slack][t.a.min(2) as usize], t.w + slack);
        let h = t.z * TALL;
        let (cx, cy) = m.at(x + w / 2.0, t.y - RISE * t.z + h / 2.0);
        let (w, h) = (w * m.by, h * m.by);
        let gap = if t.gap == 0.0 { String::new() } else { format!(r#" spc="{:.0}""#, t.gap * m.by * 100.0) };
        let slant = if t.i { r#" i="1""# } else { "" };
        let _ = write!(out, r#"<p:sp><p:nvSpPr>{id}<p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0" rtlCol="0" anchor="t"><a:noAutofit/></a:bodyPr><a:lstStyle/><a:p><a:pPr algn="{}"/><a:r><a:rPr sz="{:.0}" b="{}"{gap}{slant} dirty="0">{}<a:latin typeface="+mn-lt"/></a:rPr><a:t>{}</a:t></a:r></a:p></p:txBody></p:sp>"#,
            frame("a:xfrm", m.turn, (cx - w / 2.0, cy - h / 2.0, w, h)), ["l", "ctr", "r"][t.a.min(2) as usize], (t.z * m.by * 100.0).round().max(100.0), (t.b >= 600) as u8, self.book.dyes.solid(t.c.dim(dim)), esc(&t.s));
    }
}
/// Kotak biasa memakai bentuk kotak PowerPoint, supaya mudah diatur lagi.
fn square(all: &[Step]) -> Option<String> {
    let r = room(all)?;
    let corner = |x: f64, y: f64| ((x - r.0).abs() < 0.01 || (x - r.2).abs() < 0.01) && ((y - r.1).abs() < 0.01 || (y - r.3).abs() < 0.01);
    let straight = (5..=6).contains(&all.len()) && all.iter().all(|s| matches!(*s, Step::Close) || matches!(*s, Step::Move(x, y) | Step::Line(x, y) if corner(x, y)));
    straight.then(|| r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#.into())
}

fn page(book: &mut Book, p: &Page, place: Place, back: bool, links: Links) -> Res<(String, Links)> {
    let mut c = Canvas { book, links, place, next: 1, x: String::new() };
    for i in &p.items {
        c.item(i)?;
    }
    let (inside, links) = (c.x, c.links);
    let bg = if back { format!("<p:bg><p:bgPr>{}<a:effectLst/></p:bgPr></p:bg>", book.back(&p.back)) } else { String::new() };
    let name = if p.name.is_empty() { String::new() } else { format!(r#" name="{}""#, esc(&p.name)) };
    Ok((format!(r#"<p:cSld{name}>{bg}<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>{inside}</p:spTree></p:cSld>"#), links))
}

fn theme(l: &Look, name: &str) -> String {
    let c = |i: usize| l.accents.get(i).or(l.accents.first()).copied().unwrap_or(l.ink).hex();
    let one = |tag: &str, hex: String| format!(r#"<a:{tag}><a:srgbClr val="{hex}"/></a:{tag}>"#);
    let mut colors = String::new();
    for (tag, hex) in [("dk1", l.ink.hex()), ("lt1", l.bg.hex()), ("dk2", l.sub.hex()), ("lt2", l.soft.hex())] {
        colors += &one(tag, hex);
    }
    for i in 0..6 {
        colors += &one(&format!("accent{}", i + 1), c(i));
    }
    colors += &(one("hlink", l.link.hex()) + &one("folHlink", l.sub.hex()));
    let font = |tag: &str, f: &str| format!(r#"<a:{tag}><a:latin typeface="{}"/><a:ea typeface=""/><a:cs typeface=""/></a:{tag}>"#, esc(f));
    let fill = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#;
    let line = |w: u32| format!(r#"<a:ln w="{w}" cap="flat" cmpd="sng" algn="ctr">{fill}<a:prstDash val="solid"/><a:miter lim="800000"/></a:ln>"#);
    let none = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    format!(r#"{HEAD}<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="{0}"><a:themeElements><a:clrScheme name="{0}">{colors}</a:clrScheme><a:fontScheme name="{0}">{1}{2}</a:fontScheme><a:fmtScheme name="{0}"><a:fillStyleLst>{fill}{fill}{fill}</a:fillStyleLst><a:lnStyleLst>{3}{4}{5}</a:lnStyleLst><a:effectStyleLst>{none}{none}{none}</a:effectStyleLst><a:bgFillStyleLst>{fill}{fill}{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements><a:objectDefaults/><a:extraClrSchemeLst/></a:theme>"#,
        esc(name), font("majorFont", &l.head), font("minorFont", &l.body), line(6350), line(12700), line(19050))
}
/// Gaya tulisan untuk lima tingkat.
fn levels(size: f64, font: &str, bold: bool) -> String {
    (1..=5).map(|i| format!(r#"<a:lvl{i}pPr marL="{}" indent="0" algn="l" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="0" hangingPunct="1"><a:lnSpc><a:spcPct val="100000"/></a:lnSpc><a:spcBef><a:spcPts val="0"/></a:spcBef><a:buNone/><a:defRPr sz="{:.0}" b="{}" kern="1200"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="{font}"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/></a:defRPr></a:lvl{i}pPr>"#, (i - 1) * 228_600, size * 100.0, bold as u8)).collect()
}
const MAP: &str = r#"bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink""#;
const NOTES_BODY: (f64, f64, f64, f64) = (54.0, 346.5, 432.0, 283.5);
const NOTES_VIEW: (f64, f64, f64, f64) = (27.0, 54.0, 486.0, 273.4);

fn holder(id: u32, name: &str, ph: &str, at: Option<(f64, f64, f64, f64)>, style: &str, text: &str) -> String {
    let at = at.map_or(String::new(), |r| frame("a:xfrm", 0.0, r) + r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#);
    let text: String = text.split('\n').map(|l| if l.is_empty() { r#"<a:p><a:endParaRPr/></a:p>"#.into() } else { format!(r#"<a:p><a:r><a:rPr dirty="0"/><a:t>{}</a:t></a:r></a:p>"#, esc(l)) }).collect();
    format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph {ph}/></p:nvPr></p:nvSpPr><p:spPr>{at}</p:spPr><p:txBody><a:bodyPr lIns="0" tIns="0" rIns="0" bIns="0"><a:normAutofit/></a:bodyPr><a:lstStyle>{style}</a:lstStyle>{text}</p:txBody></p:sp>"#)
}
fn view(id: u32, at: Option<(f64, f64, f64, f64)>) -> String {
    let at = at.map_or(String::new(), |r| frame("a:xfrm", 0.0, r) + r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/><a:ln w="9525"><a:solidFill><a:prstClr val="black"/></a:solidFill></a:ln>"#);
    format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Slide Image"/><p:cNvSpPr><a:spLocks noGrp="1" noRot="1" noChangeAspect="1"/></p:cNvSpPr><p:nvPr><p:ph type="sldImg"/></p:nvPr></p:nvSpPr><p:spPr>{at}</p:spPr></p:sp>"#)
}
const ROOT: &str = r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;

pub fn write(ask: &Ask, photos: &Photos, added: &Added) -> Res<Vec<u8>> {
    // Huruf dari berkas pengguna disebut dengan nama yang dikenal PowerPoint.
    let own = added.get(&ask.look.head);
    let look = &Look { head: own.map_or_else(|| ask.look.head.clone(), |f| f.office.clone()), ..ask.look.clone() };
    let mut book = Book { zip: ZipWriter::new(Cursor::new(Vec::new())), parts: Vec::new(), photos, media: HashMap::new(), dyes: Dyes::new(look), charts: 0, bg: look.bg };
    let b = &mut book;

    // Induk semua slide, dan jenis slidenya.
    let mut links = Links::default();
    let kinds: Vec<String> = (1..=ask.kinds.len()).map(|i| links.to("slideLayout", format!("../slideLayouts/slideLayout{i}.xml"))).collect();
    links.to("theme", "../theme/theme1.xml");
    let (body, links) = page(b, &ask.master, Place::Master, true, links)?;
    // PowerPoint butuh tempat judul dan isi di induknya, sebagai asal gaya semua jenis slide.
    let holds = holder(9001, "Title Placeholder", r#"type="title""#, Some((48.0, 48.0, 864.0, 70.0)), "", "Click to edit the title")
        + &holder(9002, "Text Placeholder", r#"type="body" idx="1""#, Some((48.0, 140.0, 864.0, 340.0)), "", "Click to edit the text");
    let body = body.replacen("</p:spTree>", &(holds + "</p:spTree>"), 1);
    let list: String = kinds.iter().enumerate().map(|(i, r)| format!(r#"<p:sldLayoutId id="{}" r:id="{r}"/>"#, 2_147_483_649u32 + i as u32)).collect();
    b.linked("ppt/slideMasters/slideMaster1.xml", "application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml", &format!(r#"{HEAD}<p:sldMaster {SPACES}>{body}<p:clrMap {MAP}/><p:sldLayoutIdLst>{list}</p:sldLayoutIdLst><p:txStyles><p:titleStyle>{}</p:titleStyle><p:bodyStyle>{}</p:bodyStyle><p:otherStyle>{}</p:otherStyle></p:txStyles></p:sldMaster>"#,
        levels(40.0, "+mj-lt", look.bold), levels(20.0, "+mn-lt", false), levels(18.0, "+mn-lt", false)), &links)?;
    for (i, k) in ask.kinds.iter().enumerate() {
        let mut links = Links::default();
        links.to("slideMaster", "../slideMasters/slideMaster1.xml");
        let (body, links) = page(b, k, Place::Kind, k.back != ask.master.back, links)?;
        b.linked(&format!("ppt/slideLayouts/slideLayout{}.xml", i + 1), "application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml",
            &format!(r#"{HEAD}<p:sldLayout {SPACES}{} preserve="1" userDrawn="1">{body}<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#, if k.bare { r#" showMasterSp="0""# } else { "" }), &links)?;
    }
    b.part("ppt/theme/theme1.xml", "application/vnd.openxmlformats-officedocument.theme+xml", &theme(look, &look.name))?;

    // Slide dan catatannya.
    let noted = ask.slides.iter().any(|s| !s.notes.trim().is_empty());
    for (i, s) in ask.slides.iter().enumerate() {
        let n = i + 1;
        let kind = s.kind.min(ask.kinds.len().saturating_sub(1));
        let mut links = Links::default();
        links.to("slideLayout", format!("../slideLayouts/slideLayout{}.xml", kind + 1));
        if !s.notes.trim().is_empty() {
            links.to("notesSlide", format!("../notesSlides/notesSlide{n}.xml"));
            let mut back = Links::default();
            back.to("notesMaster", "../notesMasters/notesMaster1.xml");
            back.to("slide", format!("../slides/slide{n}.xml"));
            b.linked(&format!("ppt/notesSlides/notesSlide{n}.xml"), "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml",
                &format!(r#"{HEAD}<p:notes {SPACES}><p:cSld><p:spTree>{ROOT}{}{}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"#, view(2, None), holder(3, "Notes", r#"type="body" idx="1""#, None, "", s.notes.trim())), &back)?;
        }
        let own = ask.kinds.get(kind).is_none_or(|k| k.back != s.back);
        let (body, links) = page(b, s, Place::Slide, own, links)?;
        b.linked(&format!("ppt/slides/slide{n}.xml"), "application/vnd.openxmlformats-officedocument.presentationml.slide+xml",
            &format!(r#"{HEAD}<p:sld {SPACES}{}>{body}<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#, if s.bare { r#" showMasterSp="0""# } else { "" }), &links)?;
    }
    if noted {
        let mut links = Links::default();
        links.to("theme", "../theme/theme2.xml");
        b.linked("ppt/notesMasters/notesMaster1.xml", "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml",
            &format!(r#"{HEAD}<p:notesMaster {SPACES}><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>{ROOT}{}{}</p:spTree></p:cSld><p:clrMap {MAP}/><p:notesStyle>{}</p:notesStyle></p:notesMaster>"#, view(2, Some(NOTES_VIEW)), holder(3, "Notes", r#"type="body" sz="quarter" idx="1""#, Some(NOTES_BODY), "", "Notes"), levels(12.0, "+mn-lt", false)), &links)?;
        // Catatan selalu hitam di atas putih, walau slidenya gelap.
        let plain = Look { bg: Ink([255; 4]), ink: Ink([0x17, 0x19, 0x1c, 255]), ..look.clone() };
        b.part("ppt/theme/theme2.xml", "application/vnd.openxmlformats-officedocument.theme+xml", &theme(&plain, "Notes"))?;
    }

    // Berkas utamanya.
    let mut links = Links::default();
    let master = links.to("slideMaster", "slideMasters/slideMaster1.xml");
    let mut list = String::new();
    for i in 1..=ask.slides.len() {
        let _ = write!(list, r#"<p:sldId id="{}" r:id="{}"/>"#, 255 + i, links.to("slide", format!("slides/slide{i}.xml")));
    }
    let notes = if noted { format!(r#"<p:notesMasterIdLst><p:notesMasterId r:id="{}"/></p:notesMasterIdLst>"#, links.to("notesMaster", "notesMasters/notesMaster1.xml")) } else { String::new() };
    links.to("theme", "theme/theme1.xml");
    // Huruf templatenya ikut dibawa, supaya tampil sama di komputer yang tidak punya huruf itu.
    let mut fonts = String::new();
    let mut names = vec![look.head.as_str(), look.body.as_str()];
    names.dedup();
    let mut k = 0;
    for name in names {
        let mut inside = String::new();
        let files: Vec<(bool, &[u8])> = match own.filter(|_| name == look.head) {
            Some(f) => f.sent.then_some((f.bold, f.data.as_slice())).into_iter().collect(),
            None => CARRIED.iter().filter(|f| f.0 == name).map(|f| (f.1, f.2)).collect(),
        };
        for (bold, data) in files {
            let Some(e) = eot(data) else { continue };
            k += 1;
            b.put(&format!("ppt/fonts/font{k}.fntdata"), &e)?;
            let _ = write!(inside, r#"<p:{} r:id="{}"/>"#, if bold { "bold" } else { "regular" }, links.to("font", format!("fonts/font{k}.fntdata")));
        }
        if !inside.is_empty() {
            let _ = write!(fonts, r#"<p:embeddedFont><p:font typeface="{}"/>{inside}</p:embeddedFont>"#, esc(name));
        }
    }
    let fonts = if fonts.is_empty() { fonts } else { format!("<p:embeddedFontLst>{fonts}</p:embeddedFontLst>") };
    for (kind, file, x) in [
        ("presProps", "presProps", format!("<p:presentationPr {SPACES}/>")),
        ("viewProps", "viewProps", format!("<p:viewPr {SPACES}/>")),
        ("tableStyles", "tableStyles", r#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"/>"#.to_string()),
    ] {
        links.to(kind, format!("{file}.xml"));
        let content = match kind {
            "presProps" => "application/vnd.openxmlformats-officedocument.presentationml.presProps+xml",
            "viewProps" => "application/vnd.openxmlformats-officedocument.presentationml.viewProps+xml",
            _ => "application/vnd.openxmlformats-officedocument.presentationml.tableStyles+xml",
        };
        b.part(&format!("ppt/{file}.xml"), content, &(HEAD.to_string() + &x))?;
    }
    b.linked("ppt/presentation.xml", "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml", &format!(r#"{HEAD}<p:presentation {SPACES}{}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="{master}"/></p:sldMasterIdLst>{notes}<p:sldIdLst>{list}</p:sldIdLst><p:sldSz cx="{}" cy="{}"/><p:notesSz cx="6858000" cy="9144000"/>{fonts}<p:defaultTextStyle>{}</p:defaultTextStyle></p:presentation>"#,
        if fonts.is_empty() { "" } else { r#" embedTrueTypeFonts="1" saveSubsetFonts="1""# }, emu(W), emu(H), levels(18.0, "+mn-lt", false)), &links)?;

    let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ");
    b.part("docProps/core.xml", "application/vnd.openxmlformats-package.core-properties+xml", &format!(r#"{HEAD}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>{}</dc:title><dcterms:created xsi:type="dcterms:W3CDTF">{now}</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">{now}</dcterms:modified></cp:coreProperties>"#, esc(&ask.name)))?;
    b.part("docProps/app.xml", "application/vnd.openxmlformats-officedocument.extended-properties+xml", &format!(r#"{HEAD}<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Tilik</Application><Slides>{}</Slides></Properties>"#, ask.slides.len()))?;
    let mut links = Links::default();
    links.to("officeDocument", "ppt/presentation.xml");
    links.to("http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties", "docProps/core.xml");
    links.to("extended-properties", "docProps/app.xml");
    b.put("_rels/.rels", links.xml().as_bytes())?;
    let mut x = format!(r#"{HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">"#);
    for (end, kind) in [("rels", "application/vnd.openxmlformats-package.relationships+xml"), ("xml", "application/xml"), ("png", "image/png"), ("jpeg", "image/jpeg"), ("fntdata", "application/x-fontdata"), ("xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet")] {
        let _ = write!(x, r#"<Default Extension="{end}" ContentType="{kind}"/>"#);
    }
    for (path, kind) in &b.parts {
        let _ = write!(x, r#"<Override PartName="/{path}" ContentType="{kind}"/>"#);
    }
    b.put("[Content_Types].xml", (x + "</Types>").as_bytes())?;
    Ok(book.zip.finish().map_err(broken)?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use resvg::usvg::roxmltree::Document;
    use serde_json::json;
    use std::collections::{BTreeMap, HashSet};
    use std::io::Read;

    fn sample() -> Ask {
        let text = |s: &str, spot: Option<u32>| json!({ "t": "text", "x": 48, "y": 40, "w": 400, "h": 50, "s": s, "size": 30, "bold": false, "head": true, "c": "#111111", "a": 0, "line": 1.1, "fit": true, "spot": spot });
        let pic = json!({ "t": "pic", "x": 10, "y": 20, "w": 100, "h": 100, "form": "circle", "r": 0, "shadow": true, "id": 7, "alt": "Our \"logo\"" });
        serde_json::from_value(json!({
            "name": "Sales & <plan>", "form": "pptx",
            "look": { "name": "Nila", "bg": "#ffffff", "ink": "#111111", "soft": "#eeeeee", "sub": "#555555", "link": "#0000ff", "accents": ["#4355c9", "#ffb020"], "head": "Hanken Grotesk ExtraBold", "body": "Hanken Grotesk Medium", "bold": false },
            "master": { "name": "Nila", "back": { "a": "#ffffff" }, "items": [pic] },
            "kinds": [
                { "name": "Chart & text", "back": { "a": "#ffffff" }, "items": [text("Write the main point", Some(0)), text("Add a note", Some(11)), { "t": "hole", "x": 48, "y": 120, "w": 600, "h": 300, "want": "chart", "spot": 12 }] },
                { "name": "Cover", "back": { "a": "#4355c9", "b": "#ffb020" }, "items": [], "bare": true },
            ],
            "slides": [
                { "back": { "a": "#ffffff" }, "kind": 0, "notes": "Say <hello>.\n\nThen wait.", "items": [text("Up & \"away\"\nnow", Some(0)), text("Loose \u{1}text", None), pic,
                    { "t": "table", "x": 10, "y": 10, "w": 300, "h": 90, "table": { "cols": [200, 100], "pads": [[0, 8], [8, 6]], "right": [false, true], "head": [[{ "s": "", "c": "#555555" }, { "s": "2026", "c": "#555555" }], [{ "s": "City", "c": "#555555" }, { "s": "Orders", "c": "#555555" }]],
                        "rows": [[{ "s": "Solo", "c": "#111111" }, { "s": "4", "c": "#111111", "bg": "#eeeeee" }], [{ "s": "Total", "c": "#111111", "bold": true }, { "s": "", "c": "#111111" }]], "total": true, "size": 14, "top": 50, "level": 20, "line": 30, "ink": "#111111", "edge": "#888888", "thin": "#cccccc" } },
                    { "t": "chart", "x": 10, "y": 110, "w": 300, "h": 200, "alt": "Orders", "graph": { "form": "up", "cats": ["Jan", "Feb"], "size": 15, "ink": "#111111", "sub": "#555555", "line": "#dddddd", "page": "#ffffff", "series": [{ "name": "Orders", "form": "bar", "c": "#4355c9", "v": [1, 2], "code": "0" }] } },
                    { "t": "draw", "x": 100, "y": 50, "w": 200, "h": 100, "name": "Chart", "ops": [
                        { "k": "clip", "x": 0, "y": 0, "w": 200, "h": 100 },
                        { "k": "fill", "d": "M0 0H20V10H0Z", "c": "#4355c9" }, { "k": "fill", "d": "M0 200H20V210H0Z", "c": "#4355c9" },
                        { "k": "turn", "x": 50, "y": 50, "a": -45 }, { "k": "text", "s": "Slanted", "x": 0, "y": 0, "w": 60, "a": 0, "b": 700, "z": 10, "c": "#111111", "font": "Hanken Grotesk" }, { "k": "back" },
                        { "k": "stroke", "d": "M0 50H100", "c": "#11111180", "w": 2, "dash": [4, 4], "round": true }, { "k": "back" }] }] },
                { "back": { "a": "#4355c9", "b": "#ffb020" }, "kind": 1, "items": [], "bare": true },
            ],
        })).unwrap()
    }
    fn photos() -> Photos {
        Photos::one(7, Photo { jpeg: false, w: 400.0, h: 200.0, data: vec![1, 2, 3] })
    }
    fn files(ask: &Ask) -> BTreeMap<String, Vec<u8>> {
        let mut z = zip::ZipArchive::new(Cursor::new(write(ask, &photos(), &Added::default()).unwrap())).unwrap();
        (0..z.len()).map(|i| {
            let mut f = z.by_index(i).unwrap();
            let mut data = Vec::new();
            f.read_to_end(&mut data).unwrap();
            (f.name().unwrap().to_string(), data)
        }).collect()
    }
    fn said(all: &BTreeMap<String, Vec<u8>>, name: &str) -> String {
        String::from_utf8(all[name].clone()).unwrap()
    }
    /// Alamat sebuah bagian, dilihat dari bagian yang menyebutnya.
    fn reach(from: &str, to: &str) -> String {
        let mut at: Vec<&str> = from.split('/').collect();
        at.pop();
        for p in to.split('/') {
            if p == ".." { _ = at.pop() } else { at.push(p) }
        }
        at.join("/")
    }

    #[test]
    fn table_cells_keep_their_margins() {
        let x = said(&files(&sample()), "ppt/slides/slide1.xml");
        let pads: Vec<[&str; 2]> = x.split("<a:tcPr ").skip(1).map(|c| ["marL", "marR"].map(|k| c.split_once(&format!("{k}=\"")).unwrap().1.split('"').next().unwrap())).collect();
        assert!(pads.len() == 8 && pads.chunks(2).all(|r| r == [["0", "101600"], ["101600", "76200"]]), "{pads:?}");
    }
    #[test]
    fn bullets_and_styled_words_stay_editable() {
        let mut ask = sample();
        ask.slides[0].items = vec![serde_json::from_value(json!({ "t": "text", "x": 0, "y": 0, "w": 400, "h": 90, "s": "One big\nTwo\n", "size": 20, "bold": false, "c": "#111111", "a": 0, "line": 1.1, "step": 26, "pars": [
            { "li": "dot", "lv": 0, "runs": [{ "s": "One ", "c": "#111111" }, { "s": "big", "b": true, "i": true, "u": true, "c": "#ff0000" }] },
            { "li": "num", "lv": 1, "runs": [{ "s": "Two", "c": "#111111" }] },
            { "li": "", "lv": 0, "runs": [] }] })).unwrap()];
        let all = files(&ask);
        let xml = said(&all, "ppt/slides/slide1.xml");
        let d = Document::parse(&xml).unwrap();
        let named = |n: &str| d.descendants().filter(|x| x.tag_name().name() == n).collect::<Vec<_>>();
        let pars = named("pPr");
        let of = |i: usize, k: &str| pars[i].attribute(k).map(str::to_string);
        assert_eq!((of(0, "marL"), of(0, "indent"), of(0, "lvl")), (Some("330200".into()), Some("-330200".into()), None));
        assert_eq!((of(1, "marL"), of(1, "indent"), of(1, "lvl")), (Some("660400".into()), Some("-330200".into()), Some("1".into())));
        assert_eq!((of(2, "marL"), of(2, "indent")), (Some("0".into()), Some("0".into())));
        assert_eq!((named("buChar")[0].attribute("char"), named("buAutoNum")[0].attribute("type"), named("buNone").len()), (Some("\u{2022}"), Some("alphaLcPeriod"), 1));
        let run = |i: usize, k: &str| named("rPr")[i].attribute(k).map(str::to_string);
        assert_eq!((run(0, "b"), run(0, "i"), run(0, "u")), (Some("0".into()), Some("0".into()), None));
        assert_eq!((run(1, "b"), run(1, "i"), run(1, "u")), (Some("1".into()), Some("1".into()), Some("sng".into())));
    }

    #[test]
    fn every_part_is_listed_and_every_link_leads_somewhere() {
        let all = files(&sample());
        let types = said(&all, "[Content_Types].xml");
        for (name, data) in all.iter().filter(|(n, _)| n.ends_with(".xml") || n.ends_with(".rels")) {
            let x = String::from_utf8(data.clone()).unwrap();
            let doc = Document::parse(&x).unwrap_or_else(|e| panic!("{name}: {e}"));
            if name.ends_with(".xml") && name != "[Content_Types].xml" {
                assert_eq!(types.matches(&format!("PartName=\"/{name}\"")).count(), 1, "{name}");
                let (dir, file) = name.rsplit_once('/').unwrap();
                let rels = all.get(&format!("{dir}/_rels/{file}.rels")).map(|r| String::from_utf8(r.clone()).unwrap()).unwrap_or_default();
                for a in doc.descendants().flat_map(|n| n.attributes()).filter(|a| a.namespace() == Some(REL)) {
                    assert!(rels.contains(&format!("Id=\"{}\"", a.value())), "{name} {}", a.value());
                }
                let ids: Vec<&str> = doc.descendants().filter(|n| n.tag_name().name() == "cNvPr").filter_map(|n| n.attribute("id")).collect();
                assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len(), "{name}");
            } else if name.ends_with(".rels") {
                let owner = name.replace("_rels/", "").replace(".rels", "");
                for to in doc.descendants().filter_map(|n| n.attribute("Target")) {
                    assert!(all.contains_key(&reach(&owner, to)), "{name} {to}");
                }
            }
        }
        assert_eq!(all.keys().filter(|k| k.starts_with("ppt/media/")).count(), 1);
        assert!(all.contains_key("ppt/fonts/font1.fntdata") && all.contains_key("ppt/embeddings/Microsoft_Excel_Sheet1.xlsx"));
    }

    #[test]
    fn a_slide_uses_the_spots_of_its_layout() {
        let all = files(&sample());
        let (slide, kind) = (said(&all, "ppt/slides/slide1.xml"), said(&all, "ppt/slideLayouts/slideLayout1.xml"));
        assert!(slide.contains(r#"<p:ph type="title"/>"#) && kind.contains(r#"<p:ph type="title"/>"#));
        assert!(kind.contains(r#"<p:ph type="body" sz="quarter" idx="11"/>"#) && kind.contains(r#"<p:ph type="chart" sz="quarter" idx="12"/>"#));
        assert!(kind.contains(r#"<p:cSld name="Chart &amp; text">"#) && said(&all, "ppt/slideLayouts/slideLayout2.xml").contains(r#"showMasterSp="0""#));
        // Latar yang sama dengan jenis slidenya tidak ditulis lagi.
        assert!(!slide.contains("<p:bg>") && said(&all, "ppt/slideLayouts/slideLayout2.xml").contains("<a:gradFill"));
        assert!(slide.contains("Up &amp; &quot;away&quot;</a:t>") && slide.contains("<a:t>now</a:t>") && slide.contains("Loose text"));
        // Nama kelompok punya barisnya sendiri di atas judul kolom, dan garis tebalnya di bawah judul kolom.
        let rows: Vec<&str> = slide.split("<a:tr h=").skip(1).collect();
        assert!(rows.len() == 4 && rows[0].contains(">2026<") && !rows[0].contains(r#"algn="r""#) && rows[1].contains(">Orders<") && rows[1].contains(r#"algn="r""#));
        // Warna template ditulis sebagai warna template.
        assert!(slide.contains(r#"<a:schemeClr val="tx1">"#) && slide.contains(r#"<a:schemeClr val="accent1">"#));
        assert!(said(&all, "ppt/theme/theme1.xml").contains(r#"<a:accent2><a:srgbClr val="FFB020"/></a:accent2>"#));
    }

    #[test]
    fn pictures_are_cropped_to_their_box_and_drawings_to_their_edge() {
        let all = files(&sample());
        let slide = said(&all, "ppt/slides/slide1.xml");
        // Gambar dua kali lebih lebar dari tingginya di kotak persegi: seperempat dipotong dari tiap sisi.
        assert!(slide.contains(r#"<a:srcRect l="25000" t="0" r="25000" b="0"/>"#) && slide.contains(r#"descr="Our &quot;logo&quot;""#));
        assert!(slide.contains(r#"<a:prstGeom prst="ellipse">"#) && slide.contains("<a:outerShdw"));
        // Satu kotak terlihat, dan yang di luar batasnya tidak ikut.
        let group = &slide[slide.find("<p:grpSp>").unwrap()..];
        assert_eq!(group.matches(r#"<p:cNvSpPr/>"#).count(), 2);
        assert!(group.contains(r#"rot="18900000""#) && group.contains("sysDot") && group.contains(r#"<a:alpha val="50196"/>"#));
    }

    #[test]
    fn notes_are_only_written_when_there_are_any() {
        let mut ask = sample();
        let all = files(&ask);
        assert!(said(&all, "ppt/notesSlides/notesSlide1.xml").contains("Say &lt;hello&gt;.") && !all.contains_key("ppt/notesSlides/notesSlide2.xml"));
        ask.slides[0].notes = "  ".into();
        let all = files(&ask);
        assert!(!all.keys().any(|k| k.contains("notes")) && !said(&all, "ppt/presentation.xml").contains("notesMaster"));
        // Arial ada di semua komputer, jadi tidak perlu dibawa.
        (ask.look.head, ask.look.body) = ("Arial".into(), "Arial".into());
        assert!(!files(&ask).keys().any(|k| k.contains("fonts/")));
    }
}
