//! The line reader against a naive reference.
//!
//! The reference holds all bytes in memory and splits them at `\n`. The reader must agree
//! with it on every input: the numbers, the offsets, the bytes, the lengths and the line
//! ends.

use std::cell::Cell;
use std::fs::{self, File};
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::time::{Duration, Instant};

use liepa_log_core::{Error, LINE_BUFFER_BYTES, Line, LineEnd, LineReader};
use liepa_log_testgen::{Options, write_log};

const SIZES: [usize; 7] = [1, 2, 3, 7, 16, 64, 4_096];
const UTF8_MARK: &[u8] = b"\xEF\xBB\xBF";

// --------------------------------------------------------------- the reference

/// A line as a test keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    number: u64,
    offset: u64,
    bytes: Vec<u8>,
    len: u64,
    end: LineEnd,
}

impl Seen {
    fn of(line: Line<'_>) -> Seen {
        Seen {
            number: line.number,
            offset: line.offset,
            bytes: line.bytes.to_vec(),
            len: line.len,
            end: line.end,
        }
    }

    /// The line as a reader with a buffer of `buffer` bytes hands it on: the first part and
    /// the full length.
    fn cut(mut self, buffer: usize) -> Seen {
        self.bytes.truncate(buffer);
        self
    }
}

/// The naive reader: the lines of `data`, which starts at `offset` in its file with line
/// `number`. It knows no byte order mark.
fn reference_from(data: &[u8], mut offset: u64, mut number: u64) -> Vec<Seen> {
    let mut lines = Vec::new();
    let mut rest = data;
    while !rest.is_empty() {
        let (bytes, end, used) = match rest.iter().position(|&byte| byte == b'\n') {
            Some(at) if at > 0 && rest[at - 1] == b'\r' => (&rest[..at - 1], LineEnd::CrLf, at + 1),
            Some(at) => (&rest[..at], LineEnd::Lf, at + 1),
            None => (rest, LineEnd::None, rest.len()),
        };
        lines.push(Seen {
            number,
            offset,
            bytes: bytes.to_vec(),
            len: bytes.len() as u64,
            end,
        });
        number += 1;
        offset += used as u64;
        rest = &rest[used..];
    }
    lines
}

fn reference(data: &[u8]) -> Vec<Seen> {
    reference_from(data, 0, 1)
}

fn cut_all(lines: &[Seen], buffer: usize) -> Vec<Seen> {
    lines.iter().map(|line| line.clone().cut(buffer)).collect()
}

/// Every line the reader gives, or its error.
fn read_all<R: Read, S: FnMut() -> bool>(mut reader: LineReader<R, S>) -> Result<Vec<Seen>, Error> {
    let mut lines = Vec::new();
    while let Some(line) = reader.next_line()? {
        lines.push(Seen::of(line));
    }
    // The end stays the end.
    assert!(reader.next_line()?.is_none());
    Ok(lines)
}

fn read_bytes(data: &[u8], buffer: usize) -> Vec<Seen> {
    read_all(LineReader::new(data).buffer_size(buffer)).expect("bytes in memory give no error")
}

// ------------------------------------------------------------- made-up content

