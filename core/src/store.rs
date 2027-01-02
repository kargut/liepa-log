//! The store: it keeps the index of every file it was asked about, and follows the file.
//!
//! A file that grew is read on from the end of its last complete line. A file that was
//! replaced is read again. Nothing is removed from the store yet.

use std::collections::HashMap;
use std::fs::{self, File, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::error::Error;
use crate::format::TimeFormat;
use crate::index::{CHECKPOINT_LINES, FileState, Index};

/// What a caller can say about a file before it is read. An index belongs to a path and
/// these: the same file asked with another format is another index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct IndexOptions {
    /// The time format, in place of what detection finds.
    pub time_format: Option<TimeFormat>,
    /// The year of the last record of a syslog file, in place of what the modified time of
    /// the file says. Files of the other families do not read it.
    pub year: Option<i32>,
}

/// The place of one index in the store. Its lock is held for as long as a pass over the
/// file runs.
type Slot = Arc<Mutex<Option<Arc<Index>>>>;

/// Keeps one index for each file and each set of options, and builds it on the first
/// question.
#[derive(Debug)]
pub struct Store {
    checkpoint_lines: u64,
    slots: Mutex<HashMap<(PathBuf, IndexOptions), Slot>>,
}

impl Default for Store {
    fn default() -> Self {
        Store::new()
    }
}

impl Store {
    /// An empty store.
    pub fn new() -> Store {
        Store {
            checkpoint_lines: CHECKPOINT_LINES,
            slots: Mutex::default(),
        }
    }

    /// Sets the distance between two checkpoints in lines, which is [`CHECKPOINT_LINES`]
    /// otherwise. A test makes it smaller.
    ///
    /// # Panics
    ///
    /// When `lines` is 0.
    pub fn checkpoint_every(mut self, lines: u64) -> Store {
        assert!(
            lines > 0,
            "a checkpoint is at least one line after the last"
        );
        self.checkpoint_lines = lines;
        self
    }

    /// Returns the index of a file, and builds it first when the store has none that still
    /// fits the file.
    ///
    /// - A file with the size and the modified time that the index knows is not opened.
    /// - A file that is larger and starts with the same 4 KB is read on from the end of its
    ///   last complete line.
    /// - Any other file is detected and read from the start.
    ///
    /// Two callers for the same file and the same options wait for one pass. `stop` is
    /// asked before each read of a pass. When it says yes, the call ends with
    /// [`Error::Stopped`] and the store is as it was.
    pub fn index<S: FnMut() -> bool>(
        &self,
        path: &Path,
        options: &IndexOptions,
        mut stop: S,
    ) -> Result<Arc<Index>, Error> {
        // Two spellings of one file share an index.
        stat(path, path)?;
        let real = fs::canonicalize(path).map_err(|error| cannot_open(path, error))?;

        let slot = {
            let mut slots = lock(&self.slots);
            Arc::clone(slots.entry((real.clone(), *options)).or_default())
        };
        // A caller that waits here finds the index of the caller before it.
        let mut slot = lock(&slot);

        let metadata = stat(path, &real)?;
        if let Some(index) = slot.as_ref() {
            let unchanged = index.file.size == metadata.len()
                && metadata
                    .modified()
                    .is_ok_and(|modified| modified == index.file.modified);
            if unchanged {
                return Ok(Arc::clone(index));
            }
        }

        let file = File::open(&real).map_err(|error| cannot_open(path, error))?;
        let mut read = || {
            let state = FileState::of(&file)?;
            match slot.as_ref() {
                Some(old) if old.goes_on_in(&state) => {
                    old.grown(&file, state, self.checkpoint_lines, &mut stop)
                }
                _ => Index::build(
                    &file,
                    state,
                    options.time_format,
                    options.year,
                    self.checkpoint_lines,
                    &mut stop,
                ),
            }
        };
        // A read that failed names the file.
        let index = Arc::new(read().map_err(|error| error.at(path))?);
        *slot = Some(Arc::clone(&index));
        Ok(index)
    }
}

/// Locks a mutex, also after a thread panicked while it held the lock. What the store
/// guards is replaced in one step, so it is whole at any time.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Asks the file system about the file at `real`. The errors name `path`, the path as the
/// caller wrote it.
fn stat(path: &Path, real: &Path) -> Result<Metadata, Error> {
    let metadata = fs::metadata(real).map_err(|error| cannot_open(path, error))?;
    if metadata.is_dir() {
        return Err(Error::IsFolder(path.to_owned()));
    }
    Ok(metadata)
}

/// The error of a file that could not be opened, or that is not there.
pub(crate) fn cannot_open(path: &Path, error: io::Error) -> Error {
    if error.kind() == io::ErrorKind::NotFound {
        Error::NotFound(path.to_owned())
    } else {
        Error::CannotOpen(path.to_owned(), error)
    }
}
