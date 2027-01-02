//! The buckets of a timeline: the widths a bucket can have, and the collector that counts
//! the records of a walk in them.
//!
//! [`LevelBuckets`] is a collector: it sees records, keeps numbers, and knows no file. It
//! does not know either how long the walk will be in time. So it starts narrow, holds at
//! most [`MAX_BUCKETS`] buckets, and moves to the next wider width when a record falls past
//! the last one. Every width is a whole multiple of the one before, and every bucket starts
//! at a multiple of its width, so the buckets of a narrow width add up to the buckets of a
//! wider one with nothing in a wrong place.
//!
//! Everything here is whole microseconds and whole counts.

use std::fmt;
use std::ops::ControlFlow;
use std::str::FromStr;

use crate::error::Error;
use crate::level::{Level, find_level};
use crate::time::{MICROS_PER_SECOND, Time};
use crate::walk::{Collector, Record};

/// The most buckets that a timeline holds.
pub const MAX_BUCKETS: usize = 1_000;
/// The most buckets of a timeline whose width nobody named.
pub const CHOSEN_BUCKETS: usize = 60;

/// The seventeen widths as a caller writes them, with their seconds. Each is a whole
/// multiple of the one before.
const WIDTHS: [(&str, i64); 17] = [
    ("1s", 1),
    ("5s", 5),
    ("15s", 15),
    ("30s", 30),
    ("1m", 60),
    ("5m", 300),
    ("15m", 900),
    ("30m", 1_800),
    ("1h", 3_600),
    ("3h", 10_800),
    ("6h", 21_600),
    ("12h", 43_200),
    ("1d", 86_400),
    ("7d", 604_800),
    ("28d", 2_419_200),
    ("364d", 31_449_600),
    ("3640d", 314_496_000),
];

/// The width of a bucket of a timeline: one of seventeen, from `1s` to `3640d`.
///
/// It is read from the text that a caller writes, such as `5m`, and written back as that
/// text. The widths are ordered, the narrower before the wider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BucketWidth(u8);

impl BucketWidth {
    /// Every width, the narrowest first.
    pub const ALL: [BucketWidth; 17] = {
        let mut all = [BucketWidth(0); 17];
        let mut at = 0;
        while at < all.len() {
            all[at] = BucketWidth(at as u8);
            at += 1;
        }
        all
    };

    /// The narrowest width: one second.
    pub const NARROWEST: BucketWidth = BucketWidth(0);

    /// The width as a caller writes it.
    pub const fn name(self) -> &'static str {
        WIDTHS[self.0 as usize].0
    }

    /// The width in whole seconds.
    pub const fn seconds(self) -> i64 {
        WIDTHS[self.0 as usize].1
    }

    /// The width in whole microseconds.
    pub const fn micros(self) -> i64 {
        self.seconds() * MICROS_PER_SECOND
    }

    /// The next wider width, or nothing for the widest.
    pub const fn wider(self) -> Option<BucketWidth> {
        if (self.0 as usize) + 1 < WIDTHS.len() {
            Some(BucketWidth(self.0 + 1))
        } else {
            None
        }
    }

    /// The number of the bucket that a time is in: the time divided by the width, with the
    /// rest dropped. Bucket 0 starts at 1970-01-01 00:00:00.
    #[inline]
    fn bucket_of(self, micros: i64) -> i64 {
        micros.div_euclid(self.micros())
    }
}

impl fmt::Display for BucketWidth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for BucketWidth {
    type Err = Error;

    /// Reads a width as a caller writes it. Anything but the seventeen texts is refused,
    /// with a message that lists them.
    fn from_str(text: &str) -> Result<Self, Error> {
        BucketWidth::ALL
            .into_iter()
            .find(|width| width.name() == text)
            .ok_or_else(|| Error::NotABucketWidth(text.to_owned()))
    }
}

/// The seventeen widths as a sentence lists them: `1s, 5s, … 364d and 3640d`.
pub(crate) fn widths_text() -> String {
    let names: Vec<&str> = WIDTHS.iter().map(|(name, _)| *name).collect();
    match names.split_last() {
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// What a bucket counts, and what a timeline counts in all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LevelCounts {
    /// The records, with a level or without one.
    pub records: u64,
    /// The records whose level is an error.
    pub errors: u64,
    /// The records whose level is a warning.
    pub warnings: u64,
    /// The records whose level is info.
    pub info: u64,
    /// The records whose level is debug.
    pub debug: u64,
}

impl LevelCounts {
    /// The records in which no level was found.
    pub const fn without_level(&self) -> u64 {
        self.records - self.errors - self.warnings - self.info - self.debug
    }
}

/// The five counters of a bucket: the records, then one for each level at the place of its
/// number.
type Counters = [u64; 5];

const NO_COUNTS: Counters = [0; 5];

/// The buckets of a walk that is over, at the width that the answer has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountedBuckets {
    /// The width of every bucket.
    pub width: BucketWidth,
    /// Where the first bucket starts: a whole multiple of the width after 1970-01-01
    /// 00:00:00. It is nothing for a walk without a record.
    pub first: Option<Time>,
    /// Every bucket from the one of the first record to the one of the last, the empty
    /// ones too. Each starts one width after the one before it.
    pub buckets: Vec<LevelCounts>,
    /// The five counts of the whole walk: what the buckets add up to.
    pub totals: LevelCounts,
}

