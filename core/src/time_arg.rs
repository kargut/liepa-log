//! A time as a caller writes it, read as a time of a file.
//!
//! The file writes its times one way, a person writes them another way, and an assistant
//! copies them from an earlier answer. One function reads all of them: [`parse_time`]. It
//! reads no file. The family, the zone, the first and the last record come from the index:
//! a time of day needs the day of the file, and a syslog time needs the year.

use std::path::Path;

use crate::error::Error;
use crate::format::Format;
use crate::index::Index;
use crate::time::{
    FIRST_YEAR, LAST_YEAR, MICROS_PER_DAY, MICROS_PER_MINUTE, MICROS_PER_SECOND, Time,
    days_from_date, days_in_month,
};
use crate::timestamp::{
    NoYear, When, Zone, four_digits, fraction, parse_timestamp, to_utc, two_digits, zone,
};

/// A time that a caller wrote, read as a time of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AskedTime {
    /// The time, in the scale of the file's times: in UTC when they have a zone, as written
    /// when they have none.
    pub time: Time,
    /// The zone of the file, when the text had no zone and was read in that one: UTC or an
    /// offset. Nothing when the text had a zone, or when the times of the file have none.
    pub filled_zone: Option<Zone>,
}

/// Reads a time as a caller wrote it, as a time of the file that `index` is the index of.
///
/// The text is the file's own form, a date and a time such as `2026-03-14T11:52:02`, a date
/// alone or a time of day. A text without a zone is read in the zone of the file. A time of
/// day gets the day of the file, and a syslog time the year that puts it inside the file or
/// nearest to it. `path` is the path as the caller wrote it: the error of a file that has
/// no times names it.
pub fn parse_time(text: &str, path: &Path, index: &Index) -> Result<AskedTime, Error> {
    FileTimes::of(path, index)?.read(text)
}

/// What a question about time needs to know of a file: the format, the zone, and the times
/// of the first and of the last record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileTimes {
    /// The format of the timestamps.
    pub(crate) format: Format,
    /// The zone of the file: none, UTC or an offset.
    pub(crate) zone: Zone,
    /// The time of the first record.
    pub(crate) first: Time,
    /// The time of the last record. It is not the latest one when records are out of order.
    pub(crate) last: Time,
}

impl FileTimes {
    /// The times of a file, for a question about time.
    ///
    /// A file with no format is [`Error::NoTimestamps`], and a file with a format and no
    /// record is [`Error::NoRecords`]. Both name `path`, the path as the caller wrote it.
    pub(crate) fn of(path: &Path, index: &Index) -> Result<FileTimes, Error> {
        let Some(format) = index.detection.format else {
            return Err(Error::NoTimestamps(path.to_owned()));
        };
        let totals = &index.totals;
        let (Some(first), Some(last)) = (&totals.first_record, &totals.last_record) else {
            return Err(Error::NoRecords(path.to_owned(), format));
        };
        Ok(FileTimes {
            format,
            zone: index.zone().unwrap_or(Zone::None),
            first: first.time,
            last: last.time,
        })
    }