/// A number from a counter: the same counter gives the same number.
fn mix(counter: u64) -> u64 {
    let mut z = counter.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Made-up content of `lines` lines. The first 402 have every length from 0 to 200, once
/// with `\n` and once with `\r\n`. The lines after them have a length from the counter, one
/// in eight is empty, one in three ends with `\r\n`, and some have a `\r` in the middle or
/// as their last byte. The last line has a line end only with `last_line_end`.
fn made_up(lines: u64, seed: u64, last_line_end: bool) -> Vec<u8> {
    let mut data = Vec::new();
    for index in 0..lines {
        let number = mix(seed.wrapping_mul(1_000_003).wrapping_add(index));
        let (len, crlf) = if index < 402 {
            (index / 2, index % 2 == 1)
        } else if number.is_multiple_of(8) {
            (0, (number >> 8).is_multiple_of(3))
        } else {
            ((number >> 16) % 201, (number >> 8).is_multiple_of(3))
        };
        let start = data.len();
        for at in 0..len {
            // Printable ASCII: never a line end.
            data.push(b' ' + (mix(number.wrapping_add(at)) % 95) as u8);
        }
        let len = len as usize;
        if len > 2 && (number >> 32).is_multiple_of(5) {
            data[start + len / 2] = b'\r';
        }
        if len > 0 && (number >> 40).is_multiple_of(7) {
            data[start + len - 1] = b'\r';
        }
        if index + 1 < lines || last_line_end {
            data.extend_from_slice(if crlf { b"\r\n" } else { b"\n" });
        }
    }
    data
}

#[test]
fn made_up_content_reads_as_the_reference() {
    for last_line_end in [true, false] {
        let data = made_up(1_000, 1, last_line_end);
        let expect = reference(&data);
        assert_eq!(expect.len(), 1_000);
        assert!(expect.iter().any(|line| line.len == 0));
        assert!(expect.iter().any(|line| line.end == LineEnd::CrLf));
        assert!(expect.iter().any(|line| line.bytes.contains(&b'\r')));
        let last = if last_line_end {
            LineEnd::Lf
        } else {
            LineEnd::None
        };
        assert!(
            matches!(expect.last(), Some(line) if line.end == last || line.end == LineEnd::CrLf)
        );

        for buffer in SIZES {
            // With a buffer shorter than a line, the bytes are the first part and the
            // length is full.
            assert_eq!(
                read_bytes(&data, buffer),
                cut_all(&expect, buffer),
                "buffer {buffer}, last line end {last_line_end}"
            );
        }
        assert_eq!(read_bytes(&data, LINE_BUFFER_BYTES), expect);
    }
}

#[test]
fn a_short_buffer_gives_the_first_part_and_the_full_length() {
    let data = made_up(1_000, 1, true);
    let lines = read_bytes(&data, 64);
    let long: Vec<&Seen> = lines.iter().filter(|line| line.len > 64).collect();
    assert!(long.len() > 100);
    assert!(long.iter().all(|line| line.bytes.len() == 64));
    assert!(
        lines
            .iter()
            .any(|line| line.len == 64 && line.bytes.len() == 64)
    );
}

#[test]
fn starting_at_a_known_line_gives_the_same_rest() {
    let data = made_up(450, 2, false);
    let expect = reference(&data);
    for buffer in [16, 4_096] {
        for (index, line) in expect.iter().enumerate() {
            let mut source = Cursor::new(&data);
            source.seek(SeekFrom::Start(line.offset)).unwrap();
            let reader = LineReader::at_line(source, line.offset, line.number).buffer_size(buffer);
            assert_eq!(
                read_all(reader).unwrap(),
                cut_all(&expect[index..], buffer),
                "from line {}, buffer {buffer}",
                line.number
            );
        }
    }
}

#[test]
fn reading_up_to_an_offset_gives_the_lines_before_it() {
    let data = made_up(60, 3, true);
    for buffer in [1, 7, 64, LINE_BUFFER_BYTES] {
        for offset in 0..=data.len() {
            let reader = LineReader::new(&data[..])
                .buffer_size(buffer)
                .up_to(offset as u64);
            assert_eq!(
                read_all(reader).unwrap(),
                cut_all(&reference(&data[..offset]), buffer),
                "up to {offset}, buffer {buffer}"
            );
        }
    }
}

#[test]
fn reading_from_a_line_up_to_an_offset() {
    let data = made_up(60, 4, true);
    let expect = reference(&data);
    let from = &expect[20];
    for offset in from.offset as usize..=data.len() {
        let mut source = Cursor::new(&data);
        source.seek(SeekFrom::Start(from.offset)).unwrap();
        let reader = LineReader::at_line(source, from.offset, from.number)
            .buffer_size(16)
            .up_to(offset as u64);
        let rest = &data[from.offset as usize..offset];
        assert_eq!(
            read_all(reader).unwrap(),
            cut_all(&reference_from(rest, from.offset, from.number), 16),
            "up to {offset}"
        );
    }
    // An offset before the first line gives nothing.
    let reader = LineReader::at_line(&data[from.offset as usize..], from.offset, from.number)
        .up_to(from.offset - 1);
    assert_eq!(read_all(reader).unwrap(), []);
}

// ---------------------------------------------------------------- small inputs

fn seen(number: u64, offset: u64, bytes: &[u8], end: LineEnd) -> Seen {
    Seen {
        number,
        offset,
        bytes: bytes.to_vec(),
        len: bytes.len() as u64,
        end,
    }
}

#[test]
fn small_inputs() {
    use LineEnd::{CrLf, Lf, None};
    let cases: [(&[u8], Vec<Seen>); 14] = [
        (b"", vec![]),
        (b"\n", vec![seen(1, 0, b"", Lf)]),
        (b"a", vec![seen(1, 0, b"a", None)]),
        (b"a\n", vec![seen(1, 0, b"a", Lf)]),
        (b"a\nb", vec![seen(1, 0, b"a", Lf), seen(2, 2, b"b", None)]),
        (b"\r\n", vec![seen(1, 0, b"", CrLf)]),
        (b"a\r", vec![seen(1, 0, b"a\r", None)]),
        (b"\r", vec![seen(1, 0, b"\r", None)]),
        (b"\n\n", vec![seen(1, 0, b"", Lf), seen(2, 1, b"", Lf)]),
        (
            b"a\r\r\nb\rc\n",
            vec![seen(1, 0, b"a\r", CrLf), seen(2, 4, b"b\rc", Lf)],
        ),
        // The UTF-8 mark alone, the mark and one line, and bytes that only start like it.
        (b"\xEF\xBB\xBF", vec![]),
        (b"\xEF\xBB\xBFa\n", vec![seen(1, 3, b"a", Lf)]),
        (
            b"\xEF\xBB\xBFab\r\ncd",
            vec![seen(1, 3, b"ab", CrLf), seen(2, 7, b"cd", None)],
        ),
        (
            b"\xEF\xBB\n\xEF",
            vec![seen(1, 0, b"\xEF\xBB", Lf), seen(2, 3, b"\xEF", None)],
        ),
    ];
    for (input, expect) in &cases {
        for buffer in [1, 2, 3, 4, LINE_BUFFER_BYTES] {
            let expect = cut_all(expect, buffer);
            assert_eq!(
                read_bytes(input, buffer),
                expect,
                "{input:?}, buffer {buffer}"
            );
            let slow = LineReader::new(OneByte(input)).buffer_size(buffer);
            assert_eq!(
                read_all(slow).unwrap(),
                expect,
                "{input:?}, buffer {buffer}"
            );
        }
    }
}

#[test]
fn the_utf8_mark_counts_only_at_byte_0() {
    // In the middle of a file the three bytes are bytes of a line.
    let data = b"a\n\xEF\xBB\xBFb\n";
    assert_eq!(
        read_bytes(data, 16),
        [
            seen(1, 0, b"a", LineEnd::Lf),
            seen(2, 2, b"\xEF\xBB\xBFb", LineEnd::Lf)
        ]
    );
    let reader = LineReader::at_line(&data[2..], 2, 2);
    assert_eq!(
        read_all(reader).unwrap(),
        [seen(2, 2, b"\xEF\xBB\xBFb", LineEnd::Lf)]
    );
}

#[test]
fn utf16_is_refused_in_both_byte_orders() {
    let little: &[u8] = b"\xFF\xFEa\x00\n\x00";
    let big: &[u8] = b"\xFE\xFF\x00a\x00\n";
    let marks: [&[u8]; 2] = [b"\xFF\xFE", b"\xFE\xFF"];
    for input in [little, big, marks[0], marks[1]] {
        for buffer in [1, 2, 16, LINE_BUFFER_BYTES] {
            let error = read_all(LineReader::new(input).buffer_size(buffer)).unwrap_err();
            assert!(matches!(error, Error::Utf16), "{input:?}: {error:?}");
            assert_eq!(
                error.to_string(),
                "the file is UTF-16. liepa-log reads UTF-8. Convert the file to UTF-8 first"
            );
        }
    }
    // One of the two bytes is no mark.
    assert_eq!(
        read_bytes(b"\xFF", 16),
        [seen(1, 0, b"\xFF", LineEnd::None)]
    );
    assert_eq!(
        read_bytes(b"\xFE\n", 16),
        [seen(1, 0, b"\xFE", LineEnd::Lf)]
    );
}

// ------------------------------------------------------- stopping and slow reads

#[test]
fn a_stop_on_the_third_call_ends_with_the_stop_error() {
    let data = made_up(200, 5, true);
    let asked = Cell::new(0);
    let mut reader = LineReader::new(&data[..]).buffer_size(64).stop_when(|| {
        asked.set(asked.get() + 1);
        asked.get() == 3
    });
    let error = loop {
        match reader.next_line() {
            Ok(Some(_)) => {}
            Ok(None) => panic!("the reader came to the end"),
            Err(error) => break error,
        }
    };
    assert!(matches!(error, Error::Stopped), "{error:?}");
    assert_eq!(error.to_string(), "the pass was stopped");
    assert_eq!(asked.get(), 3);
}

#[test]
fn a_function_that_never_stops_is_asked_once_for_each_read() {
    // No line is longer than the buffer, so every read goes into the buffer.
    let data = made_up(400, 5, true);
    let asked = Cell::new(0u64);
    let reads = Cell::new(0u64);
    let source = Counted(&data, &reads);
    let reader = LineReader::new(source).buffer_size(256).stop_when(|| {
        asked.set(asked.get() + 1);
        false
    });
    assert_eq!(read_all(reader).unwrap(), reference(&data));
    assert!(reads.get() > 100);
    assert_eq!(asked.get(), reads.get());
}

/// Counts the calls of `read`.
struct Counted<'a>(&'a [u8], &'a Cell<u64>);

impl Read for Counted<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.1.set(self.1.get() + 1);
        self.0.read(buf)
    }
}

