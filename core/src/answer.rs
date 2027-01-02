//! What the results of the questions about time share.
//!
//! Every such result names the file as the caller wrote it and the time format that was
//! used, says how the interval was read and where it is, and ends with notes. Those parts
//! are built here once, so that the five questions write them the same way.

use std::path::Path;

use serde::{Serialize, Serializer};

use crate::describe::{year_note, zone_text};
use crate::error::Error;
use crate::index::Index;
use crate::interval::{Interval, Span, locate_interval};
use crate::store::IndexOptions;
use crate::time::{MICROS_PER_SECOND, Time};
use crate::time_arg::{AskedTime, FileTimes};
use crate::timestamp::Zone;

/// A length of time in whole microseconds. It is under zero when it is measured backwards.
///
/// As JSON it is a number of seconds: 90,000,000 microseconds are `90.0`, and 8,805,000
/// are `8.805`. Nothing is calculated with that number: it is made when a result is
/// written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Duration(i64);

impl Duration {
    /// A duration of so many microseconds.
    pub const fn from_micros(micros: i64) -> Duration {
        Duration(micros)
    }

    /// The duration from one time to another: under zero when `to` is the earlier one.
    pub const fn between(from: Time, to: Time) -> Duration {
        Duration(to.0.saturating_sub(from.0))
    }

    /// The whole microseconds of the duration.
    pub const fn micros(self) -> i64 {
        self.0
    }
}

impl Serialize for Duration {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // The nearest number to the seconds, which is written back with the digits of the
        // microseconds and no more.
        serializer.serialize_f64(self.0 as f64 / MICROS_PER_SECOND as f64)
    }
}

/// The interval of a result: how its ends were read, and where it is in the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnsweredInterval {
    /// The first time that is in the interval, as it was read. It is left out when the
    /// caller gave none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// The first time that is not in the interval any more, as it was read. It is left out
    /// when the caller gave none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// The number of the first line of its first record. It is left out when the interval
    /// holds no record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_line: Option<u64>,
    /// The number of its last line: the last line under its last record. It is left out
    /// when the interval holds no record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_line: Option<u64>,
    /// The number of records in it.
    pub records: u64,
}

/// A record in a result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnsweredRecord {
    /// The number of its first line.
    pub line: u64,
    /// Its time as ISO 8601. It ends with `Z` when the times of the file have a zone.
    pub time: String,
    /// The text of its first line, as `read_lines` makes it: without the line end, with
    /// invalid UTF-8 replaced, and cut after 2,000 characters. The record before a gap is
    /// cut after 200.
    pub text: String,
    /// How many bytes of the line the text leaves out. It is left out itself when the
    /// line was not cut.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cut_bytes: Option<u64>,
}

/// The file of a result: the path as the caller wrote it.
pub(crate) fn file_text(path: &Path) -> String {
    path.display().to_string()
}

/// The two ends of an interval as a caller wrote them, read against the index of a file and
/// found in that file.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ends {
    /// The format, the zone and the first and last time of the file.
    pub(crate) times: FileTimes,
    /// The two times, each when it was given.
    pub(crate) interval: Interval,
    /// Where the interval is, or nothing when it holds no record.
    pub(crate) span: Option<Span>,
    /// The zone of the file, when an end was written without a zone and read in that one.
    filled_zone: Option<Zone>,
}

impl Ends {
    /// Reads the two ends, each when it is given, and finds where the interval is.
    ///
    /// A file without timestamps or without a record is refused, and so is a text that is
    /// no time and a `to` that is not after `from`.
    pub(crate) fn find(
        path: &Path,
        index: &Index,
        from: Option<&str>,
        to: Option<&str>,
    ) -> Result<Ends, Error> {
        let times = FileTimes::of(path, index)?;
        let read = |text: Option<&str>| text.map(|text| times.read(text)).transpose();
        let (from, to) = (read(from)?, read(to)?);
        let time = |asked: Option<AskedTime>| asked.map(|asked| asked.time);
        let interval = Interval {
            from: time(from),
            to: time(to),
        };
        let filled = |asked: Option<AskedTime>| asked.and_then(|asked| asked.filled_zone);
        Ok(Ends {
            times,
            interval,
            span: locate_interval(path, index, &interval)?,
            filled_zone: filled(from).or(filled(to)),
        })
    }

