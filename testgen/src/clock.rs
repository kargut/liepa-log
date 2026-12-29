//! The time of a record: milliseconds since the start of the log, written as
//! `2026-03-14 09:15:02.123`.

/// The first record of every generated log is at 2026-03-14 00:00:00.000.
const START_DAY: u64 = days_from_civil(2026, 3, 14);

/// The length of a written time in bytes.
pub(crate) const TIME_LEN: usize = 23;

const MS_PER_DAY: u64 = 86_400_000;

/// Days from 0000-03-01 to the given date. Valid for years from 0.
const fn days_from_civil(year: u64, month: u64, day: u64) -> u64 {
    // The year starts in March, so the leap day is its last day.
    let year = if month <= 2 { year - 1 } else { year };
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    year * 365 + year / 4 - year / 100 + year / 400 + day_of_year
}

/// The year, the month and the day of a count from `days_from_civil`.
const fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = era * 400 + year_of_era + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

/// Appends the time that is `ms` milliseconds after the start of the log.
pub(crate) fn push_time(out: &mut Vec<u8>, ms: u64) {
    let (year, month, day) = civil_from_days(START_DAY + ms / MS_PER_DAY);
    let in_day = ms % MS_PER_DAY;
    push_digits(out, year, 4);
    out.push(b'-');
    push_digits(out, month, 2);
    out.push(b'-');
    push_digits(out, day, 2);
    out.push(b' ');
    push_digits(out, in_day / 3_600_000, 2);
    out.push(b':');
    push_digits(out, in_day / 60_000 % 60, 2);
    out.push(b':');
    push_digits(out, in_day / 1_000 % 60, 2);
    out.push(b'.');
    push_digits(out, in_day % 1_000, 3);
}

/// The same time as a string, for the facts.
pub(crate) fn time_text(ms: u64) -> String {
    let mut out = Vec::with_capacity(TIME_LEN);
    push_time(&mut out, ms);
    String::from_utf8(out).expect("a time is ASCII")
}

/// Appends `number` in exactly `width` digits, with zeros in front.
fn push_digits(out: &mut Vec<u8>, number: u64, width: u32) {
    for place in (0..width).rev() {
        out.push(b'0' + (number / 10_u64.pow(place) % 10) as u8);
    }
}

#[cfg(test)]
mod tests {
    use super::{MS_PER_DAY, TIME_LEN, civil_from_days, days_from_civil, time_text};

    #[test]
    fn the_log_starts_at_midnight_of_the_14th_of_march() {
        assert_eq!(time_text(0), "2026-03-14 00:00:00.000");
        assert_eq!(time_text(0).len(), TIME_LEN);
    }

    #[test]
    fn every_field_is_written() {
        let ms = ((9 * 60 + 15) * 60 + 2) * 1_000 + 123;
        assert_eq!(time_text(ms), "2026-03-14 09:15:02.123");
        assert_eq!(time_text(MS_PER_DAY - 1), "2026-03-14 23:59:59.999");
    }

    #[test]
    fn days_months_and_years_roll_over() {
        assert_eq!(time_text(MS_PER_DAY), "2026-03-15 00:00:00.000");
        assert_eq!(time_text(18 * MS_PER_DAY), "2026-04-01 00:00:00.000");
        assert_eq!(time_text(292 * MS_PER_DAY), "2026-12-31 00:00:00.000");
        assert_eq!(time_text(293 * MS_PER_DAY), "2027-01-01 00:00:00.000");
    }

    #[test]
    fn a_leap_day_is_written() {
        let leap_day = days_from_civil(2028, 2, 29);
        assert_eq!(civil_from_days(leap_day), (2028, 2, 29));
        assert_eq!(civil_from_days(leap_day + 1), (2028, 3, 1));
        assert_eq!(leap_day - days_from_civil(2027, 2, 28), 366);
    }

    #[test]
    fn every_day_of_four_years_goes_there_and_back() {
        let first = days_from_civil(2026, 1, 1);
        let mut previous = civil_from_days(first - 1);
        for days in first..first + 1_461 {
            let (year, month, day) = civil_from_days(days);
            assert_eq!(days_from_civil(year, month, day), days);
            assert!((year, month, day) > previous);
            previous = (year, month, day);
        }
    }
}
