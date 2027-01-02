//! The time of a record, and the calendar behind it.
//!
//! The calendar is written here by hand. The core has no time library: it takes a time as
//! written, and it converts a zone to UTC by taking minutes away.

pub(crate) const MICROS_PER_SECOND: i64 = 1_000_000;
pub(crate) const MICROS_PER_MINUTE: i64 = 60 * MICROS_PER_SECOND;
pub(crate) const MICROS_PER_DAY: i64 = 86_400 * MICROS_PER_SECOND;

/// The first year in which a timestamp is valid.
pub(crate) const FIRST_YEAR: i32 = 1990;
/// The last year in which a timestamp is valid.
pub(crate) const LAST_YEAR: i32 = 2100;

/// A moment as microseconds since 1970-01-01 00:00:00, in a 64-bit integer.
///
/// A time that was written with a zone is in UTC. A time that was written without one is
/// taken as written. Times are ordered, the earlier before the later, and copied freely.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time(pub(crate) i64);

impl Time {
    /// The time of a date, with the microseconds since its midnight.
    ///
    /// Returns nothing when the year is outside 1990 to 2100, or when the day does not
    /// exist in that month and year.
    pub(crate) fn from_date(year: i32, month: u32, day: u32, micros_of_day: i64) -> Option<Time> {
        if !(FIRST_YEAR..=LAST_YEAR).contains(&year) || day < 1 || day > days_in_month(year, month)
        {
            return None;
        }
        Some(Time(
            days_from_date(year, month, day) * MICROS_PER_DAY + micros_of_day,
        ))
    }

    /// The time that is `micros` after 1970-01-01 00:00:00 UTC.
    ///
    /// Returns nothing when it is outside the years 1990 to 2100.
    pub(crate) fn from_epoch_micros(micros: i64) -> Option<Time> {
        const FIRST: i64 = days_from_date(FIRST_YEAR, 1, 1) * MICROS_PER_DAY;
        const END: i64 = days_from_date(LAST_YEAR + 1, 1, 1) * MICROS_PER_DAY;
        (FIRST..END).contains(&micros).then_some(Time(micros))
    }

    /// The year, the month and the day of the time.
    pub(crate) fn date(self) -> (i32, u32, u32) {
        date_from_days(self.0.div_euclid(MICROS_PER_DAY))
    }

    /// The same month, day and time of day in another year.
    ///
    /// Returns nothing when the day does not exist in that year, or when the year is
    /// outside 1990 to 2100.
    pub(crate) fn in_year(self, year: i32) -> Option<Time> {
        let (_, month, day) = self.date();
        Time::from_date(year, month, day, self.0.rem_euclid(MICROS_PER_DAY))
    }

    /// The microseconds from 1970-01-01 00:00:00 to the time.
    pub const fn micros(self) -> i64 {
        self.0
    }

    /// The time that is `micros` microseconds later, or earlier for a negative number. It
    /// stops at the ends of what the integer holds.
    #[must_use]
    pub const fn plus_micros(self, micros: i64) -> Time {
        Time(self.0.saturating_add(micros))
    }

    /// Writes the time as ISO 8601 with `T`, such as `2026-03-14T09:15:02`.
    ///
    /// The fraction has 0, 3 or 6 digits, the fewest that lose nothing. With `zoned`, for a
    /// file whose times have a zone, the text ends in `Z`.
    pub fn to_iso(self, zoned: bool) -> String {
        let (year, month, day) = date_from_days(self.0.div_euclid(MICROS_PER_DAY));
        let of_day = self.0.rem_euclid(MICROS_PER_DAY);
        let seconds = of_day / MICROS_PER_SECOND;
        let micros = of_day % MICROS_PER_SECOND;

        let mut text = format!(
            "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
            seconds / 3_600,
            seconds % 3_600 / 60,
            seconds % 60
        );
        if micros % 1_000 != 0 {
            text.push_str(&format!(".{micros:06}"));
        } else if micros != 0 {
            text.push_str(&format!(".{:03}", micros / 1_000));
        }
        if zoned {
            text.push('Z');
        }
        text
    }
}

