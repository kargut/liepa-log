//! Tests of the generated log, through the public surface of the crate.
//!
//! The check in this file shares no code with the generator. It reads the
//! bytes of a log, calculates every fact again and compares. The small
//! parser of the generator's own timestamp stays here: the parsers of the
//! tool belong to `core`.

use liepa_log_testgen::{Facts, Options, write_log};

const KB: u64 = 1 << 10;
const MB: u64 = 1 << 20;

/// The decisions of the table "The generator" that the tests compare with.
const PLANTED_GAPS: [(u64, u64); 5] = [(10, 60), (30, 30), (50, 120), (70, 45), (90, 90)];
const TOKEN: &str = "DEMO-TIMEOUT-7F3A";
const TOKENS: u64 = 17;
const CONFIG_RELOADED: &str = "config reloaded from /etc/demo/app.toml";
const LEVELS: [&str; 4] = ["INFO ", "DEBUG", "WARN ", "ERROR"];

fn generate(size: u64, seed: u64) -> (Vec<u8>, Facts) {
    let mut bytes = Vec::new();
    let facts = write_log(&Options { size, seed }, &mut bytes).expect("memory takes every byte");
    (bytes, facts)
}

/// One record as the check reads it from the bytes.
struct Record<'a> {
    /// The number of its first line, from 1.
    line: u64,
    /// The offset of its first byte in the file.
    offset: u64,
    time: &'a str,
    /// Milliseconds since the start of 2026.
    ms: u64,
    level: &'a str,
    thread: &'a str,
    message: &'a str,
    trace_lines: u64,
}

/// The log as the check reads it from the bytes.
struct Read<'a> {
    records: Vec<Record<'a>>,
    lines: u64,
    longest_line: u64,
    /// The lines that hold the token, stack traces included.
    token_lines: Vec<u64>,
}

fn read(bytes: &[u8]) -> Read<'_> {
    let text = std::str::from_utf8(bytes).expect("the log is UTF-8");
    assert!(text.ends_with('\n'), "the log ends with a line end");
    assert!(!text.contains('\r'), "the log has no carriage return");

    let mut log = Read {
        records: Vec::new(),
        lines: 0,
        longest_line: 0,
        token_lines: Vec::new(),
    };
    let mut offset = 0;
    for line in text.split_terminator('\n') {
        log.lines += 1;
        log.longest_line = log.longest_line.max(line.len() as u64);
        if line.contains(TOKEN) {
            log.token_lines.push(log.lines);
        }
        if let Some(function) = line.strip_prefix("    at ") {
            assert!(!function.is_empty(), "line {}", log.lines);
            let record = log.records.last_mut().expect("a trace follows a record");
            record.trace_lines += 1;
        } else {
            // 2026-03-14 09:15:02.123 INFO  [worker-3] <message>
            let bytes = line.as_bytes();
            assert!(line.len() > 31, "line {}: {line}", log.lines);
            assert_eq!(bytes[23], b' ', "line {}: {line}", log.lines);
            assert_eq!(bytes[29], b' ', "line {}: {line}", log.lines);
            assert_eq!(bytes[30], b'[', "line {}: {line}", log.lines);
            let (thread, message) = line[31..]
                .split_once("] ")
                .unwrap_or_else(|| panic!("line {}: {line}", log.lines));
            log.records.push(Record {
                line: log.lines,
                offset,
                time: &line[..23],
                ms: parse_time(&line[..23]),
                level: &line[24..29],
                thread,
                message,
                trace_lines: 0,
            });
        }
        offset += line.len() as u64 + 1;
    }
    log
}

