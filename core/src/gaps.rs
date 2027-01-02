//! The longest gaps of a walk: the collector that keeps them, and the read of their texts.
//!
//! The two are kept apart. [`LongestGaps`] is a collector: it sees records, keeps numbers,
//! and knows no file. [`answer_gaps`] opens the file when the walk is over and reads the
//! text of the record before each gap that stayed. So a pass copies no line, and the pass
//! that builds the index can feed the same collector.

use std::fs::File;
use std::io::{Seek, SeekFrom};
use std::ops::ControlFlow;
use std::path::Path;

use serde::Serialize;

use crate::answer::{AnsweredRecord, Duration, Ends, empty_note};
use crate::detect::fill;
use crate::error::Error;
use crate::index::Index;
use crate::read_lines::{CHAR_BYTES, line_text};
use crate::store::cannot_open;
use crate::time::Time;
use crate::walk::{ClockRecord, Collector, Record};

/// How many gaps an answer holds when the caller names no number.
pub const DEFAULT_GAPS: u64 = 10;
/// The most gaps that one answer holds.
pub const MAX_GAPS: u64 = 100;
/// The most characters of the text of the record before a gap. A longer line is cut, so
/// that ten gaps stay under 8 KB whatever the lines are.
pub const GAP_TEXT_CHARS: usize = 200;

/// The record after a gap, as the collector keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeptRecord {
    /// The number of its first line.
    pub line: u64,
    /// The offset of that line in the file.
    pub offset: u64,
    /// Its time.
    pub time: Time,
}

/// A gap as the collector keeps it: numbers only, and no text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeptGap {
    /// The length of the gap in whole microseconds. It is never under zero.
    pub micros: i64,
    /// The record before the gap: the one that set the clock.
    pub before: ClockRecord,
    /// The record after the gap: the one whose gap this is.
    pub after: KeptRecord,
}

/// The collector of the longest gaps: it keeps the longest ones of a walk, and counts all
/// that are at least a minimum.
///
/// The gaps are kept in their order: the longest first, and of two equal gaps the earlier
/// in the file first. That order also decides which gaps stay. The place for them is made
/// once, and nothing is allocated for a record. Once the place is full, a record whose gap
/// is not longer than the shortest one costs one comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LongestGaps {
    /// The gaps that stay, in their order. It never holds more than `limit`.
    kept: Vec<KeptGap>,
    /// The most gaps that stay.
    limit: usize,
    /// The shortest gap that counts, in microseconds.
    min: i64,
    /// The shortest gap that is kept when it comes now: the minimum while there is room,
    /// and one microsecond more than the shortest gap that stays after that.
    enter: i64,
    /// How many gaps were at least the minimum.
    total: u64,
    /// How many records were out of order.
    out_of_order: u64,
}

impl LongestGaps {
    /// A collector that keeps the `limit` longest gaps of at least `min_micros`
    /// microseconds.
    ///
    /// # Panics
    ///
    /// When `limit` is 0.
    pub fn new(limit: usize, min_micros: i64) -> LongestGaps {
        assert!(limit > 0, "a collector keeps at least one gap");
        LongestGaps {
            kept: Vec::with_capacity(limit),
            limit,
            min: min_micros,
            enter: min_micros,
            total: 0,
            out_of_order: 0,
        }
    }

    /// Takes one record of a walk. A collector that does more than this in one walk, such
    /// as the statistics, hands its records on here.
    #[inline]
    pub fn see(&mut self, record: &Record<'_>) {
        // The first record of a walk has no gap.
        let (Some(before), Some(micros)) = (record.before, record.gap()) else {
            return;
        };
        self.out_of_order += u64::from(record.out_of_order());
        self.total += u64::from(micros >= self.min);
        if micros >= self.enter {
            self.keep(KeptGap {
                micros,
                before,
                after: KeptRecord {
                    line: record.line,
                    offset: record.offset,
                    time: record.time,
                },
            });
        }
    }

    /// Puts a gap at its place among the gaps that stay. When the place is full, the last
    /// one goes: the shortest, and of equal ones the latest in the file.
    #[cold]
    fn keep(&mut self, gap: KeptGap) {
        // Behind every gap that is as long: the gaps come in the order of the file, so of
        // two equal ones the earlier stays in front.
        let at = self.kept.partition_point(|kept| kept.micros >= gap.micros);
        if self.kept.len() == self.limit {
            // `at` is before the last one: this gap is longer than it.
            self.kept.pop();
        }
        self.kept.insert(at, gap);
        if let (true, Some(shortest)) = (self.kept.len() == self.limit, self.kept.last()) {
            self.enter = shortest.micros.saturating_add(1);
        }
    }

    /// The gaps that stayed: the longest first, and of two equal gaps the earlier in the
    /// file first.
    pub fn gaps(&self) -> &[KeptGap] {
        &self.kept
    }

