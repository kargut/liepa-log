//! An interval of time, and where it is in a file.
//!
//! A file has a clock: the latest time of the records so far. A record is in an interval
//! when the clock, with this record, is at or after `from` and before `to`. The clock never
//! goes back, so an interval is one run of lines, and a record that was written late stays
//! where it stands in the file.
//!
//! The checkpoints of the index hold the clock, so an end of an interval is found with a
//! search over them and one short read. No question is answered here: the five questions
//! about time all start with [`locate_interval`].

use std::fs::File;
use std::io::{Seek, SeekFrom};
use std::path::Path;

use crate::error::Error;
use crate::index::Index;
use crate::lines::{Counted, LineReader};
use crate::pass::{CarriedYear, record_start};
use crate::store::cannot_open;
use crate::time::Time;
use crate::time_arg::FileTimes;

/// The buffer of the read for an end. A timestamp is in the first bytes of its line, so
/// the first part of a long line is enough, and a short read ends early.
const END_BUFFER_BYTES: usize = 64 * 1024;

/// An interval of time: `from` is inside it, and `to` is outside. Each can be left out.
///
/// Without `from` the interval starts with the first record of the file, and without `to`
/// it goes through the last one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Interval {
    /// The first time that is in the interval.
    pub from: Option<Time>,
    /// The first time that is not in the interval any more.
    pub to: Option<Time>,
}

/// Where an interval is in a file: one run of lines that starts with a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// The number of the first line of its first record.
    pub first_line: u64,
    /// The offset of that line in the file.
    pub offset: u64,
    /// The offset where it ends: the first byte of the first record that is not in it any
    /// more, or the size of the file that the index knows.
    pub end_offset: u64,
    /// The number of its last line: the line before that record, or the last line of the
    /// file. The lines under the last record of the interval belong to it.
    pub last_line: u64,
    /// The number of records in it. It is never 0.
    pub records: u64,
    /// How many bytes were read from the file to find each end: first for `from`, then for
    /// `to`. An end that was left out needs no read.
    pub bytes_read: [u64; 2],
    /// The year that a walk carries into the first record, for a file of the `syslog`
    /// family.
    pub(crate) year: CarriedYear,
}

/// Finds where an interval is in a file.
///
/// Returns nothing when the interval holds no record. `path` is the path as the caller
/// wrote it, and `index` is the index of that file: the file is read up to the size that
/// the index knows, and each end costs one read of at most 4,096 lines.
///
/// A file without timestamps or without a record has no times to ask for, and a `to` that
/// is not after `from` is refused. When the file is shorter than its index says, the error
/// is [`Error::Changed`].
pub fn locate_interval(
    path: &Path,
    index: &Index,
    interval: &Interval,
) -> Result<Option<Span>, Error> {
    let times = FileTimes::of(path, index)?;
    if let (Some(from), Some(to)) = (interval.from, interval.to)
        && to <= from
    {
        let zoned = index.zoned();
        return Err(Error::ToNotAfterFrom {
            from: from.to_iso(zoned),
            to: to.to_iso(zoned),
        });
    }
    let totals = &index.totals;
    let (Some(first), Some(first_offset)) = (&totals.first_record, index.first_record_offset())
    else {
        return Err(Error::NoRecords(path.to_owned(), times.format));
    };
    let first_year = times.first.date().0;

    let mut search = Search {
        path,
        index,
        times: &times,
        file: None,
    };
    let mut bytes_read = [0, 0];

    let start = match interval.from {
        // The first record of the file. The lines before it are in no interval.
        None => Place {
            line: first.line,
            offset: first_offset,
            records: 0,
            year: CarriedYear::starting_in(first_year),
        },
        Some(from) => {
            let (found, read) = search.first_at_or_after(from)?;
            bytes_read[0] = read;
            match found {
                Some(place) => place,
                // The clock never reaches `from`.
                None => return Ok(None),
            }
        }
    };
    let end = match interval.to {
        None => None,
        Some(to) => {
            let (found, read) = search.first_at_or_after(to)?;
            bytes_read[1] = read;
            found
        }
    };
    // Without a record at or after `to`, the interval goes through the end of the file.
    let (end_line, end_offset, end_records) = match end {
        Some(end) => (end.line, end.offset, end.records),
        None => (totals.lines + 1, index.file.size, totals.records),
    };
    if end_records <= start.records {
        return Ok(None);
    }
    Ok(Some(Span {
        first_line: start.line,
        offset: start.offset,
        end_offset,
        last_line: end_line - 1,
        records: end_records - start.records,
        bytes_read,
        year: start.year,
    }))
}

/// The first line of a record, as an end of an interval.
#[derive(Debug, Clone, Copy)]
struct Place {
    /// The number of the line.
    line: u64,
    /// Its offset in the file.
    offset: u64,
    /// The number of records that start before it.
    records: u64,
    /// The year that a read carries into the record.
    year: CarriedYear,
}

/// What the reads for the two ends of one interval share.
struct Search<'a> {
    path: &'a Path,
    index: &'a Index,
    times: &'a FileTimes,
    /// The file, opened by the first read.
    file: Option<File>,
}

impl Search<'_> {
    /// The first record whose clock is at or after `time`, and how many bytes were read to
    /// find it. Nothing when the clock of the file never gets there.
    fn first_at_or_after(&mut self, time: Time) -> Result<(Option<Place>, u64), Error> {
        let (path, index) = (self.path, self.index);
        let format = self.times.format;

        // The time of a checkpoint is the clock before its line. Under the last checkpoint
        // whose clock is not there yet, no record before it can be the one. And the clock
        // before the next checkpoint is there, so the record starts before that line.
        let checkpoints = &index.checkpoints;
        let after = checkpoints
            .partition_point(|checkpoint| checkpoint.time.is_none_or(|clock| clock < time));
        let Some(checkpoint) = after.checked_sub(1).map(|at| checkpoints[at]) else {
            return Ok((None, 0));
        };
        let limit = checkpoints
            .get(after)
            .map_or(index.file.size, |next| next.offset);

        let file = match &mut self.file {
            Some(file) => file,
            none => none.insert(File::open(path).map_err(|error| cannot_open(path, error))?),
        };
        file.seek(SeekFrom::Start(checkpoint.offset))
            .map_err(|error| Error::Io(error).at(path))?;
        let mut counted = Counted::new(&*file);
        let mut reader = LineReader::at_line(&mut counted, checkpoint.offset, checkpoint.line)
            .buffer_size(END_BUFFER_BYTES)
            .up_to(limit);

        // A syslog file has no year in its lines: it goes on from the clock.
        let mut year = match checkpoint.time {
            Some(clock) => CarriedYear::after(clock),
            None => CarriedYear::starting_in(self.times.first.date().0),
        };
        let mut records = checkpoint.records;
        let mut read_to = checkpoint.offset;
        let found = loop {
            let Some(line) = reader.next_line().map_err(|error| error.at(path))? else {
                break None;
            };
            read_to = line.offset + line.len + line.end.width();
            let year_before = year;
            let Some(record) = record_start(format, line.bytes, &mut year) else {
                continue;
            };
            // The clock before this record is before `time`, so the clock is there when
            // the record is.
            if record.time >= time {
                break Some(Place {
                    line: line.number,
                    offset: line.offset,
                    records,
                    year: year_before,
                });
            }
            records += 1;
        };
        drop(reader);

        // The lines ended before the place that the index knows: the file is shorter now.
        if found.is_none() && read_to < limit {
            return Err(Error::Changed(path.to_owned()));
        }
        Ok((found, counted.bytes))
    }
}
