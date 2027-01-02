//! `timeline`: the records of an interval, and those of each level, counted in buckets of
//! time. The buckets are checked against a loop over all records, with the clock and the
//! division written again here.

mod common;

use std::fs::{self, File};
use std::io::{Read, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::Instant;

use common::{
    Facts, NaiveRecord, generated, json_keys, late_in, logs, logs_with_a_family, naive_of,
    naive_range, naive_records, options_of,
};
use liepa_log_core::{
    BucketSource, BucketWidth, CHOSEN_BUCKETS, Collector, Error, IndexOptions, Interval,
    LINE_BUFFER_BYTES, Level, MAX_BUCKETS, Record, Store, Time, TimelineBucket, TimelineOptions,
    TimelineResult, TimelineTotals, find_level, find_timestamp, locate_interval, parse_time,
    timeline, walk,
};

// ------------------------------------------------------------------ the helpers

/// The seventeen widths and their seconds, written again.
const WIDTHS: [(&str, i64); 17] = [
    ("1s", 1),
    ("5s", 5),
    ("15s", 15),
    ("30s", 30),
    ("1m", 60),
    ("5m", 5 * 60),
    ("15m", 15 * 60),
    ("30m", 30 * 60),
    ("1h", 3_600),
    ("3h", 3 * 3_600),
    ("6h", 6 * 3_600),
    ("12h", 12 * 3_600),
    ("1d", 86_400),
    ("7d", 7 * 86_400),
    ("28d", 28 * 86_400),
    ("364d", 364 * 86_400),
    ("3640d", 3_640 * 86_400),
];

/// A file of `testdata/`. The tests run in the folder of the crate, one folder below it,
/// and the path is written with `/` so that an answer is the same text on every system.
fn log(name: &str) -> PathBuf {
    PathBuf::from(format!("../testdata/{name}"))
}

/// Writes a file that a test made and returns its path. Every test names its own files.
fn written(name: &str, data: &[u8]) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("timeline");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    fs::write(&path, data).unwrap();
    path
}

/// The whole file, with nothing else.
fn all() -> TimelineOptions {
    TimelineOptions::default()
}

/// The options for an interval, with nothing else.
fn between(from: Option<&str>, to: Option<&str>) -> TimelineOptions {
    TimelineOptions {
        from: from.map(str::to_owned),
        to: to.map(str::to_owned),
        ..TimelineOptions::default()
    }
}

/// The same options with a named width.
fn bucket(options: TimelineOptions, width: &str) -> TimelineOptions {
    TimelineOptions {
        bucket: Some(width.parse().unwrap()),
        ..options
    }
}

/// The same options with a time format.
fn format(options: TimelineOptions, time_format: &str) -> TimelineOptions {
    TimelineOptions {
        index: IndexOptions {
            time_format: Some(time_format.parse().unwrap()),
            year: None,
        },
        ..options
    }
}

/// The options for a log of `testdata/`: a syslog file is asked with the year of its facts.
fn for_log(facts: &Facts) -> TimelineOptions {
    TimelineOptions {
        index: options_of(facts),
        ..all()
    }
}

fn ask(path: &Path, options: &TimelineOptions) -> TimelineResult {
    timeline(&Store::new(), path, options)
        .unwrap_or_else(|error| panic!("{}: {options:?}: {error}", path.display()))
}

/// The message of what is refused.
fn refused(path: &Path, options: &TimelineOptions) -> String {
    match timeline(&Store::new(), path, options) {
        Ok(answer) => panic!(
            "{options:?} was answered with {} buckets",
            answer.buckets.len()
        ),
        Err(error) => error.to_string(),
    }
}

/// The five counts of a bucket: records, errors, warnings, info and debug.
fn counts(bucket: &TimelineBucket) -> [u64; 5] {
    [
        bucket.records,
        bucket.errors,
        bucket.warnings,
        bucket.info,
        bucket.debug,
    ]
}

/// The buckets of an answer, each as its time and its five counts.
fn buckets(answer: &TimelineResult) -> Vec<(String, [u64; 5])> {
    answer
        .buckets
        .iter()
        .map(|bucket| (bucket.time.clone(), counts(bucket)))
        .collect()
}

/// The six counts of the totals: the five of a bucket, and the records without a level.
fn totals(answer: &TimelineResult) -> [u64; 6] {
    let TimelineTotals {
        records,
        errors,
        warnings,
        info,
        debug,
        without_level,
    } = answer.totals;
    [records, errors, warnings, info, debug, without_level]
}

/// What the buckets of an answer add up to, in each of the five counts.
fn sums(answer: &TimelineResult) -> [u64; 5] {
    let mut sums = [0; 5];
    for bucket in &answer.buckets {
        for (sum, count) in sums.iter_mut().zip(counts(bucket)) {
            *sum += count;
        }
    }
    sums
}

/// The five level keys of the facts of a log, in the order of the totals after `records`.
fn level_keys(facts: &Facts) -> [u64; 5] {
    [
        "level_errors",
        "level_warnings",
        "level_info",
        "level_debug",
        "level_none",
    ]
    .map(|key| facts.number(key))
}

/// The answer must be whole in itself: the buckets add up to the totals, the levels and the
/// records without one add up to the records, the records are those of the interval, and
/// the first and the last bucket are not empty.
fn assert_adds_up(answer: &TimelineResult, what: &str) {
    let [records, errors, warnings, info, debug, without_level] = totals(answer);
    assert_eq!(
        sums(answer),
        [records, errors, warnings, info, debug],
        "{what}"
    );
    assert_eq!(
        errors + warnings + info + debug + without_level,
        records,
        "{what}"
    );
    assert_eq!(records, answer.interval.records, "{what}");
    assert!(answer.buckets.len() <= MAX_BUCKETS, "{what}");
    if let (Some(first), Some(last)) = (answer.buckets.first(), answer.buckets.last()) {
        assert!(first.records > 0 && last.records > 0, "{what}");
    } else {
        assert_eq!(records, 0, "{what}");
    }
    for bucket in &answer.buckets {
        let [records, errors, warnings, info, debug] = counts(bucket);
        assert!(errors + warnings + info + debug <= records, "{what}");
    }
    let seconds = WIDTHS.iter().find(|(name, _)| *name == answer.bucket);
    assert_eq!(
        seconds.map(|(_, seconds)| *seconds as u64),
        Some(answer.bucket_seconds),
        "{what}"
    );
}

/// The clock and the level of a record, for the naive calculation.
type Counted = (Time, Option<Level>);

