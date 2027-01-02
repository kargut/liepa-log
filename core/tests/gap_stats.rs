//! `gap_stats`: the statistics of the gaps of an interval, against a second calculation
//! that holds every gap of the interval in memory, sorts them, and works in whole
//! microseconds.

mod common;

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use common::{
    Facts, NaiveRecord, answered, generated, json_keys, late_in, late_note, logs_with_a_family,
    naive_gaps, naive_of, naive_range, naive_records, options_of,
};
use liepa_log_core::{
    BUCKETS, DEFAULT_GAPS, Duration, Error, Gap, GapStatsOptions, GapStatsResult, GapsOptions,
    Histogram, IndexOptions, LINE_BUFFER_BYTES, MAX_GAPS, PERCENTILE_ERROR, Store, Time, find_gaps,
    gap_stats,
};

// ------------------------------------------------------------------ the helpers

/// A file of `testdata/`. The tests run in the folder of the crate, one folder below it,
/// and the path is written with `/` so that an answer is the same text on every system.
fn log(name: &str) -> PathBuf {
    PathBuf::from(format!("../testdata/{name}"))
}

/// Writes a file that a test made and returns its path. Every test names its own files.
fn written(name: &str, data: &[u8]) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("gap_stats");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    fs::write(&path, data).unwrap();
    path
}

/// The whole file, with nothing else.
fn all() -> GapStatsOptions {
    GapStatsOptions::default()
}

/// The options for an interval, with nothing else.
fn between(from: Option<&str>, to: Option<&str>) -> GapStatsOptions {
    GapStatsOptions {
        from: from.map(str::to_owned),
        to: to.map(str::to_owned),
        ..GapStatsOptions::default()
    }
}

fn limit(options: GapStatsOptions, limit: u64) -> GapStatsOptions {
    GapStatsOptions {
        limit: Some(limit),
        ..options
    }
}

/// A store with a checkpoint every 4 lines, so that a small file has many.
fn close_checkpoints() -> Store {
    Store::new().checkpoint_every(4)
}

fn ask(store: &Store, path: &Path, options: &GapStatsOptions) -> GapStatsResult {
    gap_stats(store, path, options)
        .unwrap_or_else(|error| panic!("{}: {options:?}: {error}", path.display()))
}

/// An answer, from a new store.
fn stats(path: &Path, options: &GapStatsOptions) -> GapStatsResult {
    ask(&Store::new(), path, options)
}

/// The message of what is refused.
fn refused(path: &Path, options: &GapStatsOptions) -> String {
    match gap_stats(&Store::new(), path, options) {
        Ok(answer) => panic!("{options:?} was answered with {} gaps", answer.gaps),
        Err(error) => error.to_string(),
    }
}

/// So many whole seconds as microseconds.
fn seconds(seconds: u64) -> i64 {
    seconds as i64 * 1_000_000
}

/// The microseconds of a duration that an answer must have.
fn micros(duration: Option<Duration>) -> i64 {
    duration.expect("an answer with a gap").micros()
}

/// The six percentiles of an answer in microseconds, in the order 25, 50, 75, 90, 95, 99.
fn percentiles(answer: &GapStatsResult) -> [i64; 6] {
    let percentiles = answer.percentiles.expect("an answer with a gap");
    let outliers = answer.outliers.as_ref().expect("an answer with a gap");
    [
        outliers.q1_seconds.micros(),
        percentiles.p50.micros(),
        outliers.q3_seconds.micros(),
        percentiles.p90.micros(),
        percentiles.p95.micros(),
        percentiles.p99.micros(),
    ]
}

/// The outliers of an answer, each as its microseconds, the line of the record before it
/// and the line of the record after it.
fn outlier_lines(answer: &GapStatsResult) -> Vec<(i64, u64, u64)> {
    let outliers = answer.outliers.as_ref().expect("an answer with a gap");
    outliers
        .gaps
        .iter()
        .map(|gap| (gap.seconds.micros(), gap.before.line, gap.after.line))
        .collect()
}

/// A log whose records follow each other with these gaps, in microseconds. Its times are
/// written with six digits after the point, and with a zone.
fn log_with_gaps(gaps: &[i64]) -> Vec<u8> {
    let mut data = Vec::new();
    // The first record is at 09:00:00.
    let mut time: i64 = 9 * 3_600 * 1_000_000;
    let mut write = |time: i64, number: usize| {
        let (second, fraction) = (time / 1_000_000, time % 1_000_000);
        writeln!(
            data,
            "2026-03-14T{:02}:{:02}:{:02}.{fraction:06}Z INFO record {number}",
            second / 3_600,
            second / 60 % 60,
            second % 60
        )
        .unwrap();
    };
    write(time, 1);
    for (number, gap) in (2..).zip(gaps) {
        time += gap;
        write(time, number);
    }
    data
}

// --------------------------------------------------------- the second calculation

/// The bucket of a gap by the second calculation: its first value and its width. A gap
/// under 128 is alone. Above that the width is the largest power of two that leaves the gap
/// with seven bits: the highest bit and the six after it.
fn naive_bucket(value: i64) -> (i64, i64) {
    let mut width = 1;
    while value / width >= 128 {
        width *= 2;
    }
    (value - value % width, width)
}

/// A number rounded half up to four significant digits, by its digits as text.
fn naive_four_digits(value: i64) -> i64 {
    let text = value.to_string();
    if text.len() <= 4 {
        return value;
    }
    let head: i64 = text[..4].parse().unwrap();
    let up = text.as_bytes()[4] >= b'5';
    (head + i64::from(up)) * 10_i64.pow(text.len() as u32 - 4)
}

