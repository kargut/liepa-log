//! What a generated log holds. The generator counts these while it writes,
//! so a test knows the answers before the tool reads the file.

use serde::Serialize;

/// The facts of one generated log. Line numbers start at 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Facts {
    /// The seed the log was written from.
    pub seed: u64,
    /// The size that was asked for, in bytes.
    pub size_requested: u64,
    /// The size of the log in bytes: the size asked for, or a little over.
    pub bytes: u64,
    /// Lines, the lines of stack traces included.
    pub lines: u64,
    /// Records: lines that start with a time.
    pub records: u64,
    /// The time of the first record, as the log writes it.
    pub first_time: String,
    /// The time of the last record, as the log writes it.
    pub last_time: String,
    /// Records of each level.
    pub levels: Levels,
    /// Records that have a stack trace under them.
    pub stack_traces: u64,
    /// The longest line in bytes, without its line end.
    pub longest_line_bytes: u64,
    /// The planted gaps, in file order. Up to five.
    pub gaps: Vec<Gap>,
    /// The three planted repeats: the heartbeat, the cache refresh and the
    /// reloaded configuration.
    pub repeats: Vec<Repeat>,
    /// The planted token.
    pub token: Token,
}

/// Records of each level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Levels {
    #[serde(rename = "INFO")]
    pub info: u64,
    #[serde(rename = "DEBUG")]
    pub debug: u64,
    #[serde(rename = "WARN")]
    pub warn: u64,
    #[serde(rename = "ERROR")]
    pub error: u64,
}

/// A planted gap between two records that follow each other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Gap {
    /// The first line of the record before the gap.
    pub after_line: u64,
    /// The first line of the record after the gap.
    pub next_line: u64,
    /// The length of the gap.
    pub seconds: u64,
}

/// A planted message that repeats.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Repeat {
    /// The message, with `<n>` where a number changes.
    pub pattern: String,
    /// Records with this message.
    pub count: u64,
    /// The line of the first one. `None` when the log is too short for one.
    pub first_line: Option<u64>,
    /// The line of the last one. `None` when the log is too short for one.
    pub last_line: Option<u64>,
}

/// The planted token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Token {
    /// The token.
    pub text: String,
    /// Records that hold it.
    pub count: u64,
    /// The line of each of them, in file order.
    pub lines: Vec<u64>,
}
