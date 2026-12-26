//! Bawaan Tilik untuk slide: enam template, dua belas jenis slide, dan hiasannya.
use crate::deck::{El, Kind, Run, T};
use crate::hue::{HEADS, Look, Rgb, Theme, hex, read};
use crate::look::SANS;

/// Template bawaan, menurut urutan tampilnya.
pub const THEMES: [&str; 6] = ["nila", "bata", "pandan", "kunyit", "malam", "kertas"];

pub fn theme_name(id: &str) -> &'static str {
    match id {
        "bata" => "Bata",
        "pandan" => "Pandan",
        "kunyit" => "Kunyit",
        "malam" => "Malam",
        "kertas" => "Kertas",
        _ => "Nila",
    }
}
/// Warnanya dipilih satu per satu, bukan dihitung, supaya tiap template punya wataknya sendiri.
pub fn theme(id: &str) -> Option<Theme> {
    // Latar, tulisan, tulisan pendamping, garis, utama, di atasnya, kedua, di atasnya, aksen, di atasnya, aksen untuk tulisan, lembut, di atasnya.
    let (c, font) = match id {
        "nila" => ("ffffff 17191c 5d6268 dfe3e6 4355c9 ffffff f2b632 17191c cb4621 ffffff b83c1a d5daf5 17191c", 0),
        "bata" => ("ffffff 2b110a 73564d ecdcd5 a8331a ffffff ffb59c 2b110a 174a5c ffffff 174a5c f6d8cc 2b110a", 1),
        "pandan" => ("f4faf0 10291c 4c6656 d3e3d3 0f5a3c ffffff c6e05a 10291c e2552f 10160f b23a18 cfe6d2 10291c", 2),
        "kunyit" => ("ffd447 201800 5c4800 e5b92c 201800 ffd447 ffffff 201800 d13a1f ffffff a02308 f3bd1f 201800", 3),
        "malam" => ("0f1226 f1f3ff a7aed0 2b3157 8796ff 0b0e20 ffb95e 0b0e20 ff7a66 0b0e20 ff8d7b 39417a f1f3ff", 4),
        "kertas" => ("ffffff 111315 5c6166 dcdfe1 111315 ffffff d3d7da 111315 d8321c ffffff c02812 c3c8cc 111315", 5),
        _ => return None,
    };
    let mut all = c.split(' ').filter_map(|c| read(&format!("#{c}")));
    let mut next = || all.next().unwrap_or_default();
    let (name, weight, by, up, down) = HEADS[font];
    Some(Theme {
        bg: next(), ink: next(), sub: next(), line: next(), p: next(), onp: next(), s: next(), ons: next(), x: next(), onx: next(), xt: next(), soft: next(), onsoft: next(),
        extra: Vec::new(), file: None, turn: 0, font: name.into(), weight, by, rise: (up, down), body: SANS.into(), sits: (1.0, 0.303),
    })
}
/// Titik awal template sendiri yang dibuat dari sebuah tema.
pub fn look_of(t: &Theme) -> Look {
    Look { p: hex(t.p), s: hex(t.s), x: hex(t.x), bg: hex(t.bg), ink: hex(t.ink), extra: t.extra.iter().map(|c: &Rgb| hex(*c)).collect(), font: t.font.clone(), file: t.file.clone() }
}

