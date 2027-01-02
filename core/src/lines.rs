//! The line reader: the lines of a file, each with its number and its offset.
//!
//! Everything the core does with a file starts here. The reader knows nothing of
//! timestamps. It reads through one buffer that never grows, and it allocates nothing for a
//! line.

use std::io::{self, Read};

use memchr::memchr;

use crate::error::Error;

/// The size of the buffer in bytes, and with it the longest line that is handed on whole.
pub const LINE_BUFFER_BYTES: usize = 1024 * 1024;

/// The room behind the lines for bytes that were read and belong to no line yet: the first
/// three bytes of a file, and what is read while the rest of a long line is skipped.
const HELD_BYTES: usize = 64 * 1024;

pub(crate) const UTF8_MARK: [u8; 3] = [0xEF, 0xBB, 0xBF];
pub(crate) const UTF16_MARKS: [[u8; 2]; 2] = [[0xFF, 0xFE], [0xFE, 0xFF]];

/// How a line ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnd {
    /// With nothing: the last line of a file, or a line that was cut where the reading ends.
    None,
    /// With `\n`.
    Lf,
    /// With `\r\n`.
    CrLf,
}

impl LineEnd {
    /// The bytes of the line end.
    pub(crate) fn width(self) -> u64 {
        match self {
            LineEnd::None => 0,
            LineEnd::Lf => 1,
            LineEnd::CrLf => 2,
        }
    }
}

/// One line of a file. It borrows its bytes from the buffer of the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line<'a> {
    /// The number of the line. The first line of a file is line 1.
    pub number: u64,
    /// The offset of its first byte in the file.
    pub offset: u64,
    /// Its bytes, without the line end and without a `\r` before the `\n`. For a line that
    /// is longer than the buffer, these are only its first bytes, as many as the buffer
    /// holds.
    pub bytes: &'a [u8],
    /// Its full length in bytes, without the line end. It is larger than `bytes.len()` only
    /// for a line that is longer than the buffer.
    pub len: u64,
    /// How it ended.
    pub end: LineEnd,
}

/// Counts the bytes that are read from a source.
pub(crate) struct Counted<R> {
    source: R,
    /// How many bytes the source gave so far.
    pub(crate) bytes: u64,
}

impl<R> Counted<R> {
    /// A source of which no byte was read yet.
    pub(crate) fn new(source: R) -> Counted<R> {
        Counted { source, bytes: 0 }
    }
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.source.read(buf)?;
        self.bytes += read as u64;
        Ok(read)
    }
}

/// A line that was found in the buffer, before it is handed on.
struct Found {
    /// How many bytes are handed on, from the start of the line in the buffer.
    given: usize,
    /// The full length of the line, without the line end.
    len: u64,
    end: LineEnd,
    /// Where the next line starts in the buffer.
    next: usize,
}

/// Reads the lines of a file through one buffer.
///
/// A line ends at `\n`. A `\r` before the `\n` is not part of the line, and a `\r` alone
/// ends nothing. The last line counts when it has no line end.
///
/// The reader is a pull: [`next_line`](LineReader::next_line) gives one line for each call.
/// A caller that wants every line calls it until the end, and a caller that wants a few
/// lines stops calling.
///
/// After an error the reader gives no more lines that can be trusted.
pub struct LineReader<R, S = fn() -> bool> {
    source: R,
    stop: S,
    /// How many bytes the source may still give. This is how the reading stops at an
    /// offset.
    left: u64,
    /// The source gave its last byte.
    done: bool,
    /// The first read is still to come, and it starts at byte 0 of the file.
    at_byte_0: bool,
    /// How many bytes of the buffer are for lines. The bytes behind them are the room for
    /// held bytes.
    size: usize,
    /// One allocation, made at the first read and never changed after it.
    buf: Box<[u8]>,
    /// Where the next line starts in the buffer.
    start: usize,
    /// The end of the bytes that were read into the part for lines.
    end: usize,
    /// The held bytes, in the room behind the lines: read from the source, and in no line
    /// yet.
    held_from: usize,
    held_to: usize,
    /// The offset in the file of the next line.
    offset: u64,
    /// The number of the next line.
    number: u64,
}

fn never() -> bool {
    false
}