/// Returns one byte for each call.
struct OneByte<'a>(&'a [u8]);

impl Read for OneByte<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let most = buf.len().min(1);
        self.0.read(&mut buf[..most])
    }
}

/// Returns `Interrupted` on every second call, starting with the first.
struct Interrupted<'a> {
    data: &'a [u8],
    calls: u64,
}

impl Read for Interrupted<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.calls += 1;
        if self.calls % 2 == 1 {
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.data.read(buf)
    }
}

#[test]
fn one_byte_at_a_time_gives_the_same_lines() {
    let mut data = UTF8_MARK.to_vec();
    data.extend(made_up(500, 6, false));
    let expect = reference_from(&data[3..], 3, 1);
    for buffer in [1, 7, 64, 4_096, LINE_BUFFER_BYTES] {
        let reader = LineReader::new(OneByte(&data)).buffer_size(buffer);
        assert_eq!(
            read_all(reader).unwrap(),
            cut_all(&expect, buffer),
            "buffer {buffer}"
        );
    }
}

#[test]
fn interrupted_reads_give_the_same_lines() {
    let data = made_up(500, 7, true);
    let expect = reference(&data);
    for buffer in [1, 7, 64, 4_096, LINE_BUFFER_BYTES] {
        let source = Interrupted {
            data: &data,
            calls: 0,
        };
        let reader = LineReader::new(source).buffer_size(buffer);
        assert_eq!(
            read_all(reader).unwrap(),
            cut_all(&expect, buffer),
            "buffer {buffer}"
        );
    }
}

