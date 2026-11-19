//! Dates and CF times to milliseconds since 1970 (UTC, the proleptic Gregorian calendar)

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

#[cfg(test)]
mod tests {
    use super::*;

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
