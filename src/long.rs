//! CSV yang terlalu besar untuk dimuat ke memori. Isinya dibaca sepotong demi sepotong, beberapa potong sekaligus,
//! dan dinilai dengan cara yang sama persis seperti berkas kecil.
use crate::import::{self, Cell, Kind, Pile, READ, Ready, Tally};
use crate::origin::{Found, Odd, STOPPED, Want, place};
use crate::types::{Fail, Res};
use csv::StringRecord;
use encoding_rs::{CoderResult, Decoder, Encoding, UTF_8, WINDOWS_1252};
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};

/// Di atas ini berkasnya dibaca bertahap. Di pengujian dibuat kecil, supaya jalurnya ikut teruji.
pub const LONG: u64 = if cfg!(test) { 2 << 10 } else { 16 << 20 };
/// Ukuran satu potong.
const PIECE: usize = if cfg!(test) { 256 } else { 4 << 20 };

pub fn is_long(name: &str, size: u64) -> bool {
    size > LONG && import::is_text(name)
}

/// Seberapa jauh berkasnya sudah dibaca, untuk ditampilkan.
#[derive(Default)]
pub struct Meter {
    done: AtomicU64,
    all: AtomicU64,
}
impl Meter {
    /// Antara 0 dan 1. None kalau tidak ada yang sedang dibaca.
    pub fn share(&self) -> Option<f64> {
        let all = self.all.load(Ordering::Relaxed);
        (all > 0).then(|| (self.done.load(Ordering::Relaxed) as f64 / all as f64).min(1.0))
    }
    fn begin(&self, all: u64) -> On<'_> {
        self.done.store(0, Ordering::Relaxed);
        self.all.store(all, Ordering::Relaxed);
        On(self)
    }
}
struct On<'a>(&'a Meter);
impl Drop for On<'_> {
    fn drop(&mut self) {
        self.0.all.store(0, Ordering::Relaxed);
    }
}

/// Isi berkas sebagai UTF-8, apa pun penulisan aslinya.
struct Text<'a> {
    file: std::fs::File,
    code: Decoder,
    /// Dinyalakan kalau isinya ternyata bukan UTF-8. None berarti huruf yang rusak cukup diganti tanda tanya.
    foreign: Option<&'a AtomicBool>,
    raw: Vec<u8>,
    at: usize,
    end: usize,
    last: bool,
    done: bool,
    /// Huruf yang sudah dibaca, tapi belum muat di ruang yang diberikan.
    kept: Vec<u8>,
    meter: &'a Meter,
}
impl Read for Text<'_> {
    /// Ruangnya bisa lebih sempit dari satu huruf, dan pengubah hurufnya tidak akan pernah maju di ruang sesempit itu.
    /// Jadi hurufnya ditampung dulu, lalu diserahkan sedikit demi sedikit.
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        const NARROW: usize = 16;
        if self.kept.is_empty() && out.len() >= NARROW {
            return self.fill(out);
        }
        if self.kept.is_empty() {
            let mut few = [0; NARROW];
            let n = self.fill(&mut few)?;
            self.kept.extend_from_slice(&few[..n]);
        }
        let n = out.len().min(self.kept.len());
        out[..n].copy_from_slice(&self.kept[..n]);
        self.kept.drain(..n);
        Ok(n)
    }
}
impl Text<'_> {
    fn fill(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while !self.done {
            if self.at == self.end && !self.last {
                self.end = self.file.read(&mut self.raw)?;
                self.at = 0;
                self.last = self.end == 0;
                self.meter.done.fetch_add(self.end as u64, Ordering::Relaxed);
            }
            let (how, read, wrote, bad) = self.code.decode_to_utf8(&self.raw[self.at..self.end], out, self.last);
            self.at += read;
            self.done = self.last && how == CoderResult::InputEmpty;
            if let Some(f) = self.foreign.filter(|_| bad) {
                f.store(true, Ordering::Relaxed);
                return Err(io::Error::new(io::ErrorKind::InvalidData, "not UTF-8"));
            }
            if wrote > 0 {
                return Ok(wrote);
            }
        }
        Ok(0)
    }
}

/// Cara membaca berkasnya: hurufnya dan pemisah kolomnya.
#[derive(Clone, Copy)]
struct Way {
    code: &'static Encoding,
    /// UTF-8 tanpa penanda hanya dugaan, jadi isinya diperiksa sambil dibaca.
    guess: bool,
    delimiter: u8,
}

