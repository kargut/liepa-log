//! scan-bench: how many seconds does one pass over a large log take?
//!
//! A throwaway program for docs/scan-benchmark.md. It is rough on purpose and
//! nothing in `core/` is copied from it without a review.
//!
//! Usage: scan-bench <file> <A|B|C|D> [buffer] [runs]
//!
//!   A  read only
//!   B  A, and every line end found with memchr
//!   C  B, and the timestamp of every record parsed by hand
//!   D  as C, but a regular expression decides which lines are records
//!
//! The buffer is a number of bytes, or a number with KB or MB (powers of
//! 1,024). The default is 1MB and 5 runs. If `<file>.facts.json` exists, the
//! result is compared with it.

use std::fs::File;
use std::io::{self, Read};
use std::process::ExitCode;
use std::time::Instant;

use memchr::{memchr_iter, memrchr};
use regex::bytes::Regex;
use serde_json::Value;

const MB: f64 = 1024.0 * 1024.0;

/// What one pass saw. The fields a variant does not fill stay at zero.
#[derive(Clone, Debug, Default, PartialEq)]
struct Report {
    bytes: u64,
    lines: u64,
    /// Without the line end.
    longest_line: u64,
    records: u64,
    /// Lines that neither start with a space nor with a timestamp.
    no_timestamp: u64,
    /// Records that are earlier than the record before them.
    out_of_order: u64,
    first_time: Option<i64>,
    last_time: Option<i64>,
    /// The largest gap between two records that follow each other.
    gap_micros: i64,
    /// The first line of the record before that gap, and of the one after.
    gap_after_line: u64,
    gap_next_line: u64,
}

// ---------------------------------------------------------------- the pass

/// Variant A: read every byte, look at none.
fn pass_read_only(path: &str, buffer: usize) -> io::Result<Report> {
    let mut file = File::open(path)?;
    let mut buf = vec![0u8; buffer];
    let mut bytes = 0u64;
    loop {
        let n = read_some(&mut file, &mut buf)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
    }
    Ok(Report {
        bytes,
        ..Report::default()
    })
}

/// Variants B, C and D: read into one buffer and hand every line to `sink`.
///
/// A line that crosses the end of the buffer is not read twice: its first
/// part is moved to the start of the buffer and the next read fills in behind
/// it. A line longer than the buffer makes the buffer grow.
fn pass_lines<S: Sink>(path: &str, buffer: usize, sink: &mut S) -> io::Result<u64> {
    let mut file = File::open(path)?;
    let mut buf = vec![0u8; buffer];
    let mut filled = 0usize;
    let mut bytes = 0u64;
    loop {
        if filled == buf.len() {
            buf.resize(buf.len() * 2, 0);
        }
        let n = read_some(&mut file, &mut buf[filled..])?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        let end = filled + n;
        // The carried part holds no line end, so only the new bytes can.
        match memrchr(b'\n', &buf[filled..end]) {
            Some(i) => {
                let cut = filled + i + 1;
                let mut start = 0;
                for pos in memchr_iter(b'\n', &buf[..cut]) {
                    sink.line(&buf[start..pos]);
                    start = pos + 1;
                }
                buf.copy_within(cut..end, 0);
                filled = end - cut;
            }
            None => filled = end,
        }
    }
    if filled > 0 {
        // The last line has no line end.
        sink.line(&buf[..filled]);
    }
    Ok(bytes)
}

fn read_some(file: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    loop {
        match file.read(buf) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            other => return other,
        }
    }
}

trait Sink {
    fn line(&mut self, line: &[u8]);
}

/// Variant B: count the lines. The longest line is kept so that the place of
/// every line end is used, and not only their number.
#[derive(Default)]
struct LineEnds {
    report: Report,
}

impl Sink for LineEnds {
    #[inline(always)]
    fn line(&mut self, line: &[u8]) {
        self.report.lines += 1;
        self.report.longest_line = self.report.longest_line.max(line.len() as u64);
    }
}

