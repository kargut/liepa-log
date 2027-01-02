//! The index of a file: what one pass over all of it leaves behind.
//!
//! Checkpoints find a line by its number or by its time without reading the file from the
//! start. Totals are what `describe` reports. An index does not change once it is built, so
//! it is read from several threads without a lock. A file that grew gets a new index, made
//! from the old one.

use std::fs::File;
use std::io::{Seek, SeekFrom};
use std::ops::ControlFlow;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::detect::{Detection, detect, fill};
use crate::error::Error;
use crate::format::{Format, TimeFormat};
use crate::lines::{Counted, Line, LineEnd, LineReader};
use crate::pass::{CarriedYear, RecordStart, Visitor, pass};
use crate::time::{FIRST_YEAR, LAST_YEAR, MICROS_PER_DAY, Time, year_of_micros};
use crate::timestamp::{Family, Zone, parse_timestamp};

/// The distance between two checkpoints, in lines.
pub const CHECKPOINT_LINES: u64 = 4_096;

/// How many bytes at the start of a file are kept to know the file again.
const HEAD_BYTES: u64 = 4_096;

/// The year in the progress of a file whose timestamps have a year. It is never read.
const NO_YEAR: i32 = 0;

/// A line whose place in the file is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checkpoint {
    /// The number of the line.
    pub line: u64,
    /// The offset of its first byte in the file.
    pub offset: u64,
    /// The highest time of the records that start before the line. It is absent while no
    /// record has started. It never goes down from one checkpoint to the next.
    pub time: Option<Time>,
    /// The number of records that start before the line.
    pub records: u64,
}

/// The first or the last record of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordMark {
    /// The number of its first line.
    pub line: u64,
    /// Its time.
    pub time: Time,
    /// Its timestamp as the file writes it, with invalid UTF-8 replaced.
    pub written: String,
}

/// What a pass counted in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Totals {
    /// The size of the file in bytes.
    pub bytes: u64,
    /// The lines.
    pub lines: u64,
    /// The records.
    pub records: u64,
    /// The first record, or nothing for a file with no record.
    pub first_record: Option<RecordMark>,
    /// The last record. Its time is not the latest one when records are out of order.
    pub last_record: Option<RecordMark>,
    /// The records that are out of order: each is earlier than the clock before it, the
    /// latest time of the records above it.
    pub out_of_order: u64,
    /// The length of the longest line in bytes, without its line end. A line over 1 MB is
    /// counted in full.
    pub longest_line: u64,
    /// The lines that end with `\r\n`.
    pub crlf_lines: u64,
    /// The lines before the first record. They belong to no record. In a file with no
    /// record these are all lines.
    pub lines_before_first_record: u64,
}

/// What a file looked like when its index was built. A file is known again by these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileState {
    /// Its size in bytes when it was opened. The pass read up to here.
    pub size: u64,
    /// Its modified time.
    pub modified: SystemTime,
    /// Its first 4 KB, or all of it when it is shorter.
    pub head: Vec<u8>,
}

impl FileState {
    /// Asks an open file for its size and its modified time, and reads its first 4 KB.
    pub(crate) fn of(mut file: &File) -> Result<FileState, Error> {
        let metadata = file.metadata()?;
        let size = metadata.len();
        // At most 4,096, so it fits.
        let mut head = vec![0; size.min(HEAD_BYTES) as usize];
        file.seek(SeekFrom::Start(0))?;
        let read = fill(&mut file, &mut head)?;
        head.truncate(read);
        Ok(FileState {
            size,
            modified: metadata.modified()?,
            head,
        })
    }
}

