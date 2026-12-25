//! Susun gambar halaman menjadi satu berkas PDF berukuran A4.
use crate::types::{Fail, Res};
use png::{BitDepth, ColorType, Compression, Decoder, Encoder, Limits, Transformations};

const MARK: &[u8] = b"\x89PNG\r\n\x1a\n";
/// Lebar dan tinggi A4 dalam satuan PDF.
const A4: (f64, f64) = (595.28, 841.89);
/// Batas isi satu halaman setelah dibuka, dalam byte.
const LARGEST: usize = 256 << 20;

fn bad(e: impl std::fmt::Display) -> Fail {
    Fail::with("The PDF could not be made.", e)
}

/// Bagian-bagian sebuah PNG: jenis, isi, lalu sisanya.
fn part(b: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    let n = u32::from_be_bytes(b.get(..4)?.try_into().ok()?) as usize;
    let end = n.checked_add(8)?;
    Some((b.get(4..8)?, b.get(8..end)?, b.get(end.checked_add(4)?..)?))
}
/// Pisahkan gambar PNG yang dikirim bersambungan.
pub fn split(body: &[u8]) -> Res<Vec<&[u8]>> {
    let (mut out, mut left) = (vec![], body);
    while !left.is_empty() {
        let mut rest = left.strip_prefix(MARK).ok_or_else(|| Fail::new("That is not a PNG image."))?;
        loop {
            let (kind, _, after) = part(rest).ok_or_else(|| Fail::new("A page of the PDF did not arrive completely."))?;
            rest = after;
            if kind == b"IEND" {
                break;
            }
        }
        out.push(&left[..left.len() - rest.len()]);
        left = rest;
    }
    if out.is_empty() { Err(Fail::new("There is nothing to put in the PDF.")) } else { Ok(out) }
}

/// Isi gambar tanpa lapisan tembus pandang, dipadatkan dengan cara yang dimengerti PDF. Hasilnya lebar, tinggi, dan isinya.
fn flat(image: &[u8]) -> Res<(u32, u32, Vec<u8>)> {
    let mut d = Decoder::new_with_limits(std::io::Cursor::new(image), Limits { bytes: LARGEST });
    d.set_transformations(Transformations::normalize_to_color8());
    let mut r = d.read_info().map_err(bad)?;
    let size = r.output_buffer_size().filter(|n| *n <= LARGEST).ok_or_else(|| bad("a page is too large"))?;
    let mut raw = vec![0; size];
    let info = r.next_frame(&mut raw).map_err(bad)?;
    raw.truncate(info.buffer_size());
    let step = info.color_type.samples();
    let mut rgb = Vec::with_capacity(info.width as usize * info.height as usize * 3);
    for x in raw.chunks_exact(step) {
        let (color, seen) = if step % 2 == 0 { (&x[..step - 1], x[step - 1] as u32) } else { (x, 255) };
        // Yang tembus pandang jatuh di atas kertas putih.
        let on = |v: u8| ((v as u32 * seen + 255 * (255 - seen) + 127) / 255) as u8;
        rgb.extend(if color.len() == 1 { [on(color[0]); 3] } else { [on(color[0]), on(color[1]), on(color[2])] });
    }
    let mut made = vec![];
    let mut e = Encoder::new(&mut made, info.width, info.height);
    e.set_color(ColorType::Rgb);
    e.set_depth(BitDepth::Eight);
    e.set_compression(Compression::Balanced);
    let mut w = e.write_header().map_err(bad)?;
    w.write_image_data(&rgb).map_err(bad)?;
    w.finish().map_err(bad)?;
    let (mut data, mut rest) = (vec![], &made[MARK.len()..]);
    while let Some((kind, x, after)) = part(rest) {
        if kind == b"IDAT" {
            data.extend_from_slice(x);
        }
        rest = after;
    }
    Ok((info.width, info.height, data))
}

