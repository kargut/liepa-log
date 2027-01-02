//! The pass, the index and the store.
//!
//! The files of `testdata/` are checked against their facts, and generated logs against a
//! naive split of their bytes.

mod common;

use std::cell::Cell;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use common::{Facts, generated, json_value, logs, naive_lines, testdata};
use liepa_log_core::{
    CHECKPOINT_LINES, CarriedYear, Checkpoint, Error, Family, Format, Index, IndexOptions,
    LINE_BUFFER_BYTES, Line, LineEnd, LineReader, Origin, Place, RecordMark, RecordStart, Store,
    Time, TimeFormat, Visitor, When, Zone, parse_timestamp, pass,
};

// ------------------------------------------------------------------ the helpers

const NO_OPTIONS: IndexOptions = IndexOptions {
    time_format: None,
    year: None,
};

/// The stop function of a caller that never stops.
fn never() -> bool {
    false
}

/// The path of a file that a test writes. Every test names its own files.
fn temp(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("index");
    fs::create_dir_all(&folder).unwrap();
    folder.join(name)
}

/// Writes a file that a test made and returns its path.
fn written(name: &str, data: &[u8]) -> PathBuf {
    let path = temp(name);
    fs::write(&path, data).unwrap();
    path
}

fn append(path: &Path, data: &[u8]) {
    let mut file = OpenOptions::new().append(true).open(path).unwrap();
    file.write_all(data).unwrap();
}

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

/// The index of a file, from a new store.
fn index_of(path: &Path, options: &IndexOptions) -> Arc<Index> {
    Store::new()
        .index(path, options, never)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Whether the times of the file have a zone, so that they are written back with `Z`.
fn zoned(index: &Index) -> bool {
    let example = index.detection.example.as_ref().expect("a matched line");
    example.zone != Zone::None
}

/// The time of the first and of the last record, as ISO text.
fn first_and_last(index: &Index) -> (String, String) {
    let zoned = zoned(index);
    let iso = |record: &Option<RecordMark>| record.as_ref().expect("a record").time.to_iso(zoned);
    (
        iso(&index.totals.first_record),
        iso(&index.totals.last_record),
    )
}

/// Midnight of a day in UTC, counted the slow way: day by day from 1970.
fn utc(year: i32, month: u32, day: u32) -> SystemTime {
    let leap = |year: i32| year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let mut days: u64 = (1970..year)
        .map(|year| if leap(year) { 366 } else { 365 })
        .sum();
    for before in 1..month {
        days += match before {
            2 if leap(year) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
    }
    days += u64::from(day - 1);
    UNIX_EPOCH + Duration::from_secs(days * 86_400)
}

/// A copy of a file of `testdata/` with a known modified time.
fn copy_modified(log: &str, name: &str, modified: SystemTime) -> PathBuf {
    let path = written(name, &fs::read(testdata(log)).unwrap());
    let file = OpenOptions::new().write(true).open(&path).unwrap();
    file.set_modified(modified).unwrap();
    path
}

/// A line as the pass handed it on.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SeenLine {
    number: u64,
    offset: u64,
    len: u64,
    end: LineEnd,
}

/// A record as the pass handed it on.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SeenRecord {
    line: u64,
    offset: u64,
    time: Time,
    /// The timestamp as written: the bytes at its place in the line.
    written: Vec<u8>,
}

/// A visitor that keeps everything.
#[derive(Default)]
struct Seen {
    lines: Vec<SeenLine>,
    records: Vec<SeenRecord>,
}

impl Visitor for Seen {
    fn line(&mut self, line: Line<'_>, record: Option<RecordStart>) -> ControlFlow<()> {
        self.lines.push(SeenLine {
            number: line.number,
            offset: line.offset,
            len: line.len,
            end: line.end,
        });
        if let Some(record) = record {
            self.records.push(SeenRecord {
                line: line.number,
                offset: line.offset,
                time: record.time,
                written: line.bytes[record.at..record.at + record.len].to_vec(),
            });
        }
        ControlFlow::Continue(())
    }
}

/// Everything a pass over a whole file hands on.
fn pass_over(path: &Path, format: Option<Format>, first_year: i32) -> Seen {
    let mut seen = Seen::default();
    let reader = LineReader::new(File::open(path).unwrap());
    let mut carried = CarriedYear::starting_in(first_year);
    pass(reader, format, &mut carried, &mut seen).unwrap();
    seen
}

/// The year of a time.
fn year_of(time: Time) -> i32 {
    time.to_iso(false)[..4].parse().unwrap()
}

/// The time of a line that starts with a timestamp of the family, found with the parser
/// alone.
fn naive_time(family: Family, line: &[u8]) -> Option<Time> {
    match parse_timestamp(family, line, 0)?.when {
        When::Time(time) => Some(time),
        When::NoYear(_) => None,
    }
}

/// The checkpoints that a naive split of the bytes gives, for a file where the family is at
/// the start of the line.
fn naive_checkpoints(data: &[u8], family: Family, every: u64) -> Vec<Checkpoint> {
    let mut checkpoints = Vec::new();
    let mut highest: Option<Time> = None;
    let mut records = 0;
    for (index, (offset, line)) in naive_lines(data).into_iter().enumerate() {
        if (index as u64).is_multiple_of(every) {
            checkpoints.push(Checkpoint {
                line: index as u64 + 1,
                offset,
                time: highest,
                records,
            });
        }
        let time = naive_time(family, line);
        highest = highest.max(time);
        records += u64::from(time.is_some());
    }
    checkpoints
}

/// The lines of the records that are earlier than the clock before them: the latest time
/// of the records above them.
fn late_lines(records: &[SeenRecord]) -> Vec<u64> {
    let mut clock: Option<Time> = None;
    let mut late = Vec::new();
    for record in records {
        if clock.is_some_and(|clock| record.time < clock) {
            late.push(record.line);
        }
        clock = clock.max(Some(record.time));
    }
    late
}

// ------------------------------------------------------- the files of testdata/