/// The index of a file: the checkpoints and the totals of one pass over all of it, with the
/// format the pass used and what the file looked like.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Index {
    /// One checkpoint for line 1 and one for every 4,096th line after it, in the order of
    /// the file. A file with no line has none.
    pub checkpoints: Vec<Checkpoint>,
    /// What the pass counted.
    pub totals: Totals,
    /// The format that detection found or the caller gave, with the counts of the sample.
    /// For a file that grew, the counts are those of the sample that was read first.
    pub detection: Detection,
    /// What the file looked like when it was opened for the pass.
    pub file: FileState,
    /// How many bytes the passes read that made this index from the one before it, or from
    /// nothing. The sample of detection, the first 4 KB and the timestamp of the last
    /// record are not counted.
    pub bytes_read: u64,
    /// The offset of the first line of the first record. It is 0 for a file with no record.
    first_record_offset: u64,
    /// The clock at the end of the file: the latest time of its records.
    latest: Option<Time>,
    /// Where a pass goes on when the file has grown.
    resume: Progress,
}

impl Index {
    /// Builds the index of a file from its first byte: detects the format, and passes over
    /// the whole file. A syslog file is passed over a second time when the first pass ended
    /// in another year than its last record should have.
    pub(crate) fn build<S: FnMut() -> bool>(
        mut file: &File,
        state: FileState,
        given: Option<TimeFormat>,
        year: Option<i32>,
        checkpoint_lines: u64,
        stop: &mut S,
    ) -> Result<Index, Error> {
        let detection = detect(&mut file, given)?;
        let format = detection.format;
        let syslog = format.is_some_and(|format| format.family == Family::Syslog);
        let modified = micros_since_1970(state.modified);

        // The first guess: the first record is in the year the caller gave, or in the year
        // of the modified time.
        let guess = match year {
            _ if !syslog => NO_YEAR,
            Some(year) => year,
            None => year_of_micros(modified).clamp(FIRST_YEAR, LAST_YEAR),
        };
        let mut run = Run::new(Progress::start(guess), Vec::new(), checkpoint_lines);
        let mut bytes_read = run.walk(file, state.size, format, stop)?;

        if let (true, Some(last)) = (syslog, run.progress.last) {
            let ended = last.time.date().0;
            let right = match year {
                Some(year) => Some(year),
                None => newest_year(last.time, modified),
            };
            // A third pass never runs: what the second one ends with stands.
            if let Some(right) = right.filter(|&right| right != ended) {
                let start = Progress::start(guess + right - ended);
                run = Run::new(start, Vec::new(), checkpoint_lines);
                bytes_read += run.walk(file, state.size, format, stop)?;
            }
        }
        run.finish(file, state, detection, bytes_read)
    }

    /// The index of the same file after it grew: the pass goes on from the end of the last
    /// complete line that this index knows. The format and the years stay.
    pub(crate) fn grown<S: FnMut() -> bool>(
        &self,
        file: &File,
        state: FileState,
        checkpoint_lines: u64,
        stop: &mut S,
    ) -> Result<Index, Error> {
        let progress = self.resume;
        let mut checkpoints = self.checkpoints.clone();
        // A last line with no line end may have made a checkpoint. It is read again.
        let kept = (progress.next_line - 1).div_ceil(checkpoint_lines);
        checkpoints.truncate(usize::try_from(kept).unwrap_or(usize::MAX));

        let mut run = Run::new(progress, checkpoints, checkpoint_lines);
        let bytes_read = run.walk(file, state.size, self.detection.format, stop)?;
        run.finish(file, state, self.detection.clone(), bytes_read)
    }

    /// One timestamp as the file writes it, with its zone: of the sample, or of the first
    /// record when the format was given and no sampled line has it. Nothing when no
    /// timestamp was seen.
    pub(crate) fn example(&self) -> Option<(&str, Zone)> {
        match (&self.detection.example, self.detection.format) {
            (Some(example), _) => Some((example.written.as_str(), example.zone)),
            (None, Some(format)) => self.totals.first_record.as_ref().and_then(|first| {
                let timestamp = parse_timestamp(format.family, first.written.as_bytes(), 0)?;
                Some((first.written.as_str(), timestamp.zone))
            }),
            (None, None) => None,
        }
    }

    /// The zone of the file: the zone of its example timestamp, which is none, UTC or an
    /// offset. Nothing when no timestamp was seen.
    pub fn zone(&self) -> Option<Zone> {
        self.example().map(|(_, zone)| zone)
    }

