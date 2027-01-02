//! The errors of the core.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::buckets::{BucketWidth, MAX_BUCKETS, widths_text};
use crate::format::Format;
use crate::timestamp::Family;

/// What can go wrong in the core. Each text is written for a user to read, and says what to
/// do next. A path in a text is the path as the caller wrote it.
#[derive(Debug)]
pub enum Error {
    /// Nothing is at the path.
    NotFound(PathBuf),
    /// The path names a folder.
    IsFolder(PathBuf),
    /// The file is there and could not be opened.
    CannotOpen(PathBuf, io::Error),
    /// The file was opened and could not be read.
    CannotRead(PathBuf, io::Error),
    /// A read failed in the line reader or in detection, which know no path. The store and
    /// the questions turn it into [`Error::CannotRead`].
    Io(io::Error),
    /// The file is shorter than its index says: it changed between the pass and the read.
    Changed(PathBuf),
    /// The file starts with the byte order mark of UTF-16, in either byte order.
    Utf16,
    /// The function that is asked whether to stop said yes.
    Stopped,
    /// The text of a time format is not a family, or a family and a place. The text inside
    /// is the whole message: it says what is wrong and shows the accepted form.
    TimeFormat(String),
    /// A family was named without a place, and no sampled line has a timestamp of that
    /// family.
    FamilyNotFound(Family),
    /// Lines were asked for from line 0.
    StartIsZero,
    /// `last` was given together with the named option, which it does not go with.
    LastWith(&'static str),
    /// An option has a value outside its limits.
    OutOfRange {
        /// The name of the option.
        option: &'static str,
        /// The value that was given.
        value: u64,
        /// The lowest value the option takes.
        min: u64,
        /// The highest value the option takes.
        max: u64,
    },
    /// The text of a time is in none of the four forms. The text is inside.
    NotATime(String),
    /// The text of a time has the form of one, and a part of it does not exist: a day of
    /// 30 February, an hour of 25, a year outside 1990 to 2100.
    NoSuchTime {
        /// The text that was given.
        text: String,
        /// The part that is wrong, as the clause that ends the message.
        why: String,
    },
    /// A time of day was asked of a file whose first and last record are on two days.
    NoDate {
        /// The text that was given.
        text: String,
        /// The day of the first record, as `2026-03-14`, in the zone of the file.
        first_day: String,
        /// The day of the last record.
        last_day: String,
    },
    /// The text of a time has a zone, and the times of the file have none. The text is
    /// inside.
    ZoneNotInFile(String),
    /// An interval was asked for whose `to` is not after its `from`.
    ToNotAfterFrom {
        /// The `from` of the interval, as all times of the file are written.
        from: String,
        /// The `to` of the interval.
        to: String,
    },
    /// Records were asked for from line 0.
    StartLineIsZero,
    /// The text to look for in the records of an interval is empty.
    ContainsIsEmpty,
    /// The shortest gap to count is under zero, or is no number. The value is inside.
    MinSeconds(f64),
    /// The text of a bucket width is none of the seventeen. The text is inside.
    NotABucketWidth(String),
    /// A timeline was asked for with a bucket width that gives more buckets than a
    /// timeline holds.
    TooManyBuckets {
        /// The width that was given.
        width: BucketWidth,
        /// How many buckets that width gives, from the first record to the last.
        buckets: u64,
        /// The narrowest width that gives no more buckets than a timeline holds.
        fits: BucketWidth,
    },
    /// A question about time was asked of a file that has no format.
    NoTimestamps(PathBuf),
    /// A question about time was asked of a file that has a format and no record.
    NoRecords(PathBuf, Format),
}

impl Error {
    /// The same error for a caller that knows the path: a read that failed names the file.
    pub(crate) fn at(self, path: &Path) -> Error {
        match self {
            Error::Io(error) => Error::CannotRead(path.to_owned(), error),
            other => other,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotFound(path) => write!(
                f,
                "{} does not exist. Check the path. A relative path starts at the folder \
                 liepa-log runs in",
                path.display()
            ),
            Error::IsFolder(path) => write!(
                f,
                "{} is a folder, not a file. Pass the path of a file in it",
                path.display()
            ),
            Error::CannotOpen(path, error) => write!(
                f,
                "cannot open {}: {error}. Check that liepa-log may read the file",
                path.display()
            ),
            Error::CannotRead(path, error) => {
                write!(f, "cannot read {}: {error}. Ask again", path.display())
            }
            Error::Io(error) => write!(f, "cannot read the file: {error}"),
            Error::Changed(path) => {
                write!(f, "{} changed while it was read. Ask again", path.display())
            }
            Error::Utf16 => f.write_str(
                "the file is UTF-16. liepa-log reads UTF-8. Convert the file to UTF-8 first",
            ),
            Error::Stopped => f.write_str("the pass was stopped"),
            Error::TimeFormat(message) => f.write_str(message),
            Error::FamilyNotFound(family) => {
                let name = family.name();
                write!(
                    f,
                    "no sampled line has a timestamp of the family {name}. Leave the time \
                     format out, or name the place too, as in {name}@start"
                )
            }
            Error::StartIsZero => {
                f.write_str("start is 0. Lines are numbered from 1: pass 1 for the first line")
            }
            Error::LastWith(other) => write!(
                f,
                "last does not go with {other}. Pass last alone for the end of the file, or \
                 start and count for lines by number"
            ),
            Error::OutOfRange {
                option,
                value,
                min,
                max,
            } => write!(f, "{option} is {value}. Pass a number from {min} to {max}"),
            Error::NotATime(text) => write!(
                f,
                "{text:?} is not a time. Write it as the file does, or as \
                 2026-03-14T11:52:02, 2026-03-14 11:52, 2026-03-14 or 11:52"
            ),
            Error::NoSuchTime { text, why } => write!(f, "{text:?} is not a time: {why}"),
            Error::NoDate {
                text,
                first_day,
                last_day,
            } => write!(
                f,
                "{text:?} has no date, and the file covers {first_day} to {last_day}. Write \
                 the date too, as in {first_day}T{text}"
            ),
            Error::ZoneNotInFile(text) => write!(
                f,
                "{text:?} has a zone, and the times of the file have none. Write the time \
                 without a zone"
            ),
            Error::ToNotAfterFrom { from, to } => write!(
                f,
                "to is {to}, and from is {from}. Pass a to that is later than from, or leave \
                 one of them out"
            ),
            Error::StartLineIsZero => f.write_str(
                "start_line is 0. Lines are numbered from 1: pass the next_line of the \
                 answer before, or leave it out",
            ),
            Error::ContainsIsEmpty => {
                f.write_str("contains is empty. Pass the text to look for, or leave it out")
            }
            Error::MinSeconds(seconds) => write!(
                f,
                "min_seconds is {seconds}. Pass a number of seconds, 0 or more"
            ),
            Error::NotABucketWidth(text) => write!(
                f,
                "{text:?} is not a bucket width. The widths are {}",
                widths_text()
            ),
            Error::TooManyBuckets {
                width,
                buckets,
                fits,
            } => write!(
                f,
                "a bucket of {width} gives {buckets} buckets, and a timeline holds \
                 {MAX_BUCKETS} at most. Pass a bucket of {fits} or wider, or a shorter interval"
            ),
            Error::NoTimestamps(path) => write!(
                f,
                "{} has no timestamps that liepa-log found, so it has no times to ask for. \
                 Pass a time format, or read the file by lines",
                path.display()
            ),
            Error::NoRecords(path, format) => write!(
                f,
                "{} has no line with a timestamp of the format {format}, so it has no times \
                 to ask for. Pass another time format, or read the file by lines",
                path.display()
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Error::Io(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::Place;

    /// Every message of the core, in the order of the type. A message says what to do next,
    /// and a path in it is the path as the caller wrote it.
    #[test]
    fn every_error_has_its_message() {
        let path = || PathBuf::from("logs/app.log");
        let denied = || io::Error::new(io::ErrorKind::PermissionDenied, "access is denied");
        let messages = [
            Error::NotFound(path()),
            Error::IsFolder(PathBuf::from("logs")),
            Error::CannotOpen(path(), denied()),
            Error::CannotRead(path(), denied()),
            Error::Io(denied()),
            Error::Changed(path()),
            Error::Utf16,
            Error::Stopped,
            Error::TimeFormat("the time format \"x\" names no family".to_owned()),
            Error::FamilyNotFound(Family::Epoch),
            Error::StartIsZero,
            Error::LastWith("start"),
            Error::OutOfRange {
                option: "count",
                value: 1_001,
                min: 1,
                max: 1_000,
            },
            Error::NotATime("noon".to_owned()),
            Error::NoSuchTime {
                text: "2026-02-30".to_owned(),
                why: "2026-02-30 does not exist".to_owned(),
            },
            Error::NoDate {
                text: "11:52".to_owned(),
                first_day: "2026-03-14".to_owned(),
                last_day: "2026-03-15".to_owned(),
            },
            Error::ZoneNotInFile("11:52:02Z".to_owned()),
            Error::ToNotAfterFrom {
                from: "2026-03-14T09:16:00".to_owned(),
                to: "2026-03-14T09:15:00".to_owned(),
            },
            Error::StartLineIsZero,
            Error::ContainsIsEmpty,
            Error::MinSeconds(-1.0),
            Error::NotABucketWidth("2m".to_owned()),
            Error::TooManyBuckets {
                width: "1s".parse().unwrap(),
                buckets: 3_601,
                fits: "5s".parse().unwrap(),
            },
            Error::NoTimestamps(path()),
            Error::NoRecords(
                path(),
                Format {
                    family: Family::Syslog,
                    place: Place::Start,
                },
            ),
        ]
        .map(|error| error.to_string());

        assert_eq!(
            messages,
            [
                "logs/app.log does not exist. Check the path. A relative path starts at the \
                 folder liepa-log runs in",
                "logs is a folder, not a file. Pass the path of a file in it",
                "cannot open logs/app.log: access is denied. Check that liepa-log may read the \
                 file",
                "cannot read logs/app.log: access is denied. Ask again",
                "cannot read the file: access is denied",
                "logs/app.log changed while it was read. Ask again",
                "the file is UTF-16. liepa-log reads UTF-8. Convert the file to UTF-8 first",
                "the pass was stopped",
                "the time format \"x\" names no family",
                "no sampled line has a timestamp of the family epoch. Leave the time format \
                 out, or name the place too, as in epoch@start",
                "start is 0. Lines are numbered from 1: pass 1 for the first line",
                "last does not go with start. Pass last alone for the end of the file, or \
                 start and count for lines by number",
                "count is 1001. Pass a number from 1 to 1000",
                "\"noon\" is not a time. Write it as the file does, or as \
                 2026-03-14T11:52:02, 2026-03-14 11:52, 2026-03-14 or 11:52",
                "\"2026-02-30\" is not a time: 2026-02-30 does not exist",
                "\"11:52\" has no date, and the file covers 2026-03-14 to 2026-03-15. Write \
                 the date too, as in 2026-03-14T11:52",
                "\"11:52:02Z\" has a zone, and the times of the file have none. Write the \
                 time without a zone",
                "to is 2026-03-14T09:15:00, and from is 2026-03-14T09:16:00. Pass a to that \
                 is later than from, or leave one of them out",
                "start_line is 0. Lines are numbered from 1: pass the next_line of the answer \
                 before, or leave it out",
                "contains is empty. Pass the text to look for, or leave it out",
                "min_seconds is -1. Pass a number of seconds, 0 or more",
                "\"2m\" is not a bucket width. The widths are 1s, 5s, 15s, 30s, 1m, 5m, 15m, \
                 30m, 1h, 3h, 6h, 12h, 1d, 7d, 28d, 364d and 3640d",
                "a bucket of 1s gives 3601 buckets, and a timeline holds 1000 at most. Pass a \
                 bucket of 5s or wider, or a shorter interval",
                "logs/app.log has no timestamps that liepa-log found, so it has no times to \
                 ask for. Pass a time format, or read the file by lines",
                "logs/app.log has no line with a timestamp of the format syslog@start, so it \
                 has no times to ask for. Pass another time format, or read the file by lines",
            ]
        );
    }

    #[test]
    fn a_read_that_failed_names_the_file_for_a_caller_that_knows_it() {
        let failed = Error::Io(io::Error::other("the disk is gone")).at(Path::new("app.log"));
        assert!(matches!(&failed, Error::CannotRead(path, _) if path == Path::new("app.log")));
        assert_eq!(
            failed.to_string(),
            "cannot read app.log: the disk is gone. Ask again"
        );
        // Every other error stays what it is.
        assert!(matches!(
            Error::Utf16.at(Path::new("app.log")),
            Error::Utf16
        ));
    }
}
