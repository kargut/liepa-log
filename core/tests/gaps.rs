//! `find_gaps`: the longest gaps of an interval, against a naive calculation that holds
//! every record in memory, measures from the clock and sorts.

mod common;

use std::cmp::Reverse;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use common::{
    Facts, NaiveRecord, generated, json_keys, logs_with_a_family, naive_of, naive_records,
    options_of,
};
use liepa_log_core::{
    AnsweredRecord, DEFAULT_GAPS, Duration, Error, GAP_TEXT_CHARS, Gap, GapAfter, GapsOptions,
    GapsResult, IndexOptions, Interval, LINE_BUFFER_BYTES, LongestGaps, MAX_GAPS, Store, Time,
    answer_gaps, find_gaps, locate_interval, walk,
};

// ------------------------------------------------------------------ the helpers

/// A file of `testdata/`. The tests run in the folder of the crate, one folder below it,
/// and the path is written with `/` so that an answer is the same text on every system.
fn log(name: &str) -> PathBuf {
    PathBuf::from(format!("../testdata/{name}"))
}

/// Writes a file that a test made and returns its path. Every test names its own files.
fn written(name: &str, data: &[u8]) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("gaps");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    fs::write(&path, data).unwrap();
    path
}

/// The whole file, with nothing else.
fn all() -> GapsOptions {
    GapsOptions::default()
}

/// The options for an interval, with nothing else.
fn between(from: Option<&str>, to: Option<&str>) -> GapsOptions {
    GapsOptions {
        from: from.map(str::to_owned),
        to: to.map(str::to_owned),
        ..GapsOptions::default()
    }
}

fn limit(options: GapsOptions, limit: u64) -> GapsOptions {
    GapsOptions {
        limit: Some(limit),
        ..options
    }
}

fn min_seconds(options: GapsOptions, seconds: f64) -> GapsOptions {
    GapsOptions {
        min_seconds: Some(seconds),
        ..options
    }
}

/// A store with a checkpoint every 4 lines, so that a small file has many.
fn close_checkpoints() -> Store {
    Store::new().checkpoint_every(4)
}

fn ask(store: &Store, path: &Path, options: &GapsOptions) -> GapsResult {
    find_gaps(store, path, options)
        .unwrap_or_else(|error| panic!("{}: {options:?}: {error}", path.display()))
}

/// An answer, from a new store.
fn gaps(path: &Path, options: &GapsOptions) -> GapsResult {
    ask(&Store::new(), path, options)
}

/// The message of what is refused.
fn refused(path: &Path, options: &GapsOptions) -> String {
    match find_gaps(&Store::new(), path, options) {
        Ok(answer) => panic!("{options:?} was answered with {} gaps", answer.returned),
        Err(error) => error.to_string(),
    }
}

/// The gaps of an answer, each as its microseconds, the line of the record before it and
/// the line of the record after it.
fn lines(answer: &GapsResult) -> Vec<(i64, u64, u64)> {
    answer
        .gaps
        .iter()
        .map(|gap| (gap.seconds.micros(), gap.before.line, gap.after.line))
        .collect()
}

/// So many whole seconds as microseconds.
fn seconds(seconds: u64) -> i64 {
    seconds as i64 * 1_000_000
}

/// A gap by the naive calculation: its microseconds, the record that set the clock, and
/// the record whose gap it is.
type NaiveGap<'a> = (i64, &'a NaiveRecord, &'a NaiveRecord);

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

/// The gaps of some records that follow each other, by the naive calculation. Every gap is
/// held in memory. It is measured from the latest time of the records before it, and the
/// record before it is the last one that had that time. Then the gaps are sorted: the
/// longest first, and equal ones in the order of the file.
fn naive_gaps<'a>(records: &[&'a NaiveRecord]) -> Vec<NaiveGap<'a>> {
    let mut gaps = Vec::new();
    let Some((&first, rest)) = records.split_first() else {
        return gaps;
    };
    let mut clock = first;
    for &record in rest {
        let micros = (record.time.micros() - clock.time.micros()).max(0);
        gaps.push((micros, clock, record));
        if record.time >= clock.time {
            clock = record;
        }
    }
    // A sort that keeps equal ones in their order.
    gaps.sort_by_key(|&(micros, _, _)| Reverse(micros));
    gaps
}

/// A naive gap as an answer holds it, for a line before it that is short enough not to be
/// cut.
fn answered(gap: &NaiveGap<'_>, zoned: bool) -> Gap {
    let &(micros, before, after) = gap;
    let text = before.text();
    assert!(text.chars().count() <= GAP_TEXT_CHARS, "{text}");
    Gap {
        seconds: Duration::from_micros(micros),
        before: AnsweredRecord {
            line: before.line,
            time: before.time.to_iso(zoned),
            text,
            cut_bytes: None,
        },
        after: GapAfter {
            line: after.line,
            time: after.time.to_iso(zoned),
        },
    }
}

/// Checks an answer against the naive gaps of the records of its interval: the first
/// `most` of them are the gaps, and `total` counts all.
fn assert_gaps(answer: &GapsResult, inside: &[&NaiveRecord], most: u64, zoned: bool, what: &str) {
    let naive = naive_gaps(inside);
    let expected: Vec<Gap> = naive
        .iter()
        .take(most as usize)
        .map(|gap| answered(gap, zoned))
        .collect();
    assert_eq!(answer.gaps, expected, "{what}");
    let count = naive.len() as u64;
    assert_eq!(
        (answer.total, answer.returned, answer.truncated),
        (count, count.min(most), count > most),
        "{what}"
    );
    assert_eq!(answer.interval.records, inside.len() as u64, "{what}");
    assert_eq!(
        answer.interval.first_line,
        inside.first().map(|record| record.line),
        "{what}"
    );
    // The time of `after` minus the time of `before` is the gap, except for a record out
    // of order, whose gap is zero.
    for (gap, (_, before, after)) in answer.gaps.iter().zip(&naive) {
        let between = after.time.micros() - before.time.micros();
        assert_eq!(gap.seconds.micros(), between.max(0), "{what}");
    }
}

