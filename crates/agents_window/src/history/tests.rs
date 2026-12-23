use chrono::NaiveDate;

use super::*;

#[test]
fn sessions_fall_into_calendar_weeks() {
    let date = |month, day| NaiveDate::from_ymd_opt(2026, month, day).expect("a day");
    // A Wednesday.
    let today = date(3, 4);
    for (day, bucket) in [
        (date(3, 5), TimeBucket::Today),
        (date(3, 4), TimeBucket::Today),
        (date(3, 3), TimeBucket::Yesterday),
        (date(3, 2), TimeBucket::ThisWeek),
        (date(3, 1), TimeBucket::PastWeek),
        (date(2, 23), TimeBucket::PastWeek),
        (date(2, 22), TimeBucket::Older),
        (date(1, 1), TimeBucket::Older),
    ] {
        assert_eq!(TimeBucket::of(day, today), bucket, "{day}");
    }
}