fn cannot(e: impl std::fmt::Display) -> Fail {
    Fail::with("The CSV can't be read.", e)
}

fn text<'a>(path: &Path, code: &'static Encoding, foreign: Option<&'a AtomicBool>, meter: &'a Meter) -> Res<Text<'a>> {
    let file = std::fs::File::open(path).map_err(import::cannot_open)?;
    Ok(Text { file, code: code.new_decoder_with_bom_removal(), foreign, raw: vec![0; 256 << 10], at: 0, end: 0, last: false, done: false, kept: vec![], meter })
}

fn way(path: &Path) -> Res<Way> {
    let mut first = vec![];
    std::fs::File::open(path).map_err(import::cannot_open)?.take(4).read_to_end(&mut first).map_err(import::cannot_open)?;
    let mark = Encoding::for_bom(&first).map(|b| b.0);
    let code = mark.unwrap_or(UTF_8);
    let mut head = String::new();
    // Potongannya bisa berakhir di tengah huruf, tapi yang dicari hanya pemisahnya.
    let mut bytes = vec![];
    text(path, code, None, &Meter::default())?.take(1 << 20).read_to_end(&mut bytes).map_err(cannot)?;
    head.push_str(&String::from_utf8_lossy(&bytes));
    Ok(Way { code, guess: mark.is_none(), delimiter: import::delimiter(&head) })
}

type Lines<'a> = csv::Reader<Text<'a>>;

fn blank(r: &StringRecord) -> bool {
    r.iter().all(|c| c.trim().is_empty())
}

/// Buka berkasnya dan baca baris judulnya. None kalau tidak ada isinya.
fn open<'a>(path: &Path, way: Way, foreign: &'a AtomicBool, meter: &'a Meter) -> Res<Option<(Lines<'a>, StringRecord)>> {
    let from = text(path, way.code, way.guess.then_some(foreign), meter)?;
    let mut r = csv::ReaderBuilder::new().has_headers(false).flexible(true).delimiter(way.delimiter).buffer_capacity(256 << 10).from_reader(from);
    let mut head = StringRecord::new();
    while r.read_record(&mut head).map_err(cannot)? {
        if !blank(&head) {
            return Ok(Some((r, head)));
        }
    }
    Ok(None)
}

/// Olah sisa barisnya sepotong demi sepotong di beberapa utas, lalu serahkan hasilnya sesuai urutan di berkas.
fn pieces<T: Send>(mut lines: Lines<'_>, stop: &AtomicBool, work: impl Fn(Vec<StringRecord>) -> T + Sync, mut then: impl FnMut(T) -> Res<()>) -> Res<()> {
    let n = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4);
    // Antreannya terbatas, jadi yang membaca menunggu kalau yang menulis belum selesai.
    let (give, take) = mpsc::sync_channel::<(Vec<StringRecord>, mpsc::SyncSender<T>)>(n);
    let (queue, line) = mpsc::sync_channel::<Res<mpsc::Receiver<T>>>(n);
    let take = Arc::new(Mutex::new(take));
    std::thread::scope(|s| {
        for _ in 0..n {
            let (take, work) = (take.clone(), &work);
            s.spawn(move || loop {
                let next = take.lock().unwrap_or_else(|e| e.into_inner()).recv();
                let Ok((rows, back)) = next else { break };
                let _ = back.send(work(rows));
            });
        }
        drop(take);
        s.spawn(move || {
            let hand = |rows: Vec<StringRecord>| {
                let (back, got) = mpsc::sync_channel(1);
                queue.send(Ok(got)).is_ok() && give.send((rows, back)).is_ok()
            };
            let (mut rows, mut size, mut r) = (vec![], 0, StringRecord::new());
            loop {
                match lines.read_record(&mut r) {
                    Ok(true) if blank(&r) => {}
                    Ok(true) => {
                        size += r.as_slice().len() + 8 * r.len();
                        rows.push(std::mem::take(&mut r));
                        if size >= PIECE {
                            size = 0;
                            if !hand(std::mem::take(&mut rows)) {
                                return;
                            }
                        }
                    }
                    Ok(false) => break,
                    Err(e) => {
                        let _ = queue.send(Err(cannot(e)));
                        return;
                    }
                }
            }
            if !rows.is_empty() {
                hand(rows);
            }
        });
        let going = || if stop.load(Ordering::Relaxed) { Err(Fail::new(STOPPED)) } else { Ok(()) };
        // Kalau berhenti di tengah, antreannya ikut dilepas dan semua utas di atas selesai sendiri.
        for got in line {
            going()?;
            then(got?.recv().map_err(|_| Fail::new("This file can't be read."))?)?;
        }
        going()
    })
}