/// The note on so many records out of order, or no note for none.
fn late_note(late: usize) -> Vec<String> {
    match late {
        0 => Vec::new(),
        1 => vec![
            "1 record of the interval is earlier than a record before it. It counts at the \
             time of the latest record before it, with a gap of zero."
                .to_owned(),
        ],
        late => vec![format!(
            "{late} records of the interval are earlier than a record before them. Each \
             counts at the time of the latest record before it, with a gap of zero."
        )],
    }
}

/// How many records of an interval are out of order in it: the first one is not, whatever
/// stands above it.
fn late_in(inside: &[&NaiveRecord]) -> usize {
    inside.iter().skip(1).filter(|record| record.late).count()
}

// ------------------------------------------------------------------------ the JSON

/// The result for `testdata/datetime.log` with a `limit` of 2. This text fixes the names
/// and the order of the fields.
const DATETIME_JSON: &str = r#"{
  "file": "testdata/datetime.log",
  "time_format": "datetime@start",
  "interval": {
    "first_line": 1,
    "last_line": 50,
    "records": 50
  },
  "total": 49,
  "returned": 2,
  "truncated": true,
  "gaps": [
    {
      "seconds": 90.0,
      "before": {
        "line": 26,
        "time": "2026-03-14T09:16:09.617",
        "text": "2026-03-14 09:16:09,617 [worker-2] WARN  Lock on table payments still held, next check in 90 s"
      },
      "after": { "line": 27, "time": "2026-03-14T09:17:39.617" }
    },
    {
      "seconds": 8.805,
      "before": {
        "line": 23,
        "time": "2026-03-14T09:15:53.812",
        "text": "2026-03-14 09:15:53,812 [worker-1] INFO  Finished invoices-0313.csv: 2400 rows written, 0 rejected"
      },
      "after": { "line": 24, "time": "2026-03-14T09:16:02.617" }
    }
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

    let answer = gaps(&log("datetime.log"), &limit(all(), 2));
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
    // The seconds are written from whole microseconds, with their digits and no more.
    assert!(json.contains("\"seconds\": 90.0,"), "{json}");
    assert!(json.contains("\"seconds\": 8.805,"), "{json}");
}

#[test]
fn what_was_not_given_and_what_is_not_there_is_left_out_of_the_json() {
    // `min_seconds` and the two ends are written back as they were read.
    let options = min_seconds(between(Some("09:16"), Some("2026-03-14 09:18")), 30.0);
    let answer = gaps(&log("datetime.log"), &options);
    let json = serde_json::to_string_pretty(&answer).unwrap();
    assert_eq!(
        json_keys(&json),
        [
            "file",
            "time_format",
            "interval",
            "from",
            "to",
            "first_line",
            "last_line",
            "records",
            "min_seconds",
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
        ],
        "{json}"
    );
    assert!(json.contains("\"min_seconds\": 30.0,"), "{json}");
    assert!(
        json.contains("\"from\": \"2026-03-14T09:16:00\","),
        "{json}"
    );
    assert_eq!(answer.min_seconds, Some(Duration::from_micros(seconds(30))));
    assert_eq!(lines(&answer), [(seconds(90), 26, 27)]);

    // A minimum finer than a microsecond is written back as it was read.
    let answer = gaps(&log("datetime.log"), &min_seconds(all(), 0.000_000_6));
    assert_eq!(answer.min_seconds, Some(Duration::from_micros(1)));
    let answer = gaps(&log("datetime.log"), &min_seconds(all(), 0.0));
    assert_eq!(answer.min_seconds, Some(Duration::from_micros(0)));
    assert!(
        serde_json::to_string_pretty(&answer)
            .unwrap()
            .contains("\"min_seconds\": 0.0,")
    );

    // An interval with no record has no lines and no gaps.
    let answer = gaps(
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
            "gaps",
            "notes"
        ],
        "{json}"
    );
}

// ----------------------------------------------------------------- the sample logs

#[test]
fn the_longest_gap_of_the_five_easy_logs_is_the_one_of_their_facts() {
    for name in [
        "iso8601.log",
        "datetime.log",
        "syslog.log",
        "access.log",
        "epoch.log",
    ] {
        let facts = Facts::of(name);
        let options = GapsOptions {
            index: options_of(&facts),
            ..all()
        };
        for store in [Store::new(), close_checkpoints()] {
            let answer = ask(&store, &log(name), &options);
            let after_line = facts.number("gap_after_line");
            assert_eq!(
                lines(&answer)[0],
                (
                    seconds(facts.number("gap_seconds")),
                    after_line,
                    after_line + 1
                ),
                "{name}"
            );
            // The second is under 10 seconds.
            let second = answer.gaps[1].seconds.micros();
            assert!(second < seconds(10), "{name}: {second}");
            assert!(second > 0, "{name}");

            // Ten gaps when nobody names a number, and every gap is counted.
            assert_eq!((DEFAULT_GAPS, MAX_GAPS), (10, 100));
            let records = facts.number("records");
            assert_eq!(
                (answer.total, answer.returned, answer.truncated),
                (records - 1, 10, true),
                "{name}"
            );
            assert_eq!(answer.interval.records, records, "{name}");
            assert_eq!(answer.min_seconds, None);
        }
    }

    // The times of `access.log` have a zone: they end with `Z`, and the gap is 90 seconds.
    let answer = gaps(&log("access.log"), &limit(all(), 1));
    let gap = &answer.gaps[0];
    assert_eq!(gap.seconds, Duration::from_micros(seconds(90)));
    assert!(gap.before.time.ends_with('Z'), "{}", gap.before.time);
    assert!(gap.after.time.ends_with('Z'), "{}", gap.after.time);
    assert_eq!(answer.time_format, "access@bracket");
    assert_eq!(answer.notes, [] as [&str; 0]);

    // A syslog file has the note of `describe` on its year.
    let options = GapsOptions {
        index: options_of(&Facts::of("syslog.log")),
        ..all()
    };
    let answer = gaps(&log("syslog.log"), &options);
    assert_eq!(
        answer.notes,
        ["The timestamps have no year. The last record was given the year 2026, as asked."]
    );
    assert!(answer.gaps[0].before.time.starts_with("2026-03-14T"));
}

