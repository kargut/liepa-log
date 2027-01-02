# Prompt 7: Levels and the timeline

"How many records, errors and warnings per minute?" shows at a glance when
a log got loud and when it went quiet. Build two things in the core: a
small detector that finds the level of a record near its timestamp, and
`timeline`, which counts the records of each level in buckets of time. The
timeline picks its own bucket width, and it does so in one pass over a
file whose length in time it does not know when it starts.

Read these first, and take the decisions from them:

- `docs/prompts/step-3/README.md`: "Before you start", "Six changes to the
  plan's first outline", and the tables "The five questions", there the
  part on `timeline`, and "Levels". Those are the choices. This prompt is
  the procedure.
- `docs/architecture.md`: "Results".
- `testdata/README.md`: the level keys of the facts, and the row of
  `levels.log`.

Then read in `core/src/` what prompts 3 to 6 added: the walk, what the
results share, and how a collector is written. Read `testdata/levels.log`
with its facts, and `testgen/src/facts.rs` for the counts of the levels
that the generator plants.

Where this prompt and a README table disagree, stop and report it.

## The level of a record

One function gets the bytes of the first line of a record, and where its
timestamp starts and how long it is. It returns one of four levels, or
none: error, warning, info, debug.

- **The words** are those of the README table, with the level that each
  counts as. Letters match in any case. Only ASCII letters are folded.
- **A word counts when it stands alone:** the byte before it and the byte
  after it is not a letter, not a digit, and none of `_`, `-`, `.` and
  `/`. The start and the end of the window count as standing alone.
- **Two windows.** When the timestamp does not start at byte 0: the 64
  bytes before it, or all bytes before it when there are fewer. Then the
  64 bytes after its last byte, or what the line has.
- **The first window that holds a word decides.** In a window, the word
  that starts first decides. `WARNING` is one word and not `WARN` with a
  rest: the rest is letters, so `WARN` does not stand alone there.
- **A word that a window cuts** is not a word.
- **The bytes that the line reader hands on** are enough. No line is read
  again.

It is called for every record of a file, twelve million times for 1 GB. So:

- **No allocation,** no regular expression, no lower-case copy.
- **Most lines have the level at the same place.** A caller that keeps
  where the last level was found can look there first. Whether that pays
  is a measurement, see "The speed".

## The buckets

A bucket width is one of the seventeen of the README table. A caller
writes it as text: `1s`, `5m`, `1h`, `7d`. Build a type for it that reads
that text and writes it back. Anything else is an error that lists the
seventeen:
`"2m" is not a bucket width. The widths are 1s, 5s, 15s, 30s, 1m, 5m, 15m,
30m, 1h, 3h, 6h, 12h, 1d, 7d, 28d, 364d and 3640d`.

The bucket of a record is the clock at the record, in whole microseconds,
divided by the width with the rest dropped. A bucket is named by the time
where it starts.

The collector does not know the first and the last time before it starts.
Prompt 8 feeds it from the pass that builds the index, and that pass has
not seen the end of the file. So it counts like this:

- **It starts at the narrowest width it can use:** `1s`, or the width the
  caller named.
- **It holds at most 1,000 buckets,** from the bucket of the first record
  on, each with five counters.
- **When a record falls past the 1,000th bucket,** it moves to the next
  wider width: the buckets that share a wider one are added up. It moves
  again until the record fits. Every width is a whole multiple of the one
  before, and every bucket starts at a multiple of its width, so nothing
  is counted in a wrong bucket.
- **At the end, when nobody named a width,** it moves on until at most 60
  buckets are left.
- **At the end, when the caller named a width** and the collector had to
  leave it, the answer is an error:
  `a bucket of 1s gives 3601 buckets, and a timeline holds 1000 at most.
  Pass a bucket of 5s or wider, or a shorter interval`. The width it names
  is the narrowest that gives 1,000 buckets or fewer. The first number
  needs the first and the last record, which the collector has.
