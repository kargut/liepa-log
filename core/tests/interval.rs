//! The two ends of an interval, and the walk over its records.
//!
//! Both are checked against a naive calculation that splits the bytes of a file at `\n` and
//! holds the time of every record in memory.

mod common;

use std::fs::{self, File};
use std::io::Read;
use std::ops::{ControlFlow, Range};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{Facts, generated, json_value, naive_lines, testdata};
use liepa_log_core::{
    ClockRecord, Collector, Error, Format, Index, IndexOptions, Interval, LINE_BUFFER_BYTES,
    Record, Span, Store, Time, TimeFormat, When, find_timestamp, locate_interval, walk,
};

// ------------------------------------------------------------------ the helpers

const NO_OPTIONS: IndexOptions = IndexOptions {
    time_format: None,
    year: None,
};

/// The files that the ends and the walk are checked on, each with checkpoints every 4
/// lines. The syslog file does not say its year, so its facts do.
const FILES: [&str; 7] = [
    "datetime.log",
    "stacktrace.log",
    "out-of-order.log",
    "late-burst.log",
    "syslog-newyear.log",
    "access.log",
    "two-days.log",
];

/// The stop function of a caller that never stops.
fn never() -> bool {
    false
}

/// Writes a file that a test made and returns its path. Every test names its own files.
fn written(name: &str, data: &[u8]) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("interval");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    fs::write(&path, data).unwrap();
    path
}

/// An interval with both ends, one of them or none.
fn interval(from: Option<Time>, to: Option<Time>) -> Interval {
    Interval { from, to }
}

/// A record as the naive calculation has it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Naive {
    /// The number of its first line.
    line: u64,
    /// The offset of that line.
    offset: u64,
    time: Time,
    /// The latest time of the records up to this one.
    clock: Time,
    /// The lines that stand under it.
    lines_under: u64,
}

/// Every record of `data`, found with the function that finds a timestamp alone. A syslog
/// timestamp is of 2026 in December and of 2027 otherwise, as in `syslog-newyear.log`.
fn naive_records(data: &[u8], format: Format) -> Vec<Naive> {
    let mut records: Vec<Naive> = Vec::new();
    let mut clock: Option<Time> = None;
    for (number, (offset, bytes)) in (1..).zip(naive_lines(data)) {
        let time = find_timestamp(format, bytes).and_then(|(_, timestamp)| match timestamp.when {
            When::Time(time) => Some(time),
            When::NoYear(written) => {
                written.in_year(if written.month() == 12 { 2026 } else { 2027 })
            }
        });
        match (time, records.last_mut()) {
            (Some(time), _) => {
                clock = clock.max(Some(time));
                records.push(Naive {
                    line: number,
                    offset,
                    time,
                    clock: clock.unwrap(),
                    lines_under: 0,
                });
            }
            (None, Some(last)) => last.lines_under += 1,
            // A line before the first record.
            (None, None) => {}
        }
    }
    records
}

/// What is compared of a place that was found for an interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
    first_line: u64,
    offset: u64,
    end_offset: u64,
    last_line: u64,
    records: u64,
}

impl Place {
    fn of(span: &Span) -> Place {
        Place {
            first_line: span.first_line,
            offset: span.offset,
            end_offset: span.end_offset,
            last_line: span.last_line,
            records: span.records,
        }
    }
}

/// A file with its index and its naive records.
struct Log {
    name: String,
    path: PathBuf,
    data: Vec<u8>,
    index: Arc<Index>,
    /// How many lines the naive split gives.
    lines: u64,
    naive: Vec<Naive>,
}

impl Log {
    /// A file at a path, with its index from a new store.
    fn at(path: PathBuf, options: &IndexOptions, checkpoint_lines: u64) -> Log {
        let index = Store::new()
            .checkpoint_every(checkpoint_lines)
            .index(&path, options, never)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let data = fs::read(&path).unwrap();
        let format = index.detection.format.expect("a file with a format");
        let naive = naive_records(&data, format);
        assert_eq!(naive.len() as u64, index.totals.records);
        Log {
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
            lines: naive_lines(&data).len() as u64,
            path,
            data,
            index,
            naive,
        }
    }

    /// A file of `testdata/` with checkpoints every 4 lines.
    fn of(name: &str) -> Log {
        let facts = Facts::of(name);
        let options = IndexOptions {
            time_format: None,
            year: facts
                .get("year_of_last_record")
                .map(|_| facts.number("year_of_last_record") as i32),
        };
        Log::at(testdata(name), &options, 4)
    }

    /// The time of the record that starts at a line.
    fn time_of(&self, line: u64) -> Time {
        let record = self.naive.iter().find(|record| record.line == line);
        record
            .unwrap_or_else(|| panic!("{}: line {line} starts no record", self.name))
            .time
    }

