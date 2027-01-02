//! The pass: one walk over the lines of a part of a file, which finds every record.
//!
//! The index is the first user of the pass. The questions about time are the next ones, so
//! the pass knows nothing of what is kept: it hands every line to a visitor.

use std::io::Read;
use std::ops::ControlFlow;

use crate::error::Error;
use crate::format::{Format, find_timestamp};
use crate::lines::{Line, LineReader};
use crate::time::Time;
use crate::timestamp::{Family, NoYear, When};

/// What a pass knows of a line that starts a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordStart {
    /// The time of the record.
    pub time: Time,
    /// The byte of the line where its timestamp starts.
    pub at: usize,
    /// The number of bytes the timestamp takes in the line.
    pub len: usize,
}

/// What a pass hands its lines to.
pub trait Visitor {
    /// Called once for every line, in the order of the file.
    ///
    /// `line` is what the line reader knows: the number, the offset, the first bytes, the
    /// full length and how the line ended. `record` is there when the line starts a record.
    /// The number and the offset of the line are then those of the record.
    ///
    /// A visitor that returns `ControlFlow::Break(())` has enough: the pass ends there,
    /// without an error, and reads no line after this one.
    fn line(&mut self, line: Line<'_>, record: Option<RecordStart>) -> ControlFlow<()>;
}

/// The year that a pass carries through a file of the `syslog` family, whose timestamps
/// have none.
///
/// A record whose month is more than six months before the month of the record above it is
/// in the next year. A record whose month is more than six months after it is in the year
/// before: a late record across New Year.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CarriedYear {
    /// The year of the record above, or of the first record when there is none above.
    year: i32,
    /// The month of the record above, or 0 when there is none.
    month: u32,
}

impl CarriedYear {
    /// The year to start a file with: its first record is in `year`.
    pub const fn starting_in(year: i32) -> CarriedYear {
        CarriedYear { year, month: 0 }
    }

    /// The year to go on with below a record of the given time.
    pub(crate) fn after(time: Time) -> CarriedYear {
        let (year, month, _) = time.date();
        CarriedYear { year, month }
    }

    /// The year of the last record that was given one, or the year to start with.
    pub const fn year(self) -> i32 {
        self.year
    }

    /// The time of a timestamp without a year, below the records seen so far.
    ///
    /// Returns nothing when the day does not exist in the year it would get. The line is
    /// then not a record, and the carried year stays as it was.
    #[inline]
    pub(crate) fn date(&mut self, written: NoYear) -> Option<Time> {
        let month = written.month();
        let year = if self.month == 0 {
            self.year
        } else if month + 6 < self.month {
            self.year + 1
        } else if month > self.month + 6 {
            self.year - 1
        } else {
            self.year
        };
        let time = written.in_year(year)?;
        self.year = year;
        self.month = month;
        Some(time)
    }
}

/// What a line of a file of the given format starts: a record, or nothing.
///
/// This is what the pass asks for every line, for a caller that reads a few lines itself.
/// `year` is read and changed only by a timestamp without a year.
#[inline]
pub(crate) fn record_start(
    format: Format,
    line: &[u8],
    year: &mut CarriedYear,
) -> Option<RecordStart> {
    let (at, timestamp) = find_timestamp(format, line)?;
    let time = match timestamp.when {
        When::NoYear(written) => year.date(written)?,
        When::Time(time) => time,
    };
    Some(RecordStart {
        time,
        at,
        len: timestamp.len,
    })
}

