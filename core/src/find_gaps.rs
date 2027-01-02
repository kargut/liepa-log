//! The question "where did the log go silent the longest": the longest gaps of an interval.
//!
//! One walk passes over every record of the interval and keeps numbers. The texts of the
//! records before the gaps that stayed are read when the walk is over.

use std::path::Path;

use serde::Serialize;

use crate::answer::{AnsweredInterval, Duration, Ends, file_text};
use crate::error::Error;
use crate::gaps::{DEFAULT_GAPS, Gap, LongestGaps, MAX_GAPS, answer_gaps, push_gap_notes};
use crate::read_lines::limited;
use crate::store::{IndexOptions, Store};
use crate::time::MICROS_PER_SECOND;
use crate::walk::walk;

/// Which gaps to find. Every option can be left out.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GapsOptions {
    /// The first time that is in the interval, as the caller wrote it. Without it the
    /// interval starts with the first record of the file.
    pub from: Option<String>,
    /// The first time that is not in the interval any more. Without it the interval goes
    /// through the last record of the file.
    pub to: Option<String>,
    /// How many gaps, from 1 to [`MAX_GAPS`]. It is [`DEFAULT_GAPS`] otherwise.
    pub limit: Option<u64>,
    /// Only gaps of at least so many seconds: a number, 0 or more. It is read as whole
    /// microseconds, rounded half up. Without it every gap counts.
    pub min_seconds: Option<f64>,
    /// The time format and the year, as for every question about a file.
    pub index: IndexOptions,
}

/// The longest gaps of an interval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GapsResult {
    /// The path of the file, as the caller wrote it.
    pub file: String,
    /// The format of the timestamps, as the text that a time format takes back.
    pub time_format: String,
    /// How the two ends were read, where the interval is, and how many records it holds.
    pub interval: AnsweredInterval,
    /// The shortest gap that counts, as it was read. It is left out when the caller gave
    /// none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_seconds: Option<Duration>,
    /// How many gaps of the interval are at least the minimum. Without a minimum it is
    /// every gap: one fewer than the records.
    pub total: u64,
    /// How many gaps are in this answer.
    pub returned: u64,
    /// Whether the answer holds fewer gaps than `total`.
    pub truncated: bool,
    /// The gaps: the longest first, and of two equal gaps the earlier in the file first.
    pub gaps: Vec<Gap>,
    /// What a reader should know about the answer, as whole sentences.
    pub notes: Vec<String>,
}

/// Finds the longest gaps of an interval of time.
///
/// `path` is the path as the caller wrote it, and the answer names the file so. A gap is
/// measured from the clock of the file, the latest time of the records so far: a record
/// that was written late has a gap of zero, and makes no gap that was not there. Only two
/// records that are both in the interval have a gap between them, so its first record has
/// none.
///
/// An interval that holds one record or none is not an error: the answer has no gap, and a
/// note says why.
pub fn find_gaps(store: &Store, path: &Path, options: &GapsOptions) -> Result<GapsResult, Error> {
    let limit = limited("limit", options.limit, DEFAULT_GAPS, 1, MAX_GAPS)?;
    let min = options.min_seconds.map(min_micros).transpose()?;

    let index = store.index(path, &options.index, || false)?;
    let ends = Ends::find(path, &index, options.from.as_deref(), options.to.as_deref())?;
    let mut notes = ends.first_notes(&index, &options.index);

    // At most 100, so it fits.
    let mut longest = LongestGaps::new(limit as usize, min.unwrap_or(0));
    if let Some(span) = ends.span {
        walk(path, &index, &span, || false, &mut longest)?;
    }
    let gaps = answer_gaps(path, &index, longest.gaps())?;
    push_gap_notes(&mut notes, &index, &ends, longest.out_of_order());

    let total = longest.total();
    let returned = gaps.len() as u64;
    Ok(GapsResult {
        file: file_text(path),
        time_format: ends.times.format.to_string(),
        interval: ends.answered(&index),
        min_seconds: min.map(Duration::from_micros),
        total,
        returned,
        truncated: returned < total,
        gaps,
        notes,
    })
}

/// The shortest gap that counts, as whole microseconds, rounded half up. A number under
/// zero is refused, and so is one that is no number: not a number, or infinite.
///
/// This is the one place where a number with a fraction is read. Every gap is compared as
/// whole microseconds.
fn min_micros(seconds: f64) -> Result<i64, Error> {
    if !seconds.is_finite() || seconds < 0.0 {
        return Err(Error::MinSeconds(seconds));
    }
    // A number that is too large for the microseconds becomes the largest there is.
    Ok((seconds * MICROS_PER_SECOND as f64).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_minimum_becomes_whole_microseconds_rounded_half_up() {
        for (seconds, micros) in [
            (0.0, 0),
            (-0.0, 0),
            (0.5, 500_000),
            (30.0, 30_000_000),
            (90.000001, 90_000_001),
            (8.805, 8_805_000),
            (0.000001, 1),
            // Finer than a microsecond: to the nearest, and a half goes up.
            (0.0000004, 0),
            (0.0000006, 1),
            (0.00000075, 1),
            (2.5e-6, 3),
            (1e300, i64::MAX),
        ] {
            assert_eq!(min_micros(seconds).unwrap(), micros, "{seconds}");
        }
    }

    #[test]
    fn a_minimum_under_zero_or_that_is_no_number_is_refused() {
        for (seconds, message) in [
            (
                -1.0,
                "min_seconds is -1. Pass a number of seconds, 0 or more",
            ),
            (
                -0.000001,
                "min_seconds is -0.000001. Pass a number of seconds, 0 or more",
            ),
            (
                f64::NAN,
                "min_seconds is NaN. Pass a number of seconds, 0 or more",
            ),
            (
                f64::INFINITY,
                "min_seconds is inf. Pass a number of seconds, 0 or more",
            ),
            (
                f64::NEG_INFINITY,
                "min_seconds is -inf. Pass a number of seconds, 0 or more",
            ),
        ] {
            assert_eq!(min_micros(seconds).unwrap_err().to_string(), message);
        }
    }
}