    /// The records of an interval by the naive calculation: those whose clock is at or
    /// after `from` and before `to`.
    fn naive_range(&self, interval: &Interval) -> Option<Range<usize>> {
        let inside: Vec<usize> = (0..self.naive.len())
            .filter(|&at| {
                let clock = self.naive[at].clock;
                interval.from.is_none_or(|from| clock >= from)
                    && interval.to.is_none_or(|to| clock < to)
            })
            .collect();
        let (&first, &last) = (inside.first()?, inside.last()?);
        // The clock never goes back, so they are one run.
        assert_eq!(last - first + 1, inside.len(), "{}", self.name);
        Some(first..last + 1)
    }

    /// Where the naive calculation puts an interval.
    fn naive_place(&self, interval: &Interval) -> Option<Place> {
        let range = self.naive_range(interval)?;
        let first = &self.naive[range.start];
        let next = self.naive.get(range.end);
        Some(Place {
            first_line: first.line,
            offset: first.offset,
            end_offset: next.map_or(self.data.len() as u64, |next| next.offset),
            last_line: next.map_or(self.lines, |next| next.line - 1),
            records: range.len() as u64,
        })
    }

    fn locate(&self, interval: &Interval) -> Result<Option<Span>, Error> {
        locate_interval(&self.path, &self.index, interval)
    }

    /// Where an interval is, when nothing goes wrong.
    fn span(&self, interval: &Interval) -> Option<Span> {
        self.locate(interval)
            .unwrap_or_else(|error| panic!("{}: {interval:?}: {error}", self.name))
    }

    /// Checks one interval against the naive calculation.
    fn check(&self, interval: &Interval) -> Option<Span> {
        let span = self.span(interval);
        assert_eq!(
            span.as_ref().map(Place::of),
            self.naive_place(interval),
            "{}: {interval:?}",
            self.name
        );
        span
    }

    /// Everything a walk over a place hands to a collector.
    fn walked(&self, span: &Span) -> Vec<SeenRecord> {
        let mut seen = Seen::default();
        walk(&self.path, &self.index, span, never, &mut seen)
            .unwrap_or_else(|error| panic!("{}: {error}", self.name));
        seen.records
    }

    /// The place of every record of the file.
    fn whole(&self) -> Span {
        self.span(&Interval::default())
            .expect("a file with records")
    }
}

/// A record as a walk handed it over, with everything a collector can ask of it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SeenRecord {
    line: u64,
    offset: u64,
    time: Time,
    gap: Option<i64>,
    before: Option<ClockRecord>,
    clock: Time,
    out_of_order: bool,
    /// The bytes of its first line.
    bytes: Vec<u8>,
    /// Its timestamp as written: the bytes at its place in the line.
    written: Vec<u8>,
    /// The lines that the collector heard of under it.
    lines_under: u64,
}

/// A collector that keeps everything, and has enough after `limit` records when there is
/// one.
#[derive(Default)]
struct Seen {
    records: Vec<SeenRecord>,
    limit: Option<usize>,
}