#[test]
fn the_45_seconds_of_two_days_log_lie_across_midnight() {
    let facts = Facts::of("two-days.log");
    let answer = gaps(&log("two-days.log"), &all());
    let after_line = facts.number("midnight_after_line");
    assert_eq!(after_line, facts.number("gap_after_line"));
    assert_eq!(
        lines(&answer)[0],
        (
            seconds(facts.number("gap_seconds")),
            after_line,
            after_line + 1
        )
    );
    // The two times of the gap are on two days.
    let gap = &answer.gaps[0];
    assert_eq!(gap.before.time, "2026-03-14T23:59:40");
    assert_eq!(gap.after.time, "2026-03-15T00:00:25");
    assert!(gap.before.time.starts_with(facts.text("first_day")));
    assert!(gap.after.time.starts_with(facts.text("last_day")));
    assert_eq!(
        gap.before.text,
        "2026-03-14 23:59:40 INFO Waiting for the day-end job to close the day"
    );
}

#[test]
fn the_late_burst_makes_no_gap_that_was_not_there() {
    let facts = Facts::of("late-burst.log");
    let path = log("late-burst.log");

    for store in [Store::new(), close_checkpoints()] {
        let answer = ask(&store, &path, &limit(all(), 100));
        // The longest gap is the silence that is real.
        let after_line = facts.number("gap_after_line");
        assert_eq!(
            lines(&answer)[0],
            (
                seconds(facts.number("gap_seconds")),
                after_line,
                after_line + 1
            )
        );
        // Every gap of the file is in the answer, and none is the one that a measure from
        // the record before would make.
        assert_eq!((answer.total, answer.returned), (23, 23));
        assert!(!answer.truncated);
        assert_eq!(facts.text("false_gap_seconds"), "29.250");
        assert!(
            answer
                .gaps
                .iter()
                .all(|gap| gap.seconds.micros() != 29_250_000)
        );
        assert!(
            answer
                .gaps
                .iter()
                .skip(1)
                .all(|gap| gap.seconds.micros() < seconds(5))
        );

        // The record after the burst is measured from the record above the burst, which
        // set the clock: one second.
        let burst = facts.numbers("out_of_order_lines");
        let after_the_burst = facts.number("false_gap_after_line") + 1;
        let gap = answer
            .gaps
            .iter()
            .find(|gap| gap.after.line == after_the_burst)
            .unwrap();
        assert_eq!(gap.seconds.micros(), seconds(1));
        assert_eq!(gap.before.line, burst[0] - 1);
        assert_eq!(
            (gap.before.time.as_str(), gap.after.time.as_str()),
            ("2026-03-14T09:15:44.750Z", "2026-03-14T09:15:45.750Z")
        );
        assert!(
            gap.before
                .text
                .ends_with("Request 708 GET /prices took 43 ms")
        );

        // The six records of the burst have a gap of zero, each from that same record, and
        // they are the last gaps of the answer, in the order of the file.
        let zero: Vec<(i64, u64, u64)> = lines(&answer)[17..].to_vec();
        let expected: Vec<(i64, u64, u64)> =
            burst.iter().map(|&line| (0, burst[0] - 1, line)).collect();
        assert_eq!(zero, expected);
        assert_eq!(answer.notes, late_note(6));
        assert_eq!(facts.number("out_of_order"), 6);
    }
}

#[test]
fn every_log_with_a_family_has_the_gaps_of_the_naive_calculation() {
    let mut checked = 0;
    for (name, facts) in logs_with_a_family() {
        let naive = naive_of(&name);
        let inside = naive_range(&naive, None, None);
        let zoned = facts.text("first_time_iso").ends_with('Z');
        let options = GapsOptions {
            index: options_of(&facts),
            ..limit(all(), MAX_GAPS)
        };

        for store in [Store::new(), close_checkpoints()] {
            let answer = ask(&store, &log(&name), &options);
            assert_gaps(&answer, &inside, MAX_GAPS, zoned, &name);
            assert_eq!(answer.total, facts.number("records") - 1, "{name}");
            assert_eq!(
                answer.interval.last_line,
                Some(facts.number("lines")),
                "{name}"
            );
            // The notes: the year of a syslog file first, then the records out of order.
            let late = late_in(&inside);
            assert_eq!(
                late as u64,
                facts
                    .get("out_of_order")
                    .map_or(0, |_| facts.number("out_of_order")),
                "{name}"
            );
            let gap_notes: Vec<&String> = answer
                .notes
                .iter()
                .filter(|note| !note.starts_with("The timestamps have no year."))
                .collect();
            assert_eq!(
                gap_notes,
                late_note(late).iter().collect::<Vec<_>>(),
                "{name}"
            );
            assert_eq!(
                answer.notes.len() - gap_notes.len(),
                usize::from(facts.text("family") == "syslog"),
                "{name}"
            );

            // The ten longest, and the longest alone, are the first of the same order.
            let ten = ask(
                &store,
                &log(&name),
                &GapsOptions {
                    limit: None,
                    ..options.clone()
                },
            );
            assert_gaps(&ten, &inside, DEFAULT_GAPS, zoned, &name);
            let one = ask(&store, &log(&name), &limit(options.clone(), 1));
            assert_gaps(&one, &inside, 1, zoned, &name);
        }
        checked += 1;
    }
    assert!(checked >= 20, "{checked} logs");
}

