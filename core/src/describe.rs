//! The first question about a file: what is in it.
//!
//! The answer is the totals of the index and the format that was used, as one result that
//! every interface prints as the same JSON. The order of the fields here is the order in
//! the JSON.

use std::path::Path;

use serde::Serialize;

use crate::detect::Origin;
use crate::error::Error;
use crate::format::{Format, Place};
use crate::index::{Index, RecordMark};
use crate::store::{IndexOptions, Store};
use crate::timestamp::{Family, Zone, parse_timestamp};

/// What is in a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Description {
    /// The path of the file, as the caller wrote it.
    pub file: String,
    /// The size of the file in bytes.
    pub bytes: u64,
    /// The lines.
    pub lines: u64,
    /// The records. A record starts at a line with a timestamp at the place of the format.
    pub records: u64,
    /// How the lines end.
    pub line_ends: LineEnds,
    /// The length of the longest line in bytes, without its line end.
    pub longest_line_bytes: u64,
    /// The format of the timestamps. It is `null` in the JSON for a file without
    /// timestamps, so that a reader sees the fact.
    pub format: Option<DescribedFormat>,
    /// The first record. It is left out when the file has no record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_record: Option<DescribedRecord>,
    /// The last record. It is left out when the file has no record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_record: Option<DescribedRecord>,
    /// The records that are earlier than the record before them.
    pub out_of_order: u64,
    /// The lines before the first record. They belong to no record.
    pub lines_before_first_record: u64,
    /// What a reader should know about the file, as whole sentences.
    pub notes: Vec<String>,
}

/// How the lines of a file end. As JSON it is `lf`, `crlf`, `mixed` or `none`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LineEnds {
    /// Every line end is `\n`.
    Lf,
    /// Every line end is `\r\n`.
    CrLf,
    /// Some lines end with `\n` and some with `\r\n`.
    Mixed,
    /// The file has no line end at all: it is empty, or it is one line without an end.
    None,
}

impl LineEnds {
    /// The line ends as text: `lf`, `crlf`, `mixed` or `none`.
    pub const fn name(self) -> &'static str {
        match self {
            LineEnds::Lf => "lf",
            LineEnds::CrLf => "crlf",
            LineEnds::Mixed => "mixed",
            LineEnds::None => "none",
        }
    }
}

/// The format of the timestamps of a file, and how it was found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DescribedFormat {
    /// The family and the place as the text that a time format takes back, such as
    /// `datetime@start`.
    pub time_format: String,
    /// The family of the timestamps.
    pub family: Family,
    /// Where in the line the timestamp is: `start`, `column 8` or `bracket`.
    pub place: String,
    /// The zone of the timestamps as the file writes it: `none`, `utc`, or an offset such
    /// as `+02:00`. It is left out when no timestamp was seen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    /// One timestamp as the file writes it. It is left out when no timestamp was seen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<String>,
    /// Whether the format was detected or given by the caller.
    pub source: Origin,
    /// How many lines were sampled.
    pub sampled_lines: u64,
    /// How many of the sampled lines have a timestamp of the format at its place.
    pub matched_lines: u64,
}

/// The first or the last record of a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DescribedRecord {
    /// The number of its first line.
    pub line: u64,
    /// Its time as ISO 8601. It ends with `Z` when the times of the file have a zone.
    pub time: String,
    /// Its timestamp as the file writes it, with invalid UTF-8 replaced.
    pub text: String,
}

/// Says what is in a file: its size, its lines and records, its format, its first and its
/// last record, and notes on what is odd about it.
///
/// `path` is the path as the caller wrote it, and the answer names the file so. The index
/// comes from the store, so only the first question about a file reads all of it.
pub fn describe(store: &Store, path: &Path, options: &IndexOptions) -> Result<Description, Error> {
    let index = store.index(path, options, || false)?;
    Ok(description(path, &index, options))
}

