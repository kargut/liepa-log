# Prompt 3: The clock and the interval

A worker that writes its lines thirty seconds late puts a hole into a log
that was never silent. Measured from the record before, the record after
such a line has a gap of half a minute. So this prompt gives a file a
clock, the latest time of the records so far, and measures everything from
it. Then it builds what the five questions share: the two ends of an
interval, found through the checkpoints, and one walk that hands the
records of an interval to whoever asks. This prompt answers no question
yet.

Read these first, and take the decisions from them:

- `docs/prompts/step-3/README.md`: "Before you start", "Six changes to the
  plan's first outline" and the table "The clock and the interval". Those
  are the choices. This prompt is the procedure.
- `docs/prompts/step-2/README.md`: the tables "Records" and "The index".
- `docs/architecture.md`: "The index", "Files that change" and "Lines out
  of order".

Then read in `core/src/`: `pass.rs`, `index.rs`, `store.rs`, `lines.rs`
and `read_lines.rs`, and what prompt 2 added. Read `core/tests/index.rs`
for its helpers, and `testdata/README.md`.

Where this prompt and a README table disagree, stop and report it.

## The clock in the index

The index counts a record as out of order when it is earlier than the
record before it. Change that to the README table: a record is out of
order when it is earlier than the clock before it. The pass already keeps
the clock, for the checkpoints.

What changes with it:

- **The count** of the totals, and its doc comment.
- **The note of `describe`:** `3 records are earlier than a record before
  them.` and `1 record is earlier than a record before it.`
- **The tests of step 2** that name the old rule or the old note, in
  `core/tests/` and in `app/tests/`.

`testdata/out-of-order.log` keeps its count of 3: each record after a late
one is later than every record before it.

## One more sample log

`testdata/late-burst.log` shows the difference. Write it, with its facts.

- **The `iso8601` family at the start of the line, with `Z`,** on the
  morning of 14 March 2026 from 09:15. About 24 lines. Every line is a
  record. Lines end with `\n`, the last line too.
- **The story:** two workers log through a gateway. The buffer of one
  worker holds its lines for thirty seconds and then writes six of them at
  once.
- **The burst:** six lines in a row, each about thirty seconds earlier
  than the line above the burst. Among themselves their times go up.
- **The record after the burst** is one or two seconds later than the
  record above the burst. Measured from the last line of the burst, that
  is a gap of about 29 seconds. Measured from the clock, it is one or two.
- **One silence that is real:** exactly 12 seconds, somewhere before the
  burst. Every other gap, measured from the clock, is under 5 seconds.
- **The last record** has the latest time of the file.
- **Nothing real,** as in every file of `testdata/`: hosts and addresses
  come only from the reserved example ranges.

The facts, in `late-burst.facts.txt`: the eight keys that every facts file
has, then the five level keys that prompt 1 describes in
`testdata/README.md`, then:

```
out_of_order: 6
out_of_order_lines: 14, 15, 16, 17, 18, 19
gap_after_line: 8
gap_seconds: 12
false_gap_after_line: 19
false_gap_seconds: 29.250
```

- `gap_after_line` and `gap_seconds` are the longest gap by the clock.
- `false_gap_after_line` is the last line of the burst, and
  `false_gap_seconds` is what the record after it would have as a gap,
  measured from that line. It is longer than `gap_seconds`.
- The numbers above are examples. Yours come from your file.

Check the facts with a short Python script that calculates them again from
the bytes, and delete it. Add the file to the table "The files of step 3"
in `testdata/README.md`, and the two `false_gap` keys to the table of
keys. The count of logs in the first sentence goes up by one.

## The checkpoint counts records

A checkpoint gains the number of records that start before its line. The
pass has the count. A file that grew keeps the counts it has.

## The two ends of an interval

An interval is `from` and `to`, each a time or absent. The times come from
prompt 2. Build the function that finds where an interval is in a file.

For an interval it returns:

- **The first line** of its first record, and the offset of that line.
- **The offset where it ends:** the first byte of the first record that is
  not in it any more, or the size that the index knows.
- **The last line:** the line before that one.
- **The number of records** in it.
- **What a walk needs to start there,** see below.

Or it says that the interval holds no record.

How an end is found:

1. **By the checkpoints.** The time of a checkpoint is the clock before
   its line. To find the first record whose clock is at or after a time T,
   take the last checkpoint whose time is absent or before T. No record
   before that checkpoint can be the one.
2. **Then by reading,** from that checkpoint, with the line reader and the
   function that finds a timestamp, until the clock is at or after T. The
   next checkpoint has a time at or after T, so this reads at most 4,096
   lines. After the last checkpoint it reads to the end of the file.
3. **The count of records** before that place is the count of the
   checkpoint plus the records that were read.

Do this once for `from` and once for `to`. An absent `from` is the first
record of the file, and an absent `to` is the end of the file. Both need
no reading. The lines before the first record are in no interval.

A syslog file has no year in its lines. A read that starts at a checkpoint
carries the year on from the time of the checkpoint, and from the year of
the first record where the checkpoint has no time.

The file is read up to the size that the index knows, and no further. When
it ends before that, it changed: return the error that `read_lines`
returns then.

## The walk

One function hands the records of an interval to a collector, in the order
of the file. It reads from the offset where the interval starts to the
offset where it ends, with the pass of step 2. The five questions of the
next prompts are the collectors, so write it for all of them and for none
in particular.

What a collector can ask of each record, without a copy and without an
allocation:

- **The number and the offset** of its first line.
- **Its time.**
- **Its gap,** in whole microseconds. The first record of the walk has
  none.
- **The record that set the clock before it:** the number and the offset
  of its first line, and its time. `find_gaps` names it as the record
  before the gap.
