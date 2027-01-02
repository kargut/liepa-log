//! What the test files of `core` share: the files of `testdata/` and their facts.
//!
//! A test file takes it in with `mod common;`. Not every test file uses every function.

#![allow(dead_code)]

use std::cmp::Reverse;
use std::fs;
use std::path::PathBuf;

use liepa_log_core::{
    AnsweredRecord, Duration, Format, GAP_TEXT_CHARS, Gap, GapAfter, IndexOptions, Store, Time,
    When, find_timestamp,
};
use liepa_log_testgen::{Options, write_log};

/// The path of a file of `testdata/`.
pub fn testdata(name: &str) -> PathBuf {
    [env!("CARGO_MANIFEST_DIR"), "..", "testdata", name]
        .iter()
        .collect()
}

/// The facts of one log of `testdata/`: the keys and values of its facts file, in the order
/// of the file.
#[derive(Debug, Clone)]
pub struct Facts {
    file: String,
    pairs: Vec<(String, String)>,
}

impl Facts {
    /// Reads the facts of a log: `datetime.log` has them in `datetime.facts.txt`.
    ///
    /// # Panics
    ///
    /// When the facts file is not there, or when a line of it is not `key: value`.
    pub fn of(log: &str) -> Facts {
        let stem = log.rsplit_once('.').map_or(log, |(stem, _)| stem);
        let file = format!("{stem}.facts.txt");
        let text = fs::read_to_string(testdata(&file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let pairs = text
            .lines()
            .map(|line| {
                let (key, value) = line
                    .split_once(": ")
                    .unwrap_or_else(|| panic!("{file}: {line:?} is not `key: value`"));
                (key.to_owned(), value.to_owned())
            })
            .collect();
        Facts { file, pairs }
    }

    /// The keys, in the order of the file.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.pairs.iter().map(|(key, _)| key.as_str())
    }

    /// The value of a key, or nothing when the facts do not have it.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.pairs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, value)| value.as_str())
    }

    /// The value of a key that the facts must have.
    pub fn text(&self, key: &str) -> &str {
        self.get(key)
            .unwrap_or_else(|| panic!("{}: no {key}", self.file))
    }

    /// The value of a key as a number.
    pub fn number(&self, key: &str) -> u64 {
        let text = self.text(key);
        text.parse()
            .unwrap_or_else(|_| panic!("{}: {key} is {text:?}, not a number", self.file))
    }

    /// The value of a key as numbers with commas between them: `3, 4, 5`.
    pub fn numbers(&self, key: &str) -> Vec<u64> {
        let text = self.text(key);
        text.split(", ")
            .map(|number| {
                number
                    .parse()
                    .unwrap_or_else(|_| panic!("{}: {key} is {text:?}, not numbers", self.file))
            })
            .collect()
    }
}

/// The naive reader: every line of `data` with its offset and its bytes, split at `\n`. A
/// `\r` before the `\n` is not part of the line.
pub fn naive_lines(data: &[u8]) -> Vec<(u64, &[u8])> {
    let mut lines = Vec::new();
    let mut start = 0;
    while start < data.len() {
        let (end, next) = match data[start..].iter().position(|&byte| byte == b'\n') {
            Some(at) if at > 0 && data[start + at - 1] == b'\r' => (start + at - 1, start + at + 1),
            Some(at) => (start + at, start + at + 1),
            None => (data.len(), data.len()),
        };
        lines.push((start as u64, &data[start..end]));
        start = next;
    }
    lines
}

/// A generated log and its facts.
pub fn generated(size: u64, seed: u64) -> (Vec<u8>, liepa_log_testgen::Facts) {
    let mut data = Vec::new();
    let facts = write_log(&Options { size, seed }, &mut data).unwrap();
    assert_eq!(data.len() as u64, facts.bytes);
    (data, facts)
}

/// The value of a key in a facts file of the generator, as the text between its quotes or
/// up to the comma.
pub fn json_value<'a>(json: &'a str, key: &str) -> &'a str {
    let after = json
        .split_once(&format!("\"{key}\":"))
        .unwrap_or_else(|| panic!("no {key} in the facts"))
        .1
        .trim_start();
    let end = after.find([',', '\n']).unwrap();
    after[..end].trim_matches('"')
}

/// Every log of `testdata/` with its facts, by name: each file that has a facts file beside
/// it. A test that walks these covers a new file without a new line of code.
pub fn logs() -> Vec<(String, Facts)> {
    let folder = testdata("");
    let mut names: Vec<String> = fs::read_dir(&folder)
        .unwrap_or_else(|e| panic!("{}: {e}", folder.display()))
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();

    let logs: Vec<(String, Facts)> = names
        .iter()
        .filter(|name| !name.ends_with(".facts.txt"))
        .filter_map(|name| {
            let (stem, _) = name.rsplit_once('.')?;
            names
                .contains(&format!("{stem}.facts.txt"))
                .then(|| (name.clone(), Facts::of(name)))
        })
        .collect();
    assert!(!logs.is_empty(), "{} holds no logs", folder.display());
    logs
}

