//! Detection: the format of a file from a sample of its lines, the override, and the
//! function that the pass calls for every line.

mod common;

use std::fs::{self, File};
use std::io::{self, Cursor, Read, Seek, SeekFrom};

use common::{Facts, logs, testdata};
use liepa_log_core::{
    Detection, Error, Family, Format, Origin, Place, TimeFormat, Zone, detect, find_timestamp,
    parse_timestamp,
};
use liepa_log_testgen::{Options, write_log};

const BLOCK: usize = 64 * 1024;

// ------------------------------------------------------------------ the helpers

/// The format that a text names: `datetime@8`.
fn format(text: &str) -> Format {
    let TimeFormat {
        family,
        place: Some(place),
    } = given(text)
    else {
        panic!("{text} names no place");
    };
    Format { family, place }
}

/// The override that a text names: `datetime` or `datetime@8`.
fn given(text: &str) -> TimeFormat {
    text.parse()
        .unwrap_or_else(|error| panic!("{text}: {error}"))
}

/// The family and the place of a facts file as a format, or nothing for `none`.
fn format_of(facts: &Facts) -> Option<Format> {
    let place = match facts.text("place") {
        "none" => {
            assert_eq!(facts.text("family"), "none");
            return None;
        }
        "start" => "start".to_owned(),
        "bracket" => "bracket".to_owned(),
        column => column
            .strip_prefix("column ")
            .unwrap_or_else(|| panic!("{column:?} is no place"))
            .to_owned(),
    };
    Some(format(&format!("{}@{place}", facts.text("family"))))
}

fn detect_log(name: &str, given: Option<TimeFormat>) -> Result<Detection, Error> {
    let mut file = File::open(testdata(name)).unwrap();
    detect(&mut file, given)
}

fn detect_bytes(data: &[u8]) -> Detection {
    detect(&mut Cursor::new(data), None).expect("bytes in memory give no error")
}

/// The lines of `data` that are not empty, counted the simple way.
fn lines_with_text(data: &[u8]) -> usize {
    data.split(|&byte| byte == b'\n')
        .filter(|line| !line.is_empty() && line != b"\r")
        .count()
}

/// A log of `lines` lines where one line in `one_in` starts with a `datetime` timestamp and
/// the others are text.
fn one_record_in(one_in: usize, lines: usize) -> Vec<u8> {
    let mut data = Vec::new();
    for line in 0..lines {
        if line % one_in == 0 {
            data.extend_from_slice(b"2026-03-14 09:15:02 INFO Started\n");
        } else {
            data.extend_from_slice(b"  a line of text under the record\n");
        }
    }
    data
}

// ------------------------------------------------------- the files of testdata/

#[test]
fn the_five_logs_of_step_1_have_their_formats() {
    let expect = [
        ("iso8601.log", "iso8601@start", Zone::Utc),
        ("datetime.log", "datetime@start", Zone::None),
        ("syslog.log", "syslog@start", Zone::None),
        ("access.log", "access@bracket", Zone::Offset(120)),
        ("epoch.log", "epoch@start", Zone::Utc),
    ];
    for (name, text, zone) in expect {
        let facts = Facts::of(name);
        let detection = detect_log(name, None).unwrap();
        assert_eq!(detection.format, Some(format(text)), "{name}");
        assert_eq!(detection.format, format_of(&facts), "{name}");
        assert_eq!(detection.origin, Origin::Detected, "{name}");

        // Every line is a record, and the file is small enough to be sampled whole.
        let lines = facts.number("lines") as usize;
        assert_eq!(detection.sampled_lines, lines, "{name}");
        assert_eq!(detection.matched_lines, lines, "{name}");

        let example = detection.example.expect("a matched line");
        assert_eq!(example.written, facts.text("first_time"), "{name}");
        assert_eq!(example.zone, zone, "{name}");
    }
}

#[test]
fn every_file_with_a_family_has_the_format_of_its_facts() {
    let mut checked = 0;
    for (name, facts) in logs() {
        if facts.get("family").is_none_or(|family| family == "none") {
            continue;
        }
        let detection = detect_log(&name, None).unwrap();
        assert_eq!(detection.format, format_of(&facts), "{name}");
        assert_eq!(detection.origin, Origin::Detected, "{name}");

        // Every one of these files is sampled whole: its lines that are not empty.
        let data = fs::read(testdata(&name)).unwrap();
        assert_eq!(detection.sampled_lines, lines_with_text(&data), "{name}");
        assert_eq!(
            detection.matched_lines as u64,
            facts.number("records"),
            "{name}"
        );
        let example = detection.example.expect("a matched line");
        assert_eq!(example.written, facts.text("first_time"), "{name}");
        checked += 1;
    }
    // Five logs of step 1, twelve of the fourteen hard files and the three files of step 3.
    assert_eq!(checked, 20);
}

