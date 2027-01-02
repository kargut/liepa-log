//! The walk: the records of an interval, handed to a collector in the order of the file.
//!
//! The five questions about time are collectors. Each asks of a record what it needs: the
//! gap for the longest gaps and the statistics, the clock and the first line for the
//! timeline, the lines under a record for a range. The walk is written for all of them and
//! for none in particular.
//!
//! Two parts are kept apart. [`Feed`] turns the lines of a pass into records with a clock
//! and a gap, and knows no file. [`walk`] opens the file, seeks and runs the pass. So the
//! pass that builds the index can feed the same collectors.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::ControlFlow;
use std::path::Path;

use crate::error::Error;
use crate::index::Index;
use crate::interval::Span;
use crate::lines::{Counted, Line, LineReader};
use crate::pass::{RecordStart, Visitor, pass};
use crate::store::cannot_open;
use crate::time::Time;

/// The record that set the clock: the one with the latest time so far. Of two records with
/// the same time it is the later one in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockRecord {
    /// The number of its first line.
    pub line: u64,
    /// The offset of that line in the file.
    pub offset: u64,
    /// Its time, which is the clock.
    pub time: Time,
    /// The full length of its first line in bytes, without the line end. A question that
    /// reads the text of this record after the walk knows with it how much to read, and
    /// how much a cut text leaves out.
    pub len: u64,
}

/// A record as a walk hands it to a collector. It borrows the bytes of its first line, and
/// nothing is copied or allocated for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Record<'a> {
    /// The number of its first line.
    pub line: u64,
    /// The offset of that line in the file.
    pub offset: u64,
    /// Its time.
    pub time: Time,
    /// The record that set the clock before this one: the record before the gap. It is the
    /// record right before, except after records out of order. The first record of a walk
    /// has none.
    pub before: Option<ClockRecord>,
    /// The bytes of its first line, without the line end. Of a line that is longer than
    /// the buffer of the reader, these are the first bytes.
    pub bytes: &'a [u8],
    /// The full length of its first line in bytes, without the line end. It is larger than
    /// `bytes.len()` only for a line that is longer than the buffer of the reader.
    pub len: u64,
    /// The byte of the line where its timestamp starts.
    pub timestamp_at: usize,
    /// The number of bytes the timestamp takes in the line.
    pub timestamp_len: usize,
}

impl Record<'_> {
    /// The gap of the record in whole microseconds: its time minus the clock before it,
    /// and zero for a record that is earlier than the clock. The first record of a walk
    /// has none.
    #[inline]
    pub fn gap(&self) -> Option<i64> {
        self.before
            .map(|before| (self.time.0 - before.time.0).max(0))
    }

    /// The clock with this record: the latest time of the records up to it.
    #[inline]
    pub fn clock(&self) -> Time {
        match self.before {
            Some(before) if before.time > self.time => before.time,
            _ => self.time,
        }
    }

    /// Whether the record is out of order: earlier than the clock before it.
    #[inline]
    pub fn out_of_order(&self) -> bool {
        self.before.is_some_and(|before| self.time < before.time)
    }
}

/// What a walk hands its records to.
pub trait Collector {
    /// Called once for every record, in the order of the file.
    ///
    /// A collector that returns `ControlFlow::Break(())` has enough: the walk ends there,
    /// without an error.
    fn record(&mut self, record: Record<'_>) -> ControlFlow<()>;

    /// Called once for every line that starts no record: it stands under the record that
    /// was handed over last, and belongs to it.
    fn line_under(&mut self) {}
}

/// Turns the lines of a pass into records with a clock and a gap, for a collector. It does
/// not know who reads the file.
///
/// The first record that it sees is the first record of the walk, and has no gap. Lines
/// before that record are handed to nobody.
pub(crate) struct Feed<'c, C> {
    collector: &'c mut C,
    /// The record that set the clock, or nothing before the first record.
    clock: Option<ClockRecord>,
    /// The collector said that it has enough.
    enough: bool,
}

impl<'c, C: Collector> Feed<'c, C> {
    /// A feed before its first record.
    pub(crate) fn new(collector: &'c mut C) -> Self {
        Feed {
            collector,
            clock: None,
            enough: false,
        }
    }

    /// Whether the collector said that it has enough.
    pub(crate) fn had_enough(&self) -> bool {
        self.enough
    }
}

impl<C: Collector> Visitor for Feed<'_, C> {
    #[inline]
    fn line(&mut self, line: Line<'_>, start: Option<RecordStart>) -> ControlFlow<()> {
        let Some(start) = start else {
            if self.clock.is_some() {
                self.collector.line_under();
            }
            return ControlFlow::Continue(());
        };
        let before = self.clock;
        // A record with the time of the clock takes it over: it is the record right
        // before the next gap.
        if before.is_none_or(|clock| start.time >= clock.time) {
            self.clock = Some(ClockRecord {
                line: line.number,
                offset: line.offset,
                time: start.time,
                len: line.len,
            });
        }
        let flow = self.collector.record(Record {
            line: line.number,
            offset: line.offset,
            time: start.time,
            before,
            bytes: line.bytes,
            len: line.len,
            timestamp_at: start.at,
            timestamp_len: start.len,
        });
        if flow.is_break() {
            self.enough = true;
        }
        flow
    }
}