/// The collector of the timeline: it counts the records of a walk, and those of each level,
/// in buckets of time.
///
/// A record is counted in the bucket of the clock at the record, so a record that was
/// written late counts where it stands in the file. The place for [`MAX_BUCKETS`] buckets
/// is made once, and nothing is allocated for a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelBuckets {
    /// The width that the caller named, or nothing when the collector chooses.
    named: Option<BucketWidth>,
    /// The width of the buckets now. It only gets wider.
    width: BucketWidth,
    /// The number of the first bucket, at the width of now.
    first: i64,
    /// The counters of [`MAX_BUCKETS`] buckets, from the first one on.
    counters: Vec<Counters>,
    /// How many of them are in use: up to the bucket of the latest record.
    used: usize,
    /// The bucket of the record before, as a place among the counters.
    current: usize,
    /// The first clock that is past that bucket. The clock never goes back, so a record
    /// whose clock is before this is in the same bucket, with no division.
    current_end: i64,
    /// The clock at the first record and at the last one, or nothing before the first.
    clocks: Option<(i64, i64)>,
    /// How many records were out of order.
    out_of_order: u64,
}

impl LevelBuckets {
    /// A collector that counts in buckets of the width that the caller named, or that
    /// chooses the width when the caller named none.
    pub fn new(named: Option<BucketWidth>) -> LevelBuckets {
        LevelBuckets {
            named,
            width: named.unwrap_or(BucketWidth::NARROWEST),
            first: 0,
            counters: vec![NO_COUNTS; MAX_BUCKETS],
            used: 0,
            current: 0,
            current_end: i64::MIN,
            clocks: None,
            out_of_order: 0,
        }
    }

    /// Takes one record of a walk, and finds its level.
    #[inline]
    pub fn see(&mut self, record: &Record<'_>) {
        let level = find_level(record.bytes, record.timestamp_at, record.timestamp_len);
        self.count(record.clock(), record.out_of_order(), level);
    }

    /// Counts one record with the clock at it and its level. The clock is not earlier than
    /// the clock of the record before.
    #[inline]
    pub fn count(&mut self, clock: Time, out_of_order: bool, level: Option<Level>) {
        let clock = clock.micros();
        if clock >= self.current_end {
            self.move_to(clock);
        }
        self.out_of_order += u64::from(out_of_order);
        let counters = &mut self.counters[self.current];
        counters[0] += 1;
        if let Some(level) = level {
            counters[level as usize] += 1;
        }
        if let Some((_, last)) = &mut self.clocks {
            *last = clock;
        }
    }

    /// Makes the bucket of a clock the current one. The first record of a walk comes here,
    /// and so does every record whose clock is past the bucket of the record before.
    #[cold]
    fn move_to(&mut self, clock: i64) {
        if self.clocks.is_none() {
            self.clocks = Some((clock, clock));
            self.first = self.width.bucket_of(clock);
        }
        // Past the last bucket there is: to the next wider width, until the record fits.
        // A timeline of the widest width covers the valid years many times over.
        while self.width.bucket_of(clock) - self.first >= MAX_BUCKETS as i64 {
            let Some(wider) = self.width.wider() else {
                break;
            };
            self.widen_to(wider);
        }
        let bucket = self.width.bucket_of(clock);
        self.current = ((bucket - self.first) as usize).min(MAX_BUCKETS - 1);
        self.used = self.used.max(self.current + 1);
        self.current_end = (bucket + 1).saturating_mul(self.width.micros());
    }

    /// Moves to a wider width: the buckets that share a wider one are added up.
    ///
    /// A wider bucket starts at a multiple of the wider width, and not at the first bucket
    /// of now. So the first wider bucket can hold fewer of the narrow ones than the others.
    fn widen_to(&mut self, wider: BucketWidth) {
        // A whole number: every width is a multiple of the one before.
        let share = wider.seconds() / self.width.seconds();
        let first = self.first.div_euclid(share);
        for from in 0..self.used {
            let to = ((self.first + from as i64).div_euclid(share) - first) as usize;
            // The place of a wider bucket is never after the narrow one, and every place
            // before `from` holds a wider bucket by now.
            if to != from {
                let moved = std::mem::replace(&mut self.counters[from], NO_COUNTS);
                for (sum, count) in self.counters[to].iter_mut().zip(moved) {
                    *sum += count;
                }
            }
        }
        if self.used > 0 {
            let last = (self.first + self.used as i64 - 1).div_euclid(share);
            self.used = (last - first) as usize + 1;
        }
        self.first = first;
        self.width = wider;
        // The next record finds its bucket again.
        self.current_end = i64::MIN;
    }

