//! Simpan hanya sel yang terisi karena letak kolomnya bisa berjauhan.
//! Susunan kolom baru pasti sesudah baris terakhir dibaca.
use super::{Cell, Sheet, Tally, header, show};
use crate::types::{Fail, Res};
use calamine::{Data, DataRef, Reader, Sheets, open_workbook_auto_from_rs};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, BufWriter, Cursor, Write};
use std::path::Path;
use tempfile::NamedTempFile;

type Row = Vec<(usize, Cell)>;
const BATCH: usize = if cfg!(test) { 1024 } else { 4 << 20 };

pub(super) struct Spool {
    file: NamedTempFile,
    columns: Vec<usize>,
    pub(super) tally: Vec<Tally>,
    pub(super) count: usize,
}

impl Spool {
    pub(super) fn batches(&self, mut visit: impl FnMut(&[Vec<Cell>]) -> Res<()>) -> Res<()> {
        let mut reader = BufReader::new(self.file.reopen()?);
        let mut batch = vec![];
        let mut count = 0;
        let mut line = vec![];
        while reader.read_until(b'\n', &mut line)? > 0 {
            let rows: Vec<Row> = serde_json::from_slice(&line)?;
            line.clear();
            for row in rows {
                batch.push(dense(row, &self.columns));
                count += 1;
                if batch.len() * self.columns.len() >= BATCH / size_of::<Cell>() {
                    visit(&batch)?;
                    batch.clear();
                }
            }
            if !batch.is_empty() {
                visit(&batch)?;
                batch.clear();
            }
        }
        if count != self.count {
            return Err(Fail::new("The temporary copy is incomplete. Upload the file again."));
        }
        Ok(())
    }
}

fn dense(row: Row, columns: &[usize]) -> Vec<Cell> {
    let mut cells = vec![Cell::Empty; columns.len()];
    for (i, c) in row {
        cells[columns.binary_search(&i).unwrap()] = c;
    }
    cells
}

#[derive(Default)]
struct Builder {
    first: Option<u32>,
    sample: Vec<Row>,
    head: Option<Row>,
    rows: Vec<Row>,
    bytes: usize,
    tally: BTreeMap<usize, Tally>,
    count: usize,
    file: Option<BufWriter<NamedTempFile>>,
}

impl Builder {
    fn row(&mut self, index: u32, mut row: Row) -> Res<()> {
        row.sort_unstable_by_key(|(i, _)| *i);
        if row.windows(2).any(|pair| pair[0].0 == pair[1].0) {
            return Err(bad("The same cell appears twice."));
        }
        let first = *self.first.get_or_insert(index);
        if self.head.is_none() && index - first < 50 {
            if !row.is_empty() {
                self.sample.push(row);
            }
            return Ok(());
        }
        if self.head.is_none() {
            self.choose_header()?;
        }
        if self.head.is_some() && !row.is_empty() {
            self.push(row)?;
        }
        Ok(())
    }

    // Judul laporan dilewati. Pilih baris pertama yang terisi setidaknya 60% dari yang terlebar.
    fn choose_header(&mut self) -> Res<()> {
        let sample = std::mem::take(&mut self.sample);
        let Some(widest) = sample.iter().map(Vec::len).max() else { return Ok(()) };
        let mut rows = sample.into_iter().skip_while(|r| r.len() * 10 < widest * 6);
        self.head = rows.next();
        for row in rows {
            self.push(row)?;
        }
        Ok(())
    }

