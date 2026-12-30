//! Perkiraan seberat apa sebuah ekspor, sebelum dibuat. Dipakai untuk kiriman tamu: beberapa huruf saja bisa jadi ribuan huruf di berkasnya,
//! dan yang menanggungnya komputer pemilik presentasi. Hitungannya kira-kira banyaknya bita yang dipakai selama berkasnya disusun.
use super::{Ask, Graph, Item, Op, Page, Table, Text, Word};

/// Paling banyak bagian dalam satu kiriman, yaitu kurung bukanya, dan seberat apa yang masih dibuatkan.
pub const PARTS: usize = 400_000;
pub const HEFT: usize = 400 << 20;

/// Yang lama dibuat, bukan yang besar: bayangan digambar dulu jadi gambar yang kabur, dan tiap halaman atau grafik jadi beberapa berkas sendiri.
const SHADE: usize = 400_000;
const CHART: usize = 150_000;
const PAGE: usize = 60_000;
const ARC: usize = 3000;
/// Satu huruf di PDF, setelah letaknya disusun.
const GLYPH: usize = 150;
/// Satu huruf di berkas PowerPoint, setelah tandanya diganti.
const LETTER: usize = 8;

fn word(t: &Word) -> usize {
    1500 + GLYPH * t.s.len()
}
fn stroke(op: &Op) -> usize {
    match op {
        // "H1 1 1" saja sudah tiga garis, dan satu lengkung bisa jadi puluhan kurva.
        Op::Fill { d, .. } | Op::Stroke { d, .. } | Op::Cut { d } | Op::Blend { d, .. } => 1000 + 40 * d.len() + ARC * d.bytes().filter(|c| c.eq_ignore_ascii_case(&b'a')).count(),
        Op::Text(t) => word(t),
        Op::Lift => SHADE,
        _ => 2000,
    }
}
fn text(t: &Text) -> usize {
    // Tiap barisnya jadi satu paragraf.
    let plain = t.s.lines().count() * 1000 + t.s.len() * LETTER;
    let rich: usize = t.pars.iter().map(|p| 500 + p.runs.iter().map(|r| 500 + r.s.len() * LETTER).sum::<usize>()).sum();
    1500 + plain + rich
}
fn table(t: &Table) -> usize {
    1500 + t.cols.len() * 50 + t.head.iter().chain(&t.rows).map(|r| 50 + r.iter().map(|c| 1000 + c.s.len() * LETTER).sum::<usize>()).sum::<usize>()
}
fn graph(g: &Graph) -> usize {
    // Nama kategorinya ditulis lagi di tiap deret.
    let cats: usize = g.cats.iter().map(|c| 60 + c.len() * LETTER).sum();
    let n = g.series.len();
    let own: usize = g.series.iter().map(|s| {
        let spots: usize = s.spots.iter().map(|p| 1500 + (p.say.as_ref().map_or(0, |t| t.len() * 60) + p.more.len() * LETTER)).sum();
        3000 + cats + (s.v.len() + s.at.len()) * 120 + (s.name.len() + s.code.len()) * LETTER + spots
    }).sum();
    // Lembar Excelnya, dan mencari kolom tiap deret melihat semua deret sebelumnya.
    CHART + own + n * n
}
fn page(p: &Page) -> usize {
    let items: usize = p.items.iter().map(|i| match i {
        Item::Text { text: t, .. } => text(t),
        Item::Table { table: t, .. } => table(t),
        Item::Chart { graph: g, .. } => graph(g),
        Item::Draw { ops, .. } => 1500 + ops.iter().map(stroke).sum::<usize>(),
        Item::Shape { .. } | Item::Pic { .. } | Item::Hole { .. } => 1500,
    }).sum();
    PAGE + items + p.notes.lines().count() * 300 + p.notes.len() * LETTER
}
impl Ask {
    pub fn heft(&self) -> usize {
        let pages: usize = self.kinds.iter().chain(&self.slides).chain([&self.master]).map(page).sum();
        let sheets: usize = self.sheets.iter().map(|s| PAGE + s.ops.iter().map(stroke).sum::<usize>() + s.notes.iter().map(|l| 1500 + GLYPH * l.len()).sum::<usize>()).sum();
        pages + sheets
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn heft(v: Value) -> usize {
        serde_json::from_value::<Ask>(v).unwrap().heft()
    }

    #[test]
    fn small_requests_for_huge_files_are_heavy() {
        let many = |v: Value, n: usize| Value::from(vec![v; n]);
        let slide = |item: Value| json!({ "form": "pptx", "slides": [{ "items": [item] }] });
        let chart = |series: usize, cats: usize| slide(json!({ "t": "chart", "graph": { "series": many(json!({}), series), "cats": many(json!("a"), cats) } }));
        // Slide biasa: beberapa grafik, tabel, dan tulisan.
        assert!(heft(json!({ "slides": many(json!({ "items": [chart(6, 60)["slides"][0]["items"][0], { "t": "text", "s": "Halo\n".repeat(20) }, { "t": "table", "table": { "cols": [1, 2, 3], "rows": many(json!([{}, {}, {}]), 20) } }] }), 200) })) < HEFT / 2);
        // Nama kategori ditulis lagi di tiap deret, dan tiap baris jadi satu paragraf.
        assert!(heft(chart(3000, 3000)) > HEFT && heft(chart(25_000, 0)) > HEFT);
        assert!(heft(slide(json!({ "t": "text", "s": "\n".repeat(500_000) }))) > HEFT);
        // Tiap halaman dan tiap grafik jadi berkas sendiri.
        assert!(heft(json!({ "slides": many(json!({}), 10_000) })) > HEFT && heft(json!({ "slides": [{ "items": many(json!({ "t": "chart", "graph": {} }), 3000) }] })) > HEFT);
        for op in [json!({ "k": "lift" }), json!({ "k": "fill", "d": "M0 0H1 1 1 1".repeat(500), "c": "#000000" }), json!({ "k": "fill", "d": "a9 9 0 0 1 9 9".repeat(50), "c": "#000000" }), json!({ "k": "text", "s": "a".repeat(1000) })] {
            assert!(heft(json!({ "form": "pdf", "sheets": [{ "ops": many(op.clone(), 3000) }] })) > HEFT, "{op}");
        }
    }
}