/// Hands the records of an interval to a collector, in the order of the file.
///
/// `span` is where [`locate_interval`](crate::locate_interval) found the interval, in the
/// file that `index` is the index of. `path` is the path as the caller wrote it. The walk
/// reads from the offset where the interval starts to the offset where it ends, and its
/// first record has no gap.
///
/// `stop` is asked before each read of the file. When it says yes, the walk ends with
/// [`Error::Stopped`]. A collector that has enough ends the walk without an error. When the
/// file is shorter than its index says, the error is [`Error::Changed`].
pub fn walk<S, C>(
    path: &Path,
    index: &Index,
    span: &Span,
    stop: S,
    collector: &mut C,
) -> Result<(), Error>
where
    S: FnMut() -> bool,
    C: Collector,
{
    walk_reading(path, index, span, usize::MAX, stop, collector).map(|_| ())
}

/// How many bytes a walk takes from the file with one read, when its collector wants a few
/// records and then has enough.
pub(crate) const FEW_RECORDS_BYTES: usize = 64 * 1024;

/// The walk of [`walk`], which takes at most `piece` bytes from the file with one read, and
/// returns how many bytes it read in all.
///
/// A walk over all of an interval reads as much as its buffer holds. A collector that has
/// enough after fifty records would leave most of that unused, so its walk reads in pieces
/// of [`FEW_RECORDS_BYTES`]. The records and their bytes are the same either way.
pub(crate) fn walk_reading<S, C>(
    path: &Path,
    index: &Index,
    span: &Span,
    piece: usize,
    stop: S,
    collector: &mut C,
) -> Result<u64, Error>
where
    S: FnMut() -> bool,
    C: Collector,
{
    let Some(format) = index.detection.format else {
        return Err(Error::NoTimestamps(path.to_owned()));
    };
    let mut file = File::open(path).map_err(|error| cannot_open(path, error))?;
    file.seek(SeekFrom::Start(span.offset))
        .map_err(|error| Error::Io(error).at(path))?;
    let mut counted = Counted::new(&file);
    let pieces = Pieces {
        source: &mut counted,
        most: piece,
    };
    let reader = LineReader::at_line(pieces, span.offset, span.first_line)
        .up_to(span.end_offset)
        .stop_when(stop);

    let mut year = span.year;
    let mut feed = Feed::new(collector);
    pass(reader, Some(format), &mut year, &mut feed).map_err(|error| error.at(path))?;

    // The lines ended before the end of the interval: the file is shorter now.
    if !feed.had_enough() && counted.bytes < span.end_offset.saturating_sub(span.offset) {
        return Err(Error::Changed(path.to_owned()));
    }
    Ok(counted.bytes)
}

/// Hands on at most `most` bytes of its source for one read.
struct Pieces<R> {
    source: R,
    most: usize,
}

impl<R: Read> Read for Pieces<R> {
    #[inline]
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let len = buf.len().min(self.most);
        self.source.read(&mut buf[..len])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::LineEnd;

    /// What a collector asked of a record: the line, the gap, the line of the record before
    /// the gap, the clock and whether the record is out of order.
    type Asked = (u64, Option<i64>, Option<u64>, i64, bool);

    /// A collector that keeps what it can ask of a record.
    #[derive(Default)]
    struct Kept {
        records: Vec<Asked>,
        lines_under: u64,
    }

    impl Collector for Kept {
        fn record(&mut self, record: Record<'_>) -> ControlFlow<()> {
            self.records.push((
                record.line,
                record.gap(),
                record.before.map(|before| before.line),
                record.clock().0,
                record.out_of_order(),
            ));
            ControlFlow::Continue(())
        }

        fn line_under(&mut self) {
            self.lines_under += 1;
        }
    }

    /// Feeds lines to a collector: a line with a number is a record of that time.
    fn fed(lines: &[Option<i64>]) -> Kept {
        let mut kept = Kept::default();
        let mut feed = Feed::new(&mut kept);
        for (number, time) in (1..).zip(lines) {
            let line = Line {
                number,
                offset: number * 10,
                bytes: b"",
                len: 0,
                end: LineEnd::Lf,
            };
            let start = time.map(|time| RecordStart {
                time: Time(time),
                at: 0,
                len: 0,
            });
            assert!(feed.line(line, start).is_continue());
        }
        assert!(!feed.had_enough());
        kept
    }

    #[test]
    fn a_gap_is_measured_from_the_clock_and_never_from_a_late_record() {
        // The three records of the README: 40, 10 and 41 seconds.
        let kept = fed(&[Some(40), Some(10), Some(41)]);
        assert_eq!(
            kept.records,
            [
                (1, None, None, 40, false),
                (2, Some(0), Some(1), 40, true),
                (3, Some(1), Some(1), 41, false),
            ]
        );
    }

    #[test]
    fn a_record_with_the_time_of_the_clock_is_the_record_before_the_next_gap() {
        let kept = fed(&[Some(5), Some(5), Some(9)]);
        assert_eq!(
            kept.records,
            [
                (1, None, None, 5, false),
                (2, Some(0), Some(1), 5, false),
                (3, Some(4), Some(2), 9, false),
            ]
        );
    }

    #[test]
    fn lines_before_the_first_record_are_handed_to_nobody() {
        let kept = fed(&[None, None, Some(1), None, Some(2), None, None]);
        assert_eq!(kept.lines_under, 3);
        assert_eq!(kept.records.len(), 2);
    }
}