    /// Reads a time as a caller wrote it. The four forms are tried in their order, and the
    /// whole text must be one of them.
    pub(crate) fn read(&self, text: &str) -> Result<AskedTime, Error> {
        let bytes = text.as_bytes();

        // The file's own form: the parser of the family must use every byte.
        let own = parse_timestamp(self.format.family, bytes, 0)
            .filter(|timestamp| timestamp.len == bytes.len());
        if let Some(timestamp) = own {
            let time = match timestamp.when {
                // With a zone, the parser has converted it to UTC.
                When::Time(time) => time,
                When::NoYear(written) => self.in_a_year(text, written)?,
            };
            return self.in_the_scale(text, time, timestamp.zone);
        }

        let written = Written::read(bytes).ok_or_else(|| Error::NotATime(text.to_owned()))?;
        let wrong = |why: String| Error::NoSuchTime {
            text: text.to_owned(),
            why,
        };
        let day = match written.date {
            Some((year, _, _)) if !(FIRST_YEAR..=LAST_YEAR).contains(&year) => {
                return Err(wrong(format!("the year is {FIRST_YEAR} to {LAST_YEAR}")));
            }
            Some((year, month, day)) if day < 1 || day > days_in_month(year, month) => {
                let date = date_text(year, month, day);
                return Err(wrong(format!("{date} does not exist")));
            }
            Some((year, month, day)) => Some(days_from_date(year, month, day)),
            None => None,
        };
        let micros_of_day = match written.clock {
            Some(clock) if clock.hour > 23 => return Err(wrong("the hour is 00 to 23".into())),
            Some(clock) if clock.minute > 59 => {
                return Err(wrong("the minute is 00 to 59".into()));
            }
            Some(clock) if clock.second > 60 => {
                return Err(wrong("the second is 00 to 60".into()));
            }
            // Second 60 is read as the second after 59, as in a file.
            Some(clock) => {
                i64::from(clock.hour * 3_600 + clock.minute * 60 + clock.second) * MICROS_PER_SECOND
                    + clock.micros
            }
            // A date alone is midnight at the start of that day.
            None => 0,
        };
        let day = match day {
            Some(day) => day,
            None => self.day_of_the_file(text)?,
        };
        let time = Time(day * MICROS_PER_DAY + micros_of_day);
        self.in_the_scale(text, to_utc(time, written.zone), written.zone)
    }

    /// The time in the scale of the file's times. `time` is in UTC when the text had a
    /// zone, and as written when it had none.
    fn in_the_scale(&self, text: &str, time: Time, written: Zone) -> Result<AskedTime, Error> {
        match (written, self.zone) {
            (Zone::None, Zone::None) => Ok(AskedTime {
                time,
                filled_zone: None,
            }),
            // The text says no zone: it means the clock that the file writes.
            (Zone::None, of_file) => Ok(AskedTime {
                time: to_utc(time, of_file),
                filled_zone: Some(of_file),
            }),
            // The file does not say where its times are.
            (_, Zone::None) => Err(Error::ZoneNotInFile(text.to_owned())),
            (_, _) => Ok(AskedTime {
                time,
                filled_zone: None,
            }),
        }
    }

    /// The day of the file for a time of day, in days since 1970-01-01: the day of the
    /// first record, in the zone of the file. The last record must be on the same day.
    fn day_of_the_file(&self, text: &str) -> Result<i64, Error> {
        let day = |time: Time| in_zone(time, self.zone).0.div_euclid(MICROS_PER_DAY);
        let (first, last) = (day(self.first), day(self.last));
        if first != last {
            let day_text = |day: i64| {
                let (year, month, day) = Time(day * MICROS_PER_DAY).date();
                date_text(year, month, day)
            };
            return Err(Error::NoDate {
                text: text.to_owned(),
                first_day: day_text(first),
                last_day: day_text(last),
            });
        }
        Ok(first)
    }

    /// The time of a timestamp without a year: in the year, from the year of the first
    /// record to the year of the last, that puts it inside the file. When no year does, in
    /// the year that puts it nearest to the file, and of two that are as near in the later.
    fn in_a_year(&self, text: &str, written: NoYear) -> Result<Time, Error> {
        let (early, late) = (self.first.min(self.last), self.first.max(self.last));
        let years = early.date().0..=late.date().0;

        // How far from the file the time is in each year where its day exists.
        let mut best: Option<(i64, Time)> = None;
        for year in years.clone() {
            let Some(time) = written.in_year(year) else {
                continue;
            };
            let away = if time < early {
                early.0 - time.0
            } else if time > late {
                time.0 - late.0
            } else {
                0
            };
            // The years go up, so the later of two that are as near stays.
            if best.is_none_or(|(nearest, _)| away <= nearest) {
                best = Some((away, time));
            }
        }
        best.map(|(_, time)| time).ok_or_else(|| {
            let days: Vec<String> = years
                .map(|year| date_text(year, written.month(), written.day()))
                .collect();
            let why = match days.as_slice() {
                [one] => format!("{one} does not exist"),
                [before @ .., last] => format!("{} and {last} do not exist", before.join(", ")),
                [] => "the day does not exist".to_owned(),
            };
            Error::NoSuchTime {
                text: text.to_owned(),
                why,
            }
        })
    }
}

