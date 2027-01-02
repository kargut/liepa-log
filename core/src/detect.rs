//! Detection: which family of timestamps a file uses, and where in the line.
//!
//! A sample of the file is read, every sampled line votes, and the family and place with
//! the most lines is the format, or the file has none. The caller can name the family, or
//! the family and the place, for the file where the vote goes wrong.

use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;

use memchr::memchr;
use serde::Serialize;

use crate::error::Error;
use crate::format::{Format, LAST_COLUMN, Place, TimeFormat, after_bracket, find_timestamp};
use crate::lines::{UTF8_MARK, UTF16_MARKS};
use crate::timestamp::{Family, Zone, parse_timestamp};

/// The size of one block of the sample.
const BLOCK_BYTES: usize = 64 * 1024;

/// A file under this size is read whole. A larger file has room for three blocks.
const WHOLE_UNDER_BYTES: u64 = 3 * BLOCK_BYTES as u64;

/// How many lines of one block count.
const LINES_OF_A_BLOCK: usize = 1_000;

/// What detection says about a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detection {
    /// The format, or nothing when the file has no timestamps that detection accepts.
    pub format: Option<Format>,
    /// Whether the format was detected or given by the caller.
    pub origin: Origin,
    /// How many lines were sampled: the complete lines of the sample that are not empty.
    pub sampled_lines: usize,
    /// How many of the sampled lines have a timestamp of the format at its place. It is 0
    /// when there is no format.
    pub matched_lines: usize,
    /// The timestamp of the first sampled line that matched the format.
    pub example: Option<Example>,
}

/// Where a format came from. As JSON it is `detected` or `given`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// The sampled lines voted for it. A file with no format has this origin too.
    Detected,
    /// The caller named the family, or the family and the place.
    Given,
}

impl Origin {
    /// The origin as text: `detected` or `given`.
    pub const fn name(self) -> &'static str {
        match self {
            Origin::Detected => "detected",
            Origin::Given => "given",
        }
    }
}

/// The timestamp of one sampled line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Example {
    /// The timestamp as the file writes it.
    pub written: String,
    /// Its zone as written: none, UTC or an offset.
    pub zone: Zone,
}

/// Detects the format of a file from a sample of its lines.
///
/// The sample is three blocks of 64 KB, at the start, around the middle and at the end, or
/// the whole of a file under 192 KB. Without `given`, all five families vote. With a family
/// alone, only that family votes, and one line is enough. With a family and a place,
/// nothing votes: the sample is read for the counts and the example.
///
/// A file that starts with the byte order mark of UTF-16 is [`Error::Utf16`]. A family
/// alone that no sampled line has is [`Error::FamilyNotFound`].
pub fn detect<R: Read + Seek>(
    source: &mut R,
    given: Option<TimeFormat>,
) -> Result<Detection, Error> {
    let sample = Sample::read(source)?;
    let sampled_lines = sample.lines.len();

    let (format, origin) = match given {
        None => (sample.winner(&Family::ALL), Origin::Detected),
        Some(TimeFormat {
            family,
            place: None,
        }) => {
            let format = sample
                .winner(&[family])
                .ok_or(Error::FamilyNotFound(family))?;
            (Some(format), Origin::Given)
        }
        Some(TimeFormat {
            family,
            place: Some(place),
        }) => (Some(Format { family, place }), Origin::Given),
    };

    let measured = format
        .map(|format| (format, sample.measure(format)))
        // Only a vote of all five families can be turned down.
        .filter(|(_, (matched, _))| origin == Origin::Given || accepted(*matched, sampled_lines));

    Ok(match measured {
        Some((format, (matched_lines, example))) => Detection {
            format: Some(format),
            origin,
            sampled_lines,
            matched_lines,
            example,
        },
        None => Detection {
            format: None,
            origin,
            sampled_lines,
            matched_lines: 0,
            example: None,
        },
    })
}

/// Whether a winner with `matched` of `sampled` lines is the format of the file.
///
/// At least 3 lines matched, or every line of a sample of fewer than 3. And at least 5% of
/// the sampled lines.
fn accepted(matched: usize, sampled: usize) -> bool {
    let enough = matched >= 3 || (matched > 0 && matched == sampled);
    enough && matched * 20 >= sampled
}

/// The votes of the sampled lines for one family.
struct Votes {
    start: u32,
    /// By column. Column 0 is never used: it is the start.
    columns: [u32; LAST_COLUMN + 1],
    bracket: u32,
}

/// The sampled lines of a file.
struct Sample {
    /// The blocks, one after the other.
    bytes: Vec<u8>,
    /// Where each sampled line is in `bytes`.
    lines: Vec<Range<usize>>,
}

impl Sample {
    fn read<R: Read + Seek>(source: &mut R) -> Result<Sample, Error> {
        let size = source.seek(SeekFrom::End(0))?;
        let mut sample = Sample {
            bytes: Vec::new(),
            lines: Vec::new(),
        };
        if size < WHOLE_UNDER_BYTES {
            sample.block(source, 0, size as usize, true)?;
        } else {
            let last = size - BLOCK_BYTES as u64;
            sample.block(source, 0, BLOCK_BYTES, false)?;
            sample.block(source, last / 2, BLOCK_BYTES, false)?;
            sample.block(source, last, BLOCK_BYTES, true)?;
        }
        Ok(sample)
    }

