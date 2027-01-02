//! `read_lines`: lines of a file by number and from the end, against a naive split of the
//! bytes.

mod common;

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{Facts, testdata};
use liepa_log_core::{
    CHECKPOINT_LINES, DEFAULT_LINES, DEFAULT_MAX_BYTES, Error, IndexOptions, LINE_BUFFER_BYTES,
    LINE_CHARS, LinesOptions, LinesResult, MAX_LINES, MAX_MAX_BYTES, Store, TextLine, read_lines,
};
use liepa_log_testgen::{Options, write_log};

// ------------------------------------------------------------------ the helpers

/// Lines by number.
fn from(start: u64, count: u64) -> LinesOptions {
    LinesOptions {
        start: Some(start),
        count: Some(count),
        ..LinesOptions::default()
    }
}

/// Lines from the end.
fn last(count: u64) -> LinesOptions {
    LinesOptions {
        last: Some(count),
        ..LinesOptions::default()
    }
}

/// The same lines with a byte limit.
fn within(options: LinesOptions, max_bytes: u64) -> LinesOptions {
    LinesOptions {
        max_bytes: Some(max_bytes),
        ..options
    }
}

/// An answer, from a new store.
fn read(path: &Path, options: &LinesOptions) -> LinesResult {
    read_lines(&Store::new(), path, options)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Writes a file that a test made and returns its path. Every test names its own files.
fn written(name: &str, data: &[u8]) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("read_lines");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    fs::write(&path, data).unwrap();
    path
}

fn append(path: &Path, data: &[u8]) {
    let mut file = OpenOptions::new().append(true).open(path).unwrap();
    file.write_all(data).unwrap();
}

/// The naive reader: every line of `data`, split at `\n`. A `\r` before the `\n` is not
/// part of the line. It knows no byte order mark.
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

/// The lines `first` to `first + count - 1` of `data` as an answer holds them, for lines
/// that are short enough not to be cut. Lines that do not exist are left out.
fn naive_texts(data: &[u8], first: u64, count: u64) -> Vec<TextLine> {
    naive_lines(data)
        .into_iter()
        .zip(1..)
        .filter(|&(_, number)| number >= first && number - first < count)
        .map(|(bytes, number)| TextLine {
            line: number,
            text: String::from_utf8_lossy(bytes).into_owned(),
            cut_bytes: None,
        })
        .collect()
}

/// Checks a whole answer that no limit cut: the lines `first` to `first + total - 1` of
/// `data`, and every number around them.
fn assert_lines(answer: &LinesResult, data: &[u8], first: u64, total: u64) {
    let lines_in_file = naive_lines(data).len() as u64;
    assert_eq!(answer.lines, naive_texts(data, first, total));
    assert_eq!(answer.lines.len() as u64, total);
    assert_eq!(answer.lines_in_file, lines_in_file);
    assert_eq!(answer.total, total);
    assert_eq!(answer.returned, total);
    assert!(!answer.truncated);
    let next = first + total;
    assert_eq!(
        answer.next_line,
        (total > 0 && next <= lines_in_file).then_some(next)
    );
}

/// A generated log.
fn generated(size: u64, seed: u64) -> Vec<u8> {
    let mut data = Vec::new();
    write_log(&Options { size, seed }, &mut data).unwrap();
    data
}

// --------------------------------------------------------------------- by number