#[test]
fn the_hard_files_are_read_right() {
    let stacktrace = detect_log("stacktrace.log", None).unwrap();
    assert_eq!(stacktrace.format, Some(format("datetime@start")));
    assert_eq!(
        (stacktrace.sampled_lines, stacktrace.matched_lines),
        (30, 12)
    );

    // A `[` comes right after the time, and the time is still at the start.
    let nginx = detect_log("nginx-error.log", None).unwrap();
    assert_eq!(nginx.format, Some(format("datetime@start")));

    // Every line votes for column 1 and for the bracket, and a column wins a tie.
    let bracket = detect_log("bracket.log", None).unwrap();
    assert_eq!(bracket.format, Some(format("datetime@1")));
    assert_ne!(bracket.format, Some(format("datetime@bracket")));

    let level = detect_log("level-first.log", None).unwrap();
    assert_eq!(level.format, Some(format("datetime@6")));

    let offset = detect_log("iso-offset.log", None).unwrap();
    assert_eq!(offset.example.unwrap().zone, Zone::Offset(120));

    // The byte order mark is not part of line 1, and `\r` is not part of a line.
    let bom = detect_log("bom.log", None).unwrap();
    assert_eq!(bom.format, Some(format("iso8601@start")));
    assert_eq!(bom.matched_lines, 8);
    let crlf = detect_log("crlf.log", None).unwrap();
    assert_eq!(crlf.example.unwrap().written, "2026-03-14T09:15:04.210Z");
}

#[test]
fn no_timestamps_txt_has_no_format() {
    let facts = Facts::of("no-timestamps.txt");
    assert_eq!(format_of(&facts), None);
    let detection = detect_log("no-timestamps.txt", None).unwrap();
    assert_eq!(detection.format, None);
    assert_eq!(detection.origin, Origin::Detected);
    // 18 lines, and four of them are empty.
    assert_eq!(facts.number("lines"), 18);
    assert_eq!(detection.sampled_lines, 14);
    assert_eq!(detection.matched_lines, 0);
    assert_eq!(detection.example, None);
}

#[test]
fn utf16_log_is_refused() {
    assert_eq!(Facts::of("utf16.log").text("refused"), "utf-16");
    for given in [None, Some(given("datetime")), Some(given("datetime@start"))] {
        let error = detect_log("utf16.log", given).unwrap_err();
        assert!(matches!(error, Error::Utf16), "{error:?}");
    }
    // The other byte order is refused too, and one of the two bytes is no mark.
    let error = detect(&mut Cursor::new(b"\xFE\xFF\x00a\x00\n"), None).unwrap_err();
    assert!(matches!(error, Error::Utf16), "{error:?}");
    assert_eq!(detect_bytes(b"\xFF").sampled_lines, 1);
}

// -------------------------------------------------------------- a generated log

/// Counts what is read from a file, and keeps where each read started.
struct Watched {
    file: File,
    seeks: Vec<u64>,
    bytes: u64,
}

impl Read for Watched {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.file.read(buf)?;
        self.bytes += read as u64;
        Ok(read)
    }
}

impl Seek for Watched {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        if let SeekFrom::Start(offset) = to {
            self.seeks.push(offset);
        }
        self.file.seek(to)
    }
}

#[test]
fn a_generated_log_of_4_mb_is_datetime_at_the_start() {
    let path = format!("{}/detection-4mb.log", env!("CARGO_TARGET_TMPDIR"));
    let options = Options {
        size: 4 * 1024 * 1024,
        // One record in 2,000 has a stack trace, so not every seed puts one in the sample.
        // This one does.
        seed: 1,
    };
    let facts = write_log(&options, File::create(&path).unwrap()).unwrap();
    assert!(facts.stack_traces > 0);

    let mut watched = Watched {
        file: File::open(&path).unwrap(),
        seeks: Vec::new(),
        bytes: 0,
    };
    let detection = detect(&mut watched, None).unwrap();
    drop(watched.file);
    fs::remove_file(&path).unwrap();

    assert_eq!(detection.format, Some(format("datetime@start")));
    assert_eq!(detection.origin, Origin::Detected);
    let example = detection.example.expect("a matched line");
    assert_eq!(example.written, facts.first_time);
    assert_eq!(example.zone, Zone::None);

    // Three blocks of 64 KB: at byte 0, around the middle and at the end.
    let last = facts.bytes - BLOCK as u64;
    assert_eq!(watched.seeks, [0, last / 2, last]);
    assert_eq!(watched.bytes, 3 * BLOCK as u64);

    // The lines of the stack traces are sampled and start no record.
    println!(
        "{} lines sampled, {} matched",
        detection.sampled_lines, detection.matched_lines
    );
    assert!(detection.sampled_lines > 1_000);
    assert!(detection.sampled_lines <= 3_000);
    assert!(detection.matched_lines < detection.sampled_lines);
    assert!(detection.matched_lines * 10 > detection.sampled_lines * 9);
}

