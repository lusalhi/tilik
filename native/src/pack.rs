//! Presentasi dalam bentuk yang siap ditulis mesin jadi PowerPoint atau PDF. Angkanya sudah ditulis, warnanya sudah
//! dihitung, dan letaknya sudah tetap, jadi berkasnya sama dengan yang tampil di layar.
use crate::deck::{Dress, El, From, Kind, Layer, Link, Par, Sign, Slide, T, Told, kind_layers, layers, told};
use crate::graph::{drawing, graph, ink, strokes};
use crate::hue::{Rgb, Theme, hex, solid};
use crate::look::*;
use crate::model::Chart;
use crate::sketch::{Op, Side, Sketch};
use crate::slides::heading;
use crate::stage::{Got, NOTE, Skin, Stage, Type, element, lay, rows_of, sheet, slide, stamp};
use crate::table::Face;
use serde_json::{Value, json};
use std::rc::Rc;

/// Presentasi yang mau diekspor.
pub struct Pack<'a> {
    pub name: String,
    pub dress: &'a Dress,
    pub every: &'a [El],
    pub slides: Vec<&'a Slide>,
    /// Catatan pembicara ikut.
    pub notes: bool,
    /// Kapan datanya dibaca, kalau mau ditulis di tiap slide.
    pub stamp: Option<String>,
    pub chart: &'a dyn Fn(&Slide, &El) -> Got,
    pub live: &'a dyn Fn(&Slide, &Link) -> Option<String>,
    /// Nama kartu, untuk keterangan grafiknya.
    pub called: &'a dyn Fn(i64) -> String,
}
/// Lebar tulisan catatan di bawah slide PDF, dan ukuran hurufnya.
const NOTES: (f64, f64) = (499.0, 11.0);

