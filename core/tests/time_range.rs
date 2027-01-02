//! `read_time_range`: the records of an interval, against a naive reading of the bytes that
//! keeps the clock in a plain variable.

mod common;

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use common::{
    Facts, NaiveRecord, generated, json_keys, json_value, naive_of, naive_records, options_of,
};
use liepa_log_core::{
    DEFAULT_MAX_BYTES, DEFAULT_RECORDS, Error, FindTimeOptions, IndexOptions, MAX_MAX_BYTES,
    MAX_RECORDS, RangeRecord, Store, Time, TimeRangeOptions, TimeRangeResult, find_time,
    read_time_range,
};

// ------------------------------------------------------------------ the helpers

/// A file of `testdata/`. The tests run in the folder of the crate, one folder below it,
/// and the path is written with `/` so that an answer is the same text on every system.
fn log(name: &str) -> PathBuf {
    PathBuf::from(format!("../testdata/{name}"))
}

/// Writes a file that a test made and returns its path. Every test names its own files.
fn written(name: &str, data: &[u8]) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("time_range");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    fs::write(&path, data).unwrap();
    path
}

fn append(path: &Path, data: &[u8]) {
    let mut file = OpenOptions::new().append(true).open(path).unwrap();
    file.write_all(data).unwrap();
}

/// The options for an interval, with nothing else.
fn between(from: Option<&str>, to: Option<&str>) -> TimeRangeOptions {
    TimeRangeOptions {
        from: from.map(str::to_owned),
        to: to.map(str::to_owned),
        ..TimeRangeOptions::default()
    }
}

/// The whole file, with nothing else.
fn all() -> TimeRangeOptions {
    TimeRangeOptions::default()
}

fn limit(options: TimeRangeOptions, limit: u64) -> TimeRangeOptions {
    TimeRangeOptions {
        limit: Some(limit),
        ..options
    }
}

fn max_bytes(options: TimeRangeOptions, max_bytes: u64) -> TimeRangeOptions {
    TimeRangeOptions {
        max_bytes: Some(max_bytes),
        ..options
    }
}

fn start_line(options: TimeRangeOptions, line: u64) -> TimeRangeOptions {
    TimeRangeOptions {
        start_line: Some(line),
        ..options
    }
}

fn contains(options: TimeRangeOptions, text: &str) -> TimeRangeOptions {
    TimeRangeOptions {
        contains: Some(text.to_owned()),
        ..options
    }
}

/// A store with a checkpoint every 4 lines, so that a small file has many.
fn close_checkpoints() -> Store {
    Store::new().checkpoint_every(4)
}

fn ask(store: &Store, path: &Path, options: &TimeRangeOptions) -> TimeRangeResult {
    read_time_range(store, path, options)
        .unwrap_or_else(|error| panic!("{}: {options:?}: {error}", path.display()))
}

/// An answer, from a new store.
fn range(path: &Path, options: &TimeRangeOptions) -> TimeRangeResult {
    ask(&Store::new(), path, options)
}

/// The message of what is refused.
fn refused(path: &Path, options: &TimeRangeOptions) -> String {
    match read_time_range(&Store::new(), path, options) {
        Ok(answer) => panic!("{options:?} was answered with {} records", answer.returned),
        Err(error) => error.to_string(),
    }
}

/// The first lines of the records of an answer.
fn lines(answer: &TimeRangeResult) -> Vec<u64> {
    answer.records.iter().map(|record| record.line).collect()
}

/// The records of an interval by the naive calculation: those whose clock is at or after
/// `from` and before `to`.
fn naive_range(records: &[NaiveRecord], from: Option<Time>, to: Option<Time>) -> Vec<&NaiveRecord> {
    records
        .iter()
        .filter(|record| {
            from.is_none_or(|from| record.clock >= from) && to.is_none_or(|to| record.clock < to)
        })
        .collect()
}

/// A naive record as an answer holds it, for a first line that is short enough not to be
/// cut.
fn answered(record: &NaiveRecord, zoned: bool) -> RangeRecord {
    RangeRecord {
        line: record.line,
        time: record.time.to_iso(zoned),
        text: record.text(),
        cut_bytes: None,
        more_lines: (record.lines_under > 0).then_some(record.lines_under),
    }
}

/// Checks an answer that no limit cut against the naive records of its interval.
fn assert_all(answer: &TimeRangeResult, naive: &[&NaiveRecord], zoned: bool, what: &str) {
    let expected: Vec<RangeRecord> = naive.iter().map(|record| answered(record, zoned)).collect();
    assert_eq!(answer.records, expected, "{what}");
    let count = naive.len() as u64;
    assert_eq!(
        (answer.total, answer.returned, answer.interval.records),
        (count, count, count),
        "{what}"
    );
    assert!(!answer.truncated, "{what}");
    assert_eq!(answer.next_line, None, "{what}");
    assert_eq!(
        answer.interval.first_line,
        naive.first().map(|record| record.line),
        "{what}"
    );
}

/// Asks again with `next_line` as `start_line` until it is absent, and returns every
/// answer.
fn pages(store: &Store, path: &Path, options: &TimeRangeOptions) -> Vec<TimeRangeResult> {
    let mut answers = Vec::new();
    let mut options = options.clone();
    loop {
        let answer = ask(store, path, &options);
        let next = answer.next_line;
        // An answer is truncated exactly when there is a line to go on with.
        assert_eq!(answer.truncated, next.is_some(), "{options:?}");
        assert!(answer.returned > 0 || next.is_none(), "{options:?}");
        answers.push(answer);
        match next {
            Some(next) => options.start_line = Some(next),
            None => return answers,
        }
        assert!(answers.len() < 10_000, "the pages do not end");
    }
}

/// The records of all pages, in their order.
fn records_of(pages: &[TimeRangeResult]) -> Vec<RangeRecord> {
    pages
        .iter()
        .flat_map(|page| page.records.iter().cloned())
        .collect()
}

// ------------------------------------------------------------------------ the JSON

/// The result for `testdata/datetime.log` from `09:16` to `09:17:40` with a `limit` of 2.
/// This text fixes the names and the order of the fields. It keeps each record on one line
/// to stay short.
const DATETIME_JSON: &str = r#"{
  "file": "testdata/datetime.log",
  "time_format": "datetime@start",
  "interval": {
    "from": "2026-03-14T09:16:00",
    "to": "2026-03-14T09:17:40",
    "first_line": 24,
    "last_line": 28,
    "records": 5
  },
  "total": 5,
  "returned": 2,
  "truncated": true,
  "next_line": 26,
  "records": [
    { "line": 24, "time": "2026-03-14T09:16:02.617", "text": "2026-03-14 09:16:02,617 [worker-2] WARN  Table payments is locked by backup-job, waiting" },
    { "line": 25, "time": "2026-03-14T09:16:05.607", "text": "2026-03-14 09:16:05,607 [scheduler] WARN  Job morning-import has run longer than the planned 60 s" }
  ],
  "notes": []
}"#;

