//! Checks of step 2 as a whole, which no single part of it had.
//!
//! Every log of `testdata/` has its facts. A log reads the same with Windows line ends as
//! with Unix ones. One file gives the same lines however they are asked for. And the core
//! is made of what the step allows: two crates, and code that is safe and synchronous.

mod common;

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use common::{Facts, logs, testdata};
use liepa_log_core::{
    CarriedYear, Description, Format, IndexOptions, Line, LineEnds, LineReader, LinesOptions,
    MAX_LINES, MAX_MAX_BYTES, RecordStart, Store, TextLine, Time, Visitor, describe, pass,
    read_lines,
};
use liepa_log_testgen::{Options, write_log};

// ------------------------------------------------------------------ the helpers

/// Writes a file that a test made and returns its path. Every test names its own files.
fn written(name: &str, data: &[u8]) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("step");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    fs::write(&path, data).unwrap();
    path
}

/// The naive reader: every line of `data`, split at `\n`. A `\r` before the `\n` is not
/// part of the line.
fn naive_lines(data: &[u8]) -> Vec<&[u8]> {
    let mut lines = Vec::new();
    let mut start = 0;
    while start < data.len() {
        let (end, next) = match data[start..].iter().position(|&byte| byte == b'\n') {
            Some(at) if at > 0 && data[start + at - 1] == b'\r' => (start + at - 1, start + at + 1),
            Some(at) => (start + at, start + at + 1),
            None => (data.len(), data.len()),
        };
        lines.push(&data[start..end]);
        start = next;
    }
    lines
}

/// Every line of a file as `read_lines` gives it, asked for in answers of 1,000 lines.
fn every_text(path: &Path, options: IndexOptions) -> Vec<TextLine> {
    let store = Store::new();
    let mut texts = Vec::new();
    let mut start = 1;
    loop {
        let asked = LinesOptions {
            start: Some(start),
            count: Some(MAX_LINES),
            max_bytes: Some(MAX_MAX_BYTES),
            index: options,
            ..LinesOptions::default()
        };
        let answer = read_lines(&store, path, &asked).unwrap();
        texts.extend(answer.lines);
        match answer.next_line {
            Some(next) => start = next,
            None => return texts,
        }
    }
}

/// The line and the time of every record of a file, from a pass over all of it.
fn every_record(path: &Path, format: Option<Format>, first_year: i32) -> Vec<(u64, Time)> {
    struct Records(Vec<(u64, Time)>);
    impl Visitor for Records {
        fn line(&mut self, line: Line<'_>, record: Option<RecordStart>) -> ControlFlow<()> {
            if let Some(record) = record {
                self.0.push((line.number, record.time));
            }
            ControlFlow::Continue(())
        }
    }
    let mut records = Records(Vec::new());
    let reader = LineReader::new(File::open(path).unwrap());
    let mut year = CarriedYear::starting_in(first_year);
    pass(reader, format, &mut year, &mut records).unwrap();
    records.0
}

// ---------------------------------------------------------- every log has its facts

#[test]
fn every_log_of_testdata_has_its_facts_and_every_facts_file_its_log() {
    let folder = testdata("");
    let names: BTreeSet<String> = fs::read_dir(&folder)
        .unwrap_or_else(|error| panic!("{}: {error}", folder.display()))
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();

    // The folder holds its description, logs and facts files, and nothing else.
    assert!(names.contains("README.md"), "testdata/README.md is missing");
    let (facts_files, logs_there): (Vec<&String>, Vec<&String>) = names
        .iter()
        .filter(|name| *name != "README.md")
        .partition(|name| name.ends_with(".facts.txt"));

    let stem = |name: &str| match name.rsplit_once('.') {
        Some((stem, _)) => stem.to_owned(),
        None => panic!("testdata/{name} has no extension"),
    };
    let without_facts: Vec<&String> = logs_there
        .iter()
        .copied()
        .filter(|log| !names.contains(&format!("{}.facts.txt", stem(log))))
        .collect();
    assert!(
        without_facts.is_empty(),
        "logs of testdata/ with no facts file: {without_facts:?}"
    );

    let log_stems: Vec<String> = logs_there.iter().map(|log| stem(log)).collect();
    for facts_file in &facts_files {
        let facts_stem = facts_file.strip_suffix(".facts.txt").unwrap();
        let its_logs = log_stems.iter().filter(|stem| *stem == facts_stem).count();
        assert_eq!(
            its_logs, 1,
            "testdata/{facts_file} has {its_logs} logs, and a facts file has one"
        );
    }

    // So the tests that walk the folder read every log of it: five of step 1, fourteen
    // hard files and the three files of step 3.
    let walked: Vec<String> = logs().into_iter().map(|(name, _)| name).collect();
    assert_eq!(walked.iter().collect::<Vec<_>>(), logs_there);
    assert_eq!(walked.len(), 22);
    assert_eq!(facts_files.len(), 22);
}