/// A percentile of sorted gaps by the second calculation: the gap at its place, and the
/// number that an answer reports for it.
fn naive_percentile(sorted: &[i64], percent: usize) -> (i64, i64) {
    let place = (percent * sorted.len()).div_ceil(100);
    let exact = sorted[place - 1];
    let (start, width) = naive_bucket(exact);
    let reported = naive_four_digits(start + width / 2).clamp(sorted[0], sorted[sorted.len() - 1]);
    (exact, reported)
}

/// Checks an answer against the second calculation over the records of its interval. Every
/// gap is held in memory and sorted. `most` is the `limit` of the answer.
fn assert_stats(
    answer: &GapStatsResult,
    inside: &[&NaiveRecord],
    most: u64,
    zoned: bool,
    what: &str,
) {
    // The longest first, and equal ones in the order of the file.
    let longest = naive_gaps(inside);
    let mut sorted: Vec<i64> = longest.iter().map(|&(micros, _, _)| micros).collect();
    sorted.sort_unstable();
    let count = sorted.len();

    assert_eq!(answer.gaps, count as u64, "{what}");
    assert_eq!(answer.out_of_order, late_in(inside) as u64, "{what}");
    assert_eq!(answer.interval.records, inside.len() as u64, "{what}");
    assert_eq!(answer.percentile_error, 0.01, "{what}");
    if count == 0 {
        assert_eq!(
            (answer.min_seconds, answer.max_seconds, answer.mean_seconds),
            (None, None, None),
            "{what}"
        );
        assert_eq!((answer.percentiles, &answer.outliers), (None, &None));
        return;
    }

    // The exact values are equal.
    let (min, max) = (sorted[0], sorted[count - 1]);
    let sum: i128 = sorted.iter().map(|&micros| i128::from(micros)).sum();
    let mean = ((2 * sum + count as i128) / (2 * count as i128)) as i64;
    assert_eq!(
        (
            micros(answer.min_seconds),
            micros(answer.max_seconds),
            micros(answer.mean_seconds)
        ),
        (min, max, mean),
        "{what}"
    );

    // Each percentile is within 1% of the gap at its place, and it is the number that the
    // second calculation reports.
    for (percent, reported) in [25, 50, 75, 90, 95, 99]
        .into_iter()
        .zip(percentiles(answer))
    {
        let (exact, expected) = naive_percentile(&sorted, percent);
        assert!(
            (i128::from(reported) - i128::from(exact)).abs() * 100 <= i128::from(exact),
            "{what}: p{percent} is {reported}, and the gap at its place is {exact}"
        );
        assert_eq!(reported, expected, "{what}: p{percent}");
        assert!((min..=max).contains(&reported), "{what}: p{percent}");
    }

    // The number of outliers is every gap at or over the fence that the answer names.
    let outliers = answer.outliers.as_ref().unwrap();
    let fence = outliers.fence_seconds.micros();
    let over = sorted.iter().filter(|&&micros| micros >= fence).count() as u64;
    assert_eq!(outliers.total, over, "{what}: the outliers");

    // The fence: q3 + 1.5 × (q3 − q1) from the q1 and q3 that are reported, moved up to
    // the edge of its bucket.
    let (q1, q3) = (outliers.q1_seconds.micros(), outliers.q3_seconds.micros());
    let formula = q3 + (q3 - q1) + (q3 - q1) / 2;
    let (start, width) = naive_bucket(formula);
    assert_eq!(fence, start + width, "{what}");
    assert!(fence > formula, "{what}");

    // The list is the longest outliers, as `find_gaps` lists gaps.
    let expected: Vec<Gap> = longest
        .iter()
        .take(over.min(most) as usize)
        .map(|gap| answered(gap, zoned))
        .collect();
    assert_eq!(outliers.gaps, expected, "{what}");
    assert!(
        outliers
            .gaps
            .iter()
            .all(|gap| gap.seconds.micros() >= fence),
        "{what}"
    );
    assert_eq!(
        (outliers.returned, outliers.truncated),
        (over.min(most), over > most),
        "{what}"
    );
}

#[test]
fn the_second_calculation_has_the_numbers_of_the_hand_calculation() {
    assert_eq!(naive_bucket(1_873_000), (1_867_776, 16_384));
    assert_eq!(naive_bucket(9_853_050), (9_830_400, 131_072));
    assert_eq!(naive_bucket(127), (127, 1));
    assert_eq!(naive_bucket(128), (128, 2));
    assert_eq!(naive_bucket(0), (0, 1));
    assert_eq!(naive_four_digits(1_875_968), 1_876_000);
    assert_eq!(naive_four_digits(121_344), 121_300);
    assert_eq!(naive_four_digits(9_999), 9_999);
    assert_eq!(naive_four_digits(999_950), 1_000_000);
    assert_eq!(naive_four_digits(10_005), 10_010);
    assert_eq!(naive_four_digits(10_004), 10_000);
}

// ------------------------------------------------------------------------ the JSON