/// The naive timeline: a loop over all records. The bucket of a record is its clock in
/// whole microseconds, divided by the width with the rest dropped. Every bucket from the
/// first to the last is there, each as the time where it starts and its five counts.
fn naive_timeline(records: &[Counted], width_seconds: i64, zoned: bool) -> Vec<(String, [u64; 5])> {
    let width = width_seconds * 1_000_000;
    let number = |clock: Time| clock.micros().div_euclid(width);
    let (Some(&(first, _)), Some(&(last, _))) = (records.first(), records.last()) else {
        return Vec::new();
    };
    // Where the first bucket starts: the first clock, less what is over a whole width.
    let start = first.plus_micros(-first.micros().rem_euclid(width));
    let mut buckets: Vec<(String, [u64; 5])> = (0..=number(last) - number(first))
        .map(|place| (start.plus_micros(place * width).to_iso(zoned), [0; 5]))
        .collect();
    for &(clock, level) in records {
        let counts = &mut buckets[(number(clock) - number(first)) as usize].1;
        counts[0] += 1;
        match level {
            Some(Level::Error) => counts[1] += 1,
            Some(Level::Warning) => counts[2] += 1,
            Some(Level::Info) => counts[3] += 1,
            Some(Level::Debug) => counts[4] += 1,
            None => {}
        }
    }
    buckets
}

/// The clock and the level of naive records. The level is asked of the function of the
/// core, with the place of the timestamp that the format finds in the line.
fn counted(records: &[&NaiveRecord], index: &liepa_log_core::Index) -> Vec<Counted> {
    let format = index.detection.format.expect("a log with a family");
    records
        .iter()
        .map(|record| {
            let (at, timestamp) = find_timestamp(format, &record.bytes).expect("a record");
            (record.clock, find_level(&record.bytes, at, timestamp.len))
        })
        .collect()
}

/// The narrowest width that gives at most 60 buckets from one clock to another, by the
/// division written again.
fn naive_chosen(first: Time, last: Time) -> &'static str {
    WIDTHS
        .iter()
        .find(|(_, seconds)| {
            let width = seconds * 1_000_000;
            last.micros().div_euclid(width) - first.micros().div_euclid(width) < 60
        })
        .map(|(name, _)| *name)
        .expect("the widest width holds every file")
}

/// The note on so many records out of order, or no note for none.
fn late_note(late: usize) -> Vec<String> {
    match late {
        0 => Vec::new(),
        1 => vec![
            "1 record of the interval is earlier than a record before it. It counts at the \
             time of the latest record before it."
                .to_owned(),
        ],
        late => vec![format!(
            "{late} records of the interval are earlier than a record before them. Each \
             counts at the time of the latest record before it."
        )],
    }
}

const NO_LEVEL_NOTE: &str = "No level was found in the records. The timeline counts records only.";

/// A log of the `datetime` family with a record at each of these seconds after
/// 2026-03-14 00:00:00, each with the level `INFO`.
fn log_at_seconds(seconds: impl IntoIterator<Item = i64>) -> Vec<u8> {
    let mut data = Vec::new();
    for (number, second) in (1..).zip(seconds) {
        writeln!(
            data,
            "2026-03-14 {:02}:{:02}:{:02} INFO record {number}",
            second / 3_600,
            second / 60 % 60,
            second % 60
        )
        .unwrap();
    }
    data
}

/// A log of the `datetime` family with one record at noon of each of so many days, from
/// 2026-03-14 on.
fn log_of_days(days: u32) -> Vec<u8> {
    // The days that are left of March, then April to June.
    let months = [(3, 31), (4, 30), (5, 31), (6, 30)];
    let mut data = Vec::new();
    for number in 0..days {
        let mut day = 14 + number;
        let mut month = 0;
        while day > months[month].1 {
            day -= months[month].1;
            month += 1;
        }
        writeln!(
            data,
            "2026-{:02}-{day:02} 12:00:00 INFO record {}",
            months[month].0,
            number + 1
        )
        .unwrap();
    }
    data
}

// ------------------------------------------------------------ the JSON of an answer

/// The start of the result for `testdata/datetime.log`, as the prompt of this step has it.
const DATETIME_JSON: &str = r#"{
  "file": "testdata/datetime.log",
  "time_format": "datetime@start",
  "interval": {
    "first_line": 1,
    "last_line": 50,
    "records": 50
  },
  "bucket": "5s",
  "bucket_seconds": 5,
  "bucket_source": "chosen",
  "totals": {
    "records": 50,
    "errors": 4,
    "warnings": 7,
    "info": 39,
    "debug": 0,
    "without_level": 0
  },
  "buckets": [
    { "time": "2026-03-14T09:15:00", "records": 4, "errors": 0, "warnings": 0, "info": 4, "debug": 0 },
    { "time": "2026-03-14T09:15:05", "records": 5, "errors": 0, "warnings": 0, "info": 5, "debug": 0 },
    { "time": "2026-03-14T09:15:10", "records": 2, "errors": 0, "warnings": 1, "info": 1, "debug": 0 }
  ],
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

    let answer = ask(&log("datetime.log"), &all());
    assert_eq!(answer.buckets.len(), 42);
    assert_adds_up(&answer, "datetime.log");

    // The example has the first three buckets.
    let mut start = answer.clone();
    start.buckets.truncate(3);
    let json = serde_json::to_string_pretty(&start).unwrap();
    let parsed = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
    assert_eq!(parsed(&json), parsed(&expected), "{json}");
    assert_eq!(json_keys(&json), json_keys(&expected), "{json}");
    let of_a_bucket = ["time", "records", "errors", "warnings", "info", "debug"];
    let mut keys = vec![
        "file",
        "time_format",
        "interval",
        "first_line",
        "last_line",
        "records",
        "bucket",
        "bucket_seconds",
        "bucket_source",
        "totals",
        "records",
        "errors",
        "warnings",
        "info",
        "debug",
        "without_level",
        "buckets",
    ];
    for _ in 0..3 {
        keys.extend(of_a_bucket);
    }
    keys.push("notes");
    assert_eq!(json_keys(&json), keys);
    // A timeline is whole: it has none of the three fields of a list that can be cut.
    let whole = serde_json::to_string_pretty(&answer).unwrap();
    for key in ["total", "returned", "truncated"] {
        assert!(!json_keys(&whole).iter().any(|k| k == key), "{key}");
    }

    // The buckets follow each other by five seconds, from 09:15:00 to 09:18:25.
    let times: Vec<&str> = answer.buckets.iter().map(|b| b.time.as_str()).collect();
    assert_eq!(times[0], "2026-03-14T09:15:00");
    assert_eq!(times[12], "2026-03-14T09:16:00");
    assert_eq!(times[41], "2026-03-14T09:18:25");
    // The gap of 90 seconds: the buckets from 09:16:10 to 09:17:30 have no record, and
    // the one before them and the one after them have.
    assert_eq!(
        (times[14], times[30]),
        ("2026-03-14T09:16:10", "2026-03-14T09:17:30")
    );
    for bucket in &answer.buckets[14..=30] {
        assert_eq!(counts(bucket), [0; 5], "{}", bucket.time);
    }
    assert_eq!(counts(&answer.buckets[13]), [2, 0, 2, 0, 0]);
    assert_eq!(counts(&answer.buckets[31]), [2, 0, 0, 2, 0]);
    assert_eq!(counts(&answer.buckets[41]), [2, 0, 0, 2, 0]);
}