fn cell(r: &StringRecord, i: usize) -> Cell {
    r.get(i).map(str::trim).filter(|c| !c.is_empty()).map_or(Cell::Empty, |c| Cell::Text(c.into()))
}

/// Hasil melihat seluruh isi berkasnya sekali, tanpa menyimpannya.
pub struct Look {
    pub found: Found,
    /// Nama lembarnya, sama seperti CSV kecil: nama berkas tanpa ujungnya.
    pub name: String,
    pub head: Vec<String>,
    pub rows: usize,
    pub tally: Vec<Tally>,
    way: Way,
}

impl Look {
    pub fn new(found: &Found, stop: &AtomicBool, meter: &Meter) -> Res<Look> {
        let way = way(&found.path)?;
        let foreign = AtomicBool::new(false);
        match Look::by(found, way, &foreign, stop, meter) {
            // Bukan UTF-8 berarti hampir pasti ekspor Windows lama.
            Err(_) if foreign.load(Ordering::Relaxed) => Look::by(found, Way { code: WINDOWS_1252, guess: false, ..way }, &foreign, stop, meter),
            other => other,
        }
    }

    fn by(found: &Found, way: Way, foreign: &AtomicBool, stop: &AtomicBool, meter: &Meter) -> Res<Look> {
        let _on = meter.begin(found.size);
        let Some((lines, head)) = open(&found.path, way, foreign, meter)? else { return Err(Fail::new("The file is empty.")) };
        let mut all = vec![Tally::blank(0); head.len()];
        let mut rows = 0;
        // Cara baca yang sudah gugur di potongan sebelumnya tidak perlu dicoba lagi.
        let left: Mutex<Vec<Vec<Kind>>> = Mutex::default();
        let work = |b: Vec<StringRecord>| {
            let left = left.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let width = b.iter().map(StringRecord::len).max().unwrap_or(0);
            let of = |i: usize| {
                let cells: Vec<Cell> = b.iter().map(|r| cell(r, i)).collect();
                Tally::among(cells.iter(), left.get(i).map_or(&READ[..], Vec::as_slice))
            };
            (b.len(), (0..width).map(of).collect::<Vec<_>>())
        };
        pieces(lines, stop, work, |(n, got)| {
            all.resize_with(all.len().max(got.len()), || Tally::blank(rows));
            let mut got = got.into_iter();
            all.iter_mut().for_each(|t| t.join(got.next().unwrap_or_else(|| Tally::blank(n))));
            rows += n;
            *left.lock().unwrap_or_else(|e| e.into_inner()) = all.iter().map(|t| t.fits().to_vec()).collect();
            Ok(())
        })?;
        let name = Path::new(&found.name).file_stem().map_or_else(|| "Data".into(), |s| s.to_string_lossy().into_owned());
        Ok(Look { found: found.clone(), name, head: import::header(head.iter().map(|c| c.trim().to_string()).collect(), all.len()), rows, tally: all, way })
    }

    /// Berkasnya masih sama seperti waktu dilihat.
    pub fn fits(&self, f: &Found) -> bool {
        self.found.path == f.path && self.found.size == f.size && self.found.time == f.time
    }