/// Variants C and D: records, times and the largest gap.
struct Timestamps<'r> {
    report: Report,
    /// Variant D: the expression that decides whether a line is a record.
    regex: Option<&'r Regex>,
    prev_time: i64,
    prev_line: u64,
}

impl<'r> Timestamps<'r> {
    fn new(regex: Option<&'r Regex>) -> Self {
        Self {
            report: Report::default(),
            regex,
            prev_time: 0,
            prev_line: 0,
        }
    }

    #[inline(always)]
    fn record(&mut self, time: i64) {
        let line = self.report.lines;
        if self.report.records == 0 {
            self.report.first_time = Some(time);
        } else {
            // A gap is never negative: a record that is earlier than the
            // one before it has a gap of zero.
            let gap = time - self.prev_time;
            if gap < 0 {
                self.report.out_of_order += 1;
            } else if gap > self.report.gap_micros {
                self.report.gap_micros = gap;
                self.report.gap_after_line = self.prev_line;
                self.report.gap_next_line = line;
            }
        }
        self.report.records += 1;
        self.report.last_time = Some(time);
        self.prev_time = time;
        self.prev_line = line;
    }
}

impl Sink for Timestamps<'_> {
    #[inline(always)]
    fn line(&mut self, line: &[u8]) {
        self.report.lines += 1;
        self.report.longest_line = self.report.longest_line.max(line.len() as u64);
        match self.regex {
            None => {
                // A line that starts with a space belongs to the record above.
                if line.first() == Some(&b' ') {
                    return;
                }
                match parse_timestamp(line) {
                    Some(time) => self.record(time),
                    None => self.report.no_timestamp += 1,
                }
            }
            Some(regex) => {
                if !regex.is_match(line) {
                    if line.first() != Some(&b' ') {
                        self.report.no_timestamp += 1;
                    }
                    return;
                }
                match parse_timestamp(line) {
                    Some(time) => self.record(time),
                    None => self.report.no_timestamp += 1,
                }
            }
        }
    }
}

// ------------------------------------------------------------ the timestamp

/// `2026-03-14 09:15:02.123` at the start of the line, as microseconds since
/// 1970-01-01 00:00:00. The time is taken as written: there is no zone.
#[inline(always)]
fn parse_timestamp(line: &[u8]) -> Option<i64> {
    let t: &[u8; 23] = line.get(..23)?.try_into().ok()?;
    if t[4] != b'-'
        || t[7] != b'-'
        || t[10] != b' '
        || t[13] != b':'
        || t[16] != b':'
        || t[19] != b'.'
    {
        return None;
    }
    // A byte that is not a digit gives a value above 9.
    let d = |i: usize| t[i].wrapping_sub(b'0') as i64;
    let digits = [
        d(0),
        d(1),
        d(2),
        d(3),
        d(5),
        d(6),
        d(8),
        d(9),
        d(11),
        d(12),
        d(14),
        d(15),
        d(17),
        d(18),
        d(20),
        d(21),
        d(22),
    ];
    if digits.iter().any(|&v| v > 9) {
        return None;
    }
    let year = digits[0] * 1000 + digits[1] * 100 + digits[2] * 10 + digits[3];
    let month = digits[4] * 10 + digits[5];
    let day = digits[6] * 10 + digits[7];
    let hour = digits[8] * 10 + digits[9];
    let minute = digits[10] * 10 + digits[11];
    let second = digits[12] * 10 + digits[13];
    let millis = digits[14] * 100 + digits[15] * 10 + digits[16];
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let seconds = days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second;
    Some((seconds * 1_000 + millis) * 1_000)
}

/// Days since 1970-01-01 in the proleptic Gregorian calendar.
#[inline(always)]
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The other direction, for printing and for the check.
fn format_timestamp(micros: i64) -> String {
    let millis = micros.div_euclid(1_000);
    let seconds = millis.div_euclid(1_000);
    let days = seconds.div_euclid(86_400);
    let of_day = seconds.rem_euclid(86_400);

    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);

    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}.{:03}",
        of_day / 3_600,
        of_day % 3_600 / 60,
        of_day % 60,
        millis.rem_euclid(1_000)
    )
}