#[test]
fn lines_are_read_by_number() {
    let path = testdata("access.log");
    let data = fs::read(&path).unwrap();
    assert_eq!(naive_lines(&data).len(), 52);
    let store = Store::new();
    let ask = |options: &LinesOptions| read_lines(&store, &path, options).unwrap();

    // No option: from line 1, as many lines as the default.
    assert_eq!(DEFAULT_LINES, 50);
    let answer = ask(&LinesOptions::default());
    assert_lines(&answer, &data, 1, 50);
    assert_eq!(answer.next_line, Some(51));
    assert_eq!(answer.file, path.display().to_string());

    // The first lines, lines in the middle, and the last line.
    assert_lines(&ask(&from(1, 1)), &data, 1, 1);
    assert_lines(&ask(&from(1, 3)), &data, 1, 3);
    assert_lines(&ask(&from(20, 5)), &data, 20, 5);
    let answer = ask(&from(52, 1));
    assert_lines(&answer, &data, 52, 1);
    assert_eq!(answer.next_line, None);

    // A start alone, and a count alone.
    let start_alone = LinesOptions {
        start: Some(10),
        ..LinesOptions::default()
    };
    assert_lines(&ask(&start_alone), &data, 10, 43);
    let count_alone = LinesOptions {
        count: Some(4),
        ..LinesOptions::default()
    };
    assert_lines(&ask(&count_alone), &data, 1, 4);

    // A range that runs over the end: the lines that exist.
    let answer = ask(&from(48, 50));
    assert_lines(&answer, &data, 48, 5);
    assert_eq!((answer.total, answer.next_line), (5, None));
    assert_lines(&ask(&from(52, 1_000)), &data, 52, 1);

    // A start after the end is no error. The answer says where the end is.
    for start in [53, 54, 1_000_000, u64::MAX] {
        let answer = ask(&from(start, 10));
        assert_lines(&answer, &data, start, 0);
        assert_eq!(answer.lines_in_file, 52);
        assert_eq!((answer.total, answer.returned), (0, 0));
        assert!(answer.lines.is_empty() && !answer.truncated);
        assert_eq!(answer.next_line, None);
    }
}

#[test]
fn lines_are_read_from_the_end() {
    let path = testdata("datetime.log");
    let data = fs::read(&path).unwrap();
    let store = Store::new();
    let ask = |options: &LinesOptions| read_lines(&store, &path, options).unwrap();

    // Fewer than the file has.
    let answer = ask(&last(3));
    assert_lines(&answer, &data, 48, 3);
    assert_eq!(answer.next_line, None);
    assert_eq!(
        answer.lines[2].text,
        String::from_utf8_lossy(naive_lines(&data)[49])
    );
    assert_lines(&ask(&last(1)), &data, 50, 1);
    assert_lines(&ask(&last(49)), &data, 2, 49);

    // Exactly as many, and more.
    assert_lines(&ask(&last(50)), &data, 1, 50);
    assert_lines(&ask(&last(51)), &data, 1, 50);
    let answer = ask(&last(1_000));
    assert_lines(&answer, &data, 1, 50);
    assert_eq!((answer.total, answer.returned), (50, 50));
}

// ---------------------------------------------------------------- the checkpoints

#[test]
fn lines_around_a_checkpoint_of_a_generated_log_are_read_right() {
    let data = generated(4 * 1024 * 1024, 17);
    let path = written("checkpoint-4mb.log", &data);
    let naive = naive_lines(&data);
    let lines = naive.len() as u64;
    assert!(lines > 2 * CHECKPOINT_LINES + 10);
    let store = Store::new();
    let ask = |options: &LinesOptions| read_lines(&store, &path, options).unwrap();
    let text = |number: u64| String::from_utf8_lossy(naive[number as usize - 1]).into_owned();

    // The second checkpoint is at line 4,097.
    assert_eq!(CHECKPOINT_LINES, 4_096);
    for number in 4_095..=4_099 {
        let answer = ask(&from(number, 1));
        assert_eq!(answer.lines.len(), 1, "line {number}");
        assert_eq!(answer.lines[0].line, number);
        assert_eq!(answer.lines[0].text, text(number), "line {number}");
        assert_eq!(answer.next_line, Some(number + 1));
    }
    assert_lines(&ask(&from(4_095, 5)), &data, 4_095, 5);

    // The same around the third, and the line before a checkpoint, which is the furthest
    // from the one before it.
    assert_lines(&ask(&from(8_190, 8)), &data, 8_190, 8);
    assert_lines(&ask(&from(8_192, 1)), &data, 8_192, 1);
    assert_lines(&ask(&from(8_193, 1)), &data, 8_193, 1);

    // The ends of the file.
    assert_lines(&ask(&from(1, 2)), &data, 1, 2);
    assert_lines(&ask(&last(20)), &data, lines - 19, 20);
    assert_lines(&ask(&from(lines, 5)), &data, lines, 1);
    assert_lines(&ask(&from(lines + 1, 5)), &data, lines + 1, 0);

    // A thousand lines across a checkpoint, with the highest byte limit.
    let answer = ask(&within(from(3_600, MAX_LINES), MAX_MAX_BYTES));
    assert_lines(&answer, &data, 3_600, 1_000);

    fs::remove_file(&path).unwrap();
}

