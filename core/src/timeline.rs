//! The question "how many records, errors and warnings per minute": the timeline of an
//! interval.
//!
//! One walk passes over every record of the interval. It finds the level of each one and
//! counts it in a bucket of time. The width of the buckets is chosen while the walk runs,
//! because nobody knows before it how long the interval is.

use std::path::Path;

use serde::Serialize;

use crate::answer::{AnsweredInterval, Ends, empty_note, file_text};
use crate::buckets::{BucketWidth, LevelBuckets, LevelCounts};
use crate::error::Error;
use crate::store::{IndexOptions, Store};
use crate::walk::walk;

/// Which timeline to make. Every option can be left out.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TimelineOptions {
    /// The first time that is in the interval, as the caller wrote it. Without it the
    /// interval starts with the first record of the file.
    pub from: Option<String>,
    /// The first time that is not in the interval any more. Without it the interval goes
    /// through the last record of the file.
    pub to: Option<String>,
    /// The width of a bucket. Without it the timeline has the narrowest width that gives
    /// at most [`CHOSEN_BUCKETS`](crate::CHOSEN_BUCKETS) buckets.
    pub bucket: Option<BucketWidth>,
    /// The time format and the year, as for every question about a file.
    pub index: IndexOptions,
}

/// Who decided the width of the buckets of a timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BucketSource {
    /// Nobody named a width: it is the narrowest that gives at most
    /// [`CHOSEN_BUCKETS`](crate::CHOSEN_BUCKETS) buckets.
    Chosen,
    /// The caller named it.
    Given,
}

/// The timeline of an interval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TimelineResult {
    /// The path of the file, as the caller wrote it.
    pub file: String,
    /// The format of the timestamps, as the text that a time format takes back.
    pub time_format: String,
    /// How the two ends were read, where the interval is, and how many records it holds.
    pub interval: AnsweredInterval,
    /// The width of every bucket, as the text that a bucket width takes back: `5s`.
    pub bucket: String,
    /// The same width in whole seconds.
    pub bucket_seconds: u64,
    /// Whether the width was chosen or given.
    pub bucket_source: BucketSource,
    /// The counts of the whole interval.
    pub totals: TimelineTotals,
    /// Every bucket from the one of the first record of the interval to the one of the
    /// last, the empty ones too. A timeline is whole: it is never cut.
    pub buckets: Vec<TimelineBucket>,
    /// What a reader should know about the answer, as whole sentences.
    pub notes: Vec<String>,
}

/// The counts of a whole interval. The four levels and `without_level` add up to
/// `records`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct TimelineTotals {
    /// The records of the interval.
    pub records: u64,
    /// The records whose level is an error.
    pub errors: u64,
    /// The records whose level is a warning.
    pub warnings: u64,
    /// The records whose level is info.
    pub info: u64,
    /// The records whose level is debug.
    pub debug: u64,
    /// The records in which no level was found.
    pub without_level: u64,
}

/// One bucket of a timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TimelineBucket {
    /// Where the bucket starts, as ISO 8601: a whole multiple of the width after
    /// 1970-01-01 00:00:00. It ends with `Z` when the times of the file have a zone, and
    /// the bucket then starts at that multiple in UTC.
    pub time: String,
    /// The records whose clock is in the bucket, with a level or without one.
    pub records: u64,
    /// Those whose level is an error.
    pub errors: u64,
    /// Those whose level is a warning.
    pub warnings: u64,
    /// Those whose level is info.
    pub info: u64,
    /// Those whose level is debug.
    pub debug: u64,
}

/// Counts the records of an interval of time, and those of each level, in buckets of time.
///
/// `path` is the path as the caller wrote it, and the answer names the file so. A record is
/// counted in the bucket of the clock at the record, the latest time of the records so far:
/// a record that was written late counts where it stands in the file. The level of a record
/// is a word near its timestamp, see [`find_level`](crate::find_level).
///
/// A width that gives more than [`MAX_BUCKETS`](crate::MAX_BUCKETS) buckets is an error
/// that names the narrowest width that fits. An interval that holds no record is not an
/// error: the answer has no bucket, and a note says why.
pub fn timeline(
    store: &Store,
    path: &Path,
    options: &TimelineOptions,
) -> Result<TimelineResult, Error> {
    let index = store.index(path, &options.index, || false)?;
    let ends = Ends::find(path, &index, options.from.as_deref(), options.to.as_deref())?;
    let mut notes = ends.first_notes(&index, &options.index);

    let mut buckets = LevelBuckets::new(options.bucket);
    if let Some(span) = ends.span {
        walk(path, &index, &span, || false, &mut buckets)?;
    }
    let out_of_order = buckets.out_of_order();
    let counted = buckets.finish()?;
    let totals = counted.totals;
    push_timeline_notes(&mut notes, out_of_order, &totals);
    if ends.span.is_none() {
        notes.push(empty_note(&index, &ends.times));
    }

    let zoned = index.zoned();
    let width = counted.width;
    let buckets = match counted.first {
        Some(first) => counted
            .buckets
            .iter()
            .zip(0..)
            .map(|(bucket, number)| TimelineBucket {
                time: first.plus_micros(number * width.micros()).to_iso(zoned),
                records: bucket.records,
                errors: bucket.errors,
                warnings: bucket.warnings,
                info: bucket.info,
                debug: bucket.debug,
            })
            .collect(),
        // A walk without a record.
        None => Vec::new(),
    };

    Ok(TimelineResult {
        file: file_text(path),
        time_format: ends.times.format.to_string(),
        interval: ends.answered(&index),
        bucket: width.to_string(),
        bucket_seconds: width.seconds() as u64,
        bucket_source: match options.bucket {
            Some(_) => BucketSource::Given,
            None => BucketSource::Chosen,
        },
        totals: TimelineTotals {
            records: totals.records,
            errors: totals.errors,
            warnings: totals.warnings,
            info: totals.info,
            debug: totals.debug,
            without_level: totals.without_level(),
        },
        buckets,
        notes,
    })
}

/// Adds the notes on the records of a timeline, in their order and each only when it
/// applies: the records out of order, and records of which none has a level. They come
/// after the notes that every result of a question about time can have.
fn push_timeline_notes(notes: &mut Vec<String>, out_of_order: u64, totals: &LevelCounts) {
    match out_of_order {
        0 => {}
        1 => notes.push(
            "1 record of the interval is earlier than a record before it. It counts at the \
             time of the latest record before it."
                .to_owned(),
        ),
        late => notes.push(format!(
            "{late} records of the interval are earlier than a record before them. Each \
             counts at the time of the latest record before it."
        )),
    }
    if totals.records > 0 && totals.without_level() == totals.records {
        notes.push("No level was found in the records. The timeline counts records only.".into());
    }
}
