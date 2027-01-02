//! `describe`: what is in a file.
//!
//! The files of `testdata/` are checked against their facts, and the JSON of one of them
//! against the text that fixes the names and the order of the fields.

mod common;

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::{Facts, logs, testdata};
use liepa_log_core::{
    DescribedRecord, Description, Error, Family, IndexOptions, LineEnds, Origin, Store, TimeFormat,
    describe,
};

// ------------------------------------------------------------------ the helpers

const NO_OPTIONS: IndexOptions = IndexOptions {
    time_format: None,
    year: None,
};

/// The options that name the year of the last record.
fn year(year: i32) -> IndexOptions {
    IndexOptions {
        time_format: None,
        year: Some(year),
    }
}

/// The options that name the time format.
fn time_format(text: &str) -> IndexOptions {
    IndexOptions {
        time_format: Some(text.parse::<TimeFormat>().unwrap()),
        year: None,
    }
}

/// The description of a file, from a new store.
fn described(path: &Path, options: &IndexOptions) -> Description {
    describe(&Store::new(), path, options)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The description of a file of `testdata/`.
fn described_log(name: &str, options: &IndexOptions) -> Description {
    described(&testdata(name), options)
}

/// Writes a file that a test made and returns its path. Every test names its own files.
fn written(name: &str, data: &[u8]) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("describe");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    fs::write(&path, data).unwrap();
    path
}

/// A copy of a file of `testdata/` with a known modified time.
fn copy_modified(log: &str, name: &str, modified: SystemTime) -> PathBuf {
    let path = written(name, &fs::read(testdata(log)).unwrap());
    let file = OpenOptions::new().write(true).open(&path).unwrap();
    file.set_modified(modified).unwrap();
    path
}

/// Midnight in UTC of a day in March 2026. 14 March 2026 is day 20,526 after 1970-01-01.
fn march_2026(day: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs((20_526 + day - 14) * 86_400)
}

// ------------------------------------------------------- the files of testdata/

