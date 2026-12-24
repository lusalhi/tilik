//! Masa sebelumnya yang dibandingkan dengan masa yang sedang dilihat.
use super::dates::{Range, UNITS, floor, fmt, shift};
use super::sql::WeekStart;
use crate::types::{Fail, Res};
use chrono::{Datelike, Duration, NaiveDateTime, NaiveTime};
use serde::Serialize;

/// Jarak ke masa pembanding. Panjang bulan mengikuti kalender, sisanya selalu sama.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gap {
    Months(i64),
    Days(i64),
    Minutes(i64),
}

impl Gap {
    fn one(unit: &str) -> Option<Gap> {
        Some(match unit {
            "minute" => Gap::Minutes(1),
            "hour" => Gap::Minutes(60),
            "day" => Gap::Days(1),
            "week" => Gap::Days(7),
            "month" => Gap::Months(1),
            "quarter" => Gap::Months(3),
            "year" => Gap::Months(12),
            _ => return None,
        })
    }

    pub fn parts(self) -> (&'static str, i64) {
        match self {
            Gap::Months(n) => ("month", n),
            Gap::Days(n) => ("day", n),
            Gap::Minutes(n) => ("minute", n),
        }
    }

    fn back(self, t: NaiveDateTime) -> Option<NaiveDateTime> {
        let (unit, n) = self.parts();
        shift(t, unit, -n)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Past {
    /// Rentang pembandingnya. Kalau masa yang dilihat belum selesai, ujungnya dipotong di titik yang sama.
    pub range: Range,
    /// Masa yang dilihat tidak punya awal atau akhir, jadi baris yang hanya ada di masa lalu tidak ditampilkan.
    pub open: bool,
    /// Masa yang dilihat masih berjalan.
    pub partial: bool,
    gap: Gap,
    days: i64,
}

impl Past {
    /// Jarak untuk satu satuan kelompok. Hari dan minggu tidak bisa digeser sekian bulan karena panjang bulan
    /// berbeda, jadi keduanya disejajarkan dari hari pertamanya.
    pub fn step(&self, bucket: Option<&str>) -> Gap {
        match self.gap {
            Gap::Months(_) if !matches!(bucket, Some("month" | "quarter" | "year")) => Gap::Days(self.days),
            g => g,
        }
    }
}

/// Keterangan pembanding untuk antarmuka. `to` tidak termasuk, sama seperti rentang di SQL.
#[derive(Clone, Debug, Serialize)]
pub struct Versus {
    pub how: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    pub open: bool,
    pub partial: bool,
    /// Jarak sebuah titik ke titik pembandingnya.
    pub unit: &'static str,
    pub n: i64,
}

impl Versus {
    pub fn new(how: &str, p: &Past, bucket: Option<&str>) -> Versus {
        let (unit, n) = p.step(bucket).parts();
        Versus { how: how.into(), from: p.range.from.map(fmt), to: p.range.to.map(fmt), open: p.open, partial: p.partial, unit, n }
    }
}

/// Satuan terhalus dari kelompok waktu. Kelompok tanggal tanpa satuan dianggap per hari.
pub fn finest<'a>(buckets: &[Option<&'a str>]) -> Option<&'a str> {
    let rank = |b: &str| UNITS.iter().position(|u| *u == b);
    buckets.iter().map(|b| b.unwrap_or("day")).filter(|b| rank(b).is_some()).min_by_key(|b| rank(b))
}

