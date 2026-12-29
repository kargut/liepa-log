//! `liepa-log gen`: writes a test log with planted facts, and its facts
//! beside it. The rules of the log are in the crate `liepa-log-testgen`.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use clap::Args;
use liepa_log_testgen::{Options, parse_size, write_log};

/// The buffer between the generator and the file.
const BUFFER_BYTES: usize = 1 << 20;

#[derive(Args)]
pub struct GenerateArgs {
    /// The size of the log: a number of bytes, or a number with KB, MB or GB
    #[arg(
        long,
        value_name = "SIZE",
        value_parser = parse_size,
        allow_negative_numbers = true
    )]
    size: u64,

    /// The seed of the random numbers: the same seed and size give the same file
    #[arg(long, value_name = "N", default_value_t = 1)]
    seed: u64,

    /// Replace the file if it exists
    #[arg(long)]
    force: bool,

    /// The log to write. Its facts go to <FILE>.facts.json
    #[arg(value_name = "FILE")]
    file: PathBuf,
}

pub fn run(args: &GenerateArgs) -> ExitCode {
    match generate(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("liepa-log: gen: {message}");
            ExitCode::from(1)
        }
    }
}

fn generate(args: &GenerateArgs) -> Result<(), String> {
    let file = &args.file;
    let facts_file = facts_path(file);
    let failed = |path: &Path, error: io::Error| format!("{}: {error}", path.display());

    if let Some(parent) = file.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|error| failed(parent, error))?;
    }

    let started = Instant::now();
    let log = open(file, args.force).map_err(|error| {
        if error.kind() == io::ErrorKind::AlreadyExists {
            format!("{} exists. Pass --force to replace it", file.display())
        } else {
            failed(file, error)
        }
    })?;
    let options = Options {
        size: args.size,
        seed: args.seed,
    };
    // `write_log` flushes the buffer, so no error is lost when it is dropped.
    let facts = write_log(&options, BufWriter::with_capacity(BUFFER_BYTES, log))
        .map_err(|error| failed(file, error))?;
    let seconds = started.elapsed().as_secs_f64();

    let mut text = serde_json::to_string_pretty(&facts)
        .map_err(|error| format!("the facts did not serialize: {error}"))?;
    text.push('\n');
    fs::write(&facts_file, &text).map_err(|error| failed(&facts_file, error))?;
    io::stdout()
        .write_all(text.as_bytes())
        .map_err(|error| format!("stdout: {error}"))?;

    let megabytes = facts.bytes as f64 / (1_u64 << 20) as f64;
    eprintln!(
        "wrote {} bytes in {seconds:.2} s, {:.0} MB/s",
        facts.bytes,
        megabytes / seconds.max(1e-9)
    );
    Ok(())
}

/// Opens the log for writing. Without `force`, a file that exists is an
/// error, and the file is not touched.
fn open(file: &Path, force: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true);
    if force {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    options.open(file)
}

/// The path of the facts: the path of the log with `.facts.json` after it.
fn facts_path(file: &Path) -> PathBuf {
    let mut path = OsString::from(file);
    path.push(".facts.json");
    PathBuf::from(path)
}
