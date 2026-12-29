//! Tests of `liepa-log gen`. Each one runs the built binary and writes into a
//! folder of its own under the temporary folder, which it removes.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_liepa-log"))
        .args(args)
        .output()
        .expect("the binary starts")
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("the output is UTF-8")
}

/// A folder for one test. It is removed when the test ends, also when the
/// test fails.
struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let name = format!("liepa-log-test-{}-{test}", std::process::id());
        let path = std::env::temp_dir().join(name);
        // A run that was stopped may have left the folder behind.
        let _ = fs::remove_dir_all(&path);
        Self(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn path_text(path: &Path) -> &str {
    path.to_str().expect("the temporary folder is UTF-8")
}

fn facts_path(log: &Path) -> PathBuf {
    PathBuf::from(format!("{}.facts.json", path_text(log)))
}

#[test]
fn it_writes_the_log_and_the_facts() {
    let folder = Folder::new("writes");
    // The parent folders do not exist yet.
    let log = folder.file("a/b/out.log");

    let output = run(&["gen", "--size", "256KB", "--seed", "7", path_text(&log)]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));

    let facts_text = fs::read_to_string(facts_path(&log)).expect("the facts file exists");
    assert_eq!(facts_text, text(&output.stdout));
    let facts: serde_json::Value = serde_json::from_str(&facts_text).expect("the facts are JSON");
    assert_eq!(facts["seed"], 7);
    assert_eq!(facts["size_requested"], 256 * 1024);
    let bytes = fs::read(&log).expect("the log exists");
    assert_eq!(facts["bytes"], bytes.len());
    assert!(bytes.len() >= 256 * 1024);
    assert_eq!(facts["token"]["count"], 17);
    assert_eq!(facts["gaps"].as_array().map(Vec::len), Some(5));
    assert_eq!(facts["repeats"].as_array().map(Vec::len), Some(3));

    // The keys are in the order of the prompt.
    let keys = [
        "seed",
        "size_requested",
        "bytes",
        "lines",
        "records",
        "first_time",
        "last_time",
        "levels",
        "stack_traces",
        "longest_line_bytes",
        "gaps",
        "repeats",
        "token",
    ];
    let places: Vec<usize> = keys
        .iter()
        .map(|key| {
            facts_text
                .find(&format!("\n  \"{key}\":"))
                .unwrap_or_else(|| panic!("the key {key}"))
        })
        .collect();
    assert!(places.is_sorted(), "the order of the keys: {places:?}");
    assert_eq!(
        facts.as_object().map(serde_json::Map::len),
        Some(keys.len())
    );

    // One line to stderr: the bytes, the seconds and the MB per second.
    let report = text(&output.stderr);
    assert_eq!(report.lines().count(), 1, "{report}");
    assert!(
        report.contains(&format!("{} bytes", bytes.len())),
        "{report}"
    );
    assert!(
        report.contains(" s, ") && report.contains("MB/s"),
        "{report}"
    );
}

#[test]
fn the_default_seed_is_1() {
    let folder = Folder::new("seed");
    let log = folder.file("out.log");
    let output = run(&["gen", "--size", "4KB", path_text(&log)]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let facts: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("the facts are JSON");
    assert_eq!(facts["seed"], 1);
}

#[test]
fn an_existing_file_is_refused_without_force() {
    let folder = Folder::new("force");
    let log = folder.file("out.log");
    let first = run(&["gen", "--size", "256KB", "--seed", "7", path_text(&log)]);
    assert_eq!(first.status.code(), Some(0), "{}", text(&first.stderr));
    let bytes = fs::read(&log).expect("the log exists");
    let facts = fs::read(facts_path(&log)).expect("the facts file exists");

    // Another seed, so a run that wrote would change the bytes.
    let refused = run(&["gen", "--size", "256KB", "--seed", "8", path_text(&log)]);
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(text(&refused.stdout), "");
    assert!(text(&refused.stderr).contains("--force"));
    assert!(fs::read(&log).expect("the log exists") == bytes);
    assert!(fs::read(facts_path(&log)).expect("the facts file exists") == facts);

    let forced = run(&[
        "gen",
        "--size",
        "256KB",
        "--seed",
        "8",
        "--force",
        path_text(&log),
    ]);
    assert_eq!(forced.status.code(), Some(0), "{}", text(&forced.stderr));
    assert!(fs::read(&log).expect("the log exists") != bytes);
    assert_eq!(
        fs::read(facts_path(&log)).expect("the facts file exists"),
        forced.stdout
    );
}

#[test]
fn a_file_that_is_not_a_generated_log_is_left_as_it_was() {
    let folder = Folder::new("real");
    let log = folder.file("real.log");
    fs::create_dir_all(&folder.0).expect("the folder is made");
    fs::write(&log, "a real log\n").expect("the file is written");

    let refused = run(&["gen", "--size", "4KB", path_text(&log)]);
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(fs::read(&log).expect("the log exists"), b"a real log\n");
    assert!(!facts_path(&log).exists());
}

#[test]
fn a_size_that_is_not_one_is_refused_with_the_accepted_form() {
    let folder = Folder::new("size");
    let log = folder.file("out.log");
    for size in ["0", "-5", "1.5MB", "MB"] {
        let output = run(&["gen", "--size", size, path_text(&log)]);
        assert_eq!(output.status.code(), Some(2), "the size '{size}'");
        let message = text(&output.stderr);
        assert!(message.contains(&format!("'{size}'")), "{message}");
        assert!(message.contains("64KB"), "{message}");
        assert!(!log.exists(), "the size '{size}' wrote a file");
    }
}

#[test]
fn the_help_does_not_name_the_command_and_the_command_has_a_help() {
    let help = run(&["--help"]);
    assert_eq!(help.status.code(), Some(0));
    let named = text(&help.stdout)
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| word == "gen");
    assert!(!named, "the help names 'gen'");

    let own = run(&["gen", "--help"]);
    assert_eq!(own.status.code(), Some(0));
    for word in ["--size", "--seed", "--force", "<FILE>"] {
        assert!(text(&own.stdout).contains(word), "the help of gen: {word}");
    }
}