#[test]
fn every_file_with_a_family_has_the_totals_of_its_facts() {
    let mut checked = 0;
    for (name, facts) in logs() {
        let Some(family) = facts.get("family").filter(|&family| family != "none") else {
            continue;
        };
        // A syslog file does not say its year, so the facts do.
        let options = IndexOptions {
            time_format: None,
            year: facts
                .get("year_of_last_record")
                .map(|_| facts.number("year_of_last_record") as i32),
        };
        assert_eq!(family == "syslog", options.year.is_some(), "{name}");

        let path = testdata(&name);
        let index = index_of(&path, &options);
        let totals = &index.totals;
        assert_eq!(totals.bytes, fs::metadata(&path).unwrap().len(), "{name}");
        assert_eq!(totals.lines, facts.number("lines"), "{name}");
        assert_eq!(totals.records, facts.number("records"), "{name}");
        assert_eq!(index.detection.origin, Origin::Detected, "{name}");
        assert_eq!(
            index.detection.format.unwrap().family.name(),
            family,
            "{name}"
        );

        let (first, last) = first_and_last(&index);
        assert_eq!(first, facts.text("first_time_iso"), "{name}");
        assert_eq!(last, facts.text("last_time_iso"), "{name}");
        let first = totals.first_record.as_ref().unwrap();
        let last = totals.last_record.as_ref().unwrap();
        assert_eq!(first.written, facts.text("first_time"), "{name}");
        assert_eq!(last.written, facts.text("last_time"), "{name}");

        let out_of_order = facts
            .get("out_of_order")
            .map_or(0, |_| facts.number("out_of_order"));
        assert_eq!(totals.out_of_order, out_of_order, "{name}");

        // These files are read in one pass, or in two when the year had to be moved.
        assert!(
            index.bytes_read == totals.bytes || index.bytes_read == 2 * totals.bytes,
            "{name}"
        );
        assert_eq!(index.file.size, totals.bytes, "{name}");
        assert_eq!(index.checkpoints.len(), 1, "{name}");
        checked += 1;
    }
    // Five logs of step 1, twelve of the fourteen hard files and the three files of step 3.
    assert_eq!(checked, 20);
}

#[test]
fn the_logs_of_step_1_have_every_line_as_a_record_and_none_out_of_order() {
    for name in [
        "iso8601.log",
        "datetime.log",
        "syslog.log",
        "access.log",
        "epoch.log",
    ] {
        let facts = Facts::of(name);
        let options = match name {
            "syslog.log" => year(facts.number("year_of_last_record") as i32),
            _ => NO_OPTIONS,
        };
        let index = index_of(&testdata(name), &options);
        let totals = &index.totals;
        assert_eq!(totals.records, totals.lines, "{name}");
        // Two records with the same time are in order.
        assert_eq!(facts.numbers("same_time_lines").len(), 2, "{name}");
        assert_eq!(totals.out_of_order, 0, "{name}");
        assert_eq!(totals.lines_before_first_record, 0, "{name}");
        assert_eq!(totals.crlf_lines, 0, "{name}");
        assert_eq!(totals.first_record.as_ref().unwrap().line, 1, "{name}");
        assert_eq!(
            totals.last_record.as_ref().unwrap().line,
            totals.lines,
            "{name}"
        );
    }
}

#[test]
fn stacktrace_log_has_its_records_under_a_banner() {
    let facts = Facts::of("stacktrace.log");
    let path = testdata("stacktrace.log");
    let index = index_of(&path, &NO_OPTIONS);
    let totals = &index.totals;

    assert_eq!(
        totals.lines_before_first_record,
        facts.number("lines_before_first_record")
    );
    assert_eq!(totals.lines_before_first_record, 2);
    assert!(totals.records < totals.lines);
    assert_eq!(totals.first_record.as_ref().unwrap().line, 3);
    assert_eq!(totals.last_record.as_ref().unwrap().line, 31);

    // The first line of every record.
    let seen = pass_over(&path, index.detection.format, 0);
    let record_lines: Vec<u64> = seen.records.iter().map(|record| record.line).collect();
    assert_eq!(record_lines, facts.numbers("record_lines"));
    assert!(!record_lines.contains(&facts.number("trap_line")));
    assert_eq!(seen.lines.len() as u64, totals.lines);

    // A record is handed on with the offset of its first line and its timestamp.
    let data = fs::read(&path).unwrap();
    let naive = naive_lines(&data);
    for record in &seen.records {
        let (offset, line) = naive[record.line as usize - 1];
        assert_eq!(record.offset, offset);
        assert_eq!(record.written, line[..23]);
        assert_eq!(Some(record.time), naive_time(Family::Datetime, line));
    }
}

#[test]
fn crlf_log_reads_as_its_twin_with_unix_line_ends() {
    let facts = Facts::of("crlf.log");
    let index = index_of(&testdata("crlf.log"), &NO_OPTIONS);
    assert_eq!(index.totals.crlf_lines, facts.number("crlf_lines"));
    assert_eq!(index.totals.crlf_lines, index.totals.lines);

    let mut data = fs::read(testdata("crlf.log")).unwrap();
    data.retain(|&byte| byte != b'\r');
    let twin = index_of(&written("crlf-twin.log", &data), &NO_OPTIONS);
    assert_eq!(twin.totals.crlf_lines, 0);
    assert_eq!(twin.totals.lines, index.totals.lines);
    assert_eq!(twin.totals.records, index.totals.records);
    assert_eq!(twin.totals.first_record, index.totals.first_record);
    assert_eq!(twin.totals.last_record, index.totals.last_record);
    assert_eq!(twin.totals.longest_line, index.totals.longest_line);
    assert_eq!(twin.totals.bytes + 20, index.totals.bytes);
}

#[test]
fn the_hard_bytes_stop_nothing() {
    // The last line has no line end, and it is a line and a record.
    let facts = Facts::of("no-newline.log");
    assert_eq!(facts.text("ends_with_line_end"), "no");
    let index = index_of(&testdata("no-newline.log"), &NO_OPTIONS);
    assert_eq!(index.totals.lines, 10);
    assert_eq!(index.totals.records, 10);
    let last = index.totals.last_record.as_ref().unwrap();
    assert_eq!(
        (last.line, last.written.as_str()),
        (10, "2026-03-14 09:15:07.594")
    );

    // The byte order mark is not part of line 1.
    let index = index_of(&testdata("bom.log"), &NO_OPTIONS);
    assert_eq!(index.totals.lines_before_first_record, 0);
    assert_eq!(index.totals.first_record.as_ref().unwrap().line, 1);
    assert_eq!(
        index.checkpoints,
        [Checkpoint {
            line: 1,
            offset: 3,
            time: None,
            records: 0
        }]
    );
    assert_eq!(index.file.head[..3], [0xEF, 0xBB, 0xBF]);

    // The bytes that are not UTF-8 are in lines that are records all the same.
    let facts = Facts::of("invalid-utf8.log");
    let path = testdata("invalid-utf8.log");
    let index = index_of(&path, &NO_OPTIONS);
    assert_eq!((index.totals.lines, index.totals.records), (8, 8));
    let seen = pass_over(&path, index.detection.format, 0);
    for line in facts.numbers("invalid_lines") {
        assert!(seen.records.iter().any(|record| record.line == line));
    }
}

