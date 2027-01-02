//! A histogram of whole numbers that counts every value, in a size that never grows.
//!
//! The statistics of the gaps need every gap of an interval, and a file of 1 GB has twelve
//! million of them. So the gaps are counted in buckets. A bucket is at most 1/64 as wide as
//! the value it starts at, and a value is within 1/128 of the middle of its bucket. A
//! percentile is read from the counts, and the number of values from an edge of a bucket on
//! is exact.
//!
//! Only whole numbers are used. No floating point and no logarithm touch a value.

/// How many buckets a histogram has: one for every value under 128, and 64 for each place
/// of the highest bit from 7 to 63.
pub const BUCKETS: usize = 128 + 64 * 57;

/// The values under this one have a bucket of their own.
const EXACT: u64 = 128;

/// A bucket of a [`Histogram`]: a run of values that are counted together.
///
/// A value under 128 has a bucket of its own. A value of 128 or more is named by two
/// numbers: the place of its highest bit, and the six bits after that bit. All values with
/// the same two numbers share a bucket. The buckets follow each other with no hole, from 0
/// to the largest 64-bit number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Bucket(u16);

impl Bucket {
    /// The bucket of a value.
    #[inline]
    pub const fn of(value: u64) -> Bucket {
        // The low bits that the bucket does not tell apart: none for a value under 128,
        // and for a highest bit at place e the e − 6 bits under the seven that name it.
        let low = 57u32.saturating_sub(value.leading_zeros());
        // Under 128 this is the value. From there on, the seven bits are 64 to 127, so 64
        // buckets follow for every number of low bits: 128 to 191 for one, and so on.
        Bucket((((low as u64) << 6) + (value >> low)) as u16)
    }

    /// The number of the bucket among all buckets, from 0. It is under [`BUCKETS`].
    #[inline]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// The number of low bits that the bucket does not tell apart.
    const fn low(self) -> u32 {
        if (self.0 as u64) < EXACT {
            0
        } else {
            (self.0 as u32 >> 6) - 1
        }
    }

    /// The first value of the bucket.
    pub const fn start(self) -> u64 {
        let index = self.0 as u64;
        if index < EXACT {
            index
        } else {
            (64 + (index & 63)) << self.low()
        }
    }

    /// How many values the bucket holds. It is 1 for a value under 128, and at most 1/64 of
    /// the first value otherwise.
    pub const fn width(self) -> u64 {
        1 << self.low()
    }

    /// The middle of the bucket: its first value plus half its width. Every value of the
    /// bucket is within 1/128 of it, and a value under 128 is its own middle.
    pub const fn middle(self) -> u64 {
        self.start() + self.width() / 2
    }

    /// The edge of the bucket: the first value after it. The last bucket has none, because
    /// no 64-bit number comes after it.
    pub const fn edge(self) -> Option<u64> {
        self.start().checked_add(self.width())
    }
}

/// Counts values in [`BUCKETS`] buckets. The place for the counts is made once, and is the
/// same whatever the values are and however many there are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Histogram {
    /// How many values each bucket holds.
    counts: Box<[u64; BUCKETS]>,
    /// How many values there are in all.
    count: u64,
}

impl Histogram {
    /// The bytes of the counts: the memory that a histogram takes beside its own few
    /// fields.
    pub const BYTES: usize = size_of::<[u64; BUCKETS]>();

    /// A histogram with no value in it.
    pub fn new() -> Histogram {
        Histogram {
            counts: Box::new([0; BUCKETS]),
            count: 0,
        }
    }

    /// Counts one value.
    #[inline]
    pub fn add(&mut self, value: u64) {
        self.counts[Bucket::of(value).index()] += 1;
        self.count += 1;
    }

    /// How many values were counted.
    pub fn count(&self) -> u64 {
        self.count
    }

    /// The bucket that holds the value at a place of the sorted values. The places are
    /// counted from 1: place 1 is the smallest value, and place [`count`](Self::count) the
    /// largest. There is no bucket for place 0 or for a place after the last.
    pub fn bucket_at(&self, place: u64) -> Option<Bucket> {
        if place == 0 || place > self.count {
            return None;
        }
        let mut before = 0;
        for (index, count) in self.counts.iter().enumerate() {
            before += count;
            if before >= place {
                return Some(Bucket(index as u16));
            }
        }
        None
    }

    /// How many values are at or over the edge of a bucket: the sum of the buckets after
    /// it. The number is exact, because no bucket lies across an edge.
    pub fn count_from_edge(&self, bucket: Bucket) -> u64 {
        self.counts[bucket.index() + 1..].iter().sum()
    }
}