#[test]
fn the_json_of_datetime_log_has_the_fields_in_their_order() {
    // The file is named in the answer as the caller wrote it, so only that value differs.
    let expected = DATETIME_JSON.replace(
        r#""file": "testdata/datetime.log""#,
        r#""file": "../testdata/datetime.log""#,
    );
    assert_ne!(expected, DATETIME_JSON);

    let options = limit(between(Some("09:16"), Some("09:17:40")), 2);
    let answer = range(&log("datetime.log"), &options);
    let json = serde_json::to_string_pretty(&answer).unwrap();

    // The parsed values, and the order of the keys as they stand in the text.
    let parsed = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
    assert_eq!(parsed(&json), parsed(&expected), "{json}");
    assert_eq!(json_keys(&json), json_keys(&expected), "{json}");
    assert_eq!(
        json_keys(&json)[..13],
        [
            "file",
            "time_format",
            "interval",
            "from",
            "to",
            "first_line",
            "last_line",
            "records",
            "total",
            "returned",
            "truncated",
            "next_line",
            "records"
        ]
    );
    // How many bytes were read is for the tests, and not in the JSON.
    assert!(answer.bytes_read > 0);
    assert!(!json.contains("bytes_read"));
}

#[test]
fn what_was_not_given_and_what_is_not_there_is_left_out_of_the_json() {
    // `contains` is written back after `interval`. The record with lines under it says how
    // many, and the one without says nothing.
    let options = limit(contains(between(None, Some("09:15:06")), "payments.csv"), 1);
    let answer = range(&log("stacktrace.log"), &options);
    let json = serde_json::to_string_pretty(&answer).unwrap();
    assert_eq!(
        json_keys(&json),
        [
            "file",
            "time_format",
            "interval",
            "to",
            "first_line",
            "last_line",
            "records",
            "contains",
            "total",
            "returned",
            "truncated",
            "next_line",
            "records",
            "line",
            "time",
            "text",
            "notes"
        ],
        "{json}"
    );
    assert_eq!(answer.contains.as_deref(), Some("payments.csv"));
    assert_eq!((answer.total, answer.returned), (2, 1));
    assert_eq!((lines(&answer), answer.next_line), (vec![10], Some(11)));

    // The second match has six lines of a stack trace under it, and nothing to go on with.
    let answer = range(&log("stacktrace.log"), &start_line(options, 11));
    let json = serde_json::to_string_pretty(&answer).unwrap();
    let keys = json_keys(&json);
    assert_eq!(
        keys[8..],
        [
            "total",
            "returned",
            "truncated",
            "records",
            "line",
            "time",
            "text",
            "more_lines",
            "notes"
        ],
        "{json}"
    );
    assert!(json.contains("\"more_lines\": 6"), "{json}");
    assert_eq!(
        (answer.total, answer.returned, answer.truncated),
        (1, 1, false)
    );

    // An interval with no record has no lines.
    let answer = range(
        &log("datetime.log"),
        &between(Some("09:16:20"), Some("09:17:30")),
    );
    let json = serde_json::to_string_pretty(&answer).unwrap();
    assert_eq!(
        json_keys(&json),
        [
            "file",
            "time_format",
            "interval",
            "from",
            "to",
            "records",
            "total",
            "returned",
            "truncated",
            "records",
            "notes"
        ],
        "{json}"
    );
}

// -------------------------------------------------------------- against the naive

#[test]
fn every_pair_of_records_of_datetime_log_as_the_ends_gives_the_naive_records() {
    let path = log("datetime.log");
    let naive = naive_of("datetime.log");
    assert_eq!(naive.len(), 50);

    for store in [Store::new(), close_checkpoints()] {
        let (mut answered, mut refused) = (0, 0);
        for from in &naive {
            for to in &naive {
                let options = limit(
                    between(Some(&from.time.to_iso(false)), Some(&to.time.to_iso(false))),
                    MAX_RECORDS,
                );
                if to.time <= from.time {
                    let error = read_time_range(&store, &path, &options).unwrap_err();
                    assert!(matches!(error, Error::ToNotAfterFrom { .. }), "{error:?}");
                    refused += 1;
                    continue;
                }
                let answer = ask(&store, &path, &options);
                let inside = naive_range(&naive, Some(from.time), Some(to.time));
                assert!(!inside.is_empty());
                let what = format!("{} to {}", from.line, to.line);
                assert_all(&answer, &inside, false, &what);
                // It ends before the first record with the time of `to`: of the two with
                // the same time that is the first.
                let after = naive.iter().find(|record| record.clock >= to.time);
                assert_eq!(
                    answer.interval.last_line,
                    Some(after.unwrap().line - 1),
                    "{what}"
                );
                assert_eq!(
                    answer.interval.from.as_deref(),
                    Some(from.time.to_iso(false).as_str())
                );
                assert_eq!(
                    answer.interval.to.as_deref(),
                    Some(to.time.to_iso(false).as_str())
                );
                assert_eq!(answer.notes, [] as [&str; 0], "{what}");
                answered += 1;
            }
        }
        // Two records have the same time: that pair is refused both ways.
        assert_eq!((answered, refused), (50 * 49 / 2 - 1, 50 * 51 / 2 + 1));
    }
}

#[test]
fn an_end_that_is_left_out_is_the_first_record_or_the_end_of_the_file() {
    for name in ["datetime.log", "stacktrace.log", "access.log"] {
        let path = log(name);
        let naive = naive_of(name);
        let zoned = name == "access.log";
        let middle = &naive[naive.len() / 2];
        let time = middle.time.to_iso(zoned);

        // Neither: every record of the file.
        let answer = range(&path, &limit(all(), MAX_RECORDS));
        assert_all(&answer, &naive_range(&naive, None, None), zoned, name);
        assert_eq!(answer.total, Facts::of(name).number("records"), "{name}");
        assert_eq!((&answer.interval.from, &answer.interval.to), (&None, &None));
        assert_eq!(
            answer.interval.last_line,
            Some(Facts::of(name).number("lines")),
            "{name}"
        );
        // The lines before the first record are in no interval.
        assert_eq!(answer.interval.first_line, Some(naive[0].line), "{name}");

        // No `from`: from the first record.
        let answer = range(&path, &limit(between(None, Some(&time)), MAX_RECORDS));
        let head = naive_range(&naive, None, Some(middle.time));
        assert_all(&answer, &head, zoned, name);
        assert_eq!(
            (&answer.interval.from, answer.interval.to.as_deref()),
            (&None, Some(time.as_str()))
        );
        let head_records = answer.interval.records;

        // No `to`: through the last line of the file.
        let answer = range(&path, &limit(between(Some(&time), None), MAX_RECORDS));
        let tail = naive_range(&naive, Some(middle.time), None);
        assert_all(&answer, &tail, zoned, name);
        assert_eq!(
            (answer.interval.from.as_deref(), &answer.interval.to),
            (Some(time.as_str()), &None)
        );
        // The two meet and share no record.
        assert_eq!(
            head_records + answer.interval.records,
            naive.len() as u64,
            "{name}"
        );
    }

    // No option at all: the first fifty records, and 8,192 bytes at most.
    assert_eq!((DEFAULT_RECORDS, DEFAULT_MAX_BYTES), (50, 8_192));
    let answer = range(&log("access.log"), &all());
    assert_eq!((answer.total, answer.returned), (52, 50));
    assert_eq!((answer.truncated, answer.next_line), (true, Some(51)));
    assert_eq!(lines(&answer), (1..=50).collect::<Vec<u64>>());
}

