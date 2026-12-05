//! Dates to milliseconds since 1970 (UTC, the proleptic Gregorian calendar) and back: civil dates, CF times (the
//! units of a GRIB2 or NetCDF file's times, `hours since 2026-10-22 00:00:00`) and the dates a feature's property gives
//! (a year, or ISO 8601 as JavaScript's `Date.parse` reads it)

/// Milliseconds since 1970 of a date and a time of day (UTC)
#[must_use]
pub fn millis(year: i64, month: u32, day: u32, seconds_of_day: f64) -> f64 {
    // Days from 1970-01-01 to the date (Howard Hinnant's days_from_civil)
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;

    days as f64 * 86_400_000.0 + seconds_of_day * 1000.0
}

/// The UTC date and time of day of milliseconds since 1970 (the inverse of `millis`): year, month, day and seconds into
/// the day
#[must_use]
pub fn civil(millis: f64) -> (i64, u32, u32, f64) {
    let seconds = millis / 1000.0;
    let days = (seconds / 86_400.0).floor() as i64;
    let of_day = seconds - days as f64 * 86_400.0;
    // Howard Hinnant's civil_from_days, from 1970-01-01
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);

    (year, month as u32, day as u32, of_day)
}

/// A CF time's units (`hours since 2026-10-22 00:00:00`, `days since 1970-01-01T00:00Z`…): milliseconds a unit and
/// the epoch (milliseconds since 1970); None if they are not a time's
#[must_use]
pub fn units(text: &str) -> Option<(f64, f64)> {
    let (unit, since) = text.trim().split_once(" since ")?;
    let scale = match unit.trim().to_ascii_lowercase().as_str() {
        "seconds" | "second" | "secs" | "sec" | "s" => 1000.0,
        "minutes" | "minute" | "mins" | "min" => 60_000.0,
        "hours" | "hour" | "hrs" | "hr" | "h" => 3_600_000.0,
        "days" | "day" | "d" => 86_400_000.0,
        _ => return None,
    };
    // The date and the time of day apart (`1970-01-01T00:00`), the T of a zone's name (UTC) left
    let since = since.trim();
    let since = match since
        .find('T')
        .filter(|&i| since[..i].ends_with(|c: char| c.is_ascii_digit()))
    {
        Some(i) => format!("{} {}", &since[..i], &since[i + 1..]),
        None => since.to_string(),
    };
    let mut parts = since.split_whitespace();
    let date = parts.next()?;
    let mut fields = date.split('-');
    let year: i64 = fields.next()?.parse().ok()?;
    let month: u32 = fields.next().map_or(Some(1), |m| m.parse().ok())?;
    let day: u32 = fields.next().map_or(Some(1), |d| d.parse().ok())?;
    // The time of day, its zone (Z, UTC or ±hh:mm) after it or stuck to it
    let rest: String = parts.collect::<Vec<_>>().join(" ");
    let (clock, zone) = split_zone(&rest);
    let seconds = clock
        .split(':')
        .zip([3600.0, 60.0, 1.0])
        .map(|(v, s)| v.trim().parse::<f64>().map(|v| v * s))
        .sum::<Result<f64, _>>()
        .ok()?;

    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    Some((scale, millis(year, month, day, seconds - zone)))
}

/// A time of day and its zone's offset (seconds east of UTC): `12:00:00Z`, `12:00 +02:00`, `00:00:00 UTC`
fn split_zone(text: &str) -> (&str, f64) {
    let text = text.trim();
    let text = text
        .strip_suffix("UTC")
        .or_else(|| text.strip_suffix('Z'))
        .unwrap_or(text)
        .trim();
    // A sign after the clock's first character (the clock's own digits have none)
    let sign = text.char_indices().skip(1).find(|&(_, c)| c == '+' || c == '-');

    match sign {
        Some((i, c)) => {
            let (clock, zone) = (&text[..i], &text[i + 1..]);
            let mut hm = zone.split(':').map(|v| v.trim().parse::<f64>().unwrap_or(0.0));
            let offset = hm.next().unwrap_or(0.0) * 3600.0 + hm.next().unwrap_or(0.0) * 60.0;

            (clock.trim(), if c == '-' { -offset } else { offset })
        }
        None if text.is_empty() => ("0", 0.0),
        None => (text, 0.0),
    }
}

