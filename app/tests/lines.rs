//! Tests of `liepa-log lines`. Each one runs the built binary from the folder of the `app`
//! crate, so the sample files are at `../testdata/`.

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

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

/// The stdout of an answer that succeeds and leaves nothing out: exit code 0 and nothing on
/// stderr.
fn printed(args: &[&str]) -> String {
    let output = run(args);
    assert_eq!(text(&output.stderr), "", "stderr of {args:?}");
    assert_eq!(output.status.code(), Some(0), "exit code of {args:?}");
    text(&output.stdout).to_owned()
}

/// An answer that fails: the exit code and stderr. Nothing is on stdout.
fn refused(args: &[&str]) -> (Option<i32>, String) {
    let output = run(args);
    assert_eq!(text(&output.stdout), "", "stdout of {args:?}");
    (output.status.code(), text(&output.stderr).to_owned())
}

/// The lines `first` to `last` of a sample file as the command prints them: the number, two
/// spaces and the text. The file has Unix line ends and is valid UTF-8.
fn numbered(name: &str, first: usize, last: usize) -> String {
    let data = fs::read_to_string(format!("../testdata/{name}")).expect("the sample file");
    data.lines()
        .zip(1..)
        .filter(|&(_, number)| number >= first && number <= last)
        .map(|(line, number)| format!("{number}  {line}\n"))
        .collect()
}

/// The path of a file that a test makes. Every test names its own files.
fn made(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lines");
    fs::create_dir_all(&folder).expect("the folder is made");
    folder.join(name)
}

fn path_text(path: &Path) -> &str {
    path.to_str().expect("the folder of the tests is UTF-8")
}

// --------------------------------------------------------------------- by number

#[test]
fn no_option_prints_the_first_lines_as_number_and_text() {
    let output = run(&["lines", "../testdata/datetime.log"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stderr), "");
    let stdout = text(&output.stdout);
    // The file has 50 lines, which is what one answer holds.
    assert_eq!(stdout, numbered("datetime.log", 1, 50));
    assert!(
        stdout.starts_with("1  2026-03-14 09:15:01,207 [main] INFO  Starting invoice-import\u{20}"),
        "{stdout}"
    );
    assert!(
        stdout.ends_with("\n50  2026-03-14 09:18:25,649 [main] INFO  Exit code 0\n"),
        "{stdout}"
    );
    // The line ends are `\n` on both systems.
    assert!(!output.stdout.contains(&b'\r'));

    // A longer file: the first 50 of 52 lines. The text has no `next_line`, and nothing was
    // cut by the byte limit, so stderr says nothing.
    let stdout = printed(&["lines", "../testdata/access.log"]);
    assert_eq!(stdout, numbered("access.log", 1, 50));
}

#[test]
fn lines_are_printed_by_number_and_from_the_end() {
    let file = "../testdata/datetime.log";
    assert_eq!(
        printed(&["lines", file, "--start", "48", "--count", "2"]),
        numbered("datetime.log", 48, 49)
    );
    assert_eq!(
        printed(&["lines", file, "--last", "3"]),
        numbered("datetime.log", 48, 50)
    );
    // A start alone runs to the end of the file, when that is within 50 lines.
    assert_eq!(
        printed(&["lines", file, "--start", "48"]),
        numbered("datetime.log", 48, 50)
    );
    assert_eq!(
        printed(&["lines", file, "--count", "1"]),
        numbered("datetime.log", 1, 1)
    );
    assert_eq!(numbered("datetime.log", 48, 50).lines().count(), 3);

    // The time format and the year choose the index and change no line.
    assert_eq!(
        printed(&[
            "lines",
            file,
            "--last",
            "3",
            "--time-format",
            "datetime@start",
            "--year",
            "2026"
        ]),
        numbered("datetime.log", 48, 50)
    );
}

