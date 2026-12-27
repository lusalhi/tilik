//! Rentang tanggal relatif, dihitung di sini supaya hasilnya sama untuk semua database.
use super::sql::WeekStart;
use crate::types::{Fail, Res};
use chrono::{Datelike, Duration, Months, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use serde_json::Value;

pub const UNITS: [&str; 7] = ["minute", "hour", "day", "week", "month", "quarter", "year"];

pub fn floor(t: NaiveDateTime, unit: &str, week: WeekStart) -> Option<NaiveDateTime> {
    let d = t.date();
    let mid = |d: NaiveDate| d.and_time(NaiveTime::MIN);
    Some(match unit {
        "minute" => d.and_hms_opt(t.hour(), t.minute(), 0)?,
        "hour" => d.and_hms_opt(t.hour(), 0, 0)?,
        "day" => mid(d),
        "week" => {
            let back = match week {
                WeekStart::Monday => d.weekday().num_days_from_monday(),
                WeekStart::Sunday => d.weekday().num_days_from_sunday(),
            };
            mid(d - Duration::days(back as i64))
        }
        "month" => mid(d.with_day(1)?),
        "quarter" => mid(NaiveDate::from_ymd_opt(d.year(), (d.month0() / 3) * 3 + 1, 1)?),
        "year" => mid(NaiveDate::from_ymd_opt(d.year(), 1, 1)?),
        _ => return None,
    })
}

pub fn shift(t: NaiveDateTime, unit: &str, n: i64) -> Option<NaiveDateTime> {
    let months = |m: i64| {
        let k = Months::new(u32::try_from(m.unsigned_abs()).ok()?);
        if m >= 0 { t.checked_add_months(k) } else { t.checked_sub_months(k) }
    };
    match unit {
        "minute" => t.checked_add_signed(Duration::try_minutes(n)?),
        "hour" => t.checked_add_signed(Duration::try_hours(n)?),
        "day" => t.checked_add_signed(Duration::try_days(n)?),
        "week" => t.checked_add_signed(Duration::try_weeks(n)?),
        "month" => months(n),
        "quarter" => months(n.checked_mul(3)?),
        "year" => months(n.checked_mul(12)?),
        _ => None,
    }
}

/// Batas setengah terbuka: awal termasuk, akhir tidak.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub from: Option<NaiveDateTime>,
    pub to: Option<NaiveDateTime>,
}

pub fn parse_moment(s: &str) -> Option<(NaiveDateTime, bool)> {
    let s = s.trim();
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Some((d.and_time(NaiveTime::MIN), true));
    }
    let core = s.trim_end_matches('Z');
    for f in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M"] {
        if let Ok(t) = NaiveDateTime::parse_from_str(core, f) {
            return Some((t, false));
        }
    }
    None
}

fn moment(v: &Value) -> Res<(NaiveDateTime, bool)> {
    let s = v.as_str().unwrap_or_default();
    parse_moment(s).ok_or_else(|| Fail::new(format!("The date \"{s}\" isn't recognized. Use the format YYYY-MM-DD.")))
}