impl Collector for Seen {
    fn record(&mut self, record: Record<'_>) -> ControlFlow<()> {
        let timestamp = record.timestamp_at..record.timestamp_at + record.timestamp_len;
        self.records.push(SeenRecord {
            line: record.line,
            offset: record.offset,
            time: record.time,
            gap: record.gap(),
            before: record.before,
            clock: record.clock(),
            out_of_order: record.out_of_order(),
            bytes: record.bytes.to_vec(),
            written: record.bytes[timestamp].to_vec(),
            lines_under: 0,
        });
        if self.limit == Some(self.records.len()) {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }

    fn line_under(&mut self) {
        let last = self.records.last_mut().expect("a line under no record");
        last.lines_under += 1;
    }
}

/// What a walk over some records must hand over, by the naive calculation: the gap of a
/// record is its time minus the latest time of the records before it in the walk.
fn naive_walk(log: &Log, records: &[Naive]) -> Vec<SeenRecord> {
    let lines = naive_lines(&log.data);
    let mut before: Option<ClockRecord> = None;
    let mut walked = Vec::new();
    for record in records {
        let bytes = lines[record.line as usize - 1].1;
        let (at, timestamp) = find_timestamp(log.index.detection.format.unwrap(), bytes).unwrap();
        let late = before.is_some_and(|before| record.time < before.time);
        walked.push(SeenRecord {
            line: record.line,
            offset: record.offset,
            time: record.time,
            gap: before.map(|before| (record.time.micros() - before.time.micros()).max(0)),
            before,
            clock: before.map_or(record.time, |before| before.time.max(record.time)),
            out_of_order: late,
            bytes: bytes.to_vec(),
            written: bytes[at..at + timestamp.len].to_vec(),
            lines_under: record.lines_under,
        });
        if !late {
            before = Some(ClockRecord {
                line: record.line,
                offset: record.offset,
                time: record.time,
                len: bytes.len() as u64,
            });
        }
    }
    walked
}

// ------------------------------------------------------------------- the two ends

#[test]
fn every_pair_of_records_as_the_two_ends_is_where_the_naive_calculation_puts_it() {
    for name in FILES {
        let log = Log::of(name);
        assert!(log.index.checkpoints.len() >= 4, "{name}");
        let (mut with_records, mut empty, mut refused) = (0, 0, 0);
        for from in &log.naive {
            for to in &log.naive {
                let asked = interval(Some(from.time), Some(to.time));
                if to.time <= from.time {
                    let error = log.locate(&asked).unwrap_err();
                    assert!(
                        matches!(error, Error::ToNotAfterFrom { .. }),
                        "{name}: {error:?}"
                    );
                    refused += 1;
                    continue;
                }
                match log.check(&asked) {
                    Some(span) => {
                        // `from` is inside and `to` is outside.
                        assert!(span.first_line <= from.line, "{name}: {asked:?}");
                        assert!(span.last_line < to.line, "{name}: {asked:?}");
                        with_records += 1;
                    }
                    None => empty += 1,
                }
            }
        }
        let records = log.naive.len();
        assert_eq!(with_records + empty + refused, records * records, "{name}");
        assert!(
            with_records > records * (records - 1) / 2 - records,
            "{name}"
        );
        // Only a file with late records has two times in order with nothing between them.
        assert_eq!(empty > 0, log.index.totals.out_of_order > 0, "{name}");
    }
}

#[test]
fn of_two_records_with_the_same_time_the_interval_starts_at_the_first() {
    let facts = Facts::of("datetime.log");
    let log = Log::of("datetime.log");
    let same = facts.numbers("same_time_lines");
    let (first, second) = (same[0], same[1]);
    assert_eq!(log.time_of(first), log.time_of(second));

    let span = log
        .check(&interval(Some(log.time_of(second)), None))
        .unwrap();
    assert_eq!(span.first_line, first);
    // And an interval that ends at that time holds neither.
    let span = log
        .check(&interval(None, Some(log.time_of(first))))
        .unwrap();
    assert_eq!(span.last_line, first - 1);
}

#[test]
fn an_end_between_two_records_is_where_the_naive_calculation_puts_it() {
    for name in FILES {
        let log = Log::of(name);
        for record in &log.naive {
            // One microsecond before and after the record.
            for shift in [-1, 1] {
                let near = record.time.plus_micros(shift);
                log.check(&interval(Some(near), None));
                log.check(&interval(None, Some(near)));
                // The one microsecond of the record.
                let (from, to) = (near.min(record.time), near.max(record.time));
                log.check(&interval(Some(from), Some(to)));
            }
        }
    }
}

#[test]
fn an_end_that_is_left_out_is_the_first_record_or_the_end_of_the_file() {
    for name in FILES {
        let log = Log::of(name);
        let first = &log.naive[0];
        let middle = &log.naive[log.naive.len() / 2];

        // Neither: every record of the file, through its last line. Nothing is read.
        let whole = log.check(&Interval::default()).unwrap();
        assert_eq!(whole.first_line, first.line, "{name}");
        assert_eq!(whole.offset, first.offset, "{name}");
        assert_eq!(whole.last_line, log.lines, "{name}");
        assert_eq!(whole.end_offset, log.data.len() as u64, "{name}");
        assert_eq!(whole.records, log.naive.len() as u64, "{name}");
        assert_eq!(whole.bytes_read, [0, 0], "{name}");

        // No `from`: from the first record. Only the end is read for.
        let head = log.check(&interval(None, Some(middle.time))).unwrap();
        assert_eq!(head.first_line, first.line, "{name}");
        assert_eq!(head.bytes_read[0], 0, "{name}");
        assert!(head.bytes_read[1] > 0, "{name}");

        // No `to`: through the last line of the file.
        let tail = log.check(&interval(Some(middle.time), None)).unwrap();
        assert_eq!(tail.last_line, log.lines, "{name}");
        assert_eq!(tail.end_offset, log.data.len() as u64, "{name}");
        assert!(tail.bytes_read[0] > 0, "{name}");
        assert_eq!(tail.bytes_read[1], 0, "{name}");

        // The two meet and share no record.
        assert_eq!(head.end_offset, tail.offset, "{name}");
        assert_eq!(head.last_line + 1, tail.first_line, "{name}");
        assert_eq!(head.records + tail.records, whole.records, "{name}");
    }
}

#[test]
fn an_interval_with_nothing_in_it_is_no_place() {
    for name in FILES {
        let log = Log::of(name);
        let first = log.naive[0].time;
        let latest = log.naive.last().unwrap().clock;

        // `from` after the last record.
        assert_eq!(
            log.check(&interval(Some(latest.plus_micros(1)), None)),
            None
        );
        let far = latest.plus_micros(3_600_000_000);
        assert_eq!(
            log.check(&interval(Some(far), Some(far.plus_micros(1)))),
            None
        );
        // `to` at or before the first.
        assert_eq!(log.check(&interval(None, Some(first))), None);
        assert_eq!(
            log.check(&interval(None, Some(first.plus_micros(-1)))),
            None
        );
        let early = first.plus_micros(-3_600_000_000);
        assert_eq!(log.check(&interval(Some(early), Some(first))), None);
        // One microsecond more, and the first record is in it.
        let one = log.check(&interval(None, Some(first.plus_micros(1))));
        assert_eq!(one.unwrap().first_line, log.naive[0].line, "{name}");
    }

    // Both ends inside the 90 seconds of `datetime.log`.
    let facts = Facts::of("datetime.log");
    let log = Log::of("datetime.log");
    let before_the_gap = log.time_of(facts.number("gap_after_line"));
    let after_the_gap = log.time_of(facts.number("gap_after_line") + 1);
    assert_eq!(
        after_the_gap.micros() - before_the_gap.micros(),
        facts.number("gap_seconds") as i64 * 1_000_000
    );
    let inside = interval(
        Some(before_the_gap.plus_micros(10_000_000)),
        Some(before_the_gap.plus_micros(80_000_000)),
    );
    assert_eq!(log.check(&inside), None);
    // All of the gap, from right after the record before it to the record after it.
    let all_of_it = interval(Some(before_the_gap.plus_micros(1)), Some(after_the_gap));
    assert_eq!(log.check(&all_of_it), None);
}

#[test]
fn a_to_that_is_not_after_from_is_refused_with_both_times() {
    let log = Log::of("datetime.log");
    let time = log.time_of(10);
    for to in [time, time.plus_micros(-1), log.time_of(1)] {
        let error = log.locate(&interval(Some(time), Some(to))).unwrap_err();
        assert!(matches!(error, Error::ToNotAfterFrom { .. }), "{error:?}");
    }
    let error = log
        .locate(&interval(Some(time), Some(log.time_of(1))))
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "to is 2026-03-14T09:15:01.207, and from is 2026-03-14T09:15:12.613. Pass a to that \
         is later than from, or leave one of them out"
    );