impl<R: Read> LineReader<R> {
    /// A reader that starts at byte 0 of the file, with line 1.
    ///
    /// It looks for a byte order mark there. The three bytes of UTF-8 are skipped, so line 1
    /// starts at offset 3. The two bytes of UTF-16, in either order, are
    /// [`Error::Utf16`].
    pub fn new(source: R) -> Self {
        Self::at_line(source, 0, 1)
    }

    /// A reader that starts at a known line: `source` stands at `offset`, the first byte of
    /// line `number`. The caller seeks there first. This is how a checkpoint is used.
    ///
    /// Only at offset 0 the reader looks for a byte order mark.
    pub fn at_line(source: R, offset: u64, number: u64) -> Self {
        LineReader {
            source,
            stop: never,
            left: u64::MAX,
            done: false,
            at_byte_0: offset == 0,
            size: LINE_BUFFER_BYTES,
            buf: Box::default(),
            start: 0,
            end: 0,
            held_from: 0,
            held_to: 0,
            offset,
            number,
        }
    }
}

impl<R: Read, S: FnMut() -> bool> LineReader<R, S> {
    /// Sets the size of the buffer, which is [`LINE_BUFFER_BYTES`] otherwise. A test makes
    /// it smaller. Call it before the first line is read.
    ///
    /// # Panics
    ///
    /// When `bytes` is 0, or when a line was read already.
    pub fn buffer_size(mut self, bytes: usize) -> Self {
        assert!(bytes > 0, "a buffer holds at least one byte");
        assert!(self.buf.is_empty(), "the buffer is in use");
        self.size = bytes;
        self
    }

    /// Reads up to `offset` in the file and no further, even when the file has more. A line
    /// that is cut by that offset is handed on as a last line with no line end.
    pub fn up_to(mut self, offset: u64) -> Self {
        self.left = offset.saturating_sub(self.offset);
        self
    }

    /// Sets the function that is asked whether to stop. It is asked once before each read
    /// of the source. When it says yes, the reader ends with [`Error::Stopped`].
    pub fn stop_when<T: FnMut() -> bool>(self, stop: T) -> LineReader<R, T> {
        LineReader {
            source: self.source,
            stop,
            left: self.left,
            done: self.done,
            at_byte_0: self.at_byte_0,
            size: self.size,
            buf: self.buf,
            start: self.start,
            end: self.end,
            held_from: self.held_from,
            held_to: self.held_to,
            offset: self.offset,
            number: self.number,
        }
    }