/// Satu bentuk hiasan: kiri, atas, lebar, tinggi, warnanya, dan lengkung tiap sudutnya (persen lebar dan tinggi).
pub type Part = (f64, f64, f64, f64, &'static str, [f64; 4]);
const FLAT: [f64; 4] = [0.0; 4];
/// Seperempat lingkaran dengan sudut di kiri atas.
const FAN: [f64; 4] = [100.0, 0.0, 0.0, 0.0];

const COVER: [Part; 24] = [
    (0.0, 0.0, 180.0, 180.0, "s", FLAT),
    (18.0, 18.0, 144.0, 144.0, "onp", [50.0; 4]), (38.0, 38.0, 104.0, 104.0, "ons", [50.0; 4]), (142.0, 78.0, 34.0, 24.0, "onp", [0.0, 50.0, 50.0, 0.0]),
    (204.0, 110.0, 40.0, 70.0, "onp", FLAT), (250.0, 70.0, 40.0, 110.0, "onp", FLAT), (296.0, 24.0, 40.0, 156.0, "s", FLAT),
    (360.0, 0.0, 180.0, 180.0, "x", [0.0, 0.0, 0.0, 100.0]),
    (0.0, 180.0, 180.0, 180.0, "soft", FAN),
    (180.0, 180.0, 180.0, 180.0, "x", FLAT), (180.0, 180.0, 90.0, 180.0, "onx", [0.0, 100.0, 100.0, 0.0]), (270.0, 180.0, 90.0, 180.0, "onx", [0.0, 100.0, 100.0, 0.0]),
    (360.0, 180.0, 180.0, 180.0, "s", FLAT), (360.0, 180.0, 180.0, 180.0, "ons", [0.0, 100.0, 0.0, 100.0]),
    (0.0, 360.0, 180.0, 180.0, "onp", FLAT), (0.0, 360.0, 180.0, 90.0, "p", [0.0, 0.0, 100.0, 100.0]), (0.0, 450.0, 180.0, 90.0, "x", [0.0, 0.0, 100.0, 100.0]),
    (180.0, 360.0, 180.0, 180.0, "soft", FLAT),
    (198.0, 378.0, 144.0, 144.0, "p", [50.0; 4]), (218.0, 398.0, 104.0, 104.0, "s", [50.0; 4]), (322.0, 438.0, 34.0, 24.0, "p", [0.0, 50.0, 50.0, 0.0]),
    (384.0, 484.0, 40.0, 56.0, "s", FLAT), (430.0, 440.0, 40.0, 100.0, "onp", FLAT), (476.0, 392.0, 40.0, 148.0, "onp", FLAT),
];
const SECTION: [Part; 2] = [(0.0, 0.0, 360.0, 360.0, "x", FAN), (180.0, 180.0, 180.0, 180.0, "ons", FAN)];
const NUMBER: [Part; 2] = [(0.0, 0.0, 180.0, 180.0, "s", FAN), (80.0, 80.0, 100.0, 100.0, "ons", FAN)];
const QUARTER: [Part; 1] = [(0.0, 0.0, 120.0, 120.0, "x", FAN)];
/// Hiasan menurut namanya: ukuran aslinya, dan bentuk-bentuknya.
pub fn art(name: &str) -> (f64, &'static [Part]) {
    match name {
        "section" => (360.0, &SECTION),
        "number" => (180.0, &NUMBER),
        "quarter" => (120.0, &QUARTER),
        _ => (540.0, &COVER),
    }
}

/// Tempat kosong untuk tulisan. `hint` tampil samar sampai diisi.
fn ph(x: f64, y: f64, w: f64, h: f64, s: f64, hint: &str) -> El {
    El { t: T::Text, x, y, w, h, s, hint: hint.into(), ph: true, ..El::default() }
}
fn head(w: f64) -> El {
    El { f: true, ..ph(48.0, 40.0, w, 46.0, 40.0, "Write the main point") }
}
fn hole(x: f64, y: f64, w: f64, h: f64, want: &str) -> El {
    El { t: T::Hole, x, y, w, h, want: want.into(), ..El::default() }
}
fn shape(x: f64, y: f64, w: f64, h: f64, c: &str) -> El {
    El { t: T::Box, x, y, w, h, c: c.into(), ..El::default() }
}
fn deco(x: f64, y: f64, w: f64, name: &str) -> El {
    El { t: T::Art, x, y, w, h: w, art: name.into(), ..El::default() }
}
fn on(c: &str, e: El) -> El {
    El { c: c.into(), ..e }
}
fn big(e: El) -> El {
    El { f: true, ..e }
}
fn bold(b: u16, e: El) -> El {
    El { b, ..e }
}

/// Jenis slide bawaan. Urutannya sama dengan di galeri.
pub const KINDS: [&str; 12] = ["Cover", "Section", "Chart", "Chart and text", "Two charts", "Table", "Big number", "Four numbers", "Points", "Picture and text", "One sentence", "Empty"];

pub fn kinds() -> Vec<Kind> {
    KINDS.iter().map(|name| {
        let (back, els) = parts(name);
        let els = els.into_iter().enumerate().map(|(i, e)| El { id: format!("k{i}"), ..e }).collect();
        Kind { id: name.to_string(), name: name.to_string(), back: back.into(), els }
    }).collect()
}
fn parts(name: &str) -> (&'static str, Vec<El>) {
    match name {
        "Cover" => ("p", vec![
            on("onp", big(ph(48.0, 104.0, 350.0, 150.0, 72.0, "Write a title"))),
            on("onp", bold(600, ph(48.0, 276.0, 330.0, 88.0, 22.0, "Team or branches"))),
            deco(420.0, 0.0, 540.0, "cover"),
        ]),
        "Section" => ("s", vec![
            El { runs: vec![Run::word("1")], ph: false, hint: String::new(), ..on("ons", big(ph(44.0, 56.0, 220.0, 170.0, 168.0, ""))) },
            on("ons", big(ph(48.0, 262.0, 500.0, 140.0, 60.0, "Write a title"))),
            deco(600.0, 180.0, 360.0, "section"),
        ]),
        "Chart" => ("bg", vec![head(864.0), on("sub", ph(48.0, 96.0, 760.0, 28.0, 20.0, "Add a short note")), hole(48.0, 152.0, 864.0, 338.0, "chart")]),
        "Chart and text" => ("bg", vec![head(864.0), hole(48.0, 120.0, 560.0, 370.0, "chart"), bold(500, ph(644.0, 124.0, 268.0, 366.0, 24.0, "Write what the chart means"))]),
        "Two charts" => ("bg", vec![
            head(864.0),
            bold(650, ph(48.0, 108.0, 420.0, 28.0, 20.0, "First chart")), hole(48.0, 148.0, 420.0, 342.0, "chart"),
            bold(650, ph(492.0, 108.0, 420.0, 28.0, 20.0, "Second chart")), hole(492.0, 148.0, 420.0, 342.0, "chart"),
        ]),
        "Table" => ("bg", vec![head(864.0), hole(48.0, 108.0, 864.0, 382.0, "table")]),
        "Big number" => ("x", vec![
            on("onx", big(El { num: true, tag: 1, ..ph(40.0, 56.0, 880.0, 220.0, 212.0, "123") })),
            on("onx", big(El { tag: 1, ..ph(48.0, 322.0, 600.0, 104.0, 40.0, "Write what it means") })),
            deco(780.0, 360.0, 180.0, "number"),
        ]),
        "Four numbers" => ("bg", [(0.0, 0.0, "p", "onp"), (480.0, 0.0, "s", "ons"), (0.0, 270.0, "soft", "onsoft"), (480.0, 270.0, "x", "onx")].into_iter().enumerate().flat_map(|(i, (x, y, c, o))| {
            let tag = i as u8 + 1;
            [
                shape(x, y, 480.0, 270.0, c),
                on(o, bold(600, El { tag, ..ph(x + 40.0, y + 38.0, 400.0, 30.0, 22.0, "Name") })),
                on(o, big(El { num: true, tag, ..ph(x + 40.0, y + 98.0, 420.0, 72.0, 62.0, "123") })),
                on(o, ph(x + 40.0, y + 192.0, 400.0, 28.0, 20.0, "Add a short note")),
            ]
        }).collect()),
        "Points" => ("s", [
            shape(0.0, 0.0, 336.0, 540.0, "p"),
            on("onp", big(ph(40.0, 48.0, 280.0, 180.0, 46.0, "Write a title"))),
            deco(216.0, 420.0, 120.0, "quarter"),
        ].into_iter().chain([(70.0, "1"), (226.0, "2"), (382.0, "3")].into_iter().flat_map(|(y, no)| [
            El { runs: vec![Run::word(no)], ph: false, hint: String::new(), ..on("ons", big(ph(408.0, y - 8.0, 60.0, 60.0, 56.0, ""))) },
            on("ons", bold(600, ph(478.0, y, 434.0, 80.0, 26.0, "Write a point"))),
        ])).collect()),
        "Picture and text" => ("bg", vec![hole(0.0, 0.0, 480.0, 540.0, "picture"), big(ph(528.0, 120.0, 384.0, 100.0, 44.0, "Write a title")), ph(528.0, 244.0, 384.0, 220.0, 22.0, "Write the story")]),
        "One sentence" => ("p", vec![on("onp", big(ph(96.0, 136.0, 768.0, 260.0, 64.0, "Write one sentence worth remembering"))), shape(96.0, 96.0, 72.0, 12.0, "s")]),
        _ => ("bg", Vec::new()),
    }
}

/// Tempat kosong yang bisa dipasang di jenis slide buatan sendiri.
pub fn spots() -> [(&'static str, El); 6] {
    [
        ("Title", big(ph(48.0, 40.0, 600.0, 46.0, 40.0, "Write a title"))),
        ("Text", ph(330.0, 240.0, 300.0, 60.0, 22.0, "Write here")),
        ("Number", big(El { num: true, ..ph(280.0, 200.0, 400.0, 110.0, 100.0, "123") })),
        ("Chart", hole(230.0, 130.0, 500.0, 280.0, "chart")),
        ("Table", hole(180.0, 120.0, 600.0, 340.0, "table")),
        ("Picture", hole(340.0, 160.0, 280.0, 210.0, "picture")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_stays_on_the_slide() {
        let all = kinds();
        assert_eq!(all.len(), 12);
        for k in &all {
            for e in &k.els {
                assert!(e.x >= 0.0 && e.y >= 0.0 && e.x + e.w <= 960.0 && e.y + e.h <= 540.0, "{} {:?}", k.name, e);
            }
        }
        assert!(all[11].els.is_empty());
        assert_eq!(all[7].els.iter().filter(|e| e.num).count(), 4);
    }

    #[test]
    fn built_in_templates_are_complete() {
        for id in THEMES {
            assert_eq!(theme(id).unwrap().onsoft.len(), 3);
            assert!(!theme_name(id).is_empty());
        }
        assert!(theme("lain").is_none());
        assert_eq!(look_of(&theme("nila").unwrap()).p, "#4355c9");
    }
}