    // The times of a file with a zone are written with `Z`.
    let log = Log::of("late-burst.log");
    let error = log
        .locate(&interval(Some(log.time_of(2)), Some(log.time_of(1))))
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "to is 2026-03-14T09:15:02.100Z, and from is 2026-03-14T09:15:02.640Z. Pass a to \
         that is later than from, or leave one of them out"
    );
}

#[test]
fn a_file_without_times_has_no_interval() {
    let store = Store::new();
    let path = testdata("no-timestamps.txt");
    let index = store.index(&path, &NO_OPTIONS, never).unwrap();
    let error = locate_interval(&path, &index, &Interval::default()).unwrap_err();
    assert!(matches!(error, Error::NoTimestamps(_)), "{error:?}");

    // A format that no line has: a file with a format and no record.
    let path = testdata("datetime.log");
    let options = IndexOptions {
        time_format: Some("syslog@start".parse::<TimeFormat>().unwrap()),
        year: None,
    };
    let index = store.index(&path, &options, never).unwrap();
    let error = locate_interval(&path, &index, &Interval::default()).unwrap_err();
    assert!(matches!(error, Error::NoRecords(..)), "{error:?}");
}

#[test]
fn stacktrace_log_keeps_its_banner_out_and_its_traces_in() {
    let facts = Facts::of("stacktrace.log");
    let log = Log::of("stacktrace.log");
    let record_lines = facts.numbers("record_lines");
    let banner = facts.number("lines_before_first_record");
    assert_eq!(banner, 2);

    // The two lines of the banner are in no interval: the widest one starts at line 3.
    let whole = log.whole();
    assert_eq!(whole.first_line, banner + 1);
    assert_eq!(whole.offset, naive_lines(&log.data)[banner as usize].0);
    let early = log.time_of(3).plus_micros(-3_600_000_000);
    let from_early = log.check(&interval(Some(early), None)).unwrap();
    assert_eq!(from_early.first_line, 3);
    assert_eq!(from_early.records, 12);

    // An interval that ends with a record that has a stack trace ends with the last line
    // of the trace.
    for pair in record_lines.windows(2) {
        let (record, next) = (pair[0], pair[1]);
        let span = log
            .check(&interval(
                Some(log.time_of(record)),
                Some(log.time_of(next)),
            ))
            .unwrap();
        assert_eq!(
            (span.first_line, span.last_line, span.records),
            (record, next - 1, 1)
        );
    }
    // Line 11 has six lines under it, and line 20 has nine.
    let traced = |line| {
        log.span(&interval(None, Some(log.time_of(line).plus_micros(1))))
            .unwrap()
            .last_line
    };
    assert_eq!(traced(11), 17);
    assert_eq!(traced(20), 29);
    assert_eq!(20 + facts.number("longest_record_lines") - 1, 29);
}

