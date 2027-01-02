//! The statistics of the gaps of a walk: the collector that counts them, and the numbers
//! that are made from it.
//!
//! [`GapStatistics`] is a collector: it sees records, keeps numbers, and knows no file. Its
//! memory is the same for ten gaps and for twelve million: a histogram, the longest gaps,
//! and four numbers. So the pass that builds the index can feed it too.
//!
//! The count, the minimum, the maximum and the mean are exact. A percentile comes from the
//! histogram: it is the middle of the bucket that holds its place, rounded to four
//! significant digits. Everything here is whole microseconds.

use std::ops::ControlFlow;

use crate::gaps::{KeptGap, LongestGaps};
use crate::histogram::{Bucket, Histogram};
use crate::walk::{Collector, Record};

/// The numbers of the gaps of a walk, in whole microseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GapSummary {
    /// The shortest gap. It is exact.
    pub min: i64,
    /// The longest gap. It is exact.
    pub max: i64,
    /// The mean: the sum of the gaps divided by their number, rounded half up to a whole
    /// microsecond. It is exact.
    pub mean: i64,
    /// The percentile 25, which is the q1 of the outliers.
    pub q1: i64,
    /// The percentile 50, the median.
    pub p50: i64,
    /// The percentile 75, which is the q3 of the outliers.
    pub q3: i64,
    /// The percentile 90.
    pub p90: i64,
    /// The percentile 95.
    pub p95: i64,
    /// The percentile 99.
    pub p99: i64,
    /// The fence of the outliers: q3 + 1.5 × (q3 − q1), moved up to the edge of the bucket
    /// it falls in. A gap at or over it is an outlier.
    pub fence: i64,
    /// How many gaps are at or over the fence. It is exact.
    pub outliers: u64,
}

/// The collector of the statistics: it counts every gap of a walk in a histogram, keeps the
/// exact numbers, and keeps the longest gaps for the list of the outliers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GapStatistics {
    /// Every gap, counted in buckets.
    histogram: Histogram,
    /// The longest gaps, and the records out of order.
    longest: LongestGaps,
    /// The shortest gap so far.
    min: i64,
    /// The longest gap so far.
    max: i64,
    /// The sum of the gaps. Twelve million gaps of a hundred years are more than 64 bits
    /// hold.
    sum: u128,
}

impl GapStatistics {
    /// A collector that keeps the `limit` longest gaps for the list of the outliers.
    ///
    /// # Panics
    ///
    /// When `limit` is 0.
    pub fn new(limit: usize) -> GapStatistics {
        GapStatistics {
            histogram: Histogram::new(),
            longest: LongestGaps::new(limit, 0),
            min: i64::MAX,
            max: 0,
            sum: 0,
        }
    }

    /// Takes one record of a walk.
    #[inline]
    pub fn see(&mut self, record: &Record<'_>) {
        // The first record of a walk has no gap.
        if let Some(micros) = record.gap() {
            // A gap is never under zero.
            self.histogram.add(micros as u64);
            self.min = self.min.min(micros);
            self.max = self.max.max(micros);
            self.sum += micros as u128;
        }
        self.longest.see(record);
    }

    /// How many gaps the walk had: one fewer than its records.
    pub fn gaps(&self) -> u64 {
        self.histogram.count()
    }

    /// How many records of the walk were out of order: earlier than the clock before them.
    /// Each has a gap of zero, and that gap is counted.
    pub fn out_of_order(&self) -> u64 {
        self.longest.out_of_order()
    }

    /// The histogram of the gaps, in whole microseconds.
    pub fn histogram(&self) -> &Histogram {
        &self.histogram
    }

    /// The numbers of the gaps, or nothing for a walk without a gap.
    pub fn summary(&self) -> Option<GapSummary> {
        let count = self.histogram.count();
        if count == 0 {
            return None;
        }
        let q1 = self.percentile(25)?;
        let q3 = self.percentile(75)?;
        let fence = fence_bucket(q1, q3);
        Some(GapSummary {
            min: self.min,
            max: self.max,
            mean: mean(self.sum, count),
            q1,
            p50: self.percentile(50)?,
            q3,
            p90: self.percentile(90)?,
            p95: self.percentile(95)?,
            p99: self.percentile(99)?,
            // No gap is longer than the largest number of the microseconds, so a fence at
            // that number has nothing over it either.
            fence: fence
                .edge()
                .map_or(i64::MAX, |edge| i64::try_from(edge).unwrap_or(i64::MAX)),
            outliers: self.histogram.count_from_edge(fence),
        })
    }