- **The clock with this record.** The timeline puts the record in the
  bucket of it.
- **Whether it is out of order.**
- **The bytes of its first line,** and where the timestamp is in them and
  how long. The timeline looks for a level there.

And of each line that starts no record: that it is there. `range` counts
the lines under a record.

Rules of the walk:

- **The collector is a generic parameter,** not a boxed function. It is
  called twelve million times for 1 GB.
- **A collector can say that it has enough.** `range` stops after its
  limit. The walk then ends without an error.
- **The walk can be stopped from outside,** with the stop function of the
  line reader, as the pass of the index can.
- **The collector does not know who feeds it.** Prompt 8 feeds the same
  collectors from the pass that builds the index. Keep what turns a line
  of the pass into a record with a clock and a gap apart from what opens
  the file and seeks.
- **A syslog file carries its year into the walk,** as into the read for
  an end.

## Tests

Use the helpers of `core/tests/index.rs`, or move what two test files need
into `core/tests/common/`.

The clock in the index:

- **`late-burst.log`:** the count of its facts. The times of the
  checkpoints never go down, with checkpoints every 4 lines.
- **`out-of-order.log`:** 3, as before.
- **A file made in the test** with the times 40, 10, 20 and 41 seconds
  after 09:15: two records are out of order. By the old rule it was one.
- **The walk of the folder** of step 2 still passes: every file with a
  family has the count of its facts, or none.

The count in the checkpoints, on a generated log of 4 MB: checkpoint k
counts the records that a naive reading finds before line 1 + 4,096 k. And
for `stacktrace.log` with checkpoints every 4 lines. A file that grows at
every byte, as in the test of step 2, has the same counts as the whole
file read at once.

The ends, against a naive calculation that holds the time of every record
in memory. For each of these files, with checkpoints every 4 lines:
`datetime.log`, `stacktrace.log`, `out-of-order.log`, `late-burst.log`,
`syslog-newyear.log` with the year 2027, `access.log` and `two-days.log`.

- **Every pair of records as the two ends:** `from` is the time of record
  i, and `to` is the time of record j. The first line, the last line and
  the number of records equal the naive ones. Where two records have the
  same time, the interval starts at the first of them.
- **Ends between two records,** one microsecond before and after a record.
- **No `from`, no `to`, and neither.** Without both, the interval is every
  record of the file, and its last line is the last line of the file.
- **Nothing in it:** `from` after the last record, `to` at or before the
  first, and both inside the 90 seconds of `datetime.log`.
- **`stacktrace.log`:** the two lines of the banner are in no interval. An
  interval that ends with the record that has a stack trace has the last
  line of the trace as its last line.
- **`late-burst.log`:** an interval that starts at the time of the first
  line of the burst starts about thirty seconds of log earlier, at the
  first record with that time or a later one. The six lines of the burst
  are in the interval that holds the record above them.

On a generated log of 4 MB, with the checkpoints at their real distance:

- **A hundred intervals,** with ends taken from a fixed list of record
  numbers, against the naive calculation.
- **How much was read.** Count the bytes that the two reads for the ends
  take from the file: for each end it is under the bytes of 4,097 lines.

The walk:

- **The whole file,** for each file of the list above: the collector sees
  every record once, in order, with the line, the offset and the time that
  the naive calculation has. The gaps are the naive gaps by the clock, and
  the first record has none.
- **Every interval of `datetime.log`:** the records of the naive
  calculation, and the first record of each walk has no gap.
- **`late-burst.log`:** the six records of the burst are out of order and
  have a gap of zero. The record after the burst has the small gap, and
  the record that set its clock is the one above the burst. No gap equals
  `false_gap_seconds`.
- **The lines under a record:** on `stacktrace.log`, the collector hears
  of the lines that `record_lines` of the facts leaves between one record
  and the next. The longest record has `longest_record_lines` lines with
  its first one.
- **A collector that has enough** after three records saw three.
- **A stopped walk** returns the stop error.
- **A syslog file:** `syslog-newyear.log` with checkpoints every 4 lines.
  A walk of each interval gives the times that the walk of the whole file
  gives.
- **A file that shrank** after its index was built: the error, and no
  panic.

## The speed

One test that is ignored by default. On `target/bench/gen-1gb.log`, with
the index already in the store, it walks the whole file five times with a
collector that adds up the gaps, and prints the seconds of each run. The
sum of the gaps equals the last time minus the first time. Then it finds
the two ends of a hundred intervals and prints the slowest and the median
in milliseconds. It skips with a message when the file is not there.

```powershell
cargo test --release -p liepa-log-core -- --ignored --nocapture
```

The pass that builds the index takes 0.53 seconds on this machine. Report
the numbers. If the walk is slower than that pass, say where the time goes
before changing anything.

## Rules

- `core` gains no dependency.
- No question, no result with limits, no JSON. Those are the next prompts.
- Nothing under `app/src/`, `testgen/` or `spikes/` changes. In
  `app/tests/` only the note of `describe` changes.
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

```powershell
cargo run --quiet -- describe testdata/late-burst.log
```

Then confirm the tests can fail, restoring the code after each:

1. Measure a gap from the record before and not from the clock, and see
   the `late-burst.log` test of the walk fail.
2. Start the search for an end at the first checkpoint whose time is at or
   after T, and see the tests of the ends fail.
3. Let `to` be inside the interval, and see the pairs of records fail.
4. Count the records of a checkpoint with its own line, and see the test
   of the counts fail.

## Report back

- The public items this prompt added to `core`, each with its one-line doc
  comment.
- `late-burst.log`, with its facts and the output of your check.
- The times on the 1 GB file.
- Every test of step 2 that you changed, and why.
- How a collector says that it has enough.
- Anything you had to decide that the README table did not settle.
