//! The second question about a file: show me some of its lines.
//!
//! Lines are asked for by number or from the end. The index finds the place, so a line near
//! the end of a large file costs as much as line 1. The answer has limits, and it says what
//! it left out.

use std::fs::File;
use std::io::{Seek, SeekFrom};
use std::path::Path;

use serde::Serialize;

use crate::error::Error;
use crate::index::Index;
use crate::lines::{Line, LineReader};
use crate::store::{IndexOptions, Store, cannot_open};

/// How many lines an answer holds when the caller names no number.
pub const DEFAULT_LINES: u64 = 50;
/// The most lines that one answer holds.
pub const MAX_LINES: u64 = 1_000;
/// How many bytes the texts of one answer add up to at most, when the caller names no
/// limit.
pub const DEFAULT_MAX_BYTES: u64 = 8_192;
/// The highest limit a caller can name for the bytes of one answer.
pub const MAX_MAX_BYTES: u64 = 262_144;
/// The most characters of one line in an answer. A longer line is cut.
pub const LINE_CHARS: usize = 2_000;

/// How many bytes one character of a text needs at most. So many bytes for each character
/// of a line are looked at to make its text, and a line of 1 MB so costs the same as a
/// short one.
pub(crate) const CHAR_BYTES: usize = 4;

/// Which lines to read. Every option can be left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LinesOptions {
    /// The number of the first line, from 1. Without it and without `last`, the answer
    /// starts at line 1.
    pub start: Option<u64>,
    /// How many lines, from 1 to [`MAX_LINES`]. It is [`DEFAULT_LINES`] otherwise.
    pub count: Option<u64>,
    /// The last lines of the file: how many, from 1 to [`MAX_LINES`]. It does not go with
    /// `start` or `count`.
    pub last: Option<u64>,
    /// How many bytes the texts of the answer add up to at most, from 1 to
    /// [`MAX_MAX_BYTES`]. It is [`DEFAULT_MAX_BYTES`] otherwise.
    pub max_bytes: Option<u64>,
    /// The time format and the year, as for every question about a file. They choose the
    /// index and change no line.
    pub index: IndexOptions,
}

/// Some lines of a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LinesResult {
    /// The path of the file, as the caller wrote it.
    pub file: String,
    /// How many lines the file has.
    pub lines_in_file: u64,
    /// How many lines were asked for and exist.
    pub total: u64,
    /// How many lines are in this answer.
    pub returned: u64,
    /// Whether the answer holds fewer lines than `total`. Only the byte limit does that.
    pub truncated: bool,
    /// The number of the line after the last one in this answer: where to go on. It is
    /// left out when the answer ends with the last line of the file, and when it is empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_line: Option<u64>,
    /// The lines, in the order of the file.
    pub lines: Vec<TextLine>,
}

/// One line of an answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TextLine {
    /// The number of the line. The first line of a file is line 1.
    pub line: u64,
    /// Its text, without the line end. Invalid UTF-8 is replaced with U+FFFD, and a line
    /// over [`LINE_CHARS`] characters is cut.
    pub text: String,
    /// How many bytes of the line the text leaves out. It is left out itself when the
    /// line was not cut.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cut_bytes: Option<u64>,
}

/// Reads lines of a file by number, or from its end.
///
/// `path` is the path as the caller wrote it, and the answer names the file so. Lines that
/// do not exist are not an error: a start after the end gives no lines, and
/// `lines_in_file` says where the end is. The first line asked for is always in the
/// answer, whatever the byte limit is.
pub fn read_lines(
    store: &Store,
    path: &Path,
    options: &LinesOptions,
) -> Result<LinesResult, Error> {
    let asked = Asked::of(options)?;

    // This is where a changed file is noticed.
    let index = store.index(path, &options.index, || false)?;
    let lines_in_file = index.totals.lines;
    let (first, total) = match asked.lines {
        Which::Last(count) => (
            lines_in_file.saturating_sub(count) + 1,
            count.min(lines_in_file),
        ),
        Which::From(start, count) => (start, count.min((lines_in_file + 1).saturating_sub(start))),
    };

    let lines = if total > 0 {
        lines_from(path, &index, first, first + total - 1, asked.max_bytes)?
    } else {
        Vec::new()
    };

    let returned = lines.len() as u64;
    let next_line = lines
        .last()
        .map(|line| line.line + 1)
        .filter(|&next| next <= lines_in_file);
    Ok(LinesResult {
        file: path.display().to_string(),
        lines_in_file,
        total,
        returned,
        truncated: returned < total,
        next_line,
        lines,
    })
}