#[test]
fn out_of_order_log_has_its_late_records_and_checkpoints_that_never_go_down() {
    let facts = Facts::of("out-of-order.log");
    let path = testdata("out-of-order.log");
    let data = fs::read(&path).unwrap();

    for every in [4, 1] {
        let store = Store::new().checkpoint_every(every);
        let index = store.index(&path, &NO_OPTIONS, never).unwrap();
        assert_eq!(index.totals.out_of_order, facts.number("out_of_order"));
        assert_eq!(index.totals.out_of_order, 3);

        assert_eq!(index.checkpoints.len() as u64, 20_u64.div_ceil(every));
        assert!(
            index
                .checkpoints
                .windows(2)
                .all(|pair| pair[0].time <= pair[1].time),
            "every {every} lines"
        );
        assert_eq!(
            index.checkpoints,
            naive_checkpoints(&data, Family::Iso8601, every)
        );
    }

    // Line 6 is late: the checkpoint of line 7 has the time of line 5, not of line 6.
    let index = Store::new()
        .checkpoint_every(1)
        .index(&path, &NO_OPTIONS, never)
        .unwrap();
    let time_of = |line: usize| naive_time(Family::Iso8601, naive_lines(&data)[line - 1].1);
    assert_eq!(index.checkpoints[6].line, 7);
    assert_eq!(index.checkpoints[6].time, time_of(5));
    assert!(time_of(6) < time_of(5));

    // The late records, by the pass.
    let seen = pass_over(&path, index.detection.format, 0);
    assert_eq!(
        late_lines(&seen.records),
        facts.numbers("out_of_order_lines")
    );
}

#[test]
fn late_burst_log_has_its_burst_out_of_order_and_checkpoints_that_never_go_down() {
    let facts = Facts::of("late-burst.log");
    let path = testdata("late-burst.log");
    let data = fs::read(&path).unwrap();

    let store = Store::new().checkpoint_every(4);
    let index = store.index(&path, &NO_OPTIONS, never).unwrap();
    assert_eq!(index.totals.out_of_order, facts.number("out_of_order"));
    assert_eq!(index.totals.out_of_order, 6);

    assert_eq!(index.checkpoints.len(), 6);
    assert!(
        index
            .checkpoints
            .windows(2)
            .all(|pair| pair[0].time <= pair[1].time)
    );
    assert_eq!(
        index.checkpoints,
        naive_checkpoints(&data, Family::Iso8601, 4)
    );
    // The checkpoint of line 17 is inside the burst: it has the time of line 13, the
    // record above the burst.
    let time_of = |line: usize| naive_time(Family::Iso8601, naive_lines(&data)[line - 1].1);
    assert_eq!(index.checkpoints[4].line, 17);
    assert_eq!(index.checkpoints[4].time, time_of(13));
    assert!(time_of(16) < time_of(13));

    // Every line of the burst is earlier than the clock, and only the first of them is
    // earlier than the record before it.
    let seen = pass_over(&path, index.detection.format, 0);
    let late = late_lines(&seen.records);
    assert_eq!(late, facts.numbers("out_of_order_lines"));
    assert_eq!(late, [14, 15, 16, 17, 18, 19]);
    let earlier_than_the_record_before = seen
        .records
        .windows(2)
        .filter(|pair| pair[1].time < pair[0].time)
        .count();
    assert_eq!(earlier_than_the_record_before, 1);
}

#[test]
fn a_record_is_out_of_order_when_it_is_earlier_than_the_clock() {
    // 40, 10, 20 and 41 seconds after 09:15. The third is later than the record before it,
    // and earlier than the first.
    let data = b"2026-03-14 09:15:40 INFO one\n\
                 2026-03-14 09:15:10 INFO two\n\
                 2026-03-14 09:15:20 INFO three\n\
                 2026-03-14 09:15:41 INFO four\n";
    let path = written("earlier-than-the-clock.log", data);
    let store = Store::new().checkpoint_every(1);
    let index = store.index(&path, &NO_OPTIONS, never).unwrap();
    assert_eq!(index.totals.records, 4);
    assert_eq!(index.totals.out_of_order, 2);

    let seen = pass_over(&path, index.detection.format, 0);
    assert_eq!(late_lines(&seen.records), [2, 3]);
    // The clock stands at the first record until the fourth.
    let time_of = |line: usize| Some(seen.records[line - 1].time);
    let clocks: Vec<Option<Time>> = index.checkpoints.iter().map(|at| at.time).collect();
    assert_eq!(clocks, [None, time_of(1), time_of(1), time_of(1)]);

    // Two records with the same time are in order.
    let data = b"2026-03-14 09:15:40 INFO one\n\
                 2026-03-14 09:15:40 INFO two\n";
    let index = index_of(&written("same-time.log", data), &NO_OPTIONS);
    assert_eq!(index.totals.out_of_order, 0);
}

#[test]
fn no_timestamps_txt_has_lines_and_no_records() {
    let facts = Facts::of("no-timestamps.txt");
    let path = testdata("no-timestamps.txt");
    let index = index_of(&path, &NO_OPTIONS);
    let totals = &index.totals;
    assert_eq!(index.detection.format, None);
    assert_eq!(totals.lines, facts.number("lines"));
    assert_eq!(totals.lines, 18);
    assert_eq!(totals.records, 0);
    assert_eq!(totals.first_record, None);
    assert_eq!(totals.last_record, None);
    assert_eq!(totals.out_of_order, 0);
    assert_eq!(totals.lines_before_first_record, 18);
    assert_eq!(
        index.checkpoints,
        [Checkpoint {
            line: 1,
            offset: 0,
            time: None,
            records: 0
        }]
    );

    // A pass without a format hands on every line and no record.
    let seen = pass_over(&path, None, 0);
    assert_eq!(seen.lines.len(), 18);
    assert!(seen.records.is_empty());
}

#[test]
fn utf16_log_is_refused() {
    assert_eq!(Facts::of("utf16.log").text("refused"), "utf-16");
    let store = Store::new();
    for options in [NO_OPTIONS, time_format("datetime@start")] {
        let error = store
            .index(&testdata("utf16.log"), &options, never)
            .unwrap_err();
        assert!(matches!(error, Error::Utf16), "{error:?}");
    }
}

// ---------------------------------------------------------------------- the year

