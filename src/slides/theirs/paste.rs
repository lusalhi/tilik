//! Objek yang disalin di PowerPoint dan ditempel di slide. Office menaruhnya di papan klip sebagai berkas zip kecil yang isinya ditulis
//! seperti isi slide, hanya tanpa slide, jenis slide, dan induknya. Isinya bisa datang dari program mana pun, jadi batasnya lebih sempit
//! dari berkas yang dipilih sendiri.
use super::open::{Lost, Page, Pile};
use super::words::Ruler;
use super::*;

/// Paling banyak byte yang boleh dibuka dari satu salinan.
const ROOM: u64 = 256 << 20;
/// Lebar slide 13,33 inci. Slide Tilik selebar itu juga kalau dikirim ke PowerPoint.
const WIDE: f64 = 12_192_000.0;
/// Ukuran slide yang ditawarkan PowerPoint: 16:9, 4:3, 16:9 yang kecil, 16:10, dan A4.
const SLIDES: [(f64, f64); 5] = [(WIDE, 6_858_000.0), (9_144_000.0, 6_858_000.0), (9_144_000.0, 5_143_500.0), (9_144_000.0, 5_715_000.0), (9_906_000.0, 6_858_000.0)];

/// Semua objek di salinan ini, masing-masing satu elemen. Galat berarti salinannya tidak bisa dipakai, dan pemanggilnya menempel
/// tulisan atau gambarnya saja.
pub fn objects(store: &Store, data: &[u8]) -> Res<Value> {
    let bad = || Fail::new("What you copied can't be read as objects.");
    let mut book = Book(ZipArchive::new(Cursor::new(ended(data))).map_err(|_| bad())?, ROOM);
    let main = of_kind(&book.links(""), "drawing").map(String::from).ok_or_else(bad)?;
    let links = book.links(&main);
    let text = book.text(&main).ok_or_else(bad)?;
    // Tanpa temanya, warna yang mengikuti tema tidak dikenal, tetapi yang lain tetap terbaca.
    let theme = of_kind(&links, "theme").and_then(|p| book.text(p)).unwrap_or_else(|| "<clipboardTheme/>".into());
    let (doc, theme, bare) = (Document::parse(&text).map_err(|_| bad())?, Document::parse(&theme).map_err(|_| bad())?, Document::parse("<sldLayout/>").map_err(|_| bad())?);
    let tree = doc.descendants().find(|n| n.tag_name().name() == "lockedCanvas").ok_or_else(bad)?;
    let (base, pt) = seat(tree).ok_or_else(bad)?;

    let (theme, bare) = (theme.root_element(), bare.root_element());
    let p = palette(theme, theme);
    let page = Page { s: Sheet { p: &p, links: &links, theme }, ups: [bare; 2], plain: None, tables: None };
    let mut r = Reader { book, store, squash: 1.0, base, page: [0.0, 0.0, W, H], pt, whole: true, grow: 1.0, ruler: Ruler::new(None), photos: HashMap::new(), seq: 0, left: 0 };
    let (mut pile, mut lost) = (Pile::pasted(&p), Lost::new());
    r.open(&page, tree, base, "", &mut pile, &mut lost);
    let els: Els = pile.els.into_iter().filter_map(|e| r.tidy(e)).collect();
    // Tulisan yang kotaknya hampir tidak punya lebar berarti ukurannya tidak ikut disalin.
    if els.is_empty() || els.iter().any(|e| e["t"] == "text" && e["w"].as_f64().is_none_or(|w| w < 8.0)) {
        return Err(bad());
    }
    lost.retain(|_, n| *n > 0);
    Ok(json!({ "els": els, "left": lost }))
}

/// Zip-nya saja. Windows membulatkan ukuran isi papan klip ke atas, jadi di belakangnya bisa ada sisa.
fn ended(data: &[u8]) -> &[u8] {
    let end = data.windows(4).rposition(|w| w == b"PK\x05\x06");
    let size = end.and_then(|i| Some(i + 22 + u16::from_le_bytes(data.get(i + 20..i + 22)?.try_into().ok()?) as usize));
    size.and_then(|n| data.get(..n)).unwrap_or(data)
}