#[test]
fn records_out_of_order_count_at_the_clock_and_a_note_says_so() {
    let facts = Facts::of("out-of-order.log");
    let path = log("out-of-order.log");
    let naive = naive_of("out-of-order.log");
    assert_eq!(facts.numbers("out_of_order_lines"), [6, 11, 17]);

    let answer = gaps(&path, &limit(all(), 100));
    assert_eq!(
        answer.notes,
        [
            "3 records of the interval are earlier than a record before them. Each counts at \
             the time of the latest record before it, with a gap of zero."
        ]
    );
    // A late record has a gap of zero from the record above it, and the record after it is
    // measured from that same record.
    let gap_of = |line: u64| {
        let gap = answer.gaps.iter().find(|gap| gap.after.line == line);
        let gap = gap.unwrap();
        (gap.seconds.micros(), gap.before.line)
    };
    assert_eq!(gap_of(6), (0, 5));
    assert_eq!(gap_of(7), (1_192_000, 5));
    assert_eq!(gap_of(11), (0, 10));
    assert_eq!(gap_of(12), (349_000, 10));
    assert_eq!(gap_of(17), (0, 16));
    assert_eq!(gap_of(18), (1_681_000, 16));

    // Every pair of records as the ends: the naive gaps of the records between them, and a
    // note that counts the late ones among them.
    for store in [Store::new(), close_checkpoints()] {
        let mut one_late = 0;
        for from in &naive {
            for to in &naive {
                if to.time <= from.time {
                    continue;
                }
                let options = limit(
                    between(Some(&from.time.to_iso(true)), Some(&to.time.to_iso(true))),
                    100,
                );
                let answer = ask(&store, &path, &options);
                let inside = naive_range(&naive, Some(from.time), Some(to.time));
                let what = format!("{} to {}", from.line, to.line);
                assert_gaps(&answer, &inside, 100, true, &what);

                let mut notes = late_note(late_in(&inside));
                match inside.len() {
                    0 => notes.push(
                        "The interval holds no record. The file covers \
                         2026-03-14T09:15:05.100Z to 2026-03-14T09:15:21.300Z."
                            .to_owned(),
                    ),
                    1 => notes.push("The interval holds one record, so it has no gap.".to_owned()),
                    _ => {}
                }
                assert_eq!(answer.notes, notes, "{what}");
                one_late += usize::from(late_in(&inside) == 1);
            }
        }
        assert!(one_late > 10, "{one_late} intervals with one late record");
    }

    // One late record: from line 7 to line 13, which is outside.
    let answer = gaps(
        &path,
        &between(
            Some("2026-03-14T09:15:09.004Z"),
            Some("2026-03-14T09:15:14.062Z"),
        ),
    );
    assert_eq!(
        (answer.interval.first_line, answer.interval.last_line),
        (Some(7), Some(12))
    );
    assert_eq!(
        answer.notes,
        [
            "1 record of the interval is earlier than a record before it. It counts at the \
             time of the latest record before it, with a gap of zero."
        ]
    );
}

// ------------------------------------------------------------------- equal gaps

#[test]
fn of_two_equal_gaps_the_earlier_in_the_file_is_first() {
    let path = log("crlf.log");
    // Two gaps of 30.001 seconds: after line 12, and after line 19.
    let answer = gaps(&path, &limit(all(), 3));
    assert_eq!(
        lines(&answer),
        [
            (30_001_000, 12, 13),
            (30_001_000, 19, 20),
            (21_315_000, 11, 12)
        ]
    );
    // The line end is no part of the text.
    assert_eq!(
        answer.gaps[0].before.text,
        "2026-03-14T09:16:01.330Z WARN label-service Printer LP-2 still out of paper after 30 s"
    );
    assert_eq!(answer.gaps[0].before.cut_bytes, None);

    // With a `limit` of 1, the earlier one is the one that stays.
    let answer = gaps(&path, &limit(all(), 1));
    assert_eq!(lines(&answer), [(30_001_000, 12, 13)]);
    assert_eq!((answer.total, answer.truncated), (19, true));
    // With a `limit` of 2, both.
    let answer = gaps(&path, &limit(all(), 2));
    assert_eq!(lines(&answer), [(30_001_000, 12, 13), (30_001_000, 19, 20)]);
    // And a minimum that only the two reach.
    let answer = gaps(&path, &min_seconds(all(), 30.001));
    assert_eq!(lines(&answer), [(30_001_000, 12, 13), (30_001_000, 19, 20)]);
    assert_eq!((answer.total, answer.truncated), (2, false));
}

#[test]
fn of_eleven_equal_gaps_and_a_limit_of_ten_the_last_one_goes() {
    // Twelve records, five seconds from one to the next.
    let mut data = Vec::new();
    for record in 0..12 {
        writeln!(
            data,
            "2026-03-14 09:15:{:02},000 INFO record {record} of twelve",
            record * 5
        )
        .unwrap();
    }
    let path = written("eleven-equal.log", &data);

    let eleven: Vec<(i64, u64, u64)> = (1..=11).map(|line| (seconds(5), line, line + 1)).collect();
    for options in [all(), limit(all(), 10)] {
        let answer = gaps(&path, &options);
        assert_eq!(lines(&answer), eleven[..10]);
        assert_eq!(
            (answer.total, answer.returned, answer.truncated),
            (11, 10, true)
        );
    }
    let answer = gaps(&path, &limit(all(), 11));
    assert_eq!(lines(&answer), eleven);
    assert!(!answer.truncated);
    let answer = gaps(&path, &limit(all(), 3));
    assert_eq!(lines(&answer), eleven[..3]);

    // A longer gap at the end is first, and puts out the last of the equal ones.
    let mut longer = data.clone();
    longer.extend_from_slice(b"2026-03-14 09:16:01,000 INFO one more, six seconds later\n");
    let path = written("eleven-equal-and-one.log", &longer);
    let answer = gaps(&path, &all());
    let mut expected = vec![(seconds(6), 12, 13)];
    expected.extend_from_slice(&eleven[..9]);
    assert_eq!(lines(&answer), expected);
    assert_eq!((answer.total, answer.returned), (12, 10));
}

// ------------------------------------------------------------------ the minimum

