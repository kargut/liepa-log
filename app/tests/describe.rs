//! Tests of `liepa-log describe`. Each one runs the built binary from the folder of the
//! `app` crate, so the sample files are at `../testdata/`.

use std::collections::HashMap;
use std::fs;
use std::process::{Command, Output};

use serde_json::Value;

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_liepa-log"))
        .args(args)
        .output()
        .expect("the binary starts")
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("the output is UTF-8")
}

/// The path of a sample file, as a test writes it on the command line.
fn sample(name: &str) -> String {
    format!("../testdata/{name}")
}

/// The text of a description that succeeds: exit code 0 and nothing on stderr.
fn described(args: &[&str]) -> String {
    let output = run(args);
    assert_eq!(text(&output.stderr), "", "stderr of {args:?}");
    assert_eq!(output.status.code(), Some(0), "exit code of {args:?}");
    text(&output.stdout).to_owned()
}

/// The JSON of `describe <file> --json` with more arguments. It ends with one line end.
fn described_json(name: &str, more: &[&str]) -> Value {
    let file = sample(name);
    let mut args = vec!["describe", file.as_str(), "--json"];
    args.extend(more);
    let stdout = described(&args);
    assert!(stdout.ends_with("}\n"), "{stdout:?}");
    assert!(!stdout.ends_with("\n\n"), "{stdout:?}");
    serde_json::from_str(&stdout).expect("the output is JSON")
}

/// A description that fails: the exit code and stderr. Nothing is on stdout.
fn refused(args: &[&str]) -> (Option<i32>, String) {
    let output = run(args);
    assert_eq!(text(&output.stdout), "", "stdout of {args:?}");
    (output.status.code(), text(&output.stderr).to_owned())
}

/// The facts of a sample file: the keys and values of its facts file.
fn facts(name: &str) -> HashMap<String, String> {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let file = sample(&format!("{stem}.facts.txt"));
    fs::read_to_string(&file)
        .unwrap_or_else(|error| panic!("{file}: {error}"))
        .lines()
        .map(|line| {
            let (key, value) = line.split_once(": ").expect("a fact is `key: value`");
            (key.to_owned(), value.to_owned())
        })
        .collect()
}

/// Checks the lines, the records and the format of a description against the facts.
fn assert_facts(name: &str, json: &Value) {
    let facts = facts(name);
    let number = |key: &str| facts[key].parse::<u64>().expect("the fact is a number");
    assert_eq!(json["file"], sample(name), "{name}");
    assert_eq!(
        json["bytes"],
        fs::metadata(sample(name)).unwrap().len(),
        "{name}"
    );
    assert_eq!(json["lines"], number("lines"), "{name}");
    assert_eq!(json["records"], number("records"), "{name}");
    assert_eq!(json["format"]["family"], facts["family"], "{name}");
    assert_eq!(json["format"]["place"], facts["place"], "{name}");
    assert_eq!(json["format"]["source"], "detected", "{name}");
    assert_eq!(json["format"]["matched_lines"], number("records"), "{name}");
    assert_eq!(json["format"]["example"], facts["first_time"], "{name}");
    assert_eq!(json["first_record"]["text"], facts["first_time"], "{name}");
    assert_eq!(
        json["first_record"]["time"], facts["first_time_iso"],
        "{name}"
    );
    assert_eq!(json["last_record"]["text"], facts["last_time"], "{name}");
    assert_eq!(
        json["last_record"]["time"], facts["last_time_iso"],
        "{name}"
    );
}

// ------------------------------------------------------------------------ the text

/// The text for `testdata/datetime.log`, as the prompt of the command shows it.
const DATETIME_TEXT: &str = "\
file: testdata/datetime.log
bytes: 3842
lines: 50
records: 50
line ends: lf
longest line: 101 bytes
time format: datetime@start (detected, 50 of 50 sampled lines)
zone: none
first record: line 1, 2026-03-14T09:15:01.207
last record: line 50, 2026-03-14T09:18:25.649
out of order: 0
lines before the first record: 0
";

#[test]
fn the_text_of_datetime_log_is_the_block_byte_for_byte() {
    // The file is named as it was written on the command line, so only that line differs.
    let expected = DATETIME_TEXT.replace(
        "file: testdata/datetime.log\n",
        "file: ../testdata/datetime.log\n",
    );
    assert_ne!(expected, DATETIME_TEXT);

    let output = run(&["describe", "../testdata/datetime.log"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stderr), "");
    assert_eq!(text(&output.stdout), expected);
    // The line ends are `\n` on both systems.
    assert!(!output.stdout.contains(&b'\r'));
}