// ---------------------------------------------------------- Windows and Unix twins

/// The five logs of step 1.
const STEP_1_LOGS: [&str; 5] = [
    "iso8601.log",
    "datetime.log",
    "syslog.log",
    "access.log",
    "epoch.log",
];

/// A description without what names the file and its line ends.
fn without_the_file(mut description: Description) -> Description {
    description.file.clear();
    description.bytes = 0;
    description.line_ends = LineEnds::None;
    description
}

#[test]
fn the_logs_of_step_1_read_the_same_with_windows_line_ends() {
    for name in STEP_1_LOGS {
        let facts = Facts::of(name);
        // A syslog file does not say its year, so the facts do.
        let options = IndexOptions {
            time_format: None,
            year: facts
                .get("year_of_last_record")
                .map(|_| facts.number("year_of_last_record") as i32),
        };

        let unix_path = testdata(name);
        let unix = fs::read(&unix_path).unwrap();
        assert!(!unix.contains(&b'\r'), "{name} has Unix line ends");
        let lines = facts.number("lines");
        assert_eq!(naive_lines(&unix).len() as u64, lines, "{name}");

        // The twin: `\r\n` in place of every `\n`.
        let mut windows = Vec::with_capacity(unix.len() + lines as usize);
        for &byte in &unix {
            if byte == b'\n' {
                windows.push(b'\r');
            }
            windows.push(byte);
        }
        assert_eq!(windows.len() as u64, unix.len() as u64 + lines, "{name}");
        let windows_path = written(&format!("windows-{name}"), &windows);

        // The same lines and records, and the same first and last record.
        let unix_index = Store::new().index(&unix_path, &options, || false).unwrap();
        let windows_index = Store::new()
            .index(&windows_path, &options, || false)
            .unwrap();
        let (unix_totals, windows_totals) = (&unix_index.totals, &windows_index.totals);
        assert_eq!(windows_totals.lines, lines, "{name}");
        assert_eq!(windows_totals.lines, unix_totals.lines, "{name}");
        assert_eq!(windows_totals.records, unix_totals.records, "{name}");
        assert_eq!(windows_totals.records, facts.number("records"), "{name}");
        assert_eq!(
            windows_totals.first_record, unix_totals.first_record,
            "{name}"
        );
        assert_eq!(
            windows_totals.last_record, unix_totals.last_record,
            "{name}"
        );
        assert_eq!(
            windows_totals.longest_line, unix_totals.longest_line,
            "{name}"
        );
        assert_eq!(
            windows_totals.out_of_order, unix_totals.out_of_order,
            "{name}"
        );
        assert_eq!(
            (unix_totals.crlf_lines, windows_totals.crlf_lines),
            (0, lines)
        );
        assert_eq!(windows_totals.bytes, unix_totals.bytes + lines, "{name}");
        assert_eq!(
            windows_index.detection, unix_index.detection,
            "{name}: the format and its sample"
        );

        // The same time for every record.
        let format = unix_index.detection.format;
        let first = unix_totals.first_record.as_ref().expect(name);
        let first_year: i32 = first.time.to_iso(false)[..4].parse().unwrap();
        let unix_records = every_record(&unix_path, format, first_year);
        let windows_records = every_record(&windows_path, format, first_year);
        assert_eq!(unix_records.len() as u64, unix_totals.records, "{name}");
        assert_eq!(windows_records, unix_records, "{name}");

        // The same text for every line, and no `\r` in any of them.
        let unix_texts = every_text(&unix_path, options);
        let windows_texts = every_text(&windows_path, options);
        assert_eq!(unix_texts.len() as u64, lines, "{name}");
        for (windows_line, unix_line) in windows_texts.iter().zip(&unix_texts) {
            assert_eq!(windows_line, unix_line, "{name}");
            assert!(
                !windows_line.text.contains('\r'),
                "{name}, line {}: {:?}",
                windows_line.line,
                windows_line.text
            );
        }
        assert_eq!(windows_texts.len(), unix_texts.len(), "{name}");
        let naive: Vec<String> = naive_lines(&unix)
            .into_iter()
            .map(|line| String::from_utf8_lossy(line).into_owned())
            .collect();
        let texts: Vec<&str> = windows_texts
            .iter()
            .map(|line| line.text.as_str())
            .collect();
        assert_eq!(texts, naive, "{name}");

        // And the same description, apart from the name, the size and the line ends.
        let unix_described = describe(&Store::new(), &unix_path, &options).unwrap();
        let windows_described = describe(&Store::new(), &windows_path, &options).unwrap();
        assert_eq!(unix_described.line_ends, LineEnds::Lf, "{name}");
        assert_eq!(windows_described.line_ends, LineEnds::CrLf, "{name}");
        assert_eq!(
            without_the_file(windows_described),
            without_the_file(unix_described),
            "{name}"
        );
    }
}

// -------------------------------------------------------------- one file, three ways