#[test]
fn late_burst_log_keeps_its_burst_with_the_record_above_it() {
    let facts = Facts::of("late-burst.log");
    let log = Log::of("late-burst.log");
    let burst = facts.numbers("out_of_order_lines");
    let (first_late, last_late) = (burst[0], burst[5]);
    let above = first_late - 1;
    assert_eq!((above, first_late, last_late), (13, 14, 19));

    // An interval that starts at the time of the first line of the burst starts at the
    // first record with that time or a later one: about thirty seconds of log earlier.
    let from = log.time_of(first_late);
    let span = log.check(&interval(Some(from), None)).unwrap();
    assert_eq!(span.first_line, 7);
    assert!(log.time_of(6) < from && from <= log.time_of(7));
    let earlier = log.time_of(above).micros() - log.time_of(span.first_line).micros();
    assert_eq!(earlier, 28_980_000);
    assert_eq!(span.records, 18);

    // The six lines of the burst are in the interval that holds the record above them.
    let around = interval(
        Some(log.time_of(above)),
        Some(log.time_of(above).plus_micros(1)),
    );
    let span = log.check(&around).unwrap();
    assert_eq!(
        (span.first_line, span.last_line, span.records),
        (above, last_late, 7)
    );

    // And in no interval of their own times: that one holds line 7 alone.
    let their_times = interval(
        Some(log.time_of(first_late)),
        Some(log.time_of(last_late).plus_micros(1)),
    );
    let span = log.check(&their_times).unwrap();
    assert_eq!((span.first_line, span.last_line, span.records), (7, 7, 1));

    // An interval that ends at the record after the burst ends with the burst.
    let span = log
        .check(&interval(None, Some(log.time_of(last_late + 1))))
        .unwrap();
    assert_eq!(span.last_line, last_late);
}

/// The index of the first record that starts at `line` or after it.
fn record_at_or_after(naive: &[Naive], line: u64) -> usize {
    naive.partition_point(|record| record.line < line)
}

#[test]
fn a_hundred_intervals_of_a_generated_log_of_4_mb_cost_two_short_reads_each() {
    let (data, facts) = generated(4 * 1024 * 1024, 11);
    let log = Log::at(written("ends-4mb.log", &data), &NO_OPTIONS, 4_096);
    let records = log.naive.len();
    assert_eq!(records as u64, facts.records);
    assert!(log.index.checkpoints.len() > 10);

    // A fixed list of a hundred pairs of records: the first twenty around checkpoints, the
    // others spread over the file.
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for k in 1..=5 {
        let line = 4_096 * k;
        let at = record_at_or_after(&log.naive, line + 1);
        pairs.push((at - 1, at));
        pairs.push((at, at + 1));
        pairs.push((at - 2, at + 2));
        pairs.push((at, record_at_or_after(&log.naive, line + 4_097)));
    }
    for k in 0..80 {
        let a = (k * 4_801 + 17) % records;
        let b = (k * 9_973 + 4_099) % records;
        pairs.push((a.min(b), a.max(b)));
    }
    pairs.push((0, records - 1));
    pairs.truncate(100);
    assert_eq!(pairs.len(), 100);

    // The bytes of the 4,097 lines that take the most.
    let offsets: Vec<u64> = naive_lines(&data).iter().map(|line| line.0).collect();
    let end = data.len() as u64;
    let most = (0..offsets.len())
        .map(|at| offsets.get(at + 4_097).copied().unwrap_or(end) - offsets[at])
        .max()
        .unwrap();

    let mut read = Vec::new();
    for (a, b) in pairs {
        let from = log.naive[a].time;
        // The times of a generated log only go up, and two records can have the same.
        let to = log.naive[b].time.max(from.plus_micros(1));
        let asked = interval(Some(from), Some(to));
        let span = log.check(&asked).unwrap();
        assert!(span.first_line <= log.naive[a].line);

        for end in span.bytes_read {
            assert!(end > 0, "{asked:?}");
            assert!(
                end < most,
                "{asked:?}: {end} bytes, and 4,097 lines are {most}"
            );
            read.push(end);
        }
    }
    read.sort_unstable();
    println!(
        "bytes read for an end: median {}, most {}, and 4,097 lines are at most {most}",
        read[read.len() / 2],
        read[read.len() - 1]
    );

    fs::remove_file(&log.path).unwrap();
}

// ----------------------------------------------------------------------- the walk

#[test]
fn a_walk_of_a_whole_file_hands_over_every_record_once_and_in_order() {
    for name in FILES {
        let log = Log::of(name);
        let walked = log.walked(&log.whole());
        assert_eq!(walked.len(), log.naive.len(), "{name}");

        // The line, the offset and the time that the naive calculation has.
        for (seen, naive) in walked.iter().zip(&log.naive) {
            assert_eq!(
                (seen.line, seen.offset, seen.time),
                (naive.line, naive.offset, naive.time),
                "{name}"
            );
            // The clock with the record.
            assert_eq!(seen.clock, naive.clock, "{name}: line {}", seen.line);
            assert_eq!(seen.lines_under, naive.lines_under, "{name}");
        }

        // The gaps are the naive gaps by the clock, and the first record has none.
        assert_eq!(walked[0].gap, None, "{name}");
        assert_eq!(walked[0].before, None, "{name}");
        assert!(!walked[0].out_of_order, "{name}");
        for (at, seen) in walked.iter().enumerate().skip(1) {
            let clock_before = log.naive[at - 1].clock;
            let gap = (seen.time.micros() - clock_before.micros()).max(0);
            assert_eq!(seen.gap, Some(gap), "{name}: line {}", seen.line);
            assert_eq!(seen.out_of_order, seen.time < clock_before, "{name}");
            // The record before the gap has the time of the clock, so the two add up.
            let before = seen.before.unwrap();
            assert_eq!(before.time, clock_before, "{name}: line {}", seen.line);
            let setter = &walked[..at].iter().rfind(|record| !record.out_of_order);
            let setter = setter.unwrap();
            assert_eq!((before.line, before.offset), (setter.line, setter.offset));
        }

        // The index counts the same records as out of order.
        let late = walked.iter().filter(|record| record.out_of_order).count();
        assert_eq!(late as u64, log.index.totals.out_of_order, "{name}");

        // All of it, the bytes of the first lines too.
        assert!(walked == naive_walk(&log, &log.naive), "{name}");
        let first_time = Facts::of(name).text("first_time").to_owned();
        assert_eq!(walked[0].written, first_time.as_bytes(), "{name}");
    }
}

