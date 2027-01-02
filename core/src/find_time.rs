//! The question "what was logged at this time": the first record at or after a time, with
//! the lines around it.
//!
//! No pass runs over the file. The checkpoints find the record, and a few lines are read.

use std::cmp::Ordering;
use std::path::Path;

use serde::Serialize;

use crate::answer::{AnsweredRecord, Duration, file_text, first_notes};
use crate::error::Error;
use crate::interval::{Interval, locate_interval};
use crate::read_lines::{DEFAULT_MAX_BYTES, TextLine, limited, lines_from};
use crate::store::{IndexOptions, Store};
use crate::time_arg::FileTimes;

/// How many lines before the record and after it an answer holds when the caller names no
/// number.
pub const DEFAULT_CONTEXT: u64 = 5;
/// The most lines before the record, and after it, that one answer holds.
pub const MAX_CONTEXT: u64 = 50;

/// Which time to find. Only the time must be given.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FindTimeOptions {
    /// The time as the caller wrote it: in the form of the file, as a date and a time, as
    /// a date alone, or as a time of day.
    pub time: String,
    /// How many lines before the first line of the record and how many after it, from 0 to
    /// [`MAX_CONTEXT`]. It is [`DEFAULT_CONTEXT`] otherwise.
    pub context: Option<u64>,
    /// The time format and the year, as for every question about a file.
    pub index: IndexOptions,
}

/// The record at a time, with the lines around it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FindTimeResult {
    /// The path of the file, as the caller wrote it.
    pub file: String,
    /// The format of the timestamps, as the text that a time format takes back.
    pub time_format: String,
    /// The time that was asked for, as it was read.
    pub asked: String,
    /// Where the record is from that time: at it, after it, or before it.
    pub found: Found,
    /// The time of the record minus the time that was asked for.
    pub offset_seconds: Duration,
    /// The first record at or after the time. When the time is after every record, it is
    /// the last record of the file.
    pub record: AnsweredRecord,
    /// Whether the byte limit left out lines that were asked for and exist.
    pub truncated: bool,
    /// The lines around the first line of the record, in the order of the file.
    pub lines: Vec<TextLine>,
    /// What a reader should know about the answer, as whole sentences.
    pub notes: Vec<String>,
}

/// Where the record of an answer is from the time that was asked for. As JSON it is `at`,
/// `after` or `before`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Found {
    /// The record has the time that was asked for, to the microsecond.
    At,
    /// No record has that time: this is the first one after it.
    After,
    /// The time is after every record: this is the last record of the file.
    Before,
}

impl Found {
    /// The word as text: `at`, `after` or `before`.
    pub const fn name(self) -> &'static str {
        match self {
            Found::At => "at",
            Found::After => "after",
            Found::Before => "before",
        }
    }
}

/// Finds the first record at or after a time, and reads the lines around it.
///
/// `path` is the path as the caller wrote it, and the answer names the file so. "At or
/// after" is by the clock of the file, the latest time of the records so far: the answer is
/// the first record that brings the clock to the time. A time after every record gives the
/// last record of the file, and `found` says `before`.
///
/// The lines are read as `read_lines` reads them, with its default byte limit. The record
/// is in the answer whatever that limit leaves out.
pub fn find_time(
    store: &Store,
    path: &Path,
    options: &FindTimeOptions,
) -> Result<FindTimeResult, Error> {
    let context = limited("context", options.context, DEFAULT_CONTEXT, 0, MAX_CONTEXT)?;

    let index = store.index(path, &options.index, || false)?;
    let times = FileTimes::of(path, &index)?;
    let asked = times.read(&options.time)?;
    let zoned = index.zoned();

    // The first record of the interval that starts at the time and has no end.
    let from_the_time = Interval {
        from: Some(asked.time),
        to: None,
    };
    let (line, time) = match locate_interval(path, &index, &from_the_time)? {
        Some(span) => (span.first_line, span.first_time),
        // The clock never gets there: the last record of the file.
        None => match &index.totals.last_record {
            Some(last) => (last.line, last.time),
            None => return Err(Error::NoRecords(path.to_owned(), times.format)),
        },
    };
    let found = match time.cmp(&asked.time) {
        Ordering::Equal => Found::At,
        Ordering::Greater => Found::After,
        Ordering::Less => Found::Before,
    };

    let first = line.saturating_sub(context).max(1);
    let last = line.saturating_add(context).min(index.totals.lines);
    let lines = lines_from(path, &index, first, last, DEFAULT_MAX_BYTES)?;
    let truncated = (lines.len() as u64) < last - first + 1;

    // The byte limit can end the lines before the record. It is read on its own then.
    let of_record = match lines.iter().find(|text| text.line == line) {
        Some(text) => text.clone(),
        None => lines_from(path, &index, line, line, DEFAULT_MAX_BYTES)?
            .pop()
            .ok_or_else(|| Error::Changed(path.to_owned()))?,
    };

    Ok(FindTimeResult {
        file: file_text(path),
        time_format: times.format.to_string(),
        asked: asked.time.to_iso(zoned),
        found,
        offset_seconds: Duration::between(asked.time, time),
        record: AnsweredRecord {
            line,
            time: time.to_iso(zoned),
            text: of_record.text,
            cut_bytes: of_record.cut_bytes,
        },
        truncated,
        lines,
        notes: first_notes(&index, &options.index, asked.filled_zone),
    })
}