/// Rentang untuk operator tanggal. `None` berarti operator ini bukan rentang.
pub fn range(op: &str, args: &[Value], now: NaiveDateTime, week: WeekStart) -> Res<Option<Range>> {
    let need = |i: usize| args.get(i).filter(|v| !v.is_null()).ok_or_else(|| Fail::new("Enter a date first."));
    let after = |(t, whole): (NaiveDateTime, bool)| {
        shift(t, if whole { "day" } else { "minute" }, 1).ok_or_else(|| Fail::new("The date is out of range."))
    };
    Ok(Some(match op {
        "on" => {
            let m = moment(need(0)?)?;
            Range { from: Some(m.0), to: Some(after(m)?) }
        }
        "between" => {
            let (mut a, mut b) = (moment(need(0)?)?, moment(need(1)?)?);
            if a.0 > b.0 {
                std::mem::swap(&mut a, &mut b);
            }
            Range { from: Some(a.0), to: Some(after(b)?) }
        }
        "before" => Range { from: None, to: Some(moment(need(0)?)?.0) },
        "after" => Range { from: Some(after(moment(need(0)?)?)?), to: None },
        "bucket" => {
            let unit = need(0)?.as_str().unwrap_or_default();
            let t = moment(need(1)?)?.0;
            let from = floor(t, unit, week).ok_or_else(|| Fail::new("Unknown time unit."))?;
            Range { from: Some(from), to: shift(from, unit, 1) }
        }
        "rel" => {
            let spec = need(0)?;
            let unit = spec["unit"].as_str().unwrap_or("day");
            let n = spec["n"].as_i64().unwrap_or(1).clamp(0, 100_000);
            let current = spec["current"].as_bool().unwrap_or(false);
            let bad = || Fail::new("Unknown time range.");
            let here = floor(now, unit, week).ok_or_else(bad)?;
            let next = shift(here, unit, 1).ok_or_else(bad)?;
            match spec["dir"].as_str().unwrap_or("past") {
                "this" => Range { from: Some(here), to: Some(next) },
                "past" => Range {
                    from: Some(shift(here, unit, -n).ok_or_else(bad)?),
                    to: Some(if current { next } else { here }),
                },
                "next" => Range {
                    from: Some(if current { here } else { next }),
                    to: Some(shift(next, unit, n).ok_or_else(bad)?),
                },
                _ => return Err(bad()),
            }
        }
        _ => return Ok(None),
    }))
}

pub fn fmt(t: NaiveDateTime) -> String {
    if t.time() == NaiveTime::MIN {
        t.format("%Y-%m-%d").to_string()
    } else {
        t.format("%Y-%m-%d %H:%M:%S").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn at(s: &str) -> NaiveDateTime {
        parse_moment(s).unwrap().0
    }
    fn rel(spec: Value, now: &str) -> (String, String) {
        let r = range("rel", &[spec], at(now), WeekStart::Monday).unwrap().unwrap();
        (fmt(r.from.unwrap()), fmt(r.to.unwrap()))
    }

    #[test]
    fn past_days_exclude_today_unless_asked() {
        let now = "2024-03-10 15:30:00";
        assert_eq!(rel(json!({"dir":"past","n":7,"unit":"day"}), now), ("2024-03-03".into(), "2024-03-10".into()));
        assert_eq!(
            rel(json!({"dir":"past","n":7,"unit":"day","current":true}), now),
            ("2024-03-03".into(), "2024-03-11".into())
        );
    }

    #[test]
    fn months_and_quarters_respect_calendar_edges() {
        assert_eq!(
            rel(json!({"dir":"past","n":1,"unit":"month"}), "2024-03-31 10:00:00"),
            ("2024-02-01".into(), "2024-03-01".into())
        );
        assert_eq!(
            rel(json!({"dir":"this","unit":"quarter"}), "2024-12-31 23:59:59"),
            ("2024-10-01".into(), "2025-01-01".into())
        );
        assert_eq!(
            rel(json!({"dir":"next","n":2,"unit":"year"}), "2024-05-05"),
            ("2025-01-01".into(), "2027-01-01".into())
        );
    }

    #[test]
    fn weeks_follow_the_chosen_first_day() {
        let sunday = at("2024-03-10 09:00:00");
        assert_eq!(fmt(floor(sunday, "week", WeekStart::Monday).unwrap()), "2024-03-04");
        assert_eq!(fmt(floor(sunday, "week", WeekStart::Sunday).unwrap()), "2024-03-10");
    }

    #[test]
    fn between_includes_the_last_day_and_fixes_order() {
        let r = range("between", &[json!("2024-02-10"), json!("2024-02-01")], at("2024-01-01"), WeekStart::Monday)
            .unwrap()
            .unwrap();
        assert_eq!((fmt(r.from.unwrap()), fmt(r.to.unwrap())), ("2024-02-01".into(), "2024-02-11".into()));
    }

    #[test]
    fn nonsense_dates_are_refused() {
        assert!(range("on", &[json!("31/12/2024")], at("2024-01-01"), WeekStart::Monday).is_err());
        assert!(range("between", &[json!("2024-01-01")], at("2024-01-01"), WeekStart::Monday).is_err());
    }
}