    /// Tulis seluruh isinya ke tabel dengan susunan kolom ini. Hasilnya jumlah baris, dan isi yang tidak bisa dibaca.
    pub fn pour(&self, cols: &[Want], label: &str, pile: &mut Pile, stop: &AtomicBool, meter: &Meter) -> Res<(i64, Vec<Odd>)> {
        let _on = meter.begin(self.found.size);
        let kept: Vec<(&Want, Option<usize>, Kind)> = cols
            .iter()
            .filter(|w| w.kind != Kind::Skip)
            .map(|w| {
                let i = if w.file { None } else { place(&self.head, &w.from) };
                (w, i, i.map_or(w.kind, |i| self.tally[i].settle(w.kind)))
            })
            .collect();
        let names = import::unique_names(kept.iter().map(|k| k.0.name.as_str()));
        let foreign = AtomicBool::new(false);
        let Some((lines, _)) = open(&self.found.path, self.way, &foreign, meter)? else { return Err(Fail::new("The file is empty.")) };
        let kinds: Vec<Kind> = kept.iter().map(|k| k.2).collect();
        let work = |b: Vec<StringRecord>| {
            let mut bad: Vec<(usize, String)> = vec![(0, String::new()); kept.len()];
            let rows = b.iter().map(|r| {
                let one = |((w, i, kind), bad): (&(&Want, Option<usize>, Kind), &mut (usize, String))| match i {
                    None if w.file => Cell::Text(label.into()),
                    None => Cell::Empty,
                    Some(i) => {
                        let c = cell(r, *i);
                        import::convert(&c, *kind).unwrap_or_else(|| {
                            if bad.0 == 0 {
                                bad.1 = import::show(&c);
                            }
                            bad.0 += 1;
                            Cell::Empty
                        })
                    }
                };
                kept.iter().zip(&mut bad).map(one).collect()
            });
            (Ready::of(rows, &kinds), bad)
        };
        let (mut n, mut all) = (0, vec![(0, String::new()); kept.len()]);
        pieces(lines, stop, work, |(ready, bad)| {
            for (a, b) in all.iter_mut().zip(bad) {
                if a.0 == 0 {
                    a.1 = b.1;
                }
                a.0 += b.0;
            }
            n += ready.rows.len() as i64;
            pile.push(&names, ready)
        })?;
        if n == 0 {
            pile.push(&names, Ready::of(std::iter::empty(), &kinds))?;
        }
        let odd = kept.iter().zip(all).filter(|(_, b)| b.0 > 0).map(|((w, ..), (count, example))| Odd { name: w.name.clone(), kind: w.kind, count, example }).collect();
        Ok((n, odd))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(name: &str, bytes: &[u8]) -> (std::path::PathBuf, Res<Look>) {
        let p = std::env::temp_dir().join(format!("tilik-long-{name}-{}.csv", std::process::id()));
        std::fs::write(&p, bytes).unwrap();
        let l = Look::new(&Found::at(&p).unwrap(), &AtomicBool::new(false), &Meter::default());
        (p, l)
    }

    /// Ruang bacanya boleh sesempit apa pun, dan batasnya boleh jatuh di tengah huruf.
    #[test]
    fn a_letter_that_does_not_fit_waits_for_more_room() {
        let s = "a;é;’;😀;b\r\n".repeat(30);
        let wide = |le: bool| [0xFEFFu16].into_iter().chain(s.encode_utf16()).flat_map(|u| if le { u.to_le_bytes() } else { u.to_be_bytes() }).collect::<Vec<u8>>();
        let old = "a;é;’;b\r\n".repeat(30);
        let p = std::env::temp_dir().join(format!("tilik-long-narrow-{}.csv", std::process::id()));
        for (code, bytes, want) in [
            (UTF_8, s.clone().into_bytes(), &s),
            (encoding_rs::UTF_16LE, wide(true), &s),
            (encoding_rs::UTF_16BE, wide(false), &s),
            (WINDOWS_1252, WINDOWS_1252.encode(&old).0.into_owned(), &old),
        ] {
            std::fs::write(&p, bytes).unwrap();
            for room in (1..=20).chain([4096]) {
                let (meter, mut got, mut out) = (Meter::default(), vec![], vec![0; room]);
                let mut t = text(&p, code, None, &meter).unwrap();
                loop {
                    let n = t.read(&mut out).unwrap();
                    if n == 0 {
                        break;
                    }
                    got.extend_from_slice(&out[..n]);
                }
                assert!(got == want.as_bytes(), "{} {room}", code.name());
            }
            // Yang mencari pemisahnya berhenti di 1 MiB, di huruf mana pun itu.
            for cut in 0..want.len().min(40) {
                let (meter, mut got) = (Meter::default(), vec![]);
                text(&p, code, None, &meter).unwrap().take(cut as u64).read_to_end(&mut got).unwrap();
                assert!(got == want.as_bytes()[..cut], "{} {cut}", code.name());
            }
        }
        std::fs::remove_file(p).unwrap();
    }

    /// Dibaca bertahap atau sekaligus, penilaian kolomnya harus sama persis.
    #[test]
    fn a_long_file_is_judged_like_a_short_one() {
        let many = |head: &str, row: &dyn Fn(usize) -> String| std::iter::once(head.to_string()).chain((0..400).map(row)).collect::<Vec<_>>().join("\r\n");
        let wide = |le: bool, s: &str| [0xFEFFu16].into_iter().chain(s.encode_utf16()).flat_map(|u| if le { u.to_le_bytes() } else { u.to_be_bytes() }).collect::<Vec<u8>>();
        let plain = many("Kota;Harga; Tanggal ;;Kode;Lunas;Catatan", &|i| {
            // Baris kosong, isi beberapa baris dalam kutip, dan kolom yang baru muncul di tengah.
            match i {
                77 => String::new(),
                78 => " ; ;".into(),
                200 => "Medan;1.500;31/12/2025;x;007;ya;\"dua\r\nbaris; ada titik koma\";lebih".into(),
                _ => format!("Kota {i};{}.{:03};{:02}/{:02}/2025;;{i:05};{};é", i % 90 + 1, i, i % 28 + 1, i % 12 + 1, if i % 3 == 0 { "ya" } else { "tidak" }),
            }
        });
        let old: Vec<u8> = plain.chars().map(|c| c as u32 as u8).collect();
        let files: [(&str, Vec<u8>); 7] = [
            ("utf8", plain.clone().into_bytes()),
            ("mark", [&[0xEF, 0xBB, 0xBF], plain.as_bytes()].concat()),
            ("old", old),
            ("le", wide(true, &plain)),
            ("be", wide(false, &plain)),
            // Jenisnya baru ketahuan di akhir.
            ("late", (many("a,b,c", &|i| format!("{i},{}.5,2025-01-{:02}", i, i % 28 + 1)) + "\nx,\"1,234.5\",\n").into_bytes()),
            ("mixed", many("n\tt", &|i| if i < 390 { format!("{i}.000\t2025-01-01 10:{:02}", i % 60) } else { "1.234,5\t2025-01-01".into() }).into_bytes()),
        ];
        for (name, bytes) in files {
            let (p, l) = look(name, &bytes);
            let (l, s) = (l.unwrap(), import::read(bytes, &p.file_name().unwrap().to_string_lossy()).unwrap().remove(0));
            assert_eq!((&l.name, &l.head, l.rows), (&s.name, &s.head, s.rows.len()), "{name}");
            let told = |p: Vec<import::ColPlan>| serde_json::to_value(p).unwrap();
            assert_eq!(told(l.tally.iter().cloned().zip(&l.head).map(|(t, h)| t.plan(h)).collect()), told(import::plan(&s)), "{name}");
            // Cara baca yang sudah diatur juga disesuaikan dengan aturan yang sama.
            for i in 0..s.head.len() {
                for k in [Kind::Number, Kind::NumberDot, Kind::NumberComma, Kind::NumberEach, Kind::Date, Kind::DateDmy, Kind::DateMdy, Kind::Bool, Kind::Text, Kind::Skip] {
                    assert_eq!(l.tally[i].settle(k), import::settle(&s, i, k).0, "{name} {i} {k:?}");
                }
            }
            std::fs::remove_file(p).unwrap();
        }
        let (p, l) = look("empty", b" \n , \n\n");
        assert_eq!(l.err().unwrap().message, "The file is empty.");
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn a_long_file_can_be_stopped_and_says_how_far_it_is() {
        let (p, l) = look("stop", ("a,b\n".to_string() + &"1,2\n".repeat(4000)).as_bytes());
        let found = l.unwrap().found;
        assert_eq!(Look::new(&found, &AtomicBool::new(true), &Meter::default()).err().unwrap().message, STOPPED);
        let m = Meter::default();
        let on = m.begin(200);
        m.done.fetch_add(50, Ordering::Relaxed);
        assert_eq!(m.share(), Some(0.25));
        drop(on);
        assert_eq!(m.share(), None);
        // Yang menulis gagal di tengah jalan: semua utas tetap selesai.
        let (stop, foreign) = (AtomicBool::new(false), AtomicBool::new(false));
        let (lines, _) = open(&p, way(&p).unwrap(), &foreign, &m).unwrap().unwrap();
        let mut n = 0;
        assert_eq!(pieces(lines, &stop, |b| b.len(), |_| { n += 1; if n == 3 { Err(Fail::new("full")) } else { Ok(()) } }).unwrap_err().message, "full");
        std::fs::remove_file(p).unwrap();
    }
}