    fn push(&mut self, row: Row) -> Res<()> {
        self.bytes += size_of::<Row>() + row.capacity() * size_of::<(usize, Cell)>();
        for (_, c) in &row {
            if let Cell::Text(t) = c {
                self.bytes += t.len();
            }
        }
        self.rows.push(row);
        if self.bytes >= BATCH {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Res<()> {
        if self.file.is_none() {
            self.file = Some(BufWriter::new(NamedTempFile::new()?));
        }
        let file = self.file.as_mut().unwrap();
        serde_json::to_writer(&mut *file, &self.rows)?;
        file.write_all(b"\n")?;
        let mut values = BTreeMap::<usize, Vec<&Cell>>::new();
        for row in &self.rows {
            for (i, c) in row {
                values.entry(*i).or_default().push(c);
            }
        }
        for i in values.keys() {
            self.tally.entry(*i).or_insert_with(|| Tally::blank(self.count));
        }
        for (i, t) in &mut self.tally {
            let cells = values.remove(i).unwrap_or_default();
            let mut part = Tally::among(cells.iter().copied(), t.fits());
            part.blanks += self.rows.len() - cells.len();
            t.join(part);
        }
        self.count += self.rows.len();
        self.rows.clear();
        self.bytes = 0;
        Ok(())
    }

    fn finish(mut self, name: String) -> Res<Option<Sheet>> {
        self.choose_header()?;
        let Some(head) = self.head.take() else { return Ok(None) };
        for (i, _) in &head {
            self.tally.entry(*i).or_insert_with(|| Tally::blank(self.count));
        }
        if self.file.is_none() {
            for row in &self.rows {
                for (i, _) in row {
                    self.tally.entry(*i).or_insert_with(|| Tally::blank(0));
                }
            }
        }
        // Baris yang jarang terisi bisa jauh lebih besar sesudah dirapatkan.
        if !self.rows.is_empty() && (self.file.is_some() || self.rows.len() * self.tally.len() >= BATCH / size_of::<Cell>()) {
            self.flush()?;
        }
        let columns: Vec<_> = self.tally.keys().copied().collect();
        let head = header(dense(head, &columns).iter().map(show).collect(), columns.len());
        let rows = self.rows.into_iter().map(|r| dense(r, &columns)).collect();
        let spool = match self.file {
            Some(file) => Some(Spool {
                file: file.into_inner().map_err(|e| e.into_error())?,
                count: self.count,
                columns,
                tally: self.tally.into_values().collect(),
            }),
            None => None,
        };
        Ok(Some(Sheet { name, head, rows, spool }))
    }
}

fn cell(c: Data) -> Cell {
    match c {
        Data::Empty | Data::Error(_) => Cell::Empty,
        Data::String(s) if s.trim().is_empty() => Cell::Empty,
        Data::String(s) => Cell::Text(s.trim().to_string()),
        Data::Int(n) => Cell::Int(n),
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 9e15 => Cell::Int(f as i64),
        Data::Float(f) => Cell::Num(f),
        Data::Bool(b) => Cell::Bool(b),
        Data::DateTime(d) => d.as_datetime().map(Cell::Moment).unwrap_or_else(|| Cell::Num(d.as_f64())),
        Data::DateTimeIso(s) => crate::query::dates::parse_moment(&s).map(|m| Cell::Moment(m.0)).unwrap_or(Cell::Text(s)),
        other => Cell::Text(other.to_string()),
    }
}

fn bad(e: impl std::fmt::Display) -> Fail {
    Fail::with("The Excel file can't be read. If it has a password, remove it first.", e)
}

fn stream<'a, E: std::fmt::Display>(mut next: impl FnMut() -> Result<Option<calamine::Cell<DataRef<'a>>>, E>) -> Res<Builder> {
    let mut sheet = Builder::default();
    let mut current = None;
    let mut row = vec![];
    while let Some(c) = next().map_err(bad)? {
        if matches!(c.get_value(), DataRef::Empty) {
            continue;
        }
        let (r, col) = c.get_position();
        if let Some(previous) = current
            && previous != r
        {
            if previous > r {
                return Err(bad("Rows are out of order."));
            }
            sheet.row(previous, std::mem::take(&mut row))?;
        }
        current = Some(r);
        let value = cell(c.get_value().clone().into());
        if value != Cell::Empty {
            row.push((col as usize, value));
        }
    }
    if let Some(r) = current {
        sheet.row(r, row)?;
    }
    Ok(sheet)
}

pub(super) fn read(bytes: Vec<u8>) -> Res<Vec<Sheet>> {
    sheets(open_workbook_auto_from_rs(Cursor::new(bytes::Bytes::from(bytes))).map_err(bad)?)
}

pub fn read_file(path: &Path) -> Res<Vec<Sheet>> {
    match calamine::open_workbook_auto(path) {
        Ok(book) => sheets(book),
        Err(calamine::Error::Io(e)) => Err(super::cannot_open(e)),
        // Berkas lokal kadang diberi akhiran yang salah. Kenali isinya seperti saat diunggah.
        Err(_) if super::is_excel(&path.to_string_lossy()) => read(std::fs::read(path).map_err(super::cannot_open)?),
        Err(e) => Err(bad(e)),
    }
}

fn sheets<R: std::io::Read + std::io::Seek>(mut book: Sheets<R>) -> Res<Vec<Sheet>> {
    let mut out = vec![];
    for name in book.sheet_names() {
        let sheet = match &mut book {
            Sheets::Xlsx(x) => {
                let mut reader = match x.worksheet_cells_reader(&name) {
                    Err(calamine::XlsxError::NotAWorksheet(_)) => continue,
                    other => other.map_err(bad)?,
                };
                stream(|| reader.next_cell())?
            }
            Sheets::Xlsb(x) => {
                let mut reader = x.worksheet_cells_reader(&name).map_err(bad)?;
                stream(|| reader.next_cell())?
            }
            _ => {
                let Ok(range) = book.worksheet_range(&name) else { continue };
                let mut sheet = Builder::default();
                for (i, row) in range.rows().enumerate() {
                    let cells = row.iter().cloned().map(cell).enumerate().filter(|(_, c)| *c != Cell::Empty);
                    sheet.row(i as u32, cells.collect())?;
                }
                sheet
            }
        };
        if let Some(s) = sheet.finish(name)? {
            out.push(s);
        }
    }
    if out.is_empty() { Err(Fail::new("None of the sheets contain data.")) } else { Ok(out) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_batches_fail_and_the_copy_is_removed_on_drop() {
        let mut builder = Builder::default();
        builder.row(0, vec![(0, Cell::Text("Value".into()))]).unwrap();
        for i in 1..101 {
            builder.row(i, vec![(0, Cell::Int(i.into()))]).unwrap();
        }
        let sheet = builder.finish("Data".into()).unwrap().unwrap();
        let file = &sheet.spool.as_ref().unwrap().file;
        let path = file.path().to_owned();
        file.as_file().set_len(0).unwrap();
        assert!(sheet.batches(|_| Ok(())).is_err());
        drop(sheet);
        assert!(!path.exists());
    }
}