    /// The interval as a result holds it.
    pub(crate) fn answered(&self, index: &Index) -> AnsweredInterval {
        let zoned = index.zoned();
        let iso = |time: Option<Time>| time.map(|time| time.to_iso(zoned));
        AnsweredInterval {
            from: iso(self.interval.from),
            to: iso(self.interval.to),
            first_line: self.span.map(|span| span.first_line),
            last_line: self.span.map(|span| span.last_line),
            records: self.span.map_or(0, |span| span.records),
        }
    }

    /// The notes that come first in every result, see [`first_notes`].
    pub(crate) fn first_notes(&self, index: &Index, options: &IndexOptions) -> Vec<String> {
        first_notes(index, options, self.filled_zone)
    }
}

/// The notes that come first in every result of a question about time, in their order and
/// each only when it applies: the zone that a time without one was read in, and the year of
/// a file whose timestamps have none.
///
/// `filled_zone` is the zone of the file, when a time of the caller was read in it. Only an
/// offset is worth a note: a file in UTC writes back the `Z` that says so.
pub(crate) fn first_notes(
    index: &Index,
    options: &IndexOptions,
    filled_zone: Option<Zone>,
) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(zone @ Zone::Offset(_)) = filled_zone {
        notes.push(format!(
            "A time without a zone was read in the zone of the file, {}.",
            zone_text(zone)
        ));
    }
    notes.extend(year_note(index, options));
    notes
}

/// The note of an interval that holds no record. It says what the file covers: from its
/// first record to its latest time.
pub(crate) fn empty_note(index: &Index, times: &FileTimes) -> String {
    let zoned = index.zoned();
    let latest = index.latest_time().unwrap_or(times.last);
    format!(
        "The interval holds no record. The file covers {} to {}.",
        times.first.to_iso(zoned),
        latest.to_iso(zoned)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(micros: i64) -> String {
        serde_json::to_string(&Duration::from_micros(micros)).unwrap()
    }

    #[test]
    fn a_duration_is_written_as_seconds_with_the_digits_of_its_microseconds() {
        assert_eq!(json(90_000_000), "90.0");
        assert_eq!(json(8_805_000), "8.805");
        assert_eq!(json(39_617_000), "39.617");
        assert_eq!(json(0), "0.0");
        assert_eq!(json(1), "1e-6");
        assert_eq!(json(123_456), "0.123456");
        assert_eq!(json(-1_500_000), "-1.5");
        assert_eq!(json(-29_250_000), "-29.25");
        // 111 years, to the microsecond.
        assert_eq!(json(3_502_828_800_123_457), "3502828800.123457");
    }

    #[test]
    fn every_duration_of_whole_milliseconds_reads_back_as_itself() {
        // A step that is no multiple of a round number, over four hours.
        for millis in (0..14_400_000_i64).step_by(7_919) {
            let text = json(millis * 1_000);
            let seconds: f64 = text.parse().unwrap();
            assert_eq!((seconds * 1_000.0).round() as i64, millis, "{text}");
            // No more digits than the milliseconds have.
            let digits = text.split_once('.').map_or(0, |(_, digits)| digits.len());
            assert!(digits <= 3, "{text}");
        }
    }

    #[test]
    fn a_duration_is_measured_from_one_time_to_another() {
        let early = Time(1_000_000);
        let late = Time(3_500_000);
        assert_eq!(Duration::between(early, late).micros(), 2_500_000);
        assert_eq!(Duration::between(late, early).micros(), -2_500_000);
        assert_eq!(Duration::between(late, late), Duration::default());
        assert!(Duration::between(late, early) < Duration::default());
    }
}
