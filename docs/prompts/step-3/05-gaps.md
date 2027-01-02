# Prompt 5: The longest gaps

"Where did the log go silent the longest?" has no answer in grep, and it
is often the whole investigation: the service hung there. Build
`find_gaps` in the core. It passes over every record of the interval,
keeps the longest gaps, and reads the text of the record before each gap
when the pass is over. On a generated log it must return exactly the gaps
that the generator planted.

Read these first, and take the decisions from them:

- `docs/prompts/step-3/README.md`: "Before you start", "Six changes to the
  plan's first outline", and the tables "The clock and the interval" and
  "The five questions". Those are the choices. This prompt is the
  procedure.
- `docs/architecture.md`: "The index", from "What the checkpoints are not
  for", and "Lines out of order".
- `docs/prompts/step-1/README.md`: the table "The generator", rows "Time"
  and "Planted gaps".

Then read in `core/src/` what prompts 3 and 4 added: the walk, the ends of
an interval, and what the results of this step share. Read
`testgen/src/facts.rs` for the planted gaps.

Where this prompt and a README table disagree, stop and report it.

## The question

The options: `from`, `to`, `limit`, `min_seconds`, and the two options of
the store. Every one can be left out.

This is the result for `testdata/datetime.log` with a `limit` of 2, and
the order of the fields:

```json
{
  "file": "testdata/datetime.log",
  "time_format": "datetime@start",
  "interval": {
    "first_line": 1,
    "last_line": 50,
    "records": 50
  },
  "total": 49,
  "returned": 2,
  "truncated": true,
  "gaps": [
    {
      "seconds": 90.0,
      "before": {
        "line": 26,
        "time": "2026-03-14T09:16:09.617",
        "text": "2026-03-14 09:16:09,617 [worker-2] WARN  Lock on table payments still held, next check in 90 s"
      },
      "after": { "line": 27, "time": "2026-03-14T09:17:39.617" }
    },
    {
      "seconds": 8.805,
      "before": {
        "line": 23,
        "time": "2026-03-14T09:15:53.812",
        "text": "2026-03-14 09:15:53,812 [worker-1] INFO  Finished invoices-0313.csv: 2400 rows written, 0 rejected"
      },
      "after": { "line": 24, "time": "2026-03-14T09:16:02.617" }
    }
  ],
  "notes": []
}
```

- **`min_seconds`** is written back after `interval`, when it was given.
- **`total`** is the number of gaps of the interval that are at least the
  minimum. Without a minimum it is every gap: one fewer than the records.
- **`returned`** is the number of gaps in the answer, and `truncated` is
  true when it is smaller than `total`.
- **`limit`** is 1 to 100, and 10 when not given. A value outside is an
  error that names the limits.
- **`min_seconds`** is a number, 0 or more. It becomes whole microseconds,
  rounded half up. A gap is kept when it is at least that long. A number
  under zero, and one that is not a number, is an error:
  `min_seconds is -1. Pass a number of seconds, 0 or more`.
- **`seconds`** is the gap in whole microseconds, divided by a million
  when the result is written.
- **`before`** is the record that set the clock, and `after` is the record
  whose gap this is. The time of `after` minus the time of `before` is the
  gap.
- **The text** is cut after 200 characters, with `cut_bytes`, by the
  function that makes the text of a line. Give that function the limit as
  a value.

The notes, each only when it applies, after the two notes that every
result of this step can have:

| When | Note |
|---|---|
| Records of the interval are out of order | `3 records of the interval are earlier than a record before them. Each counts at the time of the latest record before it, with a gap of zero.` |
| The interval holds one record | `The interval holds one record, so it has no gap.` |
| The interval holds no record | The note of prompt 4 |

## The collector

`find_gaps` is a collector of the walk of prompt 3.

- **It keeps the `limit` longest gaps** that are at least the minimum, and
  counts all that are. For each it keeps numbers only: the microseconds,
  and the line, the offset and the time of both records.
- **The order** is the longest first, and of two equal gaps the earlier in
  the file first. The order decides which gaps stay too: when eleven gaps
  are equal and the limit is ten, the last one in the file goes.
- **Most records change nothing.** Once the collector holds `limit` gaps,
  a gap that is not longer than the shortest of them is one comparison.
- **No allocation for a record.** The place for the kept gaps is made
  once.
