//! Dates to milliseconds since 1970 (UTC, the proleptic Gregorian calendar) and back: civil dates, CF times (the
//! units of a GRIB2 or NetCDF file's times, `hours since 2026-10-22 00:00:00`)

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
    Some((scale, date(since)?))
}

/// A date in text, milliseconds since 1970: `2026-10-22`, `2026/10/22`, `2026-10`, `2026`, a time of day after it
/// (`T12:00`, ` 12:00:00`) and its zone (`Z`, `UTC`, `+02:00`, `+0200`; UTC without one); None if it is not one. A year
/// of more than four digits has a sign, as in ISO 8601 (`+012026-10-22`), a year before our era too (`-000044-03-15`).
/// A CF time's epoch, a feature's date (`of_property`)
#[must_use]
pub fn date(text: &str) -> Option<f64> {
    // The date and the time of day apart (`1970-01-01T00:00`), the T of a zone's name (UTC) left
    let since = text.trim();
    let since = match since
        .find('T')
        .filter(|&i| since[..i].ends_with(|c: char| c.is_ascii_digit()))
    {
        Some(i) => format!("{} {}", &since[..i], &since[i + 1..]),
        None => since.to_string(),
    };
    let mut parts = since.split_whitespace();
    let date = parts.next()?;
    let (sign, unsigned) = match date.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, date),
    };
    let mut fields = unsigned.split(['-', '/']);
    let year = fields.next()?;

    // Digits without a separator are no year: a compact date (`20261022`), milliseconds
    if year.len() > 4 && !date.starts_with(['+', '-']) {
        return None;
    }

    let year = sign * year.parse::<i64>().ok()?;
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

    Some(millis(year, month, day, seconds - zone))
}

/// A date read from a feature's property, milliseconds since 1970: a year (up to 9999) or milliseconds for a number,
/// a year or a date (`date`) for a text; None for anything else (the feature then stands from always, or for ever)
#[must_use]
pub fn of_property(number: Option<f64>, text: Option<&str>) -> Option<f64> {
    let year = |y: f64| millis(y as i64, 1, 1, 0.0);

    if let Some(n) = number.filter(|n| n.is_finite()) {
        return Some(if n.abs() <= 9999.0 { year(n) } else { n });
    }

    let text = text?.trim();

    match text.parse::<f64>() {
        Ok(n) if n.fract() == 0.0 && n.abs() <= 9999.0 => Some(year(n)),
        _ => date(text),
    }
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
            let (hours, minutes) = match zone.split_once(':') {
                Some(parts) => parts,
                // `0200`: its hours and minutes stuck together
                None if zone.len() == 4 && zone.is_ascii() => zone.split_at(2),
                None => (zone, "0"),
            };
            let number = |v: &str| v.trim().parse::<f64>().unwrap_or(0.0);
            let offset = number(hours) * 3600.0 + number(minutes) * 60.0;

            (clock.trim(), if c == '-' { -offset } else { offset })
        }
        None if text.is_empty() => ("0", 0.0),
        None => (text, 0.0),
    }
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
}