#[test]
fn every_line_of_a_small_file_with_checkpoints_every_4_lines_is_read_right() {
    let path = testdata("stacktrace.log");
    let data = fs::read(&path).unwrap();
    let lines = naive_lines(&data).len() as u64;
    assert_eq!(lines, 31);

    for every in [4, 1, 3, 31, 32] {
        let store = Store::new().checkpoint_every(every);
        let ask = |options: &LinesOptions| read_lines(&store, &path, options).unwrap();
        for number in 1..=lines {
            assert_lines(&ask(&from(number, 1)), &data, number, 1);
        }
        // Every range, and every number of lines from the end.
        for start in 1..=lines + 2 {
            for count in 1..=lines + 2 {
                let total = count.min((lines + 1).saturating_sub(start));
                assert_lines(&ask(&from(start, count)), &data, start, total);
            }
        }
        for count in 1..=lines + 2 {
            let total = count.min(lines);
            assert_lines(&ask(&last(count)), &data, lines - total + 1, total);
        }
    }
}

// ----------------------------------------------------------------- the byte limit

#[test]
fn the_byte_limit_cuts_the_answer_and_says_where_to_go_on() {
    let path = testdata("datetime.log");
    let data = fs::read(&path).unwrap();
    let naive = naive_lines(&data);
    let store = Store::new();

    let mut all = Vec::new();
    let mut answers = 0;
    let mut start = 1;
    loop {
        let answer = read_lines(&store, &path, &within(from(start, 50), 300)).unwrap();
        answers += 1;
        let bytes: usize = answer.lines.iter().map(|line| line.text.len()).sum();
        assert!(bytes <= 300, "from line {start}: {bytes} bytes");
        assert!(answer.returned >= 1);
        assert_eq!(answer.returned, answer.lines.len() as u64);
        assert_eq!(answer.total, 50 - start + 1);
        assert_eq!(answer.truncated, answer.returned < answer.total);
        assert_eq!(answer.lines[0].line, start);
        all.extend(answer.lines);

        let Some(next) = answer.next_line else {
            assert!(!answer.truncated);
            break;
        };
        assert!(answer.truncated);
        assert_eq!(next, start + answer.returned);
        // The answer stopped because the next line does not fit.
        assert!(bytes + naive[next as usize - 1].len() > 300);
        start = next;
    }
    // Every line of the file once, in more than a few answers.
    assert_eq!(all, naive_texts(&data, 1, 50));
    assert!(answers > 10, "{answers}");

    // The first answer, and the same lines asked from the end.
    let answer = read_lines(&store, &path, &within(from(1, 50), 300)).unwrap();
    assert!(answer.truncated);
    assert_eq!(answer.total, 50);
    assert_eq!(answer.next_line, Some(1 + answer.returned));
    let from_the_end = read_lines(&store, &path, &within(last(50), 300)).unwrap();
    assert_eq!(from_the_end, answer);

    // The default limit holds the whole file, and a limit of its size too.
    assert_eq!(DEFAULT_MAX_BYTES, 8_192);
    let texts: usize = naive.iter().map(|line| line.len()).sum();
    assert!(texts < 8_192);
    assert_lines(&read_lines(&store, &path, &last(50)).unwrap(), &data, 1, 50);
    let exact = read_lines(&store, &path, &within(last(50), texts as u64)).unwrap();
    assert_lines(&exact, &data, 1, 50);
    let one_less = read_lines(&store, &path, &within(last(50), texts as u64 - 1)).unwrap();
    assert_eq!((one_less.returned, one_less.truncated), (49, true));
    assert_eq!(one_less.next_line, Some(50));
}