/// Letak kanvasnya di slide Tilik, dan besar satu poin di sana.
/// Kanvas seukuran slide menjaga letak isinya. Yang lain ditaruh di tengah dengan ukuran yang sama, dan mengecil kalau tidak muat.
fn seat(tree: N) -> Option<(Frame, f64)> {
    let unit = Frame { x: 0.0, y: 0.0, kx: 1.0, ky: 1.0, spin: Spin::default(), deep: 0 };
    let inner = at(tree, "grpSpPr/xfrm").and_then(|x| unit.inside(x)).map_or(unit, |f| Frame { spin: Spin::default(), deep: 0, ..f });
    // Isi yang punya beberapa bentuk untuk versi Office yang berbeda dibungkus satu lapis lagi.
    let wraps = |n: &N| matches!(n.tag_name().name(), "AlternateContent" | "Choice" | "Fallback");
    let tops = tree.descendants().filter(|n| n.is_element() && *n != tree && !wraps(n) && n.ancestors().skip(1).find(|a| a.is_element() && !wraps(a)) == Some(tree));
    let spots: Vec<Rect> = tops.filter(|n| n.tag_name().name() != "grpSpPr").filter_map(|n| {
        let x = at(n, "spPr/xfrm").or_else(|| at(n, "grpSpPr/xfrm")).or_else(|| kid(n, "xfrm"))?;
        inner.rect(x)
    }).filter(|r| r.iter().all(|v| v.is_finite())).collect();
    let (l, t, r, b) = spots.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |a, [x, y, w, h]| (a.0.min(*x), a.1.min(*y), a.2.max(x + w), a.3.max(y + h)));
    if spots.is_empty() {
        return None;
    }
    let canvas = at(tree, "grpSpPr/xfrm").and_then(|x| unit.rect(x));
    let slide = canvas.filter(|c| SLIDES.iter().any(|(w, h)| (c[2] / w - 1.0).abs() < 0.01 && (c[3] / h - 1.0).abs() < 0.01));
    let (k, x, y) = match slide {
        // Yang seluruhnya di luar slidenya tidak akan kelihatan kalau letaknya dijaga.
        Some([x, y, w, h]) if l < x + w && r > x && t < y + h && b > y => {
            let k = (W / w).min(H / h);
            (k, (W - w * k) / 2.0 - x * k, (H - h * k) / 2.0 - y * k)
        }
        _ => {
            let k = (W / WIDE).min(W / (r - l).max(1.0)).min(H / (b - t).max(1.0));
            (k, (W - (l + r) * k) / 2.0, (H - (t + b) * k) / 2.0)
        }
    };
    Some((Frame { x: inner.x * k + x, y: inner.y * k + y, kx: inner.kx * k, ky: inner.ky * k, ..inner }, k * 12700.0))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{NS, links, place};
    use super::*;
    use std::io::Write;

    const THEME: &str = r#"<a:clipboardTheme xmlns:a="a"><a:themeElements><a:clrScheme name="x"><a:dk1><a:srgbClr val="202020"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:accent1><a:srgbClr val="1177CC"/></a:accent1></a:clrScheme><a:fmtScheme name="x"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst></a:fmtScheme></a:themeElements><a:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1"/></a:clipboardTheme>"#;
    /// Salinan sebesar slide 16:9 yang lebarnya 13,33 inci, dengan isi ini.
    fn whole(all: &str) -> Vec<u8> {
        copy(&place(0, 0, 960, 540), all, &[])
    }
    fn copy(at: &str, all: &str, more: &[(&str, &[u8])]) -> Vec<u8> {
        let canvas = if at.is_empty() { String::new() } else { at.replace("</a:xfrm>", &format!("{}</a:xfrm>", at.replace("<a:xfrm>", "").replace("</a:xfrm>", "").replace("a:off", "a:chOff").replace("a:ext", "a:chExt"))) };
        let main = format!(r#"<a:graphic {NS}><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/lockedCanvas"><lc:lockedCanvas xmlns:lc="http://schemas.openxmlformats.org/drawingml/2006/lockedCanvas"><a:nvGrpSpPr><a:cNvPr id="0" name=""/><a:cNvGrpSpPr/></a:nvGrpSpPr><a:grpSpPr>{canvas}</a:grpSpPr>{all}</lc:lockedCanvas></a:graphicData></a:graphic>"#);
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let mut add = |path: &str, data: &[u8]| {
            z.start_file(path, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        };
        add("_rels/.rels", links(&[("rId1", "drawing", "clipboard/drawings/drawing1.xml")]).as_bytes());
        add("clipboard/drawings/drawing1.xml", main.as_bytes());
        add("clipboard/drawings/_rels/drawing1.xml.rels", links(&[("rId1", "image", "../media/image1.png"), ("rId2", "theme", "../theme/theme1.xml"), ("rId3", "chart", "../charts/chart1.xml")]).as_bytes());
        add("clipboard/theme/theme1.xml", THEME.as_bytes());
        for (path, data) in more {
            add(path, data);
        }
        z.finish().unwrap().into_inner()
    }
    fn shape(form: &str, at: &str, paint: &str, words: &str) -> String {
        let said = if words.is_empty() { String::new() } else { format!("<a:txSp><a:txBody><a:bodyPr/>{words}</a:txBody><a:useSpRect/></a:txSp>") };
        format!(r#"<a:sp><a:nvSpPr><a:cNvPr id="2" name="x"/><a:cNvSpPr/></a:nvSpPr><a:spPr>{at}<a:prstGeom prst="{form}"><a:avLst/></a:prstGeom>{paint}</a:spPr>{said}</a:sp>"#)
    }
    const BLUE: &str = r#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#;
    fn read(data: &[u8]) -> Vec<Value> {
        let v = objects(&Store::memory().unwrap(), data).unwrap();
        assert_eq!(v["left"], json!({}));
        v["els"].as_array().unwrap().clone()
    }
    fn at_(e: &Value) -> [f64; 4] {
        ["x", "y", "w", "h"].map(|k| e[k].as_f64().unwrap().round())
    }

    #[test]
    fn each_copied_object_is_its_own_item() {
        let ten: String = (0..10).map(|i| shape(["rect", "ellipse"][i % 2], &place(40 + i as i64 * 80, 60, 60, 40), BLUE, "")).collect();
        let all = read(&whole(&ten));
        assert_eq!(all.len(), 10);
        assert_eq!((at_(&all[0]), at_(&all[9])), ([40.0, 60.0, 60.0, 40.0], [760.0, 60.0, 60.0, 40.0]));
        // Warna tema menjadi warna biasa, karena slide yang ditempeli punya tema sendiri.
        assert!(all.iter().all(|e| e["c"] == "#1177cc" && e.get("g").is_none()));
        assert_eq!(all[1]["form"], "circle");
    }
    #[test]
    fn text_keeps_its_styles_and_follows_the_slide_only_when_nothing_is_behind_it() {
        let words = r#"<a:p><a:pPr><a:buChar char="x"/></a:pPr><a:r><a:rPr sz="2400"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:rPr><a:t>Paling laris di </a:t></a:r><a:r><a:rPr sz="2400" b="1"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:rPr><a:t>Bandung</a:t></a:r></a:p>"#;
        let all = read(&whole(&(shape("rect", &place(100, 100, 400, 60), "", words) + &shape("rect", &place(100, 300, 400, 60), BLUE, words))));
        assert_eq!(all.len(), 3);
        assert_eq!((&all[0]["t"], &all[0]["s"], &all[0]["li"][0]["k"]), (&json!("text"), &json!(24.0), &json!("dot")));
        assert_eq!((&all[0]["runs"][1]["w"], &all[0]["runs"][1]["b"]), (&json!("Bandung"), &json!(true)));
        assert_eq!((&all[0]["c"], &all[0]["runs"][1]["c"]), (&Value::Null, &json!("#ff0000")));
        // Bentuk dan tulisan di atasnya sekelompok, dan warnanya tetap seperti di PowerPoint.
        assert_eq!(all[1]["g"], all[2]["g"]);
        assert_eq!(all[2]["c"], "#202020");
    }
    #[test]
    fn a_canvas_that_is_not_a_slide_goes_to_the_middle_at_the_same_size() {
        let two = shape("rect", &place(0, 0, 100, 50), BLUE, "") + &shape("rect", &place(150, 0, 50, 50), BLUE, "");
        for canvas in [place(0, 0, 200, 50), String::new()] {
            let all = read(&copy(&canvas, &two, &[]));
            assert_eq!((at_(&all[0]), at_(&all[1])), ([380.0, 245.0, 100.0, 50.0], [530.0, 245.0, 50.0, 50.0]));
        }
        // Yang lebih besar dari slidenya mengecil, dan jaraknya tetap sebanding.
        let big = read(&copy(&place(0, 0, 3840, 200), &shape("rect", &place(0, 0, 3840, 200), BLUE, ""), &[]));
        assert_eq!(at_(&big[0]), [0.0, 245.0, 960.0, 50.0]);
        // Slide 4:3 setinggi slide Tilik.
        let old = read(&copy(&place(0, 0, 720, 540), &shape("rect", &place(0, 0, 72, 54), BLUE, ""), &[]));
        assert_eq!(at_(&old[0]), [120.0, 0.0, 72.0, 54.0]);
        // Yang disalin dari luar slidenya tetap kelihatan.
        let away = read(&whole(&shape("rect", &place(-300, 0, 100, 50), BLUE, "")));
        assert_eq!(at_(&away[0]), [430.0, 245.0, 100.0, 50.0]);
    }
    #[test]
    fn pictures_charts_and_groups_come_along() {
        let png = {
            let mut out = Cursor::new(Vec::new());
            image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        let pic = format!(r#"<a:pic><a:nvPicPr><a:cNvPr id="4" name="p" descr="Logo"/><a:cNvPicPr/></a:nvPicPr><a:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></a:blipFill><a:spPr>{}<a:prstGeom prst="rect"/></a:spPr></a:pic>"#, place(10, 10, 80, 40));
        let group = format!(r#"<a:grpSp><a:nvGrpSpPr><a:cNvPr id="5" name="g"/><a:cNvGrpSpPr/></a:nvGrpSpPr><a:grpSpPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="1270000" cy="635000"/><a:chOff x="0" y="0"/><a:chExt cx="2540000" cy="1270000"/></a:xfrm></a:grpSpPr>{}{}</a:grpSp>"#, shape("rect", &place(0, 0, 100, 100), BLUE, ""), shape("ellipse", &place(100, 0, 100, 100), BLUE, ""));
        let frame = |id: &str, y: i64| format!(r#"<a:graphicFrame><a:nvGraphicFramePr><a:cNvPr id="6" name="c"/><a:cNvGraphicFramePr/></a:nvGraphicFramePr><a:graphic><a:graphicData uri="c"><c:chart xmlns:c="c" r:id="{id}"/></a:graphicData></a:graphic>{}</a:graphicFrame>"#, place(300, y, 300, 200));
        let chart = r#"<c:chartSpace xmlns:c="c" xmlns:a="a"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>A</c:v></c:pt><c:pt idx="1"><c:v>B</c:v></c:pt></c:strLit></c:cat><c:val><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>5</c:v></c:pt></c:numLit></c:val></c:ser><c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/></c:catAx><c:valAx><c:axId val="2"/></c:valAx></c:plotArea></c:chart></c:chartSpace>"#;
        let parts: [(&str, &[u8]); 2] = [("clipboard/media/image1.png", &png), ("clipboard/charts/chart1.xml", chart.as_bytes())];
        let v = objects(&Store::memory().unwrap(), &copy(&place(0, 0, 960, 540), &(pic + &group + &frame("rId3", 20) + &frame("rId9", 260)), &parts)).unwrap();
        let all = v["els"].as_array().unwrap();
        assert_eq!(all.iter().map(|e| e["t"].as_str().unwrap()).collect::<Vec<_>>(), ["pic", "box", "box", "pic", "hole"]);
        assert_eq!((at_(&all[0]), &all[0]["alt"]), ([10.0, 10.0, 80.0, 40.0], &json!("Logo")));
        assert_eq!((at_(&all[1]), at_(&all[2])), ([100.0, 100.0, 50.0, 50.0], [150.0, 100.0, 50.0, 50.0]));
        assert!(all[1]["g"].is_string() && all[1]["g"] == all[2]["g"]);
        // Grafik yang tidak terbaca meninggalkan tempat kosong, dan disebutkan.
        assert_eq!((&all[4]["want"], &v["left"]), (&json!("chart"), &json!({ "chart": 1 })));
    }
    #[test]
    fn what_cannot_be_read_is_refused() {
        let s = Store::memory().unwrap();
        let good = whole(&shape("rect", &place(0, 0, 100, 50), BLUE, ""));
        // Windows menambahkan sisa di belakangnya.
        assert_eq!(read(&[good.clone(), vec![0; 4096]].concat()).len(), 1);
        for bad in [Vec::new(), b"bukan zip".to_vec(), good[..good.len() / 2].to_vec(), whole(""), whole(&shape("rect", &place(0, 0, 0, 0), "", "<a:p><a:r><a:t>Halo</a:t></a:r></a:p>"))] {
            assert!(objects(&s, &bad).is_err());
        }
        // Kelompok yang sangat dalam tidak menghabiskan tumpukan.
        let deep = format!("{}{}{}", format!("<a:grpSp><a:grpSpPr>{}</a:grpSpPr>", place(0, 0, 9, 9)).repeat(500), shape("rect", &place(0, 0, 9, 9), BLUE, ""), "</a:grpSp>".repeat(500));
        assert!(objects(&s, &whole(&deep)).is_err());
    }
    #[test]
    fn linked_files_are_never_followed() {
        let pic = format!(r#"<a:pic><a:nvPicPr><a:cNvPr id="4" name="p"/></a:nvPicPr><a:blipFill><a:blip r:link="rId1" r:embed="rId8"/></a:blipFill><a:spPr>{}</a:spPr></a:pic>"#, place(10, 10, 80, 40));
        let v = objects(&Store::memory().unwrap(), &whole(&pic)).unwrap();
        assert_eq!((&v["els"][0]["t"], &v["left"]), (&json!("hole"), &json!({ "picture": 1 })));
    }
}