#[test]
fn min_seconds_keeps_the_gaps_that_are_at_least_that_long() {
    let path = log("datetime.log");
    let naive = naive_of("datetime.log");
    let inside = naive_range(&naive, None, None);
    let all_gaps = naive_gaps(&inside);
    assert_eq!(all_gaps.len(), 49);

    // Without a minimum, `total` is every gap: one fewer than the records.
    let answer = gaps(&path, &all());
    assert_eq!((answer.total, answer.interval.records), (49, 50));

    // 30 seconds: the one gap of 90.
    let answer = gaps(&path, &min_seconds(all(), 30.0));
    assert_eq!(lines(&answer), [(seconds(90), 26, 27)]);
    assert_eq!(
        (answer.total, answer.returned, answer.truncated),
        (1, 1, false)
    );
    // 90 seconds: at least that long, so it is still there.
    let answer = gaps(&path, &min_seconds(all(), 90.0));
    assert_eq!(lines(&answer), [(seconds(90), 26, 27)]);
    assert_eq!(answer.total, 1);
    // One microsecond more, and no gap is.
    let answer = gaps(&path, &min_seconds(all(), 90.000_001));
    assert_eq!(answer.gaps, []);
    assert_eq!(
        (answer.total, answer.returned, answer.truncated),
        (0, 0, false)
    );
    assert_eq!(
        answer.min_seconds,
        Some(Duration::from_micros(seconds(90) + 1))
    );
    // Nothing is odd about the file or the interval, so there is no note.
    assert_eq!(answer.notes, [] as [&str; 0]);
    assert_eq!(answer.interval.records, 50);

    // 0: every gap.
    let answer = gaps(&path, &limit(min_seconds(all(), 0.0), 100));
    assert_gaps(&answer, &inside, 100, false, "a minimum of 0");
    assert_eq!(answer.total, 49);

    // 0.5: the gaps of at least 500,000 microseconds.
    let half: Vec<&NaiveGap<'_>> = all_gaps
        .iter()
        .filter(|(micros, _, _)| *micros >= 500_000)
        .collect();
    assert!(half.len() > 10 && half.len() < 49, "{}", half.len());
    let answer = gaps(&path, &limit(min_seconds(all(), 0.5), 100));
    let expected: Vec<Gap> = half.iter().map(|gap| answered(gap, false)).collect();
    assert_eq!(answer.gaps, expected);
    assert_eq!(answer.total, half.len() as u64);
    assert!(
        answer
            .gaps
            .iter()
            .all(|gap| gap.seconds.micros() >= 500_000)
    );

    // `total` counts the gaps of at least the minimum, whatever the limit is.
    let answer = gaps(&path, &limit(min_seconds(all(), 0.5), 3));
    assert_eq!(answer.gaps, expected[..3]);
    assert_eq!(
        (answer.total, answer.returned, answer.truncated),
        (half.len() as u64, 3, true)
    );

    // Every length of a gap of the file as the minimum: that gap is in, and the count is
    // the naive one.
    for (micros, _, _) in &all_gaps {
        let at_least = all_gaps.iter().filter(|(other, _, _)| other >= micros);
        let answer = gaps(
            &path,
            &limit(min_seconds(all(), *micros as f64 / 1_000_000.0), 100),
        );
        assert_eq!(answer.total, at_least.count() as u64, "{micros}");
        assert_eq!(
            answer.gaps.last().unwrap().seconds.micros(),
            *micros,
            "{micros}"
        );
    }
}

// ----------------------------------------------------------------- the interval

#[test]
fn the_gaps_of_an_interval_are_between_two_records_that_are_both_in_it() {
    let path = log("datetime.log");
    let naive = naive_of("datetime.log");
    let after_the_silence = naive[26].time;
    assert_eq!(after_the_silence.to_iso(false), "2026-03-14T09:17:39.617");

    for store in [Store::new(), close_checkpoints()] {
        // From the record after the 90 seconds to the end: the 90 seconds are not a gap of
        // these records.
        let from_there = limit(between(Some("09:17:39.617"), None), 100);
        let answer = ask(&store, &path, &from_there);
        let inside = naive_range(&naive, Some(after_the_silence), None);
        assert_eq!(inside.len(), 24);
        assert_gaps(&answer, &inside, 100, false, "from the record after");
        assert_eq!(answer.total, 23);
        assert!(answer.gaps.iter().all(|gap| gap.before.line >= 27));
        assert!(
            answer
                .gaps
                .iter()
                .all(|gap| gap.seconds.micros() < seconds(10))
        );
        assert_eq!(
            answer.interval.from.as_deref(),
            Some("2026-03-14T09:17:39.617")
        );

        // An interval that starts inside the 90 seconds holds the same records, and its
        // first record has no gap.
        let inside_the_silence = limit(between(Some("09:16:30"), None), 100);
        let started_inside = ask(&store, &path, &inside_the_silence);
        assert_eq!(started_inside.gaps, answer.gaps);
        assert_eq!(started_inside.total, 23);
        assert_eq!(started_inside.interval.first_line, Some(27));
        assert!(started_inside.gaps.iter().all(|gap| gap.after.line > 27));

        // An interval that ends inside them does not hold the gap either.
        let answer = ask(&store, &path, &limit(between(None, Some("09:17")), 100));
        let inside = naive_range(&naive, None, Some(naive[26].time));
        assert_eq!(inside.len(), 26);
        assert_gaps(&answer, &inside, 100, false, "to inside the silence");
        assert_eq!(lines(&answer)[0], (8_805_000, 23, 24));

        // The two records at its sides as the whole interval: the one gap.
        let around = between(Some("09:16:09.617"), Some("09:17:39.618"));
        let answer = ask(&store, &path, &around);
        assert_eq!(lines(&answer), [(seconds(90), 26, 27)]);
        assert_eq!((answer.total, answer.interval.records), (1, 2));

        // Every pair of records as the ends.
        for from in naive.iter().step_by(3) {
            for to in naive.iter().step_by(4) {
                if to.time <= from.time {
                    continue;
                }
                let options = limit(
                    between(Some(&from.time.to_iso(false)), Some(&to.time.to_iso(false))),
                    100,
                );
                let answer = ask(&store, &path, &options);
                let inside = naive_range(&naive, Some(from.time), Some(to.time));
                let what = format!("{} to {}", from.line, to.line);
                assert_gaps(&answer, &inside, 100, false, &what);
            }
        }
    }
}

#[test]
fn the_record_before_a_gap_is_named_by_its_first_line() {
    let facts = Facts::of("stacktrace.log");
    let path = log("stacktrace.log");
    let record_lines = facts.numbers("record_lines");
    let naive = naive_of("stacktrace.log");

    for store in [Store::new(), close_checkpoints()] {
        let answer = ask(&store, &path, &limit(all(), 100));
        assert_eq!(answer.total, 11);
        // Every end of a gap is the first line of a record, and the text is that line.
        for gap in &answer.gaps {
            assert!(record_lines.contains(&gap.before.line), "{gap:?}");
            assert!(record_lines.contains(&gap.after.line), "{gap:?}");
            let record = naive.iter().find(|r| r.line == gap.before.line).unwrap();
            assert_eq!(gap.before.text, record.text());
        }

        // The longest gap: the silence before the record with the longest stack trace.
        assert_eq!(lines(&answer)[0], (88_992_000, 19, 20));
        assert_eq!(
            answer.gaps[0].before.text,
            "2026-03-14 09:15:06,520 [worker-1] INFO  Reading invoices.csv: 1500 rows"
        );

        // The second: the record before it has nine lines of a stack trace under it. The
        // gap names its first line, and not the line right above the next record.
        assert_eq!(lines(&answer)[1], (5_149_000, 20, 30));
        assert_eq!(
            answer.gaps[1].before.text,
            "2026-03-14 09:16:35,512 [worker-1] ERROR Could not save batch 3 of invoices.csv: \
             StoreError: no connection in the pool"
        );
        assert_eq!(facts.number("longest_record_lines"), 10);

        // The line of the trace that has a time in it is no record, and ends no gap.
        let trap = facts.number("trap_line");
        assert!(
            answer
                .gaps
                .iter()
                .all(|gap| gap.before.line != trap && gap.after.line != trap)
        );
        // The lines before the first record are in no interval.
        assert_eq!(
            (answer.interval.first_line, answer.interval.last_line),
            (Some(3), Some(31))
        );
    }
}