#[test]
fn syslog_newyear_log_has_the_right_year_on_both_sides() {
    let path = testdata("syslog-newyear.log");
    let index = index_of(&path, &year(2027));
    assert_eq!(
        first_and_last(&index),
        ("2026-12-31T23:58:07".into(), "2027-01-01T00:03:12".into())
    );
    assert_eq!(index.totals.records, 16);
    assert_eq!(index.totals.out_of_order, 0);
    // The first pass took the first record for 2027 and ended in 2028.
    assert_eq!(index.bytes_read, 2 * index.totals.bytes);

    // Line 8 is the last of 2026.
    let facts = Facts::of("syslog-newyear.log");
    let seen = pass_over(&path, index.detection.format, 2026);
    let last_of_2026 = seen
        .records
        .iter()
        .filter(|record| year_of(record.time) == 2026)
        .map(|record| record.line)
        .max();
    assert_eq!(last_of_2026, Some(facts.number("newyear_after_line")));
    assert!(
        seen.records[8..]
            .iter()
            .all(|record| year_of(record.time) == 2027)
    );
}

#[test]
fn the_year_of_a_syslog_file_comes_from_its_modified_time() {
    let ten_minutes = Duration::from_secs(600);
    let cases = [
        ("a", utc(2027, 1, 1) + ten_minutes, 2027),
        // The last record is three minutes after the modified time: the day of room.
        ("b", utc(2027, 1, 1), 2027),
        ("c", utc(2028, 6, 1), 2028),
    ];
    for (name, modified, last_year) in cases {
        let path = copy_modified(
            "syslog-newyear.log",
            &format!("newyear-{name}.log"),
            modified,
        );
        let index = index_of(&path, &NO_OPTIONS);
        assert_eq!(index.file.modified, modified, "{name}");
        assert_eq!(
            first_and_last(&index),
            (
                format!("{}-12-31T23:58:07", last_year - 1),
                format!("{last_year}-01-01T00:03:12")
            ),
            "{name}"
        );
        assert_eq!(index.totals.out_of_order, 0, "{name}");
    }

    // The 14th of March is after the 10th, so it was the year before.
    let path = copy_modified("syslog.log", "syslog-2025.log", utc(2026, 3, 10));
    let index = index_of(&path, &NO_OPTIONS);
    assert_eq!(
        first_and_last(&index),
        ("2025-03-14T09:15:04".into(), "2025-03-14T09:19:40".into())
    );
    assert_eq!(index.totals.records, 44);

    // The year of the caller comes before the modified time.
    let index = index_of(&path, &year(2026));
    assert_eq!(first_and_last(&index).1, "2026-03-14T09:19:40");
    assert_eq!(index.bytes_read, index.totals.bytes);
}

#[test]
fn a_leap_day_is_a_record_only_in_a_leap_year() {
    let data = b"Feb 28 10:00:00 demo-host job[7]: INFO one\n\
                 Feb 29 10:00:00 demo-host job[7]: INFO two\n\
                 Mar  1 10:00:00 demo-host job[7]: INFO three\n";
    let path = written("leap-day.log", data);

    let index = index_of(&path, &year(2024));
    assert_eq!(index.totals.records, 3);
    assert_eq!(
        first_and_last(&index),
        ("2024-02-28T10:00:00".into(), "2024-03-01T10:00:00".into())
    );

    // 2026 has no 29 February: the line belongs to the record above it.
    let index = index_of(&path, &year(2026));
    assert_eq!((index.totals.lines, index.totals.records), (3, 2));
    assert_eq!(
        first_and_last(&index),
        ("2026-02-28T10:00:00".into(), "2026-03-01T10:00:00".into())
    );
    let seen = pass_over(&path, index.detection.format, 2026);
    let record_lines: Vec<u64> = seen.records.iter().map(|record| record.line).collect();
    assert_eq!(record_lines, [1, 3]);
}

#[test]
fn a_pass_that_ends_in_another_year_runs_once_more() {
    let data = b"Dec 30 08:00:00 demo-host job[7]: INFO one\n\
                 Dec 31 08:00:00 demo-host job[7]: INFO two\n\
                 Jan  1 08:00:00 demo-host job[7]: INFO three\n\
                 Jan 20 08:00:00 demo-host job[7]: INFO four\n\
                 Feb 28 08:00:00 demo-host job[7]: INFO five\n\
                 Feb 29 08:00:00 demo-host job[7]: INFO six\n";
    let path = written("second-pass.log", data);

    // The first pass starts in 2024 and ends in 2025, which has no 29 February.
    let index = index_of(&path, &year(2024));
    assert_eq!(index.totals.records, 6);
    assert_eq!(
        first_and_last(&index),
        ("2023-12-30T08:00:00".into(), "2024-02-29T08:00:00".into())
    );
    assert_eq!(index.totals.last_record.as_ref().unwrap().line, 6);
    assert_eq!(index.bytes_read, 2 * data.len() as u64);

    // Asked with 2025, the leap day is no record in either pass.
    let index = index_of(&path, &year(2025));
    assert_eq!(index.totals.records, 5);
    assert_eq!(
        first_and_last(&index),
        ("2024-12-30T08:00:00".into(), "2025-02-28T08:00:00".into())
    );
}

#[test]
fn a_third_pass_never_runs() {
    // With the leap day the file ends a year later than without it: from December to
    // September, and then 29 February and the August after it.
    let data = b"Dec  1 08:00:00 demo-host job[7]: INFO one\n\
                 Jan  1 08:00:00 demo-host job[7]: INFO two\n\
                 Jul  1 08:00:00 demo-host job[7]: INFO three\n\
                 Sep  1 08:00:00 demo-host job[7]: INFO four\n\
                 Feb 29 08:00:00 demo-host job[7]: INFO five\n\
                 Aug  1 08:00:00 demo-host job[7]: INFO six\n";
    let path = written("third-pass.log", data);

    // The first pass starts in 2027. It has no 29 February in 2029, so August is a late
    // record of 2028: one year after the year that was asked for. The second pass starts in
    // 2026. Now 29 February is in 2028, a leap year, and August comes after it, in 2028
    // again. That stands.
    let index = index_of(&path, &year(2027));
    assert_eq!(index.bytes_read, 2 * data.len() as u64);
    assert_eq!(index.totals.records, 6);
    assert_eq!(index.totals.out_of_order, 0);
    assert_eq!(
        first_and_last(&index),
        ("2026-12-01T08:00:00".into(), "2028-08-01T08:00:00".into())
    );
}