    /// Whether the times of the file have a zone. They are then in UTC, and written back
    /// with `Z`.
    pub fn zoned(&self) -> bool {
        self.zone().is_some_and(|zone| zone != Zone::None)
    }

    /// The latest time of the records of the file: its clock at the end. It is later than
    /// the time of the last record when that one is out of order. Nothing for a file with
    /// no record.
    pub fn latest_time(&self) -> Option<Time> {
        self.latest
    }

    /// The offset of the first line of the first record, or nothing for a file with no
    /// record.
    pub(crate) fn first_record_offset(&self) -> Option<u64> {
        self.totals
            .first_record
            .as_ref()
            .map(|_| self.first_record_offset)
    }

    /// Whether the last line of the file had no line end when the pass read it.
    pub(crate) fn last_line_is_open(&self) -> bool {
        // Such a line is counted, and the next pass starts with it again.
        self.resume.next_line <= self.totals.lines
    }

    /// Whether a file that is larger now can be this file with more lines: it has a format,
    /// and the bytes that were its first 4 KB are still there.
    pub(crate) fn goes_on_in(&self, state: &FileState) -> bool {
        self.detection.format.is_some()
            && state.size > self.file.size
            && state.head.starts_with(&self.file.head)
    }
}

/// The newest year in which a record is not later than the modified time of its file, with
/// 24 hours of room: the modified time is in UTC, and the times of the file are as written.
fn newest_year(record: Time, modified: i64) -> Option<i32> {
    let limit = modified.saturating_add(MICROS_PER_DAY);
    let newest = year_of_micros(limit).min(LAST_YEAR);
    (FIRST_YEAR..=newest)
        .rev()
        .find(|&year| record.in_year(year).is_some_and(|time| time.0 <= limit))
}

/// A moment as microseconds since 1970-01-01 00:00:00 UTC.
fn micros_since_1970(moment: SystemTime) -> i64 {
    let micros = |duration: std::time::Duration| i64::try_from(duration.as_micros());
    match moment.duration_since(UNIX_EPOCH) {
        Ok(after) => micros(after).unwrap_or(i64::MAX),
        Err(before) => micros(before.duration()).map_or(i64::MIN, |micros| -micros),
    }
}

/// A record that a pass has seen. Its timestamp as written is not copied: it is read from
/// the file when the pass ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SeenRecord {
    line: u64,
    time: Time,
    /// The offset of its timestamp in the file.
    at: u64,
    /// The length of its timestamp.
    len: usize,
}

impl SeenRecord {
    /// The record with its timestamp as the file writes it.
    fn mark(self, file: &File) -> Result<RecordMark, Error> {
        Ok(RecordMark {
            line: self.line,
            time: self.time,
            written: read_text(file, self.at, self.len)?,
        })
    }
}

/// What a pass has counted up to a line, and so where the next pass goes on.
///
/// It is plain numbers that are copied as one. The pass changes it for every line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Progress {
    /// The offset of the next line.
    next_offset: u64,
    /// The number of the next line.
    next_line: u64,
    records: u64,
    out_of_order: u64,
    longest_line: u64,
    crlf_lines: u64,
    first: Option<SeenRecord>,
    /// The offset of the first line of the first record.
    first_offset: u64,
    last: Option<SeenRecord>,
    /// The clock: the highest time of the records so far.
    highest: Option<Time>,
    /// The year of the first record of a syslog file, for as long as there is no record.
    year: i32,
}

impl Progress {
    /// Before line 1.
    fn start(year: i32) -> Progress {
        Progress {
            next_offset: 0,
            next_line: 1,
            records: 0,
            out_of_order: 0,
            longest_line: 0,
            crlf_lines: 0,
            first: None,
            first_offset: 0,
            last: None,
            highest: None,
            year,
        }
    }

    /// The year that a pass carries on from here.
    fn carried_year(&self) -> CarriedYear {
        match self.last {
            Some(last) => CarriedYear::after(last.time),
            None => CarriedYear::starting_in(self.year),
        }
    }
}