fn description(path: &Path, index: &Index, options: &IndexOptions) -> Description {
    let totals = &index.totals;
    let detection = &index.detection;

    // One timestamp as written, with its zone: of the sample, or of the first record when
    // the format was given and no sampled line has it.
    let example = match (&detection.example, detection.format) {
        (Some(example), _) => Some((example.written.clone(), example.zone)),
        (None, Some(format)) => totals.first_record.as_ref().and_then(|first| {
            let timestamp = parse_timestamp(format.family, first.written.as_bytes(), 0)?;
            Some((first.written.clone(), timestamp.zone))
        }),
        (None, None) => None,
    };
    // A time that was written with a zone is in UTC.
    let zoned = example
        .as_ref()
        .is_some_and(|(_, zone)| *zone != Zone::None);
    let record = |mark: &RecordMark| DescribedRecord {
        line: mark.line,
        time: mark.time.to_iso(zoned),
        text: mark.written.clone(),
    };

    let format = detection.format.map(|format| DescribedFormat {
        time_format: format.to_string(),
        family: format.family,
        place: place_text(format.place),
        zone: example.as_ref().map(|(_, zone)| zone_text(*zone)),
        example: example.as_ref().map(|(written, _)| written.clone()),
        source: detection.origin,
        sampled_lines: detection.sampled_lines as u64,
        matched_lines: detection.matched_lines as u64,
    });

    Description {
        file: path.display().to_string(),
        bytes: totals.bytes,
        lines: totals.lines,
        records: totals.records,
        line_ends: line_ends(index),
        longest_line_bytes: totals.longest_line,
        format,
        first_record: totals.first_record.as_ref().map(record),
        last_record: totals.last_record.as_ref().map(record),
        out_of_order: totals.out_of_order,
        lines_before_first_record: totals.lines_before_first_record,
        notes: notes(index, detection.format, options),
    }
}

/// How the lines of the file end. A last line with no line end says nothing.
fn line_ends(index: &Index) -> LineEnds {
    let totals = &index.totals;
    let crlf = totals.crlf_lines;
    let lf = totals.lines - crlf - u64::from(index.last_line_is_open());
    match (lf > 0, crlf > 0) {
        (true, true) => LineEnds::Mixed,
        (true, false) => LineEnds::Lf,
        (false, true) => LineEnds::CrLf,
        (false, false) => LineEnds::None,
    }
}

fn place_text(place: Place) -> String {
    match place {
        Place::Start => "start".into(),
        Place::Column(column) => format!("column {column}"),
        Place::Bracket => "bracket".into(),
    }
}

fn zone_text(zone: Zone) -> String {
    match zone {
        Zone::None => "none".into(),
        Zone::Utc => "utc".into(),
        Zone::Offset(minutes) => {
            let sign = if minutes < 0 { '-' } else { '+' };
            let minutes = minutes.unsigned_abs();
            format!("{sign}{:02}:{:02}", minutes / 60, minutes % 60)
        }
    }
}

/// The notes, in their order, each only when it applies.
fn notes(index: &Index, format: Option<Format>, options: &IndexOptions) -> Vec<String> {
    let totals = &index.totals;
    let mut notes = Vec::new();

    // A file with no line has no format either, and a time format would not help it.
    let empty = totals.lines == 0;
    if format.is_none() && !empty {
        notes.push(
            "No timestamps found in the sampled lines. Pass a time format, or read the file \
             by lines."
                .to_owned(),
        );
    }

    let syslog = format.is_some_and(|format| format.family == Family::Syslog);
    if let (true, Some(last)) = (syslog, &totals.last_record) {
        let year = last.time.date().0;
        notes.push(match options.year {
            Some(_) => format!(
                "The timestamps have no year. The last record was given the year {year}, as \
                 asked."
            ),
            None => format!(
                "The timestamps have no year. The last record was given the year {year}, \
                 from the file's modified time. Pass a year when that is wrong."
            ),
        });
    }

    match totals.out_of_order {
        0 => {}
        1 => notes.push("1 record is earlier than the record before it.".to_owned()),
        late => notes.push(format!(
            "{late} records are earlier than the record before them."
        )),
    }

    if empty {
        notes.push("The file is empty.".to_owned());
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zone_is_written_as_none_utc_or_an_offset() {
        assert_eq!(zone_text(Zone::None), "none");
        assert_eq!(zone_text(Zone::Utc), "utc");
        assert_eq!(zone_text(Zone::Offset(120)), "+02:00");
        assert_eq!(zone_text(Zone::Offset(-300)), "-05:00");
        assert_eq!(zone_text(Zone::Offset(345)), "+05:45");
        assert_eq!(zone_text(Zone::Offset(-30)), "-00:30");
        assert_eq!(zone_text(Zone::Offset(0)), "+00:00");
    }

    #[test]
    fn a_place_is_written_as_the_facts_files_write_it() {
        assert_eq!(place_text(Place::Start), "start");
        assert_eq!(place_text(Place::Column(8)), "column 8");
        assert_eq!(place_text(Place::Bracket), "bracket");
    }
}