/// Reads the lines `first` to `last` of the file that `index` is the index of, as far as
/// `max_bytes` lets the texts add up. The first line is always returned.
///
/// Both lines exist: `first` is 1 or more and not after `last`, and `last` is a line that
/// the index counted. When the file holds fewer lines now, the error is
/// [`Error::Changed`].
pub(crate) fn lines_from(
    path: &Path,
    index: &Index,
    first: u64,
    last: u64,
    max_bytes: u64,
) -> Result<Vec<TextLine>, Error> {
    // The last checkpoint at or before the first line. Line 1 has one.
    let after = index
        .checkpoints
        .partition_point(|checkpoint| checkpoint.line <= first);
    let (offset, number) = match after.checked_sub(1) {
        Some(at) => (index.checkpoints[at].offset, index.checkpoints[at].line),
        None => (0, 1),
    };

    let mut file = File::open(path).map_err(|error| cannot_open(path, error))?;
    file.seek(SeekFrom::Start(offset))
        .map_err(|error| Error::Io(error).at(path))?;
    let mut reader = LineReader::at_line(&file, offset, number).up_to(index.file.size);

    let mut lines = Vec::new();
    let mut used = 0;
    loop {
        let Some(line) = reader.next_line().map_err(|error| error.at(path))? else {
            // The index counted more lines than the file holds now.
            return Err(Error::Changed(path.to_owned()));
        };
        if line.number < first {
            continue;
        }
        let text = text_of(&line);
        let bytes = text.text.len() as u64;
        // The first line is always returned.
        if !lines.is_empty() && used + bytes > max_bytes {
            break;
        }
        used += bytes;
        lines.push(text);
        if line.number == last {
            break;
        }
    }
    Ok(lines)
}

/// The value of an option that has limits, or its default when the caller named none. A
/// value outside the limits is an error, and never changed without a word.
pub(crate) fn limited(
    option: &'static str,
    value: Option<u64>,
    default: u64,
    min: u64,
    max: u64,
) -> Result<u64, Error> {
    match value {
        None => Ok(default),
        Some(value) if (min..=max).contains(&value) => Ok(value),
        Some(value) => Err(Error::OutOfRange {
            option,
            value,
            min,
            max,
        }),
    }
}

/// The options of a caller, checked and with the defaults filled in.
struct Asked {
    lines: Which,
    max_bytes: u64,
}

enum Which {
    /// From this line, this many.
    From(u64, u64),
    /// The last lines of the file, this many.
    Last(u64),
}

impl Asked {
    /// Checks the options. A value outside its limits is an error, and never changed
    /// without a word.
    fn of(options: &LinesOptions) -> Result<Asked, Error> {
        let lines = match options.last {
            Some(_) if options.start.is_some() => return Err(Error::LastWith("start")),
            Some(_) if options.count.is_some() => return Err(Error::LastWith("count")),
            Some(_) => Which::Last(limited("last", options.last, DEFAULT_LINES, 1, MAX_LINES)?),
            None => {
                if options.start == Some(0) {
                    return Err(Error::StartIsZero);
                }
                let count = limited("count", options.count, DEFAULT_LINES, 1, MAX_LINES)?;
                Which::From(options.start.unwrap_or(1), count)
            }
        };
        let max_bytes = limited(
            "max_bytes",
            options.max_bytes,
            DEFAULT_MAX_BYTES,
            1,
            MAX_MAX_BYTES,
        )?;
        Ok(Asked { lines, max_bytes })
    }
}