#[test]
fn an_error_of_the_source_is_handed_on() {
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("the disk is gone"))
        }
    }
    let error = read_all(LineReader::new(Broken)).unwrap_err();
    assert!(matches!(error, Error::Io(_)), "{error:?}");
    assert_eq!(error.to_string(), "cannot read the file: the disk is gone");
}

// ------------------------------------------------------------------ long lines

#[test]
fn a_line_over_1_mb_is_handed_on_as_its_first_part() {
    let mb = LINE_BUFFER_BYTES;
    // Lines of these lengths, each a run of one letter, with a short line between them.
    let lengths = [
        mb - 1,
        mb,
        mb + 1,
        2 * mb + 500_000,
        mb,
        mb + 70_000,
        mb - 1,
    ];
    let ends: [&[u8]; 7] = [b"\n", b"\n", b"\r\n", b"\n", b"\r\n", b"\r\n", b"\r\n"];
    let mut data = Vec::new();
    for (index, (len, end)) in lengths.iter().zip(ends).enumerate() {
        data.extend(std::iter::repeat_n(b'a' + index as u8, *len));
        data.extend_from_slice(end);
        data.extend_from_slice(b"short\n");
    }
    // The last line is long and has no line end.
    data.extend(std::iter::repeat_n(b'z', mb + 3));

    let expect = cut_all(&reference(&data), mb);
    let lines = read_bytes(&data, mb);
    assert_eq!(lines.len(), 15);
    // Compared field by field: a difference would print megabytes.
    for (line, expect) in lines.iter().zip(&expect) {
        let number = expect.number;
        assert_eq!(line.number, number);
        assert_eq!(line.offset, expect.offset, "line {number}");
        assert_eq!(line.len, expect.len, "line {number}");
        assert_eq!(line.end, expect.end, "line {number}");
        assert!(
            line.bytes == expect.bytes,
            "line {number}: the bytes differ"
        );
        assert!(line.bytes.len() <= mb, "line {number}");
    }
    assert_eq!(lines[6].len, 2 * mb as u64 + 500_000);
    assert_eq!(lines[6].bytes.len(), mb);
    assert_eq!(lines[14].len, mb as u64 + 3);
    assert_eq!(lines[14].end, LineEnd::None);
}

