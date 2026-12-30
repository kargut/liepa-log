# Prompt 5: The index

The first question about a file starts one pass over all of it. Build that
pass: it finds every record, gives a syslog file its years, and leaves
behind an index of checkpoints and totals. Then build the store that keeps
the index and follows the file: a file that grew is read on from the old
end, and a file that was replaced is read again.

Read these first, and take the decisions from them:

- `docs/prompts/step-2/README.md`: "Before you start", "Five changes to the
  plan's first outline", and the tables "Records", "The line reader" and
  "The index". Those are the choices. This prompt is the procedure.
- `docs/architecture.md`: "The index (proposed, to be tested)", "Files
  that change", "Lines out of order" and "Concurrency".
- `docs/scan-benchmark.md`: "What the numbers say" and "What this does not
  show".

Then read `core/src/` as prompts 2 to 4 left it: the parsers, the line
reader, detection and the error type. Read `testdata/README.md` for the
files and their facts.

Where this prompt and a README table disagree, stop and report it.

## The pass

One function walks the records of a part of a file and hands each to a
visitor. The index is its first user. The questions of step 3 are the next,
so it is not written for the index alone.

- **It reads with the line reader of prompt 3,** from byte 0 or from a
  known line.
- **For every line** it asks the function of prompt 4 whether the line
  starts a record.
- **For every record** the visitor gets the number of its first line, the
  offset of that line, its time, and the place and length of its timestamp
  in the line.
- **For every line** the visitor gets what the line reader knows: the
  number, the offset, the full length and how the line ended.
- **A file with no format** has lines and no records.
- **The visitor is a generic parameter,** not a boxed function. It is
  called twelve million times for 1 GB.

## The year of a syslog file

Only the `syslog` family needs this. The other four skip it at no cost.

- **The pass carries a year.** A record whose month is more than six months
  before the month of the record above it is in the next year. A record
  whose month is more than six months after is in the year before: a late
  record across New Year.
- **A day that does not exist in the carried year** is not a record. The
  line belongs to the record above it, and the carried year stays as it
  was.
- **The first guess:** the first record is in the year of the file's
  modified time, or in the year the caller gave.
- **After the pass,** the year the last record should have is known. With a
  year from the caller it is that year. Without one, it is the newest year
  in which the last record is not later than the modified time plus 24
  hours. The modified time is in UTC and the file's times are as written,
  so the day is room for the zone.
- **When the last record ended in another year,** the pass runs once more,
  with the first record moved by the difference. A third pass never runs:
  when the second one ends in a wrong year again, its result stands.

## The index

What the pass leaves behind, by the README table "The index":

- **Checkpoints,** one for line 1 and for every 4,096th line after it. A
  test can make the distance smaller.
- **The totals.**
- **The format** that detection found or the caller gave, with the counts
  of the sample.
- **What the file looked like:** its size, its modified time and its first
  4 KB, or all of it when it is shorter.
- **How many bytes the last pass read.** Tests need it, and `describe` does
  not show it.

Details the table leaves open:

- **The time of a checkpoint** is the highest time of the records that
  start before its line. It is absent while no record has started.
- **The timestamp as written,** of the first and the last record, is not
  copied for every record. Keep where the last one is, and read it when the
  pass ends.
- **The longest line** is counted in full, also when it is over 1 MB.
- **An index can be read from several threads** without a lock. It does not
  change once it is built. A file that grew gets a new index, made from the
  old one.

## The store

One function is the way in: give it a path and the options, and it returns
the index, shared. The options are the override of the time format and the
year. An index belongs to a path and its options: the same file asked with
another format is another index.

What it does on each call, in this order:

1. **Ask the file system** for the size and the modified time. A path that
   does not exist, a folder, and a file that cannot be opened each give an
   error with a message of their own that names the path.
2. **No index yet:** detect, pass, keep.
3. **Same size and modified time:** return the index. The file is not
   opened.
4. **Larger, and the first 4 KB are the same:** continue. For a file that
   was shorter than 4 KB, compare the bytes it had.
5. **Anything else:** detect, pass, keep the new index in place of the old.

Continuing:

- **The pass starts at the end of the last complete line.** The lines,
  the records, the carried year and the time of the last record go on from
  there.
- **A last line that had no line end** was counted. It is read again from
  its start, so nothing is counted twice.
- **The format stays.** An index that had no format is the exception: the
  file is detected and read again from the start.
- **A syslog file keeps the years it has.** The modified time is not asked
  again.

Rules of the store:

- **The pass reads up to the size the file had when it was opened.** That
  size is the one the index remembers.
- **Two callers for the same file** wait for one pass. Callers for
  different files do not wait for each other.
- **A stopped pass** returns the stop error and changes nothing in the
  store. The old index of a file that was being continued stays.
- **Paths** are made absolute and canonical for the key. Two spellings of
  one file share an index.
- **Nothing is removed.**

## Tests

Use the helper of prompt 4 that reads a facts file. The facts of the five
logs of step 1 and of the hard files are described in `testdata/README.md`.
A test that needs a file with a known modified time copies it to a
temporary folder and sets the time with `File::set_modified`.