#[test]
fn a_late_record_across_new_year_is_in_the_year_before() {
    let data = b"Dec 31 23:59:58 demo-host job[7]: INFO one\n\
                 Jan  1 00:00:01 demo-host job[8]: INFO two\n\
                 Dec 31 23:59:59 demo-host job[7]: INFO three\n\
                 Jan  1 00:00:02 demo-host job[8]: INFO four\n";
    let path = written("late-across-new-year.log", data);

    let store = Store::new().checkpoint_every(1);
    let index = store.index(&path, &year(2027), never).unwrap();
    assert_eq!(index.totals.records, 4);
    assert_eq!(index.totals.out_of_order, 1);
    assert_eq!(
        first_and_last(&index),
        ("2026-12-31T23:59:58".into(), "2027-01-01T00:00:02".into())
    );

    let first_year = year_of(index.totals.first_record.as_ref().unwrap().time);
    let seen = pass_over(&path, index.detection.format, first_year);
    let years: Vec<i32> = seen
        .records
        .iter()
        .map(|record| year_of(record.time))
        .collect();
    assert_eq!(years, [2026, 2027, 2026, 2027]);

    // The checkpoints hold the highest time before their line, so the late record of line 3
    // does not take them back.
    let times: Vec<Option<Time>> = index.checkpoints.iter().map(|at| at.time).collect();
    let time_of = |line: usize| Some(seen.records[line - 1].time);
    assert_eq!(times, [None, time_of(1), time_of(2), time_of(2)]);
}

// --------------------------------------------------------------- the checkpoints

#[test]
fn a_generated_log_of_4_mb_has_a_checkpoint_every_4_096_lines() {
    let (data, facts) = generated(4 * 1024 * 1024, 5);
    let path = written("checkpoints-4mb.log", &data);
    let index = index_of(&path, &NO_OPTIONS);
    let totals = &index.totals;

    // The totals are the facts of the generator.
    assert_eq!(totals.bytes, facts.bytes);
    assert_eq!(totals.lines, facts.lines);
    assert_eq!(totals.records, facts.records);
    assert_eq!(totals.longest_line, facts.longest_line_bytes);
    assert_eq!(totals.out_of_order, 0);
    assert_eq!(totals.crlf_lines, 0);
    assert_eq!(totals.lines_before_first_record, 0);
    let first = totals.first_record.as_ref().unwrap();
    let last = totals.last_record.as_ref().unwrap();
    assert_eq!(first.written, facts.first_time);
    assert_eq!(last.written, facts.last_time);
    assert_eq!(first.line, 1);
    assert_eq!(index.bytes_read, facts.bytes);

    // Checkpoint k is at line 1 + 4,096 k.
    assert_eq!(CHECKPOINT_LINES, 4_096);
    assert!(facts.lines > 10 * CHECKPOINT_LINES);
    assert_eq!(
        index.checkpoints.len() as u64,
        facts.lines.div_ceil(CHECKPOINT_LINES)
    );
    for (k, checkpoint) in index.checkpoints.iter().enumerate() {
        assert_eq!(checkpoint.line, 1 + 4_096 * k as u64);
    }

    // The offsets, the times and the counts of records are where a naive split of the
    // bytes puts them: checkpoint k counts the records before line 1 + 4,096 k.
    let naive = naive_lines(&data);
    let mut highest: Option<Time> = None;
    let mut records = 0;
    let mut next = 0;
    for (number, &(offset, line)) in (1..).zip(&naive) {
        if next < index.checkpoints.len() && index.checkpoints[next].line == number {
            assert_eq!(index.checkpoints[next].offset, offset, "line {number}");
            assert_eq!(index.checkpoints[next].time, highest, "line {number}");
            assert_eq!(index.checkpoints[next].records, records, "line {number}");
            next += 1;
        }
        let time = naive_time(Family::Datetime, line);
        highest = highest.max(time);
        records += u64::from(time.is_some());
    }
    assert_eq!(next, index.checkpoints.len());
    assert_eq!(Some(last.time), highest);
    assert_eq!(records, facts.records);
    assert!(index.checkpoints[1].time.is_some());
    assert_eq!(index.checkpoints[0].records, 0);
    // A generated log has stack traces, so a count of records is not a number of lines.
    assert!(facts.lines > facts.records);
    let last_checkpoint = index.checkpoints.last().unwrap();
    assert!(last_checkpoint.records < last_checkpoint.line - 1);

    // A pass from a checkpoint hands on the lines and the records from there.
    let whole = pass_over(&path, index.detection.format, 0);
    let from = index.checkpoints[3];
    let mut file = File::open(&path).unwrap();
    file.seek(SeekFrom::Start(from.offset)).unwrap();
    let mut rest = Seen::default();
    let reader = LineReader::at_line(file, from.offset, from.line);
    let mut carried = CarriedYear::starting_in(0);
    pass(reader, index.detection.format, &mut carried, &mut rest).unwrap();
    assert!(rest.lines == whole.lines[from.line as usize - 1..]);
    let skipped = whole
        .records
        .iter()
        .take_while(|record| record.line < from.line)
        .count();
    assert!(rest.records == whole.records[skipped..]);
    assert_eq!(whole.records.len() as u64, facts.records);

    fs::remove_file(&path).unwrap();
}

#[test]
fn a_checkpoint_of_stacktrace_log_counts_the_records_before_its_line() {
    let facts = Facts::of("stacktrace.log");
    let record_lines = facts.numbers("record_lines");
    let store = Store::new().checkpoint_every(4);
    let index = store
        .index(&testdata("stacktrace.log"), &NO_OPTIONS, never)
        .unwrap();

    // Lines 1, 5, 9 and so on, to line 29.
    assert_eq!(index.checkpoints.len(), 8);
    for checkpoint in &index.checkpoints {
        let before = record_lines
            .iter()
            .filter(|&&line| line < checkpoint.line)
            .count() as u64;
        assert_eq!(checkpoint.records, before, "line {}", checkpoint.line);
    }
    let counts: Vec<u64> = index.checkpoints.iter().map(|at| at.records).collect();
    // Line 9 starts a record, and the checkpoint of line 9 does not count it. Lines 12 to
    // 17 and 21 to 29 stand under a record.
    assert_eq!(counts, [0, 2, 4, 7, 7, 10, 10, 10]);
}

// --------------------------------------------------------------------- the store

/// The second index in every field but the bytes read and what detection reported about
/// its sample: those are taken from `whole`.
fn with_the_sample_of(index: &Index, whole: &Index) -> Index {
    assert_eq!(index.detection.format, whole.detection.format);
    assert_eq!(index.detection.origin, whole.detection.origin);
    let mut index = index.clone();
    index.bytes_read = whole.bytes_read;
    index.detection = whole.detection.clone();
    index
}

/// Where a pass goes on after the first `k` bytes of `data`: at the end of the last
/// complete line.
fn end_of_the_last_complete_line(data: &[u8], k: usize) -> usize {
    data[..k]
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(0, |at| at + 1)
}