#[test]
fn every_file_of_testdata_is_described_as_its_facts_say() {
    let (mut with_a_format, mut without, mut refused) = (0, 0, 0);
    for (name, facts) in logs() {
        let path = testdata(&name);
        // A syslog file does not say its year, so the facts do.
        let options = IndexOptions {
            time_format: None,
            year: facts
                .get("year_of_last_record")
                .map(|_| facts.number("year_of_last_record") as i32),
        };
        let result = describe(&Store::new(), &path, &options);
        if facts.get("refused").is_some() {
            assert!(matches!(result, Err(Error::Utf16)), "{name}: {result:?}");
            refused += 1;
            continue;
        }
        let description = result.unwrap_or_else(|error| panic!("{name}: {error}"));

        assert_eq!(description.file, path.display().to_string(), "{name}");
        assert_eq!(
            description.bytes,
            fs::metadata(&path).unwrap().len(),
            "{name}"
        );
        assert_eq!(description.lines, facts.number("lines"), "{name}");
        assert_eq!(description.records, facts.number("records"), "{name}");

        // The facts that only some files have: records out of order, Windows line ends,
        // and lines before the first record.
        let fact = |key: &str| facts.get(key).map(|_| facts.number(key));
        assert_eq!(
            description.out_of_order,
            fact("out_of_order").unwrap_or(0),
            "{name}"
        );
        let line_ends = match fact("crlf_lines") {
            Some(crlf_lines) => {
                assert_eq!(crlf_lines, description.lines, "{name}");
                LineEnds::CrLf
            }
            None => LineEnds::Lf,
        };
        assert_eq!(description.line_ends, line_ends, "{name}");
        if let Some(before) = fact("lines_before_first_record") {
            assert_eq!(description.lines_before_first_record, before, "{name}");
        }

        let family = facts.text("family");
        if family == "none" {
            assert_eq!(facts.text("place"), "none", "{name}");
            assert_eq!(description.notes, [NO_TIMESTAMPS], "{name}");
            assert_eq!(description.format, None, "{name}");
            assert_eq!(description.first_record, None, "{name}");
            assert_eq!(description.last_record, None, "{name}");
            assert_eq!(
                description.lines_before_first_record, description.lines,
                "{name}"
            );
            without += 1;
            continue;
        }

        let format = description.format.as_ref().expect(&name);
        assert_eq!(format.family.name(), family, "{name}");
        assert_eq!(format.place, facts.text("place"), "{name}");
        assert_eq!(format.source, Origin::Detected, "{name}");
        // These files are sampled whole, so the example is the first record.
        assert_eq!(
            format.example.as_deref(),
            Some(facts.text("first_time")),
            "{name}"
        );
        // Every line that is not empty is sampled.
        let empty_lines = fs::read(&path)
            .unwrap()
            .split(|&byte| byte == b'\n')
            .filter(|line| line.is_empty() || *line == b"\r")
            .count() as u64;
        let ends_with_line_end = facts.get("ends_with_line_end") != Some("no");
        assert_eq!(
            format.sampled_lines,
            description.lines + u64::from(ends_with_line_end) - empty_lines,
            "{name}"
        );
        assert_eq!(format.matched_lines, description.records, "{name}");
        // The text of the format is one that a time format takes back.
        let taken_back: TimeFormat = format.time_format.parse().expect(&name);
        assert_eq!(taken_back.to_string(), format.time_format, "{name}");
        assert!(taken_back.place.is_some(), "{name}");

        // Where the facts do not list the records, every line is one.
        let (first_line, last_line) = match facts.get("record_lines") {
            Some(_) => {
                let lines = facts.numbers("record_lines");
                (lines[0], lines[lines.len() - 1])
            }
            None => {
                assert_eq!(description.records, description.lines, "{name}");
                (1, description.lines)
            }
        };
        assert_eq!(
            description.first_record,
            Some(DescribedRecord {
                line: first_line,
                time: facts.text("first_time_iso").to_owned(),
                text: facts.text("first_time").to_owned(),
            }),
            "{name}"
        );
        assert_eq!(
            description.last_record,
            Some(DescribedRecord {
                line: last_line,
                time: facts.text("last_time_iso").to_owned(),
                text: facts.text("last_time").to_owned(),
            }),
            "{name}"
        );
        assert_eq!(
            description.lines_before_first_record,
            first_line - 1,
            "{name}"
        );
        with_a_format += 1;
    }
    // Five logs of step 1, fourteen hard files and the three files of step 3.
    assert_eq!((with_a_format, without, refused), (20, 1, 1));
}

/// The result for `testdata/datetime.log`. This text fixes the names and the order of the
/// fields.
const DATETIME_JSON: &str = r#"{
  "file": "testdata/datetime.log",
  "bytes": 3842,
  "lines": 50,
  "records": 50,
  "line_ends": "lf",
  "longest_line_bytes": 101,
  "format": {
    "time_format": "datetime@start",
    "family": "datetime",
    "place": "start",
    "zone": "none",
    "example": "2026-03-14 09:15:01,207",
    "source": "detected",
    "sampled_lines": 50,
    "matched_lines": 50
  },
  "first_record": {
    "line": 1,
    "time": "2026-03-14T09:15:01.207",
    "text": "2026-03-14 09:15:01,207"
  },
  "last_record": {
    "line": 50,
    "time": "2026-03-14T09:18:25.649",
    "text": "2026-03-14 09:18:25,649"
  },
  "out_of_order": 0,
  "lines_before_first_record": 0,
  "notes": []
}"#;

#[test]
fn the_json_of_datetime_log_is_the_text_that_fixes_the_fields() {
    // The tests run in the folder of the crate, one folder below `testdata/`. The file is
    // named in the answer as the caller wrote it, so only that one value differs.
    let path = Path::new("../testdata/datetime.log");
    let expected = DATETIME_JSON.replace(
        r#""file": "testdata/datetime.log""#,
        r#""file": "../testdata/datetime.log""#,
    );
    assert_ne!(expected, DATETIME_JSON);

    let description = described(path, &NO_OPTIONS);
    assert_eq!(
        serde_json::to_string_pretty(&description).unwrap(),
        expected
    );
}

#[test]
fn the_file_is_named_as_the_caller_wrote_it() {
    let store = Store::new();
    for spelling in [
        "../testdata/datetime.log",
        "../testdata/./datetime.log",
        "../core/../testdata/datetime.log",
    ] {
        let description = describe(&store, Path::new(spelling), &NO_OPTIONS).unwrap();
        assert_eq!(description.file, spelling);
        assert_eq!(description.lines, 50);
    }
}