    /// How many gaps of the walk were at least the minimum, kept or not.
    pub fn total(&self) -> u64 {
        self.total
    }

    /// How many records of the walk were out of order: earlier than the clock before them.
    /// Each has a gap of zero.
    pub fn out_of_order(&self) -> u64 {
        self.out_of_order
    }
}

impl Collector for LongestGaps {
    #[inline]
    fn record(&mut self, record: Record<'_>) -> ControlFlow<()> {
        self.see(&record);
        ControlFlow::Continue(())
    }
}

/// A gap in a result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Gap {
    /// The length of the gap: the time of `after` minus the time of `before`. It is zero
    /// for a record that is out of order.
    pub seconds: Duration,
    /// The record before the gap: the one that set the clock. It is the record right
    /// before `after`, except after records out of order. Its text is cut after
    /// [`GAP_TEXT_CHARS`] characters.
    pub before: AnsweredRecord,
    /// The record after the gap: the one whose gap this is.
    pub after: GapAfter,
}

/// The record after a gap in a result. `read_lines` reads its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GapAfter {
    /// The number of its first line.
    pub line: u64,
    /// Its time as ISO 8601. It ends with `Z` when the times of the file have a zone.
    pub time: String,
}

/// Makes the gaps of a result from the gaps that a collector kept, in their order: reads
/// the text of the record before each one.
///
/// `path` is the path as the caller wrote it, and `index` is the index of the file that
/// the collector saw. Each gap costs one seek and one read of at most 800 bytes, which is
/// what 200 characters can need. The file is read up to the size that the index knows. When
/// it is shorter now, the error is [`Error::Changed`].
pub fn answer_gaps(path: &Path, index: &Index, kept: &[KeptGap]) -> Result<Vec<Gap>, Error> {
    if kept.is_empty() {
        return Ok(Vec::new());
    }
    let zoned = index.zoned();
    let mut file = File::open(path).map_err(|error| cannot_open(path, error))?;
    let mut head = [0; CHAR_BYTES * GAP_TEXT_CHARS];

    let mut gaps = Vec::with_capacity(kept.len());
    for gap in kept {
        let before = gap.before;
        // The first bytes of the line, as far as the index knows the file.
        let known = index.file.size.saturating_sub(before.offset);
        let wanted = before.len.min(known).min(head.len() as u64) as usize;
        file.seek(SeekFrom::Start(before.offset))
            .map_err(|error| Error::Io(error).at(path))?;
        let read = fill(&mut file, &mut head[..wanted]).map_err(|error| error.at(path))?;
        if read < wanted {
            // The index knows more of the line than the file holds now.
            return Err(Error::Changed(path.to_owned()));
        }
        let (text, cut_bytes) = line_text(&head[..wanted], before.len, GAP_TEXT_CHARS);
        gaps.push(Gap {
            seconds: Duration::from_micros(gap.micros),
            before: AnsweredRecord {
                line: before.line,
                time: before.time.to_iso(zoned),
                text,
                cut_bytes,
            },
            after: GapAfter {
                line: gap.after.line,
                time: gap.after.time.to_iso(zoned),
            },
        });
    }
    Ok(gaps)
}

