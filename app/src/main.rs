//! The command line of liepa-log. It lists every command of the tool.
//! Two commands are built: `describe` and `lines`. The other ten run the
//! stub. The hidden command `gen` writes a test log.

mod command;
mod describe;
mod generate;
mod lines;

use std::ffi::OsString;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "liepa-log",
    version = liepa_log_core::version(),
    about = "Log analysis tool in Rust for large local log files: jump to a timestamp, find the longest gaps, count similar lines"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List the log files in a folder
    List(StubArgs),
    /// Show size, lines, timestamp format, first and last time
    Describe(describe::DescribeArgs),
    /// Print lines by number
    Lines(lines::LinesArgs),
    /// Find the record at a time
    At(StubArgs),
    /// Print the records between two times
    Range(StubArgs),
    /// Find the longest gaps between records
    Gaps(StubArgs),
    /// Show gap statistics: median, p95, p99
    Stats(StubArgs),
    /// Count records, errors and warnings over time
    Timeline(StubArgs),
    /// Count the most repeated lines
    Similar(StubArgs),
    /// Count pattern matches and show where they are
    Search(StubArgs),
    /// Run the MCP server over stdio
    Mcp(StubArgs),
    /// Run the local web UI
    Serve(StubArgs),
    /// Write a test log with planted facts
    #[command(name = "gen", hide = true)]
    Generate(generate::GenerateArgs),
}

/// The arguments of a command that is not built yet: anything, all ignored.
/// `--help` is ignored too, so the stub never describes arguments it does not have.
#[derive(Args)]
#[command(disable_help_flag = true)]
struct StubArgs {
    #[arg(
        value_name = "ARGS",
        hide = true,
        trailing_var_arg = true,
        allow_hyphen_values = true
    )]
    _rest: Vec<OsString>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Command::List(_) => not_implemented("list"),
        Command::Describe(args) => describe::run(&args),
        Command::Lines(args) => lines::run(&args),
        Command::At(_) => not_implemented("at"),
        Command::Range(_) => not_implemented("range"),
        Command::Gaps(_) => not_implemented("gaps"),
        Command::Stats(_) => not_implemented("stats"),
        Command::Timeline(_) => not_implemented("timeline"),
        Command::Similar(_) => not_implemented("similar"),
        Command::Search(_) => not_implemented("search"),
        Command::Mcp(_) => not_implemented("mcp"),
        Command::Serve(_) => not_implemented("serve"),
        Command::Generate(args) => generate::run(&args),
    }
}

/// Stands in for a command that is not built yet.
fn not_implemented(command: &str) -> ExitCode {
    eprintln!("liepa-log: '{command}' is not implemented yet");
    ExitCode::from(1)
}