// ------------------------------------------------------ the files of testdata/

/// The bytes of a file of `testdata/`, or nothing when it is not there yet.
fn testdata(name: &str) -> Option<Vec<u8>> {
    let path = format!("{}/../testdata/{name}", env!("CARGO_MANIFEST_DIR"));
    match fs::read(&path) {
        Ok(data) => Some(data),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            eprintln!("skipped: {path} is not there");
            None
        }
        Err(error) => panic!("{path}: {error}"),
    }
}

/// The value of a key in a facts file.
fn fact(facts: &[u8], key: &str) -> String {
    let text = std::str::from_utf8(facts).expect("a facts file is UTF-8");
    text.lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(": "))
        .unwrap_or_else(|| panic!("no {key} in the facts"))
        .to_owned()
}

fn number(facts: &[u8], key: &str) -> usize {
    fact(facts, key).parse().expect("a number")
}

/// Reads a file of `testdata/` through the reader, from the disk.
fn read_testdata(name: &str, buffer: usize) -> Result<Vec<Seen>, Error> {
    let path = format!("{}/../testdata/{name}", env!("CARGO_MANIFEST_DIR"));
    read_all(LineReader::new(File::open(path).unwrap()).buffer_size(buffer))
}

#[test]
fn crlf_log_has_its_lines_and_no_carriage_return() {
    let (Some(data), Some(facts)) = (testdata("crlf.log"), testdata("crlf.facts.txt")) else {
        return;
    };
    for buffer in [64, LINE_BUFFER_BYTES] {
        let lines = read_testdata("crlf.log", buffer).unwrap();
        assert_eq!(lines, cut_all(&reference(&data), buffer));
        assert_eq!(lines.len(), number(&facts, "lines"));
        let crlf = lines.iter().filter(|line| line.end == LineEnd::CrLf);
        assert_eq!(crlf.count(), number(&facts, "crlf_lines"));
        assert!(lines.iter().all(|line| !line.bytes.contains(&b'\r')));
    }
    let lines = read_testdata("crlf.log", LINE_BUFFER_BYTES).unwrap();
    assert!(
        lines[0]
            .bytes
            .starts_with(fact(&facts, "first_time").as_bytes())
    );
    let last = lines.last().unwrap();
    assert!(last.bytes.starts_with(fact(&facts, "last_time").as_bytes()));
    assert_eq!(last.offset + last.len + 2, data.len() as u64);
}

#[test]
fn no_newline_log_has_a_last_line_with_no_line_end() {
    let (Some(data), Some(facts)) = (testdata("no-newline.log"), testdata("no-newline.facts.txt"))
    else {
        return;
    };
    assert_eq!(fact(&facts, "ends_with_line_end"), "no");
    for buffer in [64, LINE_BUFFER_BYTES] {
        let lines = read_testdata("no-newline.log", buffer).unwrap();
        assert_eq!(lines, cut_all(&reference(&data), buffer));
        assert_eq!(lines.len(), number(&facts, "lines"));
        let (last, before) = lines.split_last().unwrap();
        assert_eq!(last.end, LineEnd::None);
        assert!(before.iter().all(|line| line.end == LineEnd::Lf));
    }
    let lines = read_testdata("no-newline.log", LINE_BUFFER_BYTES).unwrap();
    let last = lines.last().unwrap();
    assert!(last.bytes.starts_with(fact(&facts, "last_time").as_bytes()));
    assert_eq!(last.offset + last.len, data.len() as u64);
}

#[test]
fn bom_log_starts_line_1_after_the_mark() {
    let (Some(data), Some(facts)) = (testdata("bom.log"), testdata("bom.facts.txt")) else {
        return;
    };
    assert_eq!(fact(&facts, "byte_order_mark"), "utf-8");
    assert!(data.starts_with(UTF8_MARK));
    for buffer in [1, 64, LINE_BUFFER_BYTES] {
        let lines = read_testdata("bom.log", buffer).unwrap();
        assert_eq!(lines, cut_all(&reference_from(&data[3..], 3, 1), buffer));
        assert_eq!(lines.len(), number(&facts, "lines"));
        assert_eq!((lines[0].number, lines[0].offset), (1, 3));
        assert!(lines.iter().all(|line| line.end == LineEnd::Lf));
    }
    let lines = read_testdata("bom.log", LINE_BUFFER_BYTES).unwrap();
    assert!(
        lines[0]
            .bytes
            .starts_with(fact(&facts, "first_time").as_bytes())
    );
}

