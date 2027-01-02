//! What the test files of `core` share: the files of `testdata/` and their facts.
//!
//! A test file takes it in with `mod common;`. Not every test file uses every function.

#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;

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
