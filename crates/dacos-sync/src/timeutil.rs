//! Calendar arithmetic without a time-zone database.
//!
//! History exports carry UTC timestamps in a few text formats. Everything is
//! converted to Unix seconds; local time is approximated with one fixed UTC
//! offset supplied by the user, which is good enough to bin plays into
//! dayparts.

use dacos_events::Daypart;

pub const DAY: i64 = 86_400;

/// Days from 1970-01-01 to the given civil date (proleptic Gregorian).
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date of a day number (days since 1970-01-01).
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

fn unix(year: i64, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> Option<i64> {
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    Some(
        days_from_civil(year, month, day) * DAY
            + i64::from(hour) * 3600
            + i64::from(minute) * 60
            + i64::from(second),
    )
}

/// Parses `2023-04-01T12:34:56Z` (also with fractional seconds or a space
/// instead of `T`). The time is taken as UTC.
pub fn parse_iso8601(text: &str) -> Option<i64> {
    let b = text.trim().as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let num =
        |range: std::ops::Range<usize>| std::str::from_utf8(&b[range]).ok()?.parse::<u32>().ok();
    unix(
        i64::from(num(0..4)?),
        num(5..7)?,
        num(8..10)?,
        num(11..13)?,
        num(14..16)?,
        num(17..19)?,
    )
}

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// Parses `01 Apr 2023 12:34` (optionally with `:56`, or a comma after the
/// year), the format Last.fm exporters write. The time is taken as UTC.
pub fn parse_day_month_year(text: &str) -> Option<i64> {
    let cleaned = text.replace(',', " ");
    let mut parts = cleaned.split_whitespace();
    let day: u32 = parts.next()?.parse().ok()?;
    let month_name = parts.next()?.to_ascii_lowercase();
    let month = MONTHS.iter().position(|m| month_name.starts_with(m))? as u32 + 1;
    let year: i64 = parts.next()?.parse().ok()?;
    let mut clock = parts.next()?.split(':');
    let hour: u32 = clock.next()?.parse().ok()?;
    let minute: u32 = clock.next()?.parse().ok()?;
    let second: u32 = clock.next().map_or(Some(0), |s| s.parse().ok())?;
    unix(year, month, day, hour, minute, second)
}

/// Parses a timestamp in any of the formats above, or as Unix seconds.
pub fn parse_timestamp(text: &str) -> Option<i64> {
    let text = text.trim();
    if let Ok(seconds) = text.parse::<i64>() {
        // Milliseconds if it is too large to be seconds this millennium.
        return Some(if seconds > 100_000_000_000 {
            seconds / 1000
        } else {
            seconds
        });
    }
    parse_iso8601(text).or_else(|| parse_day_month_year(text))
}

/// `2023-04-01`.
pub fn format_date(unix_seconds: i64) -> String {
    let (y, m, d) = civil_from_days(unix_seconds.div_euclid(DAY));
    format!("{y:04}-{m:02}-{d:02}")
}

/// Daypart and weekend flag of a UTC time shifted by a fixed offset.
pub fn daypart(unix_seconds: i64, utc_offset_hours: f32) -> (Daypart, bool) {
    let local = unix_seconds + (utc_offset_hours * 3600.0) as i64;
    let hour = local.rem_euclid(DAY) / 3600;
    // 1970-01-01 was a Thursday; 0 = Monday.
    let weekday = (local.div_euclid(DAY) + 3).rem_euclid(7);
    (Daypart::from_local_hour(hour as u8), weekday >= 5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_round_trip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        for days in [-1_000, 0, 59, 11_016, 11_017, 19_000, 20_800] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
    }

    #[test]
    fn iso8601_variants() {
        assert_eq!(parse_iso8601("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso8601("2023-04-01T12:34:56Z"), Some(1_680_352_496));
        assert_eq!(parse_iso8601("2023-04-01 12:34:56"), Some(1_680_352_496));
        assert_eq!(
            parse_iso8601("2023-04-01T12:34:56.789Z"),
            Some(1_680_352_496)
        );
        assert_eq!(parse_iso8601("2023-13-01T00:00:00Z"), None);
        assert_eq!(parse_iso8601("yesterday"), None);
    }

    #[test]
    fn day_month_year_variants() {
        assert_eq!(
            parse_day_month_year("01 Apr 2023 12:34"),
            Some(1_680_352_440)
        );
        assert_eq!(
            parse_day_month_year("1 April 2023, 12:34:56"),
            Some(1_680_352_496)
        );
        assert_eq!(parse_day_month_year("01 Foo 2023 12:34"), None);
    }

    #[test]
    fn timestamps_in_any_format() {
        assert_eq!(parse_timestamp("1680352496"), Some(1_680_352_496));
        assert_eq!(parse_timestamp("1680352496000"), Some(1_680_352_496));
        assert_eq!(
            parse_timestamp(" 2023-04-01T12:34:56Z "),
            Some(1_680_352_496)
        );
        assert_eq!(parse_timestamp("01 Apr 2023 12:34"), Some(1_680_352_440));
        assert_eq!(parse_timestamp(""), None);
    }

    #[test]
    fn dayparts_and_weekends() {
        // 2023-04-01 was a Saturday.
        let saturday_noon = parse_iso8601("2023-04-01T12:34:56Z").unwrap();
        assert_eq!(daypart(saturday_noon, 0.0), (Daypart::Afternoon, true));
        assert_eq!(daypart(saturday_noon, 7.0), (Daypart::Evening, true));
        // 23:00 on Sunday in UTC is already Monday morning at +3.
        let sunday_night = parse_iso8601("2023-04-02T23:00:00Z").unwrap();
        assert_eq!(daypart(sunday_night, 0.0), (Daypart::Evening, true));
        assert_eq!(daypart(sunday_night, 3.0), (Daypart::Night, false));
        assert_eq!(format_date(saturday_noon), "2023-04-01");
    }
}