#[test]
fn utf16_log_is_refused() {
    let (Some(_), Some(facts)) = (testdata("utf16.log"), testdata("utf16.facts.txt")) else {
        return;
    };
    assert_eq!(fact(&facts, "refused"), "utf-16");
    let error = read_testdata("utf16.log", LINE_BUFFER_BYTES).unwrap_err();
    assert!(matches!(error, Error::Utf16), "{error:?}");
}

// ------------------------------------------------------------- a generated log

#[test]
fn a_generated_log_of_4_mb_has_the_lines_of_its_facts() {
    let mut data = Vec::new();
    let options = Options {
        size: 4 * 1024 * 1024,
        seed: 11,
    };
    let facts = write_log(&options, &mut data).unwrap();
    assert_eq!(data.len() as u64, facts.bytes);
    let expect = reference(&data);

    for buffer in [4_096, LINE_BUFFER_BYTES] {
        let lines = read_bytes(&data, buffer);
        assert_eq!(lines.len() as u64, facts.lines, "buffer {buffer}");
        let longest = lines.iter().map(|line| line.len).max();
        assert_eq!(longest, Some(facts.longest_line_bytes), "buffer {buffer}");
        // The offset of every line is where the reference puts it, and the rest too.
        assert!(
            lines == expect,
            "buffer {buffer}: the lines differ from the reference"
        );
    }
}

// ------------------------------------------------------------------- the speed

/// The value of a key with a number in a facts file of the generator.
fn json_number(json: &str, key: &str) -> u64 {
    let after = json
        .split_once(&format!("\"{key}\":"))
        .unwrap_or_else(|| panic!("no {key} in the facts"))
        .1
        .trim_start();
    let digits = after.split(|c: char| !c.is_ascii_digit()).next().unwrap();
    digits.parse().expect("a number")
}

/// Reads `target/bench/gen-1gb.log` five times and prints the seconds, to stand beside
/// variant B of `docs/scan-benchmark.md`. As there, the reader counts the lines and keeps
/// the longest, and passes that are not timed come first.
#[test]
#[ignore = "reads the 1 GB file of the benchmark"]
fn speed_on_the_1_gb_file() {
    let path = format!("{}/../target/bench/gen-1gb.log", env!("CARGO_MANIFEST_DIR"));
    let (Ok(_), Ok(facts)) = (
        fs::metadata(&path),
        fs::read_to_string(format!("{path}.facts.json")),
    ) else {
        println!("skipped: {path} or its facts file is not there");
        return;
    };
    let bytes = json_number(&facts, "bytes");
    let lines = json_number(&facts, "lines");
    let longest = json_number(&facts, "longest_line_bytes");

    // The first seconds of work after a pause are slower: two seconds of plain reads.
    let warm = Instant::now();
    let mut buf = vec![0u8; LINE_BUFFER_BYTES];
    while warm.elapsed() < Duration::from_secs(2) {
        let mut file = File::open(&path).unwrap();
        while file.read(&mut buf).unwrap() > 0 {}
    }

    let mut seconds = Vec::new();
    for run in 1..=5 {
        let start = Instant::now();
        let mut reader = LineReader::new(File::open(&path).unwrap());
        let (mut seen_lines, mut seen_longest, mut seen_bytes) = (0u64, 0u64, 0u64);
        while let Some(line) = reader.next_line().unwrap() {
            seen_lines += 1;
            seen_longest = seen_longest.max(line.len);
            seen_bytes = line.offset + line.len + u64::from(line.end != LineEnd::None);
        }
        let elapsed = start.elapsed().as_secs_f64();
        println!("run {run}: {elapsed:.4} s");
        assert_eq!(
            (seen_lines, seen_longest, seen_bytes),
            (lines, longest, bytes)
        );
        seconds.push(elapsed);
    }
    seconds.sort_by(f64::total_cmp);
    println!(
        "minimum {:.4} s, median {:.4} s, {lines} lines",
        seconds[0], seconds[2]
    );
}