- **The memory is fixed:** the place for 1,000 buckets is made once.

## The question

The options: `from`, `to`, `bucket`, and the two options of the store.

This is the start of the result for `testdata/datetime.log`, and the order
of the fields. The file has 42 buckets of five seconds:

```json
{
  "file": "testdata/datetime.log",
  "time_format": "datetime@start",
  "interval": {
    "first_line": 1,
    "last_line": 50,
    "records": 50
  },
  "bucket": "5s",
  "bucket_seconds": 5,
  "bucket_source": "chosen",
  "totals": {
    "records": 50,
    "errors": 4,
    "warnings": 7,
    "info": 39,
    "debug": 0,
    "without_level": 0
  },
  "buckets": [
    { "time": "2026-03-14T09:15:00", "records": 4, "errors": 0, "warnings": 0, "info": 4, "debug": 0 },
    { "time": "2026-03-14T09:15:05", "records": 5, "errors": 0, "warnings": 0, "info": 5, "debug": 0 },
    { "time": "2026-03-14T09:15:10", "records": 2, "errors": 0, "warnings": 1, "info": 1, "debug": 0 }
  ],
  "notes": []
}
```

- **`bucket_source`** is `chosen` or `given`.
- **`totals`** has the five counts of the whole interval, and the records
  in which no level was found. The four levels and `without_level` add up
  to `records`, and `records` equals the count of the interval.
- **`buckets`** holds every bucket from the one of the first record to the
  one of the last, the empty ones too. In `datetime.log` the buckets from
  `09:16:10` to `09:17:30` are empty: that is its gap of 90 seconds.
- **`time`** is where the bucket starts, in the form of all times.
- **A timeline is whole.** It has no `total`, `returned` and `truncated`:
  more than 1,000 buckets are an error, and fewer are all there.
- **An interval with no record** has no buckets, totals of zero, and the
  note of prompt 4. Its `bucket` is the width that was given, or `1s`.

The notes, each only when it applies, after the two notes that every
result of this step can have:

| When | Note |
|---|---|
| Records of the interval are out of order | `3 records of the interval are earlier than a record before them. Each counts at the time of the latest record before it.` |
| No record of the interval has a level | `No level was found in the records. The timeline counts records only.` |

## Tests

The level, with lines written in the test:

- **Each word of the table,** in capitals, in lower case and with a
  capital first letter.
- **Around the word:** a space, `[` and `]`, `<` and `>`, `=`, `:`, `"`,
  `|`, `(` and `)`, a comma, a tab, the start and the end of the line.
  Each is a level.
- **Not a word:** `_`, `-`, `.`, `/`, a letter or a digit before it, and
  each of them after it. `INFORMATION`, `errors`, `error_count`,
  `error-handler`, `error.log`, `/debug/vars`, `info2`.
- **`WARNING` is a warning and `ERR` is an error.** `ERROR` is not `ERR`
  with a rest.
- **The first word decides:** `INFO retry after ERROR` is info.
- **Before the timestamp wins:** `ERROR 2026-03-14 09:15:02 INFO text`
  with the timestamp at byte 6 is an error.
- **The window:** a word that ends at byte 64 after the timestamp is
  found. A word one byte further is not. The same for the window before.
- **A line that ends with the timestamp,** and one of 1 MB with no level.
- **Bytes that are not UTF-8** around a word do not stop it.

`levels.log`: every line has the level that its facts give. The test
reads the five level keys and `trap_lines`.

`timeline`:

- **The JSON for `datetime.log`** has the values above, its keys in that
  order, and 42 buckets. The buckets from `09:16:10` to `09:17:30` have
  no record.
- **Every file of `testdata/` whose facts have the level keys:** the
  totals equal the five keys, and `records` equals the records of the
  facts. Syslog files are asked with the year of their facts.
- **`access.log`:** no level, and the note.
- **The counts add up,** for every file with a family: the buckets add up
  to the totals, in each of the five counts.