#[test]
fn a_file_that_grows_at_any_byte_has_the_index_of_the_whole_file() {
    for name in ["stacktrace.log", "no-newline.log", "crlf.log"] {
        let data = fs::read(testdata(name)).unwrap();
        let path = temp(&format!("grows-{name}"));
        let mut went_on = 0;
        for k in 0..=data.len() {
            fs::write(&path, &data[..k]).unwrap();
            let store = Store::new().checkpoint_every(4);
            let first = store.index(&path, &NO_OPTIONS, never).unwrap();
            assert_eq!(first.totals.bytes, k as u64, "{name} at {k}");

            append(&path, &data[k..]);
            let second = store.index(&path, &NO_OPTIONS, never).unwrap();
            let whole = Store::new()
                .checkpoint_every(4)
                .index(&path, &NO_OPTIONS, never)
                .unwrap();
            assert_eq!(whole.bytes_read, data.len() as u64, "{name} at {k}");
            assert!(
                with_the_sample_of(&second, &whole) == *whole,
                "{name} at {k}: {second:#?}\n{whole:#?}"
            );
            // The counts of records in the checkpoints are part of that.
            let counts = |index: &Index| -> Vec<u64> {
                index.checkpoints.iter().map(|at| at.records).collect()
            };
            assert_eq!(counts(&second), counts(&whole), "{name} at {k}");

            // With a format, only the bytes after the last complete line were read.
            if first.detection.format.is_some() && k < data.len() {
                let from = end_of_the_last_complete_line(&data, k);
                assert_eq!(
                    second.bytes_read,
                    (data.len() - from) as u64,
                    "{name} at {k}"
                );
                went_on += 1;
            }
        }
        // All but the first bytes, where the file has no format yet.
        assert!(went_on > data.len() * 4 / 5, "{name}: {went_on}");
        fs::remove_file(&path).unwrap();
    }
}

#[test]
fn a_file_that_grows_twice_goes_on_twice() {
    let data = fs::read(testdata("stacktrace.log")).unwrap();
    let path = temp("grows-twice.log");
    let store = Store::new().checkpoint_every(4);
    let line_8 = naive_lines(&data)[7].0 as usize;
    // Inside a line twice, at the start of a line and then one byte before the end of the
    // file, one byte apart, a second time with nothing new, and inside the first record,
    // where the file has no format yet.
    let cases = [
        (700, 1_200),
        (line_8, data.len() - 1),
        (900, 901),
        (1_000, 1_000),
        (150, 151),
    ];
    for (a, b) in cases {
        fs::write(&path, &data[..a]).unwrap();
        store.index(&path, &NO_OPTIONS, never).unwrap();
        append(&path, &data[a..b]);
        let second = store.index(&path, &NO_OPTIONS, never).unwrap();
        assert_eq!(second.detection.format.is_some(), a != 150, "{a}, {b}");
        append(&path, &data[b..]);
        let third = store.index(&path, &NO_OPTIONS, never).unwrap();

        let whole = Store::new()
            .checkpoint_every(4)
            .index(&path, &NO_OPTIONS, never)
            .unwrap();
        assert!(with_the_sample_of(&third, &whole) == *whole, "{a}, {b}");
        // Without a format the file is read again from the start.
        let from = match second.detection.format {
            Some(_) => end_of_the_last_complete_line(&data, b),
            None => 0,
        };
        assert_eq!(third.bytes_read, (data.len() - from) as u64, "{a}, {b}");
    }
    fs::remove_file(&path).unwrap();
}

#[test]
fn the_second_call_reads_only_the_new_bytes() {
    const GROWTH: usize = 100 * 1024;
    let (data, facts) = generated(1024 * 1024 + GROWTH as u64, 3);
    let old = data.len() - GROWTH;
    let path = written("grows-1mb.log", &data[..old]);

    let store = Store::new();
    let first = store.index(&path, &NO_OPTIONS, never).unwrap();
    assert_eq!(first.bytes_read, old as u64);
    assert!(first.totals.lines < facts.lines);

    append(&path, &data[old..]);
    let second = store.index(&path, &NO_OPTIONS, never).unwrap();
    println!("the second call read {} bytes", second.bytes_read);
    assert!(second.bytes_read >= GROWTH as u64);
    assert!(second.bytes_read < 101 * 1024);

    assert_eq!(second.totals.bytes, facts.bytes);
    assert_eq!(second.totals.lines, facts.lines);
    assert_eq!(second.totals.records, facts.records);
    assert_eq!(second.totals.longest_line, facts.longest_line_bytes);
    let last = second.totals.last_record.as_ref().unwrap();
    assert_eq!(last.written, facts.last_time);
    let whole = index_of(&path, &NO_OPTIONS);
    assert!(with_the_sample_of(&second, &whole) == *whole);

    fs::remove_file(&path).unwrap();
}

#[test]
fn a_file_that_did_not_change_is_not_read() {
    let path = written(
        "unchanged.log",
        &fs::read(testdata("datetime.log")).unwrap(),
    );
    let store = Store::new();
    let asked = Cell::new(0);
    let count = || {
        asked.set(asked.get() + 1);
        false
    };

    let first = store.index(&path, &NO_OPTIONS, count).unwrap();
    assert!(asked.get() > 0);

    // The stop function is asked before each read, and it is not asked.
    asked.set(0);
    let second = store.index(&path, &NO_OPTIONS, count).unwrap();
    assert_eq!(asked.get(), 0);
    assert!(Arc::ptr_eq(&first, &second));

    // Another spelling of the path is the same file.
    let folder = path.parent().unwrap();
    let spelled = folder
        .join(".")
        .join("..")
        .join("index")
        .join("unchanged.log");
    assert_ne!(spelled, path);
    let third = store.index(&spelled, &NO_OPTIONS, count).unwrap();
    assert_eq!(asked.get(), 0);
    assert!(Arc::ptr_eq(&first, &third));
}

#[test]
fn a_shorter_file_gets_a_new_index() {
    let data = fs::read(testdata("datetime.log")).unwrap();
    let path = written("shorter.log", &data);
    let store = Store::new();
    let first = store.index(&path, &NO_OPTIONS, never).unwrap();
    assert_eq!(first.totals.lines, 50);

    // The first twenty lines.
    let (cut, _) = naive_lines(&data)[20];
    fs::write(&path, &data[..cut as usize]).unwrap();
    let second = store.index(&path, &NO_OPTIONS, never).unwrap();
    assert!(!Arc::ptr_eq(&first, &second));
    assert_eq!(second.totals.lines, 20);
    assert_eq!(second.totals.records, 20);
    assert_eq!(second.totals.last_record.as_ref().unwrap().line, 20);
    assert_eq!(second.bytes_read, cut);
    assert!(*second == *index_of(&path, &NO_OPTIONS));
}

