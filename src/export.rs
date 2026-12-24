//! Tulis hasil kueri sebagai CSV, JSON, atau Excel.
use crate::types::{Fail, OutCol, Res, Ty};
use chrono::NaiveDateTime;
use rust_xlsxwriter::{Color, Format, Workbook, Worksheet};
use serde_json::Value;

pub fn csv_line(cells: &[Value]) -> Vec<u8> {
    let mut w = csv::WriterBuilder::new().from_writer(vec![]);
    let row: Vec<String> = cells
        .iter()
        .map(|v| match v {
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            v => v.to_string(),
        })
        .collect();
    let _ = w.write_record(&row);
    w.into_inner().unwrap_or_default()
}

pub fn json_line(cols: &[OutCol], cells: &[Value], first: bool) -> Vec<u8> {
    let o: serde_json::Map<String, Value> = cols.iter().zip(cells).map(|(c, v)| (c.label.clone(), v.clone())).collect();
    let mut s = String::from(if first { "\n  " } else { ",\n  " });
    s.push_str(&Value::Object(o).to_string());
    s.into_bytes()
}

/// Batas baris Excel dikurangi satu baris judul.
pub const XLSX_ROWS: usize = 1_048_575;

pub struct Sheet {
    book: Workbook,
    cols: Vec<OutCol>,
    row: u32,
    width: Vec<usize>,
    date: Format,
    time: Format,
    percent: Format,
}

fn moment(s: &str) -> Option<(NaiveDateTime, bool)> {
    crate::query::dates::parse_moment(s)
}

impl Sheet {
    pub fn new(cols: &[OutCol]) -> Res<Sheet> {
        let mut book = Workbook::new();
        let head = Format::new().set_bold().set_background_color(Color::RGB(0xE6EAED));
        let ws = book.add_worksheet_with_low_memory().map_err(bad)?;
        ws.set_name("Result").map_err(bad)?;
        ws.set_freeze_panes(1, 0).map_err(bad)?;
        for (i, c) in cols.iter().enumerate() {
            ws.write_string_with_format(0, i as u16, &c.label, &head).map_err(bad)?;
        }
        Ok(Sheet {
            book,
            cols: cols.to_vec(),
            row: 1,
            width: cols.iter().map(|c| c.label.chars().count() + 2).collect(),
            date: Format::new().set_num_format("yyyy-mm-dd"),
            time: Format::new().set_num_format("yyyy-mm-dd hh:mm:ss"),
            percent: Format::new().set_num_format("0.0%"),
        })
    }

    fn sheet(&mut self) -> Res<&mut Worksheet> {
        self.book.worksheet_from_index(0).map_err(bad)
    }

    pub fn push(&mut self, cells: &[Value]) -> Res<()> {
        let (row, date, time) = (self.row, self.date.clone(), self.time.clone());
        let tys: Vec<Ty> = self.cols.iter().map(|c| c.ty).collect();
        let (percent, change) = (self.percent.clone(), self.cols.iter().map(|c| c.role == "change").collect::<Vec<_>>());
        if row < 200 {
            for (i, v) in cells.iter().enumerate() {
                let n = v.as_str().map(|s| s.chars().count()).unwrap_or_else(|| v.to_string().len());
                self.width[i] = self.width[i].max(n.min(60) + 2);
            }
        }
        let ws = self.sheet()?;
        for (i, v) in cells.iter().enumerate() {
            let c = i as u16;
            match v {
                Value::Null => continue,
                // Kolom perubahan berisi pecahan, jadi tampil sebagai persen.
                Value::Number(n) if change[i] => ws.write_number_with_format(row, c, n.as_f64().unwrap_or(0.0), &percent),
                Value::Number(n) => ws.write_number(row, c, n.as_f64().unwrap_or(0.0)),
                Value::Bool(b) => ws.write_boolean(row, c, *b),
                Value::String(s) => match (tys[i].is_temporal(), moment(s)) {
                    // Excel tidak mengenal tanggal sebelum 1900.
                    (true, Some((t, whole))) if chrono::Datelike::year(&t) >= 1900 => {
                        if whole { ws.write_datetime_with_format(row, c, t.date(), &date) } else { ws.write_datetime_with_format(row, c, t, &time) }
                    }
                    _ => ws.write_string(row, c, s.chars().take(32_767).collect::<String>()),
                },
                v => ws.write_string(row, c, v.to_string()),
            }
            .map_err(bad)?;
        }
        self.row += 1;
        Ok(())
    }

