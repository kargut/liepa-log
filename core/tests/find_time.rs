//! `find_time`: the first record at or after a time, against a naive reading of the bytes
//! that keeps the clock in a plain variable.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{Facts, json_keys, logs_with_a_family, naive_lines, naive_of as naive, options_of};
use liepa_log_core::{
    DEFAULT_CONTEXT, Error, FindTimeOptions, FindTimeResult, Found, IndexOptions, MAX_CONTEXT,
    Store, find_time,
};

// ------------------------------------------------------------------ the helpers

const NO_OPTIONS: IndexOptions = IndexOptions {
    time_format: None,
    year: None,
};

/// A file of `testdata/`. The tests run in the folder of the crate, one folder below it,
/// and the path is written with `/` so that an answer is the same text on every system.
fn log(name: &str) -> PathBuf {
    PathBuf::from(format!("../testdata/{name}"))
}

/// Writes a file that a test made and returns its path. Every test names its own files.
fn written(name: &str, data: &[u8]) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("find_time");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    fs::write(&path, data).unwrap();
    path
}

/// The options for a time and a number of lines around it.
fn at(time: &str, context: Option<u64>, index: IndexOptions) -> FindTimeOptions {
    FindTimeOptions {
        time: time.to_owned(),
        context,
        index,
    }
}

fn ask(path: &Path, time: &str, context: Option<u64>) -> Result<FindTimeResult, Error> {
    find_time(&Store::new(), path, &at(time, context, NO_OPTIONS))
}

/// An answer, from a new store.
fn found(path: &Path, time: &str, context: Option<u64>) -> FindTimeResult {
    ask(path, time, context).unwrap_or_else(|error| panic!("{}: {time}: {error}", path.display()))
}

/// The lines of an answer, as numbers.
fn line_numbers(answer: &FindTimeResult) -> Vec<u64> {
    answer.lines.iter().map(|line| line.line).collect()
}

// ------------------------------------------------------------------------ the JSON