impl Pack<'_> {
    fn on<X>(&self, s: &Slide, f: impl FnOnce(&Stage) -> X) -> X {
        f(&Stage { dress: self.dress, every: self.every, chart: &|e| (self.chart)(s, e), live: &|l| (self.live)(s, l), edit: false, hide: None })
    }
    fn title(&self, s: &Slide) -> String {
        s.els.iter().find(|e| is_title(e) && !e.ph).map(|e| told(&e.runs, |l| (self.live)(s, l)).s.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default()
    }

    pub fn pdf(&self) -> Value {
        let sheets: Vec<Value> = self.slides.iter().map(|s| {
            let mut g = self.on(s, |stage| slide(s, stage));
            if let Some(t) = &self.stamp {
                g.ops.extend(stamp(t, s, self.dress, self.every).0.ops);
            }
            let notes: Vec<String> = if self.notes { s.notes.trim().lines().flat_map(|l| wrap(l, NOTES.0, usize::MAX, 450, NOTES.1)).collect() } else { Vec::new() };
            json!({ "ops": strokes(&g), "title": self.title(s), "notes": notes })
        }).collect();
        json!({ "name": self.name, "form": "pdf", "sheets": sheets, "notes": self.notes })
    }

    pub fn pptx(&self) -> Value {
        let t = &self.dress.theme;
        let shared: Vec<El> = self.dress.every.iter().chain(self.every).cloned().collect();
        // Di slide, gambar dari template lebih dulu daripada yang dipasang di presentasinya sendiri.
        let blank = Kind::default();
        let master = self.kind(&shared, &blank, "bg");
        let kinds: Vec<Layout> = self.dress.kinds.iter().map(|k| self.kind(&shared, k, &k.back)).collect();
        let base = master.fixed.len();
        // Jenis slide yang gambar bersamanya persis sama dengan induknya tidak perlu menulisnya lagi.
        // Gambar bersama yang seharusnya di atas hiasan jenis slidenya juga harus ditulis, karena isi induknya selalu paling bawah.
        let own = |k: &Layout| base == 0 || k.shared == base && k.fixed.iter().filter(|x| x.shared).map(|x| &x.items).eq(master.fixed.iter().map(|x| &x.items))
            && k.fixed.iter().enumerate().all(|(i, x)| !x.shared || k.fixed[..i].iter().all(|o| o.shared || !meets(o.area, x.area)));
        let kinds_out: Vec<Value> = self.dress.kinds.iter().zip(&kinds).map(|(k, l)| {
            let keep = own(l);
            let items: Vec<&Value> = l.all.iter().filter(|x| !(keep && x.shared)).flat_map(|x| &x.items).collect();
            json!({ "name": k.name, "back": paint(t, &k.back), "items": items, "bare": !keep })
        }).collect();
        let slides: Vec<Value> = self.slides.iter().map(|s| {
            let i = self.dress.kinds.iter().position(|k| k.id == s.kind).or_else(|| self.dress.kinds.iter().position(|k| k.name == "Empty"));
            self.one(s, i.map(|i| (i, &self.dress.kinds[i], &kinds[i])))
        }).collect();
        let look = {
            let o = t.over("bg");
            let mut accents: Vec<Rgb> = Vec::new();
            for c in [t.p, t.s, t.x].into_iter().chain(t.extra.iter().copied()).chain(rows_of(&o, "p")) {
                if !accents.contains(&c) && accents.len() < 6 {
                    accents.push(c);
                }
            }
            let head = if t.font == SANS { "Hanken Grotesk ExtraBold" } else { &t.font };
            let body = if t.body == SANS { "Hanken Grotesk Medium" } else { &t.body };
            json!({ "name": self.dress.name, "bg": hex(t.bg), "ink": hex(t.ink), "soft": hex(t.soft), "sub": hex(t.sub), "link": hex(t.xt), "accents": accents.into_iter().map(hex).collect::<Vec<_>>(), "head": head, "body": body, "bold": heavy(t) })
        };
        let items: Vec<&Value> = master.fixed.iter().flat_map(|x| &x.items).collect();
        json!({ "name": self.name, "form": "pptx", "look": look, "master": { "name": self.dress.name, "back": paint(t, "bg"), "items": items }, "kinds": kinds_out, "slides": slides })
    }
    /// Satu jenis slide: gambarnya, dan tempat-tempat kosongnya.
    fn kind(&self, shared: &[El], k: &Kind, back: &str) -> Layout {
        let k = Kind { back: back.into(), ..k.clone() };
        let spots = spots(&k);
        self.on(&Slide::default(), |stage| {
            let mut all = Vec::new();
            for l in kind_layers(shared, &k) {
                let i = k.els.iter().position(|e| std::ptr::eq(e, l.el));
                let spot = i.and_then(|i| spots.iter().find(|s| s.0 == i)).map(|s| s.1);
                let items = match (l.el.t, spot) {
                    (T::Hole, Some(n)) => vec![at(l.el, json!({ "t": "hole", "want": l.el.want, "spot": n }))],
                    (T::Text, Some(n)) => text(&l, stage, Some(n), true).into_iter().collect(),
                    _ => self.items(&l, stage),
                };
                if !items.is_empty() {
                    all.push(Part { shared: l.from == From::Every, items, spot: spot.is_some(), area: room(l.el) });
                }
            }
            let fixed: Vec<Part> = all.iter().filter(|x| !x.spot).cloned().collect();
            Layout { shared: fixed.iter().filter(|x| x.shared).count(), fixed, all }
        })
    }
    fn one(&self, s: &Slide, kind: Option<(usize, &Kind, &Layout)>) -> Value {
        let t = &self.dress.theme;
        let spots = kind.map(|(_, k, _)| seats(k, s)).unwrap_or_default();
        let (mut parts, area): (Vec<Vec<Value>>, Vec<Room>) = self.on(s, |stage| layers(self.dress, self.every, s).iter().filter(|l| !l.el.blank() && l.el.solid() > 0.0).map(|l| {
            let e = l.el;
            let items = match e.t {
                T::Text => text(l, stage, spots.iter().find(|x| x.0 == e.id).map(|x| x.1).filter(|_| l.from == From::Slide), false).into_iter().collect(),
                _ => self.items(l, stage),
            };
            (items, room(e))
        }).unzip());
        // Yang sudah digambar jenis slidenya tidak ditulis lagi, asalkan tidak ada isi slide yang seharusnya ada di bawahnya.
        let fixed: &[Part] = kind.map_or(&[], |k| &k.2.fixed);
        let mut held: Vec<usize> = Vec::new();
        for x in fixed {
            if let Some(i) = (0..parts.len()).find(|i| !held.contains(i) && parts[*i] == x.items) {
                held.push(i);
            }
        }
        let free = |i: usize| (0..i).all(|j| held.contains(&j) || !meets(area[i], area[j]));
        let bare = held.len() < fixed.len() || held.windows(2).any(|w| w[0] > w[1]) || !held.iter().all(|i| free(*i));
        if !bare {
            held.sort_unstable();
            for i in held.into_iter().rev() {
                parts.remove(i);
            }
        }
        let mut items: Vec<Value> = parts.into_iter().flatten().collect();
        if let Some(t) = &self.stamp {
            let (mut g, [x, y, w, h]) = stamp(t, s, self.dress, self.every);
            g.ops.insert(0, Op::Turn { x: -x, y: -y, angle: 0.0 });
            items.push(drawing(&g, "Date of the data", "", x, y, w, h));
        }
        json!({ "name": "", "back": paint(t, &s.back), "items": items, "kind": kind.map_or(0, |k| k.0), "bare": bare && !fixed.is_empty(), "notes": if self.notes { s.notes.trim() } else { "" } })
    }
    /// Isi sebuah elemen selain tempat kosong.
    fn items(&self, l: &Layer, s: &Stage) -> Vec<Value> {
        let (e, t) = (l.el, &s.dress.theme);
        let edge = json!({ "form": e.form, "r": e.r, "shadow": e.shadow });
        match e.t {
            T::Text => text(l, s, None, false).into_iter().collect(),
            T::Box => vec![at(e, join(edge, json!({ "t": "shape", "name": "Shape", "paint": paint(t, if e.c.is_empty() { "p" } else { &e.c }) })))],
            T::Pic => e.pic.map(|id| at(e, join(edge, json!({ "t": "pic", "id": id })))).into_iter().collect(),
            T::Chart => match (s.chart)(e) {
                Got::Chart(c) => {
                    let skin = Skin::new(&t.over(l.below), &e.c);
                    let alt = if e.alt.is_empty() { e.card.map(|c| (self.called)(c)).unwrap_or_default() } else { e.alt.clone() };
                    let all = if matches!(c.opts.kind.as_str(), "table" | "pivot") && !c.res.rows.is_empty() { table(&c, e, &skin, &alt) } else { graph(&c, e.w, e.h, &skin, &alt).unwrap_or_else(|| vec![drawn(l, s, "Chart", &alt)]) };
                    all.into_iter().map(|mut i| {
                        (i["x"], i["y"]) = (json!(i["x"].as_f64().unwrap_or(0.0) + e.x), json!(i["y"].as_f64().unwrap_or(0.0) + e.y));
                        dim(e, &mut i);
                        i
                    }).collect()
                }
                Got::Wait => Vec::new(),
                Got::Fail(_) => vec![at(e, drawn(l, s, "Chart", ""))],
            },
            T::Art => vec![at(e, drawn(l, s, "Decoration", ""))],
            T::Hole => Vec::new(),
        }
    }
}