// ---------------------------------------------------------------- the runs

#[derive(Clone, Copy, PartialEq)]
enum Variant {
    A,
    B,
    C,
    D,
}

fn run_once(path: &str, variant: Variant, buffer: usize, regex: &Regex) -> io::Result<Report> {
    match variant {
        Variant::A => pass_read_only(path, buffer),
        Variant::B => {
            let mut sink = LineEnds::default();
            let bytes = pass_lines(path, buffer, &mut sink)?;
            sink.report.bytes = bytes;
            Ok(sink.report)
        }
        Variant::C | Variant::D => {
            let mut sink = Timestamps::new((variant == Variant::D).then_some(regex));
            let bytes = pass_lines(path, buffer, &mut sink)?;
            sink.report.bytes = bytes;
            Ok(sink.report)
        }
    }
}

fn parse_size(text: &str) -> Option<usize> {
    let upper = text.to_ascii_uppercase();
    let (digits, factor) = if let Some(d) = upper.strip_suffix("KB") {
        (d, 1024)
    } else if let Some(d) = upper.strip_suffix("MB") {
        (d, 1024 * 1024)
    } else {
        (upper.as_str(), 1)
    };
    let n: usize = digits.parse().ok()?;
    (n > 0).then(|| n * factor)
}

fn usage() -> ExitCode {
    eprintln!("usage: scan-bench <file> <A|B|C|D> [buffer, default 1MB] [runs, default 5]");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 || args.len() > 4 {
        return usage();
    }
    let path = args[0].as_str();
    let (variant, letter) = match args[1].to_ascii_uppercase().as_str() {
        "A" => (Variant::A, 'A'),
        "B" => (Variant::B, 'B'),
        "C" => (Variant::C, 'C'),
        "D" => (Variant::D, 'D'),
        _ => return usage(),
    };
    let buffer_text = args.get(2).map_or("1MB", String::as_str);
    let Some(buffer) = parse_size(buffer_text) else {
        return usage();
    };
    let runs: usize = match args.get(3).map_or(Ok(5), |r| r.parse()) {
        Ok(n) if n > 0 => n,
        _ => return usage(),
    };

    // Compiled once, outside the timed passes.
    let regex = Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2}\.[0-9]{3}")
        .expect("the expression is valid");

    println!(
        "scan-bench: variant {letter}, buffer {buffer_text} ({buffer} bytes), {runs} runs, {path}"
    );

    let mut seconds = Vec::with_capacity(runs);
    let mut report: Option<Report> = None;
    for run in 1..=runs {
        let start = Instant::now();
        let result = run_once(path, variant, buffer, &regex);
        let elapsed = start.elapsed().as_secs_f64();
        let this = match result {
            Ok(r) => r,
            Err(e) => {
                eprintln!("scan-bench: {path}: {e}");
                return ExitCode::FAILURE;
            }
        };
        println!(
            "run {run}: {elapsed:.4} s  {:.0} MB/s",
            this.bytes as f64 / MB / elapsed
        );
        if let Some(first) = &report {
            if *first != this {
                eprintln!("scan-bench: run {run} saw something else than run 1");
                return ExitCode::FAILURE;
            }
        } else {
            report = Some(this);
        }
        seconds.push(elapsed);
    }
    let report = report.expect("there is at least one run");

    seconds.sort_by(f64::total_cmp);
    let min = seconds[0];
    let median = if runs % 2 == 1 {
        seconds[runs / 2]
    } else {
        (seconds[runs / 2 - 1] + seconds[runs / 2]) / 2.0
    };
    println!(
        "summary: variant {letter}  buffer {buffer_text}  min {min:.4} s  median {median:.4} s  {:.0} MB/s at the median",
        report.bytes as f64 / MB / median
    );

    println!("bytes: {}", report.bytes);
    if variant != Variant::A {
        println!("lines: {}", report.lines);
        println!("longest line: {} bytes", report.longest_line);
    }
    if matches!(variant, Variant::C | Variant::D) {
        println!("records: {}", report.records);
        println!(
            "lines without a timestamp or a leading space: {}",
            report.no_timestamp
        );
        println!("records out of order: {}", report.out_of_order);
        if let (Some(first), Some(last)) = (report.first_time, report.last_time) {
            println!("first time: {}", format_timestamp(first));
            println!("last time: {}", format_timestamp(last));
        }
        println!(
            "largest gap: {:.3} s after line {}, next line {}",
            report.gap_micros as f64 / 1e6,
            report.gap_after_line,
            report.gap_next_line
        );
    }

    check(path, variant, &report)
}