/// What a clock in the zone shows at a time of the file: the other way round from
/// [`to_utc`]. A time of a file without a zone is what its clock showed.
fn in_zone(time: Time, zone: Zone) -> Time {
    match zone {
        Zone::Offset(minutes) => Time(time.0 + i64::from(minutes) * MICROS_PER_MINUTE),
        Zone::None | Zone::Utc => time,
    }
}

/// A date as `2026-03-14`.
fn date_text(year: i32, month: u32, day: u32) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

/// What a text says that is a date and a time, a date alone or a time of day. Its numbers
/// are as written: whether the day exists and the hour is one is not checked yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Written {
    /// The year, the month and the day, or nothing for a time of day.
    date: Option<(i32, u32, u32)>,
    /// The time of day, or nothing for a date alone.
    clock: Option<Clock>,
    /// The zone. Only a date with a time can have one.
    zone: Zone,
}

/// A time of day as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Clock {
    hour: u32,
    minute: u32,
    /// 0 when the seconds were left out.
    second: u32,
    /// The fraction of the second in microseconds. What is finer is cut.
    micros: i64,
}

impl Written {
    /// Reads a text that is all of one of three forms: `2026-03-14`, then `T`, `t` or one
    /// space, then a time of day, then a zone or none. Or `2026-03-14` alone. Or a time of
    /// day alone. Returns nothing when the text is none of them, or when a byte is left
    /// over.
    fn read(text: &[u8]) -> Option<Written> {
        let Some(date) = date(text) else {
            let (clock, len) = time_of_day(text)?;
            return (len == text.len()).then_some(Written {
                date: None,
                clock: Some(clock),
                zone: Zone::None,
            });
        };
        let rest = &text[10..];
        let Some(between) = rest.first() else {
            return Some(Written {
                date: Some(date),
                clock: None,
                zone: Zone::None,
            });
        };
        if !matches!(between, b'T' | b't' | b' ') {
            return None;
        }
        let (clock, len) = time_of_day(&rest[1..])?;
        let after = &rest[1 + len..];
        let (zone, zone_len) = zone(after);
        (zone_len == after.len()).then_some(Written {
            date: Some(date),
            clock: Some(clock),
            zone,
        })
    }
}

/// The date at the start of `bytes`, as `2026-03-14`: ten bytes.
fn date(bytes: &[u8]) -> Option<(i32, u32, u32)> {
    let d: &[u8; 10] = bytes.first_chunk()?;
    if d[4] != b'-' || d[7] != b'-' {
        return None;
    }
    Some((
        four_digits(d[0], d[1], d[2], d[3])?,
        two_digits(d[5], d[6])?,
        two_digits(d[8], d[9])?,
    ))
}