// -------------------------------------------------------------------- the sample

/// A number from a counter. The same counter always gives the same number.
fn mix(counter: u64) -> u64 {
    let mut x = counter.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Made-up content of exactly `size` bytes. About one line in three starts with a
/// `datetime` timestamp, one in eight is empty, and one in four ends with `\r\n`. The
/// lines are up to `longest` bytes long. The last line is cut where the size is reached.
fn made_up(size: usize, longest: u64, seed: u64) -> Vec<u8> {
    let mut data = Vec::with_capacity(size + longest as usize + 32);
    let mut index = 0;
    while data.len() < size {
        let number = mix(seed.wrapping_mul(1_000_003).wrapping_add(index));
        index += 1;
        if !number.is_multiple_of(8) {
            if (number >> 8).is_multiple_of(3) {
                data.extend_from_slice(b"2026-03-14 09:15:02 ");
            }
            for at in 0..(number >> 16) % longest {
                data.push(b'a' + (mix(number.wrapping_add(at)) % 26) as u8);
            }
        }
        if (number >> 40).is_multiple_of(4) {
            data.push(b'\r');
        }
        data.push(b'\n');
    }
    data.truncate(size);
    data
}

/// The lines that a sample of `data` holds, found the slow way: from a table of all lines
/// of the file, by where each starts and ends.
fn reference_sample(data: &[u8]) -> Vec<&[u8]> {
    // Each line: its first byte, the byte after its text, and the byte after its line end.
    let mut table = Vec::new();
    let mut start = 0;
    while start < data.len() {
        let (end, next) = match data[start..].iter().position(|&byte| byte == b'\n') {
            Some(at) if at > 0 && data[start + at - 1] == b'\r' => (start + at - 1, start + at + 1),
            Some(at) => (start + at, start + at + 1),
            None => (data.len(), data.len()),
        };
        table.push((start, end, next));
        start = next;
    }

    let size = data.len();
    let blocks = if size < 3 * BLOCK {
        vec![(0, size)]
    } else {
        let last = size - BLOCK;
        vec![(0, BLOCK), (last / 2, last / 2 + BLOCK), (last, size)]
    };

    let mut sample = Vec::new();
    for (from, to) in blocks {
        let lines = table
            .iter()
            // The line starts in the block, and after a line end of the block.
            .filter(|&&(start, _, _)| start < to && (from == 0 || start > from))
            // Its line end is in the block, or the block ends the file.
            .filter(|&&(_, _, next)| next <= to)
            .filter(|&&(start, end, _)| end > start)
            .take(1_000);
        sample.extend(lines.map(|&(start, end, _)| &data[start..end]));
    }
    sample
}

#[test]
fn the_sample_holds_the_complete_lines_of_three_blocks() {
    let sizes = [
        2_000,
        3 * BLOCK - 1,
        3 * BLOCK,
        3 * BLOCK + 1,
        300_001,
        1_000_003,
    ];
    for (seed, size) in sizes.into_iter().enumerate() {
        for longest in [40, 300, 9_000] {
            // A short file of long lines has too few lines to have a format.
            if longest * 20 > size as u64 {
                continue;
            }
            let data = made_up(size, longest, seed as u64);
            let expect = reference_sample(&data);
            let records = expect
                .iter()
                .filter(|line| parse_timestamp(Family::Datetime, line, 0).is_some())
                .count();
            assert!(records >= 3, "size {size}, lines to {longest}");

            let detection = detect_bytes(&data);
            let what = format!("size {size}, lines to {longest}");
            assert_eq!(detection.sampled_lines, expect.len(), "{what}");
            assert_eq!(detection.format, Some(format("datetime@start")), "{what}");
            assert_eq!(detection.matched_lines, records, "{what}");
        }
    }
}

#[test]
fn at_most_1_000_lines_of_each_block_count() {
    // Lines of ten bytes: a block of 64 KB holds over 6,000 of them.
    let whole = b"some text\n".repeat(10_000);
    assert!(whole.len() < 3 * BLOCK);
    assert_eq!(detect_bytes(&whole).sampled_lines, 1_000);

    let three_blocks = b"some text\n".repeat(30_000);
    assert!(three_blocks.len() >= 3 * BLOCK);
    assert_eq!(detect_bytes(&three_blocks).sampled_lines, 3_000);

    assert_eq!(detect_bytes(&b"some text\n".repeat(999)).sampled_lines, 999);
}

#[test]
fn empty_lines_are_not_sampled() {
    let detection = detect_bytes(b"\n\r\n2026-03-14 09:15:02 one\r\n\r\n\n2026-03-14 09:15:03 two");
    assert_eq!(detection.sampled_lines, 2);
    assert_eq!(detection.matched_lines, 2);
    assert_eq!(detection.format, Some(format("datetime@start")));
}

#[test]
fn a_line_that_crosses_the_start_of_the_middle_block_does_not_vote() {
    const SIZE: usize = 4 * BLOCK;
    let middle = (SIZE - BLOCK) / 2;
    let text_line = |data: &mut Vec<u8>, len: usize| {
        data.extend(std::iter::repeat_n(b'x', len - 1));
        data.push(b'\n');
    };

    // Two lines that are `epoch` at the start. A third would make it the format.
    let mut data = b"1773479701 one\n1773479702 two\n".to_vec();
    while data.len() + 8_000 + 20 < middle {
        text_line(&mut data, 8_000);
    }
    // The line that crosses: the middle block starts at its `1`.
    data.extend(std::iter::repeat_n(b'x', middle - data.len() - 1));
    data.push(b' ');
    assert_eq!(data.len(), middle);
    data.extend_from_slice(b"1773479703 three\n");
    while data.len() + 8_000 + 2 <= SIZE {
        text_line(&mut data, 8_000);
    }
    let rest = SIZE - data.len();
    text_line(&mut data, rest);
    assert_eq!(data.len(), SIZE);
    assert!(parse_timestamp(Family::Epoch, &data[middle..], 0).is_some());

    let sampled = reference_sample(&data).len();
    assert!(sampled < 60, "three lines are 5% of {sampled}");

    let detection = detect_bytes(&data);
    assert_eq!(detection.format, None);
    assert_eq!(detection.sampled_lines, sampled);

    // Asked for the family, the two lines are enough, and they are still two.
    let detection = detect(&mut Cursor::new(&data), Some(given("epoch"))).unwrap();
    assert_eq!(detection.format, Some(format("epoch@start")));
    assert_eq!(detection.matched_lines, 2);
}

// ---------------------------------------------------------------------- the vote

#[test]
fn a_format_needs_5_percent_of_the_sampled_lines() {
    let detection = detect_bytes(&one_record_in(10, 200));
    assert_eq!(detection.format, Some(format("datetime@start")));
    assert_eq!(
        (detection.sampled_lines, detection.matched_lines),
        (200, 20)
    );

    // Five records are more than three, and they are 2.5% of the lines.
    let detection = detect_bytes(&one_record_in(40, 200));
    assert_eq!(detection.format, None);
    assert_eq!((detection.sampled_lines, detection.matched_lines), (200, 0));
    assert_eq!(detection.example, None);

    // Exactly 5% is enough: 5 of 100. One line of text more, and it is not.
    let mut data = one_record_in(20, 100);
    assert!(detect_bytes(&data).format.is_some());
    data.extend_from_slice(b"one more line of text\n");
    let detection = detect_bytes(&data);
    assert_eq!(detection.format, None);
    assert_eq!(detection.sampled_lines, 101);
}

#[test]
fn a_format_needs_3_lines_or_every_line_of_a_shorter_file() {
    let one = detect_bytes(b"2026-03-14 09:15:02 one\n");
    assert_eq!(one.format, Some(format("datetime@start")));
    assert_eq!((one.sampled_lines, one.matched_lines), (1, 1));

    let two = detect_bytes(b"2026-03-14 09:15:02 one\n2026-03-14 09:15:03 two\n");
    assert_eq!(two.format, Some(format("datetime@start")));
    assert_eq!((two.sampled_lines, two.matched_lines), (2, 2));

    // One of two lines is not every line.
    assert_eq!(
        detect_bytes(b"2026-03-14 09:15:02 one\ntext\n").format,
        None
    );
    // Two of three lines are not three.
    let two_of_three = b"2026-03-14 09:15:02 one\n2026-03-14 09:15:03 two\ntext\n";
    assert_eq!(detect_bytes(two_of_three).format, None);

    // 30 lines of text with two timestamps: over 5%, and not three.
    let two_of_thirty = detect_bytes(&one_record_in(15, 30));
    assert_eq!(two_of_thirty.format, None);
    assert_eq!(two_of_thirty.sampled_lines, 30);
    // With three it is a format.
    assert!(detect_bytes(&one_record_in(10, 30)).format.is_some());
}

#[test]
fn an_empty_file_has_no_format_and_no_sampled_lines() {
    for data in [&b""[..], b"\n", b"\r\n\n", b"\xEF\xBB\xBF"] {
        let detection = detect_bytes(data);
        assert_eq!(detection.format, None, "{data:?}");
        assert_eq!(detection.origin, Origin::Detected, "{data:?}");
        assert_eq!(detection.sampled_lines, 0, "{data:?}");
        assert_eq!(detection.matched_lines, 0, "{data:?}");
        assert_eq!(detection.example, None, "{data:?}");
    }
}

#[test]
fn a_tie_goes_to_the_start_then_the_column_then_the_bracket() {
    // Every line votes for column 1 and for the bracket.
    let bracketed = b"[2026-03-14 09:15:02] text\n".repeat(5);
    let detection = detect_bytes(&bracketed);
    assert_eq!(detection.format, Some(format("datetime@1")));
    assert_eq!(detection.matched_lines, 5);

    // Three lines at the start and three at column 6.
    let mut data = b"2026-03-14 09:15:02 text\n".repeat(3);
    data.extend(b"INFO  2026-03-14 09:15:02 text\n".repeat(3));
    assert_eq!(detect_bytes(&data).format, Some(format("datetime@start")));
    // One more at the column, and the column has the most lines.
    data.extend_from_slice(b"WARN  2026-03-14 09:15:02 text\n");
    assert_eq!(detect_bytes(&data).format, Some(format("datetime@6")));

    // Two families with three lines each: the first in the order of the table.
    let mut data = b"1773479705 text\n".repeat(3);
    data.extend(b"2026-03-14 09:15:02 text\n".repeat(3));
    data.extend(b"Mar 14 09:15:02 text\n".repeat(3));
    assert_eq!(detect_bytes(&data).format, Some(format("datetime@start")));
    data.extend(b"2026-03-14T09:15:02 text\n".repeat(3));
    assert_eq!(detect_bytes(&data).format, Some(format("iso8601@start")));

    // A `[` that is not at the same byte of every line: only the bracket has all lines.
    let mut data = Vec::new();
    for host in ["a", "bb", "ccc", "dddd"] {
        data.extend_from_slice(format!("{host} [14/Mar/2026:09:15:02 +0200] GET /\n").as_bytes());
    }
    assert_eq!(detect_bytes(&data).format, Some(format("access@bracket")));
}

#[test]
fn a_line_votes_for_the_first_place_where_a_family_parses() {
    // The time at the start counts, not the time after the `[` or at a column.
    let data = b"2026-03-14 09:15:02 [2026-03-14 09:15:02] 2026-03-14 09:15:02\n".repeat(3);
    let detection = detect_bytes(&data);
    assert_eq!(detection.format, Some(format("datetime@start")));

    // A `[` past byte 64 is a bracket and no column.
    let mut line = vec![b'x'; 100];
    line.extend_from_slice(b"[2026-03-14 09:15:02] text\n");
    assert_eq!(
        detect_bytes(&line.repeat(3)).format,
        Some(format("datetime@bracket"))
    );

    // Column 64 is the last column, and byte 65 is none.
    let mut line = vec![b'x'; 64];
    line.extend_from_slice(b"2026-03-14 09:15:02 text\n");
    assert_eq!(
        detect_bytes(&line.repeat(3)).format,
        Some(format("datetime@64"))
    );
    line.insert(0, b'x');
    assert_eq!(detect_bytes(&line.repeat(3)).format, None);

    // A syslog line votes without a year, also on a day that only a leap year has.
    let detection = detect_bytes(&b"Feb 29 09:15:02 host text\n".repeat(3));
    assert_eq!(detection.format, Some(format("syslog@start")));
    assert_eq!(detection.example.unwrap().written, "Feb 29 09:15:02");
}

// ------------------------------------------------------------------ the override

#[test]
fn a_family_alone_leaves_the_place_to_the_vote() {
    let detection = detect_log("level-first.log", Some(given("datetime"))).unwrap();
    assert_eq!(detection.format, Some(format("datetime@6")));
    assert_eq!(detection.origin, Origin::Given);
    assert_eq!((detection.sampled_lines, detection.matched_lines), (15, 15));

    let detection = detect_log("bracket.log", Some(given("datetime"))).unwrap();
    assert_eq!(detection.format, Some(format("datetime@1")));

    let detection = detect_log("access.log", Some(given("access"))).unwrap();
    assert_eq!(detection.format, Some(format("access@bracket")));
    assert_eq!(detection.origin, Origin::Given);

    // One matching line is enough. The vote of all five turns this file down.
    let facts = Facts::of("no-timestamps.txt");
    assert_eq!(facts.numbers("date_in_text_lines"), [9, 16]);
    let detection = detect_log("no-timestamps.txt", Some(given("datetime"))).unwrap();
    // Line 9 has its date at column 39 and line 16 at column 31: the lower column wins.
    assert_eq!(detection.format, Some(format("datetime@31")));
    assert_eq!((detection.sampled_lines, detection.matched_lines), (14, 1));
    assert_eq!(detection.example.unwrap().written, "2026-03-09 06:00:00");

    // Only the family that was named votes.
    let mut data = b"2026-03-14T09:15:02 text\n".repeat(20);
    data.extend_from_slice(b"note 1773479705 text\n");
    assert_eq!(detect_bytes(&data).format, Some(format("iso8601@start")));
    let detection = detect(&mut Cursor::new(&data), Some(given("epoch"))).unwrap();
    assert_eq!(detection.format, Some(format("epoch@5")));
    assert_eq!((detection.sampled_lines, detection.matched_lines), (21, 1));
}

#[test]
fn a_family_alone_is_refused_when_no_sampled_line_has_it() {
    let error = detect_log("datetime.log", Some(given("epoch"))).unwrap_err();
    assert!(
        matches!(error, Error::FamilyNotFound(Family::Epoch)),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "no sampled line has a timestamp of the family epoch. Leave the time format out, or \
         name the place too, as in epoch@start"
    );

    // The ten digits of this file are a day in 1970, which is no timestamp.
    let error = detect_log("no-timestamps.txt", Some(given("epoch"))).unwrap_err();
    assert!(matches!(error, Error::FamilyNotFound(Family::Epoch)));

    let error = detect(&mut Cursor::new(b""), Some(given("syslog"))).unwrap_err();
    assert!(matches!(error, Error::FamilyNotFound(Family::Syslog)));
}

#[test]
fn a_family_and_a_place_are_taken_as_given() {
    let detection = detect_log("datetime.log", Some(given("datetime@start"))).unwrap();
    assert_eq!(detection.format, Some(format("datetime@start")));
    assert_eq!(detection.origin, Origin::Given);
    assert_eq!((detection.sampled_lines, detection.matched_lines), (50, 50));
    assert_eq!(
        detection.example.unwrap().written,
        "2026-03-14 09:15:01,207"
    );

    let detection = detect_log("level-first.log", Some(given("datetime@6"))).unwrap();
    assert_eq!(detection.format, Some(format("datetime@6")));
    assert_eq!(detection.matched_lines, 15);

    let detection = detect_log("access.log", Some(given("access@bracket"))).unwrap();
    assert_eq!(detection.format, Some(format("access@bracket")));
    assert_eq!(detection.matched_lines, 52);
    assert_eq!(detection.example.unwrap().zone, Zone::Offset(120));

    // The vote says column 1 for this file. The caller may say bracket.
    let detection = detect_log("bracket.log", Some(given("datetime@bracket"))).unwrap();
    assert_eq!(detection.format, Some(format("datetime@bracket")));
    assert_eq!(detection.matched_lines, 15);

    // Nothing votes: a format that matches no line is accepted, and the counts say so.
    let detection = detect_log("datetime.log", Some(given("syslog@start"))).unwrap();
    assert_eq!(detection.format, Some(format("syslog@start")));
    assert_eq!(detection.origin, Origin::Given);
    assert_eq!((detection.sampled_lines, detection.matched_lines), (50, 0));
    assert_eq!(detection.example, None);

    // One line of 40 is under 5%, and it is not asked.
    let detection = detect_log("stacktrace.log", Some(given("datetime@47"))).unwrap();
    assert_eq!((detection.sampled_lines, detection.matched_lines), (30, 1));
    assert_eq!(detection.example.unwrap().written, "2026-03-14 09:15:00");

    let detection = detect(&mut Cursor::new(b""), Some(given("epoch@start"))).unwrap();
    assert_eq!(detection.format, Some(format("epoch@start")));
    assert_eq!((detection.sampled_lines, detection.matched_lines), (0, 0));
}

#[test]
fn the_text_of_a_time_format_is_read() {
    let read = |text: &str| {
        let TimeFormat { family, place } = given(text);
        (family, place)
    };
    assert_eq!(read("datetime"), (Family::Datetime, None));
    assert_eq!(read("iso8601"), (Family::Iso8601, None));
    assert_eq!(read("syslog"), (Family::Syslog, None));
    assert_eq!(read("access"), (Family::Access, None));
    assert_eq!(read("epoch"), (Family::Epoch, None));
    assert_eq!(
        read("datetime@start"),
        (Family::Datetime, Some(Place::Start))
    );
    assert_eq!(
        read("datetime@8"),
        (Family::Datetime, Some(Place::Column(8)))
    );
    assert_eq!(
        read("access@bracket"),
        (Family::Access, Some(Place::Bracket))
    );
    assert_eq!(read("epoch@1"), (Family::Epoch, Some(Place::Column(1))));
    assert_eq!(read("epoch@64"), (Family::Epoch, Some(Place::Column(64))));
    assert_eq!(read("epoch@08"), (Family::Epoch, Some(Place::Column(8))));
}

#[test]
fn a_wrong_time_format_is_refused_with_the_accepted_form() {
    const NO_FAMILY: &str = "names no family that liepa-log reads. The families are iso8601, \
                             datetime, syslog, access and epoch";
    const EMPTY_FAMILY: &str = "names no family. Write a family, or a family and a place, as in \
                                datetime or datetime@8. The families are iso8601, datetime, \
                                syslog, access and epoch";
    const BYTE_0: &str = "names byte 0. The start of the line is written datetime@start";
    const OVER_64: &str = "names a column over 64. A column is from 1 to 64, as in datetime@8";
    const NO_PLACE: &str = "names no place. A place is start, bracket or a column from 1 to 64, \
                            as in datetime@start, datetime@bracket or datetime@8";
    const TWO_AT: &str = "has more than one @. Write a family and one place, as in datetime@8";

    let cases = [
        // A family that is not one of the five.
        ("iso", NO_FAMILY),
        ("Datetime", NO_FAMILY),
        ("datetime ", NO_FAMILY),
        ("%Y-%m-%d %H:%M:%S", NO_FAMILY),
        ("nginx@start", NO_FAMILY),
        // An empty family.
        ("", EMPTY_FAMILY),
        ("@8", EMPTY_FAMILY),
        ("@start", EMPTY_FAMILY),
        // Byte 0 is the start.
        ("datetime@0", BYTE_0),
        ("datetime@00", BYTE_0),
        // A column over 64.
        ("datetime@65", OVER_64),
        ("datetime@256", OVER_64),
        ("datetime@99999999999999999999999999", OVER_64),
        // A place that is neither a number nor `start` nor `bracket`.
        ("datetime@", NO_PLACE),
        ("datetime@end", NO_PLACE),
        ("datetime@Start", NO_PLACE),
        ("datetime@column 8", NO_PLACE),
        ("datetime@-1", NO_PLACE),
        ("datetime@+8", NO_PLACE),
        ("datetime@8.5", NO_PLACE),
        ("datetime@ 8", NO_PLACE),
        ("datetime@[", NO_PLACE),
        // A second `@`.
        ("datetime@8@9", TWO_AT),
        ("datetime@@8", TWO_AT),
        ("datetime@start@", TWO_AT),
        ("@@", TWO_AT),
    ];
    for (text, why) in cases {
        let error = text.parse::<TimeFormat>().unwrap_err();
        assert!(matches!(error, Error::TimeFormat(_)), "{text:?}: {error:?}");
        assert_eq!(
            error.to_string(),
            format!("the time format {text:?} {why}"),
            "{text:?}"
        );
    }

    // The message names the family that was asked for.
    let error = "epoch@0".parse::<TimeFormat>().unwrap_err();
    assert_eq!(
        error.to_string(),
        "the time format \"epoch@0\" names byte 0. The start of the line is written epoch@start"
    );
}

#[test]
fn a_format_written_back_parses_to_the_same_format() {
    let mut places = vec![Place::Start, Place::Bracket];
    places.extend((1..=64).map(Place::Column));
    for family in Family::ALL {
        for &place in &places {
            let written = Format { family, place }.to_string();
            let read: TimeFormat = written.parse().unwrap();
            assert_eq!(
                read,
                TimeFormat::from(Format { family, place }),
                "{written}"
            );
            assert_eq!(read.to_string(), written);
            assert_eq!(format(&written), Format { family, place });
        }
        // A family alone is written back as it was given.
        let alone = TimeFormat {
            family,
            place: None,
        };
        assert_eq!(alone.to_string(), family.name());
        assert_eq!(given(family.name()), alone);
    }
    assert_eq!(format("datetime@start").to_string(), "datetime@start");
    assert_eq!(format("datetime@8").to_string(), "datetime@8");
    assert_eq!(format("access@bracket").to_string(), "access@bracket");

    // What detection found can be passed on as it is written.
    let detected = detect_log("level-first.log", None).unwrap().format.unwrap();
    assert_eq!(detected.to_string(), "datetime@6");
    let again = detect_log("level-first.log", Some(given(&detected.to_string()))).unwrap();
    assert_eq!(again.format, Some(detected));
}

// ------------------------------------------------------- the function of the pass

/// Where the timestamp of a line is and how long it is, by the function of the pass.
fn found(text: &str, line: &[u8]) -> Option<(usize, usize)> {
    find_timestamp(format(text), line).map(|(at, timestamp)| (at, timestamp.len))
}

#[test]
fn a_timestamp_at_the_start_is_found_only_there() {
    let at_start = "datetime@start";
    assert_eq!(
        found(at_start, b"2026-03-14 09:15:02 Started"),
        Some((0, 19))
    );
    assert_eq!(found(at_start, b"2026-03-14 09:15:02"), Some((0, 19)));
    // One byte off.
    assert_eq!(found(at_start, b" 2026-03-14 09:15:02 Started"), None);
    assert_eq!(found(at_start, b"026-03-14 09:15:02 Started"), None);
    // Too short.
    assert_eq!(found(at_start, b"2026-03-14 09:15:0"), None);
    assert_eq!(found(at_start, b""), None);
    // Another family is not looked for.
    assert_eq!(found(at_start, b"2026-03-14T09:15:02 Started"), None);
    assert_eq!(
        found("iso8601@start", b"2026-03-14T09:15:02Z x"),
        Some((0, 20))
    );
}

#[test]
fn a_timestamp_at_a_column_is_found_only_there() {
    let at_6 = "datetime@6";
    assert_eq!(
        found(at_6, b"INFO  2026-03-14 09:15:02.123 Started"),
        Some((6, 23))
    );
    assert_eq!(found(at_6, b"DEBUG 2026-03-14 09:15:02"), Some((6, 19)));
    // One byte off, to either side.
    assert_eq!(found(at_6, b"INFO 2026-03-14 09:15:02.123 Started"), None);
    assert_eq!(found(at_6, b"INFO   2026-03-14 09:15:02.123 Started"), None);
    assert_eq!(found("datetime@5", b"INFO  2026-03-14 09:15:02"), None);
    assert_eq!(found("datetime@7", b"INFO  2026-03-14 09:15:02"), None);
    // Too short: the line ends before the column, at it, and inside the timestamp.
    assert_eq!(found(at_6, b"INFO"), None);
    assert_eq!(found(at_6, b"INFO  "), None);
    assert_eq!(found(at_6, b"INFO  2026-03-14 09:15:0"), None);
    assert_eq!(found(at_6, b""), None);

    // The last column.
    let mut line = vec![b'x'; 64];
    line.extend_from_slice(b"1773479705640 text");
    assert_eq!(found("epoch@64", &line), Some((64, 13)));
    assert_eq!(found("epoch@63", &line), None);
}

#[test]
fn a_timestamp_after_the_first_bracket_is_found_only_there() {
    let bracket = "access@bracket";
    let line = br#"203.0.113.7 - - [14/Mar/2026:09:15:02 +0200] "GET / HTTP/1.1" 200 8214"#;
    assert_eq!(found(bracket, line), Some((17, 26)));
    assert_eq!(
        found(bracket, b"[14/Mar/2026:09:15:02 +0200]"),
        Some((1, 26))
    );
    // One byte off.
    assert_eq!(found(bracket, b"- [ 14/Mar/2026:09:15:02 +0200]"), None);
    assert_eq!(found(bracket, b"- [[14/Mar/2026:09:15:02 +0200]"), None);
    // Only the first `[` is looked at.
    assert_eq!(found(bracket, b"[x] [14/Mar/2026:09:15:02 +0200]"), None);
    // No `[` at all.
    assert_eq!(found(bracket, b"14/Mar/2026:09:15:02 +0200"), None);
    // Too short: the line ends with the `[`, and inside the timestamp.
    assert_eq!(found(bracket, b"203.0.113.7 - - ["), None);
    assert_eq!(
        found(bracket, b"203.0.113.7 - - [14/Mar/2026:09:15:02 +020"),
        None
    );
    assert_eq!(found(bracket, b""), None);

    // The first `[` is within the first 256 bytes: at byte 255 it counts, at 256 not.
    let mut line = vec![b'x'; 255];
    line.extend_from_slice(b"[14/Mar/2026:09:15:02 +0200]");
    assert_eq!(found(bracket, &line), Some((256, 26)));
    line.insert(0, b'x');
    assert_eq!(found(bracket, &line), None);
}