// ---------------------------------------------------------------- the sample logs

#[test]
fn the_totals_of_every_log_with_level_keys_are_those_of_its_facts() {
    let mut with_keys = Vec::new();
    for (name, facts) in logs() {
        if facts.get("level_errors").is_none() {
            continue;
        }
        let answer = ask(&log(&name), &for_log(&facts));
        let [records, levels @ ..] = totals(&answer);
        assert_eq!(levels, level_keys(&facts), "{name}");
        assert_eq!(records, facts.number("records"), "{name}");
        assert_eq!(answer.interval.records, records, "{name}");
        assert_eq!(answer.bucket_source, BucketSource::Chosen, "{name}");
        assert!(answer.buckets.len() <= CHOSEN_BUCKETS, "{name}");
        assert_adds_up(&answer, &name);
        with_keys.push(name);
    }
    assert_eq!(
        with_keys,
        [
            "access.log",
            "datetime.log",
            "epoch.log",
            "iso8601.log",
            "late-burst.log",
            "levels.log",
            "syslog.log",
            "two-days.log"
        ]
    );
}

#[test]
fn access_log_has_no_level_and_a_note_says_so() {
    let answer = ask(&log("access.log"), &all());
    assert_eq!(totals(&answer), [52, 0, 0, 0, 0, 52]);
    assert_eq!(answer.notes, [NO_LEVEL_NOTE]);
    assert_eq!(answer.time_format, "access@bracket");
    // The buckets count records only.
    assert_eq!(sums(&answer), [52, 0, 0, 0, 0]);
    // Its times have a zone, so its buckets start at multiples of the width in UTC.
    assert_eq!(answer.buckets[0].time, "2026-03-14T07:15:00Z");

    // A log with levels has no such note, and neither has a log with one level in its
    // last record.
    assert_eq!(ask(&log("datetime.log"), &all()).notes, [] as [&str; 0]);
    let mut data = log_at_seconds(0..40);
    data.extend_from_slice(b"2026-03-14 00:00:41 warn A level at last\n");
    let path = written("one-level.log", &data);
    let answer = ask(&path, &all());
    assert_eq!(totals(&answer), [41, 0, 1, 40, 0, 0]);
    assert_eq!(answer.notes, [] as [&str; 0]);
    fs::remove_file(path).unwrap();
}

#[test]
fn every_log_with_a_family_adds_up_and_has_the_buckets_of_the_naive_calculation() {
    let mut asked = 0;
    for (name, facts) in logs_with_a_family() {
        let path = log(&name);
        let options = for_log(&facts);
        let store = Store::new();
        let index = store.index(&path, &options.index, || false).unwrap();
        let zoned = index.zoned();
        let naive = naive_of(&name);
        let inside = naive_range(&naive, None, None);
        let records = counted(&inside, &index);
        let (first, last) = (records[0].0, records[records.len() - 1].0);

        // The width that nobody named.
        let answer =
            timeline(&store, &path, &options).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_adds_up(&answer, &name);
        assert_eq!(answer.bucket, naive_chosen(first, last), "{name}");
        assert_eq!(answer.bucket_source, BucketSource::Chosen, "{name}");
        assert_eq!(answer.interval.records, naive.len() as u64, "{name}");
        let late = late_in(&inside);
        for note in late_note(late) {
            assert!(answer.notes.contains(&note), "{name}: {:?}", answer.notes);
        }
        assert_eq!(
            answer
                .notes
                .iter()
                .any(|note| note.contains("earlier than")),
            late > 0,
            "{name}"
        );
        let seconds = answer.bucket_seconds as i64;
        assert_eq!(
            buckets(&answer),
            naive_timeline(&records, seconds, zoned),
            "{name}"
        );
        let chosen = answer;

        // Every width from one second to one hour.
        for (width, seconds) in &WIDTHS[..9] {
            let what = format!("{name} with {width}");
            let expected = naive_timeline(&records, *seconds, zoned);
            let named = bucket(options.clone(), width);
            if expected.len() > MAX_BUCKETS {
                let error = timeline(&store, &path, &named).unwrap_err().to_string();
                let start = format!("a bucket of {width} gives {} buckets", expected.len());
                assert!(error.starts_with(&start), "{what}: {error}");
                continue;
            }
            let answer =
                timeline(&store, &path, &named).unwrap_or_else(|error| panic!("{what}: {error}"));
            assert_adds_up(&answer, &what);
            assert_eq!(buckets(&answer), expected, "{what}");
            assert_eq!(answer.bucket, *width, "{what}");
            assert_eq!(answer.bucket_source, BucketSource::Given, "{what}");
            assert_eq!(totals(&answer), totals(&chosen), "{what}");
            assert_eq!(answer.notes, chosen.notes, "{what}");
            assert_eq!(answer.interval, chosen.interval, "{what}");
            asked += 1;
        }
    }
    // Every sample log is short enough for buckets of one second.
    assert!(asked >= 9 * 20, "{asked}");
}

#[test]
fn two_days_log_has_two_buckets_of_one_day_on_the_days_of_its_facts() {
    let facts = Facts::of("two-days.log");
    let answer = ask(&log("two-days.log"), &bucket(all(), "1d"));
    let midnight = |key: &str| format!("{}T00:00:00", facts.text(key));
    // The lines up to midnight, and the lines after it.
    let before = facts.number("midnight_after_line");
    let after = facts.number("records") - before;
    assert_eq!((before, after), (6, 10));
    assert_eq!(
        buckets(&answer),
        [
            (midnight("first_day"), [6, 0, 1, 5, 0]),
            (midnight("last_day"), [10, 2, 2, 6, 0]),
        ]
    );
    assert_eq!(
        (answer.bucket.as_str(), answer.bucket_seconds),
        ("1d", 86_400)
    );
    assert_eq!(answer.bucket_source, BucketSource::Given);
    assert_eq!(totals(&answer)[1..], level_keys(&facts));
    assert_eq!(answer.notes, [] as [&str; 0]);

    // The width that nobody named is narrower: 23:58:04 to 00:03:10 are 21 buckets of 15
    // seconds.
    let chosen = ask(&log("two-days.log"), &all());
    assert_eq!((chosen.bucket.as_str(), chosen.buckets.len()), ("15s", 21));
    assert_eq!(chosen.buckets[0].time, "2026-03-14T23:58:00");
    assert_eq!(chosen.buckets[20].time, "2026-03-15T00:03:00");
    // The 45 seconds across midnight: two buckets without a record.
    assert_eq!(chosen.buckets[7].time, "2026-03-14T23:59:45");
    assert_eq!(counts(&chosen.buckets[7]), [0; 5]);
    assert_eq!(counts(&chosen.buckets[8]), [0; 5]);
    assert_eq!(counts(&chosen.buckets[9]), [1, 0, 0, 1, 0]);
}

