use time::{Date, Month, OffsetDateTime, Time, UtcOffset};

use super::*;

fn dt(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> OffsetDateTime {
    let date = Date::from_calendar_date(year, Month::try_from(month).unwrap(), day).unwrap();
    let time = Time::from_hms(hour, minute, 0).unwrap();
    date.with_time(time).assume_utc()
}

macro_rules! naive_case {
    (
        $name:ident,
        ts: ($ty:expr, $tmo:expr, $td:expr, $th:expr, $tmi:expr),
        reference: ($ry:expr, $rmo:expr, $rd:expr, $rh:expr, $rmi:expr),
        twelve: $twelve:expr,
        expected: $expected:expr
    ) => {
        #[test]
        fn $name() {
            assert_eq!(
                format_timestamp_naive(
                    dt($ty, $tmo, $td, $th, $tmi),
                    dt($ry, $rmo, $rd, $rh, $rmi),
                    $twelve
                ),
                $expected
            );
        }
    };
}

macro_rules! relative_case {
    ($name:ident, ts: ($ty:expr, $tmo:expr, $td:expr, $th:expr, $tmi:expr), reference: ($ry:expr, $rmo:expr, $rd:expr, $rh:expr, $rmi:expr), expected: $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                format_local_timestamp(
                    dt($ty, $tmo, $td, $th, $tmi),
                    dt($ry, $rmo, $rd, $rh, $rmi),
                    TimestampFormat::Relative
                ),
                $expected
            );
        }
    };
}

macro_rules! enhanced_date_case {
    ($name:ident, ts: ($y:expr, $mo:expr, $d:expr), reference: ($ry:expr, $rmo:expr, $rd:expr), expected: $expected:expr) => {
        #[test]
        fn $name() {
            let timestamp = dt($y, $mo, $d, 10, 0);
            let reference = dt($ry, $rmo, $rd, 12, 0);
            assert_eq!(format_date(timestamp, reference, true), $expected);
            assert_eq!(format_date_medium(timestamp, reference, true), $expected);
        }
    };
}

