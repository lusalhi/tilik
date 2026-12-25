//! Grafik PowerPoint yang bisa diubah, dengan lembar Excel kecil berisi angka yang tampil saja.
use super::pptx::{Dyes, esc};
use super::{Axis, Graph, Ink, Series, Spot};
use crate::types::{Fail, Res};
use rust_xlsxwriter::{Format, Workbook};
use std::fmt::Write;

/// Nama kolom Excel: A, B, sampai Z, lalu AA.
fn letter(mut n: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (n % 26) as u8) as char);
        if n < 26 {
            return s;
        }
        n = n / 26 - 1;
    }
}
fn code(c: &str) -> &str {
    if c.is_empty() { "General" } else { c }
}

/// Kolom tempat angka sebuah deret. Sebaran memakai dua kolom: letak mendatar, lalu tegaknya.
fn column(g: &Graph, i: usize) -> usize {
    let i = g.series[i].of.filter(|o| *o < i).unwrap_or(i);
    if g.form == "dots" {
        return i * 2;
    }
    1 + g.series[..i].iter().filter(|s| s.of.is_none()).count()
}

/// Lembar Excel di balik grafiknya.
pub fn sheet(g: &Graph) -> Res<Vec<u8>> {
    let bad = |e: rust_xlsxwriter::XlsxError| Fail::with("The data of a chart could not be written.", e);
    let mut book = Workbook::new();
    let page = book.add_worksheet();
    page.set_name("Sheet1").map_err(bad)?;
    let rows = g.series.iter().map(|s| s.v.len()).chain([g.cats.len()]).max().unwrap_or(0);
    let used: Vec<(usize, &Series, Format)> = g.series.iter().enumerate().filter(|(_, s)| s.of.is_none()).map(|(i, s)| (column(g, i), s, Format::new().set_num_format(code(&s.code)))).collect();
    let dots = g.form == "dots";
    if !dots {
        page.write_string(0, 0, &g.label).map_err(bad)?;
    }
    for (k, s, _) in &used {
        if dots {
            page.write_string(0, *k as u16, &g.x.title).map_err(bad)?;
        }
        page.write_string(0, (k + dots as usize) as u16, &s.name).map_err(bad)?;
    }
    for r in 0..rows {
        let at = r as u32 + 1;
        if let Some(c) = g.cats.get(r).filter(|_| !dots) {
            page.write_string(at, 0, c).map_err(bad)?;
        }
        for (k, s, f) in &used {
            if let (true, Some(x)) = (dots, s.at.get(r)) {
                page.write_number(at, *k as u16, *x).map_err(bad)?;
            }
            if let Some(Some(v)) = s.v.get(r) {
                page.write_number_with_format(at, (k + dots as usize) as u16, *v, f).map_err(bad)?;
            }
        }
    }
    book.save_to_buffer().map_err(bad)
}

