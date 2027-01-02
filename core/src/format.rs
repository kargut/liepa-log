//! The format of a file: the family of its timestamps, and their place in the line.
//!
//! The format is found by detection or named by the caller. The pass asks one function
//! here for every line: [`find_timestamp`].

use std::fmt;
use std::str::FromStr;

use memchr::memchr;

use crate::error::Error;
use crate::timestamp::{Family, Timestamp, parse_timestamp};

/// The last byte of a line that can be a column.
pub(crate) const LAST_COLUMN: usize = 64;

/// How many bytes at the start of a line are searched for the first `[`.
pub(crate) const BRACKET_BYTES: usize = 256;

/// Where in the line the timestamp is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    /// At byte 0 of the line.
    Start,
    /// At a fixed byte of the line, from 1 to 64.
    Column(u8),
    /// Right after the first `[` in the first 256 bytes of the line.
    Bracket,
}

/// The format of a file: a family and a place.
///
/// It is written as text in the form of `--time-format`: `datetime@start`, `datetime@8` or
/// `access@bracket`. That text parses back to the same format as a [`TimeFormat`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Format {
    /// The family of the timestamps.
    pub family: Family,
    /// Where in the line they are.
    pub place: Place,
}

/// Finds the timestamp of a line in a file of the given format.
///
/// Returns the byte where the timestamp starts and what is written there, or nothing when
/// the line has no timestamp at the place of the format. Such a line starts no record.
/// Allocates nothing, and gives up on the first byte that does not fit.
#[inline]
pub fn find_timestamp(format: Format, line: &[u8]) -> Option<(usize, Timestamp)> {
    let at = match format.place {
        Place::Start => 0,
        Place::Column(column) => usize::from(column),
        Place::Bracket => after_bracket(line)?,
    };
    // A line that is not longer than `at` bytes has no timestamp there: the parser says so.
    let timestamp = parse_timestamp(format.family, line, at)?;
    Some((at, timestamp))
}

/// The byte right after the first `[` of a line, when that `[` is in the first 256 bytes.
#[inline]
pub(crate) fn after_bracket(line: &[u8]) -> Option<usize> {
    let head = &line[..line.len().min(BRACKET_BYTES)];
    memchr(b'[', head).map(|at| at + 1)
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Place::Start => f.write_str("start"),
            Place::Column(column) => write!(f, "{column}"),
            Place::Bracket => f.write_str("bracket"),
        }
    }
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.family.name(), self.place)
    }
}

/// A time format as a caller names it, in the text of `--time-format`: a family, and a
/// place or none.
///
/// `datetime` names the family and leaves the place to detection. `datetime@start`,
/// `datetime@8` and `access@bracket` name both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TimeFormat {
    /// The family of the timestamps.
    pub family: Family,
    /// Where in the line they are, or nothing when detection is to find the place.
    pub place: Option<Place>,
}

impl From<Format> for TimeFormat {
    fn from(format: Format) -> Self {
        TimeFormat {
            family: format.family,
            place: Some(format.place),
        }
    }
}

impl fmt::Display for TimeFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.family.name())?;
        match self.place {
            Some(place) => write!(f, "@{place}"),
            None => Ok(()),
        }
    }
}

impl FromStr for TimeFormat {
    type Err = Error;

    /// Reads the text of `--time-format`. What is refused gets a message that shows the
    /// accepted form.
    fn from_str(text: &str) -> Result<Self, Error> {
        const FAMILIES: &str = "iso8601, datetime, syslog, access and epoch";
        let refuse =
            |why: String| Err(Error::TimeFormat(format!("the time format {text:?} {why}")));

        let mut parts = text.split('@');
        let family_text = parts.next().unwrap_or_default();
        let place_text = parts.next();
        if parts.next().is_some() {
            return refuse(
                "has more than one @. Write a family and one place, as in datetime@8".into(),
            );
        }
        if family_text.is_empty() {
            return refuse(format!(
                "names no family. Write a family, or a family and a place, as in datetime or \
                 datetime@8. The families are {FAMILIES}"
            ));
        }
        let Some(family) = Family::ALL
            .into_iter()
            .find(|family| family.name() == family_text)
        else {
            return refuse(format!(
                "names no family that liepa-log reads. The families are {FAMILIES}"
            ));
        };
        let name = family.name();

        let place = match place_text {
            None => None,
            Some("start") => Some(Place::Start),
            Some("bracket") => Some(Place::Bracket),
            Some(digits) if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) => {
                // A number too long for the type is a column over 64 too.
                match digits.parse::<usize>() {
                    Ok(0) => {
                        return refuse(format!(
                            "names byte 0. The start of the line is written {name}@start"
                        ));
                    }
                    Ok(column) if column <= LAST_COLUMN => Some(Place::Column(column as u8)),
                    _ => {
                        return refuse(format!(
                            "names a column over {LAST_COLUMN}. A column is from 1 to \
                             {LAST_COLUMN}, as in {name}@8"
                        ));
                    }
                }
            }
            Some(_) => {
                return refuse(format!(
                    "names no place. A place is start, bracket or a column from 1 to \
                     {LAST_COLUMN}, as in {name}@start, {name}@bracket or {name}@8"
                ));
            }
        };
        Ok(TimeFormat { family, place })
    }
}