#[test]
fn a_file_without_timestamps_is_described_with_its_note() {
    let stdout = described(&["describe", "../testdata/no-timestamps.txt"]);
    assert_eq!(
        stdout,
        "\
file: ../testdata/no-timestamps.txt
bytes: 692
lines: 18
records: 0
line ends: lf
longest line: 78 bytes
time format: none
out of order: 0
lines before the first record: 18
note: No timestamps found in the sampled lines. Pass a time format, or read the file by lines.
"
    );
    // No format: no zone and no record.
    for name in ["zone:", "first record:", "last record:"] {
        assert!(
            !stdout.lines().any(|line| line.starts_with(name)),
            "{name} in {stdout}"
        );
    }
}

#[test]
fn a_syslog_file_gets_the_year_that_was_given() {
    let stdout = described(&["describe", "../testdata/syslog.log", "--year", "2026"]);
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(
        lines.contains(&"time format: syslog@start (detected, 44 of 44 sampled lines)"),
        "{stdout}"
    );
    assert!(
        lines.contains(&"first record: line 1, 2026-03-14T09:15:04"),
        "{stdout}"
    );
    assert!(
        lines.contains(&"last record: line 44, 2026-03-14T09:19:40"),
        "{stdout}"
    );
    // The note is the last line, after the twelve of the description.
    assert_eq!(lines.len(), 13, "{stdout}");
    assert_eq!(
        lines[12],
        "note: The timestamps have no year. The last record was given the year 2026, as asked."
    );

    // Another year moves every record.
    let stdout = described(&["describe", "../testdata/syslog.log", "--year", "2024"]);
    assert!(
        stdout.contains("\nfirst record: line 1, 2024-03-14T09:15:04\n"),
        "{stdout}"
    );
}

#[test]
fn a_given_time_format_is_reported_as_given() {
    let stdout = described(&[
        "describe",
        "../testdata/datetime.log",
        "--time-format",
        "datetime@start",
    ]);
    // Apart from the source, it is the description of the detected format.
    let expected = DATETIME_TEXT
        .replace("file: testdata/", "file: ../testdata/")
        .replace("(detected, ", "(given, ");
    assert_eq!(stdout, expected);

    let json = described_json("datetime.log", &["--time-format", "datetime@start"]);
    assert_eq!(json["format"]["source"], "given");
    assert_eq!(json["format"]["time_format"], "datetime@start");
}

#[test]
fn a_given_format_that_no_line_has_is_described_without_a_zone() {
    let stdout = described(&[
        "describe",
        "../testdata/datetime.log",
        "--time-format",
        "syslog@start",
    ]);
    assert!(
        stdout.contains("\ntime format: syslog@start (given, 0 of 50 sampled lines)\n"),
        "{stdout}"
    );
    assert!(stdout.contains("\nrecords: 0\n"), "{stdout}");
    for name in ["zone:", "first record:", "last record:"] {
        assert!(
            !stdout.lines().any(|line| line.starts_with(name)),
            "{name} in {stdout}"
        );
    }
}

// ------------------------------------------------------------------------ the JSON

#[test]
fn the_json_of_datetime_log_has_the_facts_of_the_file() {
    let output = run(&["describe", "../testdata/datetime.log", "--json"]);
    assert_eq!(output.status.code(), Some(0));
    // Nothing else goes to stdout, and nothing to stderr.
    assert_eq!(text(&output.stderr), "");
    let stdout = text(&output.stdout);
    // The result of the core, pretty-printed, in the order of its fields.
    assert!(
        stdout.starts_with("{\n  \"file\": \"../testdata/datetime.log\",\n  \"bytes\": 3842,\n"),
        "{stdout}"
    );
    assert!(stdout.ends_with("\n  \"notes\": []\n}\n"), "{stdout}");
    assert!(!stdout.contains('\r'));

    let json = described_json("datetime.log", &[]);
    assert_facts("datetime.log", &json);
    assert_eq!(json["line_ends"], "lf");
    assert_eq!(json["longest_line_bytes"], 101);
    assert_eq!(json["format"]["time_format"], "datetime@start");
    assert_eq!(json["format"]["zone"], "none");
    assert_eq!(json["format"]["sampled_lines"], 50);
    assert_eq!(json["first_record"]["line"], 1);
    assert_eq!(json["last_record"]["line"], 50);
    assert_eq!(json["out_of_order"], 0);
    assert_eq!(json["lines_before_first_record"], 0);
    assert_eq!(json["notes"], Value::Array(Vec::new()));
    assert_eq!(json.as_object().map(serde_json::Map::len), Some(12));
}