#[derive(Clone)]
struct Part {
    items: Vec<Value>,
    /// Tampil di semua slide.
    shared: bool,
    spot: bool,
    area: Room,
}
/// Kiri, atas, kanan, dan bawah.
type Room = (f64, f64, f64, f64);
fn room(e: &El) -> Room {
    (e.x, e.y, e.x + e.w, e.y + e.h)
}
fn meets(a: Room, b: Room) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}
struct Layout {
    all: Vec<Part>,
    /// Yang bukan tempat kosong, dan berapa di antaranya yang tampil di semua slide.
    fixed: Vec<Part>,
    shared: usize,
}

/// Judul slide, yang juga dipakai PowerPoint di daftar slidenya.
fn is_title(e: &El) -> bool {
    e.t == T::Text && e.f && !e.num && !(e.kit && e.hint.is_empty())
}
/// Nomor tiap tempat di jenis slide: 0 untuk judulnya. Tulisan bawaan jenis slide, misalnya nomor bagian, juga tempat yang bisa diisi.
fn spots(k: &Kind) -> Vec<(usize, u32)> {
    let title = k.els.iter().position(|e| !e.fix && e.ph && is_title(e));
    let mut n = 9;
    k.els.iter().enumerate().filter(|(_, e)| !e.fix && matches!(e.t, T::Text | T::Hole)).map(|(i, _)| {
        n += 1;
        (i, if title == Some(i) { 0 } else { n })
    }).collect()
}
/// Tempat yang diisi tiap tulisan di sebuah slide.
fn seats(k: &Kind, s: &Slide) -> Vec<(String, u32)> {
    let mut left: Vec<(&El, u32)> = spots(k).into_iter().map(|(i, n)| (&k.els[i], n)).filter(|x| x.0.t == T::Text).collect();
    s.els.iter().filter(|e| e.t == T::Text && (e.kit || !e.hint.is_empty())).filter_map(|e| {
        let i = left.iter().position(|(o, _)| o.hint == e.hint && o.f == e.f)?;
        Some((e.id.clone(), left.remove(i).1))
    }).collect()
}

