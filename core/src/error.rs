//! The errors of the core.

use std::fmt;
use std::io;

/// What can go wrong in the core. Each text is written for a user to read.
#[derive(Debug)]
pub enum Error {
    /// The file could not be read.
    Io(io::Error),
    /// The file starts with the byte order mark of UTF-16, in either byte order.
    Utf16,
    /// The function that is asked whether to stop said yes.
    Stopped,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(error) => write!(f, "cannot read the file: {error}"),
            Error::Utf16 => f.write_str("the file is UTF-16. liepa-log reads UTF-8"),
            Error::Stopped => f.write_str("the pass was stopped"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Error::Io(error)
    }
}