#[test]
fn the_first_line_is_always_returned() {
    let path = testdata("datetime.log");
    let data = fs::read(&path).unwrap();

    let answer = read(&path, &within(from(1, 50), 1));
    assert_eq!(answer.lines, naive_texts(&data, 1, 1));
    assert_eq!((answer.total, answer.returned), (50, 1));
    assert!(answer.truncated);
    assert_eq!(answer.next_line, Some(2));

    let answer = read(&path, &within(last(3), 1));
    assert_eq!(answer.lines, naive_texts(&data, 48, 1));
    assert_eq!((answer.total, answer.returned), (3, 1));
    assert_eq!(answer.next_line, Some(49));

    // One line was asked for, and it is there: nothing is missing.
    let answer = read(&path, &within(from(50, 1), 1));
    assert_lines(&answer, &data, 50, 1);
}

// ------------------------------------------------------------------- long lines

#[test]
fn a_long_line_is_cut_after_2_000_characters() {
    assert_eq!(LINE_CHARS, 2_000);
    let long = "ā".repeat(3_000);
    let exact = "ā".repeat(2_000);
    let data = format!("short\n{long}\n{exact}\nend\n");
    let path = written("long-line.log", data.as_bytes());

    let answer = read(&path, &from(1, 4));
    assert_eq!((answer.total, answer.returned), (4, 4));
    assert_eq!(answer.lines[0].text, "short");
    assert_eq!(answer.lines[0].cut_bytes, None);

    // 3,000 characters of two bytes: 2,000 are there, and 2,000 bytes are not.
    assert_eq!(answer.lines[1].text, exact);
    assert_eq!(answer.lines[1].text.chars().count(), 2_000);
    assert_eq!(answer.lines[1].cut_bytes, Some(2_000));

    // Exactly 2,000 characters are not cut.
    assert_eq!(answer.lines[2].text, exact);
    assert_eq!(answer.lines[2].cut_bytes, None);
    assert_eq!(answer.lines[3].text, "end");

    // The byte limit counts the text, not the line.
    let answer = read(&path, &within(from(1, 4), 4_005));
    assert_eq!((answer.returned, answer.next_line), (2, Some(3)));
    let answer = read(&path, &within(from(1, 4), 4_004));
    assert_eq!((answer.returned, answer.next_line), (1, Some(2)));
}

#[test]
fn a_line_of_3_mb_is_cut_and_counted_in_full() {
    const LONG: usize = 3 * 1024 * 1024;
    const { assert!(LONG > LINE_BUFFER_BYTES) };
    let mut data = b"before\n".to_vec();
    data.extend(std::iter::repeat_n(b'x', LONG));
    data.extend_from_slice(b"\r\nbetween\n");
    // 3 MB of a character of two bytes.
    data.extend("ā".repeat(LONG / 2).bytes());
    data.extend_from_slice(b"\nafter\n");
    let path = written("line-of-3mb.log", &data);

    let store = Store::new();
    let answer = read_lines(&store, &path, &from(1, 5)).unwrap();
    assert_eq!(answer.lines_in_file, 5);
    assert_eq!((answer.total, answer.returned), (5, 5));
    assert!(!answer.truncated);
    let texts: Vec<&str> = answer.lines.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(texts[0], "before");
    assert_eq!(texts[2], "between");
    assert_eq!(texts[4], "after");

    // The text and what was cut add up to the length of the line, without its line end.
    let long = &answer.lines[1];
    assert_eq!(long.text, "x".repeat(2_000));
    assert_eq!(long.text.chars().count(), 2_000);
    assert_eq!(
        long.text.len() as u64 + long.cut_bytes.unwrap(),
        LONG as u64
    );

    let long = &answer.lines[3];
    assert_eq!(long.text, "ā".repeat(2_000));
    assert_eq!(long.text.chars().count(), 2_000);
    assert_eq!(
        long.text.len() as u64 + long.cut_bytes.unwrap(),
        LONG as u64
    );

    // The lines behind a long line are found without it, and the long line alone too.
    let answer = read_lines(&store, &path, &from(3, 1)).unwrap();
    assert_eq!(answer.lines[0].text, "between");
    let answer = read_lines(&store, &path, &last(1)).unwrap();
    assert_eq!(
        (answer.lines[0].line, answer.lines[0].text.as_str()),
        (5, "after")
    );
    let answer = read_lines(&store, &path, &from(4, 1)).unwrap();
    assert_eq!(answer.lines[0].cut_bytes, Some(LONG as u64 - 4_000));
    assert_eq!(answer.next_line, Some(5));

    fs::remove_file(&path).unwrap();
}