The files:

- **Every file in `testdata/` that has a family in its facts:** the lines,
  the records, and the first and the last time, written back as ISO text.
  The records out of order equal the key of the facts, and are none when
  the facts have no such key. Syslog files are asked with the year of
  their facts. The test walks the folder, so a new file is tested without
  a new line of code.
- **`stacktrace.log`:** the first line of every record equals
  `record_lines`, and the lines before the first record are counted. The
  trap line starts no record.
- **`crlf.log`:** the count of `\r\n` lines. A copy with every `\r` taken
  out gives the same lines, records and times.
- **`no-newline.log`, `bom.log`, `invalid-utf8.log`:** their facts. The
  invalid bytes stop nothing.
- **`out-of-order.log`:** the count. With checkpoints every 4 lines, the
  times of the checkpoints never go down.
- **`no-timestamps.txt`:** its lines, no records, no format.
- **`utf16.log`:** refused.

The year:

- **`syslog-newyear.log` with the year 2027:** the first record is on
  2026-12-31 and the last on 2027-01-01.
- **The same file with a modified time** of 2027-01-01 00:10, of 2027-01-01
  00:00 and of 2028-06-01. The last record is in 2027, 2027 and 2028.
- **`syslog.log` with a modified time of 2026-03-10** has its records in
  2025.
- **A leap day.** A file made in the test with `Feb 28`, `Feb 29` and
  `Mar  1`: three records with the year 2024, two with 2026.
- **The second pass.** A file made in the test from `Dec 30` through
  January to `Feb 29`, asked with the year 2024: the last record is
  2024-02-29, and the first is in 2023.
- **A late record across New Year.** `Dec 31`, `Jan  1`, `Dec 31`, `Jan  1`,
  asked with the year 2027: the years are 2026, 2027, 2026 and 2027, and
  one record is out of order.

The checkpoints, on a generated log of 4 MB:

- The totals equal the facts of the generator: lines, records, the first
  and the last time, the longest line.
- Checkpoint k is at line 1 + 4,096 k. Its offset is where a naive split of
  the bytes puts that line. Its time is the highest time before it.

The store:

- **Growth at every byte.** For `stacktrace.log`, `no-newline.log` and
  `crlf.log`, and for every offset k inside the file: write the first k
  bytes, ask for the index, write the rest, ask again. The second index
  equals the index of the whole file read at once, in every field but the
  bytes read and what detection reported about its sample: the counts, the
  example and the zone. Checkpoints are every 4 lines here.
- **The second call reads only the new bytes:** on a generated log of 1 MB
  that grows by 100 KB, the bytes read are under 101 KB.
- **Nothing changed:** the second call reads no bytes.
- **Shorter:** a new index.
- **Larger with another start:** a new index.
- **A file that had no format** and grows into one has records afterwards.
- **Two formats for one file** are two indexes.
- **Eight threads** ask for one file at once: one pass ran, and all eight
  got the same index.
- **Stopping:** the stop error, nothing kept, and the next call builds the
  index.
- **A missing path and a folder:** each its own message, with the path.
- **An empty file:** no lines, no records, no format, one checkpoint or
  none. Say which you chose.
- **A line of 3 MB** between two records, made in the test: three lines,
  two records, and the longest line is 3 MB.

## The speed

One test that is ignored by default. It builds the index of
`target/bench/gen-1gb.log` five times, each time in a new store, compares
the totals with the facts file beside it, and prints the seconds of each
run and the number of checkpoints. It skips with a message when the file is
not there.

```powershell
cargo test --release -p liepa-log-core -- --ignored --nocapture
```

The limit of the step is 0.82 seconds at the median: twice the 0.41 seconds
of variant C in the benchmark. Report the numbers. If the median is over
0.6 seconds, say where the time goes before changing anything.

## Rules

- `core` gains no dependency in this prompt.
- No `describe`, no `read_lines`, no result with limits. Those are
  prompt 6.
- No gap, no statistics, no search by time. Those are step 3.
- Nothing under `app/`, `testgen/` or `spikes/` changes.
- Do not commit.

## Verify before finishing

Run each of these and report the actual output:

```powershell
cargo fmt --all --check
```

```powershell
cargo clippy --workspace --all-targets --locked -- -D warnings
```

```powershell
cargo test --workspace --locked
```

Then confirm the tests can fail, restoring the code after each:

1. Put the checkpoints at lines 4,096, 8,192 and so on, and see the
   checkpoint test fail.
2. Count a record with the same time as the one before as out of order, and
   see the tests of the step 1 logs fail on their same-time lines.
3. Continue a grown file from its old size and not from the end of the last
   complete line, and see the growth test fail.
4. Skip the comparison of the first 4 KB, and see "larger with another
   start" fail.

## Report back

- The public items this prompt added to `core`, each with its one-line doc
  comment.
- The five times on the 1 GB file, and the number of checkpoints.
- How the store makes two callers wait for one pass.
- Whether any test depends on the system it runs on: paths, modified
  times, line ends. CI runs on Windows and on Linux.
- Anything you had to decide that the README tables did not settle.