    /// How many records of the walk were out of order: earlier than the clock before them.
    /// Each is counted in the bucket of that clock.
    pub fn out_of_order(&self) -> u64 {
        self.out_of_order
    }

    /// The buckets of the walk, when it is over.
    ///
    /// When nobody named a width, the collector moves on to the narrowest width that gives
    /// at most [`CHOSEN_BUCKETS`] buckets. When the caller named a width and the walk did
    /// not fit in [`MAX_BUCKETS`] buckets of it, the error is [`Error::TooManyBuckets`]: it
    /// says how many buckets the named width gives, and names the narrowest width that
    /// fits.
    pub fn finish(mut self) -> Result<CountedBuckets, Error> {
        match (self.named, self.clocks) {
            (Some(named), Some((first, last))) if named != self.width => {
                return Err(Error::TooManyBuckets {
                    width: named,
                    buckets: (named.bucket_of(last) - named.bucket_of(first)) as u64 + 1,
                    fits: self.width,
                });
            }
            (Some(_), _) => {}
            (None, _) => {
                while self.used > CHOSEN_BUCKETS
                    && let Some(wider) = self.width.wider()
                {
                    self.widen_to(wider);
                }
            }
        }

        let buckets: Vec<LevelCounts> = self.counters[..self.used]
            .iter()
            .map(|&[records, errors, warnings, info, debug]| LevelCounts {
                records,
                errors,
                warnings,
                info,
                debug,
            })
            .collect();
        let mut totals = LevelCounts::default();
        for bucket in &buckets {
            totals.records += bucket.records;
            totals.errors += bucket.errors;
            totals.warnings += bucket.warnings;
            totals.info += bucket.info;
            totals.debug += bucket.debug;
        }
        Ok(CountedBuckets {
            width: self.width,
            first: self
                .clocks
                .map(|_| Time(self.first.saturating_mul(self.width.micros()))),
            buckets,
            totals,
        })
    }
}

