//! `liepa-log lines`: lines of a file by number or from its end, as text for a person or as
//! the JSON of the core's result.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Args;
use liepa_log_core::{DEFAULT_MAX_BYTES, LinesOptions, LinesResult, Store, read_lines};

use crate::command::{self, FormatArgs};

#[derive(Args)]
pub struct LinesArgs {
    /// The log file to read
    #[arg(value_name = "FILE")]
    file: PathBuf,

    /// The first line to print. Lines are numbered from 1
    #[arg(long, value_name = "N", allow_negative_numbers = true)]
    start: Option<u64>,

    /// How many lines to print: 50 when left out, 1000 at most
    #[arg(long, value_name = "N", allow_negative_numbers = true)]
    count: Option<u64>,

    /// Print the last N lines of the file: 1000 at most
    #[arg(
        long,
        value_name = "N",
        allow_negative_numbers = true,
        conflicts_with_all = ["start", "count"]
    )]
    last: Option<u64>,

    /// The most bytes of text to print: 8192 when left out, 262144 at most
    #[arg(long, value_name = "N", allow_negative_numbers = true)]
    max_bytes: Option<u64>,

    #[command(flatten)]
    format: FormatArgs,

    /// Print the result as JSON
    #[arg(long)]
    json: bool,
}

pub fn run(args: &LinesArgs) -> ExitCode {
    command::finish("lines", answer(args))
}

fn answer(args: &LinesArgs) -> Result<(), String> {
    let options = LinesOptions {
        start: args.start,
        count: args.count,
        last: args.last,
        max_bytes: args.max_bytes,
        index: args
            .format
            .index_options()
            .map_err(|error| error.to_string())?,
    };
    let result =
        read_lines(&Store::new(), &args.file, &options).map_err(|error| error.to_string())?;

    // The JSON says itself what it left out.
    if args.json {
        let json = serde_json::to_string_pretty(&result)
            .map_err(|error| format!("the result did not serialize: {error}"))?;
        command::print(|out| writeln!(out, "{json}"))?;
        return Ok(());
    }

    let taken = command::print(|out| write_text(out, &result))?;
    // A reader that closed the pipe does not want the rest, and no word about it.
    if taken && let Some(remark) = left_out(&result, args.max_bytes.unwrap_or(DEFAULT_MAX_BYTES)) {
        command::say("lines", &remark);
    }
    Ok(())
}

/// The lines as text: the number, two spaces and the text. A line that was cut says how
/// many bytes are missing.
fn write_text(out: &mut dyn Write, result: &LinesResult) -> io::Result<()> {
    for line in &result.lines {
        write!(out, "{}  {}", line.line, line.text)?;
        if let Some(cut_bytes) = line.cut_bytes {
            write!(out, " [+{cut_bytes} bytes]")?;
        }
        out.write_all(b"\n")?;
    }
    Ok(())
}

/// What the text does not show and the JSON does: that no line was there to print, or that
/// the byte limit ended the answer early.
fn left_out(result: &LinesResult, max_bytes: u64) -> Option<String> {
    if result.total == 0 {
        let lines = match result.lines_in_file {
            1 => "1 line".to_owned(),
            lines => format!("{lines} lines"),
        };
        return Some(format!("the file has {lines}"));
    }
    match result.next_line {
        Some(next) if result.truncated => Some(format!(
            "{} of {} lines fit in {max_bytes} bytes. Go on with --start {next}",
            result.returned, result.total
        )),
        _ => None,
    }
}