// ------------------------------------------------------------------ the line ends

#[test]
fn the_line_ends_are_lf_crlf_mixed_or_none() {
    let line_ends =
        |name: &str, data: &[u8]| described(&written(name, data), &NO_OPTIONS).line_ends;

    assert_eq!(
        described_log("crlf.log", &NO_OPTIONS).line_ends,
        LineEnds::CrLf
    );
    assert_eq!(
        described_log("datetime.log", &NO_OPTIONS).line_ends,
        LineEnds::Lf
    );
    // A last line with no line end says nothing about the others.
    assert_eq!(
        described_log("no-newline.log", &NO_OPTIONS).line_ends,
        LineEnds::Lf
    );

    assert_eq!(
        line_ends("ends-mixed.log", b"one\r\ntwo\nthree\r\n"),
        LineEnds::Mixed
    );
    assert_eq!(
        line_ends("ends-mixed-open.log", b"one\r\ntwo\nthree"),
        LineEnds::Mixed
    );
    assert_eq!(
        line_ends("ends-crlf-open.log", b"one\r\ntwo"),
        LineEnds::CrLf
    );
    assert_eq!(
        line_ends("ends-none.log", b"one line without an end"),
        LineEnds::None
    );
    assert_eq!(line_ends("ends-empty.log", b""), LineEnds::None);
    assert_eq!(line_ends("ends-one-lf.log", b"\n"), LineEnds::Lf);
    // A `\r` alone ends nothing.
    assert_eq!(line_ends("ends-cr.log", b"one\rtwo"), LineEnds::None);

    let names = [
        LineEnds::Lf,
        LineEnds::CrLf,
        LineEnds::Mixed,
        LineEnds::None,
    ]
    .map(LineEnds::name);
    assert_eq!(names, ["lf", "crlf", "mixed", "none"]);
    for line_ends in [
        LineEnds::Lf,
        LineEnds::CrLf,
        LineEnds::Mixed,
        LineEnds::None,
    ] {
        assert_eq!(
            serde_json::to_string(&line_ends).unwrap(),
            format!("{:?}", line_ends.name())
        );
    }
}

#[test]
fn the_longest_line_does_not_count_its_line_end() {
    let path = written("longest.log", b"12345\r\n1234567\n123");
    let description = described(&path, &NO_OPTIONS);
    assert_eq!(description.longest_line_bytes, 7);
    assert_eq!(description.bytes, 18);
    assert_eq!(description.lines, 3);
}

// ---------------------------------------------------------------------- the notes

const NO_TIMESTAMPS: &str =
    "No timestamps found in the sampled lines. Pass a time format, or read the file by lines.";

#[test]
fn a_file_with_nothing_odd_has_no_note() {
    assert_eq!(described_log("datetime.log", &NO_OPTIONS).notes, [""; 0]);
    assert_eq!(described_log("stacktrace.log", &NO_OPTIONS).notes, [""; 0]);
}

#[test]
fn a_file_without_timestamps_has_a_note_that_says_what_to_do() {
    let description = described_log("no-timestamps.txt", &NO_OPTIONS);
    assert_eq!(description.notes, [NO_TIMESTAMPS]);
}

#[test]
fn a_syslog_file_has_a_note_on_its_year() {
    // The year was given.
    let description = described_log("syslog.log", &year(2026));
    assert_eq!(
        description.notes,
        ["The timestamps have no year. The last record was given the year 2026, as asked."]
    );
    let description = described_log("syslog-newyear.log", &year(2027));
    assert_eq!(
        description.notes,
        ["The timestamps have no year. The last record was given the year 2027, as asked."]
    );
    assert_eq!(
        description.first_record.unwrap().time,
        "2026-12-31T23:58:07"
    );

    // The year comes from the modified time: six days after the last record.
    let path = copy_modified("syslog.log", "syslog-modified-later.log", march_2026(20));
    let description = described(&path, &NO_OPTIONS);
    assert_eq!(
        description.notes,
        [
            "The timestamps have no year. The last record was given the year 2026, from the \
             file's modified time. Pass a year when that is wrong."
        ]
    );
    assert_eq!(description.last_record.unwrap().time, "2026-03-14T09:19:40");

    // Four days before the last record: that record was a year earlier.
    let path = copy_modified("syslog.log", "syslog-modified-before.log", march_2026(10));
    let description = described(&path, &NO_OPTIONS);
    assert_eq!(
        description.notes,
        [
            "The timestamps have no year. The last record was given the year 2025, from the \
             file's modified time. Pass a year when that is wrong."
        ]
    );
    assert_eq!(description.last_record.unwrap().time, "2025-03-14T09:19:40");
}