#[test]
fn a_larger_file_with_another_start_gets_a_new_index() {
    // A file under 4 KB: the bytes it had are compared.
    let old = fs::read(testdata("datetime.log")).unwrap();
    assert!(old.len() < 4_096);
    // The same lines with another first line, and ten lines more.
    let mut new = b"2026-03-15 07:00:00,000 [main] INFO  Another morning\n".to_vec();
    new.extend_from_slice(&old[naive_lines(&old)[1].0 as usize..]);
    new.extend(b"2026-03-15 07:00:01,000 [main] INFO  One more line\n".repeat(10));
    assert!(new.len() > old.len());

    let path = written("another-start.log", &old);
    let store = Store::new();
    let first = store.index(&path, &NO_OPTIONS, never).unwrap();
    fs::write(&path, &new).unwrap();
    let second = store.index(&path, &NO_OPTIONS, never).unwrap();
    assert!(!Arc::ptr_eq(&first, &second));
    assert_eq!(second.bytes_read, new.len() as u64);
    assert_eq!(second.totals.lines, 60);
    assert_eq!(
        second.totals.first_record.as_ref().unwrap().written,
        "2026-03-15 07:00:00,000"
    );
    // The first line is a day later than the 49 lines of the old file that follow it, so
    // each of them is earlier than the clock.
    assert_eq!(second.totals.out_of_order, 49);
    assert!(*second == *index_of(&path, &NO_OPTIONS));

    // A file over 4 KB: its first 4 KB are compared. One byte of line 1 differs.
    let (old, _) = generated(64 * 1024, 8);
    let mut new = old.clone();
    new[30] ^= 1;
    new.extend_from_slice(&old[..naive_lines(&old)[100].0 as usize]);

    let path = written("another-start-64kb.log", &old);
    let first = store.index(&path, &NO_OPTIONS, never).unwrap();
    fs::write(&path, &new).unwrap();
    let second = store.index(&path, &NO_OPTIONS, never).unwrap();
    assert_eq!(second.bytes_read, new.len() as u64);
    assert_eq!(second.totals.lines, first.totals.lines + 100);
    assert!(*second == *index_of(&path, &NO_OPTIONS));
    assert_eq!(second.file.head, new[..4_096]);
}

#[test]
fn a_file_that_had_no_format_and_grows_into_one_has_records() {
    let path = written("grows-into-a-format.log", b"==== demo 1.0 ====\n");
    let store = Store::new();
    let first = store.index(&path, &NO_OPTIONS, never).unwrap();
    assert_eq!(first.detection.format, None);
    assert_eq!((first.totals.lines, first.totals.records), (1, 0));

    append(&path, &b"2026-03-14 09:15:02 INFO Started\n".repeat(5));
    let second = store.index(&path, &NO_OPTIONS, never).unwrap();
    assert_eq!(
        second.detection.format,
        Some(Format {
            family: Family::Datetime,
            place: Place::Start
        })
    );
    assert_eq!((second.totals.lines, second.totals.records), (6, 5));
    assert_eq!(second.totals.lines_before_first_record, 1);
    // The file was detected and read again from the start.
    assert_eq!(second.bytes_read, second.totals.bytes);
    assert!(*second == *index_of(&path, &NO_OPTIONS));
}

#[test]
fn two_formats_for_one_file_are_two_indexes() {
    let path = testdata("datetime.log");
    let store = Store::new();
    let detected = store.index(&path, &NO_OPTIONS, never).unwrap();
    let as_syslog = store
        .index(&path, &time_format("syslog@start"), never)
        .unwrap();
    let with_year = store.index(&path, &year(2026), never).unwrap();

    assert_eq!(detected.totals.records, 50);
    assert_eq!(as_syslog.totals.records, 0);
    assert_eq!(as_syslog.detection.origin, Origin::Given);
    assert_eq!(as_syslog.totals.lines_before_first_record, 50);
    assert!(!Arc::ptr_eq(&detected, &with_year));
    assert!(*detected == *with_year);

    // Each is kept beside the others.
    for (options, index) in [
        (NO_OPTIONS, &detected),
        (time_format("syslog@start"), &as_syslog),
        (year(2026), &with_year),
    ] {
        let again = store.index(&path, &options, never).unwrap();
        assert!(Arc::ptr_eq(&again, index));
    }
}

#[test]
fn eight_threads_that_ask_for_one_file_wait_for_one_pass() {
    let (data, _) = generated(4 * 1024 * 1024, 21);
    let path = written("eight-threads.log", &data);

    // How often one pass asks whether to stop: once before each read.
    let asked = AtomicU64::new(0);
    let count = || {
        asked.fetch_add(1, Ordering::Relaxed);
        false
    };
    Store::new().index(&path, &NO_OPTIONS, count).unwrap();
    let one_pass = asked.swap(0, Ordering::Relaxed);
    assert!(one_pass >= 4, "{one_pass}");

    let store = Store::new();
    let barrier = Barrier::new(8);
    let indexes: Vec<Arc<Index>> = thread::scope(|scope| {
        let threads: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    barrier.wait();
                    store.index(&path, &NO_OPTIONS, count).unwrap()
                })
            })
            .collect();
        threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect()
    });

    assert_eq!(asked.load(Ordering::Relaxed), one_pass);
    assert!(indexes.iter().all(|index| Arc::ptr_eq(index, &indexes[0])));
    assert_eq!(indexes[0].bytes_read, data.len() as u64);

    fs::remove_file(&path).unwrap();
}

#[test]
fn callers_for_different_files_do_not_wait_for_each_other() {
    let path = testdata("datetime.log");
    let other = testdata("iso8601.log");
    let store = Store::new();
    // While the pass over one file stands still, another file is asked for.
    let mut inner = None;
    store
        .index(&path, &NO_OPTIONS, || {
            inner.get_or_insert_with(|| store.index(&other, &NO_OPTIONS, never).unwrap());
            false
        })
        .unwrap();
    assert_eq!(inner.unwrap().totals.lines, 48);
}

#[test]
fn a_stopped_pass_keeps_nothing() {
    let (data, facts) = generated(3 * 1024 * 1024, 4);
    let old = 2 * 1024 * 1024;
    let path = written("stopped.log", &data[..old]);
    let store = Store::new();

    // A stop on the third question: the first buffer of 1 MB was read by then.
    let stop_at_third = || {
        let mut asked = 0;
        move || {
            asked += 1;
            asked == 3
        }
    };
    let error = store
        .index(&path, &NO_OPTIONS, stop_at_third())
        .unwrap_err();
    assert!(matches!(error, Error::Stopped), "{error:?}");
    assert_eq!(error.to_string(), "the pass was stopped");

    // Nothing was kept: the next call reads the whole file.
    let first = store.index(&path, &NO_OPTIONS, never).unwrap();
    assert_eq!(first.bytes_read, old as u64);

    // A stop while a grown file is read on: the old index stays.
    append(&path, &data[old..]);
    let error = store.index(&path, &NO_OPTIONS, || true).unwrap_err();
    assert!(matches!(error, Error::Stopped), "{error:?}");
    let second = store.index(&path, &NO_OPTIONS, never).unwrap();
    assert!(second.bytes_read < (data.len() - old) as u64 + 200);
    assert_eq!(second.totals.lines, facts.lines);
    assert_eq!(second.totals.records, facts.records);
    let whole = index_of(&path, &NO_OPTIONS);
    assert!(with_the_sample_of(&second, &whole) == *whole);

    fs::remove_file(&path).unwrap();
}