// ---------------------------------------------------------------- the hard files

#[test]
fn invalid_utf8_log_has_one_replacement_in_each_invalid_line() {
    let facts = Facts::of("invalid-utf8.log");
    let invalid = facts.numbers("invalid_lines");
    assert_eq!(invalid, [3, 6]);

    let path = testdata("invalid-utf8.log");
    let data = fs::read(&path).unwrap();
    let answer = read(&path, &LinesOptions::default());
    assert_lines(&answer, &data, 1, 8);
    for line in &answer.lines {
        let replaced = line.text.matches('\u{FFFD}').count();
        assert_eq!(
            replaced,
            usize::from(invalid.contains(&line.line)),
            "line {}",
            line.line
        );
        assert_eq!(line.cut_bytes, None);
    }
    // `0xFF` inside line 3, and `0xC4` at the end of line 6.
    assert!(!answer.lines[2].text.ends_with('\u{FFFD}'));
    assert!(answer.lines[5].text.ends_with('\u{FFFD}'));
}

#[test]
fn crlf_log_has_no_carriage_return_in_its_texts() {
    let path = testdata("crlf.log");
    let data = fs::read(&path).unwrap();
    assert_eq!(data.iter().filter(|&&byte| byte == b'\r').count(), 20);

    let answer = read(&path, &LinesOptions::default());
    assert_lines(&answer, &data, 1, 20);
    assert!(answer.lines.iter().all(|line| !line.text.contains('\r')));

    // The same texts as the twin with Unix line ends.
    let mut twin = data.clone();
    twin.retain(|&byte| byte != b'\r');
    let twin_path = written("crlf-twin.log", &twin);
    assert_eq!(
        read(&twin_path, &LinesOptions::default()).lines,
        answer.lines
    );

    // A `\r` that ends nothing stays in the text.
    let path = written("lone-cr.log", b"one\rstill one\r\ntwo\n");
    let answer = read(&path, &LinesOptions::default());
    let texts: Vec<&str> = answer.lines.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(texts, ["one\rstill one", "two"]);
}

#[test]
fn bom_log_starts_its_first_line_after_the_mark() {
    let path = testdata("bom.log");
    let data = fs::read(&path).unwrap();
    assert_eq!(data[..3], [0xEF, 0xBB, 0xBF]);

    let store = Store::new();
    let answer = read_lines(&store, &path, &LinesOptions::default()).unwrap();
    assert!(answer.lines[0].text.starts_with('2'));
    assert_lines(&answer, &data[3..], 1, 8);
    assert_lines(
        &read_lines(&store, &path, &from(1, 1)).unwrap(),
        &data[3..],
        1,
        1,
    );
    assert_lines(
        &read_lines(&store, &path, &from(2, 3)).unwrap(),
        &data[3..],
        2,
        3,
    );
    assert_lines(
        &read_lines(&store, &path, &last(2)).unwrap(),
        &data[3..],
        7,
        2,
    );
}