#[test]
fn records_out_of_order_have_a_note() {
    let description = described_log("out-of-order.log", &NO_OPTIONS);
    assert_eq!(description.out_of_order, 3);
    assert_eq!(
        description.notes,
        ["3 records are earlier than a record before them."]
    );

    // One record is written as one.
    let path = written(
        "one-late.log",
        b"2026-03-14 09:15:02 INFO one\n\
          2026-03-14 09:15:01 INFO two\n\
          2026-03-14 09:15:03 INFO three\n",
    );
    let description = described(&path, &NO_OPTIONS);
    assert_eq!(description.out_of_order, 1);
    assert_eq!(
        description.notes,
        ["1 record is earlier than a record before it."]
    );

    // The burst of six lines: five of them are later than the record before them.
    let description = described_log("late-burst.log", &NO_OPTIONS);
    assert_eq!(description.out_of_order, 6);
    assert_eq!(
        description.notes,
        ["6 records are earlier than a record before them."]
    );
}

#[test]
fn the_notes_come_in_their_order() {
    let path = written(
        "late-across-new-year.log",
        b"Dec 31 23:59:58 demo-host job[7]: INFO one\n\
          Jan  1 00:00:01 demo-host job[8]: INFO two\n\
          Dec 31 23:59:59 demo-host job[7]: INFO three\n\
          Jan  1 00:00:02 demo-host job[8]: INFO four\n",
    );
    let description = described(&path, &year(2027));
    assert_eq!(
        description.notes,
        [
            "The timestamps have no year. The last record was given the year 2027, as asked.",
            "1 record is earlier than a record before it.",
        ]
    );
}

#[test]
fn an_empty_file_is_described_with_a_note() {
    let path = written("empty.log", b"");
    let description = described(&path, &NO_OPTIONS);
    assert_eq!(description.notes, ["The file is empty."]);
    assert_eq!(
        (description.bytes, description.lines, description.records),
        (0, 0, 0)
    );
    assert_eq!(description.line_ends, LineEnds::None);
    assert_eq!(description.longest_line_bytes, 0);
    assert_eq!(description.format, None);
    assert_eq!(description.first_record, None);
    assert_eq!(description.lines_before_first_record, 0);

    // A byte order mark and nothing else is no line either.
    let path = written("only-a-mark.log", b"\xEF\xBB\xBF");
    let description = described(&path, &NO_OPTIONS);
    assert_eq!(description.notes, ["The file is empty."]);
    assert_eq!((description.bytes, description.lines), (3, 0));

    // A year that nothing reads adds no note.
    let description = described(&path, &year(2026));
    assert_eq!(description.notes, ["The file is empty."]);
}

// --------------------------------------------------------------------- the format

#[test]
fn the_format_of_a_file_without_timestamps_is_null_in_the_json() {
    let description = described_log("no-timestamps.txt", &NO_OPTIONS);
    let json = serde_json::to_string_pretty(&description).unwrap();
    assert!(json.contains("\n  \"format\": null,\n"), "{json}");

    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    let object = value.as_object().unwrap();
    assert!(object["format"].is_null());
    assert!(!object.contains_key("first_record"));
    assert!(!object.contains_key("last_record"));
    let keys: Vec<&str> = object.keys().map(String::as_str).collect();
    assert_eq!(keys.len(), 10, "{keys:?}");
    assert_eq!(object["lines"], 18);
    assert_eq!(object["records"], 0);
    assert_eq!(object["lines_before_first_record"], 18);
    assert_eq!(object["notes"][0], NO_TIMESTAMPS);
}