/// Cari masa pembanding untuk rentang `r`:
/// `period` rentang yang sama panjang tepat sebelumnya, `step` satu satuan kelompok sebelumnya, `year` setahun sebelumnya.
/// `buckets` satuan kelompok pada kolom waktu yang sama. `whole`: kolomnya tidak punya jam.
/// `None` berarti belum ada yang bisa dibandingkan.
pub fn look_back(how: &str, r: Range, buckets: &[Option<&str>], whole: bool, now: NaiveDateTime) -> Res<Option<Past>> {
    let far = || Fail::new("The date is out of range.");
    let midnight = |t: NaiveDateTime| t.time() == NaiveTime::MIN;
    let today = floor(now, "day", WeekStart::Monday).ok_or_else(far)?;
    let (mut from, mut to) = (r.from, r.to);
    let gap = match how {
        "period" => {
            // "Sejak tanggal sekian" berakhir hari ini.
            let (Some(a), b) = (from, to.unwrap_or(today + Duration::days(1))) else { return Ok(None) };
            if b <= a {
                return Ok(None);
            }
            (from, to) = (Some(a), Some(b));
            let first = |t: NaiveDateTime| midnight(t) && t.day() == 1;
            if first(a) && first(b) {
                Gap::Months((b.year() - a.year()) as i64 * 12 + b.month() as i64 - a.month() as i64)
            } else if whole || (midnight(a) && midnight(b)) {
                Gap::Days(((b - a).num_seconds() + 86_399) / 86_400)
            } else {
                Gap::Minutes(((b - a).num_seconds() + 59) / 60)
            }
        }
        "step" => match finest(buckets).and_then(Gap::one) {
            Some(g) => g,
            None => return Ok(None),
        },
        "year" => Gap::Months(12),
        _ => return Err(Fail::new("Unknown comparison.")),
    };
    let anchor = from.unwrap_or(today);
    let days = (anchor - gap.back(anchor).ok_or_else(far)?).num_days();
    let mut p = Past { range: Range { from: None, to: None }, open: from.is_none() || to.is_none(), partial: false, gap, days };
    let by_day = buckets.iter().any(|b| p.step(*b) != gap);
    let back = |t: NaiveDateTime| gap.back(t).ok_or_else(far);
    let by_days = |t: NaiveDateTime| Gap::Days(days).back(t).ok_or_else(far);

    p.range.from = from.map(back).transpose()?;
    p.range.to = to.map(back).transpose()?;
    let cut = |p: &mut Past, t: NaiveDateTime| p.range.to = Some(p.range.to.map_or(t, |x| x.min(t)));
    // Tanggal 29 sampai 31 tidak punya pasangan di bulan yang lebih pendek.
    if let Some(t) = to.filter(|_| by_day) {
        cut(&mut p, by_days(t)?);
    }
    p.partial = from.is_none_or(|a| a <= now) && to.is_none_or(|b| now < b);
    if p.partial {
        let same = floor(if by_day { by_days(now)? } else { back(now)? }, if whole { "day" } else { "minute" }, WeekStart::Monday).ok_or_else(far)?;
        cut(&mut p, if whole { same + Duration::days(1) } else { same });
    }
    if let (Some(a), Some(b)) = (p.range.from, p.range.to) {
        p.range.to = Some(b.max(a));
    }
    Ok(Some(p))
}