#[test]
fn the_json_of_three_hard_files_has_their_facts() {
    // Twelve records in 31 lines, under a banner of two lines.
    let json = described_json("stacktrace.log", &[]);
    assert_facts("stacktrace.log", &json);
    assert_eq!(
        (json["lines"].as_u64(), json["records"].as_u64()),
        (Some(31), Some(12))
    );
    assert_eq!(json["format"]["time_format"], "datetime@start");
    assert_eq!(json["lines_before_first_record"], 2);
    assert_eq!(json["first_record"]["line"], 3);
    assert_eq!(json["last_record"]["line"], 31);

    // Windows line ends.
    let json = described_json("crlf.log", &[]);
    assert_facts("crlf.log", &json);
    assert_eq!(
        (json["lines"].as_u64(), json["records"].as_u64()),
        (Some(20), Some(20))
    );
    assert_eq!(json["line_ends"], "crlf");
    assert_eq!(json["format"]["time_format"], "iso8601@start");
    assert_eq!(json["format"]["zone"], "utc");

    // The time is after a `[`, with a zone: 09:15 as written is 07:15 in UTC.
    let json = described_json("access.log", &[]);
    assert_facts("access.log", &json);
    assert_eq!(
        (json["lines"].as_u64(), json["records"].as_u64()),
        (Some(52), Some(52))
    );
    assert_eq!(json["format"]["time_format"], "access@bracket");
    assert_eq!(json["format"]["zone"], "+02:00");
    assert_eq!(json["first_record"]["time"], "2026-03-14T07:15:02Z");
}

// ---------------------------------------------------------------------- the errors

#[test]
fn a_family_that_the_file_does_not_have_is_refused() {
    let (code, stderr) = refused(&[
        "describe",
        "../testdata/datetime.log",
        "--time-format",
        "epoch",
    ]);
    assert_eq!(code, Some(1));
    assert_eq!(
        stderr,
        "liepa-log: describe: no sampled line has a timestamp of the family epoch. Leave the \
         time format out, or name the place too, as in epoch@start\n"
    );
}

#[test]
fn a_time_format_that_is_none_is_refused_with_the_five_families() {
    let (code, stderr) = refused(&[
        "describe",
        "../testdata/datetime.log",
        "--time-format",
        "nonsense",
    ]);
    assert_eq!(code, Some(1));
    assert_eq!(
        stderr,
        "liepa-log: describe: the time format \"nonsense\" names no family that liepa-log \
         reads. The families are iso8601, datetime, syslog, access and epoch\n"
    );

    // The format is read before the file is looked at.
    let (code, stderr) = refused(&["describe", "no-such.log", "--time-format", "datetime@0"]);
    assert_eq!(code, Some(1));
    assert_eq!(
        stderr,
        "liepa-log: describe: the time format \"datetime@0\" names byte 0. The start of the \
         line is written datetime@start\n"
    );
}

#[test]
fn a_file_that_cannot_be_read_has_its_message_and_nothing_on_stdout() {
    assert_eq!(
        refused(&["describe", "../testdata/utf16.log"]),
        (
            Some(1),
            "liepa-log: describe: the file is UTF-16. liepa-log reads UTF-8. Convert the file \
             to UTF-8 first\n"
                .to_owned()
        )
    );
    assert_eq!(
        refused(&["describe", "../testdata/no-such.log"]),
        (
            Some(1),
            "liepa-log: describe: ../testdata/no-such.log does not exist. Check the path. A \
             relative path starts at the folder liepa-log runs in\n"
                .to_owned()
        )
    );
    assert_eq!(
        refused(&["describe", "../testdata"]),
        (
            Some(1),
            "liepa-log: describe: ../testdata is a folder, not a file. Pass the path of a file \
             in it\n"
                .to_owned()
        )
    );
    // The same with `--json`: an error is never JSON on stdout.
    let (code, stderr) = refused(&["describe", "../testdata/utf16.log", "--json"]);
    assert_eq!(code, Some(1));
    assert!(stderr.starts_with("liepa-log: describe: "), "{stderr}");
}

#[test]
fn wrong_arguments_are_refused_by_clap_with_exit_code_2() {
    let (code, stderr) = refused(&["describe"]);
    assert_eq!(code, Some(2));
    assert!(stderr.contains("<FILE>"), "{stderr}");

    // A year that is not a number.
    let (code, stderr) = refused(&["describe", "../testdata/syslog.log", "--year", "last"]);
    assert_eq!(code, Some(2));
    assert!(stderr.contains("--year"), "{stderr}");

    let (code, _) = refused(&["describe", "../testdata/datetime.log", "--colour"]);
    assert_eq!(code, Some(2));
}

// ------------------------------------------------------------------------ the help

#[test]
fn the_help_names_every_option_on_one_line() {
    let stdout = described(&["describe", "--help"]);
    for option in [
        "<FILE>",
        "--time-format <FORMAT>",
        "--year <YEAR>",
        "--json",
    ] {
        let lines = stdout
            .lines()
            .filter(|line| line.trim_start().starts_with(option))
            .count();
        assert_eq!(lines, 1, "{option} in {stdout}");
    }

    // The help of the time format names the five families and shows a column.
    let line = stdout
        .lines()
        .find(|line| line.contains("--time-format"))
        .expect("the help names --time-format");
    for word in [
        "iso8601",
        "datetime",
        "syslog",
        "access",
        "epoch",
        "datetime@8",
    ] {
        assert!(line.contains(word), "{word} in {line}");
    }
}