/// The text of a line, as an answer holds it.
fn text_of(line: &Line<'_>) -> TextLine {
    let (text, cut_bytes) = line_text(line.bytes, line.len, LINE_CHARS);
    TextLine {
        line: line.number,
        text,
        cut_bytes,
    }
}

/// The text of a line: at most `chars` characters, with invalid UTF-8 replaced. With it
/// comes the number of bytes of the line that the text leaves out, or nothing when the line
/// was not cut.
///
/// `bytes` are the first bytes of the line, as many as the caller has, and `len` is the
/// full length of the line. Only four bytes for each character are looked at: the first
/// 8,000 for the 2,000 characters of [`LINE_CHARS`]. A character that those bytes cut in
/// two is not an invalid one: it is left out.
pub(crate) fn line_text(bytes: &[u8], len: u64, chars: usize) -> (String, Option<u64>) {
    let head = &bytes[..bytes.len().min(CHAR_BYTES * chars)];
    let head_is_cut = (head.len() as u64) < len;

    let mut text = String::new();
    let mut chars_left = chars;
    // How many bytes of the line the text stands for.
    let mut stands_for = 0;
    let mut rest = head;
    while chars_left > 0 && !rest.is_empty() {
        let (valid, invalid) = match std::str::from_utf8(rest) {
            Ok(valid) => (valid, 0),
            Err(error) => {
                let (valid, after) = rest.split_at(error.valid_up_to());
                // No length means that the bytes end inside a character.
                let invalid = match error.error_len() {
                    Some(len) => len,
                    None if head_is_cut => 0,
                    None => after.len(),
                };
                // The bytes before the error are valid.
                (std::str::from_utf8(valid).unwrap_or_default(), invalid)
            }
        };

        let kept = match valid.char_indices().nth(chars_left) {
            Some((at, _)) => &valid[..at],
            None => valid,
        };
        text.push_str(kept);
        stands_for += kept.len();
        if kept.len() < valid.len() {
            break;
        }
        chars_left -= kept.chars().count();

        if invalid == 0 || chars_left == 0 {
            break;
        }
        text.push(char::REPLACEMENT_CHARACTER);
        chars_left -= 1;
        stands_for += invalid;
        rest = &rest[valid.len() + invalid..];
    }

    let cut_bytes = len - stands_for as u64;
    (text, (cut_bytes > 0).then_some(cut_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::LineEnd;

    /// The text of a line that the reader handed on whole.
    fn text(bytes: &[u8]) -> (String, Option<u64>) {
        text_with_len(bytes, bytes.len() as u64)
    }

    /// The text of a line of `len` bytes, of which the reader handed on the first ones.
    fn text_with_len(bytes: &[u8], len: u64) -> (String, Option<u64>) {
        let line = Line {
            number: 1,
            offset: 0,
            bytes,
            len,
            end: LineEnd::Lf,
        };
        let made = text_of(&line);
        assert_eq!(made.line, 1);
        (made.text, made.cut_bytes)
    }

    #[test]
    fn a_short_line_is_its_text() {
        assert_eq!(text(b""), (String::new(), None));
        assert_eq!(text(b"plain"), ("plain".into(), None));
        assert_eq!(text("ā un ž".as_bytes()), ("ā un ž".into(), None));
    }

    #[test]
    fn invalid_bytes_are_replaced_as_the_standard_library_does_it() {
        let cases: [&[u8]; 8] = [
            b"a\xFFb",
            b"\xFF",
            b"\xFF\xFE",
            b"end \xC4",
            b"\xE2\x82",
            b"\xE2\x82 mid \xF0\x9F\x98",
            b"\xC0\xAF overlong",
            b"\xED\xA0\x80 surrogate \xF4\x90\x80\x80",
        ];
        for bytes in cases {
            let expected = String::from_utf8_lossy(bytes).into_owned();
            assert_eq!(text(bytes), (expected, None), "{bytes:?}");
        }
        assert_eq!(text(b"a\xFFb").0, "a\u{FFFD}b");
        assert_eq!(text(b"end \xC4").0, "end \u{FFFD}");
    }

    #[test]
    fn a_line_is_cut_after_2_000_characters() {
        let exact = "ā".repeat(LINE_CHARS);
        assert_eq!(text(exact.as_bytes()), (exact.clone(), None));

        let one_more = format!("{exact}x");
        assert_eq!(text(one_more.as_bytes()), (exact.clone(), Some(1)));

        let long = "ā".repeat(3_000);
        assert_eq!(text(long.as_bytes()), (exact, Some(2_000)));

        // An invalid byte is one character.
        let mut bytes = vec![b'x'; 1_999];
        bytes.extend_from_slice(b"\xFF\xFFtail");
        let (made, cut) = text(&bytes);
        assert_eq!(made, format!("{}\u{FFFD}", "x".repeat(1_999)));
        assert_eq!(cut, Some(5));
    }

    #[test]
    fn a_character_that_the_8_000_bytes_cut_is_left_out() {
        // 1,999 characters of four bytes, one of three, and one of four that is cut after
        // its first byte.
        let mut line = "🙂".repeat(1_999);
        line.push('€');
        line.push_str("🙂🙂");
        let bytes = line.as_bytes();
        assert_eq!(bytes.len(), 8_007);
        let (made, cut) = text(bytes);
        assert_eq!(made, line[..7_999]);
        assert_eq!(made.chars().count(), 2_000);
        assert_eq!(cut, Some(8));

        // 8,000 bytes hold at least 2,000 characters, so the limit comes before the cut.
        let mut line = "x".repeat(7_998);
        line.push_str("🙂 and more");
        let (made, cut) = text(line.as_bytes());
        assert_eq!(made, "x".repeat(2_000));
        assert_eq!(cut, Some(line.len() as u64 - 2_000));

        let mut bytes = vec![0xFF; 1_000];
        bytes.extend("€".repeat(2_333).bytes());
        bytes.extend("🙂".bytes());
        assert_eq!(bytes.len(), 8_003);
        let (made, cut) = text(&bytes);
        let expected = format!("{}{}", "\u{FFFD}".repeat(1_000), "€".repeat(1_000));
        assert_eq!(made, expected);
        assert_eq!(cut, Some(8_003 - 1_000 - 3_000));

        // A line that ends inside a character, and is not cut, has an invalid end.
        let mut bytes = vec![b'x'; 100];
        bytes.extend_from_slice(&"🙂".as_bytes()[..2]);
        assert_eq!(text(&bytes), (format!("{}\u{FFFD}", "x".repeat(100)), None));
    }

    #[test]
    fn the_cut_bytes_count_what_the_reader_skipped() {
        // The reader handed on 10,000 bytes of a line of 5 MB.
        let bytes = vec![b'x'; 10_000];
        let (made, cut) = text_with_len(&bytes, 5_000_000);
        assert_eq!(made.len(), 2_000);
        assert_eq!(cut, Some(4_998_000));

        // Fewer than 2,000 characters in the 8,000 bytes cannot be: every character has at
        // most four bytes. A short head of a longer line is still counted right.
        let (made, cut) = text_with_len(b"abc", 10);
        assert_eq!((made.as_str(), cut), ("abc", Some(7)));
        // And a character that such a head cuts in two is left out, not replaced.
        let (made, cut) = text_with_len(b"abc\xF0\x9F", 10);
        assert_eq!((made.as_str(), cut), ("abc", Some(7)));
        let (made, cut) = text_with_len(b"abc\xFF", 10);
        assert_eq!((made.as_str(), cut), ("abc\u{FFFD}", Some(6)));
    }
}