#[test]
fn a_start_after_the_end_prints_nothing_and_says_how_long_the_file_is() {
    for count in [&[][..], &["--count", "5"][..]] {
        let mut args = vec!["lines", "../testdata/datetime.log", "--start", "99"];
        args.extend(count);
        let output = run(&args);
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(text(&output.stdout), "");
        assert_eq!(
            text(&output.stderr),
            "liepa-log: lines: the file has 50 lines\n"
        );
    }

    // Line 51 is the first that is not there, and line 50 is.
    let output = run(&["lines", "../testdata/datetime.log", "--start", "51"]);
    assert_eq!(
        text(&output.stderr),
        "liepa-log: lines: the file has 50 lines\n"
    );
    assert_eq!(
        printed(&["lines", "../testdata/datetime.log", "--start", "50"]),
        numbered("datetime.log", 50, 50)
    );

    // A file of one line, and an empty file.
    let one = made("one-line.log");
    fs::write(&one, "2026-03-14 09:15:02 INFO alone\n").unwrap();
    let output = run(&["lines", path_text(&one), "--start", "2"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stdout), "");
    assert_eq!(
        text(&output.stderr),
        "liepa-log: lines: the file has 1 line\n"
    );
    let empty = made("empty.log");
    fs::write(&empty, "").unwrap();
    for args in [&[][..], &["--last", "3"][..]] {
        let mut all = vec!["lines", path_text(&empty)];
        all.extend(args);
        let output = run(&all);
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(text(&output.stdout), "");
        assert_eq!(
            text(&output.stderr),
            "liepa-log: lines: the file has 0 lines\n"
        );
    }
}

// ----------------------------------------------------------------- the byte limit

/// The line to start at that the stderr line of a truncated answer names, after a check of
/// the whole line.
fn next_start(stderr: &str, returned: usize, total: usize, max_bytes: u64) -> usize {
    let start = format!(
        "liepa-log: lines: {returned} of {total} lines fit in {max_bytes} bytes. Go on with \
         --start "
    );
    let next = stderr
        .strip_prefix(start.as_str())
        .and_then(|rest| rest.strip_suffix('\n'))
        .unwrap_or_else(|| panic!("{stderr:?} does not start with {start:?}"));
    next.parse().expect("the next start is a number")
}