// ---------------------------------------------------------------------- paging

#[test]
fn paging_with_next_line_gives_every_record_of_the_interval_once() {
    let path = log("datetime.log");
    let naive = naive_of("datetime.log");
    let (from, to) = (&naive[7], &naive[40]);
    let inside = between(Some(&from.time.to_iso(false)), Some(&to.time.to_iso(false)));

    for store in [Store::new(), close_checkpoints()] {
        for (interval, expected) in [
            (all(), naive_range(&naive, None, None)),
            (
                inside.clone(),
                naive_range(&naive, Some(from.time), Some(to.time)),
            ),
        ] {
            let expected: Vec<RangeRecord> = expected
                .iter()
                .map(|record| answered(record, false))
                .collect();
            let count = expected.len() as u64;

            // With a `limit` of 7.
            let answers = pages(&store, &path, &limit(interval.clone(), 7));
            assert_eq!(records_of(&answers), expected);
            assert_eq!(answers.len() as u64, count.div_ceil(7));
            let mut left = count;
            for answer in &answers {
                // `total` counts from `start_line` on, and the interval counts all.
                assert_eq!(answer.total, left);
                assert_eq!(answer.returned, left.min(7));
                assert_eq!(answer.interval.records, count);
                assert_eq!(answer.interval, answers[0].interval);
                left -= answer.returned;
            }
            assert_eq!(left, 0);

            // With a `max_bytes` of 300.
            let answers = pages(&store, &path, &max_bytes(interval.clone(), 300));
            assert_eq!(records_of(&answers), expected);
            assert!(answers.len() > 10);
            let mut left = count;
            for answer in &answers {
                assert_eq!(answer.total, left);
                left -= answer.returned;
                let bytes: usize = answer.records.iter().map(|record| record.text.len()).sum();
                assert!(bytes <= 300, "{bytes} bytes");
                // The next record would not have fitted.
                if let Some(next) = answer.next_line {
                    let next = expected.iter().find(|record| record.line == next).unwrap();
                    assert!(bytes + next.text.len() > 300);
                }
            }
            assert_eq!(left, 0);
        }
    }
}

#[test]
fn the_first_record_is_returned_whatever_the_byte_limit_is() {
    let path = log("datetime.log");
    let answers = pages(&Store::new(), &path, &max_bytes(all(), 1));
    assert_eq!(answers.len(), 50);
    for (answer, line) in answers.iter().zip(1..) {
        assert_eq!(lines(answer), [line]);
        assert_eq!(answer.total, 51 - line);
    }

    // A record whose first line is long is cut as every text is, and says by how much.
    let mut data = Vec::new();
    data.extend_from_slice(b"2026-03-14 09:15:01,000 [main] INFO  Started\n");
    let long = format!(
        "2026-03-14 09:15:02,000 [main] INFO  {}needle",
        "x".repeat(19_957)
    );
    assert_eq!(long.len(), 20_000);
    data.extend_from_slice(long.as_bytes());
    data.extend_from_slice(b"\n2026-03-14 09:15:03,000 [main] INFO  Done\n");
    let path = written("long-record.log", &data);

    let answer = range(&path, &all());
    assert_eq!(lines(&answer), [1, 2, 3]);
    assert_eq!(answer.records[1].text, long[..2_000]);
    assert_eq!(answer.records[1].cut_bytes, Some(18_000));
    assert_eq!(answer.records[0].cut_bytes, None);

    // `contains` looks in the bytes of the line, not in the text that was cut.
    let answer = range(&path, &contains(all(), "needle"));
    assert_eq!((answer.total, lines(&answer)), (1, vec![2]));
    assert!(!answer.records[0].text.contains("needle"));
    fs::remove_file(path).unwrap();
}

// -------------------------------------------------------------------- contains

/// The naive search: the records whose first line holds the text, byte for byte.
fn naive_matches<'a>(records: &[&'a NaiveRecord], text: &str) -> Vec<&'a NaiveRecord> {
    let needle = text.as_bytes();
    records
        .iter()
        .filter(|record| {
            record
                .bytes
                .windows(needle.len())
                .any(|window| window == needle)
        })
        .copied()
        .collect()
}

#[test]
fn contains_gives_what_a_naive_search_of_the_first_lines_gives() {
    let mut found = 0;
    for name in [
        "iso8601.log",
        "datetime.log",
        "syslog.log",
        "access.log",
        "epoch.log",
    ] {
        let facts = Facts::of(name);
        let path = log(name);
        let naive = naive_of(name);
        let every: Vec<&NaiveRecord> = naive.iter().collect();
        let zoned = !matches!(name, "datetime.log" | "syslog.log");
        let index = options_of(&facts);

        for text in ["ERROR", "error", " 50", "in", "no such text"] {
            let matches = naive_matches(&every, text);
            let expected: Vec<RangeRecord> = matches
                .iter()
                .map(|record| answered(record, zoned))
                .collect();
            let options = TimeRangeOptions {
                index,
                ..contains(limit(all(), MAX_RECORDS), text)
            };
            let answer = range(&path, &options);
            assert_eq!(answer.records, expected, "{name}: {text}");
            assert_eq!(answer.total, matches.len() as u64, "{name}: {text}");
            assert_eq!(answer.contains.as_deref(), Some(text));
            // The interval counts every record, whatever `contains` says.
            assert_eq!(answer.interval.records, naive.len() as u64, "{name}");
            assert!(!answer.truncated);

            // `total` counts every match of the interval, also when `limit` is 1.
            let answer = range(&path, &limit(options.clone(), 1));
            assert_eq!(answer.total, matches.len() as u64, "{name}: {text}");
            assert_eq!(answer.returned, matches.len().min(1) as u64, "{name}");
            assert_eq!(
                lines(&answer),
                matches.iter().take(1).map(|r| r.line).collect::<Vec<u64>>()
            );
            assert_eq!(answer.truncated, matches.len() > 1, "{name}: {text}");
            assert_eq!(
                answer.next_line,
                matches.get(1).map(|record| record.line),
                "{name}: {text}"
            );
            found += matches.len();
        }

        // The errors of the facts: `ERROR` in three files, and the way of the file in two.
        let errors = match name {
            "access.log" => None,
            "epoch.log" => Some("level=error"),
            _ => Some("ERROR"),
        };
        if let Some(text) = errors {
            let options = TimeRangeOptions {
                index,
                ..contains(all(), text)
            };
            assert_eq!(
                range(&path, &options).total,
                facts.number("errors"),
                "{name}"
            );
        }
    }
    assert!(found > 100, "{found} matches");
}