/// The result for `testdata/datetime.log`. This text fixes the names and the order of the
/// fields.
const DATETIME_JSON: &str = r#"{
  "file": "testdata/datetime.log",
  "time_format": "datetime@start",
  "interval": {
    "first_line": 1,
    "last_line": 50,
    "records": 50
  },
  "gaps": 49,
  "out_of_order": 0,
  "min_seconds": 0.0,
  "max_seconds": 90.0,
  "mean_seconds": 4.172286,
  "percentiles": {
    "p50": 1.876,
    "p90": 6.455,
    "p95": 7.635,
    "p99": 89.65
  },
  "percentile_error": 0.01,
  "outliers": {
    "q1_seconds": 0.1213,
    "q3_seconds": 4.014,
    "fence_seconds": 9.961472,
    "total": 1,
    "returned": 1,
    "truncated": false,
    "gaps": [
      {
        "seconds": 90.0,
        "before": {
          "line": 26,
          "time": "2026-03-14T09:16:09.617",
          "text": "2026-03-14 09:16:09,617 [worker-2] WARN  Lock on table payments still held, next check in 90 s"
        },
        "after": { "line": 27, "time": "2026-03-14T09:17:39.617" }
      }
    ]
  },
  "notes": []
}"#;

#[test]
fn the_json_of_datetime_log_has_the_values_and_the_fields_in_their_order() {
    // The file is named in the answer as the caller wrote it, so only that value differs.
    let expected = DATETIME_JSON.replace(
        r#""file": "testdata/datetime.log""#,
        r#""file": "../testdata/datetime.log""#,
    );
    assert_ne!(expected, DATETIME_JSON);

    let answer = stats(&log("datetime.log"), &all());
    let json = serde_json::to_string_pretty(&answer).unwrap();

    // The parsed values, and the order of the keys as they stand in the text.
    let parsed = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
    assert_eq!(parsed(&json), parsed(&expected), "{json}");
    assert_eq!(json_keys(&json), json_keys(&expected), "{json}");
    assert_eq!(
        json_keys(&json),
        [
            "file",
            "time_format",
            "interval",
            "first_line",
            "last_line",
            "records",
            "gaps",
            "out_of_order",
            "min_seconds",
            "max_seconds",
            "mean_seconds",
            "percentiles",
            "p50",
            "p90",
            "p95",
            "p99",
            "percentile_error",
            "outliers",
            "q1_seconds",
            "q3_seconds",
            "fence_seconds",
            "total",
            "returned",
            "truncated",
            "gaps",
            "seconds",
            "before",
            "line",
            "time",
            "text",
            "after",
            "line",
            "time",
            "notes"
        ]
    );
    // The numbers are written with their digits and no more.
    for number in [
        "\"mean_seconds\": 4.172286,",
        "\"p50\": 1.876,",
        "\"percentile_error\": 0.01,",
        "\"q1_seconds\": 0.1213,",
        "\"fence_seconds\": 9.961472,",
    ] {
        assert!(json.contains(number), "{number}: {json}");
    }
    assert_eq!(PERCENTILE_ERROR, 0.01);

    // The numbers of the hand calculation: the sum of the 49 gaps, and the gaps at the
    // places 13, 25 and 37.
    let naive = naive_of("datetime.log");
    let inside = naive_range(&naive, None, None);
    let mut sorted: Vec<i64> = naive_gaps(&inside).iter().map(|gap| gap.0).collect();
    sorted.sort_unstable();
    assert_eq!(sorted.iter().sum::<i64>(), 204_442_000);
    assert_eq!(
        (sorted[12], sorted[24], sorted[36]),
        (121_000, 1_873_000, 4_012_000)
    );
    assert_eq!(naive_percentile(&sorted, 50), (1_873_000, 1_876_000));
    assert_eq!(naive_percentile(&sorted, 25), (121_000, 121_300));
    assert_eq!(naive_percentile(&sorted, 75), (4_012_000, 4_014_000));
    assert_stats(&answer, &inside, DEFAULT_GAPS, false, "datetime.log");
}

// ----------------------------------------------------------------- the sample logs

#[test]
fn every_log_with_a_family_has_the_numbers_of_the_second_calculation() {
    let mut checked = 0;
    for (name, facts) in logs_with_a_family() {
        let naive = naive_of(&name);
        let inside = naive_range(&naive, None, None);
        let zoned = facts.text("first_time_iso").ends_with('Z');
        // Syslog files are asked with the year of their facts.
        let options = GapStatsOptions {
            index: options_of(&facts),
            ..all()
        };

        for store in [Store::new(), close_checkpoints()] {
            let answer = ask(&store, &log(&name), &options);
            assert_stats(&answer, &inside, DEFAULT_GAPS, zoned, &name);
            assert_eq!(answer.gaps, facts.number("records") - 1, "{name}");
            assert_eq!(
                answer.out_of_order,
                facts
                    .get("out_of_order")
                    .map_or(0, |_| facts.number("out_of_order")),
                "{name}"
            );
            assert_eq!(
                answer.interval.last_line,
                Some(facts.number("lines")),
                "{name}"
            );

            // The notes are those of `find_gaps`.
            let gaps_options = GapsOptions {
                index: options.index,
                ..GapsOptions::default()
            };
            let gaps = find_gaps(&store, &log(&name), &gaps_options).unwrap();
            assert_eq!(answer.notes, gaps.notes, "{name}");
            assert_eq!(answer.interval, gaps.interval, "{name}");
            assert_eq!(answer.time_format, gaps.time_format, "{name}");
            // And the longest gap of all is the maximum.
            assert_eq!(answer.max_seconds, Some(gaps.gaps[0].seconds), "{name}");

            // With room for 100 and for one outlier, the numbers are the same.
            let hundred = ask(&store, &log(&name), &limit(options.clone(), MAX_GAPS));
            assert_stats(&hundred, &inside, MAX_GAPS, zoned, &name);
            let one = ask(&store, &log(&name), &limit(options.clone(), 1));
            assert_stats(&one, &inside, 1, zoned, &name);
            assert_eq!(one.percentiles, answer.percentiles, "{name}");
        }
        checked += 1;
    }
    assert!(checked >= 20, "{checked} logs");
}