/// Days from 1970-01-01 to a date of the proleptic Gregorian calendar.
///
/// The month is 1 to 12. The date is not checked: a day that does not exist counts on into
/// the next month.
pub(crate) const fn days_from_date(year: i32, month: u32, day: u32) -> i64 {
    // The year starts on 1 March here, so that the leap day is its last day.
    let year = year as i64 - if month <= 2 { 1 } else { 0 };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_from_march = (month as i64 + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day as i64 - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The year of the moment that is `micros` after 1970-01-01 00:00:00. It is not checked
/// against the valid years.
pub(crate) fn year_of_micros(micros: i64) -> i32 {
    date_from_days(micros.div_euclid(MICROS_PER_DAY)).0
}

/// The year, month and day that is `days` after 1970-01-01.
fn date_from_days(days: i64) -> (i32, u32, u32) {
    // Again in years that start on 1 March.
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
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
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year as i32, month as u32, day as u32)
}

/// The number of days of a month in a year. A month that does not exist has 0 days.
pub(crate) const fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Every fourth year is a leap year, but of the hundreds only every fourth.
const fn is_leap_year(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_days_have_their_numbers() {
        assert_eq!(days_from_date(1970, 1, 1), 0);

        // 2000-01-01: 30 years of 365 days, and 7 leap days from 1972 to 1996.
        // 30 * 365 + 7 = 10,957. Then 31 days of January and 29 of February 2000.
        assert_eq!(days_from_date(2000, 3, 1), 10_957 + 31 + 29);
        assert_eq!(days_from_date(2000, 3, 1), 11_017);

        // 2024-01-01: 54 years, and 13 leap days from 1972 to 2020.
        // 54 * 365 + 13 = 19,723. Then 31 days of January and 28 more days.
        assert_eq!(days_from_date(2024, 2, 29), 19_723 + 31 + 28);
        assert_eq!(days_from_date(2024, 2, 29), 19_782);

        // 2026-01-01: 56 years, and 14 leap days from 1972 to 2024.
        // 56 * 365 + 14 = 20,454. Then 31 days, 28 days and 13 more days.
        assert_eq!(days_from_date(2026, 3, 14), 20_454 + 31 + 28 + 13);
        assert_eq!(days_from_date(2026, 3, 14), 20_526);

        // 2100-01-01: 130 years, and 32 leap days from 1972 to 2096.
        // 130 * 365 + 32 = 47,482. Then 364 more days: 2100 is not a leap year.
        assert_eq!(days_from_date(2100, 12, 31), 47_482 + 364);
        assert_eq!(days_from_date(2100, 12, 31), 47_846);
    }

    #[test]
    fn known_numbers_have_their_days() {
        assert_eq!(date_from_days(0), (1970, 1, 1));
        assert_eq!(date_from_days(-1), (1969, 12, 31));
        assert_eq!(date_from_days(11_017), (2000, 3, 1));
        assert_eq!(date_from_days(19_782), (2024, 2, 29));
        assert_eq!(date_from_days(20_526), (2026, 3, 14));
        assert_eq!(date_from_days(47_846), (2100, 12, 31));
    }

    #[test]
    fn every_day_of_the_valid_years_goes_there_and_back() {
        // 1990-01-01: 20 years, and 5 leap days from 1972 to 1988. 20 * 365 + 5 = 7,305.
        let first = days_from_date(1990, 1, 1);
        assert_eq!(first, 7_305);

        let mut expected = first;
        for year in 1990..=2100 {
            for month in 1..=12 {
                for day in 1..=days_in_month(year, month) {
                    let days = days_from_date(year, month, day);
                    assert_eq!(days, expected, "{year}-{month}-{day} is one day on");
                    assert_eq!(date_from_days(days), (year, month, day));
                    expected += 1;
                }
            }
        }

        // 111 years, and 27 leap days from 1992 to 2096. 111 * 365 + 27 = 40,542.
        assert_eq!(expected - first, 40_542);
    }

    #[test]
    fn a_month_has_its_days() {
        let days = |year| {
            (1..=12)
                .map(|month| days_in_month(year, month))
                .sum::<u32>()
        };
        assert_eq!(days(2026), 365);
        assert_eq!(days(2024), 366);
        assert_eq!(days(2000), 366);
        assert_eq!(days(2100), 365);

        assert_eq!(days_in_month(2026, 4), 30);
        assert_eq!(days_in_month(2026, 12), 31);
        assert_eq!(days_in_month(2026, 0), 0);
        assert_eq!(days_in_month(2026, 13), 0);
    }

    #[test]
    fn a_date_exists_or_it_does_not() {
        let exists = |year, month, day| Time::from_date(year, month, day, 0).is_some();

        assert!(exists(2024, 2, 29));
        assert!(exists(2028, 2, 29));
        assert!(exists(2026, 2, 28));
        assert!(exists(2026, 4, 30));

        assert!(!exists(2026, 2, 29));
        assert!(!exists(2100, 2, 29));
        assert!(!exists(2026, 4, 31));
        assert!(!exists(2026, 13, 1));
        assert!(!exists(2026, 0, 1));
        assert!(!exists(2026, 3, 0));
        assert!(!exists(2026, 3, 32));
    }

    #[test]
    fn only_the_years_1990_to_2100_are_valid() {
        let last_micro = MICROS_PER_DAY - 1;
        assert!(Time::from_date(1989, 12, 31, last_micro).is_none());
        assert!(Time::from_date(1990, 1, 1, 0).is_some());
        assert!(Time::from_date(2100, 12, 31, last_micro).is_some());
        assert!(Time::from_date(2101, 1, 1, 0).is_none());

        let first = Time::from_date(1990, 1, 1, 0).unwrap().0;
        let last = Time::from_date(2100, 12, 31, last_micro).unwrap().0;
        assert!(Time::from_epoch_micros(first - 1).is_none());
        assert_eq!(Time::from_epoch_micros(first), Some(Time(first)));
        assert_eq!(Time::from_epoch_micros(last), Some(Time(last)));
        assert!(Time::from_epoch_micros(last + 1).is_none());
    }

    #[test]
    fn a_time_is_written_back_with_the_fewest_digits() {
        // 09:15:02 is 33,302 seconds after midnight.
        let at =
            |micros| Time::from_date(2026, 3, 14, 33_302 * MICROS_PER_SECOND + micros).unwrap();

        let whole = at(0);
        assert_eq!(whole.to_iso(false), "2026-03-14T09:15:02");
        assert_eq!(whole.to_iso(true), "2026-03-14T09:15:02Z");

        let millis = at(123_000);
        assert_eq!(millis.to_iso(false), "2026-03-14T09:15:02.123");
        assert_eq!(millis.to_iso(true), "2026-03-14T09:15:02.123Z");

        let micros = at(123_456);
        assert_eq!(micros.to_iso(false), "2026-03-14T09:15:02.123456");
        assert_eq!(micros.to_iso(true), "2026-03-14T09:15:02.123456Z");

        let tenths = at(120_000);
        assert_eq!(tenths.to_iso(false), "2026-03-14T09:15:02.120");
        assert_eq!(tenths.to_iso(true), "2026-03-14T09:15:02.120Z");
    }

    #[test]
    fn a_time_before_1970_is_written_back_too() {
        assert_eq!(Time(0).to_iso(false), "1970-01-01T00:00:00");
        assert_eq!(Time(-1).to_iso(false), "1969-12-31T23:59:59.999999");
        assert_eq!(Time(-1_000).to_iso(true), "1969-12-31T23:59:59.999Z");
    }

    #[test]
    fn a_time_moves_to_another_year_when_its_day_exists_there() {
        let noon = 12 * 3_600 * MICROS_PER_SECOND;
        let leap_day = Time::from_date(2024, 2, 29, noon).unwrap();
        assert_eq!(leap_day.date(), (2024, 2, 29));
        assert_eq!(leap_day.in_year(2028), Time::from_date(2028, 2, 29, noon));
        assert_eq!(leap_day.in_year(2026), None);
        assert_eq!(leap_day.in_year(1988), None);

        let last_micro = Time::from_date(2026, 12, 31, MICROS_PER_DAY - 1).unwrap();
        assert_eq!(
            last_micro.in_year(2027).unwrap().to_iso(false),
            "2027-12-31T23:59:59.999999"
        );

        assert_eq!(year_of_micros(0), 1970);
        assert_eq!(year_of_micros(-1), 1969);
        assert_eq!(year_of_micros(last_micro.0), 2026);
        assert_eq!(year_of_micros(last_micro.0 + 1), 2027);
    }

    #[test]
    fn a_time_moves_by_microseconds_and_stops_at_the_ends() {
        let time = Time::from_date(2026, 3, 14, 33_302 * MICROS_PER_SECOND).unwrap();
        assert_eq!(time.micros(), 20_526 * MICROS_PER_DAY + 33_302_000_000);
        assert_eq!(time.plus_micros(1).micros(), time.micros() + 1);
        assert_eq!(
            time.plus_micros(-1).to_iso(false),
            "2026-03-14T09:15:01.999999"
        );
        assert_eq!(time.plus_micros(0), time);
        assert_eq!(Time(i64::MAX - 1).plus_micros(5), Time(i64::MAX));
        assert_eq!(Time(i64::MIN + 1).plus_micros(-5), Time(i64::MIN));
    }

    #[test]
    fn times_are_ordered() {
        let early = Time::from_date(2026, 3, 14, 0).unwrap();
        let late = Time::from_date(2026, 3, 14, 1).unwrap();
        assert!(early < late);
        assert_eq!(early.max(late), late);
    }
}