#[test]
fn a_truncated_answer_names_the_next_start_and_the_pages_give_every_line_once() {
    let file = "../testdata/datetime.log";
    let mut all = String::new();
    let mut pages = 0;
    let mut start = 1;
    loop {
        let start_text = start.to_string();
        // The first page is asked for without a start.
        let mut args = vec!["lines", file, "--max-bytes", "300"];
        if pages > 0 {
            args.extend(["--start", start_text.as_str()]);
        }
        let output = run(&args);
        assert_eq!(output.status.code(), Some(0));
        let stdout = text(&output.stdout);
        let stderr = text(&output.stderr);
        pages += 1;

        // Every page has whole lines, starts where it was asked to, and holds its limit.
        let returned = stdout.lines().count();
        assert!(returned >= 1 && stdout.ends_with('\n'), "{stdout:?}");
        assert!(stdout.starts_with(&format!("{start}  ")), "{stdout:?}");
        let texts: usize = stdout
            .lines()
            .map(|line| line.split_once("  ").expect("number and text").1.len())
            .sum();
        assert!(texts <= 300, "from line {start}: {texts} bytes");
        all.push_str(stdout);

        if stderr.is_empty() {
            break;
        }
        // The lines that were asked for and exist: from the start to line 50.
        let next = next_start(stderr, returned, 50 - start + 1, 300);
        assert_eq!(next, start + returned);
        start = next;
        assert!(pages < 50, "the pages do not end");
    }
    assert_eq!(all, numbered("datetime.log", 1, 50));
    assert!(pages > 10, "{pages} pages");

    // The same from the end: the first of the last lines, and where to go on.
    let output = run(&["lines", file, "--last", "10", "--max-bytes", "150"]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = text(&output.stdout);
    let returned = stdout.lines().count();
    assert_eq!(stdout, numbered("datetime.log", 41, 40 + returned));
    assert_eq!(
        next_start(text(&output.stderr), returned, 10, 150),
        41 + returned
    );

    // The default limit is named when none was given.
    let long = made("over-the-default-limit.log");
    let line = format!("2026-03-14 09:15:02 INFO {}\n", "x".repeat(975));
    fs::write(&long, line.repeat(20)).unwrap();
    let output = run(&["lines", path_text(&long)]);
    assert_eq!(text(&output.stdout).lines().count(), 8);
    assert_eq!(
        text(&output.stderr),
        "liepa-log: lines: 8 of 20 lines fit in 8192 bytes. Go on with --start 9\n"
    );
}

// ------------------------------------------------------------------------ the JSON

#[test]
fn the_json_of_the_last_three_lines() {
    let output = run(&["lines", "../testdata/datetime.log", "--json", "--last", "3"]);
    assert_eq!(output.status.code(), Some(0));
    // Nothing else goes to stdout, and nothing to stderr.
    assert_eq!(text(&output.stderr), "");
    let stdout = text(&output.stdout);
    // The result of the core, pretty-printed, in the order of its fields, and one line end.
    assert!(
        stdout.starts_with(
            "{\n  \"file\": \"../testdata/datetime.log\",\n  \"lines_in_file\": 50,\n  \
             \"total\": 3,\n  \"returned\": 3,\n  \"truncated\": false,\n  \"lines\": [\n"
        ),
        "{stdout}"
    );
    assert!(stdout.ends_with("\n  ]\n}\n"), "{stdout:?}");
    assert!(!stdout.contains('\r'));

    let json: Value = serde_json::from_str(stdout).expect("the output is JSON");
    assert_eq!(json["total"], 3);
    assert_eq!(json["returned"], 3);
    assert_eq!(json["lines_in_file"], 50);
    assert_eq!(json["truncated"], false);
    // The answer ends with the last line of the file.
    assert!(json.get("next_line").is_none());
    let lines = json["lines"].as_array().expect("the lines");
    let numbers: Vec<u64> = lines
        .iter()
        .map(|line| line["line"].as_u64().expect("a line number"))
        .collect();
    assert_eq!(numbers, [48, 49, 50]);
    assert_eq!(
        lines[2]["text"],
        "2026-03-14 09:18:25,649 [main] INFO  Exit code 0"
    );
    assert!(lines.iter().all(|line| line.get("cut_bytes").is_none()));
}

#[test]
fn the_json_says_itself_what_it_left_out() {
    // A truncated answer: the JSON has the three numbers and the next line, and stderr
    // has nothing.
    let stdout = printed(&[
        "lines",
        "../testdata/datetime.log",
        "--json",
        "--max-bytes",
        "300",
    ]);
    let json: Value = serde_json::from_str(&stdout).expect("the output is JSON");
    let returned = json["returned"].as_u64().expect("a number");
    assert!((1..50).contains(&returned));
    assert_eq!(json["total"], 50);
    assert_eq!(json["truncated"], true);
    assert_eq!(json["next_line"], returned + 1);
    assert_eq!(
        json["lines"].as_array().map(Vec::len),
        Some(returned as usize)
    );

    // A start after the end: an answer with no lines, and the size of the file.
    let stdout = printed(&[
        "lines",
        "../testdata/datetime.log",
        "--json",
        "--start",
        "99",
    ]);
    let json: Value = serde_json::from_str(&stdout).expect("the output is JSON");
    assert_eq!(json["lines_in_file"], 50);
    assert_eq!(json["total"], 0);
    assert_eq!(json["lines"], Value::Array(Vec::new()));
}

// ---------------------------------------------------------------- the hard files

#[test]
fn invalid_utf8_log_is_printed_as_valid_utf8() {
    let output = run(&["lines", "../testdata/invalid-utf8.log"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stderr), "");
    // The file itself is not UTF-8, and the output is.
    assert!(fs::read_to_string("../testdata/invalid-utf8.log").is_err());
    let stdout = String::from_utf8(output.stdout).expect("the output is valid UTF-8");
    assert_eq!(stdout.lines().count(), 8);
    // One replacement in each of the two invalid lines.
    let replaced: Vec<usize> = stdout
        .lines()
        .map(|line| line.matches('\u{FFFD}').count())
        .collect();
    assert_eq!(replaced, [0, 0, 1, 0, 0, 1, 0, 0]);

    let stdout = printed(&["lines", "../testdata/invalid-utf8.log", "--json"]);
    let json: Value = serde_json::from_str(&stdout).expect("the output is JSON");
    let line_6 = json["lines"][5]["text"].as_str().expect("a text");
    assert!(line_6.ends_with('\u{FFFD}'), "{line_6}");
}

#[test]
fn crlf_log_is_printed_without_carriage_returns() {
    let data = fs::read("../testdata/crlf.log").unwrap();
    assert_eq!(data.iter().filter(|&&byte| byte == b'\r').count(), 20);

    let output = run(&["lines", "../testdata/crlf.log"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(!output.stdout.contains(&b'\r'));
    let stdout = text(&output.stdout);
    assert_eq!(stdout.lines().count(), 20);
    // The lines of the file with `\n` for every `\r\n`.
    let unix = text(&data).replace("\r\n", "\n");
    let expected: String = unix
        .lines()
        .zip(1..)
        .map(|(line, number): (&str, usize)| format!("{number}  {line}\n"))
        .collect();
    assert_eq!(stdout, expected);

    let output = run(&["lines", "../testdata/crlf.log", "--json"]);
    assert!(!output.stdout.contains(&b'\r'));
    assert!(!text(&output.stdout).contains("\\r"));
}

#[test]
fn a_long_line_ends_with_the_bytes_that_were_cut() {
    // Line 2 has 8 + 2,100 bytes, and 2,000 characters of it are printed.
    let file = made("long-line.log");
    let data = format!("one\npayload={}\nthree\n", "x".repeat(2_100));
    fs::write(&file, data).unwrap();

    let stdout = printed(&["lines", path_text(&file)]);
    let expected = format!(
        "1  one\n2  payload={} [+108 bytes]\n3  three\n",
        "x".repeat(1_992)
    );
    assert_eq!(stdout, expected);

    let stdout = printed(&["lines", path_text(&file), "--json"]);
    let json: Value = serde_json::from_str(&stdout).expect("the output is JSON");
    assert_eq!(json["lines"][1]["cut_bytes"], 108);
    assert_eq!(json["lines"][1]["text"].as_str().map(str::len), Some(2_000));
    // A line that was not cut has no such field.
    assert!(json["lines"][0].get("cut_bytes").is_none());
    assert!(json["lines"][2].get("cut_bytes").is_none());
}

// ---------------------------------------------------------------------- the errors

#[test]
fn last_with_start_or_count_is_refused_by_clap_with_exit_code_2() {
    let file = "../testdata/datetime.log";
    let (code, stderr) = refused(&["lines", file, "--last", "3", "--start", "1"]);
    assert_eq!(code, Some(2));
    assert!(
        stderr.contains("--last") && stderr.contains("--start"),
        "{stderr}"
    );

    let (code, stderr) = refused(&["lines", file, "--last", "3", "--count", "2"]);
    assert_eq!(code, Some(2));
    assert!(
        stderr.contains("--last") && stderr.contains("--count"),
        "{stderr}"
    );

    // What is not a number is clap's too, and a missing file argument.
    for args in [
        &["lines", file, "--start", "first"][..],
        &["lines", file, "--count", "-5"][..],
        &["lines", file, "--max-bytes", "8KB"][..],
        &["lines", "--last", "3"][..],
    ] {
        let (code, stderr) = refused(args);
        assert_eq!(code, Some(2), "{args:?}: {stderr}");
    }
}

#[test]
fn a_number_out_of_range_has_the_message_of_the_core_and_exit_code_1() {
    let file = "../testdata/datetime.log";
    let message = |args: &[&str]| {
        let mut all = vec!["lines", file];
        all.extend(args);
        let (code, stderr) = refused(&all);
        assert_eq!(code, Some(1), "{args:?}");
        stderr
    };

    assert_eq!(
        message(&["--start", "0"]),
        "liepa-log: lines: start is 0. Lines are numbered from 1: pass 1 for the first line\n"
    );
    assert_eq!(
        message(&["--count", "1001"]),
        "liepa-log: lines: count is 1001. Pass a number from 1 to 1000\n"
    );
    assert_eq!(
        message(&["--count", "0"]),
        "liepa-log: lines: count is 0. Pass a number from 1 to 1000\n"
    );
    assert_eq!(
        message(&["--last", "1001"]),
        "liepa-log: lines: last is 1001. Pass a number from 1 to 1000\n"
    );
    assert_eq!(
        message(&["--max-bytes", "262145"]),
        "liepa-log: lines: max_bytes is 262145. Pass a number from 1 to 262144\n"
    );
    // The same with `--json`: an error is never JSON on stdout.
    assert_eq!(
        message(&["--start", "0", "--json"]),
        "liepa-log: lines: start is 0. Lines are numbered from 1: pass 1 for the first line\n"
    );
}

#[test]
fn a_file_that_cannot_be_read_has_its_message_and_nothing_on_stdout() {
    assert_eq!(
        refused(&["lines", "../testdata/no-such.log", "--last", "3"]),
        (
            Some(1),
            "liepa-log: lines: ../testdata/no-such.log does not exist. Check the path. A \
             relative path starts at the folder liepa-log runs in\n"
                .to_owned()
        )
    );
    assert_eq!(
        refused(&["lines", "../testdata/utf16.log"]),
        (
            Some(1),
            "liepa-log: lines: the file is UTF-16. liepa-log reads UTF-8. Convert the file to \
             UTF-8 first\n"
                .to_owned()
        )
    );
    assert_eq!(
        refused(&[
            "lines",
            "../testdata/datetime.log",
            "--time-format",
            "nonsense"
        ]),
        (
            Some(1),
            "liepa-log: lines: the time format \"nonsense\" names no family that liepa-log \
             reads. The families are iso8601, datetime, syslog, access and epoch\n"
                .to_owned()
        )
    );
}

// ------------------------------------------------------------------------ the help

#[test]
fn the_help_names_every_option_on_one_line() {
    let stdout = printed(&["lines", "--help"]);
    for option in [
        "<FILE>",
        "--start <N>",
        "--count <N>",
        "--last <N>",
        "--max-bytes <N>",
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
    // No line of the help goes on in the next.
    let options: Vec<&str> = stdout
        .lines()
        .skip_while(|line| *line != "Options:")
        .skip(1)
        .collect();
    assert!(
        options
            .iter()
            .all(|line| line.trim_start().starts_with('-')),
        "{stdout}"
    );
    let line = options
        .iter()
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

// ----------------------------------------------------------------- a closed pipe

/// Waits for a process that should end on its own. One that does not is stopped, and the
/// test fails.
fn wait_for(child: &mut std::process::Child, limit: Duration) -> ExitStatus {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().expect("the process can be asked") {
            return status;
        }
        if started.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the process did not end in {limit:?}");
        }
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_closed_pipe_ends_the_command_without_a_message() {
    let log = made("closed-pipe.log");
    let generated = run(&["gen", "--size", "4MB", "--force", path_text(&log)]);
    assert_eq!(
        generated.status.code(),
        Some(0),
        "{}",
        text(&generated.stderr)
    );
    let args = [
        "lines",
        path_text(&log),
        "--count",
        "1000",
        "--max-bytes",
        "262144",
    ];

    // The whole answer is more than a pipe holds, which is 64 KB on Linux and less on
    // Windows, and the 8 KB that this test reads. So the process is still writing when the
    // pipe is closed.
    let whole = run(&args);
    assert_eq!(whole.status.code(), Some(0));
    assert_eq!(text(&whole.stderr), "");
    assert_eq!(text(&whole.stdout).lines().count(), 1_000);
    assert!(whole.stdout.len() > 80_000, "{} bytes", whole.stdout.len());

    let mut child = Command::new(env!("CARGO_BIN_EXE_liepa-log"))
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the binary starts");

    // Read one line, and close the pipe.
    let mut stdout = BufReader::new(child.stdout.take().expect("the pipe of stdout"));
    let mut first = String::new();
    stdout.read_line(&mut first).expect("one line is read");
    assert!(first.starts_with("1  "), "{first:?}");
    assert_eq!(
        first,
        text(&whole.stdout).lines().next().unwrap().to_owned() + "\n"
    );
    drop(stdout);

    let status = wait_for(&mut child, Duration::from_secs(30));
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .expect("the pipe of stderr")
        .read_to_string(&mut stderr)
        .expect("stderr is read");
    assert!(!stderr.contains("panicked"), "{stderr}");
    assert_eq!(stderr, "");
    assert_eq!(status.code(), Some(0));

    fs::remove_file(&log).expect("the log is removed");
    fs::remove_file(format!("{}.facts.json", path_text(&log))).expect("the facts are removed");
}