/// Days in a month of a year (proleptic Gregorian)
fn days_in(year: i64, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The date a number of a feature's property gives: a year up to 9999 (its first of January), other numbers
/// milliseconds since 1970; none for NaN or an infinity
#[must_use]
pub fn date_of_number(value: f64) -> Option<f64> {
    if !value.is_finite() {
        return None;
    }
    if value.abs() <= 9999.0 && value.fract() == 0.0 {
        return Some(millis(value as i64, 1, 1, 0.0));
    }

    Some(value)
}

/// The date a text of a feature's property gives: a whole year up to 9999 (`2006`, `-44`: its first of January), or
/// a date in ISO 8601 as `Date.parse` reads it (`2020-03-07`, `2020-03`, `2020-03-07T10:20:30.123+02:00`, the `T` or
/// a space, a year of six digits signed); none for anything else. A time without a zone is in UTC (`Date.parse` reads
/// it in the page's zone), its milliseconds beyond the thousandth dropped as `Date` drops them
#[must_use]
pub fn date_of(text: &str) -> Option<f64> {
    let text = text.trim();

    if let Ok(year) = text.parse::<i64>()
        && year.abs() <= 9999
    {
        return Some(millis(year, 1, 1, 0.0));
    }

    iso(text)
}

/// An ISO 8601 date, and its time of day and zone when it has them
fn iso(text: &str) -> Option<f64> {
    let (date, rest) = match text.find(['T', ' ']) {
        Some(i) => (&text[..i], Some(&text[i + 1..])),
        None => (text, None),
    };
    // The year: four digits, or six signed
    let (year, date) = match date.as_bytes().first()? {
        b'+' => (digits_of::<i64>(date.get(1..7)?, 6)?, date.get(7..)?),
        b'-' => (-digits_of::<i64>(date.get(1..7)?, 6)?, date.get(7..)?),
        _ => (digits_of::<i64>(date.get(..4)?, 4)?, date.get(4..)?),
    };
    let mut fields = date.split('-').skip(1);
    let month: u32 = fields.next().map_or(Some(1), |m| digits_of(m, 2))?;
    let day: u32 = fields.next().map_or(Some(1), |d| digits_of(d, 2))?;

    if !date.is_empty() && !date.starts_with('-') || fields.next().is_some() {
        return None;
    }
    if !(1..=12).contains(&month) || day < 1 || day > days_in(year, month) {
        return None;
    }

    let Some(rest) = rest else {
        return Some(millis(year, month, day, 0.0));
    };
    // The zone: Z or ±hh:mm at the end
    let (clock, zone) = match rest.rfind(['Z', '+', '-']) {
        Some(i) if &rest[i..] == "Z" => (&rest[..i], 0),
        Some(i) => {
            let (h, m) = rest[i + 1..].split_once(':')?;
            let offset = digits_of::<i64>(h, 2)? * 3600 + digits_of::<i64>(m, 2)? * 60;

            (&rest[..i], if &rest[i..=i] == "-" { -offset } else { offset })
        }
        None => (rest, 0),
    };
    let (clock, fraction) = clock.split_once('.').unwrap_or((clock, ""));
    let mut hms = clock.split(':');
    let hours: i64 = digits_of(hms.next()?, 2)?;
    let minutes: i64 = digits_of(hms.next()?, 2)?;
    let seconds: i64 = hms.next().map_or(Some(0), |s| digits_of(s, 2))?;

    if hms.next().is_some() || hours > 24 || minutes > 59 || seconds > 59 {
        return None;
    }
    if !fraction.is_empty() && !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // The thousandths, the digits beyond them dropped
    let thousandths: f64 = format!("{fraction:0<3}")[..3].parse().ok()?;
    let of_day = hours * 3600 + minutes * 60 + seconds - zone;

    Some(millis(year, month, day, of_day as f64) + thousandths)
}

/// A number written in ASCII digits only
fn digits<T: std::str::FromStr>(text: &str) -> Option<T> {
    (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

/// A number written in exactly `count` ASCII digits
fn digits_of<T: std::str::FromStr>(text: &str, count: usize) -> Option<T> {
    (text.len() == count).then(|| digits(text)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates_are_millis_back() {
        assert_eq!(civil(0.0), (1970, 1, 1, 0.0));
        assert_eq!(civil(-86_400_000.0), (1969, 12, 31, 0.0));
        // A leap day, a year 2100 that is not one, the first of March after each
        for (year, month, day, seconds) in [
            (2000, 2, 29, 48_600.0),
            (2026, 10, 22, 0.0),
            (2100, 2, 28, 3_600.0),
            (2100, 3, 1, 0.0),
            (1600, 3, 1, 59.0),
        ] {
            assert_eq!(civil(millis(year, month, day, seconds)), (year, month, day, seconds));
        }
    }

    #[test]
    fn dates_and_cf_units_are_read() {
        assert!(millis(1970, 1, 1, 0.0).abs() < 1e-9);
        // 22 October 2026 at 00:00 UTC
        assert!((millis(2026, 10, 22, 0.0) - 1_792_627_200_000.0).abs() < 1e-3);
        assert!((millis(2000, 3, 1, 3600.0) - 951_872_400_000.0).abs() < 1e-3);

        let hours = units("hours since 2026-10-22 00:00:00").unwrap();

        assert_eq!(hours, (3_600_000.0, 1_792_627_200_000.0));
        assert_eq!(units("days since 1970-01-01T00:00Z"), Some((86_400_000.0, 0.0)));
        assert_eq!(units("seconds since 1970-01-01 00:00:00 UTC"), Some((1000.0, 0.0)));
        // A zone east of UTC: its midnight an hour earlier in UTC
        assert_eq!(units("minutes since 1970-01-01 01:00 +01:00"), Some((60_000.0, 0.0)));
        assert_eq!(units("days since 1970-01-02"), Some((86_400_000.0, 86_400_000.0)));
        assert_eq!(units("m s-1"), None);
        assert_eq!(units("fortnights since 1970-01-01"), None);
        assert_eq!(units("hours since 2026-13-01"), None);
    }

    #[test]
    fn a_property_s_dates_are_years_or_iso_8601() {
        assert_eq!(date_of("2006"), Some(millis(2006, 1, 1, 0.0)));
        assert_eq!(date_of(" 44 "), Some(millis(44, 1, 1, 0.0)));
        assert_eq!(date_of("2020-03"), Some(millis(2020, 3, 1, 0.0)));
        assert_eq!(
            date_of("2020-03-07T10:20:30.1239Z"),
            Some(millis(2020, 3, 7, 37_230.0) + 123.0)
        );
        assert_eq!(date_of("2020-03-07T10:20+01:00"), Some(millis(2020, 3, 7, 33_600.0)));
        assert_eq!(date_of("-000044-03-15"), Some(millis(-44, 3, 15, 0.0)));
        assert_eq!(date_of_number(1950.0), Some(millis(1950, 1, 1, 0.0)));
        assert_eq!(date_of_number(1e12), Some(1e12));
        for refused in [
            "",
            "2020-02-30",
            "2021-02-29",
            "2020-3-07",
            "2020/03/07",
            "2020-03-07T25:00",
            "soon",
        ] {
            assert_eq!(date_of(refused), None, "{refused}");
        }
        assert_eq!(date_of_number(f64::NAN), None);
    }
}