/// The result for `testdata/datetime.log`, the time `09:17:00` and a `context` of 1. This
/// text fixes the names and the order of the fields. It keeps each line on one line to
/// stay short.
const DATETIME_JSON: &str = r#"{
  "file": "testdata/datetime.log",
  "time_format": "datetime@start",
  "asked": "2026-03-14T09:17:00",
  "found": "after",
  "offset_seconds": 39.617,
  "record": {
    "line": 27,
    "time": "2026-03-14T09:17:39.617",
    "text": "2026-03-14 09:17:39,617 [worker-2] INFO  Lock on table payments acquired after 97 s"
  },
  "truncated": false,
  "lines": [
    { "line": 26, "text": "2026-03-14 09:16:09,617 [worker-2] WARN  Lock on table payments still held, next check in 90 s" },
    { "line": 27, "text": "2026-03-14 09:17:39,617 [worker-2] INFO  Lock on table payments acquired after 97 s" },
    { "line": 28, "text": "2026-03-14 09:17:39,632 [worker-2] INFO  Writing 890 rows to table payments" }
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

    let answer = found(&log("datetime.log"), "09:17:00", Some(1));
    let json = serde_json::to_string_pretty(&answer).unwrap();

    // The parsed values, and the order of the keys as they stand in the text.
    let parsed = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
    assert_eq!(parsed(&json), parsed(&expected), "{json}");
    assert_eq!(json_keys(&json), json_keys(&expected), "{json}");
    assert_eq!(
        json_keys(&json)[..9],
        [
            "file",
            "time_format",
            "asked",
            "found",
            "offset_seconds",
            "record",
            "line",
            "time",
            "text"
        ]
    );
    // The duration is a number of seconds with the digits of its milliseconds.
    assert!(json.contains(r#""offset_seconds": 39.617,"#), "{json}");
}

// -------------------------------------------------------------- against the naive

#[test]
fn the_time_of_every_record_of_every_log_finds_the_first_record_at_or_after_it() {
    let mut asked = 0;
    let mut late = 0;
    for (name, facts) in logs_with_a_family() {
        let records = naive(&name);
        assert_eq!(records.len() as u64, facts.number("records"), "{name}");
        let store = Store::new();
        let index = store
            .index(&log(&name), &options_of(&facts), || false)
            .unwrap();
        let zoned = index.zoned();

        for record in &records {
            // The ISO text that the core writes. A syslog file is asked with the year of
            // its facts.
            let time = record.time.to_iso(zoned);
            let options = at(&time, Some(0), options_of(&facts));
            let answer = find_time(&store, &log(&name), &options)
                .unwrap_or_else(|error| panic!("{name}: {time}: {error}"));

            // The first record with that time or a later one, by the clock.
            let first = records
                .iter()
                .find(|other| other.clock >= record.time)
                .unwrap();
            assert_eq!(answer.record.line, first.line, "{name}: {time}");
            assert_eq!(answer.record.time, first.time.to_iso(zoned), "{name}");
            assert_eq!(answer.asked, time, "{name}");
            assert_eq!(
                answer.offset_seconds.micros(),
                first.time.micros() - record.time.micros(),
                "{name}: {time}"
            );
            assert_eq!(line_numbers(&answer), [first.line], "{name}: {time}");
            assert!(!answer.truncated, "{name}: {time}");

            if record.late {
                // A late record is not found at its own time: the clock was there before.
                assert!(first.line < record.line, "{name}: {time}");
                late += 1;
            } else {
                assert_eq!(answer.found, Found::At, "{name}: {time}");
                assert_eq!(answer.offset_seconds.micros(), 0, "{name}: {time}");
                assert!(first.line <= record.line, "{name}: {time}");
            }
            asked += 1;
        }
    }
    assert!(asked > 400, "{asked} records");
    // Three in `out-of-order.log` and six in `late-burst.log`.
    assert_eq!(late, 9);
}

#[test]
fn a_time_between_two_records_finds_the_one_after_it() {
    let path = log("datetime.log");

    // Inside the 90 seconds between line 26 and line 27.
    let answer = found(&path, "2026-03-14 09:17:00", None);
    assert_eq!(answer.found, Found::After);
    assert_eq!(answer.found.name(), "after");
    assert_eq!(answer.record.line, 27);
    assert_eq!(answer.record.time, "2026-03-14T09:17:39.617");
    assert_eq!(answer.offset_seconds.micros(), 39_617_000);

    // One millisecond after a record, and one before it.
    let answer = found(&path, "09:15:12.614", None);
    assert_eq!((answer.found, answer.record.line), (Found::After, 11));
    assert_eq!(answer.offset_seconds.micros(), 1_872_000);
    let answer = found(&path, "09:15:12.612", None);
    assert_eq!((answer.found, answer.record.line), (Found::After, 10));
    assert_eq!(answer.offset_seconds.micros(), 1_000);
    let answer = found(&path, "09:15:12.613", None);
    assert_eq!((answer.found, answer.record.line), (Found::At, 10));

    // One microsecond is enough to miss.
    let answer = found(&path, "09:15:12.613001", None);
    assert_eq!((answer.found, answer.record.line), (Found::After, 11));
    assert_eq!(answer.asked, "2026-03-14T09:15:12.613001");
    assert_eq!(answer.offset_seconds.micros(), 1_872_999);
    assert_eq!(
        serde_json::to_value(answer.offset_seconds).unwrap(),
        serde_json::json!(1.872999)
    );
}

#[test]
fn a_time_before_the_first_record_finds_the_first_record() {
    let path = log("datetime.log");
    for time in ["09:00", "2026-03-14", "2026-03-01T12:00:00", "09:15:01.206"] {
        let answer = found(&path, time, None);
        assert_eq!((answer.found, answer.record.line), (Found::After, 1));
        assert!(answer.offset_seconds.micros() > 0, "{time}");
        // Nothing is before line 1: the record and the five lines after it.
        assert_eq!(line_numbers(&answer), [1, 2, 3, 4, 5, 6], "{time}");
    }
    let answer = found(&path, "2026-03-14", None);
    assert_eq!(answer.asked, "2026-03-14T00:00:00");
    // 9 hours, 15 minutes and 1.207 seconds.
    assert_eq!(answer.offset_seconds.micros(), 33_301_207_000);

    // The banner of `stacktrace.log` is before its first record, and in no record.
    let answer = found(&log("stacktrace.log"), "09:00", Some(2));
    assert_eq!((answer.found, answer.record.line), (Found::After, 3));
    assert_eq!(line_numbers(&answer), [1, 2, 3, 4, 5]);
    assert_eq!(answer.lines[0].text, "==== invoice-import 1.8.0 ====");
}

#[test]
fn a_time_after_the_last_record_finds_the_last_record_and_says_before() {
    let path = log("datetime.log");
    let answer = found(&path, "09:18:25.650", None);
    assert_eq!((answer.found, answer.record.line), (Found::Before, 50));
    assert_eq!(answer.found.name(), "before");
    assert_eq!(answer.record.time, "2026-03-14T09:18:25.649");
    assert_eq!(answer.offset_seconds.micros(), -1_000);
    // Nothing is after the last line.
    assert_eq!(line_numbers(&answer), [45, 46, 47, 48, 49, 50]);

    let answer = found(&path, "2026-03-15", Some(0));
    assert_eq!((answer.found, answer.record.line), (Found::Before, 50));
    assert!(answer.offset_seconds.micros() < 0);
    let json = serde_json::to_string(&answer).unwrap();
    assert!(json.contains(r#""found":"before","offset_seconds":-52894.351,"#));

    // The time of the last record itself is found at it.
    let answer = found(&path, "09:18:25.649", Some(0));
    assert_eq!((answer.found, answer.record.line), (Found::At, 50));

    // The last record of the file, also when it is not the latest: a late last line.
    let mut data = fs::read(&path).unwrap();
    data.extend_from_slice(b"2026-03-14 09:18:20,000 [main] INFO  Written late\n");
    let path = written("late-last.log", &data);
    let answer = found(&path, "09:19", Some(0));
    assert_eq!((answer.found, answer.record.line), (Found::Before, 51));
    assert_eq!(answer.record.time, "2026-03-14T09:18:20");
    assert_eq!(answer.offset_seconds.micros(), -40_000_000);
    // Between the late line and the latest time, the clock is there already.
    let answer = found(&path, "09:18:22", Some(0));
    assert_eq!((answer.found, answer.record.line), (Found::After, 49));
    fs::remove_file(path).unwrap();
}

#[test]
fn of_two_records_with_the_same_time_the_first_is_found() {
    for name in [
        "iso8601.log",
        "datetime.log",
        "syslog.log",
        "access.log",
        "epoch.log",
    ] {
        let facts = Facts::of(name);
        let same = facts.numbers("same_time_lines");
        let records = naive(name);
        let first = records.iter().find(|r| r.line == same[0]).unwrap();
        let second = records.iter().find(|r| r.line == same[1]).unwrap();
        assert_eq!(first.time, second.time, "{name}");

        let store = Store::new();
        let zoned = store
            .index(&log(name), &options_of(&facts), || false)
            .unwrap()
            .zoned();
        let options = at(&second.time.to_iso(zoned), Some(1), options_of(&facts));
        let answer = find_time(&store, &log(name), &options).unwrap();
        assert_eq!(
            (answer.found, answer.record.line),
            (Found::At, same[0]),
            "{name}"
        );
        assert_eq!(answer.record.text, first.text(), "{name}");
        // The second of the two is the line after it.
        assert_eq!(
            line_numbers(&answer),
            [same[0] - 1, same[0], same[1]],
            "{name}"
        );
        assert_eq!(answer.lines[2].text, second.text(), "{name}");
    }
}

// --------------------------------------------------------------------- the lines

#[test]
fn context_is_the_lines_before_the_record_and_as_many_after() {
    let path = log("datetime.log");
    assert_eq!((DEFAULT_CONTEXT, MAX_CONTEXT), (5, 50));

    // 0 gives one line: the record.
    let answer = found(&path, "09:17:00", Some(0));
    assert_eq!(line_numbers(&answer), [27]);
    assert_eq!(answer.lines[0].text, answer.record.text);

    // 5 when not given.
    let answer = found(&path, "09:17:00", None);
    assert_eq!(line_numbers(&answer), (22..=32).collect::<Vec<u64>>());
    assert_eq!(answer, found(&path, "09:17:00", Some(5)));
    assert!(!answer.truncated);

    // Near line 1 and near the last line there are fewer lines, and no error.
    let answer = found(&path, "09:15:01.803", None);
    assert_eq!(answer.record.line, 3);
    assert_eq!(line_numbers(&answer), (1..=8).collect::<Vec<u64>>());
    assert!(!answer.truncated);
    let answer = found(&path, "09:18:17.711", None);
    assert_eq!(answer.record.line, 48);
    assert_eq!(line_numbers(&answer), (43..=50).collect::<Vec<u64>>());
    assert!(!answer.truncated);

    // 50 is the most: all of this file, in 3,792 bytes of text.
    let answer = found(&path, "09:17:00", Some(50));
    assert_eq!(line_numbers(&answer), (1..=50).collect::<Vec<u64>>());
    assert!(!answer.truncated);

    // 51 is an error that names the limits.
    let error = ask(&path, "09:17:00", Some(51)).unwrap_err();
    assert!(
        matches!(
            error,
            Error::OutOfRange {
                option: "context",
                value: 51,
                min: 0,
                max: 50
            }
        ),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "context is 51. Pass a number from 0 to 50"
    );
    // The option is checked before the file is opened.
    let error = ask(Path::new("no-such.log"), "09:17:00", Some(51)).unwrap_err();
    assert!(matches!(error, Error::OutOfRange { .. }), "{error:?}");
}

#[test]
fn the_lines_after_a_record_with_a_stack_trace_are_lines_of_the_trace() {
    let path = log("stacktrace.log");
    let answer = found(&path, "09:16:35", None);
    assert_eq!((answer.found, answer.record.line), (Found::After, 20));
    assert_eq!(answer.record.time, "2026-03-14T09:16:35.512");
    assert_eq!(answer.offset_seconds.micros(), 512_000);
    assert_eq!(line_numbers(&answer), (15..=25).collect::<Vec<u64>>());

    let text = |line: u64| {
        let found = answer.lines.iter().find(|text| text.line == line);
        found.unwrap().text.as_str()
    };
    assert_eq!(text(20), answer.record.text);
    for line in 21..=24 {
        assert!(text(line).starts_with("    at "), "{}", text(line));
    }
    assert_eq!(text(25), "");
    // Before it: the end of the trace above, and two records.
    assert!(text(17).starts_with("    at worker_loop"));
    assert!(text(19).starts_with("2026-03-14 09:15:06,520"));

    // A line of a trace that has a date and a time in its text starts no record.
    let facts = Facts::of("stacktrace.log");
    assert_eq!(facts.number("trap_line"), 16);
    let answer = found(&path, "09:15:00", Some(0));
    assert_eq!(answer.record.line, 3);
}

#[test]
fn a_long_line_near_the_record_is_cut_and_the_record_is_in_the_answer() {
    let record = "2026-03-14 09:15:05,000 [main] INFO  The record after the long line";
    let after = "2026-03-14 09:15:06,000 [main] INFO  The record after that";

    // One line of 20,000 bytes before the record.
    let mut data = Vec::new();
    data.extend_from_slice(b"2026-03-14 09:15:01,000 [main] INFO  Started\n");
    let long = format!(
        "2026-03-14 09:15:02,000 [main] INFO  {}",
        "x".repeat(19_963)
    );
    assert_eq!(long.len(), 20_000);
    data.extend_from_slice(long.as_bytes());
    data.push(b'\n');
    data.extend_from_slice(format!("{record}\n{after}\n").as_bytes());
    let path = written("long-line.log", &data);

    let answer = found(&path, "09:15:04", None);
    assert_eq!((answer.found, answer.record.line), (Found::After, 3));
    assert_eq!(answer.record.text, record);
    assert_eq!(answer.record.cut_bytes, None);
    assert_eq!(line_numbers(&answer), [1, 2, 3, 4]);
    assert_eq!(answer.lines[1].text, long[..2_000]);
    assert_eq!(answer.lines[1].cut_bytes, Some(18_000));
    assert!(!answer.truncated);
    fs::remove_file(path).unwrap();

    // Five such lines before the record: the byte limit ends the lines before it. The
    // record is in the answer all the same.
    let mut data = Vec::new();
    for second in 1..=5 {
        let long = format!(
            "2026-03-14 09:15:0{second},000 [main] INFO  {}",
            "x".repeat(19_963)
        );
        data.extend_from_slice(long.as_bytes());
        data.push(b'\n');
    }
    data.extend_from_slice(b"2026-03-14 09:15:08,000 [main] INFO  The record\n");
    data.extend_from_slice(b"2026-03-14 09:15:09,000 [main] INFO  The last line\n");
    let path = written("long-lines.log", &data);

    let answer = found(&path, "09:15:07", None);
    assert_eq!((answer.found, answer.record.line), (Found::After, 6));
    assert_eq!(
        answer.record.text,
        "2026-03-14 09:15:08,000 [main] INFO  The record"
    );
    // Four texts of 2,000 bytes fit into 8,192, and the fifth does not.
    assert_eq!(line_numbers(&answer), [1, 2, 3, 4]);
    assert!(answer.truncated);
    assert!(
        answer
            .lines
            .iter()
            .all(|line| line.cut_bytes == Some(18_000))
    );

    // The record is itself a long line: its text is cut as every text is.
    let answer = found(&path, "09:15:03", Some(0));
    assert_eq!((answer.found, answer.record.line), (Found::At, 3));
    assert_eq!(answer.record.text.len(), 2_000);
    assert_eq!(answer.record.cut_bytes, Some(18_000));
    assert!(!answer.truncated);
    fs::remove_file(path).unwrap();
}

// --------------------------------------------------------------------- the notes

const ZONE_NOTE: &str = "A time without a zone was read in the zone of the file, +02:00.";

#[test]
fn a_time_without_a_zone_is_read_in_the_zone_of_the_file_and_a_note_says_so() {
    let path = log("access.log");
    let records = naive("access.log");
    // 09:16 as the file writes it is 07:16 in UTC.
    let first = records
        .iter()
        .find(|record| record.time.to_iso(true).as_str() >= "2026-03-14T07:16:00Z")
        .unwrap();

    let answer = found(&path, "09:16", None);
    assert_eq!(answer.asked, "2026-03-14T07:16:00Z");
    assert_eq!(answer.record.line, first.line);
    assert_eq!(answer.record.time, first.time.to_iso(true));
    assert!(answer.record.time.ends_with('Z'));
    assert_eq!(answer.time_format, "access@bracket");
    assert_eq!(answer.notes, [ZONE_NOTE]);

    // Asked with `Z`, the note is not there, and the record is the same.
    let with_zone = found(&path, "2026-03-14T07:16:00Z", None);
    assert_eq!(with_zone.notes, [] as [&str; 0]);
    assert_eq!(with_zone.record, answer.record);
    assert_eq!(with_zone.asked, answer.asked);
    // And in the form of the file, which has its zone.
    let own_form = found(&path, "14/Mar/2026:09:16:00 +0200", None);
    assert_eq!(own_form.notes, [] as [&str; 0]);
    assert_eq!(own_form.record, answer.record);

    // A file that writes `Z` needs no note: the answer says `Z` itself.
    let answer = found(&log("iso8601.log"), "09:16", None);
    assert_eq!(answer.asked, "2026-03-14T09:16:00Z");
    assert_eq!(answer.notes, [] as [&str; 0]);
}

#[test]
fn a_syslog_file_has_the_note_of_describe_on_its_year() {
    let path = log("syslog.log");
    let store = Store::new();
    let year = IndexOptions {
        time_format: None,
        year: Some(2026),
    };
    let answer = find_time(&store, &path, &at("Mar 14 09:16:00", Some(0), year)).unwrap();
    assert_eq!(answer.asked, "2026-03-14T09:16:00");
    assert_eq!(
        answer.notes,
        ["The timestamps have no year. The last record was given the year 2026, as asked."]
    );
    assert_eq!(answer.time_format, "syslog@start");

    // Without a year, the note says where the year came from. The year is the one of the
    // file's modified time, which a checkout sets.
    let answer = find_time(&store, &path, &at("09:16", Some(0), NO_OPTIONS)).unwrap();
    assert_eq!(answer.notes.len(), 1);
    assert!(
        answer.notes[0].starts_with("The timestamps have no year. The last record was given")
            && answer.notes[0]
                .ends_with("from the file's modified time. Pass a year when that is wrong."),
        "{}",
        answer.notes[0]
    );
}

#[test]
fn the_time_of_a_late_line_finds_no_line_of_the_burst() {
    let facts = Facts::of("late-burst.log");
    let burst = facts.numbers("out_of_order_lines");
    let records = naive("late-burst.log");
    let first_late = records.iter().find(|r| r.line == burst[0]).unwrap();
    assert!(first_late.late);

    let answer = found(&log("late-burst.log"), &first_late.time.to_iso(true), None);
    assert!(!burst.contains(&answer.record.line));
    // The first record with that time or a later one stands thirty seconds of log above.
    assert_eq!((answer.found, answer.record.line), (Found::After, 7));
    assert_eq!(answer.record.time, "2026-03-14T09:15:15.770Z");
    assert_eq!(answer.offset_seconds.micros(), 1_870_000);
    assert_eq!(answer.notes, [] as [&str; 0]);
}

// -------------------------------------------------------------------- the errors

#[test]
fn a_file_without_timestamps_says_why_it_cannot_answer() {
    let path = log("no-timestamps.txt");
    let error = ask(&path, "09:16", None).unwrap_err();
    assert!(matches!(error, Error::NoTimestamps(_)), "{error:?}");
    assert_eq!(
        error.to_string(),
        "../testdata/no-timestamps.txt has no timestamps that liepa-log found, so it has no \
         times to ask for. Pass a time format, or read the file by lines"
    );

    // A format that no line has.
    let options = IndexOptions {
        time_format: Some("syslog@start".parse().unwrap()),
        year: None,
    };
    let error = find_time(
        &Store::new(),
        &log("datetime.log"),
        &at("09:16", None, options),
    )
    .unwrap_err();
    assert!(matches!(error, Error::NoRecords(..)), "{error:?}");
    assert_eq!(
        error.to_string(),
        "../testdata/datetime.log has no line with a timestamp of the format syslog@start, so \
         it has no times to ask for. Pass another time format, or read the file by lines"
    );
}

#[test]
fn a_text_that_is_no_time_and_a_file_that_is_not_there_are_refused() {
    let path = log("datetime.log");
    let error = ask(&path, "noon", None).unwrap_err();
    assert_eq!(
        error.to_string(),
        "\"noon\" is not a time. Write it as the file does, or as 2026-03-14T11:52:02, \
         2026-03-14 11:52, 2026-03-14 or 11:52"
    );
    let error = ask(&path, "", None).unwrap_err();
    assert!(matches!(error, Error::NotATime(_)), "{error:?}");
    let error = ask(&path, "09:16Z", None).unwrap_err();
    assert!(matches!(error, Error::NotATime(_)), "{error:?}");
    let error = ask(&path, "2026-03-14T09:16:00Z", None).unwrap_err();
    assert!(matches!(error, Error::ZoneNotInFile(_)), "{error:?}");
    let error = ask(&log("two-days.log"), "23:59", None).unwrap_err();
    assert!(matches!(error, Error::NoDate { .. }), "{error:?}");

    let error = ask(Path::new("no-such.log"), "09:16", None).unwrap_err();
    assert!(matches!(error, Error::NotFound(_)), "{error:?}");
    let error = ask(&log("utf16.log"), "09:16", None).unwrap_err();
    assert!(matches!(error, Error::Utf16), "{error:?}");
}

#[test]
fn the_file_is_named_as_the_caller_wrote_it_and_two_spellings_share_an_index() {
    let store = Store::new();
    let spellings = ["../testdata/datetime.log", "../testdata/./datetime.log"];
    let answers: Vec<FindTimeResult> = spellings
        .iter()
        .map(|spelling| {
            find_time(
                &store,
                Path::new(spelling),
                &at("09:17", Some(1), NO_OPTIONS),
            )
            .unwrap()
        })
        .collect();
    assert_eq!(answers[0].file, spellings[0]);
    assert_eq!(answers[1].file, spellings[1]);
    assert_eq!(answers[0].record, answers[1].record);
    assert_eq!(answers[0].lines, answers[1].lines);

    // The lines are the lines that a naive split gives.
    let data = fs::read(log("datetime.log")).unwrap();
    let lines = naive_lines(&data);
    for text in &answers[0].lines {
        assert_eq!(
            text.text.as_bytes(),
            lines[text.line as usize - 1].1,
            "line {}",
            text.line
        );
    }
}