- **Against a naive calculation,** for every file with a family and every
  width from `1s` to `1h` that gives 1,000 buckets or fewer: the buckets
  equal what a loop over all records gives, with the clock and the
  division written again in the test.
- **The chosen width,** with files made in the test. Records from
  09:15:00 to 09:15:59 give 60 buckets of `1s`. One more second gives 13
  buckets of `5s`. Records from 09:00:00 to 12:59:59 give 48 buckets of
  `5m`. Sixty days give 60 buckets of `1d`, and sixty-one give 9 or 10 of
  `7d`.
- **Where a bucket starts:** a record at 09:59:59.999999 and one at
  10:00:00 are in two buckets of `1h`. Buckets of `1d` start at midnight.
  In `iso-offset.log` that is midnight in UTC, and the times end with `Z`.
- **A named width:** `1m` on `datetime.log` gives 4 buckets, and
  `bucket_source` is `given`. `1h` gives one.
- **Too many buckets:** `1s` on a file made in the test with a record at
  09:00 and one at 10:00 is the error, and it names `5s`: 721 buckets.
- **A width that is none:** `2m`, `1 h`, `60s`, `0s`, an empty text. Each
  is the error with the list.
- **Moving to a wider width loses nothing.** A generated log of 4 MB,
  asked with each width that fits: each timeline adds up to the same
  totals, and the buckets of a wider one are the sums of the buckets of
  the narrower one.
- **The generator's levels:** on that log, `errors`, `warnings`, `info`
  and `debug` equal the `levels` of its facts, and `without_level` is 0.
- **`two-days.log`:** with `1d`, two buckets, on the two days of its
  facts.
- **`late-burst.log`:** the six records of the burst are in the bucket of
  the record above them, and the note is there.
- **An interval:** on `datetime.log`, from `09:17` on. The first bucket is
  the one of the first record of the interval, and `totals.records`
  equals `interval.records`.
- **An interval with no record,** and **`no-timestamps.txt`.**

## The speed

One test that is ignored by default. On `target/bench/gen-1gb.log`, with
the index already in the store, it asks for the timeline of the whole file
five times, compares the totals with the `levels` of
`gen-1gb.log.facts.json`, and prints the seconds of each run, the width
and the number of buckets. Then it does the same for a copy of
`target/bench/gen-100mb.log` in which the level of every record is
replaced by dashes of the same length, made by the test under `target/`:
a file where no window holds a level is the slow case. It skips with a
message when a file is not there.

```powershell
cargo test --release -p liepa-log-core -- --ignored --nocapture
```

The walk alone was measured in prompt 3. The timeline may cost 0.15
seconds more than the walk on the 1 GB file, and no more: prompt 8 adds
it to the pass that builds the index, and the two together have 0.82
seconds. Report the numbers. If it costs more, measure where the time
goes: looking first where the last level was found is the first thing to
try.

## Rules

- `core` gains no dependency.
- No floating point decides a bucket.
- The level is not added to the pass of the index. Only the timeline asks
  for it.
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

1. Take `-` out of the bytes that keep a word from standing alone, and
   see the `levels.log` test fail on the thread `error-handler`.
2. Look after the timestamp first, and see the test "before the timestamp
   wins" fail.
3. Put a record into the bucket of its own time and not of the clock, and
   see the `late-burst.log` test fail.
4. Choose the narrowest width with at most 61 buckets, and see the test
   of the chosen width fail.
5. When the collector moves to a wider width, add up the buckets from the
   first one on and not from a multiple of the wider width, and see the
   test "moving to a wider width loses nothing" fail.

## Report back

- The JSON of `timeline` for `levels.log`, and for `two-days.log` with
  `1d`.
- The totals, the width and the times for the 1 GB file, and the time for
  the file without levels.
- Whether looking first where the last level was found was needed, with
  the two numbers.
- Every line of a sample log where the level surprised you.
- Whether the JSON example of this prompt was right. It was calculated by
  hand.
- Anything you had to decide that the README tables did not settle.