#[test]
fn a_walk_of_every_interval_of_datetime_log_hands_over_its_records() {
    let log = Log::of("datetime.log");
    let mut walks = 0;
    for (i, from) in log.naive.iter().enumerate() {
        for to in &log.naive[i + 1..] {
            let asked = interval(Some(from.time), Some(to.time));
            let Some(range) = log.naive_range(&asked) else {
                // The two records with the same time.
                assert_eq!(from.time, to.time);
                continue;
            };
            let span = log.span(&asked).unwrap();
            let walked = log.walked(&span);
            assert_eq!(walked.len() as u64, span.records, "{asked:?}");
            assert!(walked == naive_walk(&log, &log.naive[range]), "{asked:?}");
            // The first record of each walk has no gap.
            assert_eq!(walked[0].gap, None, "{asked:?}");
            assert!(walked[1..].iter().all(|record| record.gap.is_some()));
            walks += 1;
        }
    }
    assert_eq!(walks, 50 * 49 / 2 - 1);
}

#[test]
fn a_walk_of_late_burst_log_makes_no_gap_that_was_not_there() {
    let facts = Facts::of("late-burst.log");
    let log = Log::of("late-burst.log");
    let walked = log.walked(&log.whole());
    let burst = facts.numbers("out_of_order_lines");
    let at = |line: u64| &walked[line as usize - 1];
    let above = at(burst[0] - 1);
    assert_eq!(above.line, 13);

    // The six records of the burst are out of order and have a gap of zero.
    for &line in &burst {
        let late = at(line);
        assert!(late.out_of_order, "line {line}");
        assert_eq!(late.gap, Some(0), "line {line}");
        assert_eq!(late.clock, above.time, "line {line}");
        assert_eq!(late.before.unwrap().line, above.line, "line {line}");
    }
    let late: Vec<u64> = walked
        .iter()
        .filter(|record| record.out_of_order)
        .map(|record| record.line)
        .collect();
    assert_eq!(late, burst);

    // The record after the burst has the small gap, and the record that set its clock is
    // the one above the burst.
    let after = at(facts.number("false_gap_after_line") + 1);
    assert_eq!(after.line, 20);
    assert_eq!(after.gap, Some(1_000_000));
    assert_eq!(
        after.before,
        Some(ClockRecord {
            line: above.line,
            offset: above.offset,
            time: above.time,
            len: above.bytes.len() as u64,
        })
    );
    assert!(!after.out_of_order);

    // Measured from the last line of the burst it would be the longest gap of the file.
    let false_gap = after.time.micros() - at(burst[5]).time.micros();
    assert_eq!(facts.text("false_gap_seconds"), "29.250");
    assert_eq!(false_gap, 29_250_000);
    assert!(walked.iter().all(|record| record.gap != Some(false_gap)));

    // The longest gap is the silence that is real.
    let longest = walked.iter().max_by_key(|record| record.gap).unwrap();
    assert_eq!(
        longest.gap,
        Some(facts.number("gap_seconds") as i64 * 1_000_000)
    );
    assert_eq!(longest.before.unwrap().line, facts.number("gap_after_line"));
    // Every other gap by the clock is under 5 seconds.
    let long = walked.iter().filter(|record| record.gap >= Some(5_000_000));
    assert_eq!(long.count(), 1);
}

#[test]
fn a_collector_hears_of_the_lines_under_a_record() {
    let facts = Facts::of("stacktrace.log");
    let log = Log::of("stacktrace.log");
    let record_lines = facts.numbers("record_lines");
    let walked = log.walked(&log.whole());

    let lines: Vec<u64> = walked.iter().map(|record| record.line).collect();
    assert_eq!(lines, record_lines);
    // The lines that the facts leave between one record and the next.
    for (record, next) in walked.iter().zip(&record_lines[1..]) {
        assert_eq!(
            record.lines_under,
            next - record.line - 1,
            "line {}",
            record.line
        );
    }
    assert_eq!(walked.last().unwrap().lines_under, 0);
    let under: Vec<u64> = walked.iter().map(|record| record.lines_under).collect();
    assert_eq!(under, [0, 0, 0, 2, 0, 0, 6, 0, 0, 9, 0, 0]);

    // The longest record, with its first line.
    let longest = under.iter().max().unwrap() + 1;
    assert_eq!(longest, facts.number("longest_record_lines"));

    // The lines of the banner are under no record: nobody hears of them.
    let all: u64 = under.iter().sum::<u64>() + walked.len() as u64;
    assert_eq!(all, log.lines - facts.number("lines_before_first_record"));

    // A walk of one record hears of the lines under that record, and of no other.
    let one = interval(Some(log.time_of(20)), Some(log.time_of(30)));
    let walked = log.walked(&log.span(&one).unwrap());
    assert_eq!(walked.len(), 1);
    assert_eq!(walked[0].lines_under, 9);
}