impl Collector for LevelBuckets {
    #[inline]
    fn record(&mut self, record: Record<'_>) -> ControlFlow<()> {
        self.see(&record);
        ControlFlow::Continue(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clock so many seconds after 2026-03-14 00:00:00, which is 20,526 days after 1970.
    fn at(seconds: i64) -> Time {
        Time((20_526 * 86_400 + seconds) * MICROS_PER_SECOND)
    }

    /// A collector that counted a record at each of these seconds, with these levels.
    fn counted(named: Option<&str>, records: &[(i64, Option<Level>)]) -> LevelBuckets {
        let mut buckets = LevelBuckets::new(named.map(|name| name.parse().unwrap()));
        for &(seconds, level) in records {
            buckets.count(at(seconds), false, level);
        }
        buckets
    }

    /// The records of each bucket, and the seconds where the first one starts.
    fn records_of(counted: &CountedBuckets) -> (Option<i64>, Vec<u64>) {
        let first = counted
            .first
            .map(|first| (first.micros() - at(0).micros()) / MICROS_PER_SECOND);
        let records = counted.buckets.iter().map(|b| b.records).collect();
        (first, records)
    }

    #[test]
    fn every_width_is_a_whole_multiple_of_the_one_before() {
        for pair in BucketWidth::ALL.windows(2) {
            let (narrow, wide) = (pair[0], pair[1]);
            assert!(narrow < wide);
            assert_eq!(wide.seconds() % narrow.seconds(), 0, "{narrow} and {wide}");
            assert!(
                wide.seconds() / narrow.seconds() >= 2,
                "{narrow} and {wide}"
            );
            assert_eq!(narrow.wider(), Some(wide));
        }
        assert_eq!(BucketWidth::ALL[16].wider(), None);
        assert_eq!(BucketWidth::NARROWEST.micros(), 1_000_000);
        // A day, and ten years of 364 days.
        assert_eq!("1d".parse::<BucketWidth>().unwrap().seconds(), 24 * 3_600);
        assert_eq!(
            "3640d".parse::<BucketWidth>().unwrap().seconds(),
            3_640 * 24 * 3_600
        );
    }

    #[test]
    fn a_width_is_read_from_its_text_and_written_back() {
        let names: Vec<String> = BucketWidth::ALL.iter().map(ToString::to_string).collect();
        assert_eq!(
            names.join(" "),
            "1s 5s 15s 30s 1m 5m 15m 30m 1h 3h 6h 12h 1d 7d 28d 364d 3640d"
        );
        for width in BucketWidth::ALL {
            assert_eq!(width.name().parse::<BucketWidth>().unwrap(), width);
        }
        assert_eq!(
            widths_text(),
            "1s, 5s, 15s, 30s, 1m, 5m, 15m, 30m, 1h, 3h, 6h, 12h, 1d, 7d, 28d, 364d and 3640d"
        );
    }

    #[test]
    fn a_record_is_counted_in_its_bucket_and_in_its_level() {
        let buckets = counted(
            Some("5s"),
            &[
                (7, Some(Level::Info)),
                (9, Some(Level::Error)),
                (10, None),
                (10, Some(Level::Warning)),
                (24, Some(Level::Debug)),
            ],
        );
        let counted = buckets.finish().unwrap();
        assert_eq!(counted.width.name(), "5s");
        // The first bucket starts at second 5, a multiple of the width.
        assert_eq!(counted.first, Some(at(5)));
        let count = |records, errors, warnings, info, debug| LevelCounts {
            records,
            errors,
            warnings,
            info,
            debug,
        };
        assert_eq!(
            counted.buckets,
            [
                count(2, 1, 0, 1, 0),
                count(2, 0, 1, 0, 0),
                count(0, 0, 0, 0, 0),
                count(1, 0, 0, 0, 1),
            ]
        );
        assert_eq!(counted.totals, count(5, 1, 1, 1, 1));
        assert_eq!(counted.totals.without_level(), 1);
    }

    #[test]
    fn a_record_past_the_last_bucket_moves_the_collector_to_a_wider_width() {
        // Seconds 7 to 1006 are 1,000 buckets of one second.
        let mut buckets = counted(None, &[(7, None), (8, None), (12, None), (1_006, None)]);
        assert_eq!((buckets.width.name(), buckets.used), ("1s", 1_000));
        // One second more is past the last one. The wider buckets start at multiples of
        // five seconds: 5 holds the seconds 7 and 8, and 10 holds 12.
        buckets.count(at(1_007), false, None);
        assert_eq!((buckets.width.name(), buckets.used), ("5s", 201));
        assert_eq!(buckets.first * 5, at(5).micros() / MICROS_PER_SECOND);
        assert_eq!(buckets.counters[0][0], 2);
        assert_eq!(buckets.counters[1][0], 1);
        assert_eq!(buckets.counters[200][0], 2);
        assert!(buckets.counters[201..].iter().all(|c| *c == NO_COUNTS));

        // A record far later moves it on until the record fits: 100,000 seconds are 334
        // buckets of five minutes.
        buckets.count(at(100_000), false, None);
        assert_eq!((buckets.width.name(), buckets.used), ("5m", 334));
        assert_eq!(buckets.counters[0][0], 3);
        assert_eq!(buckets.counters[3][0], 2);
        assert_eq!(buckets.counters[333][0], 1);

        // At the end it moves on to at most 60 buckets: 112 of fifteen minutes are too
        // many, and 56 of thirty are not.
        let counted = buckets.finish().unwrap();
        assert_eq!(counted.width.name(), "30m");
        let (first, records) = records_of(&counted);
        assert_eq!(first, Some(0));
        assert_eq!(records.len(), 56);
        assert_eq!((records[0], records[55], counted.totals.records), (5, 1, 6));
    }

    #[test]
    fn the_place_for_the_buckets_is_made_once() {
        let mut buckets = LevelBuckets::new(None);
        let place = buckets.counters.as_ptr();
        // Four days, a record every 97 seconds.
        for seconds in (0..4 * 86_400).step_by(97) {
            buckets.count(at(seconds), false, Some(Level::Info));
        }
        assert_eq!(buckets.counters.as_ptr(), place);
        assert_eq!(buckets.counters.len(), MAX_BUCKETS);
        assert_eq!((buckets.width.name(), buckets.used), ("15m", 384));
    }

    #[test]
    fn a_walk_without_a_record_has_no_bucket() {
        for named in [None, Some("1h")] {
            let empty = counted(named, &[]).finish().unwrap();
            assert_eq!(empty.width.name(), named.unwrap_or("1s"));
            assert_eq!((empty.first, empty.buckets.len()), (None, 0));
            assert_eq!(empty.totals, LevelCounts::default());
        }
    }

    #[test]
    fn a_named_width_that_does_not_fit_is_an_error_that_names_the_one_that_does() {
        // 1,000 buckets fit.
        let fits = counted(Some("1s"), &[(0, None), (999, None)])
            .finish()
            .unwrap();
        assert_eq!(fits.buckets.len(), 1_000);
        // One more does not.
        let error = counted(Some("1s"), &[(0, None), (1_000, None)])
            .finish()
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "a bucket of 1s gives 1001 buckets, and a timeline holds 1000 at most. Pass a \
             bucket of 5s or wider, or a shorter interval"
        );
    }
}
