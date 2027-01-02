//! The question "what happened between these two times": the records of an interval, in
//! the order of the file.
//!
//! No pass runs over the file. The checkpoints find the two ends and count the records
//! between them, and the walk reads as many records as the answer holds. Only a text to
//! look for makes the walk read the rest of the interval, because every match is counted.

use std::ops::ControlFlow;
use std::path::Path;

use memchr::memmem::Finder;
use serde::Serialize;

use crate::answer::{AnsweredInterval, Ends, empty_note, file_text};
use crate::error::Error;
use crate::interval::locate_line;
use crate::read_lines::{DEFAULT_MAX_BYTES, LINE_CHARS, MAX_MAX_BYTES, limited, line_text};
use crate::store::{IndexOptions, Store};
use crate::time::Time;
use crate::walk::{Collector, FEW_RECORDS_BYTES, Record, walk_reading};

/// How many records an answer holds when the caller names no number.
pub const DEFAULT_RECORDS: u64 = 50;
/// The most records that one answer holds.
pub const MAX_RECORDS: u64 = 1_000;

/// Which records to read. Every option can be left out.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TimeRangeOptions {
    /// The first time that is in the interval, as the caller wrote it. Without it the
    /// interval starts with the first record of the file.
    pub from: Option<String>,
    /// The first time that is not in the interval any more. Without it the interval goes
    /// through the last record of the file.
    pub to: Option<String>,
    /// Only the records whose first line holds this text, byte for byte.
    pub contains: Option<String>,
    /// How many records, from 1 to [`MAX_RECORDS`]. It is [`DEFAULT_RECORDS`] otherwise.
    pub limit: Option<u64>,
    /// How many bytes the texts of the answer add up to at most, from 1 to
    /// [`MAX_MAX_BYTES`]. It is [`DEFAULT_MAX_BYTES`] otherwise.
    pub max_bytes: Option<u64>,
    /// Go on from the first record of the interval that starts at or after this line. It
    /// is 1 or more: the `next_line` of the answer before.
    pub start_line: Option<u64>,
    /// The time format and the year, as for every question about a file.
    pub index: IndexOptions,
}

/// The records of an interval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TimeRangeResult {
    /// The path of the file, as the caller wrote it.
    pub file: String,
    /// The format of the timestamps, as the text that a time format takes back.
    pub time_format: String,
    /// How the two ends were read, where the interval is, and how many records it holds:
    /// all of them, whatever `contains` and `start_line` say.
    pub interval: AnsweredInterval,
    /// The text that was looked for. It is left out when the caller gave none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contains: Option<String>,
    /// How many records of the interval match, from `start_line` on.
    pub total: u64,
    /// How many records are in this answer.
    pub returned: u64,
    /// Whether the answer holds fewer records than `total`.
    pub truncated: bool,
    /// The first line of the next record that matches and is not in this answer: the
    /// `start_line` to go on with. It is left out when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_line: Option<u64>,
    /// The records, in the order of the file.
    pub records: Vec<RangeRecord>,
    /// What a reader should know about the answer, as whole sentences.
    pub notes: Vec<String>,
    /// How many bytes were read from the file for this answer, with the index already
    /// there: for the two ends, for `start_line` and for the records. It is not in the
    /// JSON.
    #[serde(skip)]
    pub bytes_read: u64,
}

/// A record of an interval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RangeRecord {
    /// The number of its first line.
    pub line: u64,
    /// Its time as ISO 8601. It ends with `Z` when the times of the file have a zone.
    pub time: String,
    /// The text of its first line, as `read_lines` makes it: without the line end, with
    /// invalid UTF-8 replaced, and cut after 2,000 characters.
    pub text: String,
    /// How many bytes of the line the text leaves out. It is left out itself when the
    /// line was not cut.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cut_bytes: Option<u64>,
    /// How many lines stand under the first line and belong to the record: a stack trace,
    /// or the rest of a message. `read_lines` reads them. It is left out when there are
    /// none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more_lines: Option<u64>,
}

