//! Dates for display, in the local time zone.
//!
//! Emails carry `timestamp` (Unix seconds of `receivedAt`). Lists want a
//! short form that reads at a glance; headers and reply quotes want the full
//! date. A timestamp of 0 means `receivedAt` didn't parse; both forms then
//! fall back to the raw string.

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

/// The short form for a list row: the time today, the weekday within the
/// last week, month and day this year, otherwise the full date.
pub fn list_date(timestamp: i64, raw: &str) -> String {
    let tz = TimeZone::system();
    let Some(when) = local(timestamp, &tz) else {
        return raw.to_string();
    };
    list_date_at(when, tz.to_datetime(Timestamp::now()))
}

/// The full form for a header or a reply quote: `Mon, Mar 4, 2026 14:05`.
pub fn full_date(timestamp: i64, raw: &str) -> String {
    let Some(when) = local(timestamp, &TimeZone::system()) else {
        return raw.to_string();
    };
    full_date_of(when)
}

fn full_date_of(when: DateTime) -> String {
    when.strftime("%a, %b %-d, %Y %H:%M").to_string()
}

fn local(timestamp: i64, tz: &TimeZone) -> Option<DateTime> {
    if timestamp == 0 {
        return None;
    }
    let ts = Timestamp::from_second(timestamp).ok()?;
    Some(tz.to_datetime(ts))
}

fn list_date_at(when: DateTime, now: DateTime) -> String {
    let (day, today) = (when.date(), now.date());
    let days_ago = day
        .until(today)
        .map(|span| span.get_days())
        .unwrap_or(i32::MAX);
    let format = match days_ago {
        0 => "%H:%M",
        1..=6 => "%a",
        _ if day.year() == today.year() => "%b %-d",
        _ => "%Y-%m-%d",
    };
    when.strftime(format).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn at(y: i16, m: i8, d: i8, h: i8, min: i8) -> DateTime {
        date(y, m, d).at(h, min, 0, 0)
    }

    #[test]
    fn list_form_shortens_with_recency() {
        let now = at(2026, 12, 7, 18, 30);
        assert_eq!(list_date_at(at(2026, 12, 7, 9, 5), now), "09:05");
        assert_eq!(list_date_at(at(2026, 12, 6, 23, 59), now), "Sun");
        assert_eq!(list_date_at(at(2026, 12, 1, 8, 0), now), "Tue");
        assert_eq!(list_date_at(at(2026, 11, 30, 8, 0), now), "Nov 30");
        assert_eq!(list_date_at(at(2025, 12, 30, 8, 0), now), "2025-12-30");
    }

    #[test]
    fn future_dates_use_the_full_date() {
        let now = at(2026, 12, 7, 18, 30);
        assert_eq!(list_date_at(at(2027, 1, 2, 8, 0), now), "2027-01-02");
    }

    #[test]
    fn unparsed_timestamp_shows_the_raw_date() {
        assert_eq!(list_date(0, "garbled"), "garbled");
        assert_eq!(full_date(0, "garbled"), "garbled");
    }

    #[test]
    fn full_form_in_utc() {
        let when = local(1_765_132_200, &TimeZone::UTC).unwrap();
        assert_eq!(full_date_of(when), "Sun, Dec 7, 2025 18:30");
    }
}
