//! What the commands share: the options that every question about a file takes, and how an
//! answer, a remark and an error are written.

use std::io::{self, BufWriter, Write};
use std::process::ExitCode;

use clap::Args;
use liepa_log_core::{Error, IndexOptions, TimeFormat};

/// The options that say how the timestamps of a file are read.
#[derive(Args)]
pub struct FormatArgs {
    /// Timestamp family, or family and place as in datetime@8: iso8601, datetime, syslog, access or epoch
    #[arg(long, value_name = "FORMAT")]
    time_format: Option<String>,

    /// The year of the last record, for syslog timestamps, which have no year
    #[arg(long, value_name = "YEAR", allow_negative_numbers = true)]
    year: Option<i32>,
}

impl FormatArgs {
    /// The options as the core takes them. The core reads the text of the time format, so
    /// the message for a wrong one is the core's.
    pub fn index_options(&self) -> Result<IndexOptions, Error> {
        let time_format = self
            .time_format
            .as_deref()
            .map(str::parse::<TimeFormat>)
            .transpose()?;
        Ok(IndexOptions {
            time_format,
            year: self.year,
        })
    }
}

/// Writes an answer to stdout through one buffer, as the bytes it is: UTF-8 with `\n`, on
/// both systems.
///
/// Returns whether the reader took all of it. A reader that closed the pipe has what it
/// wanted: that is not an error, and the command says nothing more.
pub fn print<F>(write: F) -> Result<bool, String>
where
    F: FnOnce(&mut dyn Write) -> io::Result<()>,
{
    let mut out = BufWriter::new(io::stdout().lock());
    match write(&mut out).and_then(|()| out.flush()) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(false),
        Err(error) => Err(format!("stdout: {error}")),
    }
}

/// Writes one line to stderr: `liepa-log: <command>: <message>`.
pub fn say(command: &str, message: &str) {
    // When stderr is closed, nobody is left to tell.
    let _ = writeln!(io::stderr().lock(), "liepa-log: {command}: {message}");
}

/// Ends a command: exit code 0, or the message on stderr and exit code 1.
pub fn finish(command: &str, result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            say(command, &message);
            ExitCode::from(1)
        }
    }
}
