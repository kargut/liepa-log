//! Writes the log, one record at a time, and counts the facts while it does.

use std::io::{self, Write};

use crate::clock::{push_time, time_text};
use crate::facts::{Facts, Gap, Levels, Repeat, Token};
use crate::messages::{self, push_message, push_number, push_trace_line};
use crate::rng::SplitMix64;

/// What to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// The size of the log in bytes. The log ends with the record that
    /// reaches it, so it is this size or a little over. A size of 0 gives
    /// one record.
    pub size: u64,
    /// The seed of the random numbers. The same seed and size give the same
    /// bytes.
    pub seed: u64,
}

/// The planted gaps: where the bytes written pass this many tenths of the
/// size, the next record is this many seconds after the one before it.
const GAPS: [(u64, u64); 5] = [(1, 60), (3, 30), (5, 120), (7, 45), (9, 90)];

/// The planted token, and the eighteenths of the size it is planted after.
const TOKEN: &str = "DEMO-TIMEOUT-7F3A";
const TOKEN_PARTS: u64 = 18;
const TOKEN_COUNT: u64 = 17;

/// The planted repeats, as the facts name them.
const HEARTBEAT: &str = "heartbeat ok seq=<n>";
const CACHE_REFRESH: &str = "cache refresh completed in <n> ms";
const CONFIG_RELOADED: &str = "config reloaded from /etc/demo/app.toml";

/// One record in this many is an ERROR with a stack trace.
const TRACE_ONE_IN: u64 = 2_000;

/// What a record is. Where several rules fall on one record, the first of
/// these that applies wins.
enum Kind {
    ConfigReloaded,
    CacheRefresh,
    Heartbeat,
    Token,
    StackTrace,
    Ordinary,
}

#[derive(Clone, Copy)]
enum Level {
    Info,
    Debug,
    Warn,
    Error,
}

impl Level {
    /// The level as the line holds it: five characters and a space.
    fn padded(self) -> &'static [u8] {
        match self {
            Level::Info => b"INFO  ",
            Level::Debug => b"DEBUG ",
            Level::Warn => b"WARN  ",
            Level::Error => b"ERROR ",
        }
    }
}

/// The count and the lines of one planted repeat.
#[derive(Default)]
struct RepeatCount {
    count: u64,
    first_line: Option<u64>,
    last_line: Option<u64>,
}

impl RepeatCount {
    fn add(&mut self, line: u64) {
        self.count += 1;
        self.first_line.get_or_insert(line);
        self.last_line = Some(line);
    }

    fn into_fact(self, pattern: &str) -> Repeat {
        Repeat {
            pattern: pattern.to_owned(),
            count: self.count,
            first_line: self.first_line,
            last_line: self.last_line,
        }
    }
}