#[test]
fn one_record_and_none_have_no_gap_and_a_note_says_why() {
    let path = log("datetime.log");
    let one = "The interval holds one record, so it has no gap.";
    let none = "The interval holds no record. The file covers 2026-03-14T09:15:01.207 to \
                2026-03-14T09:18:25.649.";

    for (from, to, records, note) in [
        // The record before the 90 seconds, alone.
        (Some("09:16:09.617"), Some("09:17:39.617"), 1, one),
        // The last record of the file, alone.
        (Some("09:18:25.649"), None, 1, one),
        // The first one.
        (None, Some("09:15:01.208"), 1, one),
        // Inside the 90 seconds, after the last record, and before the first.
        (Some("09:16:20"), Some("09:17:30"), 0, none),
        (Some("09:18:25.650"), None, 0, none),
        (None, Some("09:15:01.207"), 0, none),
    ] {
        for options in [
            between(from, to),
            limit(between(from, to), 100),
            min_seconds(between(from, to), 1.0),
        ] {
            let answer = gaps(&path, &options);
            assert_eq!(answer.gaps, [], "{from:?} to {to:?}");
            assert_eq!(
                (answer.total, answer.returned, answer.truncated),
                (0, 0, false),
                "{from:?} to {to:?}"
            );
            assert_eq!(answer.interval.records, records, "{from:?} to {to:?}");
            assert_eq!(answer.notes, [note], "{from:?} to {to:?}");
        }
    }

    // A file of one record.
    let path = written(
        "one-record.log",
        b"started by hand\n2026-03-14 09:15:01,000 INFO The only record\n  with a line under it\n",
    );
    // One line of three is too few for detection, so the caller names the format.
    let options = GapsOptions {
        index: IndexOptions {
            time_format: Some("datetime@start".parse().unwrap()),
            year: None,
        },
        ..all()
    };
    let answer = gaps(&path, &options);
    assert_eq!((answer.gaps.len(), answer.total), (0, 0));
    assert_eq!(
        (
            answer.interval.first_line,
            answer.interval.last_line,
            answer.interval.records
        ),
        (Some(2), Some(3), 1)
    );
    assert_eq!(answer.notes, [one]);

    // Two records have one gap, and no note.
    let path = written(
        "two-records.log",
        b"2026-03-14 09:15:01,000 INFO The first\n2026-03-14 09:15:03,500 INFO The second\n",
    );
    let answer = gaps(&path, &all());
    assert_eq!(lines(&answer), [(2_500_000, 1, 2)]);
    assert_eq!((answer.total, answer.truncated), (1, false));
    assert_eq!(answer.notes, [] as [&str; 0]);

    // The zone that an end was read in comes first, and the note of the interval last.
    let answer = gaps(&log("iso-offset.log"), &between(Some("12:00"), None));
    assert_eq!(
        answer.notes,
        [
            "A time without a zone was read in the zone of the file, +02:00.",
            "The interval holds no record. The file covers 2026-03-14T09:15:02.123456Z to \
             2026-03-14T09:15:10.000109Z."
        ]
    );
}

// ------------------------------------------------------------------- the texts

#[test]
fn the_text_before_a_gap_is_cut_after_200_characters() {
    assert_eq!(GAP_TEXT_CHARS, 200);
    let start = "2026-03-14 09:15:01,000 INFO ";
    let long = format!("{start}{}", "ā".repeat(3_000));
    let exact = format!("{start}{}", "x".repeat(200 - start.len()));
    let one_more = format!("{exact}y");
    // Longer than the buffer of the line reader, which hands on its first bytes only.
    let huge = format!("{start}{}", "z".repeat(LINE_BUFFER_BYTES + 5_000));
    // An invalid byte is one character, and the 200 end inside the invalid ones.
    let mut invalid = format!("{start}{}", "€".repeat(150)).into_bytes();
    invalid.extend_from_slice(&[0xFF; 100]);

    // 3,000 characters of two bytes: the text has 200 characters, and `cut_bytes` says how
    // many bytes of the line are missing.
    let long_text = format!("{start}{}", "ā".repeat(200 - start.len()));
    assert_eq!(long.len(), start.len() + 6_000);
    let long_cut = (long.len() - long_text.len()) as u64;
    assert_eq!(long_cut, 6_000 - 2 * (200 - start.len() as u64));

    for (name, line, text, cut) in [
        ("long", long.as_bytes(), long_text, Some(long_cut)),
        // A line of exactly 200 characters is not cut, and one more character is one byte.
        ("exact", exact.as_bytes(), exact.clone(), None),
        ("one-more", one_more.as_bytes(), exact.clone(), Some(1)),
        (
            "huge",
            huge.as_bytes(),
            huge[..200].to_owned(),
            Some(huge.len() as u64 - 200),
        ),
        (
            "invalid",
            &invalid[..],
            format!("{start}{}{}", "€".repeat(150), "\u{FFFD}".repeat(21)),
            Some(79),
        ),
    ] {
        // The line end is no part of the line: `\n` and `\r\n` leave out the same bytes.
        for line_end in ["\n", "\r\n"] {
            let mut data = line.to_vec();
            data.extend_from_slice(line_end.as_bytes());
            data.extend_from_slice(b"2026-03-14 09:15:31,000 INFO Half a minute later\n");
            let path = written(&format!("long-line-{name}.log"), &data);
            for store in [Store::new(), close_checkpoints()] {
                let answer = ask(&store, &path, &all());
                assert_eq!(lines(&answer), [(seconds(30), 1, 2)], "{name}");
                let before = &answer.gaps[0].before;
                assert_eq!(before.text, text, "{name}");
                assert_eq!(before.text.chars().count(), 200, "{name}");
                assert_eq!(before.cut_bytes, cut, "{name}");
                assert_eq!(answer.gaps[0].after.time, "2026-03-14T09:15:31");
            }
            fs::remove_file(path).unwrap();
        }
    }
}