#[test]
fn the_gaps_of_syslog_log_are_whole_seconds_in_few_buckets() {
    let facts = Facts::of("syslog.log");
    let options = GapStatsOptions {
        index: options_of(&facts),
        ..all()
    };
    let naive = naive_of("syslog.log");
    let inside = naive_range(&naive, None, None);
    let mut sorted: Vec<i64> = naive_gaps(&inside).iter().map(|gap| gap.0).collect();
    sorted.sort_unstable();
    assert!(sorted.iter().all(|micros| micros % 1_000_000 == 0));
    // The 43 gaps have few lengths, so many of them share a bucket.
    let mut lengths = sorted.clone();
    lengths.dedup();
    assert_eq!(sorted.len(), 43);
    assert!(lengths.len() <= 12, "{lengths:?}");

    for store in [Store::new(), close_checkpoints()] {
        let answer = ask(&store, &log("syslog.log"), &options);
        assert_stats(&answer, &inside, DEFAULT_GAPS, false, "syslog.log");
        assert_eq!(
            (micros(answer.min_seconds), micros(answer.max_seconds)),
            (0, seconds(facts.number("gap_seconds")))
        );
        // q1 is the gap at place 11 and q3 the one at place 33. A gap of whole seconds is
        // reported as the middle of its bucket, in four digits.
        let [q1, p50, q3, ..] = percentiles(&answer);
        assert_eq!(
            (q1, p50, q3),
            (
                naive_percentile(&sorted, 25).1,
                naive_percentile(&sorted, 50).1,
                naive_percentile(&sorted, 75).1
            )
        );
        assert_eq!((sorted[10], sorted[21], sorted[32]), SYSLOG_QUARTILES);
        assert_eq!((q1, p50, q3), SYSLOG_REPORTED);
        let outliers = answer.outliers.as_ref().unwrap();
        assert_eq!(
            (outliers.fence_seconds.micros(), outliers.total),
            SYSLOG_FENCE
        );
        assert_eq!(
            answer.notes,
            ["The timestamps have no year. The last record was given the year 2026, as asked."]
        );
    }
}

/// The gaps of `syslog.log` at the places 11, 22 and 33.
const SYSLOG_QUARTILES: (i64, i64, i64) = (2_000_000, 4_000_000, 7_000_000);
/// What an answer reports for them: the middles 2,007,040, 4,014,080 and 6,979,584 of their
/// buckets, in four digits.
const SYSLOG_REPORTED: (i64, i64, i64) = (2_007_000, 4_014_000, 6_980_000);
/// The fence of `syslog.log`, and the number of gaps at or over it. The formula gives
/// 6,980,000 + 1.5 × 4,973,000 = 14,439,500, and this is the edge of its bucket.
const SYSLOG_FENCE: (i64, u64) = (14_548_992, 1);

#[test]
fn late_burst_log_has_six_records_out_of_order_and_a_minimum_of_zero() {
    let facts = Facts::of("late-burst.log");
    let naive = naive_of("late-burst.log");
    let inside = naive_range(&naive, None, None);

    for store in [Store::new(), close_checkpoints()] {
        let answer = ask(&store, &log("late-burst.log"), &all());
        assert_eq!(answer.out_of_order, 6);
        assert_eq!(facts.number("out_of_order"), 6);
        assert_eq!(micros(answer.min_seconds), 0);
        assert_eq!(
            micros(answer.max_seconds),
            seconds(facts.number("gap_seconds"))
        );
        // The six gaps of zero are counted: 24 records have 23 gaps.
        assert_eq!((answer.gaps, answer.interval.records), (23, 24));
        assert_eq!(answer.notes, late_note(6));
        assert_stats(&answer, &inside, DEFAULT_GAPS, true, "late-burst.log");
        // No gap is the one that a measure from the record before would make.
        assert_eq!(facts.text("false_gap_seconds"), "29.250");
        assert!(micros(answer.max_seconds) < 29_250_000);
    }
}

// --------------------------------------------------------------- the generated log

/// The planted gaps of a generated log in the order of an answer: the longest first. Each
/// is its microseconds, the line of the record before it and the line of the record after
/// it.
fn planted(gaps: &[(u64, u64, u64)]) -> Vec<(i64, u64, u64)> {
    let mut planted: Vec<(i64, u64, u64)> = gaps
        .iter()
        .map(|&(after_line, next_line, length)| (seconds(length), after_line, next_line))
        .collect();
    planted.sort_by_key(|&(micros, _, _)| std::cmp::Reverse(micros));
    planted
}