struct Pen<'a> {
    g: &'a Graph,
    d: &'a Dyes,
    dim: f64,
}
impl Pen<'_> {
    fn ink(&self, c: Ink) -> String {
        self.d.solid(c.dim(self.dim))
    }
    fn edge(&self, c: Ink, w: f64, dash: &str) -> String {
        let dash = if dash.is_empty() { String::new() } else { format!(r#"<a:prstDash val="{dash}"/>"#) };
        format!(r#"<a:ln w="{:.0}" cap="rnd">{}{dash}<a:round/></a:ln>"#, w * 12700.0, self.ink(c))
    }
    /// Huruf di dalam grafik.
    fn font(&self, c: Ink, bold: bool, turn: &str) -> String {
        format!(r#"<c:txPr><a:bodyPr{turn}/><a:lstStyle/><a:p><a:pPr>{}</a:pPr><a:endParaRPr/></a:p></c:txPr>"#, self.run("a:defRPr", c, bold))
    }
    fn run(&self, tag: &str, c: Ink, bold: bool) -> String {
        format!(r#"<{tag} sz="{:.0}" b="{}">{}<a:latin typeface="+mn-lt"/></{tag}>"#, self.g.size * 100.0, bold as u8, self.ink(c))
    }
    fn words(&self, f: &str, all: &[String]) -> String {
        let mut s = format!(r#"<c:strRef><c:f>{f}</c:f><c:strCache><c:ptCount val="{}"/>"#, all.len());
        for (i, t) in all.iter().enumerate() {
            let _ = write!(s, r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#, esc(t));
        }
        s + "</c:strCache></c:strRef>"
    }
    fn numbers(&self, f: &str, form: &str, all: impl ExactSizeIterator<Item = Option<f64>>) -> String {
        let mut s = format!(r#"<c:numRef><c:f>{f}</c:f><c:numCache><c:formatCode>{}</c:formatCode><c:ptCount val="{}"/>"#, esc(code(form)), all.len());
        for (i, v) in all.enumerate().filter_map(|(i, v)| v.map(|v| (i, v))) {
            let _ = write!(s, r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#);
        }
        s + "</c:numCache></c:numRef>"
    }
    /// Angka di dekat beberapa titik. at: letaknya, kosong kalau jenis grafiknya tidak mengenal letak.
    fn labels(&self, s: &Series, at: &str, percent: bool) -> String {
        let show = |on: bool| format!(r#"<c:showLegendKey val="0"/><c:showVal val="{}"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="{}"/><c:showBubbleSize val="0"/>"#, (on && !percent) as u8, (on && percent) as u8);
        let place = if at.is_empty() { String::new() } else { format!(r#"<c:dLblPos val="{at}"/>"#) };
        let told: Vec<&Spot> = s.spots.iter().filter(|p| p.code.is_some() || p.say.is_some()).collect();
        if told.is_empty() {
            return String::new();
        }
        let mut out = "<c:dLbls>".to_string();
        for p in told {
            let ink = p.ink.unwrap_or(self.g.ink);
            let _ = write!(out, r#"<c:dLbl><c:idx val="{}"/>"#, p.i);
            if let Some(t) = &p.say {
                let side = if at == "r" { r#"<a:pPr algn="l"/>"# } else { "" };
                let _ = write!(out, r#"<c:tx><c:rich><a:bodyPr wrap="none"/><a:lstStyle/><a:p>{side}"#);
                for (i, l) in t.split('\n').enumerate() {
                    if i > 0 {
                        out += "</a:p><a:p>";
                        out += side;
                    }
                    let _ = write!(out, "<a:r>{}<a:t>{}</a:t></a:r>", self.run("a:rPr", ink, true), esc(l));
                }
                if !p.more.is_empty() {
                    let _ = write!(out, "<a:r>{}<a:t>{}</a:t></a:r>", self.run("a:rPr", p.tone.unwrap_or(ink), true), esc(&p.more));
                }
                out += "</a:p></c:rich></c:tx>";
            }
            let _ = write!(out, r#"<c:numFmt formatCode="{}" sourceLinked="0"/><c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr>{}{place}{}</c:dLbl>"#, esc(code(p.code.as_deref().unwrap_or(""))), self.font(ink, true, r#" wrap="none""#), show(true));
        }
        out + r#"<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr>"# + &show(false) + "</c:dLbls>"
    }
    /// Satu deret.
    fn series(&self, i: usize) -> String {
        let (g, s) = (self.g, &self.g.series[i]);
        let col = column(g, i);
        let (dots, n) = (g.form == "dots", s.v.len().max(1));
        let range = |c: usize| format!("Sheet1!${0}$2:${0}${1}", letter(c), n + 1);
        let vals = col + dots as usize;
        let name = format!("Sheet1!${}$1", letter(vals));
        let mut x = format!(r#"<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:tx>{}</c:tx>"#, self.words(&name, std::slice::from_ref(&s.name)));
        let none = "<a:ln><a:noFill/></a:ln>";
        let line = |c: Ink, dash: bool| if s.w > 0.0 { self.edge(c, s.w, if dash { "sysDash" } else { "" }) } else { none.into() };
        let look = |c: Ink, dash: bool| match s.form.as_str() {
            "line" => line(c, dash),
            "dots" => none.into(),
            "pie" => format!("{}{}", self.ink(c), self.edge(g.page, 1.5, "")),
            _ => format!("{}{none}", self.ink(c)),
        };
        // Titik yang berdiri sendiri tidak punya garis, jadi diberi bulatan.
        let alone = s.form == "line" && s.w > 0.0 && s.v.iter().flatten().count() == 1;
        let dot = |c: Ink, size: u8| format!(r#"<c:marker><c:symbol val="circle"/><c:size val="{size}"/><c:spPr>{}{none}</c:spPr></c:marker>"#, self.ink(c));
        let _ = write!(x, "<c:spPr>{}</c:spPr>", look(s.c, s.dash));
        match s.form.as_str() {
            "bar" => x += r#"<c:invertIfNegative val="0"/>"#,
            "line" if alone => x += &dot(s.c, 8),
            "line" => x += r#"<c:marker><c:symbol val="none"/></c:marker>"#,
            "dots" => x += &dot(s.c, 8),
            _ => {}
        }
        for p in s.spots.iter().filter(|p| p.c.is_some() || p.dash) {
            let _ = write!(x, r#"<c:dPt><c:idx val="{}"/>{}<c:bubble3D val="0"/><c:spPr>{}</c:spPr></c:dPt>"#, p.i, match s.form.as_str() {
                "bar" => r#"<c:invertIfNegative val="0"/>"#,
                "line" => r#"<c:marker><c:symbol val="none"/></c:marker>"#,
                _ => "",
            }, look(p.c.unwrap_or(s.c), p.dash || s.dash));
        }
        let stacked = !g.stack.is_empty();
        x += &self.labels(s, match s.form.as_str() {
            _ if !s.pos.is_empty() => &s.pos,
            "bar" if stacked => "ctr",
            "bar" => "outEnd",
            "line" | "dots" => "t",
            _ => "",
        }, s.form == "pie");
        if dots {
            let _ = write!(x, "<c:xVal>{}</c:xVal><c:yVal>{}</c:yVal>", self.numbers(&range(col), &g.x.code, s.at.iter().map(|v| Some(*v)).collect::<Vec<_>>().into_iter()), self.numbers(&range(vals), &s.code, s.v.iter().copied()));
        } else {
            let _ = write!(x, "<c:cat>{}</c:cat><c:val>{}</c:val>", self.words(&range(0), &g.cats), self.numbers(&range(vals), &s.code, s.v.iter().copied()));
        }
        if matches!(s.form.as_str(), "line" | "dots") {
            x += r#"<c:smooth val="0"/>"#;
        }
        x + "</c:ser>"
    }
    fn all(&self, form: &str) -> String {
        (0..self.g.series.len()).filter(|i| self.g.series[*i].form == form).map(|i| self.series(i)).collect()
    }
    fn title(&self, t: &str) -> String {
        if t.is_empty() {
            return String::new();
        }
        format!(r#"<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r>{}<a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>"#, self.run("a:rPr", self.g.sub, true), esc(t))
    }
    fn scale(a: &Axis, turned: bool) -> String {
        let end = |k: &str, v: Option<f64>| v.map_or(String::new(), |v| format!(r#"<c:{k} val="{v}"/>"#));
        format!(r#"<c:scaling><c:orientation val="{}"/>{}{}</c:scaling>"#, if turned { "maxMin" } else { "minMax" }, end("max", a.hi), end("min", a.lo))
    }
    /// Sumbu angka.
    fn value(&self, (id, other): (u8, u8), pos: &str, a: &Axis, between: &str, lines: bool) -> String {
        let g = self.g;
        let grid = if lines && !a.hide { format!("<c:majorGridlines><c:spPr>{}</c:spPr></c:majorGridlines>", self.edge(g.line, 0.75, "")) } else { String::new() };
        format!(r#"<c:valAx><c:axId val="{id}"/>{}<c:delete val="{}"/><c:axPos val="{pos}"/>{grid}{}<c:numFmt formatCode="{}" sourceLinked="0"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="low"/><c:spPr><a:ln><a:noFill/></a:ln></c:spPr>{}<c:crossAx val="{other}"/><c:crosses val="autoZero"/><c:crossBetween val="{between}"/>{}</c:valAx>"#,
            Self::scale(a, false), a.hide as u8, self.title(&a.title), esc(code(&a.code)), self.font(g.sub, false, ""), a.step.map_or(String::new(), |s| format!(r#"<c:majorUnit val="{s}"/>"#)))
    }
    /// Sumbu nama.
    fn names(&self, pos: &str, turned: bool) -> String {
        let g = self.g;
        let skip = if g.skip > 1 { format!(r#"<c:tickLblSkip val="{0}"/><c:tickMarkSkip val="{0}"/>"#, g.skip) } else { String::new() };
        let ink = if turned { g.ink } else { g.sub };
        format!(r#"<c:catAx><c:axId val="1"/>{}<c:delete val="0"/><c:axPos val="{pos}"/><c:numFmt formatCode="General" sourceLinked="0"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="low"/><c:spPr>{}</c:spPr>{}<c:crossAx val="2"/><c:crosses val="autoZero"/><c:auto val="0"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/>{skip}<c:noMultiLvlLbl val="1"/></c:catAx>"#,
            Self::scale(&Axis::default(), turned), if turned { "<a:ln><a:noFill/></a:ln>".into() } else { self.edge(g.sub, 0.75, "") }, self.font(ink, false, if g.slant { "" } else { r#" rot="0" vert="horz""# }))
    }
    fn plot(&self) -> String {
        let g = self.g;
        let ids = r#"<c:axId val="1"/><c:axId val="2"/>"#;
        let (kind, piled) = match g.stack.as_str() {
            "stack" => ("stacked", true),
            "full" => ("percentStacked", true),
            _ => ("", false),
        };
        let has = |f: &str| g.series.iter().any(|s| s.form == f);
        let mut x = String::new();
        match g.form.as_str() {
            "pie" => {
                let _ = write!(x, r#"<c:doughnutChart><c:varyColors val="1"/>{}<c:firstSliceAng val="0"/><c:holeSize val="62"/></c:doughnutChart>"#, self.all("pie"));
                return x;
            }
            "dots" => {
                let _ = write!(x, r#"<c:scatterChart><c:scatterStyle val="lineMarker"/><c:varyColors val="0"/>{}{ids}</c:scatterChart>{}{}"#, self.all("dots"), self.value((1, 2), "b", &g.x, "midCat", false), self.value((2, 1), "l", &g.y, "midCat", true));
                return x;
            }
            _ => {}
        }
        let side = g.form == "side";
        if has("area") {
            let _ = write!(x, r#"<c:areaChart><c:grouping val="{}"/><c:varyColors val="0"/>{}{ids}</c:areaChart>"#, if piled { kind } else { "standard" }, self.all("area"));
        }
        if has("bar") {
            let _ = write!(x, r#"<c:barChart><c:barDir val="{}"/><c:grouping val="{}"/><c:varyColors val="0"/>{}<c:gapWidth val="{:.0}"/><c:overlap val="{}"/>{ids}</c:barChart>"#, if side { "bar" } else { "col" }, if piled { kind } else { "clustered" }, self.all("bar"), g.gap.clamp(0.0, 500.0), if piled { 100 } else { -4 });
        }
        if has("line") {
            let _ = write!(x, r#"<c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>{}<c:marker val="1"/>{ids}</c:lineChart>"#, self.all("line"));
        }
        let between = if has("bar") || !has("area") { "between" } else { "midCat" };
        x + &self.names(if side { "l" } else { "b" }, side) + &self.value((2, 1), if side { "b" } else { "l" }, &g.y, between, g.lines)
    }
}

fn layout(at: Option<[f64; 4]>, inner: bool) -> String {
    let Some([x, y, w, h]) = at else { return "<c:layout/>".into() };
    let inner = if inner { r#"<c:layoutTarget val="inner"/>"# } else { "" };
    format!(r#"<c:layout><c:manualLayout>{inner}<c:xMode val="edge"/><c:yMode val="edge"/><c:x val="{x:.4}"/><c:y val="{y:.4}"/><c:w val="{w:.4}"/><c:h val="{h:.4}"/></c:manualLayout></c:layout>"#)
}

/// Isi berkas grafiknya. dim: kepekatan seluruh elemennya.
pub fn chart(g: &Graph, d: &Dyes, dim: f64) -> String {
    let p = Pen { g, d, dim };
    let mut x = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:date1904 val="0"/><c:roundedCorners val="0"/><c:chart><c:autoTitleDeleted val="1"/><c:plotArea>"#);
    let _ = write!(x, "{}{}<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr></c:plotArea>", layout(g.area, true), p.plot());
    if g.legend {
        let pie = g.form == "pie";
        let _ = write!(x, r#"<c:legend><c:legendPos val="{}"/>"#, if pie { "r" } else { "t" });
        for (i, _) in g.series.iter().enumerate().filter(|(_, s)| s.hush) {
            let _ = write!(x, r#"<c:legendEntry><c:idx val="{i}"/><c:delete val="1"/></c:legendEntry>"#);
        }
        let _ = write!(x, r#"{}<c:overlay val="0"/>{}</c:legend>"#, layout(g.key, false), p.font(if pie { g.ink } else { g.sub }, false, ""));
    }
    let _ = write!(x, r#"<c:plotVisOnly val="1"/><c:dispBlanksAs val="{}"/></c:chart><c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr>{}<c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData></c:chartSpace>"#, if g.span { "span" } else { "gap" }, p.font(g.ink, false, ""));
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bars() -> Graph {
        serde_json::from_value(serde_json::json!({ "form": "up", "cats": ["Jan", "A & B"], "label": "Month", "size": 15, "legend": true, "ink": "#111111", "sub": "#555555", "line": "#dddddd", "page": "#ffffff",
            "series": [
                { "name": "Revenue", "form": "area", "c": "#6d1f4580", "v": [1.5, null], "code": "#,##0" },
                { "name": "Orders", "form": "bar", "c": "#0f6b5f", "v": [3, 4], "spots": [{ "i": 1, "c": "#ffb37a", "code": "0" }] },
                { "name": "Revenue", "form": "line", "c": "#6d1f45", "w": 2, "of": 0, "v": [1.5, null], "hush": true },
            ] })).unwrap()
    }

    #[test]
    fn columns_are_named_like_in_excel() {
        assert_eq!([0, 25, 26, 27, 701, 702].map(letter), ["A", "Z", "AA", "AB", "ZZ", "AAA"]);
    }

    #[test]
    fn a_line_over_its_area_shares_the_same_numbers() {
        let g = bars();
        assert_eq!([0, 1, 2].map(|i| column(&g, i)), [1, 2, 1]);
        let x = chart(&g, &Dyes::default(), 1.0);
        assert!(x.contains("Sheet1!$B$2:$B$3") && x.contains("Sheet1!$C$2:$C$3") && !x.contains("Sheet1!$D"));
        assert!(x.contains("A &amp; B") && x.contains(r#"<c:legendEntry><c:idx val="2"/><c:delete val="1"/>"#));
        // Area digambar paling bawah dan garis paling atas.
        let at = |t: &str| x.find(t).unwrap();
        assert!(at("<c:areaChart>") < at("<c:barChart>") && at("<c:barChart>") < at("<c:lineChart>"));
        resvg::usvg::roxmltree::Document::parse(&x).unwrap();
    }

    #[test]
    fn the_sheet_holds_only_what_is_shown() {
        use calamine::{Data, Reader};
        let mut book: calamine::Xlsx<_> = calamine::open_workbook_from_rs(std::io::Cursor::new(sheet(&bars()).unwrap())).unwrap();
        let r = book.worksheet_range("Sheet1").unwrap();
        assert_eq!(r.get_size(), (3, 3));
        assert_eq!((r.get((0, 0)), r.get((2, 0)), r.get((1, 1)), r.get((2, 2))), (Some(&Data::String("Month".into())), Some(&Data::String("A & B".into())), Some(&Data::Float(1.5)), Some(&Data::Float(4.0))));
        assert_eq!(r.get((2, 1)), Some(&Data::Empty));
    }
}