#[test]
fn no_timestamps_txt_is_read_like_any_other_file() {
    let path = testdata("no-timestamps.txt");
    let data = fs::read(&path).unwrap();
    let store = Store::new();
    assert_lines(
        &read_lines(&store, &path, &LinesOptions::default()).unwrap(),
        &data,
        1,
        18,
    );
    assert_lines(
        &read_lines(&store, &path, &from(9, 4)).unwrap(),
        &data,
        9,
        4,
    );
    assert_lines(&read_lines(&store, &path, &last(5)).unwrap(), &data, 14, 5);
}

#[test]
fn no_newline_log_has_its_last_line() {
    let path = testdata("no-newline.log");
    let data = fs::read(&path).unwrap();
    assert_ne!(data.last(), Some(&b'\n'));
    let answer = read(&path, &last(2));
    assert_lines(&answer, &data, 9, 2);
    assert_eq!(answer.next_line, None);
}

#[test]
fn an_empty_file_has_no_lines_and_no_error() {
    let path = written("empty.log", b"");
    for options in [LinesOptions::default(), from(1, 10), from(7, 1), last(5)] {
        let answer = read(&path, &options);
        assert!(answer.lines.is_empty());
        assert_eq!(answer.lines_in_file, 0);
        assert_eq!((answer.total, answer.returned), (0, 0));
        assert!(!answer.truncated);
        assert_eq!(answer.next_line, None);
    }
}

// --------------------------------------------------------------------- the store

#[test]
fn a_file_that_grows_is_read_with_its_new_lines() {
    let mut data = Vec::new();
    for second in 10..20 {
        writeln!(
            data,
            "2026-03-14 09:15:{second} INFO line of the first part"
        )
        .unwrap();
    }
    let path = written("grows.log", &data);
    let store = Store::new();

    let answer = read_lines(&store, &path, &last(5)).unwrap();
    assert_lines(&answer, &data, 6, 5);
    assert_eq!(answer.lines_in_file, 10);

    let new = b"2026-03-14 09:15:20 INFO new one\n\
                2026-03-14 09:15:21 INFO new two\n\
                2026-03-14 09:15:22 INFO new three\n";
    append(&path, new);
    data.extend_from_slice(new);

    let answer = read_lines(&store, &path, &last(5)).unwrap();
    assert_lines(&answer, &data, 9, 5);
    assert_eq!(answer.lines_in_file, 13);
    let texts: Vec<&str> = answer.lines.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(
        texts[2..],
        [
            "2026-03-14 09:15:20 INFO new one",
            "2026-03-14 09:15:21 INFO new two",
            "2026-03-14 09:15:22 INFO new three",
        ]
    );

    // A last line that was half written is read again when the rest is there.
    append(&path, b"2026-03-14 09:15:23 INFO half");
    let answer = read_lines(&store, &path, &last(1)).unwrap();
    assert_eq!(
        (answer.lines[0].line, answer.lines[0].text.as_str()),
        (14, "2026-03-14 09:15:23 INFO half")
    );
    append(&path, b" and whole\n");
    let answer = read_lines(&store, &path, &last(1)).unwrap();
    assert_eq!(
        (answer.lines[0].line, answer.lines[0].text.as_str()),
        (14, "2026-03-14 09:15:23 INFO half and whole")
    );
    assert_eq!(answer.lines_in_file, 14);
}

#[test]
fn the_time_format_chooses_the_index_and_changes_no_line() {
    let path = testdata("datetime.log");
    let data = fs::read(&path).unwrap();
    let store = Store::new();
    let with_format = |text: &str, year| LinesOptions {
        last: Some(3),
        index: IndexOptions {
            time_format: Some(text.parse().unwrap()),
            year,
        },
        ..LinesOptions::default()
    };

    let plain = read_lines(&store, &path, &last(3)).unwrap();
    assert_lines(&plain, &data, 48, 3);
    for options in [
        with_format("datetime@start", None),
        with_format("syslog@start", Some(2026)),
        with_format("datetime", None),
    ] {
        assert_eq!(read_lines(&store, &path, &options).unwrap(), plain);
    }

    // A family that the file does not have is refused here as it is everywhere.
    let error = read_lines(&store, &path, &with_format("epoch", None)).unwrap_err();
    assert!(matches!(error, Error::FamilyNotFound(_)), "{error:?}");
}

