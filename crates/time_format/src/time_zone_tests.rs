use time::{Date, Month, OffsetDateTime, Time, UtcOffset};

use super::*;

fn at(month: Month, day: u8, hour: u8, minute: u8) -> OffsetDateTime {
    let date = Date::from_calendar_date(2024, month, day).expect("valid date");
    let time = Time::from_hms(hour, minute, 0).expect("valid time");
    date.with_time(time).assume_utc()
}

#[test]
fn an_older_date_puts_the_day_first_on_a_24_hour_clock() {
    let timestamp = at(Month::January, 2, 3, 4);
    let reference = at(Month::January, 10, 12, 0);
    assert_eq!(
        format_timestamp_naive(timestamp, reference, false),
        "02/01/2024 03:04"
    );
}

#[test]
fn days_are_counted_in_the_given_time_zone() {
    let timestamp = at(Month::June, 15, 22, 0);
    let reference = at(Month::June, 17, 0, 0);
    for (hours, expected) in [(0, "2 days ago"), (3, "Yesterday")] {
        let timezone = UtcOffset::from_hms(hours, 0, 0).expect("valid offset");
        assert_eq!(
            format_localized_timestamp(timestamp, reference, timezone, TimestampFormat::Relative),
            expected,
            "UTC{hours:+}"
        );
    }
}