    /// A percentile: the gap at place ⌈p × count / 100⌉ of the sorted gaps, counted from 1.
    /// It is the middle of the bucket that holds the place, rounded to four significant
    /// digits, and never outside the minimum and the maximum, which are exact.
    ///
    /// The middle is within 1/128 of the gap at the place, and the rounding moves it by
    /// 1/2,000 at most. So the percentile is within 1% of that gap, and it is a value of
    /// the same bucket.
    fn percentile(&self, percent: u64) -> Option<i64> {
        let place = percentile_place(percent, self.histogram.count());
        let middle = self.histogram.bucket_at(place)?.middle();
        // The minimum and the maximum are not under zero, and the minimum is not over the
        // maximum once there is a gap.
        let inside = four_digits(middle).clamp(self.min as u64, self.max as u64);
        Some(inside as i64)
    }

    /// The longest gaps that are at or over a fence: the list of the outliers. The longest
    /// is first, and of two equal gaps the earlier in the file. It holds at most as many
    /// gaps as the collector keeps.
    pub fn longest_from(&self, fence: i64) -> &[KeptGap] {
        let kept = self.longest.gaps();
        &kept[..kept.partition_point(|gap| gap.micros >= fence)]
    }
}

impl Collector for GapStatistics {
    #[inline]
    fn record(&mut self, record: Record<'_>) -> ControlFlow<()> {
        self.see(&record);
        ControlFlow::Continue(())
    }
}

/// The place of a percentile among so many sorted values, counted from 1: ⌈p × count / 100⌉
/// in whole numbers. `percent` is from 1 to 100.
fn percentile_place(percent: u64, count: u64) -> u64 {
    // The product of two 64-bit numbers, and a result that is not over the count.
    (u128::from(percent) * u128::from(count)).div_ceil(100) as u64
}

/// A sum divided by a count of at least one, rounded half up to a whole number.
fn mean(sum: u128, count: u64) -> i64 {
    let count = u128::from(count);
    // ⌊sum / count + 1/2⌋ with nothing cut before the division. The mean is not over the
    // largest gap, so it fits.
    ((2 * sum + count) / (2 * count)) as i64
}

/// A number rounded half up to four significant digits: 1,875,968 becomes 1,876,000. A
/// number under 10,000 has four digits or fewer and stays.
fn four_digits(value: u64) -> u64 {
    // The unit of the fourth digit.
    let mut unit = 1;
    while value / unit >= 10_000 {
        unit *= 10;
    }
    // Only the largest numbers of 64 bits are too large when they are rounded up. They
    // stay the largest number.
    (value / unit + u64::from(value % unit >= unit - unit / 2)).saturating_mul(unit)
}