#[test]
fn the_zone_is_none_utc_or_an_offset_and_zoned_times_end_with_z() {
    let zone_and_times = |name: &str| {
        let description = described_log(name, &NO_OPTIONS);
        let format = description.format.unwrap();
        (
            format.zone.unwrap(),
            description.first_record.unwrap().time,
            description.last_record.unwrap().time,
        )
    };
    let text =
        |zone: &str, first: &str, last: &str| (zone.to_owned(), first.to_owned(), last.to_owned());

    // 11:15 as written, which is 09:15 in UTC.
    assert_eq!(
        zone_and_times("iso-offset.log"),
        text(
            "+02:00",
            "2026-03-14T09:15:02.123456Z",
            "2026-03-14T09:15:10.000109Z"
        )
    );
    assert_eq!(
        zone_and_times("access.log"),
        text("+02:00", "2026-03-14T07:15:02Z", "2026-03-14T07:19:46Z")
    );
    assert_eq!(
        zone_and_times("iso8601.log"),
        text(
            "utc",
            "2026-03-14T09:15:03.482Z",
            "2026-03-14T09:19:10.642Z"
        )
    );
    assert_eq!(
        zone_and_times("epoch.log"),
        text(
            "utc",
            "2026-03-14T09:15:05.640Z",
            "2026-03-14T09:18:11.752Z"
        )
    );
    assert_eq!(
        zone_and_times("datetime.log"),
        text("none", "2026-03-14T09:15:01.207", "2026-03-14T09:18:25.649")
    );
}

#[test]
fn a_given_format_is_reported_as_given() {
    // A family and a place: the text that was passed comes back.
    for (name, text, place) in [
        ("datetime.log", "datetime@start", "start"),
        ("level-first.log", "datetime@6", "column 6"),
        ("access.log", "access@bracket", "bracket"),
    ] {
        let detected = described_log(name, &NO_OPTIONS);
        let given = described_log(name, &time_format(text));
        let format = given.format.as_ref().unwrap();
        assert_eq!(format.source, Origin::Given, "{name}");
        assert_eq!(format.time_format, text, "{name}");
        assert_eq!(format.place, place, "{name}");

        // Apart from the source it is the description of the detected format.
        let mut as_detected = given.clone();
        as_detected.format.as_mut().unwrap().source = Origin::Detected;
        assert_eq!(as_detected, detected, "{name}");
        assert_eq!(detected.format.unwrap().time_format, text, "{name}");
    }

    // A family alone: the place that was found is reported with it.
    let description = described_log("level-first.log", &time_format("datetime"));
    let format = description.format.unwrap();
    assert_eq!(format.source, Origin::Given);
    assert_eq!(format.time_format, "datetime@6");
    assert_eq!(format.family, Family::Datetime);

    let json = serde_json::to_value(&format).unwrap();
    assert_eq!(json["source"], "given");
    assert_eq!(json["family"], "datetime");
    assert_eq!(Origin::Given.name(), "given");
    assert_eq!(Origin::Detected.name(), "detected");
}

#[test]
fn a_given_format_that_no_line_has_is_described_without_an_example() {
    let description = described_log("datetime.log", &time_format("syslog@start"));
    assert_eq!(description.records, 0);
    assert_eq!(description.lines_before_first_record, 50);
    assert_eq!(description.first_record, None);
    // The file has a format, and no record got a year.
    assert_eq!(description.notes, [""; 0]);

    let format = description.format.as_ref().unwrap();
    assert_eq!(format.time_format, "syslog@start");
    assert_eq!((format.sampled_lines, format.matched_lines), (50, 0));
    assert_eq!((&format.zone, &format.example), (&None, &None));

    let json = serde_json::to_value(&description).unwrap();
    let keys: Vec<&str> = json["format"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys.len(), 6, "{keys:?}");
    assert!(!keys.contains(&"zone") && !keys.contains(&"example"));
}