/// Walks the lines that `reader` gives, finds the records among them and hands every line
/// to `visitor`.
///
/// The reader decides the part of the file: from byte 0 or from a known line, up to the end
/// or to an offset, and when to stop. A line starts a record when the format has a
/// timestamp at its place. Without a format there are lines and no records. The pass ends
/// before the end of the part when the visitor says that it has enough.
///
/// `year` is read and changed only for the `syslog` family. There it says in which year the
/// first record is, and at the end it holds the year of the last one.
pub fn pass<R, S, V>(
    mut reader: LineReader<R, S>,
    format: Option<Format>,
    year: &mut CarriedYear,
    visitor: &mut V,
) -> Result<(), Error>
where
    R: Read,
    S: FnMut() -> bool,
    V: Visitor,
{
    let Some(format) = format else {
        while let Some(line) = reader.next_line()? {
            if visitor.line(line, None).is_break() {
                break;
            }
        }
        return Ok(());
    };

    if format.family == Family::Syslog {
        while let Some(line) = reader.next_line()? {
            let record = record_start(format, line.bytes, year);
            if visitor.line(line, record).is_break() {
                break;
            }
        }
    } else {
        // The four families that write a year pay nothing for the one that does not.
        while let Some(line) = reader.next_line()? {
            let record = match find_timestamp(format, line.bytes) {
                Some((at, timestamp)) => match timestamp.when {
                    When::Time(time) => Some(RecordStart {
                        time,
                        at,
                        len: timestamp.len,
                    }),
                    When::NoYear(_) => None,
                },
                None => None,
            };
            if visitor.line(line, record).is_break() {
                break;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timestamp::{Timestamp, parse_timestamp};

    /// The year that each of the timestamps gets, or nothing for one that is no record.
    fn years(start: i32, written: &[&str]) -> Vec<Option<i32>> {
        let mut carried = CarriedYear::starting_in(start);
        written
            .iter()
            .map(|text| {
                let Some(Timestamp {
                    when: When::NoYear(no_year),
                    ..
                }) = parse_timestamp(Family::Syslog, text.as_bytes(), 0)
                else {
                    panic!("{text} is no syslog timestamp");
                };
                carried.date(no_year).map(|time| {
                    assert_eq!(carried, CarriedYear::after(time));
                    time.date().0
                })
            })
            .collect()
    }

    #[test]
    fn the_year_goes_on_from_december_into_january() {
        let written = ["Dec 31 23:59:59", "Jan  1 00:00:00", "Jan  1 00:00:01"];
        assert_eq!(years(2026, &written), [Some(2026), Some(2027), Some(2027)]);
    }

    #[test]
    fn a_late_record_across_new_year_is_in_the_year_before() {
        let written = [
            "Dec 31 23:59:59",
            "Jan  1 00:00:00",
            "Dec 31 23:59:58",
            "Jan  1 00:00:01",
        ];
        assert_eq!(
            years(2026, &written),
            [Some(2026), Some(2027), Some(2026), Some(2027)]
        );
    }

    #[test]
    fn six_months_apart_is_the_same_year_and_seven_is_not() {
        // Back by six months: a late record of the same year.
        assert_eq!(
            years(2026, &["Jul  1 00:00:00", "Jan  1 00:00:00"]),
            [Some(2026), Some(2026)]
        );
        // Back by seven: the next year.
        assert_eq!(
            years(2026, &["Aug  1 00:00:00", "Jan  1 00:00:00"]),
            [Some(2026), Some(2027)]
        );
        // On by six months: the same year.
        assert_eq!(
            years(2026, &["Jan  1 00:00:00", "Jul  1 00:00:00"]),
            [Some(2026), Some(2026)]
        );
        // On by seven: the year before.
        assert_eq!(
            years(2026, &["Jan  1 00:00:00", "Aug  1 00:00:00"]),
            [Some(2026), Some(2025)]
        );
    }

    #[test]
    fn a_day_that_does_not_exist_leaves_the_year_as_it_was() {
        let written = ["Dec 30 10:00:00", "Feb 29 10:00:00", "Mar  1 10:00:00"];
        // 29 February would be in 2027, which has none. 1 March is still measured from
        // December.
        assert_eq!(years(2026, &written), [Some(2026), None, Some(2027)]);
        assert_eq!(years(2027, &written), [Some(2027), Some(2028), Some(2028)]);
        // As the first record it would be in the year to start with.
        assert_eq!(
            years(2026, &["Feb 29 10:00:00", "Mar  1 10:00:00"]),
            [None, Some(2026)]
        );
    }

    #[test]
    fn a_year_outside_the_valid_years_gives_no_record() {
        assert_eq!(years(1989, &["Mar 14 09:15:02"]), [None]);
        assert_eq!(
            years(2100, &["Dec 31 23:59:59", "Jan  1 00:00:00"]),
            [Some(2100), None]
        );
    }
}