/// Satu halaman untuk tiap gambar. at: waktu di sini, untuk keterangan berkasnya.
pub fn make(title: &str, at: chrono::NaiveDateTime, pages: &[&[u8]]) -> Res<Vec<u8>> {
    let mut out: Vec<u8> = b"%PDF-1.5\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut spots = vec![];
    let mut add = |out: &mut Vec<u8>, head: String, stream: Option<&[u8]>| {
        spots.push(out.len());
        out.extend(format!("{} 0 obj\n{head}\n", spots.len()).bytes());
        if let Some(s) = stream {
            out.extend(b"stream\n");
            out.extend(s);
            out.extend(b"\nendstream\n");
        }
        out.extend(b"endobj\n");
    };
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 4 + i * 3)).collect();
    let words: String = title.encode_utf16().map(|c| format!("{c:04X}")).collect();
    add(&mut out, "<< /Type /Catalog /Pages 2 0 R /ViewerPreferences << /DisplayDocTitle true >> >>".into(), None);
    add(&mut out, format!("<< /Type /Pages /Count {} /Kids [{}] >>", pages.len(), kids.join(" ")), None);
    add(&mut out, format!("<< /Title <FEFF{words}> /Producer (Tilik {}) /CreationDate (D:{}) >>", env!("CARGO_PKG_VERSION"), at.format("%Y%m%d%H%M%S")), None);
    for (i, p) in pages.iter().enumerate() {
        let (w, h, data) = flat(p)?;
        let (pw, ph) = if w > h { (A4.1, A4.0) } else { A4 };
        // Seluruh gambarnya muat di kertas, menempel di tepi atas.
        let k = (pw / w as f64).min(ph / h as f64);
        let (iw, ih) = (w as f64 * k, h as f64 * k);
        let n = 4 + i * 3;
        add(&mut out, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw} {ph}] /Resources << /XObject << /P {} 0 R >> >> /Contents {} 0 R >>", n + 2, n + 1), None);
        let draw = format!("q {iw:.3} 0 0 {ih:.3} {:.3} {:.3} cm /P Do Q", (pw - iw) / 2.0, ph - ih);
        add(&mut out, format!("<< /Length {} >>", draw.len()), Some(draw.as_bytes()));
        add(&mut out, format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /DecodeParms << /Predictor 15 /Colors 3 /BitsPerComponent 8 /Columns {w} >> /Length {} >>", data.len()), Some(&data));
    }
    let (table, count) = (out.len(), spots.len() + 1);
    out.extend(format!("xref\n0 {count}\n0000000000 65535 f \n").bytes());
    for s in &spots {
        out.extend(format!("{s:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer\n<< /Size {count} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{table}\n%%EOF\n").bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(w: u32, h: u32, kind: ColorType, dot: &[u8]) -> Vec<u8> {
        let mut out = vec![];
        let mut e = Encoder::new(&mut out, w, h);
        e.set_color(kind);
        let mut x = e.write_header().unwrap();
        x.write_image_data(&dot.repeat((w * h) as usize)).unwrap();
        x.finish().unwrap();
        out
    }
    fn find(b: &[u8], what: &str) -> usize {
        b.windows(what.len()).position(|w| w == what.as_bytes()).unwrap_or_else(|| panic!("{what} is missing"))
    }

    #[test]
    fn pages_that_arrive_together_are_told_apart() {
        let (a, b) = (image(3, 2, ColorType::Rgba, &[1, 2, 3, 255]), image(2, 5, ColorType::Rgb, &[9, 8, 7]));
        let both = [a.clone(), b.clone()].concat();
        assert_eq!(split(&both).unwrap(), [&a[..], &b[..]]);
        assert!(split(b"").is_err() && split(b"GIF89a").is_err());
        // Yang terpotong di mana pun ditolak, tidak membuat Tilik berhenti.
        for n in 1..both.len() {
            assert_eq!(split(&both[..n]).is_ok(), n == a.len(), "{n}");
        }
    }

    #[test]
    fn every_object_is_where_the_table_says() {
        let (tall, wide) = (image(20, 28, ColorType::Rgba, &[255, 0, 0, 0]), image(28, 20, ColorType::Rgb, &[0, 0, 255]));
        let at = chrono::NaiveDate::from_ymd_opt(2026, 12, 25).unwrap().and_hms_opt(9, 5, 0).unwrap();
        let f = make("Penjualan \u{2013} (Q4)", at, &[&tall, &wide]).unwrap();
        assert!(f.starts_with(b"%PDF-1.5") && f.ends_with(b"%%EOF\n"));
        let tail = String::from_utf8_lossy(&f[find(&f, "startxref")..]).into_owned();
        let table: usize = tail.lines().nth(1).unwrap().parse().unwrap();
        let rows = String::from_utf8_lossy(&f[table..]).into_owned();
        let rows: Vec<&str> = rows.lines().skip(3).take_while(|l| l.ends_with(" n ")).collect();
        assert_eq!(rows.len(), 3 + 2 * 3);
        for (i, r) in rows.iter().enumerate() {
            let spot: usize = r[..10].parse().unwrap();
            assert!(f[spot..].starts_with(format!("{} 0 obj\n", i + 1).as_bytes()), "{r}");
        }
        find(&f, "/Count 2 /Kids [4 0 R 7 0 R]");
        find(&f, "[0 0 595.28 841.89]");
        find(&f, "[0 0 841.89 595.28]");
        // Tanda kurung di judul tidak merusak berkasnya.
        find(&f, "/Title <FEFF00500065006E");
        find(&f, "(D:20261225090500)");
    }

    #[test]
    fn what_is_see_through_becomes_white() {
        let made = |kind, dot: &[u8]| {
            let (w, h, data) = flat(&image(4, 3, kind, dot)).unwrap();
            // Dibungkus lagi sebagai PNG supaya isinya bisa dibaca.
            let mut png = vec![];
            let mut e = Encoder::new(&mut png, w, h);
            e.set_color(ColorType::Rgb);
            let mut x = e.write_header().unwrap();
            x.write_chunk(png::chunk::IDAT, &data).unwrap();
            drop(x);
            let mut r = Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
            let mut raw = vec![0; r.output_buffer_size().unwrap()];
            r.next_frame(&mut raw).unwrap();
            assert_eq!(raw.len(), 4 * 3 * 3);
            [raw[33], raw[34], raw[35]]
        };
        assert_eq!(made(ColorType::Rgba, &[10, 20, 30, 0]), [255; 3]);
        assert_eq!(made(ColorType::Rgba, &[10, 20, 30, 255]), [10, 20, 30]);
        assert_eq!(made(ColorType::Rgb, &[10, 20, 30]), [10, 20, 30]);
        assert_eq!(made(ColorType::Grayscale, &[90]), [90; 3]);
        assert_eq!(made(ColorType::GrayscaleAlpha, &[0, 128]), [127; 3]);
    }
}
