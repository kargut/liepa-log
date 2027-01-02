//! `liepa-log describe`: what is in a file, as text for a person or as the JSON of the
//! core's result.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Args;
use liepa_log_core::{Description, Store, describe};

use crate::command::{self, FormatArgs};

#[derive(Args)]
pub struct DescribeArgs {
    /// The log file to describe
    #[arg(value_name = "FILE")]
    file: PathBuf,

    #[command(flatten)]
    format: FormatArgs,

    /// Print the result as JSON
    #[arg(long)]
    json: bool,
}

pub fn run(args: &DescribeArgs) -> ExitCode {
    command::finish("describe", answer(args))
}

fn answer(args: &DescribeArgs) -> Result<(), String> {
    let options = args
        .format
        .index_options()
        .map_err(|error| error.to_string())?;
    let description =
        describe(&Store::new(), &args.file, &options).map_err(|error| error.to_string())?;

    if args.json {
        let json = serde_json::to_string_pretty(&description)
            .map_err(|error| format!("the result did not serialize: {error}"))?;
        command::print(|out| writeln!(out, "{json}"))?;
    } else {
        command::print(|out| write_text(out, &description))?;
    }
    Ok(())
}

/// The description as text: one `name: value` on a line, and then the notes.
fn write_text(out: &mut dyn Write, description: &Description) -> io::Result<()> {
    writeln!(out, "file: {}", description.file)?;
    writeln!(out, "bytes: {}", description.bytes)?;
    writeln!(out, "lines: {}", description.lines)?;
    writeln!(out, "records: {}", description.records)?;
    writeln!(out, "line ends: {}", description.line_ends.name())?;
    writeln!(
        out,
        "longest line: {} bytes",
        description.longest_line_bytes
    )?;
    match &description.format {
        Some(format) => {
            writeln!(
                out,
                "time format: {} ({}, {} of {} sampled lines)",
                format.time_format,
                format.source.name(),
                format.matched_lines,
                format.sampled_lines
            )?;
            // A format that was given, in a file where no line has it, has no zone.
            if let Some(zone) = &format.zone {
                writeln!(out, "zone: {zone}")?;
            }
        }
        None => writeln!(out, "time format: none")?,
    }
    if let Some(record) = &description.first_record {
        writeln!(out, "first record: line {}, {}", record.line, record.time)?;
    }
    if let Some(record) = &description.last_record {
        writeln!(out, "last record: line {}, {}", record.line, record.time)?;
    }
    writeln!(out, "out of order: {}", description.out_of_order)?;
    writeln!(
        out,
        "lines before the first record: {}",
        description.lines_before_first_record
    )?;
    for note in &description.notes {
        writeln!(out, "note: {note}")?;
    }
    Ok(())
}