impl Default for Histogram {
    fn default() -> Self {
        Histogram::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every value from 0 to 100,000, and every power of two with the value one under it
    /// and the value one over it, up to 2^63.
    fn values() -> Vec<u64> {
        let mut values: Vec<u64> = (0..=100_000).collect();
        for place in 0..=63 {
            let power = 1u64 << place;
            values.extend([power - 1, power, power + 1]);
        }
        values.push(u64::MAX - 1);
        values.push(u64::MAX);
        values.sort_unstable();
        values.dedup();
        values
    }

    #[test]
    fn a_value_is_inside_its_bucket() {
        for value in values() {
            let bucket = Bucket::of(value);
            assert!(bucket.start() <= value, "{value}");
            // The last value of the bucket, which also stands for the last bucket of all.
            assert!(value - bucket.start() < bucket.width(), "{value}");
            assert_eq!(Bucket::of(bucket.start()), bucket, "{value}");
            assert_eq!(
                Bucket::of(bucket.start() + (bucket.width() - 1)),
                bucket,
                "{value}"
            );
        }
    }

    #[test]
    fn the_buckets_follow_each_other_with_no_hole() {
        // By the values: the value after a bucket is the first of the next bucket.
        for value in values() {
            let bucket = Bucket::of(value);
            match bucket.edge() {
                Some(edge) => {
                    let next = Bucket::of(edge);
                    assert_eq!(next.index(), bucket.index() + 1, "{value}");
                    assert_eq!(next.start(), edge, "{value}");
                    assert_eq!(Bucket::of(edge - 1), bucket, "{value}");
                }
                None => assert_eq!(bucket.index(), BUCKETS - 1, "{value}"),
            }
        }
        // And by the buckets: each one starts at the edge of the one before it.
        let mut start = 0;
        for index in 0..BUCKETS {
            let bucket = Bucket(index as u16);
            assert_eq!(bucket.start(), start, "bucket {index}");
            assert_eq!(Bucket::of(start).index(), index);
            match bucket.edge() {
                Some(edge) => start = edge,
                None => assert_eq!(index, BUCKETS - 1),
            }
        }
    }

    #[test]
    fn the_middle_is_within_1_128_of_every_value_of_the_bucket() {
        let within =
            |value: u64, middle: u64| u128::from(value.abs_diff(middle)) * 128 <= u128::from(value);
        for value in values() {
            let bucket = Bucket::of(value);
            assert!(within(value, bucket.middle()), "{value}");
            // The two ends of the bucket are the values that are farthest from it.
            assert!(within(bucket.start(), bucket.middle()), "{value}");
            let last = bucket.start() + (bucket.width() - 1);
            assert!(within(last, bucket.middle()), "{value}");
        }
    }

    #[test]
    fn a_bucket_of_128_or_more_is_at_most_1_64_as_wide_as_its_first_value() {
        for value in values() {
            let bucket = Bucket::of(value);
            if value < 128 {
                assert_eq!(bucket.width(), 1, "{value}");
            } else {
                assert!(
                    u128::from(bucket.width()) * 64 <= u128::from(bucket.start()),
                    "{value}"
                );
                // It starts at a multiple of its width.
                assert_eq!(bucket.start() % bucket.width(), 0, "{value}");
                assert!(bucket.width().is_power_of_two(), "{value}");
            }
        }
        // The place of the highest bit decides the width: 2 from 128 on, 4 from 256 on.
        assert_eq!(Bucket::of(128).width(), 2);
        assert_eq!(Bucket::of(255).width(), 2);
        assert_eq!(Bucket::of(256).width(), 4);
        assert_eq!(Bucket::of(1 << 20).width(), 1 << 14);
        assert_eq!(Bucket::of(u64::MAX).width(), 1 << 57);
    }

    #[test]
    fn a_value_under_128_is_its_own_middle() {
        for value in 0..128 {
            let bucket = Bucket::of(value);
            assert_eq!(bucket.index(), value as usize);
            assert_eq!(
                (bucket.start(), bucket.middle(), bucket.edge()),
                (value, value, Some(value + 1))
            );
        }
        // From 128 on a bucket holds two values or more, and the middle is between them.
        let bucket = Bucket::of(128);
        assert_eq!(
            (bucket.start(), bucket.middle(), bucket.edge()),
            (128, 129, Some(130))
        );
        assert_eq!(Bucket::of(129), bucket);
        assert_ne!(Bucket::of(130), bucket);
    }

    #[test]
    fn the_buckets_of_the_hand_calculation() {
        // The numbers of `datetime.log` in the prompt of this step.
        for (value, start, middle, edge) in [
            (1_873_000, 1_867_776, 1_875_968, 1_884_160),
            (121_000, 120_832, 121_344, 121_856),
            (4_012_000, 3_997_696, 4_014_080, 4_030_464),
            (9_853_050, 9_830_400, 9_895_936, 9_961_472),
            (1_234_567, 1_228_800, 1_236_992, 1_245_184),
        ] {
            let bucket = Bucket::of(value);
            assert_eq!(
                (bucket.start(), bucket.middle(), bucket.edge()),
                (start, middle, Some(edge)),
                "{value}"
            );
        }
    }

    #[test]
    fn the_number_of_buckets_is_fixed_and_the_largest_number_has_one() {
        assert_eq!(BUCKETS, 3_776);
        assert_eq!(Histogram::BYTES, 30_208);
        assert_eq!(Histogram::new().counts.len(), BUCKETS);

        let last = Bucket::of(u64::MAX);
        assert_eq!(last.index(), BUCKETS - 1);
        assert_eq!(last.start(), 127 << 57);
        assert_eq!(last.edge(), None);
        assert_eq!(last.middle(), (127 << 57) + (1 << 56));
        // The largest gap that a time can have is in the bucket before the last 64.
        assert_eq!(Bucket::of(i64::MAX as u64).index(), BUCKETS - 65);

        let mut histogram = Histogram::new();
        histogram.add(u64::MAX);
        histogram.add(0);
        assert_eq!(histogram.count(), 2);
        assert_eq!(histogram.bucket_at(1), Some(Bucket::of(0)));
        assert_eq!(histogram.bucket_at(2), Some(last));
        assert_eq!(histogram.count_from_edge(last), 0);
        assert_eq!(histogram.count_from_edge(Bucket::of(0)), 1);
    }

    /// Values in no order: some under 128, some that share a bucket, some equal, and some
    /// far apart.
    const LIST: [u64; 24] = [
        1_873_000,
        0,
        17,
        127,
        128,
        129,
        130,
        4_012_000,
        4_012_001,
        4_030_464,
        90_000_000,
        121_000,
        121_000,
        121_000,
        999,
        1_000,
        1_001,
        3,
        3,
        65_536,
        65_535,
        8_805_000,
        3_502_828_800_000_000,
        17,
    ];

    fn histogram_of(values: &[u64]) -> Histogram {
        let mut histogram = Histogram::new();
        for &value in values {
            histogram.add(value);
        }
        histogram
    }

    #[test]
    fn the_value_at_every_place_is_in_the_bucket_that_the_histogram_names() {
        let histogram = histogram_of(&LIST);
        let mut sorted = LIST;
        sorted.sort_unstable();
        assert_eq!(histogram.count(), sorted.len() as u64);

        for (place, value) in (1..).zip(sorted) {
            let bucket = histogram.bucket_at(place).unwrap();
            assert_eq!(bucket, Bucket::of(value), "place {place}");
            assert!(bucket.start() <= value && value - bucket.start() < bucket.width());
        }
        // There is no place 0, and none after the last.
        assert_eq!(histogram.bucket_at(0), None);
        assert_eq!(histogram.bucket_at(sorted.len() as u64 + 1), None);
        assert_eq!(Histogram::new().bucket_at(1), None);
        assert_eq!(Histogram::default(), Histogram::new());
    }

    #[test]
    fn the_count_from_an_edge_on_is_a_count_over_the_list() {
        let histogram = histogram_of(&LIST);
        // The edge of the bucket of every value of the list, and of some values between.
        let mut asked = LIST.to_vec();
        asked.extend([1, 64, 200, 70_000, 1_000_000, 50_000_000, u64::MAX / 2]);
        for value in asked {
            let bucket = Bucket::of(value);
            let edge = bucket.edge().unwrap();
            let over = LIST.iter().filter(|&&other| other >= edge).count();
            assert_eq!(histogram.count_from_edge(bucket), over as u64, "{value}");
        }
        // 4,012,000 and 4,012,001 share a bucket, and 4,030,464 is the edge of it.
        assert_eq!(Bucket::of(4_012_000), Bucket::of(4_012_001));
        assert_eq!(histogram.count_from_edge(Bucket::of(4_012_000)), 4);
        assert_eq!(histogram.count_from_edge(Bucket::of(4_030_464)), 3);
    }
}