#[cfg(test)]
mod tests {
    use super::super::dates::parse_moment;
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        parse_moment(s).unwrap().0
    }
    fn r(a: &str, b: &str) -> Range {
        let t = |s: &str| (!s.is_empty()).then(|| at(s));
        Range { from: t(a), to: t(b) }
    }
    fn look(how: &str, range: Range, buckets: &[Option<&str>], whole: bool, now: &str) -> (String, String, Past) {
        let p = look_back(how, range, buckets, whole, at(now)).unwrap().unwrap();
        (p.range.from.map(fmt).unwrap_or_default(), p.range.to.map(fmt).unwrap_or_default(), p)
    }
    fn span(how: &str, range: Range, buckets: &[Option<&str>], now: &str) -> (String, String) {
        let (a, b, _) = look(how, range, buckets, false, now);
        (a, b)
    }
    fn is(got: (String, String), from: &str, to: &str) {
        assert_eq!((got.0.as_str(), got.1.as_str()), (from, to));
    }

    #[test]
    fn the_period_before_has_the_same_length() {
        let later = "2027-06-15 12:00:00";
        is(span("period", r("2026-12-01", "2027-01-01"), &[], later), "2026-11-01", "2026-12-01");
        is(span("period", r("2026-10-01", "2027-01-01"), &[], later), "2026-07-01", "2026-10-01");
        is(span("period", r("2026-02-01", "2026-03-01"), &[], later), "2026-01-01", "2026-02-01");
        is(span("period", r("2026-12-07", "2026-12-14"), &[], later), "2026-11-30", "2026-12-07");
        is(span("period", r("2026-12-10", "2026-12-20"), &[], later), "2026-11-30", "2026-12-10");
        is(span("period", r("2026-12-10 08:00:00", "2026-12-10 10:30:00"), &[], later), "2026-12-10 05:30:00", "2026-12-10 08:00:00");
    }

    #[test]
    fn an_unfinished_period_is_compared_up_to_the_same_point() {
        let now = "2026-12-24 13:45:20";
        let dec = r("2026-12-01", "2027-01-01");
        is(span("period", dec, &[], now), "2026-11-01", "2026-11-24 13:45:00");
        is(span("year", dec, &[], now), "2025-12-01", "2025-12-24 13:45:00");
        // Kolom tanpa jam memakai seluruh hari itu.
        let (a, b, p) = look("period", dec, &[], true, now);
        assert_eq!((a.as_str(), b.as_str(), p.partial, p.open), ("2026-11-01", "2026-11-25", true, false));
        // Bulan sebelumnya lebih pendek: sampai akhirnya saja, tidak masuk ke bulan yang sedang dilihat.
        is(span("period", r("2026-03-01", "2026-04-01"), &[], "2026-03-31 09:00:00"), "2026-02-01", "2026-02-28 09:00:00");
        is(span("period", r("2026-12-24", "2026-12-25"), &[], now), "2026-12-23", "2026-12-23 13:45:00");
        // Tepat di awal masa, pembandingnya kosong dan bukan terbalik.
        is(span("period", dec, &[], "2026-12-01 00:00:10"), "2026-11-01", "2026-11-01");
        // Yang sudah lewat dan yang belum mulai tidak dipotong.
        is(span("period", dec, &[], "2027-01-01"), "2026-11-01", "2026-12-01");
        is(span("period", dec, &[], "2026-11-10"), "2026-11-01", "2026-12-01");
    }

    #[test]
    fn since_a_date_ends_today() {
        is(span("period", r("2026-12-20", ""), &[], "2026-12-24 13:45:00"), "2026-12-15", "2026-12-19 13:45:00");
        assert_eq!(look_back("period", r("2027-01-01", ""), &[], false, at("2026-12-24")).unwrap(), None);
        assert_eq!(look_back("period", r("", "2027-01-01"), &[], false, at("2026-12-24")).unwrap(), None);
        assert_eq!(look_back("period", r("", ""), &[Some("month")], false, at("2026-12-24")).unwrap(), None);
    }

    #[test]
    fn days_line_up_from_the_first_of_the_month() {
        // Januari 31 hari, Februari 28: tanggal 29 sampai 31 tidak punya pasangan.
        let (a, b, p) = look("period", r("2026-02-01", "2026-03-01"), &[Some("day")], false, "2026-06-01");
        assert_eq!((a.as_str(), b.as_str(), p.step(Some("day"))), ("2026-01-01", "2026-01-29", Gap::Days(31)));
        // Kebalikannya: semua hari di Februari terpakai.
        let (a, b, p) = look("period", r("2026-03-01", "2026-04-01"), &[Some("day")], false, "2026-06-01");
        assert_eq!((a.as_str(), b.as_str(), p.step(Some("week"))), ("2026-02-01", "2026-03-01", Gap::Days(28)));
        let (_, b, p) = look("year", r("2026-01-01", "2027-01-01"), &[Some("month")], false, "2026-06-10 08:00:00");
        assert_eq!((b.as_str(), p.step(Some("month")), p.step(Some("day"))), ("2025-06-10 08:00:00", Gap::Months(12), Gap::Days(365)));
        // Tahun kabisat: hari yang sedang berjalan tetap berpasangan dengan potongannya.
        let (_, b, p) = look("year", r("2028-01-01", "2029-01-01"), &[Some("day")], false, "2028-07-01 08:00:00");
        assert_eq!((b.as_str(), p.step(Some("day"))), ("2027-07-02 08:00:00", Gap::Days(365)));
    }

    #[test]
    fn one_step_back_follows_the_finest_group() {
        let now = "2026-12-24 13:45:00";
        let year = r("2026-01-01", "2027-01-01");
        is(span("step", year, &[Some("month")], now), "2025-12-01", "2026-11-24 13:45:00");
        is(span("step", year, &[Some("month"), Some("week")], now), "2025-12-25", "2026-12-17 13:45:00");
        is(span("step", r("", ""), &[Some("quarter")], now), "", "2026-09-24 13:45:00");
        assert!(look("step", r("", ""), &[Some("quarter")], false, now).2.open);
        assert_eq!(look("step", year, &[None], true, now).2.step(None), Gap::Days(1));
        assert_eq!(look_back("step", year, &[Some("day_of_week")], false, at(now)).unwrap(), None);
        assert_eq!(look_back("step", year, &[], false, at(now)).unwrap(), None);
        assert!(look_back("sideways", year, &[], false, at(now)).is_err());
    }
}