    pub fn finish(mut self) -> Res<Vec<u8>> {
        let width = self.width.clone();
        let ws = self.sheet()?;
        for (i, w) in width.iter().enumerate() {
            ws.set_column_width(i as u16, *w as f64).map_err(bad)?;
        }
        self.book.save_to_buffer().map_err(bad)
    }
}

fn bad(e: rust_xlsxwriter::XlsxError) -> Fail {
    Fail::with("The Excel file could not be created.", e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn excel_keeps_types_and_survives_a_round_trip() {
        let mut d = OutCol::plain("Tanggal", Ty::Date);
        d.label = "Tanggal".into();
        let mut s = Sheet::new(&[d, OutCol::plain("Nama", Ty::Text), OutCol::plain("Total", Ty::Float)]).unwrap();
        s.push(&[json!("2024-02-29"), json!("=1+1"), json!(12.5)]).unwrap();
        s.push(&[json!(null), json!("Kopi, \"Susu\""), json!(3)]).unwrap();
        let back = crate::import::read(s.finish().unwrap(), "h.xlsx").unwrap().remove(0);
        assert_eq!(back.head, ["Tanggal", "Nama", "Total"]);
        let kinds: Vec<_> = crate::import::plan(&back).iter().map(|c| c.kind).collect();
        assert_eq!(kinds, [crate::import::Kind::Date, crate::import::Kind::Text, crate::import::Kind::Number]);
        // Teks yang mirip rumus tetap teks, tidak dijalankan Excel.
        assert_eq!(back.rows[0][1], crate::import::Cell::Text("=1+1".into()));
    }

    #[test]
    fn excel_shows_changes_as_percent() {
        let mut c = OutCol::plain("Total change", Ty::Float);
        c.role = "change".into();
        let mut s = Sheet::new(&[OutCol::plain("Total", Ty::Float), c]).unwrap();
        s.push(&[json!(0.25), json!(-0.125)]).unwrap();
        let file = s.finish().unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&file)).unwrap();
        let mut part = |name: &str| std::io::read_to_string(zip.by_name(name).unwrap()).unwrap();
        let (sheet, styles) = (part("xl/worksheets/sheet1.xml"), part("xl/styles.xml"));
        let attr = |tag: &str, key: &str| tag.split_once(&format!(" {key}=\"")).and_then(|(_, t)| t.split_once('"')).map(|(v, _)| v.to_string());
        // Format angka sebuah sel, dicari lewat nomor gayanya.
        let format = |cell: &str| {
            let tag = sheet.split("<c ").find(|t| t.starts_with(&format!("r=\"{cell}\""))).unwrap();
            let style: usize = attr(tag, "s").map_or(0, |s| s.parse().unwrap());
            let xfs = styles.split_once("<cellXfs").unwrap().1;
            let id = attr(xfs.split("<xf").nth(style + 1).unwrap(), "numFmtId").unwrap();
            styles.split("<numFmt ").skip(1).map(|t| format!(" {t}")).find(|t| attr(t, "numFmtId").as_ref() == Some(&id)).and_then(|t| attr(&t, "formatCode"))
        };
        assert_eq!(format("B2").as_deref(), Some("0.0%"));
        assert_ne!(format("A2").as_deref(), Some("0.0%"));
        let back = crate::import::read(file, "h.xlsx").unwrap().remove(0);
        // Nilainya tetap pecahan, hanya tampilannya yang berubah.
        assert_eq!(back.rows[0], [crate::import::Cell::Num(0.25), crate::import::Cell::Num(-0.125)]);
    }

    #[test]
    fn csv_quotes_what_needs_quoting() {
        assert_eq!(csv_line(&[json!("a,b"), json!("c\"d"), json!(1.5), json!(null)]), b"\"a,b\",\"c\"\"d\",1.5,\n");
    }
}