/// Parses `2026-03-14 09:15:02.123` into milliseconds since the start of 2026.
fn parse_time(text: &str) -> u64 {
    for (index, byte) in text.bytes().enumerate() {
        let expected: &[u8] = match index {
            4 | 7 => b"-",
            10 => b" ",
            13 | 16 => b":",
            19 => b".",
            _ => b"0123456789",
        };
        assert!(expected.contains(&byte), "the time {text}");
    }
    assert_eq!(text.len(), 23, "the time {text}");
    let field = |from: usize, to: usize| -> u64 { text[from..to].parse().expect("digits") };
    let (year, month, day) = (field(0, 4), field(5, 7), field(8, 10));
    let (hour, minute, second, ms) = (field(11, 13), field(14, 16), field(17, 19), field(20, 23));

    let is_leap = |year: u64| {
        year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
    };
    let month_days = |year: u64| {
        let february = if is_leap(year) { 29 } else { 28 };
        [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    };
    assert!(year >= 2026 && (1..=12).contains(&month), "the time {text}");
    assert!(
        (1..=month_days(year)[month as usize - 1]).contains(&day),
        "the time {text}"
    );
    assert!(hour < 24 && minute < 60 && second < 60, "the time {text}");

    let mut days: u64 = (2026..year)
        .map(|year| month_days(year).iter().sum::<u64>())
        .sum();
    days += month_days(year)[..month as usize - 1].iter().sum::<u64>();
    days += day - 1;
    (((days * 24 + hour) * 60 + minute) * 60 + second) * 1_000 + ms
}

fn is_heartbeat(message: &str) -> bool {
    message
        .strip_prefix("heartbeat ok seq=")
        .is_some_and(is_number)
}

fn is_cache_refresh(message: &str) -> bool {
    message
        .strip_prefix("cache refresh completed in ")
        .and_then(|rest| rest.strip_suffix(" ms"))
        .is_some_and(is_number)
}

fn is_config_reloaded(message: &str) -> bool {
    message == CONFIG_RELOADED
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// The gap before each record but the first: the first lines of the two
/// records and the milliseconds between them.
fn steps(records: &[Record<'_>]) -> Vec<(u64, u64, u64)> {
    records
        .windows(2)
        .map(|pair| {
            assert!(
                pair[1].ms >= pair[0].ms,
                "line {}: the time goes back",
                pair[1].line
            );
            (pair[0].line, pair[1].line, pair[1].ms - pair[0].ms)
        })
        .collect()
}

/// Says whether a message is one of the planted repeats.
type Matcher = fn(&str) -> bool;

/// Calculates every fact again from the bytes and compares it with `facts`.
fn assert_facts_are_true(bytes: &[u8], facts: &Facts, size: u64, seed: u64) {
    let log = read(bytes);
    let records = &log.records;

    assert_eq!(facts.seed, seed, "seed");
    assert_eq!(facts.size_requested, size, "size_requested");
    assert_eq!(facts.bytes, bytes.len() as u64, "bytes");
    assert_eq!(facts.lines, log.lines, "lines");
    assert_eq!(facts.records, records.len() as u64, "records");
    assert_eq!(facts.first_time, records[0].time, "first_time");
    assert_eq!(
        facts.last_time,
        records[records.len() - 1].time,
        "last_time"
    );

    let level_count = |level: &str| records.iter().filter(|r| r.level == level).count() as u64;
    assert_eq!(facts.levels.info, level_count("INFO "), "levels.INFO");
    assert_eq!(facts.levels.debug, level_count("DEBUG"), "levels.DEBUG");
    assert_eq!(facts.levels.warn, level_count("WARN "), "levels.WARN");
    assert_eq!(facts.levels.error, level_count("ERROR"), "levels.ERROR");
    assert_eq!(
        facts.levels.info + facts.levels.debug + facts.levels.warn + facts.levels.error,
        facts.records,
        "every record has one of the four levels"
    );

    let stack_traces = records.iter().filter(|r| r.trace_lines > 0).count() as u64;
    assert_eq!(facts.stack_traces, stack_traces, "stack_traces");
    assert_eq!(
        facts.longest_line_bytes, log.longest_line,
        "longest_line_bytes"
    );

    // The gaps: the five largest of the file, of those that are a second or
    // longer, in file order. The sixth largest is under a second.
    let mut by_length = steps(records);
    by_length.sort_by_key(|&(_, next_line, ms)| (std::cmp::Reverse(ms), next_line));
    let mut largest: Vec<(u64, u64, u64)> = by_length
        .iter()
        .take(5)
        .filter(|&&(_, _, ms)| ms >= 1_000)
        .copied()
        .collect();
    largest.sort_by_key(|&(_, next_line, _)| next_line);
    let stated: Vec<(u64, u64, u64)> = facts
        .gaps
        .iter()
        .map(|gap| (gap.after_line, gap.next_line, gap.seconds * 1_000))
        .collect();
    assert_eq!(stated, largest, "gaps");
    if let Some(&(_, next_line, ms)) = by_length.get(5) {
        assert!(ms < 1_000, "line {next_line}: a sixth gap of {ms} ms");
    }

    // The repeats: the count, the first line and the last line of each.
    let repeats: [(&str, Matcher); 3] = [
        ("heartbeat ok seq=<n>", is_heartbeat),
        ("cache refresh completed in <n> ms", is_cache_refresh),
        (CONFIG_RELOADED, is_config_reloaded),
    ];
    assert_eq!(facts.repeats.len(), 3, "repeats");
    for (stated, (pattern, matches)) in facts.repeats.iter().zip(repeats) {
        let lines: Vec<u64> = records
            .iter()
            .filter(|r| matches(r.message))
            .map(|r| r.line)
            .collect();
        assert_eq!(stated.pattern, pattern);
        assert_eq!(stated.count, lines.len() as u64, "count of '{pattern}'");
        assert_eq!(
            stated.first_line,
            lines.first().copied(),
            "first '{pattern}'"
        );
        assert_eq!(stated.last_line, lines.last().copied(), "last '{pattern}'");
    }

    assert_eq!(facts.token.text, TOKEN, "token.text");
    assert_eq!(facts.token.lines, log.token_lines, "token.lines");
    assert_eq!(
        facts.token.count,
        log.token_lines.len() as u64,
        "token.count"
    );
}

#[test]
fn the_same_seed_and_size_give_equal_bytes() {
    let (first, first_facts) = generate(2 * MB, 1);
    let (second, second_facts) = generate(2 * MB, 1);
    assert!(first == second, "two runs of one seed differ");
    assert_eq!(first_facts, second_facts);
}

#[test]
fn another_seed_gives_other_bytes() {
    let (first, _) = generate(MB, 1);
    let (second, _) = generate(MB, 2);
    assert!(first != second, "two seeds gave the same bytes");
}

#[test]
fn the_log_is_the_size_or_a_little_over() {
    for size in [MB, MB + 1, 3 * MB + 12_345] {
        let (bytes, facts) = generate(size, 3);
        assert!(bytes.len() as u64 >= size);
        assert_eq!(bytes.last(), Some(&b'\n'));
        assert!(!bytes.contains(&b'\r'));
        assert_eq!(facts.bytes, bytes.len() as u64);

        // It ends at the end of a record, and that record is the one that
        // reached the size: it starts before the size and ends the file.
        let log = read(&bytes);
        let last = log.records.last().expect("the log has a record");
        assert!(last.offset < size, "a record starts after the size {size}");
        assert_eq!(last.line + last.trace_lines, log.lines);
    }
}

#[test]
fn the_facts_are_true() {
    for (size, seed) in [(4 * MB, 1), (MB, 2), (2 * MB + 777, 99)] {
        let (bytes, facts) = generate(size, seed);
        assert_facts_are_true(&bytes, &facts, size, seed);

        // A file of this size holds every planted fact.
        let seconds: Vec<u64> = facts.gaps.iter().map(|gap| gap.seconds).collect();
        assert_eq!(seconds, PLANTED_GAPS.map(|(_, seconds)| seconds));
        assert_eq!(facts.token.count, TOKENS);
        assert!(facts.repeats.iter().all(|repeat| repeat.count > 0));
        assert!(facts.stack_traces > 0);
        assert!(facts.lines > facts.records);
    }
}

#[test]
fn the_sixth_largest_gap_is_under_a_second() {
    let (bytes, _) = generate(4 * MB, 1);
    let mut lengths: Vec<u64> = steps(&read(&bytes).records)
        .iter()
        .map(|&(_, _, ms)| ms)
        .collect();
    lengths.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(lengths[..5], [120_000, 90_000, 60_000, 45_000, 30_000]);
    assert!(lengths[5] < 1_000, "the sixth gap is {} ms", lengths[5]);
}

#[test]
fn the_log_follows_the_rules_of_the_table() {
    let size = 4 * MB;
    let (bytes, facts) = generate(size, 1);
    let log = read(&bytes);
    let records = &log.records;
    let is_repeat = |r: &Record<'_>| {
        is_heartbeat(r.message) || is_cache_refresh(r.message) || is_config_reloaded(r.message)
    };

    // The line: a level of five characters and a known thread.
    let mut threads: Vec<&str> = records.iter().map(|r| r.thread).collect();
    threads.sort_unstable();
    threads.dedup();
    assert_eq!(
        threads,
        [
            "main",
            "scheduler",
            "worker-1",
            "worker-2",
            "worker-3",
            "worker-4",
            "worker-5",
            "worker-6",
            "worker-7",
            "worker-8"
        ]
    );
    for record in records {
        assert!(LEVELS.contains(&record.level), "line {}", record.line);
    }

    // The time: it starts at midnight, and a record is 1 to 40 ms after the
    // one before it, but for the five planted gaps.
    assert_eq!(records[0].time, "2026-03-14 00:00:00.000");
    let planted: Vec<u64> = facts.gaps.iter().map(|gap| gap.next_line).collect();
    for (_, next_line, ms) in steps(records) {
        if !planted.contains(&next_line) {
            assert!((1..=40).contains(&ms), "line {next_line}: {ms} ms");
        }
    }

    // A planted gap is before the first record that starts where the bytes
    // written have passed its share of the size.
    for (gap, (percent, seconds)) in facts.gaps.iter().zip(PLANTED_GAPS) {
        let first_after = records
            .iter()
            .find(|r| r.offset * 100 >= size * percent)
            .expect("a record after the point");
        assert_eq!(gap.next_line, first_after.line, "the gap at {percent}%");
        assert_eq!(gap.seconds, seconds, "the gap at {percent}%");
    }

    // The repeats: every 250th record, and the rarer one wins. No other
    // record holds their words.
    for (index, record) in records.iter().enumerate() {
        let number = index as u64 + 1;
        let expected = if number.is_multiple_of(10_000) {
            "config"
        } else if number.is_multiple_of(1_000) {
            "cache"
        } else if number.is_multiple_of(250) {
            "heartbeat"
        } else {
            "none"
        };
        let found = if is_config_reloaded(record.message) {
            "config"
        } else if is_cache_refresh(record.message) {
            "cache"
        } else if is_heartbeat(record.message) {
            "heartbeat"
        } else {
            "none"
        };
        assert_eq!(found, expected, "record {number}, line {}", record.line);
        if expected == "none" {
            for words in ["heartbeat", "cache refresh", "config reloaded"] {
                assert!(!record.message.contains(words), "line {}", record.line);
            }
        } else {
            assert_eq!(record.level, "INFO ", "line {}", record.line);
            assert_eq!(record.trace_lines, 0, "line {}", record.line);
        }
    }
    let heartbeats: Vec<&str> = records
        .iter()
        .filter(|r| is_heartbeat(r.message))
        .map(|r| r.message)
        .collect();
    assert_ne!(
        heartbeats[0], heartbeats[1],
        "the number in a repeat changes"
    );

    // The token: in the first record after each eighteenth of the size that
    // is not a planted repeat. An ERROR of a worker, with no stack trace.
    let token_records: Vec<&Record<'_>> = records
        .iter()
        .filter(|r| r.message.contains(TOKEN))
        .collect();
    assert_eq!(token_records.len() as u64, TOKENS);
    assert_eq!(
        log.token_lines.len() as u64,
        TOKENS,
        "no trace holds the token"
    );
    for (part, record) in (1..=TOKENS).zip(&token_records) {
        let first_after = records
            .iter()
            .find(|r| r.offset * 18 >= size * part && !is_repeat(r))
            .expect("a record after the point");
        assert_eq!(record.line, first_after.line, "the token after {part}/18");
        assert_eq!(record.level, "ERROR", "line {}", record.line);
        assert_eq!(record.trace_lines, 0, "line {}", record.line);
        let worker = record.thread.strip_prefix("worker-").expect("a worker");
        assert!(is_number(worker), "line {}", record.line);
        let attempt = record
            .message
            .strip_prefix("upstream call failed code=DEMO-TIMEOUT-7F3A attempt=")
            .expect("the message of the token");
        assert!(is_number(attempt), "line {}", record.line);
    }

    // The stack traces: about one record in 2,000, an ERROR with 5 to 12
    // more lines.
    let traces: Vec<&Record<'_>> = records.iter().filter(|r| r.trace_lines > 0).collect();
    for record in &traces {
        assert_eq!(record.level, "ERROR", "line {}", record.line);
        assert!(
            (5..=12).contains(&record.trace_lines),
            "line {}",
            record.line
        );
    }
    let expected_traces = records.len() / 2_000;
    assert!(
        (expected_traces / 3..=expected_traces * 3).contains(&traces.len()),
        "{} stack traces in {} records",
        traces.len(),
        records.len()
    );

    // The levels: INFO 80%, DEBUG 12%, WARN 6%, ERROR 2%, within one point.
    let total = facts.records;
    let near = |count: u64, percent: u64| count.abs_diff(total * percent / 100) <= total / 100;
    assert!(near(facts.levels.info, 80), "{:?}", facts.levels);
    assert!(near(facts.levels.debug, 12), "{:?}", facts.levels);
    assert!(near(facts.levels.warn, 6), "{:?}", facts.levels);
    assert!(near(facts.levels.error, 2), "{:?}", facts.levels);
}

#[test]
fn a_file_of_8_kb_is_written_and_its_facts_are_true() {
    let (bytes, facts) = generate(8 * KB, 1);
    assert!(bytes.len() as u64 >= 8 * KB);
    assert_facts_are_true(&bytes, &facts, 8 * KB, 1);

    // It is too short for a planted repeat, and the facts say so.
    assert!(facts.records < 250);
    for repeat in &facts.repeats {
        assert_eq!(repeat.count, 0);
        assert_eq!(repeat.first_line, None);
        assert_eq!(repeat.last_line, None);
    }
}

#[test]
fn the_smallest_file_is_one_record() {
    let (bytes, facts) = generate(1, 1);
    assert_facts_are_true(&bytes, &facts, 1, 1);
    assert_eq!(facts.records, 1);
    assert_eq!(facts.first_time, facts.last_time);
    assert!(facts.gaps.is_empty());
    assert_eq!(facts.token.count, 0);
}
