//! The core of liepa-log: it reads log files and answers every question about them.
//! It knows nothing of the command line, MCP or HTTP.
//! Those interfaces call the core and hold no analysis of their own.

mod detect;
mod error;
mod format;
mod index;
mod lines;
mod pass;
mod store;
mod time;
mod timestamp;

pub use detect::{Detection, Example, Origin, detect};
pub use error::Error;
pub use format::{Format, Place, TimeFormat, find_timestamp};
pub use index::{CHECKPOINT_LINES, Checkpoint, FileState, Index, RecordMark, Totals};
pub use lines::{LINE_BUFFER_BYTES, Line, LineEnd, LineReader};
pub use pass::{CarriedYear, RecordStart, Visitor, pass};
pub use store::{IndexOptions, Store};
pub use time::Time;
pub use timestamp::{Family, NoYear, Timestamp, When, Zone, parse_timestamp};

/// Returns the version of this crate.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::version;

    #[test]
    fn version_is_the_workspace_version() {
        assert_eq!(version(), "0.1.0");
    }
}