#[test]
fn records_outside_the_sample_give_the_example_and_the_zone() {
    // 300 KB of text with ten records after the first 100 KB. The sample is the first
    // 64 KB, 64 KB around the middle and the last 64 KB, and none of them holds a record.
    let filler = "filler line with no time in it, to fill the blocks of the sample\n";
    let mut data = Vec::new();
    while data.len() < 100 * 1024 {
        data.extend_from_slice(filler.as_bytes());
    }
    let first_record_line = (data.len() / filler.len()) as u64 + 1;
    for second in 0..10 {
        writeln!(
            data,
            "2026-03-14T11:15:0{second}.500+02:00 INFO record {second}"
        )
        .unwrap();
    }
    while data.len() < 300 * 1024 {
        data.extend_from_slice(filler.as_bytes());
    }
    let path = written("records-outside-the-sample.log", &data);

    // Detection finds nothing there.
    let description = described(&path, &NO_OPTIONS);
    assert_eq!(description.format, None);
    assert_eq!(description.notes, [NO_TIMESTAMPS]);

    let description = described(&path, &time_format("iso8601@start"));
    assert_eq!(description.records, 10);
    assert_eq!(description.lines_before_first_record, first_record_line - 1);
    let format = description.format.as_ref().unwrap();
    assert_eq!(format.matched_lines, 0);
    assert_eq!(
        format.example.as_deref(),
        Some("2026-03-14T11:15:00.500+02:00")
    );
    assert_eq!(format.zone.as_deref(), Some("+02:00"));
    assert_eq!(
        description.first_record,
        Some(DescribedRecord {
            line: first_record_line,
            time: "2026-03-14T09:15:00.500Z".to_owned(),
            text: "2026-03-14T11:15:00.500+02:00".to_owned(),
        })
    );
    assert_eq!(
        description.last_record.as_ref().unwrap().time,
        "2026-03-14T09:15:09.500Z"
    );

    fs::remove_file(&path).unwrap();
}

// --------------------------------------------------------------------- the store

#[test]
fn a_second_question_about_a_file_reads_nothing_and_says_the_same() {
    let store = Store::new();
    let path = testdata("stacktrace.log");
    let first = describe(&store, &path, &NO_OPTIONS).unwrap();
    let second = describe(&store, &path, &NO_OPTIONS).unwrap();
    assert_eq!(first, second);
    assert_eq!(
        serde_json::to_string(&first).unwrap(),
        serde_json::to_string(&second).unwrap()
    );

    // The facts of the file, from the description alone.
    let facts = Facts::of("stacktrace.log");
    assert_eq!(first.lines, 31);
    assert_eq!(first.records, 12);
    assert_eq!(
        first.lines_before_first_record,
        facts.number("lines_before_first_record")
    );
    assert_eq!(first.first_record.unwrap().line, 3);
}

#[test]
fn a_file_that_grows_is_described_with_its_new_lines() {
    let path = written("grows.log", b"2026-03-14 09:15:02 INFO one\n");
    let store = Store::new();
    let first = describe(&store, &path, &NO_OPTIONS).unwrap();
    assert_eq!((first.lines, first.records), (1, 1));

    let mut file = OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(b"2026-03-14 09:15:03 INFO two\n  and a second line\n")
        .unwrap();
    drop(file);
    let second = describe(&store, &path, &NO_OPTIONS).unwrap();
    assert_eq!((second.lines, second.records), (3, 2));
    assert_eq!(second.last_record.unwrap().time, "2026-03-14T09:15:03");
    assert_eq!(second.first_record, first.first_record);
}

// -------------------------------------------------------------------- the errors

#[test]
fn what_cannot_be_described_has_a_message_that_says_what_to_do() {
    let store = Store::new();
    let message = |path: &str, options: &IndexOptions| {
        describe(&store, Path::new(path), options)
            .unwrap_err()
            .to_string()
    };

    assert_eq!(
        message("../testdata/no-such.log", &NO_OPTIONS),
        "../testdata/no-such.log does not exist. Check the path. A relative path starts at \
         the folder liepa-log runs in"
    );
    assert_eq!(
        message("../testdata", &NO_OPTIONS),
        "../testdata is a folder, not a file. Pass the path of a file in it"
    );
    assert_eq!(
        message("../testdata/utf16.log", &NO_OPTIONS),
        "the file is UTF-16. liepa-log reads UTF-8. Convert the file to UTF-8 first"
    );
    assert_eq!(
        message("../testdata/datetime.log", &time_format("epoch")),
        "no sampled line has a timestamp of the family epoch. Leave the time format out, or \
         name the place too, as in epoch@start"
    );
}
