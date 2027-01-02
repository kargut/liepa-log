//! The core of liepa-log: it reads log files and answers every question about them.
//! It knows nothing of the command line, MCP or HTTP.
//! Those interfaces call the core and hold no analysis of their own.

mod answer;
mod buckets;
mod describe;
mod detect;
mod error;
mod find_gaps;
mod find_time;
mod format;
mod gap_stats;
mod gaps;
mod histogram;
mod index;
mod interval;
mod level;
mod lines;
mod pass;
mod read_lines;
mod read_time_range;
mod stats;
mod store;
mod time;
mod time_arg;
mod timeline;
mod timestamp;
mod walk;

pub use answer::{AnsweredInterval, AnsweredRecord, Duration};
pub use buckets::{
    BucketWidth, CHOSEN_BUCKETS, CountedBuckets, LevelBuckets, LevelCounts, MAX_BUCKETS,
};
pub use describe::{DescribedFormat, DescribedRecord, Description, LineEnds, describe};
pub use detect::{Detection, Example, Origin, detect};
pub use error::Error;
pub use find_gaps::{GapsOptions, GapsResult, find_gaps};
pub use find_time::{
    DEFAULT_CONTEXT, FindTimeOptions, FindTimeResult, Found, MAX_CONTEXT, find_time,
};
pub use format::{Format, Place, TimeFormat, find_timestamp};
pub use gap_stats::{
    GapStatsOptions, GapStatsResult, Outliers, PERCENTILE_ERROR, Percentiles, gap_stats,
};
pub use gaps::{
    DEFAULT_GAPS, GAP_TEXT_CHARS, Gap, GapAfter, KeptGap, KeptRecord, LongestGaps, MAX_GAPS,
    answer_gaps,
};
pub use histogram::{BUCKETS, Bucket, Histogram};
pub use index::{CHECKPOINT_LINES, Checkpoint, FileState, Index, RecordMark, Totals};
pub use interval::{Interval, Span, locate_interval};
pub use level::{LEVEL_WINDOW_BYTES, LEVEL_WORDS, Level, find_level};
pub use lines::{LINE_BUFFER_BYTES, Line, LineEnd, LineReader};
pub use pass::{CarriedYear, RecordStart, Visitor, pass};
pub use read_lines::{
    DEFAULT_LINES, DEFAULT_MAX_BYTES, LINE_CHARS, LinesOptions, LinesResult, MAX_LINES,
    MAX_MAX_BYTES, TextLine, read_lines,
};
pub use read_time_range::{
    DEFAULT_RECORDS, MAX_RECORDS, RangeRecord, TimeRangeOptions, TimeRangeResult, read_time_range,
};
pub use stats::{GapStatistics, GapSummary};
pub use store::{IndexOptions, Store};
pub use time::Time;
pub use time_arg::{AskedTime, parse_time};
pub use timeline::{
    BucketSource, TimelineBucket, TimelineOptions, TimelineResult, TimelineTotals, timeline,
};
pub use timestamp::{Family, NoYear, Timestamp, When, Zone, parse_timestamp};
pub use walk::{ClockRecord, Collector, Record, walk};

/// Returns the version of this crate.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::version;

    #[test]
    fn version_is_the_workspace_version() {
        assert_eq!(version(), "0.1.0");
    }
}