#[test]
fn the_burst_of_late_burst_log_counts_in_the_bucket_of_the_record_above_it() {
    let facts = Facts::of("late-burst.log");
    let burst = facts.numbers("out_of_order_lines");
    assert_eq!(burst, [14, 15, 16, 17, 18, 19]);
    let note = "6 records of the interval are earlier than a record before them. Each counts \
                at the time of the latest record before it.";

    // Line 13 is at 09:15:44.750, and the six lines of the burst are at 09:15:13.900 to
    // 09:15:16.500. They count at the clock: in the second of line 13.
    for options in [all(), bucket(all(), "1s")] {
        let answer = ask(&log("late-burst.log"), &options);
        assert_eq!(answer.bucket, "1s");
        assert_eq!(answer.notes, [note]);
        assert_eq!(totals(&answer)[1..], level_keys(&facts));
        assert_adds_up(&answer, "late-burst.log");
        let at = |time: &str| {
            let time = format!("2026-03-14T09:15:{time}Z");
            let bucket = answer.buckets.iter().find(|bucket| bucket.time == time);
            counts(bucket.unwrap_or_else(|| panic!("no bucket at {time}")))
        };
        // Line 13 and the burst: one warning, one error and five of info.
        assert_eq!(at("44"), [7, 1, 1, 5, 0]);
        // Where the burst has its own times, only line 7 of worker-a is: at 09:15:15.770.
        assert_eq!(at("13"), [0; 5]);
        assert_eq!(at("14"), [0; 5]);
        assert_eq!(at("15"), [1, 0, 0, 1, 0]);
        assert_eq!(at("16"), [0; 5]);
        // The record after the burst is one second later than line 13.
        assert_eq!(at("45"), [1, 0, 1, 0, 0]);
        assert_eq!(answer.buckets.len(), 52);
    }

    // The three late records of `out-of-order.log`.
    let answer = ask(&log("out-of-order.log"), &all());
    assert_eq!(
        answer.notes,
        [
            "3 records of the interval are earlier than a record before them. Each counts at \
          the time of the latest record before it."
        ]
    );
    // One late record, in a file made here.
    let path = written("one-late.log", &log_at_seconds([0, 1, 2, 3, 9, 4, 10, 11]));
    let answer = ask(&path, &bucket(all(), "5s"));
    assert_eq!(
        answer.notes,
        [
            "1 record of the interval is earlier than a record before it. It counts at the \
          time of the latest record before it."
        ]
    );
    // Second 4 counts with second 9.
    assert_eq!(
        buckets(&answer),
        [
            ("2026-03-14T00:00:00".to_owned(), [4, 0, 0, 4, 0]),
            ("2026-03-14T00:00:05".to_owned(), [2, 0, 0, 2, 0]),
            ("2026-03-14T00:00:10".to_owned(), [2, 0, 0, 2, 0]),
        ]
    );
    fs::remove_file(path).unwrap();
}

// ------------------------------------------------------------------- the widths

/// A file made in a test, with the width that is chosen for it: the name of the file, its
/// bytes, the width, how many buckets, and where the first and the last bucket start.
type ChosenCase = (
    &'static str,
    Vec<u8>,
    &'static str,
    usize,
    &'static str,
    &'static str,
);