/// One pass that builds an index: the visitor of the pass.
struct Run {
    progress: Progress,
    /// The progress before a last line with no line end. Such a line may be half written,
    /// so it is counted now and read again when the file has grown.
    before_open_line: Option<Progress>,
    checkpoints: Vec<Checkpoint>,
    /// The number of the line that gets the next checkpoint.
    next_checkpoint: u64,
    checkpoint_lines: u64,
}

impl Run {
    fn new(progress: Progress, checkpoints: Vec<Checkpoint>, checkpoint_lines: u64) -> Run {
        // Line 1, and every line that is a whole number of distances after it.
        let next_checkpoint =
            (progress.next_line - 1).div_ceil(checkpoint_lines) * checkpoint_lines + 1;
        Run {
            progress,
            before_open_line: None,
            checkpoints,
            next_checkpoint,
            checkpoint_lines,
        }
    }

    /// Passes over the file from where the progress stands up to `size`. Returns how many
    /// bytes were read.
    fn walk<S: FnMut() -> bool>(
        &mut self,
        mut file: &File,
        size: u64,
        format: Option<Format>,
        stop: &mut S,
    ) -> Result<u64, Error> {
        let (offset, line) = (self.progress.next_offset, self.progress.next_line);
        let mut year = self.progress.carried_year();
        file.seek(SeekFrom::Start(offset))?;
        let mut counted = Counted::new(file);
        let reader = LineReader::at_line(&mut counted, offset, line)
            .up_to(size)
            .stop_when(stop);
        pass(reader, format, &mut year, self)?;
        Ok(counted.bytes)
    }

    /// Makes the index of what the pass saw.
    fn finish(
        self,
        file: &File,
        state: FileState,
        detection: Detection,
        bytes_read: u64,
    ) -> Result<Index, Error> {
        let progress = self.progress;
        let lines = progress.next_line - 1;
        let mark = |record: Option<SeenRecord>| record.map(|record| record.mark(file)).transpose();
        let totals = Totals {
            bytes: state.size,
            lines,
            records: progress.records,
            lines_before_first_record: match progress.first {
                Some(first) => first.line - 1,
                None => lines,
            },
            first_record: mark(progress.first)?,
            last_record: mark(progress.last)?,
            out_of_order: progress.out_of_order,
            longest_line: progress.longest_line,
            crlf_lines: progress.crlf_lines,
        };
        Ok(Index {
            checkpoints: self.checkpoints,
            totals,
            detection,
            file: state,
            bytes_read,
            first_record_offset: progress.first_offset,
            latest: progress.highest,
            resume: self.before_open_line.unwrap_or(progress),
        })
    }

    /// What only a few lines need: a checkpoint for line 1 and for every line a whole number
    /// of distances after it, and a copy of what was counted before a last line with no
    /// line end.
    ///
    /// It is kept out of the function that runs for every line, so that function stays
    /// small enough to be compiled into the loop of the pass.
    #[cold]
    #[inline(never)]
    fn rare_line(&mut self, line: &Line<'_>) {
        if line.end == LineEnd::None {
            self.before_open_line = Some(self.progress);
        }
        if line.number == self.next_checkpoint {
            // Before the record of this line is counted: the time and the count are of the
            // records that start before the line.
            self.checkpoints.push(Checkpoint {
                line: line.number,
                offset: line.offset,
                time: self.progress.highest,
                records: self.progress.records,
            });
            self.next_checkpoint += self.checkpoint_lines;
        }
    }
}