/// The bucket that the fence of the outliers falls in: q3 + 1.5 × (q3 − q1), in whole
/// microseconds. The fence that is used is the edge of this bucket.
///
/// The half microsecond of an odd q3 − q1 is cut. The fence is moved up to an edge of a
/// bucket after this, and a bucket starts and ends at whole microseconds, so the half
/// changes nothing.
fn fence_bucket(q1: i64, q3: i64) -> Bucket {
    // q3 is not under q1. The times of a file are inside 111 years, so nothing here comes
    // near the largest number.
    let spread = q3.saturating_sub(q1).max(0);
    let fence = q3.saturating_add(spread).saturating_add(spread / 2);
    Bucket::of(fence.max(0) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::Time;
    use crate::walk::ClockRecord;

    /// A collector that saw records with these gaps, in this order. The record of gap `n`,
    /// counted from 1, starts at line `n + 1`, and a gap under zero is a record out of
    /// order.
    fn collected(limit: usize, gaps: &[i64]) -> GapStatistics {
        let mut statistics = GapStatistics::new(limit);
        let mut clock = ClockRecord {
            line: 1,
            offset: 0,
            time: Time(1_000_000_000),
            len: 10,
        };
        let record = |line: u64, time: Time, before: Option<ClockRecord>| Record {
            line,
            offset: line * 100,
            time,
            before,
            bytes: b"",
            len: line,
            timestamp_at: 0,
            timestamp_len: 0,
        };
        // The first record of a walk has no gap.
        statistics.see(&record(1, clock.time, None));
        for (line, gap) in (2..).zip(gaps) {
            let time = Time(clock.time.0 + gap);
            assert!(
                statistics
                    .record(record(line, time, Some(clock)))
                    .is_continue()
            );
            if *gap >= 0 {
                clock = ClockRecord {
                    line,
                    offset: line * 100,
                    time,
                    len: line,
                };
            }
        }
        statistics
    }

    #[test]
    fn a_number_is_rounded_half_up_to_four_digits() {
        for (value, rounded) in [
            (0, 0),
            (7, 7),
            (999, 999),
            (1_005, 1_005),
            (9_999, 9_999),
            (10_000, 10_000),
            (10_004, 10_000),
            (10_005, 10_010),
            (10_009, 10_010),
            (99_994, 99_990),
            (99_995, 100_000),
            (123_449, 123_400),
            (123_450, 123_500),
            (999_949, 999_900),
            (999_950, 1_000_000),
            (1_875_968, 1_876_000),
            (121_344, 121_300),
            (4_014_080, 4_014_000),
            (1_236_992, 1_237_000),
            (1_003_520, 1_004_000),
            (89_653_248, 89_650_000),
            // The middle of the last bucket. The largest number would round up to one that
            // 64 bits do not hold, and stays.
            ((127 << 57) + (1 << 56), 18_370_000_000_000_000_000),
            (18_444_999_999_999_999_999, 18_440_000_000_000_000_000),
            (u64::MAX, u64::MAX),
        ] {
            assert_eq!(four_digits(value), rounded, "{value}");
        }
        // Every rounded number is a number of four digits and zeros, and half a unit of
        // its fourth digit from the value at most.
        for value in (0..30_000_000u64).step_by(61) {
            let rounded = four_digits(value);
            let mut digits = rounded;
            while digits >= 10_000 {
                assert_eq!(digits % 10, 0, "{value}");
                digits /= 10;
            }
            assert!(rounded.abs_diff(value) * 2_000 <= value.max(1), "{value}");
        }
    }

    #[test]
    fn a_rounded_middle_is_within_1_percent_of_its_bucket_and_stays_in_it() {
        // Every bucket, from the one of 0 to the last. The first and the last value of a
        // bucket are the farthest from its middle.
        let mut start = 0;
        let mut buckets = 0;
        loop {
            let bucket = Bucket::of(start);
            let reported = four_digits(bucket.middle());
            assert_eq!(Bucket::of(reported), bucket, "{start}");
            for value in [start, start + (bucket.width() - 1)] {
                assert!(
                    u128::from(reported.abs_diff(value)) * 100 <= u128::from(value),
                    "{value} is reported as {reported}"
                );
            }
            buckets += 1;
            match bucket.edge() {
                Some(edge) => start = edge,
                None => break,
            }
        }
        assert_eq!(buckets, crate::histogram::BUCKETS);

        // Three digits would not do: 1,049,000 would be reported as 1,060,000, which is
        // more than 1% off, and 1,045,000 as 1,040,000, which is in the bucket before.
        assert_eq!(Bucket::of(1_049_000).middle(), 1_056_768);
        assert_eq!(four_digits(1_056_768), 1_057_000);
        assert_eq!(Bucket::of(1_045_000).middle(), 1_044_480);
        assert_eq!(four_digits(1_044_480), 1_044_000);
        assert_eq!(Bucket::of(1_044_000), Bucket::of(1_045_000));
        assert_ne!(Bucket::of(1_040_000), Bucket::of(1_045_000));
    }

    #[test]
    fn the_place_of_a_percentile_is_the_nearest_rank() {
        for (percent, count, place) in [
            // The 49 gaps of `datetime.log`.
            (25, 49, 13),
            (50, 49, 25),
            (75, 49, 37),
            (90, 49, 45),
            (95, 49, 47),
            (99, 49, 49),
            // One gap, and two.
            (25, 1, 1),
            (99, 1, 1),
            (50, 2, 1),
            (75, 2, 2),
            // A whole number is not rounded up.
            (50, 100, 50),
            (25, 4, 1),
            (99, 100, 99),
            (99, 101, 100),
            (100, 7, 7),
            (99, u64::MAX, u64::MAX - u64::MAX / 100),
        ] {
            assert_eq!(
                percentile_place(percent, count),
                place,
                "{percent} of {count}"
            );
        }
    }

    #[test]
    fn the_mean_is_rounded_half_up() {
        assert_eq!(mean(3, 2), 2);
        assert_eq!(mean(204_442_000, 49), 4_172_286);
        assert_eq!(mean(10, 4), 3);
        assert_eq!(mean(9, 4), 2);
        assert_eq!(mean(4, 3), 1);
        assert_eq!(mean(5, 3), 2);
        assert_eq!(mean(0, 5), 0);
        assert_eq!(mean(7, 1), 7);
        // Twelve million gaps of a hundred years.
        let century: u128 = 3_155_760_000_000_000;
        assert!(century * 12_000_000 > u128::from(u64::MAX));
        assert_eq!(mean(century * 12_000_000, 12_000_000), century as i64);
    }

    #[test]
    fn the_fence_is_in_the_bucket_of_q3_and_one_and_a_half_spreads() {
        // The numbers of `datetime.log`: 4,014,000 + 1.5 × 3,892,700 = 9,853,050.
        let bucket = fence_bucket(121_300, 4_014_000);
        assert_eq!(bucket, Bucket::of(9_853_050));
        assert_eq!(bucket.edge(), Some(9_961_472));
        // When q1 equals q3, it is the bucket of q3.
        assert_eq!(fence_bucket(1_000_000, 1_000_000), Bucket::of(1_000_000));
        // The half microsecond of an odd spread is cut, and the edge is the same.
        assert_eq!(fence_bucket(100, 103), Bucket::of(107));
        assert_eq!(fence_bucket(0, 1), Bucket::of(2));
    }

    #[test]
    fn the_exact_numbers_are_exact() {
        let statistics = collected(10, &[5, 9, 2, 7, 1, 8]);
        assert_eq!((statistics.gaps(), statistics.out_of_order()), (6, 0));
        assert_eq!(statistics.histogram().count(), 6);
        let summary = statistics.summary().unwrap();
        assert_eq!((summary.min, summary.max, summary.mean), (1, 9, 5));
        // Under 128 a bucket holds one value, so the percentiles are exact too.
        assert_eq!((summary.q1, summary.p50, summary.q3), (2, 5, 8));
        assert_eq!((summary.p90, summary.p95, summary.p99), (9, 9, 9));
        // 8 + 1.5 × 6 = 17, and the edge of its bucket is 18.
        assert_eq!((summary.fence, summary.outliers), (18, 0));
        assert_eq!(statistics.longest_from(summary.fence), []);

        // A record out of order has a gap of zero, which is counted.
        let statistics = collected(10, &[5, -30, 4]);
        assert_eq!((statistics.gaps(), statistics.out_of_order()), (3, 1));
        let summary = statistics.summary().unwrap();
        assert_eq!((summary.min, summary.max, summary.mean), (0, 5, 3));

        // No gap, no numbers.
        let statistics = collected(10, &[]);
        assert_eq!((statistics.gaps(), statistics.summary()), (0, None));
    }

    #[test]
    fn the_outliers_are_the_gaps_at_or_over_the_edge_of_the_fence() {
        // q1 is 10 and q3 is 30, so the fence is 60 and the edge of its bucket is 61.
        let gaps = [
            10, 10, 10, 10, 30, 30, 30, 30, 30, 30, 30, 30, 60, 61, 500, 61,
        ];
        let statistics = collected(10, &gaps);
        let summary = statistics.summary().unwrap();
        assert_eq!((summary.q1, summary.q3), (10, 30));
        assert_eq!((summary.fence, summary.outliers), (61, 3));
        let list: Vec<(i64, u64)> = statistics
            .longest_from(summary.fence)
            .iter()
            .map(|gap| (gap.micros, gap.after.line))
            .collect();
        assert_eq!(list, [(500, 16), (61, 15), (61, 17)]);

        // The list holds as many as the collector keeps, and the number counts all.
        let statistics = collected(2, &gaps);
        let summary = statistics.summary().unwrap();
        assert_eq!(summary.outliers, 3);
        assert_eq!(statistics.longest_from(summary.fence).len(), 2);
    }

    #[test]
    fn a_percentile_is_never_outside_the_minimum_and_the_maximum() {
        // The middle of the bucket is 1,236,992, which rounds to 1,237,000.
        let statistics = collected(10, &[1_234_567; 12]);
        let summary = statistics.summary().unwrap();
        for percentile in [
            summary.q1,
            summary.p50,
            summary.q3,
            summary.p90,
            summary.p95,
            summary.p99,
        ] {
            assert_eq!(percentile, 1_234_567);
        }
        assert_eq!((summary.min, summary.max), (1_234_567, 1_234_567));
        // And under the minimum: the middle of the bucket of 10,100 is 10,048, which
        // rounds to 10,050.
        let statistics = collected(10, &[10_100; 3]);
        assert_eq!(statistics.summary().unwrap().p50, 10_100);
    }

    #[test]
    fn the_memory_is_the_same_whatever_the_gaps_are() {
        let mut gaps: Vec<i64> = (0..50_000).map(|n| n * 7_919 % 1_000_003).collect();
        gaps.push(3_502_828_800_000_000);
        let statistics = collected(10, &gaps);
        assert_eq!(statistics.gaps(), 50_001);
        assert_eq!(statistics.longest_from(0).len(), 10);
        assert_eq!(Histogram::BYTES, 30_208);
    }
}
