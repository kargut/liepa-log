//! The errors of the core.

use std::fmt;
use std::io;
use std::path::PathBuf;

use crate::timestamp::Family;

/// What can go wrong in the core. Each text is written for a user to read.
#[derive(Debug)]
pub enum Error {
    /// Nothing is at the path. The path is as the caller wrote it.
    NotFound(PathBuf),
    /// The path names a folder.
    IsFolder(PathBuf),
    /// The file is there and could not be opened.
    CannotOpen(PathBuf, io::Error),
    /// The file could not be read.
    Io(io::Error),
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
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotFound(path) => write!(f, "{} does not exist", path.display()),
            Error::IsFolder(path) => write!(f, "{} is a folder, not a file", path.display()),
            Error::CannotOpen(path, error) => {
                write!(f, "cannot open {}: {error}", path.display())
            }
            Error::Io(error) => write!(f, "cannot read the file: {error}"),
            Error::Utf16 => f.write_str("the file is UTF-16. liepa-log reads UTF-8"),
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
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Error::Io(error)
    }
}