// -------------------------------------------------------------------- the options

#[test]
fn each_wrong_option_has_its_message() {
    let path = testdata("datetime.log");
    let store = Store::new();
    let message =
        |options: LinesOptions| read_lines(&store, &path, &options).unwrap_err().to_string();
    let none = LinesOptions::default();

    assert_eq!(
        message(LinesOptions {
            start: Some(0),
            ..none
        }),
        "start is 0. Lines are numbered from 1: pass 1 for the first line"
    );
    assert_eq!(
        message(LinesOptions {
            start: Some(0),
            count: Some(5),
            ..none
        }),
        "start is 0. Lines are numbered from 1: pass 1 for the first line"
    );

    // `last` goes with neither `start` nor `count`.
    assert_eq!(
        message(LinesOptions {
            last: Some(5),
            start: Some(3),
            ..none
        }),
        "last does not go with start. Pass last alone for the end of the file, or start and \
         count for lines by number"
    );
    assert_eq!(
        message(LinesOptions {
            last: Some(5),
            count: Some(5),
            ..none
        }),
        "last does not go with count. Pass last alone for the end of the file, or start and \
         count for lines by number"
    );

    // A value outside its limits is named with them, and never clamped.
    assert_eq!((MAX_LINES, MAX_MAX_BYTES), (1_000, 262_144));
    let count = |count| LinesOptions {
        count: Some(count),
        ..none
    };
    assert_eq!(
        message(count(0)),
        "count is 0. Pass a number from 1 to 1000"
    );
    assert_eq!(
        message(count(1_001)),
        "count is 1001. Pass a number from 1 to 1000"
    );
    assert_eq!(message(last(0)), "last is 0. Pass a number from 1 to 1000");
    assert_eq!(
        message(last(1_001)),
        "last is 1001. Pass a number from 1 to 1000"
    );
    assert_eq!(
        message(within(none, 0)),
        "max_bytes is 0. Pass a number from 1 to 262144"
    );
    assert_eq!(
        message(within(last(3), 262_145)),
        "max_bytes is 262145. Pass a number from 1 to 262144"
    );
    assert_eq!(
        message(count(u64::MAX)),
        format!("count is {}. Pass a number from 1 to 1000", u64::MAX)
    );

    let error = read_lines(&store, &path, &count(1_001)).unwrap_err();
    assert!(
        matches!(
            error,
            Error::OutOfRange {
                option: "count",
                value: 1_001,
                min: 1,
                max: 1_000
            }
        ),
        "{error:?}"
    );
    let error = read_lines(&store, &path, &from(0, 1)).unwrap_err();
    assert!(matches!(error, Error::StartIsZero), "{error:?}");

    // The limits themselves are taken.
    for options in [
        count(1),
        count(1_000),
        last(1),
        last(1_000),
        within(none, 1),
        within(none, 262_144),
        from(u64::MAX, 1_000),
    ] {
        read_lines(&store, &path, &options).unwrap();
    }
}

#[test]
fn a_file_that_cannot_be_read_has_a_message_with_the_path_as_written() {
    let store = Store::new();
    let error = read_lines(&store, Path::new("no-such-folder/app.log"), &last(3)).unwrap_err();
    assert!(matches!(error, Error::NotFound(_)), "{error:?}");
    assert_eq!(
        error.to_string(),
        "no-such-folder/app.log does not exist. Check the path. A relative path starts at the \
         folder liepa-log runs in"
    );

    let error = read_lines(&store, Path::new("../testdata/utf16.log"), &last(3)).unwrap_err();
    assert!(matches!(error, Error::Utf16), "{error:?}");

    // A wrong option is reported before the file is looked at.
    let error = read_lines(&store, Path::new("no-such-folder/app.log"), &from(0, 1)).unwrap_err();
    assert!(matches!(error, Error::StartIsZero), "{error:?}");
}