#[test]
fn a_file_that_got_shorter_after_the_walk_is_the_error_of_read_lines() {
    let mut data = Vec::new();
    for second in 0..20 {
        writeln!(
            data,
            "2026-03-14 09:15:{second:02},000 INFO record {second}"
        )
        .unwrap();
    }
    let kept_bytes = data.len();
    data.extend_from_slice(b"2026-03-14 09:20:00,000 INFO The record before the long gap\n");
    data.extend_from_slice(b"2026-03-14 09:30:00,000 INFO Ten minutes later\n");
    let path = written("shorter.log", &data);

    // The walk, and the read of the texts after it, as `find_gaps` does the two.
    let store = Store::new();
    let index = store
        .index(&path, &IndexOptions::default(), || false)
        .unwrap();
    let span = locate_interval(&path, &index, &Interval::default())
        .unwrap()
        .unwrap();
    let mut longest = LongestGaps::new(3, 0);
    walk(&path, &index, &span, || false, &mut longest).unwrap();
    assert_eq!((longest.total(), longest.out_of_order()), (21, 0));
    let kept = longest.gaps();
    assert_eq!(kept.len(), 3);
    assert_eq!(
        (kept[0].micros, kept[0].before.line, kept[0].after.line),
        (seconds(600), 21, 22)
    );
    assert_eq!(kept[0].before.offset, kept_bytes as u64);
    assert_eq!(kept[0].after.offset, kept_bytes as u64 + 60);

    let answered = answer_gaps(&path, &index, kept).unwrap();
    assert_eq!(answered, ask(&store, &path, &limit(all(), 3)).gaps);
    assert_eq!(
        answered[0].before.text,
        "2026-03-14 09:20:00,000 INFO The record before the long gap"
    );
    // No gap, no read: the file is not opened.
    assert_eq!(
        answer_gaps(Path::new("no-such.log"), &index, &[]).unwrap(),
        []
    );

    // The file ends inside the line before the longest gap now, and the index is the old
    // one.
    fs::write(&path, &data[..kept_bytes + 10]).unwrap();
    let error = answer_gaps(&path, &index, kept).unwrap_err();
    assert!(matches!(error, Error::Changed(_)), "{error:?}");
    assert_eq!(
        error.to_string(),
        format!("{} changed while it was read. Ask again", path.display())
    );
    // And before it.
    fs::write(&path, &data[..kept_bytes - 10]).unwrap();
    let error = answer_gaps(&path, &index, kept).unwrap_err();
    assert!(matches!(error, Error::Changed(_)), "{error:?}");
    // A question that asks the store sees the new file.
    let answer = ask(&store, &path, &all());
    assert_eq!(answer.interval.records, 20);
    fs::remove_file(path).unwrap();
}

#[test]
fn a_file_that_grows_is_answered_with_its_new_gap() {
    let mut data = Vec::new();
    for second in 0..30 {
        writeln!(
            data,
            "2026-03-14 09:15:{second:02},000 INFO record {second}"
        )
        .unwrap();
    }
    let path = written("grows.log", &data);
    let store = Store::new();
    let answer = ask(&store, &path, &all());
    assert_eq!((answer.total, lines(&answer)[0]), (29, (seconds(1), 1, 2)));

    let mut file = OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(b"2026-03-14 09:20:29,000 INFO Back after five minutes\n")
        .unwrap();
    drop(file);
    let answer = ask(&store, &path, &all());
    assert_eq!(
        (answer.total, lines(&answer)[0]),
        (30, (seconds(300), 30, 31))
    );
    assert_eq!(answer.interval.last_line, Some(31));
    fs::remove_file(path).unwrap();
}

// -------------------------------------------------------------------- the errors