impl Visitor for Run {
    #[inline]
    fn line(&mut self, line: Line<'_>, record: Option<RecordStart>) -> ControlFlow<()> {
        if line.number == self.next_checkpoint || line.end == LineEnd::None {
            self.rare_line(&line);
        }
        let progress = &mut self.progress;

        progress.next_line = line.number + 1;
        progress.next_offset = line.offset + line.len + line.end.width();
        progress.longest_line = progress.longest_line.max(line.len);
        progress.crlf_lines += u64::from(line.end == LineEnd::CrLf);

        let Some(record) = record else {
            return ControlFlow::Continue(());
        };
        let seen = SeenRecord {
            line: line.number,
            time: record.time,
            at: line.offset + record.at as u64,
            len: record.len,
        };
        progress.records += 1;
        match progress.highest {
            // A record that is earlier than the clock is out of order, and leaves the
            // clock as it is.
            Some(clock) if record.time < clock => progress.out_of_order += 1,
            Some(_) => progress.highest = Some(record.time),
            None => {
                progress.first = Some(seen);
                progress.first_offset = line.offset;
                progress.highest = Some(record.time);
            }
        }
        progress.last = Some(seen);
        ControlFlow::Continue(())
    }
}

/// Reads `len` bytes at `offset` as text, with invalid UTF-8 replaced.
fn read_text(mut file: &File, offset: u64, len: usize) -> Result<String, Error> {
    let mut bytes = vec![0; len];
    file.seek(SeekFrom::Start(offset))?;
    let read = fill(&mut file, &mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes[..read]).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A time of day on a date, as written.
    fn at(year: i32, month: u32, day: u32, seconds: i64) -> Time {
        Time::from_date(year, month, day, seconds * 1_000_000).unwrap()
    }

    #[test]
    fn the_newest_year_is_not_after_the_modified_time_plus_a_day() {
        let record = at(2027, 1, 1, 192);
        let modified = |year, month, day, seconds| at(year, month, day, seconds).0;

        assert_eq!(newest_year(record, modified(2027, 1, 1, 600)), Some(2027));
        // The record is after the modified time, and inside the day of room.
        assert_eq!(newest_year(record, modified(2027, 1, 1, 0)), Some(2027));
        assert_eq!(newest_year(record, modified(2026, 12, 31, 193)), Some(2027));
        assert_eq!(newest_year(record, modified(2026, 12, 31, 192)), Some(2027));
        assert_eq!(newest_year(record, modified(2026, 12, 31, 191)), Some(2026));
        assert_eq!(newest_year(record, modified(2028, 6, 1, 0)), Some(2028));

        // A leap day is in the newest leap year.
        let leap_day = at(2024, 2, 29, 0);
        assert_eq!(newest_year(leap_day, modified(2027, 6, 1, 0)), Some(2024));
        assert_eq!(newest_year(leap_day, modified(2028, 2, 28, 0)), Some(2028));
        assert_eq!(newest_year(leap_day, modified(2028, 2, 27, 0)), Some(2024));

        // No valid year is early enough, and none is later than the last valid one.
        let day_before_1990 = modified(1990, 1, 1, 0) - MICROS_PER_DAY;
        assert_eq!(
            newest_year(record, day_before_1990 + 192_000_000),
            Some(1990)
        );
        assert_eq!(newest_year(record, day_before_1990 + 191_000_000), None);
        assert_eq!(newest_year(record, i64::MAX), Some(2100));
    }

    #[test]
    fn a_moment_is_counted_from_1970_in_both_directions() {
        assert_eq!(micros_since_1970(UNIX_EPOCH), 0);
        let second = Duration::from_secs(1);
        assert_eq!(micros_since_1970(UNIX_EPOCH + second), 1_000_000);
        assert_eq!(micros_since_1970(UNIX_EPOCH - second), -1_000_000);
    }

    #[test]
    fn the_next_checkpoint_is_line_1_and_every_distance_after_it() {
        let next = |next_line, distance| {
            let mut progress = Progress::start(NO_YEAR);
            progress.next_line = next_line;
            Run::new(progress, Vec::new(), distance).next_checkpoint
        };
        assert_eq!(next(1, 4_096), 1);
        assert_eq!(next(2, 4_096), 4_097);
        assert_eq!(next(4_097, 4_096), 4_097);
        assert_eq!(next(4_098, 4_096), 8_193);
        assert_eq!(next(5, 4), 5);
        assert_eq!(next(6, 4), 9);
        assert_eq!(next(7, 1), 7);
    }
}