#[test]
fn a_missing_path_and_a_folder_have_their_own_messages() {
    let store = Store::new();

    let missing = temp("no-such-file.log");
    let error = store.index(&missing, &NO_OPTIONS, never).unwrap_err();
    assert!(
        matches!(&error, Error::NotFound(path) if *path == missing),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        format!(
            "{} does not exist. Check the path. A relative path starts at the folder \
             liepa-log runs in",
            missing.display()
        )
    );

    let folder = temp("");
    let error = store.index(&folder, &NO_OPTIONS, never).unwrap_err();
    assert!(
        matches!(&error, Error::IsFolder(path) if *path == folder),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        format!(
            "{} is a folder, not a file. Pass the path of a file in it",
            folder.display()
        )
    );

    // The path is named as the caller wrote it.
    let relative = Path::new("no-such-folder/app.log");
    let error = store.index(relative, &NO_OPTIONS, never).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("no-such-folder/app.log does not exist. "),
        "{error}"
    );
}

#[test]
fn an_empty_file_has_no_lines_and_no_checkpoint() {
    let path = written("empty.log", b"");
    let index = index_of(&path, &NO_OPTIONS);
    let totals = &index.totals;
    assert_eq!((totals.bytes, totals.lines, totals.records), (0, 0, 0));
    assert_eq!(totals.longest_line, 0);
    assert_eq!(totals.lines_before_first_record, 0);
    assert_eq!(totals.first_record, None);
    assert_eq!(index.detection.format, None);
    assert_eq!(index.detection.sampled_lines, 0);
    // A checkpoint is the place of a line, and there is no line.
    assert!(index.checkpoints.is_empty());
    assert_eq!(index.file.head, b"");
    assert_eq!(index.bytes_read, 0);

    // It grows like any other file.
    let store = Store::new();
    store.index(&path, &NO_OPTIONS, never).unwrap();
    append(&path, b"2026-03-14 09:15:02 INFO Started\n");
    let index = store.index(&path, &NO_OPTIONS, never).unwrap();
    assert_eq!((index.totals.lines, index.totals.records), (1, 1));
    assert_eq!(index.checkpoints.len(), 1);
}

#[test]
fn a_line_of_3_mb_between_two_records_is_counted_in_full() {
    const LONG: usize = 3 * 1024 * 1024;
    const { assert!(LONG > LINE_BUFFER_BYTES) };
    let mut data = b"2026-03-14 09:15:02.100 INFO  before\n".to_vec();
    let long_at = data.len();
    data.extend(std::iter::repeat_n(b'x', LONG));
    data.push(b'\n');
    let last_at = data.len();
    data.extend_from_slice(b"2026-03-14 09:15:03.200 INFO  after\n");
    let path = written("long-line.log", &data);

    let store = Store::new().checkpoint_every(1);
    let index = store.index(&path, &NO_OPTIONS, never).unwrap();
    let totals = &index.totals;
    assert_eq!((totals.lines, totals.records), (3, 2));
    assert_eq!(totals.longest_line, LONG as u64);
    assert_eq!(totals.bytes, data.len() as u64);
    assert_eq!(index.bytes_read, data.len() as u64);
    let last = totals.last_record.as_ref().unwrap();
    assert_eq!(
        (last.line, last.written.as_str()),
        (3, "2026-03-14 09:15:03.200")
    );
    let offsets: Vec<u64> = index.checkpoints.iter().map(|at| at.offset).collect();
    assert_eq!(offsets, [0, long_at as u64, last_at as u64]);

    // The file goes on after the long line too.
    append(&path, b"2026-03-14 09:15:04.300 INFO  later\n");
    let index = store.index(&path, &NO_OPTIONS, never).unwrap();
    assert_eq!((index.totals.lines, index.totals.records), (4, 3));
    assert_eq!(index.totals.longest_line, LONG as u64);
    assert_eq!(index.bytes_read, 36);

    fs::remove_file(&path).unwrap();
}

// ------------------------------------------------------------------- the speed

/// Builds the index of `target/bench/gen-1gb.log` five times, each time in a new store, and
/// prints the seconds, to stand beside variant C of `docs/scan-benchmark.md`.
#[test]
#[ignore = "reads the 1 GB file of the benchmark"]
fn speed_of_the_index_on_the_1_gb_file() {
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
    let number = |key: &str| json_value(&facts, key).parse::<u64>().unwrap();

    // The first seconds of work after a pause are slower: two seconds of plain reads.
    let warm = Instant::now();
    let mut buf = vec![0u8; LINE_BUFFER_BYTES];
    while warm.elapsed() < Duration::from_secs(2) {
        let mut file = File::open(&path).unwrap();
        while file.read(&mut buf).unwrap() > 0 {}
    }

    let mut seconds = Vec::new();
    let mut checkpoints = 0;
    for run in 1..=5 {
        let start = Instant::now();
        let index = Store::new().index(&path, &NO_OPTIONS, never).unwrap();
        let elapsed = start.elapsed().as_secs_f64();
        println!("run {run}: {elapsed:.4} s");
        seconds.push(elapsed);

        let totals = &index.totals;
        assert_eq!(totals.bytes, number("bytes"));
        assert_eq!(totals.lines, number("lines"));
        assert_eq!(totals.records, number("records"));
        assert_eq!(totals.longest_line, number("longest_line_bytes"));
        assert_eq!(totals.out_of_order, 0);
        let first = totals.first_record.as_ref().unwrap();
        let last = totals.last_record.as_ref().unwrap();
        assert_eq!(first.written, json_value(&facts, "first_time"));
        assert_eq!(last.written, json_value(&facts, "last_time"));
        assert_eq!(index.bytes_read, totals.bytes);
        checkpoints = index.checkpoints.len();
        assert_eq!(checkpoints as u64, totals.lines.div_ceil(CHECKPOINT_LINES));
    }
    seconds.sort_by(f64::total_cmp);
    println!(
        "minimum {:.4} s, median {:.4} s, {checkpoints} checkpoints",
        seconds[0], seconds[2]
    );
}