#[test]
fn contains_and_an_interval_count_only_the_matches_inside() {
    let path = log("datetime.log");
    let naive = naive_of("datetime.log");
    // From line 13, the first error, to line 41, the last one, which is outside.
    let (from, to) = (&naive[12], &naive[40]);
    let inside = naive_range(&naive, Some(from.time), Some(to.time));
    let matches = naive_matches(&inside, "ERROR");
    assert_eq!(
        matches.iter().map(|r| r.line).collect::<Vec<u64>>(),
        [13, 19, 29]
    );

    let options = contains(
        between(Some(&from.time.to_iso(false)), Some(&to.time.to_iso(false))),
        "ERROR",
    );
    let answer = range(&path, &options);
    assert_eq!(lines(&answer), [13, 19, 29]);
    assert_eq!((answer.total, answer.interval.records), (3, 28));
    assert_eq!(
        (answer.interval.first_line, answer.interval.last_line),
        (Some(13), Some(40))
    );
}

#[test]
fn contains_and_paging_go_on_at_the_next_record_that_matches() {
    let path = log("datetime.log");
    let naive = naive_of("datetime.log");
    let every: Vec<&NaiveRecord> = naive.iter().collect();
    let matches = naive_matches(&every, "INFO");
    assert_eq!(
        matches.len() as u64,
        Facts::of("datetime.log").number("level_info")
    );
    let expected: Vec<RangeRecord> = matches.iter().map(|r| answered(r, false)).collect();

    for store in [Store::new(), close_checkpoints()] {
        let answers = pages(&store, &path, &limit(contains(all(), "INFO"), 5));
        assert_eq!(records_of(&answers), expected);
        assert_eq!(answers.len(), 39_usize.div_ceil(5));

        let mut left = 39;
        for (page, answer) in answers.iter().enumerate() {
            assert_eq!(answer.total, left, "page {page}");
            assert_eq!(answer.returned, left.min(5), "page {page}");
            left -= answer.returned;
            // The line to go on with is the next match, not the line after the last record.
            let next = matches.get((page + 1) * 5).map(|record| record.line);
            assert_eq!(answer.next_line, next, "page {page}");
        }
        // Line 11 is a warning between two matches: the first page ends at line 5, and the
        // third one starts at line 12.
        assert_eq!(lines(&answers[0]), [1, 2, 3, 4, 5]);
        assert_eq!(answers[1].next_line, Some(12));
        assert_eq!(lines(&answers[2]), [12, 14, 15, 16, 18]);
    }

    // A `start_line` between two matches starts at the next match.
    let answer = range(&path, &start_line(limit(contains(all(), "ERROR"), 1), 14));
    assert_eq!((lines(&answer), answer.total), (vec![19], 3));
    assert_eq!(answer.next_line, Some(29));
}

#[test]
fn contains_is_bytes_and_not_letters() {
    let path = log("datetime.log");
    // The letter case counts.
    let answer = range(&path, &contains(all(), "error"));
    assert_eq!((answer.total, answer.returned), (0, 0));
    assert_eq!(answer.records, []);
    assert_eq!((answer.truncated, answer.next_line), (false, None));
    assert_eq!(answer.interval.records, 50);
    // No match is not an empty interval: nothing is odd about the file.
    assert_eq!(answer.notes, [] as [&str; 0]);
    assert_eq!(range(&path, &contains(all(), "ERROR")).total, 4);

    // A letter outside ASCII is the bytes of its UTF-8.
    let facts = Facts::of("iso8601.log");
    let answer = range(&log("iso8601.log"), &contains(all(), "ā"));
    assert_eq!(lines(&answer), [facts.number("non_ascii_line")]);
    assert_eq!(answer.total, 1);
    assert!(answer.records[0].text.contains("Mārīte Šalkone"));
    let answer = range(&log("iso8601.log"), &contains(all(), "Šalkone\""));
    assert_eq!(lines(&answer), [11]);
    // `a` with a line above it is not `a`.
    let answer = range(&log("iso8601.log"), &contains(all(), "Marite"));
    assert_eq!(answer.total, 0);

    // The text is looked for in the first line of a record, not in the lines under it.
    let answer = range(&log("stacktrace.log"), &contains(all(), "parse_amount"));
    assert_eq!(answer.total, 0);
    let answer = range(&log("stacktrace.log"), &contains(all(), "ParseError"));
    assert_eq!((lines(&answer), answer.total), (vec![11], 1));
}

// ------------------------------------------------------- the lines under a record

#[test]
fn a_record_says_how_many_lines_stand_under_it() {
    let facts = Facts::of("stacktrace.log");
    let path = log("stacktrace.log");
    let record_lines = facts.numbers("record_lines");

    for store in [Store::new(), close_checkpoints()] {
        let answer = ask(&store, &path, &all());
        assert_eq!(lines(&answer), record_lines);
        // The lines that the facts leave between one record and the next.
        let under: Vec<Option<u64>> = answer.records.iter().map(|r| r.more_lines).collect();
        let mut expected: Vec<Option<u64>> = record_lines
            .windows(2)
            .map(|pair| Some(pair[1] - pair[0] - 1).filter(|&lines| lines > 0))
            .collect();
        expected.push(None);
        assert_eq!(under, expected);
        assert_eq!(
            under.iter().flatten().max().unwrap() + 1,
            facts.number("longest_record_lines")
        );
        assert_eq!(
            (answer.interval.first_line, answer.interval.last_line),
            (Some(3), Some(31))
        );

        // The last record of an answer has them too: the walk reads up to the next record.
        for (line, lines_under, next) in [
            (6, Some(2), Some(9)),
            (11, Some(6), Some(18)),
            (20, Some(9), Some(30)),
            (30, None, Some(31)),
            (31, None, None),
        ] {
            let answer = ask(&store, &path, &start_line(limit(all(), 1), line));
            assert_eq!(lines(&answer), [line]);
            assert_eq!(answer.records[0].more_lines, lines_under, "line {line}");
            assert_eq!(answer.next_line, next, "line {line}");
        }

        // The last record of an interval keeps the lines under it: they are in the
        // interval.
        let to_the_trace = between(None, Some("09:16:36"));
        let answer = ask(&store, &path, &to_the_trace);
        assert_eq!(answer.interval.last_line, Some(29));
        assert_eq!(answer.records.last().unwrap().more_lines, Some(9));
        assert_eq!((answer.total, answer.next_line), (10, None));
    }
}

#[test]
fn start_line_goes_on_from_the_first_record_at_or_after_it() {
    let path = log("stacktrace.log");
    // The records at lines 5, 6, 9, 10, 11, 18, 19 and 20. Line 30 is outside.
    let interval = between(Some("09:15:03.204"), Some("09:16:40.661"));
    let in_it = [5, 6, 9, 10, 11, 18, 19, 20];

    for store in [Store::new(), close_checkpoints()] {
        let whole = ask(&store, &path, &interval);
        assert_eq!(lines(&whole), in_it);
        assert_eq!(
            (whole.interval.first_line, whole.interval.last_line),
            (Some(5), Some(29))
        );

        for (line, expected) in [
            // Before the interval.
            (1, &in_it[..]),
            (3, &in_it[..]),
            (4, &in_it[..]),
            // On its first record.
            (5, &in_it[..]),
            // On a record.
            (10, &in_it[3..]),
            // On a line under a record.
            (7, &in_it[2..]),
            (12, &in_it[5..]),
            (17, &in_it[5..]),
            // On the last record.
            (20, &in_it[7..]),
            // On a line under the last record, which is still in the interval.
            (21, &in_it[8..]),
            (29, &in_it[8..]),
            // After the interval.
            (30, &in_it[8..]),
            (31, &in_it[8..]),
            (32, &in_it[8..]),
            (1_000_000, &in_it[8..]),
        ] {
            let answer = ask(&store, &path, &start_line(interval.clone(), line));
            assert_eq!(lines(&answer), expected, "start_line {line}");
            assert_eq!(answer.total, expected.len() as u64, "start_line {line}");
            assert_eq!(answer.returned, answer.total, "start_line {line}");
            assert!(!answer.truncated, "start_line {line}");
            assert_eq!(answer.next_line, None, "start_line {line}");
            // The interval is the same wherever the answer starts, and it is not empty.
            assert_eq!(answer.interval, whole.interval, "start_line {line}");
            assert_eq!(answer.notes, [] as [&str; 0], "start_line {line}");
            // The records are those of the whole answer.
            assert_eq!(answer.records, whole.records[8 - expected.len()..]);
        }
    }
}