naive_case!(naive_today_12h, ts: (2024, 6, 15, 9, 30), reference: (2024, 6, 15, 12, 0), twelve: true, expected: "Today at 9:30 AM");
naive_case!(naive_today_24h, ts: (2024, 6, 15, 9, 30), reference: (2024, 6, 15, 12, 0), twelve: false, expected: "Today at 09:30");
naive_case!(naive_midnight_12h, ts: (2024, 6, 15, 0, 0), reference: (2024, 6, 15, 12, 0), twelve: true, expected: "Today at 12:00 AM");
naive_case!(naive_midnight_24h, ts: (2024, 6, 15, 0, 0), reference: (2024, 6, 15, 12, 0), twelve: false, expected: "Today at 00:00");
naive_case!(naive_noon_12h, ts: (2024, 6, 15, 12, 0), reference: (2024, 6, 15, 12, 0), twelve: true, expected: "Today at 12:00 PM");
naive_case!(naive_noon_24h, ts: (2024, 6, 15, 12, 0), reference: (2024, 6, 15, 12, 0), twelve: false, expected: "Today at 12:00");
naive_case!(naive_afternoon_12h, ts: (2024, 6, 15, 13, 5), reference: (2024, 6, 15, 12, 0), twelve: true, expected: "Today at 1:05 PM");
naive_case!(naive_afternoon_24h, ts: (2024, 6, 15, 13, 5), reference: (2024, 6, 15, 12, 0), twelve: false, expected: "Today at 13:05");
naive_case!(naive_evening_12h, ts: (2024, 6, 15, 23, 59), reference: (2024, 6, 15, 12, 0), twelve: true, expected: "Today at 11:59 PM");
naive_case!(naive_evening_24h, ts: (2024, 6, 15, 23, 59), reference: (2024, 6, 15, 12, 0), twelve: false, expected: "Today at 23:59");
naive_case!(naive_morning_12h, ts: (2024, 6, 15, 1, 1), reference: (2024, 6, 15, 12, 0), twelve: true, expected: "Today at 1:01 AM");
naive_case!(naive_morning_24h, ts: (2024, 6, 15, 1, 1), reference: (2024, 6, 15, 12, 0), twelve: false, expected: "Today at 01:01");
naive_case!(naive_yesterday_12h, ts: (2024, 6, 14, 20, 0), reference: (2024, 6, 15, 12, 0), twelve: true, expected: "Yesterday at 8:00 PM");
naive_case!(naive_yesterday_24h, ts: (2024, 6, 14, 20, 0), reference: (2024, 6, 15, 12, 0), twelve: false, expected: "Yesterday at 20:00");
naive_case!(naive_yesterday_midnight, ts: (2024, 6, 14, 0, 5), reference: (2024, 6, 15, 12, 0), twelve: true, expected: "Yesterday at 12:05 AM");
naive_case!(naive_yesterday_noon, ts: (2024, 6, 14, 12, 0), reference: (2024, 6, 15, 12, 0), twelve: true, expected: "Yesterday at 12:00 PM");
naive_case!(naive_yesterday_afternoon, ts: (2024, 6, 14, 15, 45), reference: (2024, 6, 15, 12, 0), twelve: true, expected: "Yesterday at 3:45 PM");
naive_case!(naive_yesterday_month_boundary, ts: (2024, 2, 29, 8, 5), reference: (2024, 3, 1, 12, 0), twelve: true, expected: "Yesterday at 8:05 AM");
naive_case!(naive_yesterday_year_boundary, ts: (2023, 12, 31, 23, 55), reference: (2024, 1, 1, 12, 0), twelve: true, expected: "Yesterday at 11:55 PM");
naive_case!(naive_yesterday_year_boundary_24h, ts: (2023, 12, 31, 23, 55), reference: (2024, 1, 1, 12, 0), twelve: false, expected: "Yesterday at 23:55");
naive_case!(naive_older_12h, ts: (1990, 4, 10, 20, 20), reference: (1990, 4, 12, 10, 30), twelve: true, expected: "04/10/1990 8:20 PM");
naive_case!(naive_older_24h, ts: (1990, 4, 10, 20, 20), reference: (1990, 4, 12, 10, 30), twelve: false, expected: "10/04/1990 20:20");
naive_case!(naive_older_leap_12h, ts: (2024, 2, 29, 8, 5), reference: (2024, 3, 5, 12, 0), twelve: true, expected: "02/29/2024 8:05 AM");
naive_case!(naive_older_leap_24h, ts: (2024, 2, 29, 8, 5), reference: (2024, 3, 5, 12, 0), twelve: false, expected: "29/02/2024 08:05");
naive_case!(naive_older_single_digits_12h, ts: (2024, 1, 2, 3, 4), reference: (2024, 1, 10, 12, 0), twelve: true, expected: "01/02/2024 3:04 AM");
naive_case!(naive_older_single_digits_24h, ts: (2024, 1, 2, 3, 4), reference: (2024, 1, 10, 12, 0), twelve: false, expected: "02/01/2024 03:04");
naive_case!(naive_future_date_12h, ts: (2024, 6, 16, 9, 0), reference: (2024, 6, 15, 12, 0), twelve: true, expected: "06/16/2024 9:00 AM");
naive_case!(naive_future_date_24h, ts: (2024, 6, 16, 9, 0), reference: (2024, 6, 15, 12, 0), twelve: false, expected: "16/06/2024 09:00");
naive_case!(naive_new_years_day_morning, ts: (2024, 1, 1, 0, 0), reference: (2024, 1, 1, 12, 0), twelve: true, expected: "Today at 12:00 AM");