#[test]
fn a_collector_that_has_enough_ends_the_walk_without_an_error() {
    let log = Log::of("datetime.log");
    let whole = log.whole();
    for limit in [1, 3, 50] {
        let mut seen = Seen {
            limit: Some(limit),
            ..Seen::default()
        };
        walk(&log.path, &log.index, &whole, never, &mut seen).unwrap();
        assert_eq!(seen.records.len(), limit);
        let lines: Vec<u64> = seen.records.iter().map(|record| record.line).collect();
        assert_eq!(lines, (1..=limit as u64).collect::<Vec<u64>>());
    }

    // After the third record it hears of no line either.
    let log = Log::of("stacktrace.log");
    let mut seen = Seen {
        limit: Some(4),
        ..Seen::default()
    };
    walk(&log.path, &log.index, &log.whole(), never, &mut seen).unwrap();
    assert_eq!(seen.records.len(), 4);
    // Line 6 has two lines under it, and the walk ended with line 6.
    assert_eq!(seen.records[3].line, 6);
    assert_eq!(seen.records[3].lines_under, 0);
}

#[test]
fn a_stopped_walk_returns_the_stop_error() {
    let log = Log::of("datetime.log");
    let mut seen = Seen::default();
    let error = walk(&log.path, &log.index, &log.whole(), || true, &mut seen).unwrap_err();
    assert!(matches!(error, Error::Stopped), "{error:?}");
    assert!(seen.records.is_empty());

    // The stop function is asked before each read of the file: for the three bytes at its
    // start, and for each buffer of 1 MB. A stop on the third question leaves the records
    // of the first buffer.
    let (data, facts) = generated(3 * 1024 * 1024, 6);
    let log = Log::at(written("stopped-walk.log", &data), &NO_OPTIONS, 4_096);
    let mut asked = 0;
    let stop = || {
        asked += 1;
        asked == 3
    };
    let mut seen = Seen::default();
    let error = walk(&log.path, &log.index, &log.whole(), stop, &mut seen).unwrap_err();
    assert!(matches!(error, Error::Stopped), "{error:?}");
    assert!(!seen.records.is_empty());
    assert!((seen.records.len() as u64) < facts.records);

    fs::remove_file(&log.path).unwrap();
}

#[test]
fn a_walk_of_a_syslog_file_carries_the_year_into_every_interval() {
    let facts = Facts::of("syslog-newyear.log");
    let log = Log::of("syslog-newyear.log");
    assert_eq!(log.index.checkpoints.len(), 4);
    let whole = log.walked(&log.whole());
    let years: Vec<String> = whole
        .iter()
        .map(|record| record.time.to_iso(false)[..4].to_owned())
        .collect();
    let last_of_2026 = facts.number("newyear_after_line") as usize;
    assert!(years[..last_of_2026].iter().all(|year| year == "2026"));
    assert!(years[last_of_2026..].iter().all(|year| year == "2027"));
    assert_eq!(years.len(), 16);

    // A walk of each interval gives the times that the walk of the whole file gives.
    let mut walks = 0;
    for (i, from) in whole.iter().enumerate() {
        for to in [None].into_iter().chain(whole[i + 1..].iter().map(Some)) {
            let asked = interval(Some(from.time), to.map(|to| to.time));
            let Some(range) = log.naive_range(&asked) else {
                continue;
            };
            let walked = log.walked(&log.check(&asked).unwrap());
            let times = |records: &[SeenRecord]| -> Vec<(u64, Time)> {
                records
                    .iter()
                    .map(|record| (record.line, record.time))
                    .collect()
            };
            assert_eq!(times(&walked), times(&whole[range]), "{asked:?}");
            walks += 1;
        }
    }
    assert!(walks > 100, "{walks}");
}

