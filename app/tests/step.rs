//! A check of step 2 through the commands: the generator writes a log with planted facts,
//! and `describe` reads it back. Each test runs the built binary.

use std::fs;
use std::path::{Path, PathBuf};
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

/// The path of a file that a test makes. Every test names its own files.
fn made(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("step");
    fs::create_dir_all(&folder).expect("the folder is made");
    folder.join(name)
}

fn path_text(path: &Path) -> &str {
    path.to_str().expect("the folder of the tests is UTF-8")
}

#[test]
fn describe_reports_the_facts_that_gen_planted() {
    let log = made("gen-2mb.log");
    let facts_file = made("gen-2mb.log.facts.json");

    let generated = run(&[
        "gen",
        "--size",
        "2MB",
        "--seed",
        "41",
        "--force",
        path_text(&log),
    ]);
    assert_eq!(
        generated.status.code(),
        Some(0),
        "{}",
        text(&generated.stderr)
    );
    // The facts file that `gen` wrote, not what it printed.
    let facts: Value = serde_json::from_str(&fs::read_to_string(&facts_file).expect("the facts"))
        .expect("the facts are JSON");
    assert_eq!(facts["seed"], 41);
    assert_eq!(facts["size_requested"], 2 * 1024 * 1024);

    let described = run(&["describe", path_text(&log), "--json"]);
    assert_eq!(text(&described.stderr), "");
    assert_eq!(described.status.code(), Some(0));
    let json: Value = serde_json::from_slice(&described.stdout).expect("the output is JSON");

    assert_eq!(json["file"], path_text(&log));
    assert_eq!(json["bytes"], facts["bytes"]);
    assert_eq!(json["bytes"], fs::metadata(&log).expect("the log").len());
    assert_eq!(json["lines"], facts["lines"]);
    assert_eq!(json["records"], facts["records"]);
    assert_eq!(json["longest_line_bytes"], facts["longest_line_bytes"]);
    assert_eq!(json["first_record"]["text"], facts["first_time"]);
    assert_eq!(json["last_record"]["text"], facts["last_time"]);

    // A generated log has stack traces, so it has fewer records than lines, and its last
    // record is not on its last line alone.
    let number = |value: &Value| value.as_u64().expect("a number");
    assert!(number(&facts["stack_traces"]) > 0);
    assert!(number(&json["records"]) < number(&json["lines"]));
    assert_eq!(json["first_record"]["line"], 1);
    assert!(number(&json["last_record"]["line"]) <= number(&json["lines"]));

    // The times as they are written back: the date, `T`, and the time of the file. The
    // fraction has the fewest digits that lose nothing, so milliseconds that are zero go.
    let iso = |written: &Value| {
        let time = written.as_str().expect("a time").replacen(' ', "T", 1);
        match time.strip_suffix(".000") {
            Some(whole_seconds) => whole_seconds.to_owned(),
            None => time,
        }
    };
    assert_eq!(facts["first_time"], "2026-03-14 00:00:00.000");
    assert_eq!(json["first_record"]["time"], "2026-03-14T00:00:00");
    assert_eq!(json["first_record"]["time"], iso(&facts["first_time"]));
    assert_eq!(json["last_record"]["time"], iso(&facts["last_time"]));
    assert_eq!(json["format"]["time_format"], "datetime@start");
    assert_eq!(json["format"]["zone"], "none");
    assert_eq!(json["format"]["source"], "detected");

    // What a generated log does not have.
    assert_eq!(json["line_ends"], "lf");
    assert_eq!(json["out_of_order"], 0);
    assert_eq!(json["lines_before_first_record"], 0);
    assert_eq!(json["notes"], Value::Array(Vec::new()));

    // The last lines through the other command: the file ends where the facts say.
    let lines = run(&["lines", path_text(&log), "--last", "1", "--json"]);
    assert_eq!(text(&lines.stderr), "");
    assert_eq!(lines.status.code(), Some(0));
    let last: Value = serde_json::from_slice(&lines.stdout).expect("the output is JSON");
    assert_eq!(last["lines_in_file"], facts["lines"]);
    assert_eq!(last["lines"][0]["line"], facts["lines"]);

    fs::remove_file(&log).expect("the log is removed");
    fs::remove_file(&facts_file).expect("the facts are removed");
}