relative_case!(relative_just_now_same, ts: (2024, 6, 15, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "Just now");
#[test]
fn relative_forty_seconds_ago() {
    let timestamp = dt(2024, 6, 15, 11, 59).replace_second(20).unwrap();
    let reference = dt(2024, 6, 15, 12, 0);
    assert_eq!(
        format_local_timestamp(timestamp, reference, TimestampFormat::Relative),
        "Just now"
    );
}

#[test]
fn relative_fifty_nine_seconds_ago() {
    let timestamp = dt(2024, 6, 15, 11, 59).replace_second(1).unwrap();
    let reference = dt(2024, 6, 15, 12, 0);
    assert_eq!(
        format_local_timestamp(timestamp, reference, TimestampFormat::Relative),
        "Just now"
    );
}
relative_case!(relative_minute_boundary, ts: (2024, 6, 15, 11, 59), reference: (2024, 6, 15, 12, 0), expected: "1 minute ago");
relative_case!(relative_two_minutes, ts: (2024, 6, 15, 11, 58), reference: (2024, 6, 15, 12, 0), expected: "2 minutes ago");
relative_case!(relative_three_minutes, ts: (2024, 6, 15, 11, 57), reference: (2024, 6, 15, 12, 0), expected: "3 minutes ago");
relative_case!(relative_ten_minutes, ts: (2024, 6, 15, 11, 50), reference: (2024, 6, 15, 12, 0), expected: "10 minutes ago");
relative_case!(relative_fifty_nine_minutes, ts: (2024, 6, 15, 11, 1), reference: (2024, 6, 15, 12, 0), expected: "59 minutes ago");
relative_case!(relative_one_hour, ts: (2024, 6, 15, 11, 0), reference: (2024, 6, 15, 12, 0), expected: "1 hour ago");
relative_case!(relative_two_hours, ts: (2024, 6, 15, 10, 0), reference: (2024, 6, 15, 12, 0), expected: "2 hours ago");
relative_case!(relative_five_hours, ts: (2024, 6, 15, 7, 0), reference: (2024, 6, 15, 12, 0), expected: "5 hours ago");
relative_case!(relative_twenty_three_hours, ts: (2024, 6, 14, 13, 0), reference: (2024, 6, 15, 12, 0), expected: "23 hours ago");
relative_case!(relative_today_after_hours, ts: (2024, 6, 15, 0, 30), reference: (2024, 6, 15, 2, 0), expected: "1 hour ago");
relative_case!(relative_yesterday, ts: (2024, 6, 14, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "Yesterday");
relative_case!(relative_two_days, ts: (2024, 6, 13, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "2 days ago");
relative_case!(relative_three_days, ts: (2024, 6, 12, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "3 days ago");
relative_case!(relative_six_days, ts: (2024, 6, 9, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "6 days ago");
relative_case!(relative_one_week, ts: (2024, 6, 8, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "1 week ago");
relative_case!(relative_two_weeks, ts: (2024, 6, 1, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "2 weeks ago");
relative_case!(relative_three_weeks, ts: (2024, 5, 25, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "3 weeks ago");
relative_case!(relative_four_weeks, ts: (2024, 5, 18, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "4 weeks ago");
relative_case!(relative_one_month, ts: (2024, 5, 1, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "1 month ago");
relative_case!(relative_two_months, ts: (2024, 4, 15, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "2 months ago");
relative_case!(relative_five_months, ts: (2024, 1, 15, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "5 months ago");
relative_case!(relative_eleven_months, ts: (2023, 7, 15, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "11 months ago");
relative_case!(relative_one_year, ts: (2023, 6, 15, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "1 year ago");
relative_case!(relative_one_year_one_month, ts: (2023, 5, 15, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "1 year, 1 month ago");
relative_case!(relative_one_year_four_months, ts: (2023, 2, 15, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "1 year, 4 months ago");
relative_case!(relative_two_years, ts: (2022, 6, 15, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "2 years ago");
relative_case!(relative_two_years_one_month, ts: (2022, 5, 15, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "2 years, 1 month ago");
relative_case!(relative_four_years_eleven_months, ts: (2019, 7, 15, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "4 years, 11 months ago");
relative_case!(relative_five_years, ts: (2019, 6, 15, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "5 years ago");
relative_case!(relative_five_years_five_months_rounds_down, ts: (2019, 1, 15, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "5 years ago");
relative_case!(relative_five_years_six_months_rounds_up, ts: (2018, 12, 15, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "6 years ago");
relative_case!(relative_ten_years, ts: (2014, 6, 15, 12, 0), reference: (2024, 6, 15, 12, 0), expected: "10 years ago");
relative_case!(relative_days_across_leap, ts: (2024, 2, 28, 12, 0), reference: (2024, 3, 1, 12, 0), expected: "2 days ago");

enhanced_date_case!(enhanced_today_regular, ts: (2024, 6, 15), reference: (2024, 6, 15), expected: "Today");
enhanced_date_case!(enhanced_yesterday_regular, ts: (2024, 6, 14), reference: (2024, 6, 15), expected: "Yesterday");
enhanced_date_case!(enhanced_today_leap, ts: (2024, 2, 29), reference: (2024, 2, 29), expected: "Today");
enhanced_date_case!(enhanced_yesterday_leap, ts: (2024, 2, 28), reference: (2024, 2, 29), expected: "Yesterday");
enhanced_date_case!(enhanced_yesterday_after_leap, ts: (2024, 2, 29), reference: (2024, 3, 1), expected: "Yesterday");
enhanced_date_case!(enhanced_today_new_year, ts: (2024, 1, 1), reference: (2024, 1, 1), expected: "Today");
enhanced_date_case!(enhanced_yesterday_old_year, ts: (2023, 12, 31), reference: (2024, 1, 1), expected: "Yesterday");
enhanced_date_case!(enhanced_yesterday_across_month, ts: (2024, 5, 31), reference: (2024, 6, 1), expected: "Yesterday");
enhanced_date_case!(enhanced_today_midnight_reference, ts: (2000, 12, 31), reference: (2000, 12, 31), expected: "Today");
enhanced_date_case!(enhanced_yesterday_century, ts: (1999, 12, 31), reference: (2000, 1, 1), expected: "Yesterday");

#[test]
fn enhanced_future_date_is_not_today_or_yesterday() {
    let timestamp = dt(2024, 6, 16, 10, 0);
    let reference = dt(2024, 6, 15, 12, 0);
    for result in [
        format_date(timestamp, reference, true),
        format_date_medium(timestamp, reference, true),
    ] {
        assert!(!result.is_empty());
        assert_ne!(result, "Today");
        assert_ne!(result, "Yesterday");
    }
}

#[test]
fn enhanced_older_date_is_not_today_or_yesterday() {
    let timestamp = dt(2020, 1, 2, 10, 0);
    let reference = dt(2024, 6, 15, 12, 0);
    for result in [
        format_date(timestamp, reference, true),
        format_date_medium(timestamp, reference, true),
    ] {
        assert!(!result.is_empty());
        assert_ne!(result, "Today");
        assert_ne!(result, "Yesterday");
    }
}

#[test]
fn non_enhanced_date_and_time_nonempty() {
    let timestamp = dt(2024, 6, 15, 9, 30);
    let reference = dt(2024, 6, 15, 12, 0);
    assert!(!format_date(timestamp, reference, false).is_empty());
    assert!(!format_date_medium(timestamp, reference, false).is_empty());
    assert!(!format_time(timestamp).is_empty());
}

#[test]
fn localized_timestamp_respects_timezone_for_day_boundaries() {
    let timestamp = dt(2024, 6, 15, 22, 0);
    let reference = dt(2024, 6, 17, 0, 0);
    let utc = UtcOffset::from_hms(0, 0, 0).unwrap();
    let plus_three = UtcOffset::from_hms(3, 0, 0).unwrap();
    let plus_one = UtcOffset::from_hms(1, 0, 0).unwrap();
    let minus_five = UtcOffset::from_hms(-5, 0, 0).unwrap();
    assert_eq!(
        format_localized_timestamp(timestamp, reference, utc, TimestampFormat::Relative),
        "2 days ago"
    );
    assert_eq!(
        format_localized_timestamp(timestamp, reference, plus_three, TimestampFormat::Relative),
        "Yesterday"
    );
    assert_eq!(
        format_localized_timestamp(timestamp, reference, plus_one, TimestampFormat::Relative),
        "2 days ago"
    );
    assert_eq!(
        format_localized_timestamp(timestamp, reference, minus_five, TimestampFormat::Relative),
        "Yesterday"
    );
}

#[test]
fn localized_timestamp_minute_difference_across_offsets() {
    let timestamp = dt(2024, 6, 15, 10, 0);
    let reference = dt(2024, 6, 15, 10, 5);
    for (h, m, s) in [(0, 0, 0), (2, 0, 0), (-7, 0, 0), (5, 30, 0)] {
        let offset = UtcOffset::from_hms(h, m, s).unwrap();
        assert_eq!(
            format_localized_timestamp(timestamp, reference, offset, TimestampFormat::Relative),
            "5 minutes ago"
        );
    }
}

#[test]
fn localized_timestamp_hour_boundary_around_midnight() {
    let timestamp = dt(2024, 6, 15, 23, 0);
    let reference = dt(2024, 6, 16, 0, 30);
    let utc = UtcOffset::from_hms(0, 0, 0).unwrap();
    assert_eq!(
        format_localized_timestamp(timestamp, reference, utc, TimestampFormat::Relative),
        "1 hour ago"
    );
    let offset = UtcOffset::from_hms(1, 0, 0).unwrap();
    assert_eq!(
        format_localized_timestamp(timestamp, reference, offset, TimestampFormat::Relative),
        "1 hour ago"
    );
}

#[test]
fn localized_timestamp_absolute_and_medium_nonempty() {
    let timestamp = dt(2024, 6, 15, 9, 30);
    let reference = dt(2024, 6, 15, 12, 0);
    let offset = UtcOffset::from_hms(2, 0, 0).unwrap();
    for format in [
        TimestampFormat::Absolute,
        TimestampFormat::EnhancedAbsolute,
        TimestampFormat::MediumAbsolute,
    ] {
        let result = format_localized_timestamp(timestamp, reference, offset, format);
        assert!(!result.is_empty());
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn enhanced_absolute_today_and_yesterday_prefixes() {
    let reference = dt(2024, 6, 15, 12, 0);
    let today = format_local_timestamp(
        dt(2024, 6, 15, 9, 30),
        reference,
        TimestampFormat::EnhancedAbsolute,
    );
    assert!(today.starts_with("Today at "));
    let yesterday = format_local_timestamp(
        dt(2024, 6, 14, 9, 30),
        reference,
        TimestampFormat::EnhancedAbsolute,
    );
    assert!(yesterday.starts_with("Yesterday at "));
    let older = format_local_timestamp(
        dt(2024, 6, 10, 9, 30),
        reference,
        TimestampFormat::EnhancedAbsolute,
    );
    assert!(!older.is_empty());
    assert!(!older.starts_with("Today at "));
    assert!(!older.starts_with("Yesterday at "));
}

#[test]
fn timestamp_format_traits() {
    let formats = [
        TimestampFormat::Absolute,
        TimestampFormat::EnhancedAbsolute,
        TimestampFormat::MediumAbsolute,
        TimestampFormat::Relative,
    ];
    for format in formats {
        assert!(matches!(
            format,
            TimestampFormat::Absolute
                | TimestampFormat::EnhancedAbsolute
                | TimestampFormat::MediumAbsolute
                | TimestampFormat::Relative
        ));
        assert!(!format!("{format:?}").is_empty());
    }
    assert_ne!(TimestampFormat::Absolute, TimestampFormat::Relative);
}