#[test]
fn a_generated_log_of_4_mb_gives_the_same_lines_three_ways() {
    let mut data = Vec::new();
    let options = Options {
        size: 4 * 1024 * 1024,
        seed: 29,
    };
    let facts = write_log(&options, &mut data).unwrap();
    let path = written("three-ways-4mb.log", &data);

    // The naive split of the bytes. No line of a generated log is long enough to be cut.
    let naive: Vec<TextLine> = naive_lines(&data)
        .into_iter()
        .zip(1..)
        .map(|(bytes, line)| TextLine {
            line,
            text: String::from_utf8(bytes.to_vec()).expect("a generated log is UTF-8"),
            cut_bytes: None,
        })
        .collect();
    let lines = naive.len() as u64;
    assert_eq!(lines, facts.lines);
    assert!(lines > 40_000, "{lines} lines");

    let store = Store::new();
    let ask = |options: LinesOptions| {
        let asked = LinesOptions {
            max_bytes: Some(MAX_MAX_BYTES),
            ..options
        };
        let answer = read_lines(&store, &path, &asked).unwrap();
        assert_eq!(answer.lines_in_file, lines);
        assert_eq!(answer.returned, answer.total);
        assert!(!answer.truncated);
        answer
    };
    let from = |start: u64, count: u64| LinesOptions {
        start: Some(start),
        count: Some(count),
        ..LinesOptions::default()
    };

    // From the start, in answers of 1,000 lines and in answers of 7.
    for count in [1_000, 7] {
        let mut texts = Vec::with_capacity(naive.len());
        let mut answers = 0;
        let mut start = 1;
        loop {
            let answer = ask(from(start, count));
            answers += 1;
            assert_eq!(answer.total, count.min(lines - start + 1), "from {start}");
            texts.extend(answer.lines);
            match answer.next_line {
                Some(next) => {
                    assert_eq!(next, start + count);
                    start = next;
                }
                None => break,
            }
        }
        assert_eq!(answers, lines.div_ceil(count), "answers of {count}");
        assert!(texts == naive, "answers of {count}: the texts differ");
    }

    // From the end, in answers of 50: the last lines first, and then the 50 before them,
    // down to line 1.
    let answer = ask(LinesOptions {
        last: Some(50),
        ..LinesOptions::default()
    });
    assert_eq!(answer.next_line, None);
    let mut first = answer.lines[0].line;
    assert_eq!(first, lines - 49);
    let mut answers = vec![answer.lines];
    while first > 1 {
        let start = first.saturating_sub(50).max(1);
        let answer = ask(from(start, first - start));
        assert_eq!(answer.next_line, Some(first));
        first = start;
        answers.push(answer.lines);
    }
    assert_eq!(answers.len() as u64, lines.div_ceil(50));
    let texts: Vec<TextLine> = answers.into_iter().rev().flatten().collect();
    assert!(texts == naive, "from the end: the texts differ");

    fs::remove_file(&path).unwrap();
}

// ------------------------------------------------------------ what the core is made of

/// The text of a file of the `core` crate.
fn crate_file(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[test]
fn the_core_depends_on_memchr_and_serde_and_forbids_unsafe_code() {
    // The names under `[dependencies]` of the manifest, up to the next section.
    let manifest = crate_file("Cargo.toml");
    let dependencies: Vec<&str> = manifest
        .lines()
        .skip_while(|line| line.trim() != "[dependencies]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split(['.', '=', ' ']).next())
        .filter(|name| !name.is_empty())
        .collect();
    assert_eq!(dependencies, ["memchr", "serde"]);

    // The lints of the workspace are the lints of the core, and they forbid unsafe code:
    // the compiler refuses it. Read by lines, so the line ends of the checkout do not count.
    let follows = |text: &str, section: &str, setting: &str| {
        text.lines()
            .zip(text.lines().skip(1))
            .any(|(first, second)| first.trim() == section && second.trim() == setting)
    };
    assert!(
        follows(&manifest, "[lints]", "workspace = true"),
        "{manifest}"
    );
    let workspace = crate_file("../Cargo.toml");
    assert!(
        follows(
            &workspace,
            "[workspace.lints.rust]",
            "unsafe_code = \"forbid\""
        ),
        "{workspace}"
    );
}

#[test]
fn the_code_of_the_core_is_synchronous() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = 0;
    for entry in fs::read_dir(&folder).unwrap() {
        let path = entry.unwrap().path();
        let text = fs::read_to_string(&path).unwrap();
        for (line, number) in text.lines().zip(1..) {
            // What stands after `//` is a comment.
            let code = line.split("//").next().unwrap_or_default();
            for word in code.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
                assert!(
                    !["async", "await", "tokio", "unsafe", "regex", "memmap"].contains(&word),
                    "{}:{number}: {word}",
                    path.display()
                );
            }
        }
        files += 1;
    }
    // The twenty-five modules and `lib.rs`.
    assert_eq!(files, 26);
}
