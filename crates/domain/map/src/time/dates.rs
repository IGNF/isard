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

/// A CF time's units (`hours since 2026-10-22 00:00:00`, `days since 1970-01-01T00:00Z`, `days since 19700101`…):
/// milliseconds a unit and the epoch (milliseconds since 1970); None if they are not a time's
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
    let since = since.trim();
    let epoch = match since.split_at_checked(8) {
        // `19700101`, as UDUNITS reads it
        Some((digits, time)) if all_digits(digits) => {
            date(&format!("{}-{}-{}{time}", &digits[..4], &digits[4..6], &digits[6..]))
        }
        _ => date(since),
    };

    Some((scale, epoch?))
}

/// A date in text, its year first, milliseconds since 1970: `2026-10-22`, `2026/10/22`, `2026-10`, `2026`, a time of
/// day after it (`T12:00`, ` 12:00:00`) and its zone (`Z`, `UTC`, `GMT`, `+02:00`, `+0200`; UTC without one); None for
/// any other text, never a date guessed. A year has four digits at most, or a sign and the six of ISO 8601
/// (`+012026-10-22`, `-000044-03-15`). A day up to 31 past its month's end runs on into the next month, as `Date.parse`
/// has it in V8: 30 February is 1 or 2 March
fn date(text: &str) -> Option<f64> {
    let text = without_utc(text.trim());
    let (day, time) = match text.split_once(|c: char| c.is_whitespace() || c == 'T' || c == 't') {
        Some((day, time)) => (day, Some(time)),
        None => (text, None),
    };
    let (sign, unsigned) = match day.strip_prefix(['+', '-']) {
        Some(unsigned) => (if day.starts_with('-') { -1 } else { 1 }, unsigned),
        None => (1, day),
    };
    // The same separator all along: the other one stays in a field, then no number
    let mut fields = unsigned.split(if unsigned.contains('/') { '/' } else { '-' });
    let (year, month, day_of_month) = (fields.next()?, fields.next(), fields.next());
    let signed = unsigned.len() < day.len();

    if !all_digits(year)
        || !(year.len() <= 4 || signed && year.len() == 6)
        || fields.next().is_some()
        || (time.is_some() && month.is_none())
    {
        return None;
    }

    let year = sign * year.parse::<i64>().ok()?;
    let month = month.map_or(Some(1), two_digits)?;
    let day_of_month = day_of_month.map_or(Some(1), two_digits)?;

    if !(1..=12).contains(&month) || !(1..=31).contains(&day_of_month) {
        return None;
    }

    Some(millis(
        year,
        month,
        day_of_month,
        time.map_or(Some(0.0), seconds_in_utc)?,
    ))
}

/// A date read from a feature's property, milliseconds since 1970: a year (up to 9999) or milliseconds for a number,
/// a year or a date with its year in four digits or signed (`date`) for a text; None for anything else (the
/// feature then stands from always, or for ever)
#[must_use]
pub fn of_property(number: Option<f64>, text: Option<&str>) -> Option<f64> {
    let year = |y: f64| millis(y as i64, 1, 1, 0.0);

    if let Some(n) = number.filter(|n| n.is_finite()) {
        return Some(if n.abs() <= 9999.0 { year(n) } else { n });
    }

    let text = text?.trim();

    if let Ok(n) = text.parse::<f64>()
        && n.fract() == 0.0
        && n.abs() <= 9999.0
    {
        return Some(year(n));
    }

    // Fewer than four digits before a month may be a day or a month (`07/03/20`)
    let digits = text.trim_start_matches(['+', '-']);

    digits.get(..4).filter(|year| all_digits(year)).and_then(|_| date(text))
}

/// `text` without the name of UTC at its end (`Z`, `UTC`, `GMT`, in either case)
fn without_utc(text: &str) -> &str {
    ["UTC", "GMT", "Z"]
        .iter()
        .find_map(|name| {
            let (before, end) = text.split_at_checked(text.len().checked_sub(name.len())?)?;

            end.eq_ignore_ascii_case(name).then(|| before.trim_end())
        })
        .unwrap_or(text)
}

/// The seconds into the day in UTC of a time of day and its zone's offset (`12:00:00`, `12:00 +02:00`, `06-0330`),
/// negative or past the day's end where UTC's day is another; None if it is not one
fn seconds_in_utc(text: &str) -> Option<f64> {
    let (clock, zone) = text.split_at(text.find(['+', '-']).unwrap_or(text.len()));
    let mut fields = clock.trim().split(':');
    let hours = two_digits(fields.next()?)?;
    let minutes = fields.next().map_or(Some(0), two_digits)?;
    let seconds = fields.next().map_or(Some(0.0), decimal)?;
    let of_day = f64::from(hours * 3600 + minutes * 60) + seconds;

    if fields.next().is_some() || minutes >= 60 || seconds >= 60.0 || of_day > 86_400.0 {
        return None;
    }

    Some(of_day - zone_offset(zone)?)
}

/// A zone's offset, seconds east of UTC: `+02:00`, `-0330`, `+2`, 0 for none
fn zone_offset(zone: &str) -> Option<f64> {
    let Some(offset) = zone.strip_prefix(['+', '-']).map(str::trim) else {
        return Some(0.0);
    };
    let (hours, minutes) = match offset.split_once(':') {
        Some(fields) => fields,
        // `0200`: its hours and minutes stuck together
        None if offset.len() == 4 => offset.split_at_checked(2)?,
        None => (offset, "0"),
    };
    let (hours, minutes) = (two_digits(hours)?, two_digits(minutes)?);
    let seconds = f64::from(hours * 3600 + minutes * 60);

    (hours < 24 && minutes < 60).then_some(if zone.starts_with('-') { -seconds } else { seconds })
}

fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// A number of one or two digits (a month, a day, an hour, a minute)
fn two_digits(text: &str) -> Option<u32> {
    (text.len() <= 2 && all_digits(text)).then(|| text.parse().ok())?
}

/// Seconds and their decimals (`30`, `30.125`)
fn decimal(text: &str) -> Option<f64> {
    text.bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.')
        .then(|| text.parse().ok())?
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