#[test]
fn a_file_without_timestamps_says_why_it_cannot_answer() {
    let without = "../testdata/no-timestamps.txt has no timestamps that liepa-log found, so it \
                   has no times to ask for. Pass a time format, or read the file by lines";
    let path = log("no-timestamps.txt");
    assert_eq!(refused(&path, &all()), without);
    assert_eq!(refused(&path, &between(Some("09:16"), None)), without);
    assert_eq!(refused(&path, &min_seconds(limit(all(), 3), 1.0)), without);

    // A format that no line has.
    let options = GapsOptions {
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

#[test]
fn every_wrong_option_has_its_message() {
    let path = log("datetime.log");
    for (options, message) in [
        (limit(all(), 0), "limit is 0. Pass a number from 1 to 100"),
        (
            limit(all(), 101),
            "limit is 101. Pass a number from 1 to 100",
        ),
        (
            min_seconds(all(), -1.0),
            "min_seconds is -1. Pass a number of seconds, 0 or more",
        ),
        (
            min_seconds(all(), -0.5),
            "min_seconds is -0.5. Pass a number of seconds, 0 or more",
        ),
        (
            min_seconds(all(), f64::NAN),
            "min_seconds is NaN. Pass a number of seconds, 0 or more",
        ),
        (
            min_seconds(all(), f64::INFINITY),
            "min_seconds is inf. Pass a number of seconds, 0 or more",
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
            between(None, Some("2026-03-14T09:16:00Z")),
            "\"2026-03-14T09:16:00Z\" has a zone, and the times of the file have none. Write \
             the time without a zone",
        ),
        (
            between(Some("09:17"), Some("09:16")),
            "to is 2026-03-14T09:16:00, and from is 2026-03-14T09:17:00. Pass a to that is later \
             than from, or leave one of them out",
        ),
    ] {
        assert_eq!(refused(&path, &options), message);
    }

    // The limits themselves are taken.
    assert_eq!(gaps(&path, &limit(all(), 1)).returned, 1);
    assert_eq!(gaps(&path, &limit(all(), 100)).returned, 49);

    // `limit` and `min_seconds` are checked before the file is opened.
    let nowhere = Path::new("no-such.log");
    let error = find_gaps(&Store::new(), nowhere, &limit(all(), 0));
    assert!(matches!(error, Err(Error::OutOfRange { .. })), "{error:?}");
    let error = find_gaps(&Store::new(), nowhere, &min_seconds(all(), -1.0));
    assert!(matches!(error, Err(Error::MinSeconds(_))), "{error:?}");
    let error = find_gaps(&Store::new(), nowhere, &all());
    assert!(matches!(error, Err(Error::NotFound(_))), "{error:?}");

    // A time of day in a file of two days.
    assert_eq!(
        refused(&log("two-days.log"), &between(Some("23:59"), None)),
        "\"23:59\" has no date, and the file covers 2026-03-14 to 2026-03-15. Write the date \
         too, as in 2026-03-14T23:59"
    );
}

// --------------------------------------------------------------- the planted gaps

/// The planted gaps of a generated log in the order of an answer: the longest first. Each
/// is its microseconds, the line of the record before it and the line of the record after
/// it.
fn planted(gaps: &[(u64, u64, u64)]) -> Vec<(i64, u64, u64)> {
    let mut planted: Vec<(i64, u64, u64)> = gaps
        .iter()
        .map(|&(after_line, next_line, length)| (seconds(length), after_line, next_line))
        .collect();
    planted.sort_by_key(|&(micros, _, _)| Reverse(micros));
    planted
}

#[test]
fn the_five_longest_gaps_of_a_generated_log_are_the_planted_ones() {
    for seed in [5, 23, 1_907] {
        let (data, facts) = generated(4 * 1024 * 1024, seed);
        let path = written(&format!("planted-{seed}.log"), &data);
        let planted_gaps: Vec<(u64, u64, u64)> = facts
            .gaps
            .iter()
            .map(|gap| (gap.after_line, gap.next_line, gap.seconds))
            .collect();
        let expected = planted(&planted_gaps);
        assert_eq!(expected.len(), 5, "seed {seed}");
        // Their order is 120, 90, 60, 45 and 30 seconds, which is not the order of the
        // file.
        let lengths: Vec<i64> = expected.iter().map(|gap| gap.0).collect();
        assert_eq!(lengths, [120, 90, 60, 45, 30].map(seconds), "seed {seed}");
        assert!(!expected.is_sorted_by_key(|gap| gap.1), "seed {seed}");

        let store = Store::new();
        // The five longest gaps are the five of the facts.
        let answer = ask(&store, &path, &limit(all(), 5));
        assert_eq!(lines(&answer), expected, "seed {seed}");
        assert_eq!(answer.total, facts.records - 1, "seed {seed}");
        assert_eq!(answer.interval.records, facts.records, "seed {seed}");
        assert_eq!(answer.notes, [] as [&str; 0], "seed {seed}");
        // The text is the line before the gap, and the two times are the gap apart.
        let format = store
            .index(&path, &IndexOptions::default(), || false)
            .unwrap()
            .detection
            .format
            .unwrap();
        let naive = naive_records(&data, format, None);
        assert_eq!(naive.len() as u64, facts.records);
        let inside = naive_range(&naive, None, None);
        assert_gaps(&answer, &inside, 5, false, &format!("seed {seed}"));

        // `total` with a `min_seconds` of 1 is 5.
        let answer = ask(&store, &path, &min_seconds(all(), 1.0));
        assert_eq!(lines(&answer), expected, "seed {seed}");
        assert_eq!(
            (answer.total, answer.returned, answer.truncated),
            (5, 5, false),
            "seed {seed}"
        );

        // The sixth gap is 0.04 seconds or less.
        let answer = ask(&store, &path, &limit(all(), 6));
        assert_eq!(lines(&answer)[..5], expected, "seed {seed}");
        let sixth = answer.gaps[5].seconds.micros();
        assert!(sixth <= 40_000 && sixth > 0, "seed {seed}: {sixth}");
        assert_gaps(&answer, &inside, 6, false, &format!("seed {seed}"));

        // An interval between the first planted gap and the last one holds the three in
        // the middle.
        let by_place: Vec<&NaiveRecord> = planted_gaps
            .iter()
            .map(|&(_, next_line, _)| naive.iter().find(|r| r.line == next_line).unwrap())
            .collect();
        let (from, to) = (by_place[0].time, by_place[4].time);
        let middle = limit(
            between(Some(&from.to_iso(false)), Some(&to.to_iso(false))),
            4,
        );
        let answer = ask(&store, &path, &middle);
        assert_eq!(lines(&answer)[..3], planted(&planted_gaps[1..4]));
        assert_gaps(
            &answer,
            &naive_range(&naive, Some(from), Some(to)),
            4,
            false,
            &format!("seed {seed}, the middle"),
        );
        fs::remove_file(path).unwrap();
    }
}

// ---------------------------------------------------------------------- the speed

/// Asks for the gaps of all of `target/bench/gen-1gb.log` five times, with its index in the
/// store, and compares the five longest with the facts of the file. Prints the seconds of
/// each run, to stand beside the walk alone in `docs/scan-benchmark.md`.
#[test]
#[ignore = "reads the 1 GB file of the benchmark"]
fn speed_of_find_gaps_on_the_1_gb_file() {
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

    let mut times = Vec::new();
    for run in 1..=5 {
        let start = Instant::now();
        let answer = find_gaps(&store, &path, &all()).unwrap();
        let elapsed = start.elapsed().as_secs_f64();
        println!("find_gaps {run}: {elapsed:.4} s");
        times.push(elapsed);

        assert_eq!(lines(&answer)[..5], expected);
        assert_eq!((answer.total, answer.returned), (records - 1, 10));
        assert_eq!(answer.interval.records, records);
        // Every other gap of a generated log is 40 milliseconds or less.
        assert!(answer.gaps[5].seconds.micros() <= 40_000);
        if run == 5 {
            for gap in &answer.gaps[..5] {
                println!(
                    "{:>5} s after line {} ({}), to line {} ({})",
                    gap.seconds.micros() / 1_000_000,
                    gap.before.line,
                    gap.before.time,
                    gap.after.line,
                    gap.after.time
                );
            }
        }
    }
    times.sort_by(f64::total_cmp);
    println!(
        "find_gaps: minimum {:.4} s, median {:.4} s",
        times[0], times[2]
    );
}