#[test]
fn a_generated_log_has_the_numbers_of_the_second_calculation() {
    for seed in [5, 1_907] {
        let (data, facts) = generated(4 * 1024 * 1024, seed);
        let path = written(&format!("generated-{seed}.log"), &data);
        let planted_gaps: Vec<(u64, u64, u64)> = facts
            .gaps
            .iter()
            .map(|gap| (gap.after_line, gap.next_line, gap.seconds))
            .collect();
        let expected = planted(&planted_gaps);
        assert_eq!(expected.len(), 5, "seed {seed}");

        let store = Store::new();
        let answer = ask(&store, &path, &all());
        let format = store
            .index(&path, &IndexOptions::default(), || false)
            .unwrap()
            .detection
            .format
            .unwrap();
        let naive = naive_records(&data, format, None);
        assert_eq!(naive.len() as u64, facts.records);
        let inside = naive_range(&naive, None, None);
        assert_stats(
            &answer,
            &inside,
            DEFAULT_GAPS,
            false,
            &format!("seed {seed}"),
        );

        // Its five outliers are the planted gaps.
        assert_eq!(outlier_lines(&answer), expected, "seed {seed}");
        let outliers = answer.outliers.as_ref().unwrap();
        assert_eq!(
            (outliers.total, outliers.returned, outliers.truncated),
            (5, 5, false),
            "seed {seed}"
        );
        assert_eq!(answer.gaps, facts.records - 1, "seed {seed}");
        assert_eq!(answer.out_of_order, 0, "seed {seed}");
        assert_eq!(answer.notes, [] as [&str; 0], "seed {seed}");
        // Every other gap is 1 to 40 milliseconds, each as likely as the other.
        assert_eq!(
            (micros(answer.min_seconds), micros(answer.max_seconds)),
            (1_000, seconds(120)),
            "seed {seed}"
        );
        let [q1, p50, q3, p90, p95, p99] = percentiles(&answer);
        assert!((9_000..=12_000).contains(&q1), "seed {seed}: {q1}");
        assert!((19_000..=22_000).contains(&p50), "seed {seed}: {p50}");
        assert!((29_000..=32_000).contains(&q3), "seed {seed}: {q3}");
        assert!((35_000..=37_500).contains(&p90), "seed {seed}: {p90}");
        assert!((37_000..=39_500).contains(&p95), "seed {seed}: {p95}");
        assert!((39_000..=40_500).contains(&p99), "seed {seed}: {p99}");

        // A `limit` of 1 gives one outlier, and the number still counts all five.
        let one = ask(&store, &path, &limit(all(), 1));
        assert_eq!(outlier_lines(&one), expected[..1], "seed {seed}");
        let outliers = one.outliers.as_ref().unwrap();
        assert_eq!(
            (outliers.total, outliers.returned, outliers.truncated),
            (5, 1, true),
            "seed {seed}"
        );
        assert_stats(&one, &inside, 1, false, &format!("seed {seed}, one"));
        assert_eq!(one.percentiles, answer.percentiles, "seed {seed}");
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn ten_intervals_of_a_generated_log_have_the_numbers_of_the_second_calculation() {
    let (data, facts) = generated(4 * 1024 * 1024, 23);
    let path = written("generated-intervals.log", &data);
    let store = Store::new();
    let format = store
        .index(&path, &IndexOptions::default(), || false)
        .unwrap()
        .detection
        .format
        .unwrap();
    let naive = naive_records(&data, format, None);
    assert_eq!(naive.len() as u64, facts.records);

    // Each end is a record, named by its place in the file in parts of 1,000. The planted
    // gaps are near 100, 300, 500, 700 and 900.
    let mut seen = Vec::new();
    for (from, to) in [
        (Some(0), Some(50)),
        (Some(50), Some(450)),
        (Some(250), Some(350)),
        (Some(299), Some(301)),
        (Some(320), Some(480)),
        (Some(1), Some(999)),
        (None, Some(600)),
        (Some(600), None),
        (Some(890), Some(910)),
        (Some(998), None),
    ] {
        let record = |part: usize| naive[naive.len() * part / 1_000].time;
        let (from, to) = (from.map(record), to.map(record));
        let text = |time: Option<Time>| time.map(|time| time.to_iso(false));
        let options = between(text(from).as_deref(), text(to).as_deref());
        let answer = ask(&store, &path, &options);
        let inside = naive_range(&naive, from, to);
        let what = format!("{:?} to {:?}", options.from, options.to);
        assert_stats(&answer, &inside, DEFAULT_GAPS, false, &what);

        // The outliers of an interval are the planted gaps between two of its records.
        let planted_inside = naive_gaps(&inside)
            .iter()
            .filter(|gap| gap.0 >= seconds(1))
            .count() as u64;
        assert_eq!(
            answer.outliers.as_ref().unwrap().total,
            planted_inside,
            "{what}"
        );
        assert!(inside.len() > 50, "{what}");
        seen.push(planted_inside);
    }
    // Some intervals hold no planted gap, one holds all five, and the others some.
    assert_eq!(seen, [0, 2, 1, 1, 0, 5, 3, 2, 1, 0]);
    fs::remove_file(path).unwrap();
}

// ----------------------------------------------------------- the files of the tests

#[test]
fn when_all_gaps_are_equal_every_number_is_that_gap_and_nothing_is_an_outlier() {
    // A record every second.
    let path = written("every-second.log", &log_with_gaps(&[seconds(1); 90]));
    for options in [all(), limit(all(), 100)] {
        let answer = stats(&path, &options);
        assert_eq!((answer.gaps, answer.out_of_order), (90, 0));
        assert_eq!(
            (
                micros(answer.min_seconds),
                micros(answer.max_seconds),
                micros(answer.mean_seconds)
            ),
            (seconds(1), seconds(1), seconds(1))
        );
        assert_eq!(percentiles(&answer), [seconds(1); 6]);
        // q1 equals q3, so the fence is the edge of the bucket of q3.
        let outliers = answer.outliers.as_ref().unwrap();
        assert_eq!(outliers.fence_seconds.micros(), 1_007_616);
        assert_eq!(
            (outliers.total, outliers.returned, outliers.truncated),
            (0, 0, false)
        );
        assert_eq!(outliers.gaps, []);
        assert_eq!(answer.notes, [] as [&str; 0]);
    }
    let json = serde_json::to_string_pretty(&stats(&path, &all())).unwrap();
    for number in [
        "\"min_seconds\": 1.0,",
        "\"max_seconds\": 1.0,",
        "\"mean_seconds\": 1.0,",
        "\"p50\": 1.0,",
        "\"p99\": 1.0\n",
        "\"q1_seconds\": 1.0,",
        "\"fence_seconds\": 1.007616,",
        "\"gaps\": []",
    ] {
        assert!(json.contains(number), "{number}: {json}");
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn a_percentile_is_the_middle_of_its_bucket_in_four_digits() {
    // One gap of 1 second, ten of 1,234,567 microseconds and one of 2 seconds.
    let mut gaps = vec![seconds(1)];
    gaps.extend([1_234_567; 10]);
    gaps.push(seconds(2));
    let path = written("rounding.log", &log_with_gaps(&gaps));
    let answer = stats(&path, &all());

    // The median is the gap at place 6. The middle of its bucket is 1,236,992.
    assert_eq!(naive_bucket(1_234_567), (1_228_800, 16_384));
    let [q1, p50, q3, p90, p95, p99] = percentiles(&answer);
    assert_eq!(p50, 1_237_000);
    assert_eq!((q1, q3, p90), (1_237_000, 1_237_000, 1_237_000));
    // The gap at place 12 is the 2 seconds. The middle of their bucket is 2,007,040, which
    // is 2,007,000 in four digits, and the maximum is exact.
    assert_eq!((p95, p99), (seconds(2), seconds(2)));
    assert_eq!(
        (micros(answer.min_seconds), micros(answer.max_seconds)),
        (seconds(1), seconds(2))
    );
    // (1,000,000 + 12,345,670 + 2,000,000) / 12 is 1,278,805.83.
    assert_eq!(micros(answer.mean_seconds), 1_278_806);

    let json = serde_json::to_string_pretty(&answer).unwrap();
    assert!(json.contains("\"p50\": 1.237,"), "{json}");
    assert!(json.contains("\"min_seconds\": 1.0,"), "{json}");
    assert!(json.contains("\"max_seconds\": 2.0,"), "{json}");
    fs::remove_file(path).unwrap();
}

#[test]
fn a_percentile_stays_inside_the_minimum_and_the_maximum() {
    // The middle of the bucket is 1,236,992, and 1,237,000 in four digits: over every gap.
    let path = written("inside.log", &log_with_gaps(&[1_234_567; 40]));
    let answer = stats(&path, &all());
    assert_eq!(percentiles(&answer), [1_234_567; 6]);
    assert_eq!(
        (
            micros(answer.min_seconds),
            micros(answer.max_seconds),
            micros(answer.mean_seconds)
        ),
        (1_234_567, 1_234_567, 1_234_567)
    );
    let json = serde_json::to_string_pretty(&answer).unwrap();
    for percentile in ["p50", "p90", "p95"] {
        let number = format!("\"{percentile}\": 1.234567,");
        assert!(json.contains(&number), "{json}");
    }
    assert!(json.contains("\"p99\": 1.234567\n"), "{json}");
    assert_eq!(answer.outliers.as_ref().unwrap().total, 0);
    fs::remove_file(path).unwrap();
}

#[test]
fn the_mean_rounds_half_up_to_a_whole_microsecond() {
    // Two gaps of 1 and 2 microseconds: the mean is one and a half.
    let path = written("two-gaps.log", &log_with_gaps(&[1, 2]));
    let answer = stats(&path, &all());
    assert_eq!(answer.gaps, 2);
    assert_eq!(micros(answer.mean_seconds), 2);
    assert_eq!(
        (micros(answer.min_seconds), micros(answer.max_seconds)),
        (1, 2)
    );
    let json: serde_json::Value = serde_json::to_value(&answer).unwrap();
    assert_eq!(json["mean_seconds"].as_f64(), Some(0.000002));
    assert_eq!(json["min_seconds"].as_f64(), Some(0.000001));
    fs::remove_file(path).unwrap();

    // A mean of a quarter over goes down, and three quarters over goes up.
    for (gaps, mean) in [
        ([1, 1, 1, 2], 1),
        ([1, 2, 2, 2], 2),
        ([2, 2, 3, 3], 3),
        ([0, 0, 0, 1], 0),
    ] {
        let path = written("four-gaps.log", &log_with_gaps(&gaps));
        assert_eq!(micros(stats(&path, &all()).mean_seconds), mean, "{gaps:?}");
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn a_gap_under_the_fence_in_the_bucket_of_the_fence_is_no_outlier() {
    // The gaps at the places of q1 and q3 are 1 second and 3 seconds, which are reported as
    // 1.004 and 2.998. So the formula puts the fence at 2,998,000 + 1.5 × 1,994,000 =
    // 5,989,000. Its bucket goes from 5.963776 to 6.029312 seconds, and that edge is the
    // fence that is used.
    let mut gaps = vec![seconds(1); 4];
    gaps.extend([seconds(3); 5]);
    gaps.extend([5_980_000, 6_010_000, seconds(7)]);
    assert_eq!(naive_bucket(5_989_000), (5_963_776, 65_536));
    let data = log_with_gaps(&gaps);
    let path = written("fence.log", &data);

    let answer = stats(&path, &all());
    let [q1, _, q3, ..] = percentiles(&answer);
    assert_eq!((q1, q3), (1_004_000, 2_998_000));
    // The number of outliers is the number of gaps at or over the fence that is named.
    let outliers = answer.outliers.as_ref().unwrap();
    let fence = outliers.fence_seconds.micros();
    let over = gaps.iter().filter(|&&gap| gap >= fence).count() as u64;
    assert_eq!(outliers.total, over, "the outliers at or over {fence}");
    assert_eq!(fence, 6_029_312);
    // The gap of 5.98 seconds is in the bucket of the fence and under the fence of the
    // formula. The gap of 6.01 is over that one and under the fence that is used. Only
    // the 7 seconds are an outlier.
    assert_eq!((outliers.total, outliers.returned), (1, 1));
    assert_eq!(outlier_lines(&answer), [(seconds(7), 12, 13)]);

    let format = Store::new()
        .index(&path, &IndexOptions::default(), || false)
        .unwrap()
        .detection
        .format
        .unwrap();
    let naive = naive_records(&data, format, None);
    let inside = naive_range(&naive, None, None);
    assert_stats(&answer, &inside, DEFAULT_GAPS, true, "fence.log");
    fs::remove_file(path).unwrap();
}

#[test]
fn two_records_have_one_gap_and_every_percentile_is_that_gap() {
    let path = written("two-records.log", &log_with_gaps(&[2_500_000]));
    let answer = stats(&path, &all());
    assert_eq!((answer.gaps, answer.interval.records), (1, 2));
    assert_eq!(percentiles(&answer), [2_500_000; 6]);
    assert_eq!(
        (
            micros(answer.min_seconds),
            micros(answer.max_seconds),
            micros(answer.mean_seconds)
        ),
        (2_500_000, 2_500_000, 2_500_000)
    );
    let outliers = answer.outliers.as_ref().unwrap();
    assert_eq!((outliers.total, outliers.gaps.len()), (0, 0));
    assert_eq!(answer.notes, [] as [&str; 0]);
    fs::remove_file(path).unwrap();

    // And two records of an interval of a larger file.
    let answer = stats(
        &log("datetime.log"),
        &between(Some("09:16:09.617"), Some("09:17:39.618")),
    );
    assert_eq!((answer.gaps, answer.interval.records), (1, 2));
    assert_eq!(percentiles(&answer), [seconds(90); 6]);
    assert_eq!(micros(answer.mean_seconds), seconds(90));
    // The one gap is not over the fence, so it is no outlier.
    assert_eq!(answer.outliers.as_ref().unwrap().total, 0);
}

#[test]
fn one_record_and_none_have_a_count_of_zero_and_a_note_says_why() {
    let path = log("datetime.log");
    let one = "The interval holds one record, so it has no gap.";
    let none = "The interval holds no record. The file covers 2026-03-14T09:15:01.207 to \
                2026-03-14T09:18:25.649.";

    for (from, to, records, note) in [
        // The record before the 90 seconds, alone, and the last record of the file.
        (Some("09:16:09.617"), Some("09:17:39.617"), 1, one),
        (Some("09:18:25.649"), None, 1, one),
        // Inside the 90 seconds, and after the last record.
        (Some("09:16:20"), Some("09:17:30"), 0, none),
        (Some("09:18:25.650"), None, 0, none),
    ] {
        for options in [between(from, to), limit(between(from, to), 100)] {
            let answer = stats(&path, &options);
            assert_eq!((answer.gaps, answer.out_of_order), (0, 0));
            assert_eq!(answer.interval.records, records, "{from:?} to {to:?}");
            assert_eq!(answer.notes, [note], "{from:?} to {to:?}");
            assert_eq!(
                (answer.min_seconds, answer.max_seconds, answer.mean_seconds),
                (None, None, None)
            );
            assert_eq!((answer.percentiles, &answer.outliers), (None, &None));

            // The other values are not in the JSON.
            let json = serde_json::to_string_pretty(&answer).unwrap();
            let mut keys = vec!["file", "time_format", "interval", "from"];
            keys.extend(to.map(|_| "to"));
            if records == 1 {
                keys.extend(["first_line", "last_line"]);
            }
            keys.extend([
                "records",
                "gaps",
                "out_of_order",
                "percentile_error",
                "notes",
            ]);
            assert_eq!(json_keys(&json), keys, "{json}");
            assert!(json.contains("\"gaps\": 0,"), "{json}");
            assert!(json.contains("\"percentile_error\": 0.01,"), "{json}");
        }
    }

    // A file of one record. One line of three is too few for detection, so the caller
    // names the format.
    let path = written(
        "one-record.log",
        b"started by hand\n2026-03-14 09:15:01,000 INFO The only record\n  with a line under it\n",
    );
    let options = GapStatsOptions {
        index: IndexOptions {
            time_format: Some("datetime@start".parse().unwrap()),
            year: None,
        },
        ..all()
    };
    let answer = stats(&path, &options);
    assert_eq!((answer.gaps, answer.interval.records), (0, 1));
    assert_eq!(answer.outliers, None);
    assert_eq!(answer.notes, [one]);
    fs::remove_file(path).unwrap();
}

// -------------------------------------------------------------------- the errors

#[test]
fn a_limit_outside_1_to_100_is_an_error() {
    let path = log("datetime.log");
    assert_eq!(
        refused(&path, &limit(all(), 101)),
        "limit is 101. Pass a number from 1 to 100"
    );
    assert_eq!(
        refused(&path, &limit(all(), 0)),
        "limit is 0. Pass a number from 1 to 100"
    );
    // The limits themselves are taken, and 10 is the number when none is given.
    assert_eq!((DEFAULT_GAPS, MAX_GAPS), (10, 100));
    for most in [1, 100] {
        let answer = stats(&path, &limit(all(), most));
        assert_eq!(answer.outliers.unwrap().returned, 1);
    }
    // `limit` is checked before the file is opened.
    let nowhere = Path::new("no-such.log");
    let error = gap_stats(&Store::new(), nowhere, &limit(all(), 101));
    assert!(matches!(error, Err(Error::OutOfRange { .. })), "{error:?}");
    let error = gap_stats(&Store::new(), nowhere, &all());
    assert!(matches!(error, Err(Error::NotFound(_))), "{error:?}");

    // The ends of the interval are read as for every question about time.
    assert_eq!(
        refused(&path, &between(Some("09:17"), Some("09:16"))),
        "to is 2026-03-14T09:16:00, and from is 2026-03-14T09:17:00. Pass a to that is later \
         than from, or leave one of them out"
    );
}

#[test]
fn a_file_without_timestamps_says_why_it_cannot_answer() {
    let without = "../testdata/no-timestamps.txt has no timestamps that liepa-log found, so it \
                   has no times to ask for. Pass a time format, or read the file by lines";
    let path = log("no-timestamps.txt");
    assert_eq!(refused(&path, &all()), without);
    assert_eq!(refused(&path, &between(Some("09:16"), None)), without);
    assert_eq!(refused(&path, &limit(all(), 3)), without);
}

// ---------------------------------------------------------------------- the speed

/// Asks for the statistics of all of `target/bench/gen-1gb.log` five times, with its index
/// in the store, and prints the seconds of each run and the JSON of the last. Each run asks
/// `find_gaps` first, so that the two stand beside each other.
#[test]
#[ignore = "reads the 1 GB file of the benchmark"]
fn speed_of_gap_stats_on_the_1_gb_file() {
    let path = PathBuf::from(format!(
        "{}/../target/bench/gen-1gb.log",
        env!("CARGO_MANIFEST_DIR")
    ));
    let (Ok(_), Ok(facts)) = (
        fs::metadata(&path),
        fs::read_to_string(format!("{}.facts.json", path.display())),
    ) else {
        println!("skipped: {} or its facts file is not there", path.display());
        return;
    };
    let facts: serde_json::Value = serde_json::from_str(&facts).unwrap();
    let number = |value: &serde_json::Value| value.as_u64().unwrap();
    let planted_gaps: Vec<(u64, u64, u64)> = facts["gaps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|gap| {
            (
                number(&gap["after_line"]),
                number(&gap["next_line"]),
                number(&gap["seconds"]),
            )
        })
        .collect();
    let expected = planted(&planted_gaps);
    assert_eq!(expected.len(), 5);
    let records = number(&facts["records"]);

    // The index is in the store before anything is measured.
    let store = Store::new();
    let start = Instant::now();
    let index = store
        .index(&path, &IndexOptions::default(), || false)
        .unwrap();
    println!("the index: {:.4} s", start.elapsed().as_secs_f64());
    assert_eq!(index.totals.records, records);

    // The first seconds of work after a pause are slower: two seconds of plain reads.
    let warm = Instant::now();
    let mut buf = vec![0u8; LINE_BUFFER_BYTES];
    while warm.elapsed().as_secs_f64() < 2.0 {
        let mut file = File::open(&path).unwrap();
        while file.read(&mut buf).unwrap() > 0 {}
    }

    let (mut gaps_times, mut stats_times) = (Vec::new(), Vec::new());
    for run in 1..=5 {
        let start = Instant::now();
        let gaps = find_gaps(&store, &path, &GapsOptions::default()).unwrap();
        let gaps_elapsed = start.elapsed().as_secs_f64();
        assert_eq!(gaps.total, records - 1);

        let start = Instant::now();
        let answer = gap_stats(&store, &path, &all()).unwrap();
        let elapsed = start.elapsed().as_secs_f64();
        println!("run {run}: find_gaps {gaps_elapsed:.4} s, gap_stats {elapsed:.4} s");
        gaps_times.push(gaps_elapsed);
        stats_times.push(elapsed);

        // Every gap that is not planted is 1 to 40 milliseconds, each as likely as the
        // other. So the median is near 0.0205 seconds, p99 is near 0.04, and the five
        // outliers are the planted gaps.
        assert_eq!((answer.gaps, answer.out_of_order), (records - 1, 0));
        assert_eq!(outlier_lines(&answer), expected);
        assert_eq!(answer.outliers.as_ref().unwrap().total, 5);
        assert_eq!(
            (micros(answer.min_seconds), micros(answer.max_seconds)),
            (1_000, seconds(120))
        );
        let [_, p50, _, _, _, p99] = percentiles(&answer);
        assert!((20_000..=21_200).contains(&p50), "{p50}");
        assert!((39_500..=40_500).contains(&p99), "{p99}");
        assert_eq!(answer.max_seconds, Some(gaps.gaps[0].seconds));
        if run == 5 {
            println!("{}", serde_json::to_string_pretty(&answer).unwrap());
        }
    }
    gaps_times.sort_by(f64::total_cmp);
    stats_times.sort_by(f64::total_cmp);
    println!(
        "find_gaps: minimum {:.4} s, median {:.4} s",
        gaps_times[0], gaps_times[2]
    );
    println!(
        "gap_stats: minimum {:.4} s, median {:.4} s",
        stats_times[0], stats_times[2]
    );
    println!(
        "the histogram: {} buckets, {} bytes",
        BUCKETS,
        Histogram::BYTES
    );
}