    /// The next line, or nothing at the end.
    ///
    /// The line borrows the buffer, so it is used before the next call.
    ///
    /// This is compiled into the loop of every caller, whatever the source and the stop
    /// function are. Left to the compiler, the pass of the index called it for every line,
    /// and a pass over 1 GB took 0.15 seconds longer.
    #[inline(always)]
    pub fn next_line(&mut self) -> Result<Option<Line<'_>>, Error> {
        let found = match memchr(b'\n', &self.buf[self.start..self.end]) {
            Some(at) => self.ended_at(self.start + at),
            None => match self.read_on()? {
                Some(found) => found,
                None => return Ok(None),
            },
        };
        let from = self.start;
        let (number, offset) = (self.number, self.offset);
        self.start = found.next;
        self.number += 1;
        self.offset += found.len + found.end.width();
        Ok(Some(Line {
            number,
            offset,
            bytes: &self.buf[from..from + found.given],
            len: found.len,
            end: found.end,
        }))
    }

    /// The line from `self.start` to the `\n` at `at`.
    #[inline(always)]
    fn ended_at(&self, at: usize) -> Found {
        let crlf = at > self.start && self.buf[at - 1] == b'\r';
        let given = at - self.start - usize::from(crlf);
        Found {
            given,
            len: given as u64,
            end: if crlf { LineEnd::CrLf } else { LineEnd::Lf },
            next: at + 1,
        }
    }

    /// The bytes from `self.start` on hold no line end: reads until they do, or until the
    /// end.
    #[cold]
    fn read_on(&mut self) -> Result<Option<Found>, Error> {
        if self.buf.is_empty() {
            self.buf = vec![0; self.size + HELD_BYTES].into_boxed_slice();
        }
        if self.at_byte_0 {
            self.at_byte_0 = false;
            self.look_for_mark()?;
        }
        // A line that crosses the end of the buffer is not read twice: its first part moves
        // to the start, and the next read fills in behind it.
        self.buf.copy_within(self.start..self.end, 0);
        self.end -= self.start;
        self.start = 0;
        loop {
            if self.end == self.size {
                return self.long_line().map(Some);
            }
            let from = self.end;
            let read = self.read(from, self.size)?;
            if read == 0 {
                // The last line has no line end.
                return Ok((from > 0).then_some(Found {
                    given: from,
                    len: from as u64,
                    end: LineEnd::None,
                    next: from,
                }));
            }
            self.end = from + read;
            // The part before `from` holds no line end, so only the new bytes can.
            if let Some(at) = memchr(b'\n', &self.buf[from..self.end]) {
                return Ok(Some(self.ended_at(from + at)));
            }
        }
    }

    /// The part for lines is full and holds no line end: the line is longer than the buffer,
    /// or as long as the buffer with its line end still to come. The buffer keeps the first
    /// part. The rest is read into the room for held bytes, counted and not kept.
    fn long_line(&mut self) -> Result<Found, Error> {
        let size = self.size;
        let mut beyond: u64 = 0;
        // The byte before the one that is looked at next.
        let mut last = self.buf[size - 1];
        let ended = loop {
            if self.held_from == self.held_to {
                let read = self.read_new(size, self.buf.len())?;
                if read == 0 {
                    break false;
                }
                self.held_from = size;
                self.held_to = size + read;
            }
            let held = &self.buf[self.held_from..self.held_to];
            match memchr(b'\n', held) {
                Some(at) => {
                    if at > 0 {
                        last = held[at - 1];
                    }
                    beyond += at as u64;
                    self.held_from += at + 1;
                    break true;
                }
                None => {
                    last = held[held.len() - 1];
                    beyond += held.len() as u64;
                    self.held_from = self.held_to;
                }
            }
        };
        let end = match (ended, last) {
            (false, _) => LineEnd::None,
            (true, b'\r') => LineEnd::CrLf,
            (true, _) => LineEnd::Lf,
        };
        let len = size as u64 + beyond - u64::from(end == LineEnd::CrLf);
        Ok(Found {
            // One byte less than the buffer when its last byte was the `\r` of the line end.
            given: len.min(size as u64) as usize,
            len,
            end,
            next: size,
        })
    }

    /// Reads the first three bytes of the file and looks for a byte order mark. Bytes that
    /// are no mark are held for the first line.
    fn look_for_mark(&mut self) -> Result<(), Error> {
        let from = self.size;
        let mut to = from;
        while to < from + UTF8_MARK.len() {
            let read = self.read_new(to, from + UTF8_MARK.len())?;
            if read == 0 {
                break;
            }
            to += read;
        }
        let head = &self.buf[from..to];
        if head == UTF8_MARK {
            self.offset += UTF8_MARK.len() as u64;
        } else if UTF16_MARKS.iter().any(|mark| head.starts_with(mark)) {
            return Err(Error::Utf16);
        } else {
            self.held_from = from;
            self.held_to = to;
        }
        Ok(())
    }

    /// Fills some of `buf[from..to]`, with held bytes first and with new bytes when none is
    /// held. Returns how many. Zero is the end.
    fn read(&mut self, from: usize, to: usize) -> Result<usize, Error> {
        if self.held_from == self.held_to {
            return self.read_new(from, to);
        }
        let count = (to - from).min(self.held_to - self.held_from);
        self.buf
            .copy_within(self.held_from..self.held_from + count, from);
        self.held_from += count;
        Ok(count)
    }

    /// Reads from the source into `buf[from..to]`, and never past the offset where the
    /// reading ends. Returns how many bytes. Zero is the end: a short read is not.
    fn read_new(&mut self, from: usize, to: usize) -> Result<usize, Error> {
        debug_assert!(from < to);
        let most = usize::try_from(self.left).map_or(to - from, |left| left.min(to - from));
        if self.done || most == 0 {
            self.done = true;
            return Ok(0);
        }
        loop {
            if (self.stop)() {
                return Err(Error::Stopped);
            }
            match self.source.read(&mut self.buf[from..from + most]) {
                Ok(0) => {
                    self.done = true;
                    return Ok(0);
                }
                Ok(read) => {
                    self.left -= read as u64;
                    return Ok(read);
                }
                // A read that was interrupted is tried again.
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(Error::Io(error)),
            }
        }
    }
}
