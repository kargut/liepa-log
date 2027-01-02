//! The question "how long do records usually take": the statistics of the gaps of an
//! interval.
//!
//! One walk passes over every record of the interval. It counts each gap in a histogram,
//! keeps the exact numbers, and keeps the longest gaps. The texts of the outliers that are
//! listed are read when the walk is over.

use std::path::Path;

use serde::Serialize;

use crate::answer::{AnsweredInterval, Duration, Ends, file_text};
use crate::error::Error;
use crate::gaps::{DEFAULT_GAPS, Gap, MAX_GAPS, answer_gaps, push_gap_notes};
use crate::read_lines::limited;
use crate::stats::GapStatistics;
use crate::store::{IndexOptions, Store};
use crate::walk::walk;

/// How far a percentile can be from the gap at its place, as a part of that gap: 1%.
pub const PERCENTILE_ERROR: f64 = 0.01;

/// Which statistics to make. Every option can be left out.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GapStatsOptions {
    /// The first time that is in the interval, as the caller wrote it. Without it the
    /// interval starts with the first record of the file.
    pub from: Option<String>,
    /// The first time that is not in the interval any more. Without it the interval goes
    /// through the last record of the file.
    pub to: Option<String>,
    /// How many outliers are listed, from 1 to [`MAX_GAPS`]. It is [`DEFAULT_GAPS`]
    /// otherwise.
    pub limit: Option<u64>,
    /// The time format and the year, as for every question about a file.
    pub index: IndexOptions,
}

/// The statistics of the gaps of an interval.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GapStatsResult {
    /// The path of the file, as the caller wrote it.
    pub file: String,
    /// The format of the timestamps, as the text that a time format takes back.
    pub time_format: String,
    /// How the two ends were read, where the interval is, and how many records it holds.
    pub interval: AnsweredInterval,
    /// How many gaps the interval has: one fewer than its records. It is exact.
    pub gaps: u64,
    /// How many records of the interval are earlier than a record before them. Their gaps
    /// are zero and are counted.
    pub out_of_order: u64,
    /// The shortest gap. It is exact, and left out when there is no gap.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_seconds: Option<Duration>,
    /// The longest gap. It is exact, and left out when there is no gap.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_seconds: Option<Duration>,
    /// The mean of the gaps, rounded half up to a whole microsecond. It is exact, and left
    /// out when there is no gap.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mean_seconds: Option<Duration>,
    /// Four percentiles of the gaps, from the histogram. They are left out when there is
    /// no gap.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percentiles: Option<Percentiles>,
    /// How far a percentile can be from the gap at its place, as a part of that gap. It is
    /// always [`PERCENTILE_ERROR`].
    pub percentile_error: f64,
    /// The gaps that are far longer than the others. They are left out when there is no
    /// gap.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outliers: Option<Outliers>,
    /// What a reader should know about the answer, as whole sentences.
    pub notes: Vec<String>,
}

/// Percentiles of the gaps. Percentile p is the gap at place ⌈p × count / 100⌉ of the
/// sorted gaps, counted from 1. It is reported as the middle of its bucket of the
/// histogram, rounded half up to four significant digits, and never outside the minimum
/// and the maximum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Percentiles {
    /// The median: half of the gaps are at most this long.
    pub p50: Duration,
    /// Nine of ten gaps are at most this long.
    pub p90: Duration,
    /// 95 of 100 gaps are at most this long.
    pub p95: Duration,
    /// 99 of 100 gaps are at most this long.
    pub p99: Duration,
}

/// The outliers of the gaps, by the upper fence of Tukey.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Outliers {
    /// The percentile 25 of the gaps, made as the percentiles are.
    pub q1_seconds: Duration,
    /// The percentile 75 of the gaps, made as the percentiles are.
    pub q3_seconds: Duration,
    /// The fence that was used: q3 + 1.5 × (q3 − q1), moved up to the edge of its bucket
    /// of the histogram. A gap of at least this is an outlier.
    pub fence_seconds: Duration,
    /// How many gaps of the interval are outliers. It is exact.
    pub total: u64,
    /// How many outliers are in this answer.
    pub returned: u64,
    /// Whether the answer holds fewer outliers than `total`.
    pub truncated: bool,
    /// The longest outliers: the longest first, and of two equal gaps the earlier in the
    /// file first.
    pub gaps: Vec<Gap>,
}

/// Makes the statistics of the gaps of an interval of time.
///
/// `path` is the path as the caller wrote it, and the answer names the file so. A gap is
/// measured from the clock of the file, the latest time of the records so far: a record
/// that was written late has a gap of zero, which is counted. Only two records that are
/// both in the interval have a gap between them.
///
/// The count, the minimum, the maximum, the mean and the number of outliers are exact. The
/// percentiles come from a histogram, and `percentile_error` says how far off they can be.
/// The memory is the same whatever the size of the file.
///
/// An interval that holds one record or none is not an error: the answer has a count of 0
/// and no other number, and a note says why.
pub fn gap_stats(
    store: &Store,
    path: &Path,
    options: &GapStatsOptions,
) -> Result<GapStatsResult, Error> {
    let limit = limited("limit", options.limit, DEFAULT_GAPS, 1, MAX_GAPS)?;

    let index = store.index(path, &options.index, || false)?;
    let ends = Ends::find(path, &index, options.from.as_deref(), options.to.as_deref())?;
    let mut notes = ends.first_notes(&index, &options.index);

    // At most 100, so it fits.
    let mut statistics = GapStatistics::new(limit as usize);
    if let Some(span) = ends.span {
        walk(path, &index, &span, || false, &mut statistics)?;
    }
    let summary = statistics.summary();
    let outliers = match summary {
        Some(summary) => {
            let gaps = answer_gaps(path, &index, statistics.longest_from(summary.fence))?;
            let returned = gaps.len() as u64;
            Some(Outliers {
                q1_seconds: Duration::from_micros(summary.q1),
                q3_seconds: Duration::from_micros(summary.q3),
                fence_seconds: Duration::from_micros(summary.fence),
                total: summary.outliers,
                returned,
                truncated: returned < summary.outliers,
                gaps,
            })
        }
        None => None,
    };
    push_gap_notes(&mut notes, &index, &ends, statistics.out_of_order());

    Ok(GapStatsResult {
        file: file_text(path),
        time_format: ends.times.format.to_string(),
        interval: ends.answered(&index),
        gaps: statistics.gaps(),
        out_of_order: statistics.out_of_order(),
        min_seconds: summary.map(|summary| Duration::from_micros(summary.min)),
        max_seconds: summary.map(|summary| Duration::from_micros(summary.max)),
        mean_seconds: summary.map(|summary| Duration::from_micros(summary.mean)),
        percentiles: summary.map(|summary| Percentiles {
            p50: Duration::from_micros(summary.p50),
            p90: Duration::from_micros(summary.p90),
            p95: Duration::from_micros(summary.p95),
            p99: Duration::from_micros(summary.p99),
        }),
        percentile_error: PERCENTILE_ERROR,
        outliers,
        notes,
    })
}