    /// Reads `len` bytes at `offset` and adds their lines to the sample.
    ///
    /// A block that is not at byte 0 may start inside a line, so its first line is dropped.
    /// A block that does not go `to_the_end` of the file may end inside a line, so a last
    /// line with no line end is dropped.
    fn block<R: Read + Seek>(
        &mut self,
        source: &mut R,
        offset: u64,
        len: usize,
        to_the_end: bool,
    ) -> Result<(), Error> {
        let Sample { bytes, lines } = self;
        let base = bytes.len();
        bytes.resize(base + len, 0);
        source.seek(SeekFrom::Start(offset))?;
        let read = fill(source, &mut bytes[base..])?;
        bytes.truncate(base + read);
        let block = &bytes[base..];

        let mut at = 0;
        if offset == 0 {
            if UTF16_MARKS.iter().any(|mark| block.starts_with(mark)) {
                return Err(Error::Utf16);
            }
            if block.starts_with(&UTF8_MARK) {
                at = UTF8_MARK.len();
            }
        } else {
            match memchr(b'\n', block) {
                Some(end) => at = end + 1,
                None => return Ok(()),
            }
        }

        let mut counted = 0;
        while counted < LINES_OF_A_BLOCK && at < block.len() {
            let (end, next) = match memchr(b'\n', &block[at..]) {
                // A `\r` before the `\n` is not part of the line.
                Some(n) if n > 0 && block[at + n - 1] == b'\r' => (at + n - 1, at + n + 1),
                Some(n) => (at + n, at + n + 1),
                None if to_the_end => (block.len(), block.len()),
                None => break,
            };
            if end > at {
                lines.push(base + at..base + end);
                counted += 1;
            }
            at = next;
        }
        Ok(())
    }

    fn lines(&self) -> impl Iterator<Item = &[u8]> {
        self.lines.iter().map(|line| &self.bytes[line.clone()])
    }

    /// The family and place with the most lines, among the given families. Nothing when no
    /// line voted.
    ///
    /// On a tie: start before column before bracket, then the families in their order, then
    /// the lower column.
    fn winner(&self, families: &[Family]) -> Option<Format> {
        let votes: Vec<(Family, Votes)> = families
            .iter()
            .map(|&family| (family, self.votes(family)))
            .collect();

        let mut best: Option<(u32, Format)> = None;
        // Offered in the order of the tie: only more lines take the place of the best.
        let mut offer = |count: u32, family: Family, place: Place| {
            if count > best.map_or(0, |(most, _)| most) {
                best = Some((count, Format { family, place }));
            }
        };
        for (family, votes) in &votes {
            offer(votes.start, *family, Place::Start);
        }
        for (family, votes) in &votes {
            // Column 0 holds no votes.
            for (column, &count) in votes.columns.iter().enumerate() {
                offer(count, *family, Place::Column(column as u8));
            }
        }
        for (family, votes) in &votes {
            offer(votes.bracket, *family, Place::Bracket);
        }
        best.map(|(_, format)| format)
    }

    /// Lets every sampled line vote for the first place where the family parses: byte 0,
    /// then right after the first `[`, then bytes 1 to 64.
    fn votes(&self, family: Family) -> Votes {
        let mut votes = Votes {
            start: 0,
            columns: [0; LAST_COLUMN + 1],
            bracket: 0,
        };
        let parses = |line: &[u8], at: usize| parse_timestamp(family, line, at).is_some();
        for line in self.lines() {
            if parses(line, 0) {
                votes.start += 1;
            } else if let Some(at) = after_bracket(line).filter(|&at| parses(line, at)) {
                votes.bracket += 1;
                // A `[` at the same byte of every line is a column too.
                if at <= LAST_COLUMN {
                    votes.columns[at] += 1;
                }
            } else if let Some(at) = (1..=LAST_COLUMN).find(|&at| parses(line, at)) {
                votes.columns[at] += 1;
            }
        }
        votes
    }

    /// How many sampled lines have a timestamp of the format at its place, and the first of
    /// those timestamps.
    fn measure(&self, format: Format) -> (usize, Option<Example>) {
        let mut matched = 0;
        let mut example = None;
        for line in self.lines() {
            let Some((at, timestamp)) = find_timestamp(format, line) else {
                continue;
            };
            matched += 1;
            if example.is_none() {
                let written = &line[at..at + timestamp.len];
                example = Some(Example {
                    written: String::from_utf8_lossy(written).into_owned(),
                    zone: timestamp.zone,
                });
            }
        }
        (matched, example)
    }
}

/// Reads until `buf` is full or the source ends. Returns how many bytes were read.
pub(crate) fn fill<R: Read>(source: &mut R, buf: &mut [u8]) -> Result<usize, Error> {
    let mut filled = 0;
    while filled < buf.len() {
        match source.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            // A read that was interrupted is tried again.
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(Error::Io(error)),
        }
    }
    Ok(filled)
}