/// The time of day at the start of `bytes`, and the bytes it takes: `11:52`, `11:52:02`,
/// or `11:52:02` with a fraction of 1 to 9 digits behind `.` or `,`.
fn time_of_day(bytes: &[u8]) -> Option<(Clock, usize)> {
    let t: &[u8; 5] = bytes.first_chunk()?;
    if t[2] != b':' {
        return None;
    }
    let hour = two_digits(t[0], t[1])?;
    let minute = two_digits(t[3], t[4])?;
    let (second, micros, len) = match bytes.get(5..8) {
        Some(&[b':', tens, ones]) => {
            let second = two_digits(tens, ones)?;
            let (micros, fraction_len) = fraction(&bytes[8..], true)?;
            (second, micros, 8 + fraction_len)
        }
        // What stands here is not the seconds. The caller sees that it is left over.
        _ => (0, 0, 5),
    };
    let clock = Clock {
        hour,
        minute,
        second,
        micros,
    };
    Some((clock, len))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The date, the time of day and the zone that a text says.
    type Parts = (Option<(i32, u32, u32)>, Option<(u32, u32, u32, i64)>, Zone);

    fn read(text: &str) -> Option<Parts> {
        Written::read(text.as_bytes()).map(|written| {
            let clock = written
                .clock
                .map(|clock| (clock.hour, clock.minute, clock.second, clock.micros));
            (written.date, clock, written.zone)
        })
    }

    #[test]
    fn a_date_a_time_of_day_and_both_are_read() {
        let date = Some((2026, 3, 14));
        assert_eq!(read("2026-03-14"), Some((date, None, Zone::None)));
        assert_eq!(
            read("11:52"),
            Some((None, Some((11, 52, 0, 0)), Zone::None))
        );
        assert_eq!(
            read("11:52:02.25"),
            Some((None, Some((11, 52, 2, 250_000)), Zone::None))
        );
        for text in [
            "2026-03-14T11:52:02",
            "2026-03-14t11:52:02",
            "2026-03-14 11:52:02",
        ] {
            assert_eq!(
                read(text),
                Some((date, Some((11, 52, 2, 0)), Zone::None)),
                "{text}"
            );
        }
        // What is finer than a microsecond is cut.
        assert_eq!(
            read("2026-03-14T11:52:02,123456789"),
            Some((date, Some((11, 52, 2, 123_456)), Zone::None))
        );
    }

    #[test]
    fn a_zone_follows_the_seconds_the_fraction_or_the_minutes() {
        let zone = |text: &str| read(text).map(|(_, _, zone)| zone);
        assert_eq!(zone("2026-03-14T11:52:02Z"), Some(Zone::Utc));
        assert_eq!(zone("2026-03-14T11:52:02z"), Some(Zone::Utc));
        assert_eq!(zone("2026-03-14T11:52:02+02:00"), Some(Zone::Offset(120)));
        assert_eq!(zone("2026-03-14T11:52:02.5-0500"), Some(Zone::Offset(-300)));
        assert_eq!(zone("2026-03-14 11:52+02"), Some(Zone::Offset(120)));
        assert_eq!(zone("2026-03-14T11:52Z"), Some(Zone::Utc));

        // Not after a space, not on a date alone and not on a time of day.
        assert_eq!(read("2026-03-14T11:52:02 Z"), None);
        assert_eq!(read("2026-03-14Z"), None);
        assert_eq!(read("2026-03-14+02:00"), None);
        assert_eq!(read("11:52Z"), None);
        assert_eq!(read("11:52:02+02:00"), None);
        // 19 hours are no zone.
        assert_eq!(read("2026-03-14T11:52:02+19:00"), None);
    }

    #[test]
    fn the_numbers_are_read_as_written() {
        // Whether they exist is asked later, so that the answer can name the part.
        assert_eq!(
            read("2026-02-30T25:61:99"),
            Some((Some((2026, 2, 30)), Some((25, 61, 99, 0)), Zone::None))
        );
        assert_eq!(
            read("0000-00-00"),
            Some((Some((0, 0, 0)), None, Zone::None))
        );
    }

    #[test]
    fn a_text_with_a_byte_too_few_or_too_many_is_not_read() {
        for text in [
            "",
            " ",
            "2026-03-14T",
            "2026-03-14 ",
            "2026-03-14 11",
            "2026-03-14  11:52",
            "2026-03-14_11:52",
            "2026-03-14T11:52:",
            "2026-03-14T11:52:0",
            "2026-03-14T11:52:02.",
            "2026-03-14T11:52:02,",
            "2026-03-14T11:52:020",
            "2026-03-14T11:52:02.1234567890",
            "2026-3-14",
            "2026/03/14",
            "2026-03-1",
            "2026-03-140",
            "20260314",
            "11",
            "11:",
            "11:5",
            "11:520",
            "11:52:",
            "11:52:0",
            "11:52:02.",
            "1:52",
            "11.52",
            " 11:52",
            "11:52 ",
            "11:52\n",
            "１１:52",
        ] {
            assert_eq!(read(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_clock_in_a_zone_is_ahead_of_utc_in_the_east() {
        // 22:10 in UTC is ten minutes after midnight two hours to the east.
        let utc = Time::from_date(2026, 3, 14, (22 * 60 + 10) * MICROS_PER_MINUTE).unwrap();
        let east = in_zone(utc, Zone::Offset(120));
        assert_eq!(east.to_iso(false), "2026-03-15T00:10:00");
        assert_eq!(to_utc(east, Zone::Offset(120)), utc);

        let west = in_zone(utc, Zone::Offset(-300));
        assert_eq!(west.to_iso(false), "2026-03-14T17:10:00");
        assert_eq!(in_zone(utc, Zone::Utc), utc);
        assert_eq!(in_zone(utc, Zone::None), utc);
    }
}