- **No floating point.** A gap is compared as whole microseconds.
- **It counts the records out of order,** for the note.

When the walk is over:

- **The texts are read,** one seek and one short read for each gap that
  stayed, at the offset of the record before it. Read no more bytes than
  200 characters can need.
- **The file is read up to the size that the index knows.** A file that
  ends before an offset changed: the error that `read_lines` returns then.

Prompt 6 uses the same collector for its outliers, and prompt 8 feeds it
from another pass. Keep it apart from the function that opens the file.

## Tests

`find_gaps`:

- **The JSON for `datetime.log`** with a `limit` of 2 has the values
  above, and its keys in that order.
- **The five easy logs:** the longest gap is after `gap_after_line` and
  has `gap_seconds`. The second is under 10 seconds.
- **`two-days.log`:** its 45 seconds lie across midnight, and the two
  times of the gap are on two days.
- **`late-burst.log`:** the longest gap is the one of its facts. No gap of
  the answer has `false_gap_seconds`, with a `limit` of 100.
- **Every file of `testdata/` with a family,** with a `limit` of 100: the
  gaps equal those of a naive calculation that holds every record in
  memory, measures from the clock and sorts. Syslog files are asked with
  the year of their facts.
- **Equal gaps.** `crlf.log` has two gaps of the same length: the earlier
  one is first. With a `limit` of 1, it is the one that stays.
- **Eleven equal gaps and a limit of ten,** in a file made in the test.
- **`min_seconds`:** 30 on `datetime.log` gives one gap and a `total` of
  1. 90 gives it too, and 90.000001 gives none. 0 gives every gap. 0.5
  gives the gaps of at least 500,000 microseconds.
- **`total`** on `datetime.log` is 49 without a minimum.
- **An interval:** on `datetime.log`, from the time of the record after
  the 90 seconds to the end, the gaps are those of a naive calculation
  over these records, and the 90 seconds are not among them. An interval
  that starts inside the 90 seconds does not hold that gap either: its
  first record has none.
- **A record with a stack trace before the gap:** on `stacktrace.log`, the
  `before` of the longest gap names the first line of that record, and the
  text is that line.
- **One record, and none:** no gaps, a `total` of 0, and the note.
- **A long line before a gap:** made in the test, 3,000 characters `ā`.
  The text has 200 characters, and `cut_bytes` says how many bytes are
  missing.
- **`access.log`:** the times end with `Z`, and the gap is 90 seconds.
- **`no-timestamps.txt`:** the error.
- **The options:** each wrong one with its message.

The planted gaps, on generated logs of 4 MB with three different seeds:

- **The five longest gaps** are the five of the facts: the same
  `after_line` and `next_line`, and the same seconds. Their order is 120,
  90, 60, 45 and 30 seconds.
- **`total`** with a `min_seconds` of 1 is 5.
- **The sixth gap** is 0.04 seconds or less.

## The speed

One test that is ignored by default. On `target/bench/gen-1gb.log`, with
the index already in the store, it asks for the gaps of the whole file
five times, compares the five longest with `gen-1gb.log.facts.json`, and
prints the seconds of each run. It skips with a message when the file is
not there.

```powershell
cargo test --release -p liepa-log-core -- --ignored --nocapture
```

The walk alone was measured in prompt 3. Report both numbers. The
collector costs a few nanoseconds for each record. If `find_gaps` is more
than 0.05 seconds slower than the walk alone, say where the time goes
before changing anything.

## Rules

- `core` gains no dependency.
- No statistics and no histogram. Those are prompt 6.
- No command line. That is prompt 9.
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

1. Keep the later of two equal gaps, and see the `crlf.log` test fail.
2. Name the record right before a gap as `before`, and not the record that
   set the clock, and see the naive comparison fail on `late-burst.log` or
   `out-of-order.log`.
3. Count in `total` only the gaps that were kept, and see the `total` test
   fail.
4. Compare `min_seconds` with "longer than" and not "at least", and see
   the test of 90 seconds fail.

## Report back

- The JSON of `find_gaps` for `stacktrace.log`, and for `late-burst.log`
  with a `limit` of 3.
- The five gaps of the 1 GB file, and the times.
- How the collector keeps its gaps, in two sentences.
- Whether the JSON example of this prompt was right. It was calculated by
  hand.
- Anything you had to decide that the README tables did not settle.