// ----------------------------------------------------------------------- the JSON

#[test]
fn the_json_of_an_answer_with_a_cut_line_and_a_next_line() {
    let data = format!("one\npayload={}\nthree\nfour\nfive\n", "x".repeat(2_100));
    let path = written("answer.log", data.as_bytes());

    // Lines 2 to 4 are asked for, and the texts of lines 2 and 3 fill the limit.
    let answer = read(&path, &within(from(2, 3), 2_005));
    let expected = format!(
        r#"{{
  "file": {file},
  "lines_in_file": 5,
  "total": 3,
  "returned": 2,
  "truncated": true,
  "next_line": 4,
  "lines": [
    {{
      "line": 2,
      "text": "payload={xs}",
      "cut_bytes": 108
    }},
    {{
      "line": 3,
      "text": "three"
    }}
  ]
}}"#,
        file = serde_json::to_string(&path.display().to_string()).unwrap(),
        xs = "x".repeat(1_992),
    );
    assert_eq!(serde_json::to_string_pretty(&answer).unwrap(), expected);

    // The last lines of the file: nothing is cut, and nothing comes after them.
    let answer = read(&path, &last(2));
    let expected = format!(
        r#"{{"file":{file},"lines_in_file":5,"total":2,"returned":2,"truncated":false,"lines":[{{"line":4,"text":"four"}},{{"line":5,"text":"five"}}]}}"#,
        file = serde_json::to_string(&path.display().to_string()).unwrap(),
    );
    assert_eq!(serde_json::to_string(&answer).unwrap(), expected);
}

// ----------------------------------------------------------------------- the speed

/// The slowest and the median of some times, in milliseconds.
fn slowest_and_median(mut times: Vec<Duration>) -> (f64, f64) {
    times.sort();
    let millis = |time: Duration| time.as_secs_f64() * 1_000.0;
    (
        millis(times[times.len() - 1]),
        millis(times[times.len() / 2]),
    )
}

/// Reads lines of `target/bench/gen-1gb.log` a hundred times at each of three places, with
/// the index already in the store, and prints the slowest and the median time of each.
#[test]
#[ignore = "reads the 1 GB file of the benchmark"]
fn speed_of_read_lines_on_the_1_gb_file() {
    let path = PathBuf::from(format!(
        "{}/../target/bench/gen-1gb.log",
        env!("CARGO_MANIFEST_DIR")
    ));
    if fs::metadata(&path).is_err() {
        println!("skipped: {} is not there", path.display());
        return;
    }

    let store = Store::new();
    let start = Instant::now();
    let lines = read_lines(&store, &path, &from(1, 1))
        .unwrap()
        .lines_in_file;
    println!(
        "the index of {lines} lines: {:.3} s",
        start.elapsed().as_secs_f64()
    );

    let middle = lines / 2;
    let places = [
        ("the last 50 lines", last(50), lines - 49),
        ("50 lines from the middle", from(middle, 50), middle),
        // The line before a checkpoint is the furthest from the one before it.
        (
            "50 lines before a checkpoint",
            from(middle / CHECKPOINT_LINES * CHECKPOINT_LINES, 50),
            middle / CHECKPOINT_LINES * CHECKPOINT_LINES,
        ),
        ("line 1", from(1, 1), 1),
    ];
    for (name, options, first) in places {
        let mut times = Vec::new();
        for _ in 0..100 {
            let start = Instant::now();
            let answer = read_lines(&store, &path, &options).unwrap();
            times.push(start.elapsed());

            assert_eq!(answer.lines[0].line, first, "{name}");
            assert_eq!(answer.returned, answer.total, "{name}");
            assert_eq!(answer.returned, options.count.or(options.last).unwrap());
        }
        let (slowest, median) = slowest_and_median(times);
        println!("{name}: slowest {slowest:.3} ms, median {median:.3} ms");
        // The limit of the step, for lines near the end.
        if options.last.is_some() {
            assert!(slowest < 100.0, "{name}: {slowest:.3} ms");
        }
    }
}
