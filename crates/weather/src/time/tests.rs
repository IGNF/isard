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