/// Adds the notes on the gaps of an interval, in their order and each only when it
/// applies: the records out of order, an interval of one record, and an interval of none.
/// They come after the notes that every result of a question about time can have.
pub(crate) fn push_gap_notes(
    notes: &mut Vec<String>,
    index: &Index,
    ends: &Ends,
    out_of_order: u64,
) {
    match out_of_order {
        0 => {}
        1 => notes.push(
            "1 record of the interval is earlier than a record before it. It counts at the \
             time of the latest record before it, with a gap of zero."
                .to_owned(),
        ),
        late => notes.push(format!(
            "{late} records of the interval are earlier than a record before them. Each \
             counts at the time of the latest record before it, with a gap of zero."
        )),
    }
    match ends.span {
        None => notes.push(empty_note(index, &ends.times)),
        Some(span) if span.records == 1 => {
            notes.push("The interval holds one record, so it has no gap.".to_owned());
        }
        Some(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A collector that saw records with these gaps, in this order. The record of gap `n`,
    /// counted from 1, starts at line `n + 1`, and a gap under zero is a record out of
    /// order.
    fn collected(limit: usize, min: i64, gaps: &[i64]) -> LongestGaps {
        let mut longest = LongestGaps::new(limit, min);
        let mut clock = ClockRecord {
            line: 1,
            offset: 0,
            time: Time(1_000_000_000),
            len: 10,
        };
        let record = |line: u64, time: Time, before: Option<ClockRecord>| Record {
            line,
            offset: line * 100,
            time,
            before,
            bytes: b"",
            len: line,
            timestamp_at: 0,
            timestamp_len: 0,
        };
        // The first record of a walk has no gap.
        longest.see(&record(1, clock.time, None));
        for (line, gap) in (2..).zip(gaps) {
            let time = Time(clock.time.0 + gap);
            assert!(
                longest
                    .record(record(line, time, Some(clock)))
                    .is_continue()
            );
            if *gap >= 0 {
                clock = ClockRecord {
                    line,
                    offset: line * 100,
                    time,
                    len: line,
                };
            }
        }
        longest
    }

    /// The gaps that stayed, each as its microseconds and the line of the record after it.
    fn kept(longest: &LongestGaps) -> Vec<(i64, u64)> {
        longest
            .gaps()
            .iter()
            .map(|gap| (gap.micros, gap.after.line))
            .collect()
    }

    #[test]
    fn the_longest_gaps_stay_the_longest_first() {
        let longest = collected(3, 0, &[5, 9, 2, 7, 1, 8]);
        assert_eq!(kept(&longest), [(9, 3), (8, 7), (7, 5)]);
        assert_eq!((longest.total(), longest.out_of_order()), (6, 0));

        // With room for all, every gap stays.
        let longest = collected(100, 0, &[5, 9, 2]);
        assert_eq!(kept(&longest), [(9, 3), (5, 2), (2, 4)]);
        // And a walk of one record has none.
        let longest = collected(3, 0, &[]);
        assert_eq!((kept(&longest), longest.total()), (Vec::new(), 0));
    }

    #[test]
    fn of_two_equal_gaps_the_earlier_is_first_and_the_earlier_stays() {
        let longest = collected(3, 0, &[4, 6, 4, 6, 4]);
        assert_eq!(kept(&longest), [(6, 3), (6, 5), (4, 2)]);
        let longest = collected(1, 0, &[4, 6, 4, 6, 4]);
        assert_eq!(kept(&longest), [(6, 3)]);

        // Eleven equal gaps and room for ten: the last one in the file goes.
        let longest = collected(10, 0, &[7; 11]);
        let lines: Vec<u64> = longest.gaps().iter().map(|gap| gap.after.line).collect();
        assert_eq!(lines, (2..=11).collect::<Vec<u64>>());
        assert_eq!(longest.total(), 11);
        // A longer one after them puts the tenth out, and not the first.
        let mut gaps = vec![7; 11];
        gaps.push(8);
        let longest = collected(10, 0, &gaps);
        let lines: Vec<u64> = longest.gaps().iter().map(|gap| gap.after.line).collect();
        assert_eq!(lines, [13, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    }

    #[test]
    fn the_total_counts_every_gap_of_at_least_the_minimum() {
        let gaps = [5, 9, 2, 7, 1, 8, 7];
        let longest = collected(2, 7, &gaps);
        assert_eq!(kept(&longest), [(9, 3), (8, 7)]);
        assert_eq!(longest.total(), 4);
        // A gap of exactly the minimum counts, and one microsecond less does not.
        let longest = collected(10, 7, &gaps);
        assert_eq!(kept(&longest), [(9, 3), (8, 7), (7, 5), (7, 8)]);
        let longest = collected(10, 10, &gaps);
        assert_eq!((kept(&longest), longest.total()), (Vec::new(), 0));
    }

    #[test]
    fn a_record_out_of_order_has_a_gap_of_zero_and_is_counted() {
        // The third record is 30 earlier than the clock. The fourth is measured from the
        // second, which set the clock.
        let longest = collected(10, 0, &[5, -30, 4]);
        assert_eq!(kept(&longest), [(5, 2), (4, 4), (0, 3)]);
        assert_eq!((longest.total(), longest.out_of_order()), (3, 1));
        let after_the_late_one = longest.gaps()[1];
        assert_eq!(after_the_late_one.before.line, 2);
        assert_eq!(
            after_the_late_one.after.time.0 - after_the_late_one.before.time.0,
            4
        );
        // With a minimum over zero it is still out of order, and no gap.
        let longest = collected(10, 1, &[5, -30, 4]);
        assert_eq!(kept(&longest), [(5, 2), (4, 4)]);
        assert_eq!((longest.total(), longest.out_of_order()), (2, 1));
    }

    #[test]
    fn the_place_for_the_gaps_is_made_once() {
        let mut gaps: Vec<i64> = (1..=500).collect();
        gaps.extend((1..=500).rev());
        let longest = collected(10, 0, &gaps);
        assert_eq!(longest.gaps().len(), 10);
        assert_eq!(longest.kept.capacity(), 10);
        assert_eq!(longest.gaps()[0].micros, 500);
        assert_eq!(longest.gaps()[9].micros, 496);
        assert_eq!(longest.total(), 1_000);
    }
}