#[test]
fn the_width_that_nobody_named_is_the_narrowest_with_at_most_60_buckets() {
    assert_eq!((CHOSEN_BUCKETS, MAX_BUCKETS), (60, 1_000));
    let quarter_past_nine = 9 * 3_600 + 15 * 60;
    let nine = 9 * 3_600;

    let cases: [ChosenCase; 5] = [
        // 09:15:00 to 09:15:59.
        (
            "sixty-seconds.log",
            log_at_seconds(quarter_past_nine..quarter_past_nine + 60),
            "1s",
            60,
            "2026-03-14T09:15:00",
            "2026-03-14T09:15:59",
        ),
        // One more second.
        (
            "sixty-one-seconds.log",
            log_at_seconds(quarter_past_nine..=quarter_past_nine + 60),
            "5s",
            13,
            "2026-03-14T09:15:00",
            "2026-03-14T09:16:00",
        ),
        // 09:00:00 to 12:59:59, a record every seven seconds and one at the end.
        (
            "four-hours.log",
            log_at_seconds((nine..13 * 3_600 - 1).step_by(7).chain([13 * 3_600 - 1])),
            "5m",
            48,
            "2026-03-14T09:00:00",
            "2026-03-14T12:55:00",
        ),
        // Sixty days, from 14 March to 12 May.
        (
            "sixty-days.log",
            log_of_days(60),
            "1d",
            60,
            "2026-03-14T00:00:00",
            "2026-05-12T00:00:00",
        ),
        // Sixty-one. 14 March 2026 is day 20,526 after 1970, which is 2 days after a
        // multiple of 7, and 13 May is 6 days after one: nine buckets, from 12 March on.
        (
            "sixty-one-days.log",
            log_of_days(61),
            "7d",
            9,
            "2026-03-12T00:00:00",
            "2026-05-07T00:00:00",
        ),
    ];
    for (name, data, width, count, first, last) in cases {
        let path = written(name, &data);
        let answer = ask(&path, &all());
        assert_eq!(answer.bucket, width, "{name}");
        assert_eq!(answer.bucket_source, BucketSource::Chosen, "{name}");
        assert_eq!(answer.buckets.len(), count, "{name}");
        assert_eq!(answer.buckets[0].time, first, "{name}");
        assert_eq!(answer.buckets[count - 1].time, last, "{name}");
        assert_adds_up(&answer, name);
        let records = data.iter().filter(|&&byte| byte == b'\n').count() as u64;
        assert_eq!(totals(&answer), [records, 0, 0, records, 0, 0], "{name}");
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn a_bucket_starts_at_a_whole_multiple_of_its_width() {
    // One microsecond before the hour, and the hour.
    let path = written(
        "the-hour.log",
        b"2026-03-14T09:59:59.999999Z INFO Before the hour\n\
          2026-03-14T10:00:00Z WARN On the hour\n",
    );
    let options = format(bucket(all(), "1h"), "iso8601@start");
    let answer = ask(&path, &options);
    assert_eq!(
        buckets(&answer),
        [
            ("2026-03-14T09:00:00Z".to_owned(), [1, 0, 0, 1, 0]),
            ("2026-03-14T10:00:00Z".to_owned(), [1, 0, 1, 0, 0]),
        ]
    );
    // And every narrower width has them in two buckets too, the first and the last.
    for (width, _) in &WIDTHS[..8] {
        let options = format(bucket(all(), width), "iso8601@start");
        let answer = ask(&path, &options);
        let last = answer.buckets.last().unwrap();
        assert_eq!(last.time, "2026-03-14T10:00:00Z", "{width}");
        assert_eq!((answer.buckets[0].records, last.records), (1, 1), "{width}");
        assert_eq!(answer.buckets.len(), 2, "{width}");
    }
    fs::remove_file(path).unwrap();

    // Buckets of one day start at midnight. In a file whose times have a zone, that is
    // midnight in UTC, and the times end with `Z`.
    let answer = ask(&log("iso-offset.log"), &bucket(all(), "1d"));
    assert_eq!(
        buckets(&answer),
        [("2026-03-14T00:00:00Z".to_owned(), [12, 1, 1, 10, 0])]
    );
    let answer = ask(&log("iso-offset.log"), &bucket(all(), "1h"));
    // 11:15 as written, with `+02:00`, is 09:15 in UTC.
    assert_eq!(answer.buckets[0].time, "2026-03-14T09:00:00Z");

    // Half past one at night, two hours east of UTC, is still the day before.
    let path = written(
        "east.log",
        b"2026-03-15T01:30:00+02:00 INFO Still 14 March in UTC\n\
          2026-03-15T02:30:00+02:00 INFO 15 March in UTC too\n",
    );
    let answer = ask(&path, &format(bucket(all(), "1d"), "iso8601@start"));
    assert_eq!(
        buckets(&answer),
        [
            ("2026-03-14T00:00:00Z".to_owned(), [1, 0, 0, 1, 0]),
            ("2026-03-15T00:00:00Z".to_owned(), [1, 0, 0, 1, 0]),
        ]
    );
    fs::remove_file(path).unwrap();

    // A file whose times have no zone has its buckets as written.
    let answer = ask(&log("datetime.log"), &bucket(all(), "1d"));
    assert_eq!(
        buckets(&answer),
        [("2026-03-14T00:00:00".to_owned(), [50, 4, 7, 39, 0])]
    );
}

#[test]
fn a_named_width_is_used_and_the_answer_says_that_it_was_given() {
    let path = log("datetime.log");
    let answer = ask(&path, &bucket(all(), "1m"));
    assert_eq!((answer.bucket.as_str(), answer.bucket_seconds), ("1m", 60));
    assert_eq!(answer.bucket_source, BucketSource::Given);
    let times: Vec<&str> = answer.buckets.iter().map(|b| b.time.as_str()).collect();
    assert_eq!(
        times,
        [
            "2026-03-14T09:15:00",
            "2026-03-14T09:16:00",
            "2026-03-14T09:17:00",
            "2026-03-14T09:18:00"
        ]
    );
    assert_eq!(sums(&answer), [50, 4, 7, 39, 0]);
    let json = serde_json::to_string_pretty(&answer).unwrap();
    assert!(json.contains("\"bucket_source\": \"given\""), "{json}");

    let answer = ask(&path, &bucket(all(), "1h"));
    assert_eq!(
        buckets(&answer),
        [("2026-03-14T09:00:00".to_owned(), [50, 4, 7, 39, 0])]
    );

    // Each of the seventeen is taken, with its seconds. The file is 205 seconds long.
    let chosen = ask(&path, &all());
    for (width, seconds) in WIDTHS {
        let answer = ask(&path, &bucket(all(), width));
        assert_eq!(answer.bucket, width);
        assert_eq!(answer.bucket_seconds, seconds as u64, "{width}");
        assert_eq!(answer.bucket_source, BucketSource::Given, "{width}");
        assert_eq!(totals(&answer), totals(&chosen), "{width}");
        assert_adds_up(&answer, width);
        // The width that was chosen, named: the same buckets.
        if width == chosen.bucket {
            assert_eq!(answer.buckets, chosen.buckets);
        }
    }
    // A bucket of ten years of 364 days starts on a multiple of it: 1 January 1970 and
    // five times 3,640 days.
    let answer = ask(&path, &bucket(all(), "3640d"));
    assert_eq!(answer.buckets.len(), 1);
    assert_eq!(answer.buckets[0].time, "2019-10-31T00:00:00");
}

#[test]
fn a_width_that_gives_more_than_1000_buckets_is_an_error_that_names_the_one_that_fits() {
    // A record every minute from 09:00 to 10:00.
    let nine = 9 * 3_600;
    let path = written(
        "one-hour.log",
        &log_at_seconds((nine..=10 * 3_600).step_by(60)),
    );
    assert_eq!(
        refused(&path, &bucket(all(), "1s")),
        "a bucket of 1s gives 3601 buckets, and a timeline holds 1000 at most. Pass a bucket \
         of 5s or wider, or a shorter interval"
    );
    let error = timeline(&Store::new(), &path, &bucket(all(), "1s"));
    assert!(
        matches!(error, Err(Error::TooManyBuckets { .. })),
        "{error:?}"
    );
    // The width that the error names fits: 721 buckets.
    let answer = ask(&path, &bucket(all(), "5s"));
    assert_eq!(answer.buckets.len(), 721);
    assert_eq!(totals(&answer), [61, 0, 0, 61, 0, 0]);
    // A shorter interval fits too: 09:00:00 to 09:16:00 has 961 buckets of one second.
    let answer = ask(&path, &bucket(between(None, Some("09:16:01")), "1s"));
    assert_eq!(answer.buckets.len(), 961);
    assert_eq!(answer.interval.records, 17);
    // And 09:00:00 to 09:17:00 has 1,021.
    assert_eq!(
        refused(&path, &bucket(between(None, Some("09:17:01")), "1s")),
        "a bucket of 1s gives 1021 buckets, and a timeline holds 1000 at most. Pass a bucket \
         of 5s or wider, or a shorter interval"
    );
    fs::remove_file(path).unwrap();

    // Exactly 1,000 buckets are answered, and 1,001 are not.
    let path = written("thousand.log", &log_at_seconds([0, 1, 2, 3, 500, 999]));
    assert_eq!(ask(&path, &bucket(all(), "1s")).buckets.len(), 1_000);
    fs::remove_file(path).unwrap();
    let path = written(
        "thousand-one.log",
        &log_at_seconds([0, 1, 2, 3, 500, 1_000]),
    );
    assert_eq!(
        refused(&path, &bucket(all(), "1s")),
        "a bucket of 1s gives 1001 buckets, and a timeline holds 1000 at most. Pass a bucket \
         of 5s or wider, or a shorter interval"
    );
    fs::remove_file(path).unwrap();

    // Sixty-one days in buckets of one minute: the narrowest width that fits is far wider.
    let path = written("many-days.log", &log_of_days(61));
    assert_eq!(
        refused(&path, &bucket(all(), "1m")),
        "a bucket of 1m gives 86401 buckets, and a timeline holds 1000 at most. Pass a \
         bucket of 3h or wider, or a shorter interval"
    );
    assert_eq!(ask(&path, &bucket(all(), "3h")).buckets.len(), 481);
    fs::remove_file(path).unwrap();
}

#[test]
fn a_text_that_is_no_width_is_an_error_that_lists_the_seventeen() {
    let list = "The widths are 1s, 5s, 15s, 30s, 1m, 5m, 15m, 30m, 1h, 3h, 6h, 12h, 1d, 7d, 28d, \
                364d and 3640d";
    for text in [
        "2m", "1 h", "60s", "0s", "", "1S", "1h ", " 1h", "5", "m", "1w", "01s",
    ] {
        let error = text.parse::<BucketWidth>().unwrap_err();
        assert!(matches!(error, Error::NotABucketWidth(_)), "{error:?}");
        assert_eq!(
            error.to_string(),
            format!("{text:?} is not a bucket width. {list}")
        );
    }
    assert_eq!(
        "2m".parse::<BucketWidth>().unwrap_err().to_string(),
        "\"2m\" is not a bucket width. The widths are 1s, 5s, 15s, 30s, 1m, 5m, 15m, 30m, 1h, \
         3h, 6h, 12h, 1d, 7d, 28d, 364d and 3640d"
    );
    // The seventeen are read and written back.
    for (name, seconds) in WIDTHS {
        let width: BucketWidth = name.parse().unwrap();
        assert_eq!(width.to_string(), name);
        assert_eq!(width.seconds(), seconds);
    }
    assert_eq!(BucketWidth::ALL.len(), WIDTHS.len());
}

// --------------------------------------------------------------- a generated log

/// The start of a bucket in microseconds, read back from its text.
fn micros_of(time: &str, path: &Path, index: &liepa_log_core::Index) -> i64 {
    parse_time(time, path, index).unwrap().time.micros()
}

#[test]
fn moving_to_a_wider_width_loses_nothing() {
    let (data, facts) = generated(4 << 20, 7);
    let path = written("generated-4mb.log", &data);
    let store = Store::new();
    let index = store
        .index(&path, &IndexOptions::default(), || false)
        .unwrap();
    let format = index.detection.format.unwrap();
    let naive = naive_records(&data, format, None);
    assert_eq!(naive.len() as u64, facts.records);

    // The whole file starts at midnight, a multiple of every width up to a day. The
    // second interval starts seven seconds later, a multiple of one second only.
    for from in [None, Some("00:00:07")] {
        let what = format!("from {from:?}");
        let options = between(from, None);
        let from_time = from.map(|from| parse_time(from, &path, &index).unwrap().time);
        let inside = naive_range(&naive, from_time, None);
        let records = counted(&inside, &index);

        // Buckets of one second are too many, so the collector has to move while it
        // counts.
        let error = timeline(&store, &path, &bucket(options.clone(), "1s")).unwrap_err();
        assert!(
            matches!(error, Error::TooManyBuckets { .. }),
            "{what}: {error}"
        );
        let chosen = timeline(&store, &path, &options).unwrap();
        assert_adds_up(&chosen, &what);
        assert!(chosen.buckets.len() <= CHOSEN_BUCKETS, "{what}");
        assert_eq!(chosen.interval.records, inside.len() as u64, "{what}");

        let mut fitting: Vec<TimelineResult> = Vec::new();
        for (width, seconds) in WIDTHS {
            let expected = naive_timeline(&records, seconds, false);
            let named = timeline(&store, &path, &bucket(options.clone(), width));
            if expected.len() > MAX_BUCKETS {
                assert!(
                    fitting.is_empty(),
                    "{what}: {width} fits and a wider one not"
                );
                assert!(named.is_err(), "{what}: {width}");
                continue;
            }
            let named = named.unwrap_or_else(|error| panic!("{what}: {width}: {error}"));
            assert_adds_up(&named, &what);
            assert_eq!(buckets(&named), expected, "{what}: {width}");
            // Each timeline adds up to the same totals.
            assert_eq!(totals(&named), totals(&chosen), "{what}: {width}");
            // The timeline that moved there from one second has the same buckets as the
            // one that started there.
            if named.bucket == chosen.bucket {
                assert_eq!(named.buckets, chosen.buckets, "{what}: {width}");
            }
            // The buckets of a wider one are the sums of the buckets of the narrower one.
            if let Some(narrower) = fitting.last() {
                let wide = seconds * 1_000_000;
                let first = micros_of(&named.buckets[0].time, &path, &index);
                assert_eq!(first.rem_euclid(wide), 0, "{what}: {width}");
                let mut summed = vec![[0u64; 5]; named.buckets.len()];
                for narrow in &narrower.buckets {
                    let start = micros_of(&narrow.time, &path, &index);
                    let place = ((start - first).div_euclid(wide)) as usize;
                    for (sum, count) in summed[place].iter_mut().zip(counts(narrow)) {
                        *sum += count;
                    }
                }
                let wider: Vec<[u64; 5]> = named.buckets.iter().map(counts).collect();
                assert_eq!(wider, summed, "{what}: {} into {width}", narrower.bucket);
            }
            fitting.push(named);
        }
        // Five seconds fit, so sixteen widths were compared, and the chosen one is among
        // them.
        assert_eq!(fitting.len(), 16, "{what}");
        assert_eq!(fitting[0].bucket, "5s", "{what}");
        assert!(fitting.iter().any(|named| named.bucket == chosen.bucket));
        assert_eq!(fitting[15].buckets.len(), 1, "{what}");
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn the_levels_of_a_generated_log_are_those_of_its_facts() {
    let (data, facts) = generated(4 << 20, 11);
    let path = written("generated-levels.log", &data);
    let answer = ask(&path, &all());
    assert_eq!(
        totals(&answer),
        [
            facts.records,
            facts.levels.error,
            facts.levels.warn,
            facts.levels.info,
            facts.levels.debug,
            0
        ]
    );
    assert_adds_up(&answer, "a generated log");
    assert_eq!(answer.interval.last_line, Some(facts.lines));
    assert_eq!(answer.notes, [] as [&str; 0]);
    // Each level is there, so the test compares four numbers that differ.
    assert!(totals(&answer)[1..5].iter().all(|&count| count > 0));
    fs::remove_file(path).unwrap();
}

// ------------------------------------------------------------------ an interval

#[test]
fn the_timeline_of_an_interval_starts_with_the_bucket_of_its_first_record() {
    let path = log("datetime.log");
    // The first record at or after 09:17 is line 27, at 09:17:39.617.
    let answer = ask(&path, &between(Some("09:17"), None));
    assert_eq!(answer.interval.from.as_deref(), Some("2026-03-14T09:17:00"));
    assert_eq!(answer.interval.to, None);
    assert_eq!(
        (answer.interval.first_line, answer.interval.last_line),
        (Some(27), Some(50))
    );
    assert_eq!(answer.interval.records, 24);
    assert_eq!(answer.totals.records, answer.interval.records);
    assert_adds_up(&answer, "from 09:17");
    // 09:17:39 to 09:18:25 are 47 buckets of one second.
    assert_eq!((answer.bucket.as_str(), answer.buckets.len()), ("1s", 47));
    assert_eq!(answer.buckets[0].time, "2026-03-14T09:17:39");
    assert_eq!(counts(&answer.buckets[0]), [2, 0, 0, 2, 0]);
    assert_eq!(answer.buckets[46].time, "2026-03-14T09:18:25");
    assert_eq!(totals(&answer), [24, 2, 2, 20, 0, 0]);

    // With an end: `to` is outside.
    let answer = ask(&path, &bucket(between(Some("09:17"), Some("09:18")), "5s"));
    assert_eq!(answer.interval.to.as_deref(), Some("2026-03-14T09:18:00"));
    assert_eq!(answer.interval.records, 11);
    assert_eq!(answer.totals.records, 11);
    assert_eq!(answer.buckets[0].time, "2026-03-14T09:17:35");
    assert_eq!(answer.buckets.last().unwrap().time, "2026-03-14T09:17:55");
    assert_adds_up(&answer, "09:17 to 09:18");

    // Against the naive calculation, for an interval of every log with a family: from
    // the clock of its fifth record to the clock of its fifth record from the end.
    for (name, facts) in logs_with_a_family() {
        let path = log(&name);
        let options = for_log(&facts);
        let store = Store::new();
        let index = store.index(&path, &options.index, || false).unwrap();
        let naive = naive_of(&name);
        let (from, to) = (naive[4].clock, naive[naive.len() - 5].clock);
        if to <= from {
            continue;
        }
        let zoned = index.zoned();
        let inside = naive_range(&naive, Some(from), Some(to));
        let records = counted(&inside, &index);
        let options = TimelineOptions {
            from: Some(from.to_iso(zoned)),
            to: Some(to.to_iso(zoned)),
            ..options
        };
        let answer =
            timeline(&store, &path, &options).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_adds_up(&answer, &name);
        assert_eq!(answer.interval.records, inside.len() as u64, "{name}");
        assert_eq!(
            buckets(&answer),
            naive_timeline(&records, answer.bucket_seconds as i64, zoned),
            "{name}"
        );
    }
}

#[test]
fn an_interval_with_no_record_has_no_bucket_and_a_note_says_why() {
    let path = log("datetime.log");
    let none = "The interval holds no record. The file covers 2026-03-14T09:15:01.207 to \
                2026-03-14T09:18:25.649.";
    for (from, to) in [
        // Inside the 90 seconds, and after the last record.
        (Some("09:16:20"), Some("09:17:30")),
        (Some("09:18:25.650"), None),
    ] {
        // Its bucket is the width that was given, or one second.
        for (options, width, seconds, source) in [
            (between(from, to), "1s", 1, BucketSource::Chosen),
            (
                bucket(between(from, to), "5m"),
                "5m",
                300,
                BucketSource::Given,
            ),
            (
                bucket(between(from, to), "1s"),
                "1s",
                1,
                BucketSource::Given,
            ),
        ] {
            let answer = ask(&path, &options);
            assert_eq!(answer.buckets, []);
            assert_eq!(totals(&answer), [0; 6]);
            assert_eq!(answer.interval.records, 0);
            assert_eq!(
                (answer.interval.first_line, answer.interval.last_line),
                (None, None)
            );
            // The note of an interval with no record, and no note on levels.
            assert_eq!(answer.notes, [none], "{from:?} to {to:?}");
            assert_eq!(
                (
                    answer.bucket.as_str(),
                    answer.bucket_seconds,
                    answer.bucket_source
                ),
                (width, seconds, source)
            );
            assert_adds_up(&answer, "no record");

            let json = serde_json::to_string_pretty(&answer).unwrap();
            let mut keys = vec!["file", "time_format", "interval", "from"];
            keys.extend(to.map(|_| "to"));
            keys.extend([
                "records",
                "bucket",
                "bucket_seconds",
                "bucket_source",
                "totals",
                "records",
                "errors",
                "warnings",
                "info",
                "debug",
                "without_level",
                "buckets",
                "notes",
            ]);
            assert_eq!(json_keys(&json), keys, "{json}");
            assert!(json.contains("\"buckets\": [],"), "{json}");
        }
    }

    // An interval of one record has one bucket.
    let answer = ask(&path, &between(Some("09:18:25.649"), None));
    assert_eq!(
        buckets(&answer),
        [("2026-03-14T09:18:25".to_owned(), [1, 0, 0, 1, 0])]
    );
    assert_eq!(answer.notes, [] as [&str; 0]);
}

#[test]
fn a_file_without_timestamps_and_a_wrong_interval_say_what_to_do() {
    let without = "../testdata/no-timestamps.txt has no timestamps that liepa-log found, so it \
                   has no times to ask for. Pass a time format, or read the file by lines";
    let path = log("no-timestamps.txt");
    assert_eq!(refused(&path, &all()), without);
    assert_eq!(refused(&path, &between(Some("09:16"), None)), without);
    assert_eq!(refused(&path, &bucket(all(), "1h")), without);

    // The ends of the interval are read as for every question about time.
    let path = log("datetime.log");
    assert_eq!(
        refused(&path, &between(Some("09:17"), Some("09:16"))),
        "to is 2026-03-14T09:16:00, and from is 2026-03-14T09:17:00. Pass a to that is later \
         than from, or leave one of them out"
    );
    assert_eq!(
        refused(&path, &between(Some("noon"), None)),
        "\"noon\" is not a time. Write it as the file does, or as 2026-03-14T11:52:02, \
         2026-03-14 11:52, 2026-03-14 or 11:52"
    );
    let error = timeline(&Store::new(), Path::new("no-such.log"), &all());
    assert!(matches!(error, Err(Error::NotFound(_))), "{error:?}");

    // A time without a zone, asked of a file with an offset, has the note of every
    // question about time before the notes of the timeline.
    let answer = ask(&log("access.log"), &between(Some("09:16"), None));
    assert_eq!(answer.notes.len(), 2, "{:?}", answer.notes);
    assert!(answer.notes[0].starts_with("A time without a zone was read in the zone of the file"));
    assert_eq!(answer.notes[1], NO_LEVEL_NOTE);
}

// ---------------------------------------------------------------------- the speed

/// A collector that only counts: what the walk alone costs.
#[derive(Default)]
struct Counting {
    records: u64,
    micros: i64,
}

impl Collector for Counting {
    #[inline]
    fn record(&mut self, record: Record<'_>) -> ControlFlow<()> {
        self.records += 1;
        self.micros += record.gap().unwrap_or(0);
        ControlFlow::Continue(())
    }
}

/// Two seconds of plain reads: the first seconds of work after a pause are slower.
fn warm_up(path: &Path) {
    let warm = Instant::now();
    let mut buf = vec![0u8; LINE_BUFFER_BYTES];
    while warm.elapsed().as_secs_f64() < 2.0 {
        let mut file = File::open(path).unwrap();
        while file.read(&mut buf).unwrap() > 0 {}
    }
}

/// Asks five times for the walk alone and for the timeline of a whole file whose index is
/// in the store, prints the seconds, and returns the last answer.
fn measured(what: &str, path: &Path) -> TimelineResult {
    let store = Store::new();
    let start = Instant::now();
    let index = store
        .index(path, &IndexOptions::default(), || false)
        .unwrap();
    println!("{what}: the index: {:.4} s", start.elapsed().as_secs_f64());
    warm_up(path);

    let (mut walks, mut timelines) = (Vec::new(), Vec::new());
    let mut last = None;
    for run in 1..=5 {
        let start = Instant::now();
        let index = store
            .index(path, &IndexOptions::default(), || false)
            .unwrap();
        let whole = locate_interval(path, &index, &Interval::default())
            .unwrap()
            .unwrap();
        let mut counting = Counting::default();
        walk(path, &index, &whole, || false, &mut counting).unwrap();
        let walked = start.elapsed().as_secs_f64();
        assert_eq!(counting.records, index.totals.records);

        let start = Instant::now();
        let answer = timeline(&store, path, &all()).unwrap();
        let elapsed = start.elapsed().as_secs_f64();
        println!(
            "{what}: run {run}: the walk {walked:.4} s, timeline {elapsed:.4} s, {} more",
            format_args!("{:.4} s", elapsed - walked)
        );
        walks.push(walked);
        timelines.push(elapsed);
        last = Some(answer);
    }
    walks.sort_by(f64::total_cmp);
    timelines.sort_by(f64::total_cmp);
    println!(
        "{what}: the walk: minimum {:.4} s, median {:.4} s",
        walks[0], walks[2]
    );
    println!(
        "{what}: timeline: minimum {:.4} s, median {:.4} s, {:.4} s more than the walk",
        timelines[0],
        timelines[2],
        timelines[2] - walks[2]
    );
    let answer = last.unwrap();
    println!(
        "{what}: {} buckets of {}, from {} to {}, totals {:?}",
        answer.buckets.len(),
        answer.bucket,
        answer.buckets[0].time,
        answer.buckets[answer.buckets.len() - 1].time,
        answer.totals
    );
    assert_eq!(answer.totals.records, index.totals.records);
    assert_adds_up(&answer, what);
    answer
}

/// Asks for the timeline of all of `target/bench/gen-1gb.log` five times, with its index in
/// the store, and compares the totals with the levels of its facts. Then it does the same
/// for a copy of `target/bench/gen-100mb.log` in which no window holds a level: the slow
/// case.
#[test]
#[ignore = "reads the 1 GB file of the benchmark"]
fn speed_of_timeline_on_the_1_gb_file_and_on_a_file_without_levels() {
    let bench = format!("{}/../target/bench", env!("CARGO_MANIFEST_DIR"));

    let path = PathBuf::from(format!("{bench}/gen-1gb.log"));
    match (
        fs::metadata(&path),
        fs::read_to_string(format!("{}.facts.json", path.display())),
    ) {
        (Ok(_), Ok(facts)) => {
            let facts: serde_json::Value = serde_json::from_str(&facts).unwrap();
            let number = |value: &serde_json::Value| value.as_u64().unwrap();
            let answer = measured("1 GB", &path);
            let levels = &facts["levels"];
            assert_eq!(
                totals(&answer),
                [
                    number(&facts["records"]),
                    number(&levels["ERROR"]),
                    number(&levels["WARN"]),
                    number(&levels["INFO"]),
                    number(&levels["DEBUG"]),
                    0
                ]
            );
            assert_eq!(answer.notes, [] as [&str; 0]);
        }
        _ => println!("skipped: {} or its facts file is not there", path.display()),
    }

    let path = PathBuf::from(format!("{bench}/gen-100mb.log"));
    let Ok(mut data) = fs::read(&path) else {
        println!("skipped: {} is not there", path.display());
        return;
    };
    // The level of a record is the five bytes after its time and a space: `INFO `, `WARN `,
    // `DEBUG` or `ERROR`. A line of a stack trace starts with spaces.
    let mut records = 0u64;
    let mut at = 0;
    while at < data.len() {
        let end = data[at..]
            .iter()
            .position(|&byte| byte == b'\n')
            .map_or(data.len(), |end| at + end);
        if end - at >= 29 && data[at].is_ascii_digit() {
            records += 1;
            for byte in &mut data[at + 24..at + 29] {
                if *byte != b' ' {
                    *byte = b'-';
                }
            }
        }
        at = end + 1;
    }
    let path = written("gen-100mb-without-levels.log", &data);
    drop(data);
    let answer = measured("100 MB without levels", &path);
    assert_eq!(totals(&answer), [records, 0, 0, 0, 0, records]);
    assert_eq!(answer.notes, [NO_LEVEL_NOTE]);
    fs::remove_file(path).unwrap();
}