/// Writes a log to `out` and returns its facts.
///
/// The function opens no file and keeps one record in memory. It writes each
/// record with one call, so give it a buffered writer.
pub fn write_log<W: Write>(options: &Options, mut out: W) -> io::Result<Facts> {
    let size = options.size;
    let mut rng = SplitMix64::new(options.seed);
    let mut record: Vec<u8> = Vec::with_capacity(2_048);

    let mut bytes: u64 = 0;
    let mut lines: u64 = 0;
    let mut records: u64 = 0;
    let mut time_ms: u64 = 0;
    let mut previous_line: u64 = 0;
    let mut levels = Levels {
        info: 0,
        debug: 0,
        warn: 0,
        error: 0,
    };
    let mut stack_traces: u64 = 0;
    let mut longest_line: u64 = 0;
    let mut gaps: Vec<Gap> = Vec::with_capacity(GAPS.len());
    let mut heartbeat = RepeatCount::default();
    let mut cache_refresh = RepeatCount::default();
    let mut config_reloaded = RepeatCount::default();
    let mut token_lines: Vec<u64> = Vec::with_capacity(TOKEN_COUNT as usize);

    loop {
        let number = records + 1;
        let first_line = lines + 1;

        // The time. The first record is at the start. A planted gap takes
        // the place of the ordinary step and uses no random number.
        if number > 1 {
            match GAPS.get(gaps.len()) {
                Some(&(tenths, seconds)) if passed(bytes, size, tenths, 10) => {
                    time_ms += seconds * 1_000;
                    gaps.push(Gap {
                        after_line: previous_line,
                        next_line: first_line,
                        seconds,
                    });
                }
                _ => time_ms += 1 + rng.below(40),
            }
        }

        let tokens = token_lines.len() as u64;
        let kind = if number.is_multiple_of(10_000) {
            Kind::ConfigReloaded
        } else if number.is_multiple_of(1_000) {
            Kind::CacheRefresh
        } else if number.is_multiple_of(250) {
            Kind::Heartbeat
        } else if tokens < TOKEN_COUNT && passed(bytes, size, tokens + 1, TOKEN_PARTS) {
            Kind::Token
        } else if rng.below(TRACE_ONE_IN) == 0 {
            Kind::StackTrace
        } else {
            Kind::Ordinary
        };

        record.clear();
        push_time(&mut record, time_ms);
        record.push(b' ');
        let mut trace_lines: u64 = 0;
        let level = match kind {
            Kind::ConfigReloaded => {
                config_reloaded.add(first_line);
                record.extend_from_slice(Level::Info.padded());
                record.extend_from_slice(b"[main] ");
                record.extend_from_slice(CONFIG_RELOADED.as_bytes());
                Level::Info
            }
            Kind::CacheRefresh => {
                cache_refresh.add(first_line);
                record.extend_from_slice(Level::Info.padded());
                record.extend_from_slice(b"[scheduler] cache refresh completed in ");
                push_number(&mut record, 5 + rng.below(400));
                record.extend_from_slice(b" ms");
                Level::Info
            }
            Kind::Heartbeat => {
                heartbeat.add(first_line);
                record.extend_from_slice(Level::Info.padded());
                record.extend_from_slice(b"[scheduler] heartbeat ok seq=");
                push_number(&mut record, heartbeat.count);
                Level::Info
            }
            Kind::Token => {
                token_lines.push(first_line);
                record.extend_from_slice(Level::Error.padded());
                record.extend_from_slice(b"[worker-");
                push_number(&mut record, 1 + rng.below(8));
                record.extend_from_slice(b"] upstream call failed code=");
                record.extend_from_slice(TOKEN.as_bytes());
                record.extend_from_slice(b" attempt=");
                push_number(&mut record, 1 + rng.below(5));
                Level::Error
            }
            Kind::StackTrace => {
                stack_traces += 1;
                record.extend_from_slice(Level::Error.padded());
                push_thread(&mut record, &mut rng);
                push_template(&mut record, &messages::ERROR, &mut rng);
                trace_lines = 5 + rng.below(8);
                Level::Error
            }
            Kind::Ordinary => {
                let level = match rng.below(100) {
                    0..80 => Level::Info,
                    80..92 => Level::Debug,
                    92..98 => Level::Warn,
                    _ => Level::Error,
                };
                record.extend_from_slice(level.padded());
                push_thread(&mut record, &mut rng);
                let templates: &[&str] = match level {
                    Level::Info => &messages::INFO,
                    Level::Debug => &messages::DEBUG,
                    Level::Warn => &messages::WARN,
                    Level::Error => &messages::ERROR,
                };
                push_template(&mut record, templates, &mut rng);
                level
            }
        };
        longest_line = longest_line.max(record.len() as u64);
        record.push(b'\n');
        for _ in 0..trace_lines {
            let start = record.len();
            push_trace_line(&mut record, &mut rng);
            longest_line = longest_line.max((record.len() - start - 1) as u64);
        }

        out.write_all(&record)?;

        match level {
            Level::Info => levels.info += 1,
            Level::Debug => levels.debug += 1,
            Level::Warn => levels.warn += 1,
            Level::Error => levels.error += 1,
        }
        bytes += record.len() as u64;
        lines += 1 + trace_lines;
        records = number;
        previous_line = first_line;
        if bytes >= size {
            break;
        }
    }
    out.flush()?;

    Ok(Facts {
        seed: options.seed,
        size_requested: size,
        bytes,
        lines,
        records,
        first_time: time_text(0),
        last_time: time_text(time_ms),
        levels,
        stack_traces,
        longest_line_bytes: longest_line,
        gaps,
        repeats: vec![
            heartbeat.into_fact(HEARTBEAT),
            cache_refresh.into_fact(CACHE_REFRESH),
            config_reloaded.into_fact(CONFIG_RELOADED),
        ],
        token: Token {
            text: TOKEN.to_owned(),
            count: token_lines.len() as u64,
            lines: token_lines,
        },
    })
}

/// Whether the bytes written have reached `part` of `parts` of the size.
/// Whole numbers only, wide enough for any size.
fn passed(bytes: u64, size: u64, part: u64, parts: u64) -> bool {
    u128::from(bytes) * u128::from(parts) >= u128::from(size) * u128::from(part)
}

/// Appends a thread in brackets and a space: `main`, `scheduler` or one of
/// `worker-1` to `worker-8`.
fn push_thread(out: &mut Vec<u8>, rng: &mut SplitMix64) {
    match rng.below(10) {
        0 => out.extend_from_slice(b"[main] "),
        1 => out.extend_from_slice(b"[scheduler] "),
        worker => {
            out.extend_from_slice(b"[worker-");
            push_number(out, worker - 1);
            out.extend_from_slice(b"] ");
        }
    }
}

/// Appends one of the templates, picked at random, with its fields filled in.
fn push_template(out: &mut Vec<u8>, templates: &[&str], rng: &mut SplitMix64) {
    let template = templates[rng.below(templates.len() as u64) as usize];
    push_message(out, template, rng);
}