// --------------------------------------------------------------------- the notes

const ZONE_NOTE: &str = "A time without a zone was read in the zone of the file, +02:00.";

#[test]
fn an_interval_with_no_record_is_an_empty_answer_with_a_note() {
    let path = log("datetime.log");
    let covers = "The interval holds no record. The file covers 2026-03-14T09:15:01.207 to \
         2026-03-14T09:18:25.649.";

    for (from, to) in [
        // Inside the 90 seconds.
        (Some("09:16:20"), Some("09:17:30")),
        (Some("09:16:09.618"), Some("09:17:39.617")),
        // After the last record, and before the first.
        (Some("09:18:25.650"), None),
        (Some("2026-03-15"), Some("2026-03-16")),
        (None, Some("09:15:01.207")),
        (Some("2026-03-13"), Some("2026-03-14")),
    ] {
        for options in [
            between(from, to),
            start_line(between(from, to), 30),
            contains(between(from, to), "INFO"),
        ] {
            let answer = range(&path, &options);
            assert_eq!(answer.records, [], "{from:?} to {to:?}");
            assert_eq!(
                (answer.total, answer.returned, answer.interval.records),
                (0, 0, 0)
            );
            assert_eq!((answer.truncated, answer.next_line), (false, None));
            assert_eq!(
                (answer.interval.first_line, answer.interval.last_line),
                (None, None)
            );
            assert_eq!(answer.notes, [covers], "{from:?} to {to:?}");
        }
    }
    let answer = range(&path, &between(Some("09:16:20"), Some("09:17:30")));
    assert_eq!(answer.interval.from.as_deref(), Some("2026-03-14T09:16:20"));
    assert_eq!(answer.interval.to.as_deref(), Some("2026-03-14T09:17:30"));

    // One millisecond more at either end, and a record is in it.
    let answer = range(&path, &between(Some("09:16:09.617"), Some("09:17:39.617")));
    assert_eq!((lines(&answer), answer.notes.len()), (vec![26], 0));
    let answer = range(&path, &between(Some("09:16:09.618"), Some("09:17:39.618")));
    assert_eq!((lines(&answer), answer.notes.len()), (vec![27], 0));

    // The second time of the note is the latest time of the file, which is not the time of
    // its last record when that one was written late. The times of this file have a zone.
    let data = fs::read(log("late-burst.log")).unwrap();
    let lines_of: Vec<&[u8]> = data.split_inclusive(|&byte| byte == b'\n').collect();
    let path = written("ends-late.log", &lines_of[..19].concat());
    let answer = range(&path, &between(Some("09:16"), None));
    assert_eq!(
        answer.notes,
        [
            "The interval holds no record. The file covers 2026-03-14T09:15:02.100Z to \
          2026-03-14T09:15:44.750Z."
        ]
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn records_out_of_order_are_listed_where_they_stand_and_a_note_counts_them() {
    for (name, note) in [
        (
            "out-of-order.log",
            "3 records of the interval are earlier than a record before them. They are \
             listed where they stand in the file.",
        ),
        (
            "late-burst.log",
            "6 records of the interval are earlier than a record before them. They are \
             listed where they stand in the file.",
        ),
    ] {
        let facts = Facts::of(name);
        let path = log(name);
        let naive = naive_of(name);
        let late_lines = facts.numbers("out_of_order_lines");

        for store in [Store::new(), close_checkpoints()] {
            // The whole file: in the order of the file, each with its own time.
            let answer = ask(&store, &path, &all());
            assert_all(&answer, &naive_range(&naive, None, None), true, name);
            assert_eq!(
                lines(&answer),
                (1..=naive.len() as u64).collect::<Vec<u64>>()
            );
            assert_eq!(answer.notes, [note], "{name}");
            // The times of the answer go back where the times of the file do: at a late
            // record that is earlier than the record right above it.
            let back: Vec<u64> = answer
                .records
                .windows(2)
                .filter(|pair| pair[1].time < pair[0].time)
                .map(|pair| pair[1].line)
                .collect();
            let naive_back: Vec<u64> = naive
                .windows(2)
                .filter(|pair| pair[1].time < pair[0].time)
                .map(|pair| pair[1].line)
                .collect();
            assert_eq!(back, naive_back, "{name}");
            assert_eq!(back[0], late_lines[0], "{name}");
            assert!(back.iter().all(|line| late_lines.contains(line)), "{name}");

            // Every pair of records as the ends: the naive records, and a note that counts
            // the late ones among them.
            for from in &naive {
                for to in &naive {
                    if to.time <= from.time {
                        continue;
                    }
                    let options =
                        between(Some(&from.time.to_iso(true)), Some(&to.time.to_iso(true)));
                    let answer = ask(&store, &path, &options);
                    let inside = naive_range(&naive, Some(from.time), Some(to.time));
                    let what = format!("{name}: {} to {}", from.line, to.line);
                    if inside.is_empty() {
                        // Two times in order with no clock between them.
                        assert_eq!(answer.returned, 0, "{what}");
                        assert!(answer.notes[0].starts_with("The interval holds no record."));
                        continue;
                    }
                    assert_all(&answer, &inside, true, &what);
                    let late = inside.iter().filter(|record| record.late).count();
                    let expected = match late {
                        0 => Vec::new(),
                        1 => vec![
                            "1 record of the interval is earlier than a record before it. It \
                             is listed where it stands in the file."
                                .to_owned(),
                        ],
                        late => vec![format!(
                            "{late} records of the interval are earlier than a record before \
                             them. They are listed where they stand in the file."
                        )],
                    };
                    assert_eq!(answer.notes, expected, "{what}");
                }
            }

            // Pages: a record is late by the clock of the file, also when the record that
            // set the clock is on the page before.
            for size in [1, 2, 3, 4, 5, 7] {
                let answers = pages(&store, &path, &limit(all(), size));
                let mut counted = 0;
                for answer in &answers {
                    let late = answer
                        .records
                        .iter()
                        .filter(|record| late_lines.contains(&record.line))
                        .count();
                    let said = match answer.notes.as_slice() {
                        [] => 0,
                        [note] => note.split(' ').next().unwrap().parse::<usize>().unwrap(),
                        notes => panic!("{notes:?}"),
                    };
                    assert_eq!(said, late, "{name}: pages of {size}");
                    counted += said;
                }
                assert_eq!(counted as u64, facts.number("out_of_order"), "{name}");
            }
        }
    }
}

#[test]
fn the_burst_of_late_burst_log_is_in_the_interval_of_the_record_above_it() {
    let path = log("late-burst.log");
    // From the record above the burst, line 13, to the record after it, line 20.
    let over = between(
        Some("2026-03-14T09:15:44.750Z"),
        Some("2026-03-14T09:15:45.750Z"),
    );
    let answer = range(&path, &over);
    assert_eq!(lines(&answer), [13, 14, 15, 16, 17, 18, 19]);
    assert_eq!(
        (answer.interval.first_line, answer.interval.last_line),
        (Some(13), Some(19))
    );
    assert_eq!((answer.total, answer.interval.records), (7, 7));
    // Each with its own time, which is outside the two ends.
    assert_eq!(answer.records[1].time, "2026-03-14T09:15:13.900Z");
    assert_eq!(answer.records[6].time, "2026-03-14T09:15:16.500Z");
    assert_eq!(
        answer.notes,
        [
            "6 records of the interval are earlier than a record before them. They are listed \
          where they stand in the file."
        ]
    );

    // The interval of their own times holds line 7 alone, and no late record.
    let theirs = between(
        Some("2026-03-14T09:15:13.900Z"),
        Some("2026-03-14T09:15:16.501Z"),
    );
    let answer = range(&path, &theirs);
    assert_eq!(lines(&answer), [7]);
    assert_eq!(answer.notes, [] as [&str; 0]);

    // The note counts the late records that are listed: with `contains`, those that match.
    let answer = range(&path, &contains(over.clone(), "worker-b"));
    assert_eq!(lines(&answer), [14, 15, 16, 17, 18, 19]);
    assert!(answer.notes[0].starts_with("6 records of the interval"));
    let answer = range(&path, &contains(over, "ERROR"));
    assert_eq!(lines(&answer), [19]);
    assert_eq!(
        answer.notes,
        [
            "1 record of the interval is earlier than a record before it. It is listed where it \
          stands in the file."
        ]
    );
}

#[test]
fn a_time_without_a_zone_is_read_in_the_zone_of_the_file_and_one_note_says_so() {
    let path = log("iso-offset.log");
    let naive = naive_of("iso-offset.log");

    // The file writes 11:15 with `+02:00`: its times are 09:15 in UTC, and end with `Z`.
    let answer = range(&path, &all());
    assert_all(&answer, &naive_range(&naive, None, None), true, "all");
    assert!(
        answer
            .records
            .iter()
            .all(|record| record.time.ends_with('Z'))
    );
    assert_eq!(answer.records[0].time, "2026-03-14T09:15:02.123456Z");
    assert_eq!(answer.notes, [] as [&str; 0]);
    assert_eq!(answer.time_format, "iso8601@start");

    // `from` without a zone is read in `+02:00`, and the note says so.
    let answer = range(&path, &between(Some("11:15:04"), None));
    assert_eq!(
        answer.interval.from.as_deref(),
        Some("2026-03-14T09:15:04Z")
    );
    assert_eq!(lines(&answer), (5..=12).collect::<Vec<u64>>());
    assert_eq!(answer.notes, [ZONE_NOTE]);

    // Once, also when both ends were read that way.
    let both = between(Some("11:15:04"), Some("2026-03-14 11:15:08"));
    let answer = range(&path, &both);
    assert_eq!(answer.interval.to.as_deref(), Some("2026-03-14T09:15:08Z"));
    assert_eq!(lines(&answer), [5, 6, 7, 8, 9]);
    assert_eq!(answer.notes, [ZONE_NOTE]);

    // One end with a zone and one without.
    let answer = range(
        &path,
        &between(Some("2026-03-14T09:15:04Z"), Some("11:15:08")),
    );
    assert_eq!(lines(&answer), [5, 6, 7, 8, 9]);
    assert_eq!(answer.notes, [ZONE_NOTE]);

    // Both with a zone, in UTC or as the file writes it: no note.
    for (from, to) in [
        ("2026-03-14T09:15:04Z", "2026-03-14T09:15:08Z"),
        (
            "2026-03-14T11:15:04+02:00",
            "2026-03-14T11:15:08.000000+02:00",
        ),
        ("2026-03-14T04:15:04-05:00", "2026-03-14T09:15:08Z"),
    ] {
        let answer = range(&path, &between(Some(from), Some(to)));
        assert_eq!(lines(&answer), [5, 6, 7, 8, 9], "{from}");
        assert_eq!(answer.notes, [] as [&str; 0], "{from}");
    }

    // The zone note comes first, and the note of an empty interval last.
    let answer = range(&path, &between(Some("12:00"), None));
    assert_eq!(
        answer.notes,
        [
            ZONE_NOTE,
            "The interval holds no record. The file covers 2026-03-14T09:15:02.123456Z to \
             2026-03-14T09:15:10.000109Z."
        ]
    );
}

#[test]
fn a_syslog_file_has_the_note_of_describe_on_its_year() {
    let facts = Facts::of("syslog-newyear.log");
    let path = log("syslog-newyear.log");
    let naive = naive_of("syslog-newyear.log");
    let year_note = "The timestamps have no year. The last record was given the year 2027, as \
                     asked.";

    for store in [Store::new(), close_checkpoints()] {
        let options = TimeRangeOptions {
            index: options_of(&facts),
            ..all()
        };
        let answer = ask(&store, &path, &options);
        assert_all(&answer, &naive_range(&naive, None, None), false, "all");
        assert_eq!(answer.notes, [year_note]);
        assert_eq!(answer.records[0].time, "2026-12-31T23:58:07");
        assert_eq!(answer.records[15].time, "2027-01-01T00:03:12");

        // The ends in the form of the file, which has no year: each gets the year that puts
        // it inside the file. The walk and the pages carry the year across New Year.
        let last_of_2026 = facts.number("newyear_after_line");
        let options = TimeRangeOptions {
            from: Some("Dec 31 23:59:00".to_owned()),
            to: Some("Jan  1 00:02:00".to_owned()),
            ..options
        };
        let answer = ask(&store, &path, &options);
        let from = naive
            .iter()
            .find(|r| r.clock.to_iso(false).as_str() >= "2026-12-31T23:59:00");
        assert_eq!(answer.interval.from.as_deref(), Some("2026-12-31T23:59:00"));
        assert_eq!(answer.interval.to.as_deref(), Some("2027-01-01T00:02:00"));
        assert_eq!(answer.interval.first_line, Some(from.unwrap().line));
        assert!(lines(&answer).contains(&last_of_2026));
        assert!(lines(&answer).contains(&(last_of_2026 + 1)));
        assert_eq!(answer.notes, [year_note]);

        let answers = pages(&store, &path, &limit(options.clone(), 3));
        assert_eq!(records_of(&answers), answer.records);
        for record in &answer.records {
            let year = if record.line <= last_of_2026 {
                "2026"
            } else {
                "2027"
            };
            assert!(record.time.starts_with(year), "{record:?}");
        }
    }
}

// -------------------------------------------------------------------- the errors

#[test]
fn a_to_that_is_not_after_from_is_refused_with_both_times() {
    let path = log("datetime.log");
    // Before it.
    assert_eq!(
        refused(&path, &between(Some("09:17"), Some("09:16"))),
        "to is 2026-03-14T09:16:00, and from is 2026-03-14T09:17:00. Pass a to that is later \
         than from, or leave one of them out"
    );
    // Equal to it: the interval would hold no time.
    assert_eq!(
        refused(
            &path,
            &between(Some("09:17"), Some("2026-03-14 09:17:00.000"))
        ),
        "to is 2026-03-14T09:17:00, and from is 2026-03-14T09:17:00. Pass a to that is later \
         than from, or leave one of them out"
    );
    // The two times are written as they were read: in UTC for a file with a zone.
    assert_eq!(
        refused(&log("access.log"), &between(Some("09:17"), Some("09:16"))),
        "to is 2026-03-14T07:16:00Z, and from is 2026-03-14T07:17:00Z. Pass a to that is \
         later than from, or leave one of them out"
    );
    // One microsecond later is an interval.
    let answer = range(&path, &between(Some("09:17"), Some("09:17:00.000001")));
    assert_eq!(answer.interval.records, 0);
}

#[test]
fn every_wrong_option_has_its_message() {
    let path = log("datetime.log");
    assert_eq!((MAX_RECORDS, MAX_MAX_BYTES), (1_000, 262_144));

    for (options, message) in [
        (limit(all(), 0), "limit is 0. Pass a number from 1 to 1000"),
        (
            limit(all(), 1_001),
            "limit is 1001. Pass a number from 1 to 1000",
        ),
        (
            max_bytes(all(), 0),
            "max_bytes is 0. Pass a number from 1 to 262144",
        ),
        (
            max_bytes(all(), 262_145),
            "max_bytes is 262145. Pass a number from 1 to 262144",
        ),
        (
            start_line(all(), 0),
            "start_line is 0. Lines are numbered from 1: pass the next_line of the answer \
             before, or leave it out",
        ),
        (
            contains(all(), ""),
            "contains is empty. Pass the text to look for, or leave it out",
        ),
        (
            between(Some("noon"), None),
            "\"noon\" is not a time. Write it as the file does, or as 2026-03-14T11:52:02, \
             2026-03-14 11:52, 2026-03-14 or 11:52",
        ),
        (
            between(None, Some("2026-02-30")),
            "\"2026-02-30\" is not a time: 2026-02-30 does not exist",
        ),
        (
            between(Some("09:16Z"), None),
            "\"09:16Z\" is not a time. Write it as the file does, or as 2026-03-14T11:52:02, \
             2026-03-14 11:52, 2026-03-14 or 11:52",
        ),
        (
            between(None, Some("2026-03-14T09:16:00Z")),
            "\"2026-03-14T09:16:00Z\" has a zone, and the times of the file have none. Write \
             the time without a zone",
        ),
    ] {
        assert_eq!(refused(&path, &options), message);
    }

    // The limits themselves are taken.
    let answer = range(&path, &max_bytes(limit(all(), 1_000), 262_144));
    assert_eq!(answer.returned, 50);
    let answer = range(&path, &max_bytes(limit(all(), 1), 1));
    assert_eq!(answer.returned, 1);

    // An option is checked before the file is opened.
    let error = read_time_range(&Store::new(), Path::new("no-such.log"), &limit(all(), 0));
    assert!(matches!(error, Err(Error::OutOfRange { .. })), "{error:?}");
    let error = read_time_range(&Store::new(), Path::new("no-such.log"), &all());
    assert!(matches!(error, Err(Error::NotFound(_))), "{error:?}");

    // A time of day in a file of two days.
    assert_eq!(
        refused(&log("two-days.log"), &between(Some("23:59"), None)),
        "\"23:59\" has no date, and the file covers 2026-03-14 to 2026-03-15. Write the date \
         too, as in 2026-03-14T23:59"
    );
}

#[test]
fn a_file_without_timestamps_says_why_it_cannot_answer() {
    let without = "../testdata/no-timestamps.txt has no timestamps that liepa-log found, so it \
                   has no times to ask for. Pass a time format, or read the file by lines";
    let path = log("no-timestamps.txt");
    // With an interval and without one.
    assert_eq!(refused(&path, &all()), without);
    assert_eq!(refused(&path, &between(Some("09:16"), None)), without);
    assert_eq!(refused(&path, &contains(all(), "the")), without);

    // A format that no line has.
    let options = TimeRangeOptions {
        index: IndexOptions {
            time_format: Some("syslog@start".parse().unwrap()),
            year: None,
        },
        ..all()
    };
    assert_eq!(
        refused(&log("datetime.log"), &options),
        "../testdata/datetime.log has no line with a timestamp of the format syslog@start, so \
         it has no times to ask for. Pass another time format, or read the file by lines"
    );
}

// --------------------------------------------------------------- large and growing

#[test]
fn ten_minutes_in_the_middle_of_a_generated_log_of_4_mb_are_read_without_a_pass() {
    let (data, facts) = generated(4 * 1024 * 1024, 23);
    let path = written("range-4mb.log", &data);
    let store = Store::new();
    let index = store
        .index(&path, &IndexOptions::default(), || false)
        .unwrap();
    let naive = naive_records(&data, index.detection.format.unwrap(), None);
    assert_eq!(naive.len() as u64, facts.records);
    assert!(naive.iter().any(|record| record.lines_under > 0));

    // The file covers about a quarter of an hour.
    let (first, last) = (naive[0].time, naive[naive.len() - 1].time);
    let length = last.micros() - first.micros();
    let ten_minutes = 600_000_000;
    assert!(length > ten_minutes + 120_000_000, "{length} microseconds");
    let from = first.plus_micros((length - ten_minutes) / 2);
    let to = from.plus_micros(ten_minutes);
    let inside = naive_range(&naive, Some(from), Some(to));
    assert!(inside.len() > 20_000, "{} records", inside.len());
    let interval = between(Some(&from.to_iso(false)), Some(&to.to_iso(false)));

    // One answer with the default limits: the first fifty records, and the count of all of
    // them from the checkpoints.
    let answer = ask(&store, &path, &interval);
    let expected: Vec<RangeRecord> = inside[..50].iter().map(|r| answered(r, false)).collect();
    assert_eq!(answer.records, expected);
    assert_eq!(answer.total, inside.len() as u64);
    assert_eq!(answer.interval.records, inside.len() as u64);
    assert_eq!(answer.interval.first_line, Some(inside[0].line));
    assert_eq!(answer.next_line, Some(inside[50].line));
    let after = naive.iter().find(|record| record.clock >= to).unwrap();
    assert_eq!(answer.interval.last_line, Some(after.line - 1));

    // The bytes read from the file are far under its size: two short reads for the ends,
    // and one piece for the records.
    let size = data.len() as u64;
    println!(
        "{} bytes read for the first answer, and the file has {size}",
        answer.bytes_read
    );
    assert!(answer.bytes_read > 0);
    assert!(
        answer.bytes_read < size / 5,
        "{} of {size}",
        answer.bytes_read
    );

    // A page in the middle costs as little.
    let middle = inside[inside.len() / 2].line;
    let page = ask(&store, &path, &start_line(interval.clone(), middle));
    assert_eq!(page.records[0].line, middle);
    assert_eq!(page.total, (inside.len() - inside.len() / 2) as u64);
    assert!(page.bytes_read < size / 5, "{} of {size}", page.bytes_read);

    // Every record of the interval, in pages of the most that one answer holds.
    let most = max_bytes(limit(interval.clone(), MAX_RECORDS), MAX_MAX_BYTES);
    let answers = pages(&store, &path, &most);
    assert_eq!(answers.len(), inside.len().div_ceil(1_000));
    let expected: Vec<RangeRecord> = inside.iter().map(|r| answered(r, false)).collect();
    assert!(records_of(&answers) == expected);

    // A text to look for reads the interval, and counts what a naive search counts.
    let matches = naive_matches(&inside, "ERROR");
    assert!(matches.len() > 100);
    let answer = ask(&store, &path, &contains(interval, "ERROR"));
    assert_eq!(answer.total, matches.len() as u64);
    let expected: Vec<RangeRecord> = matches[..50].iter().map(|r| answered(r, false)).collect();
    assert_eq!(answer.records, expected);
    assert_eq!(answer.next_line, Some(matches[50].line));

    fs::remove_file(path).unwrap();
}

#[test]
fn a_file_that_grows_is_answered_with_its_new_records() {
    let mut data = Vec::new();
    for second in 0..80 {
        writeln!(
            data,
            "2026-03-14 09:{:02}:{:02},000 INFO record {second} of the first part",
            15 + second / 60,
            second % 60
        )
        .unwrap();
    }
    let path = written("grows.log", &data);
    let store = Store::new();

    // The last minute of the file: from 09:15:20 on.
    let last_minute = limit(between(Some("09:15:20"), None), MAX_RECORDS);
    let answer = ask(&store, &path, &last_minute);
    assert_eq!(lines(&answer), (21..=80).collect::<Vec<u64>>());
    assert_eq!((answer.total, answer.interval.last_line), (60, Some(80)));

    let new = b"2026-03-14 09:16:20,000 INFO new one\n\
                2026-03-14 09:16:21,500 WARN new two\n  with a line under it\n\
                2026-03-14 09:16:23,000 INFO new three\n";
    append(&path, new);

    // The second answer has the new records.
    let answer = ask(&store, &path, &last_minute);
    assert_eq!(lines(&answer), (21..=82).chain([84]).collect::<Vec<u64>>());
    assert_eq!((answer.total, answer.interval.last_line), (63, Some(84)));
    let new_records = &answer.records[60..];
    assert_eq!(new_records[0].text, "2026-03-14 09:16:20,000 INFO new one");
    assert_eq!(new_records[1].time, "2026-03-14T09:16:21.500");
    assert_eq!(new_records[1].more_lines, Some(1));
    assert_eq!(new_records[2].line, 84);

    // The minute that is the last one now.
    let answer = ask(&store, &path, &between(Some("09:16:20"), None));
    assert_eq!(lines(&answer), [81, 82, 84]);
    // And `find_time` sees the same file.
    let options = FindTimeOptions {
        time: "09:16:22".to_owned(),
        context: Some(1),
        ..FindTimeOptions::default()
    };
    let found = find_time(&store, &path, &options).unwrap();
    assert_eq!(found.record.line, 84);
    assert_eq!(
        found
            .lines
            .iter()
            .map(|line| line.line)
            .collect::<Vec<u64>>(),
        [83, 84]
    );

    // A last line that is half written is a record, and is read again when it is whole.
    append(&path, b"2026-03-14 09:16:24,000 INFO ha");
    let answer = ask(&store, &path, &between(Some("09:16:24"), None));
    assert_eq!(answer.records[0].text, "2026-03-14 09:16:24,000 INFO ha");
    append(&path, b"lf and whole\n");
    let answer = ask(&store, &path, &between(Some("09:16:24"), None));
    assert_eq!(lines(&answer), [85]);
    assert_eq!(
        answer.records[0].text,
        "2026-03-14 09:16:24,000 INFO half and whole"
    );
    fs::remove_file(path).unwrap();
}

// ---------------------------------------------------------------------- the speed

/// The slowest and the median of some milliseconds.
fn slowest_and_median(mut millis: Vec<f64>) -> (f64, f64) {
    millis.sort_by(f64::total_cmp);
    (millis[millis.len() - 1], millis[millis.len() / 2])
}

/// Asks `target/bench/gen-1gb.log`, with its index in the store, for a hundred times and
/// for a hundred intervals of one second, and prints the milliseconds.
#[test]
#[ignore = "reads the 1 GB file of the benchmark"]
fn speed_of_find_time_and_read_time_range_on_the_1_gb_file() {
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
    let records = json_value(&facts, "records").parse::<u64>().unwrap();

    // The index is in the store before anything is measured.
    let store = Store::new();
    let start = Instant::now();
    let index = store
        .index(&path, &IndexOptions::default(), || false)
        .unwrap();
    println!("the index: {:.4} s", start.elapsed().as_secs_f64());
    assert_eq!(index.totals.records, records);
    let first = index.totals.first_record.as_ref().unwrap().time;
    let last = index.totals.last_record.as_ref().unwrap().time;
    let length = last.micros() - first.micros();

    // A hundred times, spread over the file. Two rounds: the first one brings the places
    // of the file into memory.
    for round in ["first", "second"] {
        let (mut at, mut ranges) = (Vec::new(), Vec::new());
        let (mut lines_read, mut records_read, mut bytes_read) = (0, 0, 0);
        for k in 0..100 {
            let time = first.plus_micros(length / 101 * (k + 1) + 137 * k);
            let options = FindTimeOptions {
                time: time.to_iso(false),
                ..FindTimeOptions::default()
            };
            let start = Instant::now();
            let answer = find_time(&store, &path, &options).unwrap();
            at.push(start.elapsed().as_secs_f64() * 1_000.0);
            assert_eq!(answer.lines.len(), 11);
            assert!(answer.offset_seconds.micros() >= 0);
            lines_read += answer.lines.len();

            // An interval of one second, with the default limits.
            let options = between(
                Some(&time.to_iso(false)),
                Some(&time.plus_micros(1_000_000).to_iso(false)),
            );
            let start = Instant::now();
            let answer = read_time_range(&store, &path, &options).unwrap();
            ranges.push(start.elapsed().as_secs_f64() * 1_000.0);
            assert_eq!(answer.total, answer.interval.records);
            assert_eq!(answer.returned, answer.total.min(50));
            records_read += answer.returned;
            bytes_read += answer.bytes_read;
        }
        let (slowest, median) = slowest_and_median(at);
        println!(
            "find_time, {round} round: slowest {slowest:.3} ms, median {median:.3} ms, \
             {lines_read} lines in the hundred"
        );
        let (slowest, median) = slowest_and_median(ranges);
        println!(
            "read_time_range, {round} round: slowest {slowest:.3} ms, median {median:.3} ms, \
             {records_read} records in the hundred, {} bytes read for one answer",
            bytes_read / 100
        );
    }
}