fn join(mut a: Value, b: Value) -> Value {
    if let (Some(a), Value::Object(b)) = (a.as_object_mut(), b) {
        a.extend(b);
    }
    a
}
fn dim(e: &El, v: &mut Value) {
    if e.solid() < 1.0 {
        v["dim"] = json!(e.solid());
    }
}
fn at(e: &El, v: Value) -> Value {
    let mut v = join(v, json!({ "x": e.x, "y": e.y, "w": e.w, "h": e.h }));
    if v["alt"].as_str().unwrap_or_default().is_empty() {
        v["alt"] = json!(e.alt);
    }
    dim(e, &mut v);
    v
}
fn paint(t: &Theme, c: &str) -> Value {
    let (a, b) = t.paint(if c.is_empty() { "bg" } else { c });
    json!({ "a": hex(a), "b": b.map(hex) })
}
/// Yang tidak punya padanan di PowerPoint digambar sebagai bentuk.
fn drawn(l: &Layer, s: &Stage, name: &str, alt: &str) -> Value {
    let mut g = Sketch::default();
    element(&mut g, l, s);
    drawing(&g, name, alt, 0.0, 0.0, l.el.w, l.el.h)
}
/// Huruf judulnya perlu ditandai tebal. Yang lain tebalnya sudah dari hurufnya sendiri.
fn heavy(t: &Theme) -> bool {
    t.file.as_ref().map_or(t.weight >= 700 && t.font != SANS, |f| f.bold)
}
/// Tulisan. ask: contoh di jenis slide, jadi yang ditulis ajakannya.
fn text(l: &Layer, s: &Stage, spot: Option<u32>, ask: bool) -> Option<Value> {
    let (e, t) = (l.el, &s.dress.theme);
    let said = if ask && e.ph { Told::from(e.hint.as_str()) } else { told(&e.runs, s.live) };
    if said.s.trim().is_empty() {
        return None;
    }
    let lines = lay(e, &said, t);
    let Type { size, line, rise: (up, down), family, weight, .. } = &lines.face;
    // Arial punya sedikit jarak bawaan antar barisnya.
    let natural = if family == "Arial" { 1.149 } else { up + down };
    // PowerPoint menaruh baris pertamanya sedikit lebih tinggi kalau jarak barisnya dirapatkan.
    let y = e.y + ((line - up - down) / 2.0 + up - up * line / natural) * size;
    let side = match e.a.as_str() {
        "mid" => 1,
        "end" => 2,
        _ => 0,
    };
    // Dilebihkan sedikit supaya baris yang pas tidak turun karena pembulatan.
    let slack = 2.0;
    let mut v = json!({
        "t": "text", "x": e.x - [0.0, slack / 2.0, slack][side], "y": y, "w": e.w + slack, "h": if e.hint.is_empty() { lines.tall } else { e.h }, "s": said.s, "size": size,
        "bold": if e.f { heavy(t) } else { *weight >= 600 }, "head": e.f, "c": ink(solid(t.over(l.below).text(&e.c))), "a": side, "line": line / natural, "fit": !e.hint.is_empty(), "spot": spot,
    });
    if !said.looks.is_empty() || !e.li.is_empty() {
        let over = t.over(l.below);
        let mut at = 0;
        let pars: Vec<Value> = said.s.split('\n').enumerate().map(|(i, line)| {
            let (a, b) = (at, at + line.len());
            at = b + 1;
            let Par { k, lv } = e.li.get(i).copied().unwrap_or_default();
            let runs: Vec<Value> = said.cut(a, b).into_iter().map(|(p, q, look)| {
                let c = solid(over.text(if look.c.is_empty() { &e.c } else { &look.c }));
                json!({ "s": said.s[p..q], "b": if e.f { heavy(t) } else { lines.face.with(&look, false).weight >= 600 }, "i": look.i, "u": look.u, "c": ink(c) })
            }).collect();
            json!({ "li": match k { Sign::None => "", Sign::Dot => "dot", Sign::Num => "num" }, "lv": lv, "runs": runs })
        }).collect();
        (v["pars"], v["step"]) = (pars.into(), lines.step.into());
    }
    dim(e, &mut v);
    Some(v)
}
/// Tabel yang tetap tabel, dengan keterangan di bawahnya kalau tidak semua barisnya muat.
fn table(c: &Rc<Chart>, e: &El, skin: &Skin, alt: &str) -> Vec<Value> {
    let s = sheet(c, e.w, e.h);
    let cell = |k: usize, t: &str, weight: u16, color, bg: Option<_>, sign: &str, custom: bool| {
        let sign = match sign {
            "arrowUp" => "\u{25b2} ",
            "arrowDown" => "\u{25bc} ",
            _ => "",
        };
        let room = s.size[k] - s.pads[k].0 - s.pads[k].1 - wide(sign, weight, s.font);
        json!({ "s": format!("{sign}{}", clip(t, room.max(1.0), weight, s.font)), "bold": weight >= 600, "c": ink(if custom { color } else { skin.dye(color, true) }), "bg": bg.map(|b| ink(if custom { b } else { skin.dye(b, false) })) })
    };
    let (header, total) = (s.grid.header, s.grid.total);
    let head: Vec<Vec<Value>> = (0..s.grid.titles.first().map_or(0, Vec::len)).map(|l| s.grid.titles.iter().enumerate().map(|(k, t)| cell(k, &t[l], 600, header.ink, header.bg, "", header.bg.is_some())).collect()).collect();
    let mut rows: Vec<Vec<Value>> = s.grid.rows.iter().take(s.rows).map(|r| r.iter().enumerate().map(|(k, f): (usize, &Face)| cell(k, &f.text, if k == 0 { f.weight.max(650) } else { f.weight.max(500) }, f.ink, f.bg, f.sign, f.custom)).collect()).collect();
    if !s.grid.foot.is_empty() {
        rows.push(s.grid.foot.iter().enumerate().map(|(k, t)| cell(k, t, 700, total.ink, total.bg, "", total.bg.is_some())).collect());
    }
    let tall = s.head + s.line * rows.len() as f64;
    let mut out = vec![json!({ "t": "table", "x": 0.0, "y": 0.0, "w": e.w, "h": tall, "alt": alt, "table": {
        "cols": s.size, "pads": s.pads, "right": s.grid.right, "head": head, "rows": rows, "total": !s.grid.foot.is_empty(), "size": s.font, "top": s.head, "level": s.level, "line": s.line,
        "ink": ink(skin.dye(INK, false)), "edge": ink(skin.dye(EDGE, false)), "thin": ink(skin.dye(LINE, false)),
    } })];
    if !s.note.is_empty() {
        let mut g = Sketch::default();
        g.text(&s.note, 0.0, base(4.0, NOTE - 4.0, 13.0), 500, 13.0, INK2, Side::Left);
        skin.over(&mut g);
        out.push(drawing(&g, "Note", "", 0.0, tall, e.w, NOTE));
    }
    out
}
/// Nama berkasnya: nama presentasinya, atau judul slide pertamanya.
pub fn name_of(name: &str, slides: &[&Slide]) -> String {
    let all = [name.to_string(), slides.first().map(|s| heading(s)).unwrap_or_default()];
    all.into_iter().find(|n| !n.trim().is_empty()).unwrap_or_else(|| "Slides".into())
}
/// Banyaknya grafik yang ikut sebagai bentuk, karena jenisnya tidak ada di PowerPoint.
pub fn shaped(charts: &[Rc<Chart>]) -> usize {
    charts.iter().filter(|c| !crate::graph::native(c) && !matches!(c.opts.kind.as_str(), "table" | "pivot") && !c.res.rows.is_empty()).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deck::{Deck, Flair, Run};

    fn fill(s: &mut Slide) {
        for (i, e) in s.els.iter_mut().filter(|e| e.t == T::Text && e.ph).enumerate() {
            (e.ph, e.runs) = (false, vec![Run::word(&format!("Text {i}"))]);
        }
    }
    fn logo() -> El {
        El { id: "logo".into(), t: T::Pic, pic: Some(7), x: 860.0, y: 480.0, w: 70.0, h: 35.0, ..El::default() }
    }
    fn packed(d: &Dress, every: &[El], slides: &[Slide]) -> (Value, Value) {
        let p = Pack { name: "Sales".into(), dress: d, every, slides: slides.iter().collect(), notes: true, stamp: None, chart: &|_, _| Got::Wait, live: &|_, _| None, called: &|_| "Orders".into() };
        (p.pptx(), p.pdf())
    }
    fn items<'a>(v: &'a Value, k: &str) -> Vec<&'a Value> {
        v["items"].as_array().unwrap().iter().filter(|i| i["t"] == k).collect()
    }

    #[test]
    fn bullets_and_styled_words_are_sent_per_paragraph() {
        let d = Dress::tilik("nila");
        let plain = El { t: T::Text, w: 300.0, s: 20.0, runs: vec![Run::word("One\nTwo")], ..El::default() };
        let rich = El { runs: vec![Run::word("One "), Run::part("big", Flair { b: Some(true), i: true, c: "#ff0000".into(), ..Flair::default() }), Run::word("\nTwo")], li: vec![Par { k: Sign::Dot, lv: 0 }, Par { k: Sign::Num, lv: 1 }], ..plain.clone() };
        let (v, pdf) = packed(&d, &[], &[Slide { els: vec![plain, rich], ..Slide::default() }]);
        let all = items(&v["slides"][0], "text");
        assert!(all[0].get("pars").is_none());
        let pars = &all[1]["pars"];
        assert_eq!((pars[0]["li"].as_str(), pars[1]["li"].as_str(), pars[1]["lv"].as_u64(), all[1]["step"].as_f64()), (Some("dot"), Some("num"), Some(1), Some(29.0)));
        assert_eq!((pars[0]["runs"][0]["b"].as_bool(), &pars[0]["runs"][1]), (Some(false), &json!({ "s": "big", "b": true, "i": true, "u": false, "c": "#ff0000ff" })));
        let word = pdf["sheets"][0]["ops"].as_array().unwrap().iter().find(|o| o["s"] == "big").unwrap().clone();
        assert_eq!((word["i"].as_bool(), word["b"].as_u64(), word["font"].as_str()), (Some(true), Some(700), Some(SANS)));
    }

    #[test]
    fn a_slide_fills_the_spots_of_its_layout() {
        let (d, mut k) = (Dress::tilik("nila"), Deck::default());
        for kind in d.kinds.iter() {
            let mut s = k.slide(kind);
            fill(&mut s);
            let (v, _) = packed(&d, &[], &[s]);
            let at = d.kinds.iter().position(|o| o.id == kind.id).unwrap();
            assert_eq!((v["slides"][0]["kind"].as_u64(), v["kinds"][at]["name"].as_str()), (Some(at as u64), Some(kind.name.as_str())));
            let spots = |v: &Value| items(v, "text").iter().filter_map(|i| i["spot"].as_u64()).collect::<Vec<_>>();
            let (open, used) = (spots(&v["kinds"][at]), spots(&v["slides"][0]));
            let mut once = open.clone();
            once.sort_unstable();
            once.dedup();
            assert_eq!(once.len(), open.len(), "{}: {open:?}", kind.name);
            assert_eq!(used, open, "{}", kind.name);
            // Hiasan jenis slidenya cukup tertulis di tata letaknya.
            assert_eq!(v["slides"][0]["bare"], false, "{}", kind.name);
            assert!(items(&v["slides"][0], "shape").is_empty() && items(&v["slides"][0], "draw").is_empty(), "{}", kind.name);
        }
    }

    #[test]
    fn a_shared_picture_is_written_once_and_can_be_left_out() {
        let (d, mut k) = (Dress::tilik("nila"), Deck::default());
        let mut a = k.slide(d.kind("Chart").unwrap());
        fill(&mut a);
        let b = Slide { bare: true, ..a.clone() };
        let (v, _) = packed(&d, &[logo()], &[a.clone(), b]);
        assert_eq!((items(&v["master"], "pic").len(), items(&v["slides"][0], "pic").len(), v["slides"][0]["bare"].as_bool()), (1, 0, Some(false)));
        // Gambar milik presentasinya tetap tampil. Yang disembunyikan hanya yang dari template.
        let own = Dress { every: vec![logo()], ..d.clone() };
        let (w, _) = packed(&own, &[], &[a.clone(), Slide { bare: true, ..a.clone() }]);
        assert_eq!((items(&w["slides"][1], "pic").len(), w["slides"][0]["bare"].as_bool(), w["slides"][1]["bare"].as_bool()), (0, Some(false), Some(true)));
        // Yang di atas gambar bersama tetap di atasnya: gambarnya ditulis lagi kalau ada isi yang seharusnya di bawahnya.
        let mut over = a.clone();
        over.els.insert(0, El { id: "box".into(), t: T::Box, x: 800.0, y: 440.0, w: 160.0, h: 100.0, ..El::default() });
        let (x, pdf) = packed(&d, &[logo()], &[over]);
        let last = pdf["sheets"][0]["ops"].as_array().unwrap().iter().rposition(|o| o["k"] == "image");
        assert!(last.is_some());
        let names: Vec<&str> = x["slides"][0]["items"].as_array().unwrap().iter().map(|i| i["t"].as_str().unwrap()).collect();
        assert_eq!(names.contains(&"pic"), x["slides"][0]["bare"].as_bool().unwrap(), "{names:?}");
    }

    #[test]
    fn a_table_stays_a_table_when_only_its_peek_says_so() {
        let res: Rc<crate::data::Res> = Rc::new(serde_json::from_value(json!({ "cols": [{ "name": "c", "label": "City", "ty": "text", "role": "dim" }, { "name": "n", "label": "Orders", "ty": "int", "role": "metric" }], "rows": [["Solo", 4], ["Bali", 9]] })).unwrap());
        let of = |kind: &str| {
            let c = Rc::new(crate::model::chart(res.clone(), &crate::data::Card { viz: json!({ "type": kind }), ..Default::default() }, "isi"));
            let s = Slide { els: vec![El { t: T::Chart, card: Some(1), w: 400.0, h: 300.0, ..El::default() }], ..Slide::default() };
            let d = Dress::tilik("nila");
            let v = Pack { name: String::new(), dress: &d, every: &[], slides: vec![&s], notes: false, stamp: None, chart: &|_, _| Got::Chart(c.clone()), live: &|_, _| None, called: &|_| "Orders".into() }.pptx();
            v["slides"][0]["items"].as_array().unwrap().iter().map(|i| i["t"].as_str().unwrap().to_string()).collect::<Vec<_>>()
        };
        assert_eq!([of("table"), of("pivot"), of("gauge")], [["table"], ["table"], ["draw"]].map(|t| t.map(String::from).to_vec()));
        assert!(of("bar").contains(&"chart".into()));
    }

    #[test]
    fn styled_peek_bands_keep_their_colors_in_slide_exports() {
        let res = Rc::new(serde_json::from_value(json!({
            "cols": [{ "name": "city", "label": "City", "ty": "text", "role": "dim" }, { "name": "n", "label": "Orders", "ty": "int", "role": "metric" },
                     { "name": "fee", "ty": "int", "role": "raw" }, { "name": "cost", "ty": "int" }],
            "rows": [["Solo", 4, 8, 10], ["Bali", 9, 9, 14]]
        })).unwrap());
        let card = crate::data::Card {
            viz: json!({ "type": "table", "totalRow": true, "formats": {"cost": {"total": "average"}}, "numberColumn": "row", "headerColor": "#212c5f", "totalColor": "#ffc91b" }),
            ask: json!({ "query": { "aggs": [{ "fn": "count" }] } }),
            ..Default::default()
        };
        let c = Rc::new(crate::model::chart(res, &card, "orders"));
        let s = Slide { back: "p".into(), els: vec![El { t: T::Chart, card: Some(1), w: 650.0, h: 300.0, ..El::default() }], ..Slide::default() };
        let d = Dress::tilik("nila");
        let p = Pack { name: String::new(), dress: &d, every: &[], slides: vec![&s], notes: false, stamp: None, chart: &|_, _| Got::Chart(c.clone()), live: &|_, _| None, called: &|_| "Orders".into() };
        let pptx = p.pptx();
        let table = &items(&pptx["slides"][0], "table")[0]["table"];
        assert_eq!(table["head"][0][0], json!({ "s": "#", "bold": true, "bg": "#212c5fff", "c": "#ffffffff" }));
        assert_eq!(table["rows"][1][0]["s"], "2");
        assert_eq!(table["rows"][2][2], json!({ "s": "13", "bold": true, "bg": "#ffc91bff", "c": "#000000ff" }));
        assert_eq!(table["rows"][2][3]["s"], "17");
        assert_eq!(table["rows"][2][4]["s"], "12");
        let pdf = p.pdf();
        let ops = pdf["sheets"][0]["ops"].as_array().unwrap();
        assert!(ops.iter().any(|o| o["s"] == "#" && o["c"] == "#ffffffff"));
        assert!(ops.iter().any(|o| o["s"] == "17"));
        assert!(ops.iter().any(|o| o["s"] == "12"));
        assert!(ops.iter().any(|o| o["s"] == "13" && o["c"] == "#000000ff"));
    }

    #[test]
    fn split_tables_repeat_headers_and_finish_with_one_grand_total() {
        let rows: Vec<_> = (1..=28).map(|i| json!([format!("Branch {i}"), if i == 28 { 57 } else { 43 }])).collect();
        let res: Rc<crate::data::Res> = Rc::new(serde_json::from_value(json!({
            "cols": [{ "name": "branch", "label": "Branch", "ty": "text", "role": "dim" },
                     { "name": "sales", "label": "Sales", "ty": "int", "role": "metric" }],
            "rows": rows
        })).unwrap());
        let card = crate::data::Card {
            viz: json!({ "type": "table", "totalRow": true, "numberColumn": "row", "headerColor": "#212c5f", "totalColor": "#ffc91b" }),
            ask: json!({ "query": { "aggs": [{ "fn": "sum" }] } }),
            ..Default::default()
        };
        let chart = |e: &El| {
            let viz = crate::slides::viz_of(&card.viz, &e.viz);
            Rc::new(crate::model::chart(res.clone(), &crate::data::Card { viz, ..card.clone() }, "sales"))
        };
        let e = El { id: "sales".into(), t: T::Chart, card: Some(1), w: 912.0, h: 524.0, ..El::default() };
        let first = sheet(&chart(&e), e.w, e.h);
        assert_eq!(first.rows, 18);
        let mut deck = Deck::default();
        deck.slides.push(Slide { id: "start".into(), els: vec![e], ..Slide::default() });
        deck.split_table("start", "sales", first.grid.all, first.rows);
        let deck: Deck = serde_json::from_value(json!(deck)).unwrap();
        assert_eq!(deck.slides.len(), 2);
        assert_ne!(deck.slides[0].els[0].id, deck.slides[1].els[0].id);
        let d = Dress::tilik("nila");
        let pack = Pack { name: "Sales".into(), dress: &d, every: &[], slides: deck.slides.iter().collect(),
            notes: false, stamp: None, chart: &|_, e| Got::Chart(chart(e)), live: &|_, _| None, called: &|_| "Sales".into() };
        let (pptx, pdf) = (pack.pptx(), pack.pdf());
        for (i, range) in [1..=18, 19..=28].into_iter().enumerate() {
            let table = &items(&pptx["slides"][i], "table")[0]["table"];
            let ops = pdf["sheets"][i]["ops"].as_array().unwrap();
            let has = |s: &str| ops.iter().any(|o| o["s"] == s);
            assert!(has(&format!("Rows {}–{} of 28", range.start(), range.end())));
            assert_eq!(table["head"][0][0]["bg"], "#212c5fff");
            assert_eq!(table["total"], i == 1);
            assert_eq!(table["rows"].as_array().unwrap().len(), range.clone().count() + i);
            for (j, n) in range.enumerate() {
                assert_eq!(table["rows"][j][0]["s"], n.to_string());
                assert_eq!(table["rows"][j][1]["s"], format!("Branch {n}"));
                assert!(has(&format!("Branch {n}")));
            }
            assert_eq!(has("1,218"), i == 1);
            if i == 1 {
                assert_eq!(table["rows"][10][2]["s"], "1,218");
                assert_eq!(table["rows"][10][2]["bg"], "#ffc91bff");
            }
        }
    }

    #[test]
    fn titles_and_notes_go_along() {
        let (d, mut k) = (Dress::tilik("nila"), Deck::default());
        let mut s = k.slide(d.kind("Chart").unwrap());
        fill(&mut s);
        s.notes = " Say hello.\nThen wait. ".into();
        let title = s.els.iter().find(|e| is_title(e)).map(heading_of).unwrap();
        let (v, pdf) = packed(&d, &[], &[s.clone()]);
        assert_eq!((v["slides"][0]["notes"].as_str(), pdf["sheets"][0]["notes"].as_array().unwrap().len()), (Some("Say hello.\nThen wait."), 2));
        assert_eq!(pdf["sheets"][0]["title"], title);
        assert_eq!(name_of("", &[&s]), title);
        assert_eq!(name_of("Plan", &[&s]), "Plan");
        assert_eq!(name_of(" ", &[]), "Slides");
    }
    fn heading_of(e: &El) -> String {
        told(&e.runs, |_| None).s
    }

    #[test]
    fn colors_and_fonts_follow_the_template() {
        let d = Dress::tilik("nila");
        let (v, _) = packed(&d, &[], &[]);
        let look = &v["look"];
        assert_eq!((look["accents"].as_array().unwrap().len(), look["accents"][0].as_str()), (6, Some(hex(d.theme.p).as_str())));
        let plain = Dress { theme: d.theme.arial(), ..d.clone() };
        let (v, _) = packed(&plain, &[], &[]);
        assert_eq!((v["look"]["head"].as_str(), v["look"]["body"].as_str(), v["look"]["bold"].as_bool()), (Some("Arial"), Some("Arial"), Some(true)));
    }
}