// --------------------------------------------------------------- the check

/// Compares what the pass saw with `<file>.facts.json`, the facts the
/// generator wrote. Each variant is checked on what it reports.
fn check(path: &str, variant: Variant, report: &Report) -> ExitCode {
    let facts_path = format!("{path}.facts.json");
    let text = match std::fs::read_to_string(&facts_path) {
        Ok(t) => t,
        Err(e) => {
            println!("check: not done, {facts_path}: {e}");
            return ExitCode::SUCCESS;
        }
    };
    let facts: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            println!("check: FAILED, {facts_path} is not JSON: {e}");
            return ExitCode::FAILURE;
        }
    };

    let mut differs: Vec<String> = Vec::new();
    let mut number = |key: &str, seen: u64| match facts.get(key).and_then(Value::as_u64) {
        Some(want) if want == seen => {}
        Some(want) => differs.push(format!("{key}: facts {want}, pass {seen}")),
        None => differs.push(format!("{key}: not in the facts")),
    };

    number("bytes", report.bytes);
    if variant != Variant::A {
        number("lines", report.lines);
        number("longest_line_bytes", report.longest_line);
    }
    if matches!(variant, Variant::C | Variant::D) {
        number("records", report.records);

        let mut time = |key: &str, seen: Option<i64>| {
            let seen = seen.map(format_timestamp).unwrap_or_else(|| "none".into());
            match facts.get(key).and_then(Value::as_str) {
                Some(want) if want == seen => {}
                Some(want) => differs.push(format!("{key}: facts {want}, pass {seen}")),
                None => differs.push(format!("{key}: not in the facts")),
            }
        };
        time("first_time", report.first_time);
        time("last_time", report.last_time);

        // The largest of the planted gaps.
        let largest = facts
            .get("gaps")
            .and_then(Value::as_array)
            .and_then(|gaps| {
                gaps.iter()
                    .max_by_key(|g| g.get("seconds").and_then(Value::as_u64).unwrap_or(0))
            });
        match largest {
            Some(gap) => {
                let field = |key: &str| gap.get(key).and_then(Value::as_u64).unwrap_or(0);
                let want = (field("seconds"), field("after_line"), field("next_line"));
                let seen_seconds = report.gap_micros as u64 / 1_000_000;
                let whole = report.gap_micros % 1_000_000 == 0;
                let seen = (seen_seconds, report.gap_after_line, report.gap_next_line);
                if want != seen || !whole {
                    differs.push(format!(
                        "largest gap: facts {} s after line {} next line {}, pass {:.6} s after line {} next line {}",
                        want.0,
                        want.1,
                        want.2,
                        report.gap_micros as f64 / 1e6,
                        seen.1,
                        seen.2
                    ));
                }
            }
            None => differs.push("gaps: none in the facts".into()),
        }
    }

    if differs.is_empty() {
        println!("check: ok");
        ExitCode::SUCCESS
    } else {
        println!("check: FAILED");
        for d in &differs {
            println!("  {d}");
        }
        ExitCode::FAILURE
    }
}
