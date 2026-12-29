//! The generator of test logs for liepa-log.
//!
//! It writes a log of any size with planted facts: gaps at known lines, lines
//! repeated a known number of times and a token in known records. The same
//! seed and size give the same bytes, on every machine: the random numbers
//! come from a generator written here, and no floating point decides a byte.
//!
//! The rules of the file are in `docs/prompts/step-1/README.md`, in the table
//! "The generator".

mod clock;
mod facts;
mod messages;
mod rng;
mod size;
mod writer;

pub use facts::{Facts, Gap, Levels, Repeat, Token};
pub use size::{SizeError, parse_size};
pub use writer::{Options, write_log};