/// Reads the records of an interval of time, in the order of the file.
///
/// `path` is the path as the caller wrote it, and the answer names the file so. `from` is
/// inside the interval and `to` is outside. A record is in the interval when the clock of
/// the file, the latest time of the records so far, is: so a record that was written late
/// is listed where it stands, with its own time.
///
/// An interval that holds no record is not an error: the answer is empty, and a note says
/// what the file covers. The first record of an answer is always returned, whatever the
/// byte limit is.
pub fn read_time_range(
    store: &Store,
    path: &Path,
    options: &TimeRangeOptions,
) -> Result<TimeRangeResult, Error> {
    if options.contains.as_deref() == Some("") {
        return Err(Error::ContainsIsEmpty);
    }
    let limit = limited("limit", options.limit, DEFAULT_RECORDS, 1, MAX_RECORDS)?;
    let max_bytes = limited(
        "max_bytes",
        options.max_bytes,
        DEFAULT_MAX_BYTES,
        1,
        MAX_MAX_BYTES,
    )?;
    if options.start_line == Some(0) {
        return Err(Error::StartLineIsZero);
    }

    let index = store.index(path, &options.index, || false)?;
    let ends = Ends::find(path, &index, options.from.as_deref(), options.to.as_deref())?;
    let mut notes = ends.first_notes(&index, &options.index);
    let mut bytes_read = 0;

    let mut page = Page {
        finder: options.contains.as_deref().map(Finder::new),
        limit,
        max_bytes,
        zoned: index.zoned(),
        clock: None,
        records: Vec::new(),
        used: 0,
        full: false,
        last_is_returned: false,
        matched: 0,
        next_line: None,
        out_of_order: 0,
    };
    // The records of the interval from `start_line` on, by the counts of the ends.
    let mut from_start = 0;

    if let Some(span) = ends.span {
        bytes_read += span.bytes_read[0] + span.bytes_read[1];
        let (rest, read) = locate_line(path, &index, &span, options.start_line.unwrap_or(1))?;
        bytes_read += read;
        // No rest: the line is after the last record of the interval.
        if let Some(rest) = rest {
            from_start = rest.span.records;
            page.clock = rest.clock;
            // Every match is counted, so a text to look for reads the rest of the interval.
            // Without one the walk ends soon.
            let piece = match page.finder {
                Some(_) => usize::MAX,
                None => FEW_RECORDS_BYTES,
            };
            bytes_read += walk_reading(path, &index, &rest.span, piece, || false, &mut page)?;
        }
    }

    match page.out_of_order {
        0 => {}
        1 => notes.push(
            "1 record of the interval is earlier than a record before it. It is listed where \
             it stands in the file."
                .to_owned(),
        ),
        late => notes.push(format!(
            "{late} records of the interval are earlier than a record before them. They are \
             listed where they stand in the file."
        )),
    }
    if ends.span.is_none() {
        notes.push(empty_note(&index, &ends.times));
    }

    let total = match page.finder {
        Some(_) => page.matched,
        None => from_start,
    };
    let returned = page.records.len() as u64;
    Ok(TimeRangeResult {
        file: file_text(path),
        time_format: ends.times.format.to_string(),
        interval: ends.answered(&index),
        contains: options.contains.clone(),
        total,
        returned,
        truncated: returned < total,
        next_line: page.next_line,
        records: page.records,
        notes,
        bytes_read,
    })
}

/// The collector of one answer: it keeps the records that the answer holds, and hears of
/// the lines under them.
struct Page<'a> {
    /// Looks for the text of `contains` in a first line, when there is one.
    finder: Option<Finder<'a>>,
    /// The most records of the answer.
    limit: u64,
    /// The most bytes that the texts of the answer add up to.
    max_bytes: u64,
    /// Whether the times of the file have a zone.
    zoned: bool,
    /// The clock of the file before the next record. The walk starts where the caller
    /// goes on, so the clock that its records bring along starts too late.
    clock: Option<Time>,
    /// The records of the answer.
    records: Vec<RangeRecord>,
    /// The bytes that their texts add up to.
    used: u64,
    /// The answer takes no more records.
    full: bool,
    /// The record that the walk handed over last is the last one of the answer: the lines
    /// under it are still to count.
    last_is_returned: bool,
    /// How many records matched so far. Without a text to look for, every record does.
    matched: u64,
    /// The first line of the first record that matched and is not in the answer.
    next_line: Option<u64>,
    /// How many records of the answer are out of order.
    out_of_order: u64,
}

impl Collector for Page<'_> {
    fn record(&mut self, record: Record<'_>) -> ControlFlow<()> {
        let late = self.clock.is_some_and(|clock| record.time < clock);
        if !late {
            self.clock = Some(record.time);
        }
        self.last_is_returned = false;

        // In the bytes that the line reader handed on, and not in the text of the answer.
        if let Some(finder) = &self.finder
            && finder.find(record.bytes).is_none()
        {
            return ControlFlow::Continue(());
        }
        self.matched += 1;

        if !self.full {
            let (text, cut_bytes) = line_text(record.bytes, record.len, LINE_CHARS);
            let bytes = text.len() as u64;
            // The first record is always returned.
            if self.records.is_empty() || self.used + bytes <= self.max_bytes {
                self.used += bytes;
                self.records.push(RangeRecord {
                    line: record.line,
                    time: record.time.to_iso(self.zoned),
                    text,
                    cut_bytes,
                    more_lines: None,
                });
                self.out_of_order += u64::from(late);
                self.last_is_returned = true;
                self.full = self.records.len() as u64 == self.limit;
                // The walk goes on to the next record, for the lines under this one.
                return ControlFlow::Continue(());
            }
            self.full = true;
        }

        // A record that matches and is not in the answer. The first one is where the
        // caller goes on.
        self.next_line.get_or_insert(record.line);
        match self.finder {
            // The matches of the rest of the interval are still to count.
            Some(_) => ControlFlow::Continue(()),
            None => ControlFlow::Break(()),
        }
    }

    fn line_under(&mut self) {
        if self.last_is_returned
            && let Some(last) = self.records.last_mut()
        {
            *last.more_lines.get_or_insert(0) += 1;
        }
    }
}