#[test]
fn a_file_that_shrank_after_its_index_was_built_is_an_error_and_no_panic() {
    let data = fs::read(testdata("datetime.log")).unwrap();
    let offsets: Vec<usize> = naive_lines(&data)
        .iter()
        .map(|line| line.0 as usize)
        .collect();

    // Cut after line 20, in the middle of line 21, to one byte and to nothing.
    for (case, cut) in [offsets[20], offsets[20] + 30, 1, 0]
        .into_iter()
        .enumerate()
    {
        let path = written(&format!("shrank-{case}.log"), &data);
        let log = Log::at(path, &NO_OPTIONS, 4);
        let whole = log.whole();
        let late = interval(Some(log.time_of(40)), Some(log.time_of(45)));
        let late_span = log.span(&late).unwrap();
        let early = interval(Some(log.time_of(3)), Some(log.time_of(9)));
        let early_span = log.span(&early).unwrap();

        // The index is the one of the whole file.
        fs::write(&log.path, &data[..cut]).unwrap();

        // The ends of an interval in the part that is gone.
        let error = log.locate(&late).unwrap_err();
        assert!(
            matches!(&error, Error::Changed(path) if *path == log.path),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            format!(
                "{} changed while it was read. Ask again",
                log.path.display()
            )
        );
        // The walk of what was found before.
        for span in [&whole, &late_span] {
            let mut seen = Seen::default();
            let error = walk(&log.path, &log.index, span, never, &mut seen).unwrap_err();
            assert!(matches!(error, Error::Changed(_)), "{error:?}");
        }

        // What is still there is still read.
        if cut >= offsets[20] {
            assert_eq!(log.span(&early), Some(early_span));
            assert_eq!(log.walked(&early_span).len(), 6);
        }
        fs::remove_file(&log.path).unwrap();
    }

    // A file that is gone.
    let log = Log::at(written("gone.log", &data), &NO_OPTIONS, 4);
    let whole = log.whole();
    let asked = interval(Some(log.time_of(3)), None);
    fs::remove_file(&log.path).unwrap();
    let error = log.locate(&asked).unwrap_err();
    assert!(matches!(error, Error::NotFound(_)), "{error:?}");
    let error = walk(&log.path, &log.index, &whole, never, &mut Seen::default()).unwrap_err();
    assert!(matches!(error, Error::NotFound(_)), "{error:?}");
}

// ---------------------------------------------------------------------- the speed

/// A collector that adds up the gaps.
#[derive(Default)]
struct GapSum {
    records: u64,
    micros: i64,
}

impl Collector for GapSum {
    #[inline]
    fn record(&mut self, record: Record<'_>) -> ControlFlow<()> {
        self.records += 1;
        self.micros += record.gap().unwrap_or(0);
        ControlFlow::Continue(())
    }
}

/// Walks `target/bench/gen-1gb.log` five times with its index in the store, and finds the
/// two ends of a hundred intervals. Prints the seconds and the milliseconds, to stand
/// beside the pass of the index in `docs/scan-benchmark.md`.
#[test]
#[ignore = "reads the 1 GB file of the benchmark"]
fn speed_of_the_walk_and_the_ends_on_the_1_gb_file() {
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
    let index = store.index(&path, &NO_OPTIONS, never).unwrap();
    println!("the index: {:.4} s", start.elapsed().as_secs_f64());
    assert_eq!(index.totals.records, records);
    let first = index.totals.first_record.as_ref().unwrap().time;
    let last = index.totals.last_record.as_ref().unwrap().time;

    // The first seconds of work after a pause are slower: two seconds of plain reads.
    let warm = Instant::now();
    let mut buf = vec![0u8; LINE_BUFFER_BYTES];
    while warm.elapsed() < Duration::from_secs(2) {
        let mut file = File::open(&path).unwrap();
        while file.read(&mut buf).unwrap() > 0 {}
    }

    let mut seconds = Vec::new();
    for run in 1..=5 {
        let start = Instant::now();
        let index = store.index(&path, &NO_OPTIONS, never).unwrap();
        let whole = locate_interval(&path, &index, &Interval::default())
            .unwrap()
            .unwrap();
        let mut sum = GapSum::default();
        walk(&path, &index, &whole, never, &mut sum).unwrap();
        let elapsed = start.elapsed().as_secs_f64();
        println!("walk {run}: {elapsed:.4} s");
        seconds.push(elapsed);

        assert_eq!(whole.records, records);
        assert_eq!(sum.records, records);
        // The sum of the gaps is the last time minus the first.
        assert_eq!(sum.micros, last.micros() - first.micros());
    }
    seconds.sort_by(f64::total_cmp);
    println!(
        "the walk: minimum {:.4} s, median {:.4} s",
        seconds[0], seconds[2]
    );

    // A hundred intervals, spread over the file, of a thousandth to seven hundredths of
    // its length.
    let length = last.micros() - first.micros();
    let mut millis = Vec::new();
    let mut in_them = 0;
    for k in 0..100 {
        let from = first.plus_micros(length / 101 * (k + 1));
        let to = from.plus_micros(length / 1_000 * (k % 70 + 1));
        let start = Instant::now();
        let span = locate_interval(&path, &index, &interval(Some(from), Some(to))).unwrap();
        millis.push(start.elapsed().as_secs_f64() * 1_000.0);
        let span = span.expect("a generated log has records in every thousandth of it");
        assert!(span.bytes_read.iter().all(|&bytes| bytes > 0));
        in_them += span.records;
    }
    millis.sort_by(f64::total_cmp);
    println!(
        "the two ends of an interval: slowest {:.3} ms, median {:.3} ms, {in_them} records \
         in the hundred",
        millis[99], millis[49]
    );
}