/// The options that the facts of a log ask for: a syslog file does not say its year.
pub fn options_of(facts: &Facts) -> IndexOptions {
    IndexOptions {
        time_format: None,
        year: facts
            .get("year_of_last_record")
            .map(|_| facts.number("year_of_last_record") as i32),
    }
}

/// Every log of `testdata/` that has a family, with its facts.
pub fn logs_with_a_family() -> Vec<(String, Facts)> {
    let logs: Vec<(String, Facts)> = logs()
        .into_iter()
        .filter(|(_, facts)| facts.get("refused").is_none() && facts.text("family") != "none")
        .collect();
    assert!(logs.len() >= 20, "{} logs", logs.len());
    logs
}

/// A record as a naive reading of a file has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NaiveRecord {
    /// The number of its first line.
    pub line: u64,
    pub time: Time,
    /// The latest time of the records up to this one.
    pub clock: Time,
    /// Whether it is earlier than the latest time of the records before it.
    pub late: bool,
    /// The bytes of its first line.
    pub bytes: Vec<u8>,
    /// The lines that stand under it.
    pub lines_under: u64,
}

impl NaiveRecord {
    /// The text of its first line, for a line that is short enough not to be cut.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }
}

/// Every record of `data`, found with the function that finds a timestamp alone, with the
/// clock kept in a plain variable.
///
/// A syslog timestamp has no year. It gets `year`, the year of the last record, and the
/// year before it when its month is later than the month of the last record: that is right
/// for a file of less than a year. The byte order mark of UTF-8 is no part of line 1.
pub fn naive_records(data: &[u8], format: Format, year: Option<i32>) -> Vec<NaiveRecord> {
    let data = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(data);
    let lines = naive_lines(data);
    let written = |bytes: &[u8]| find_timestamp(format, bytes).map(|(_, timestamp)| timestamp.when);
    let last_month = lines
        .iter()
        .rev()
        .find_map(|(_, bytes)| match written(bytes) {
            Some(When::NoYear(no_year)) => Some(no_year.month()),
            _ => None,
        });

    let mut records: Vec<NaiveRecord> = Vec::new();
    let mut clock: Option<Time> = None;
    for (number, (_, bytes)) in (1..).zip(lines) {
        let time = written(bytes).and_then(|when| match when {
            When::Time(time) => Some(time),
            When::NoYear(no_year) => {
                let year = year.expect("a syslog file needs the year of its facts");
                let before = last_month.is_some_and(|last| no_year.month() > last);
                no_year.in_year(year - i32::from(before))
            }
        });
        match (time, records.last_mut()) {
            (Some(time), _) => {
                let late = clock.is_some_and(|clock| time < clock);
                clock = clock.max(Some(time));
                records.push(NaiveRecord {
                    line: number,
                    time,
                    clock: clock.unwrap(),
                    late,
                    bytes: bytes.to_vec(),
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

/// The naive records of a log of `testdata/`, in the format that detection finds for it
/// and with the year of its facts.
pub fn naive_of(name: &str) -> Vec<NaiveRecord> {
    let facts = Facts::of(name);
    let options = options_of(&facts);
    let index = Store::new()
        .index(&testdata(name), &options, || false)
        .unwrap_or_else(|error| panic!("{name}: {error}"));
    let format = index.detection.format.expect("a log with a family");
    assert_eq!(format.family.name(), facts.text("family"), "{name}");
    let data = fs::read(testdata(name)).unwrap();
    naive_records(&data, format, options.year)
}

/// A gap by the naive calculation: its microseconds, the record that set the clock, and
/// the record whose gap it is.
pub type NaiveGap<'a> = (i64, &'a NaiveRecord, &'a NaiveRecord);

/// The records of an interval by the naive calculation: those whose clock is at or after
/// `from` and before `to`.
pub fn naive_range(
    records: &[NaiveRecord],
    from: Option<Time>,
    to: Option<Time>,
) -> Vec<&NaiveRecord> {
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
pub fn naive_gaps<'a>(records: &[&'a NaiveRecord]) -> Vec<NaiveGap<'a>> {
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
pub fn answered(gap: &NaiveGap<'_>, zoned: bool) -> Gap {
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

/// The note on so many records out of order, or no note for none.
pub fn late_note(late: usize) -> Vec<String> {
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
pub fn late_in(inside: &[&NaiveRecord]) -> usize {
    inside.iter().skip(1).filter(|record| record.late).count()
}

/// The keys of a JSON text, in the order in which they stand in it: every string that a
/// `:` follows. A parsed value forgets the order of its keys, and a result fixes it.
pub fn json_keys(json: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut chars = json.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut text = String::new();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => {
                    text.push(c);
                    text.extend(chars.next());
                }
                c => text.push(c),
            }
        }
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        if chars.peek() == Some(&':') {
            keys.push(text);
        }
    }
    keys
}
