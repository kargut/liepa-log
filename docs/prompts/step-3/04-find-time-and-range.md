# Prompt 4: Find a time, read a range

"What was logged at 11:52:02?" and "What happened between 11:52 and
11:53?" are the two questions that grep cannot answer and that a person
asks first. Build them in the core: `find_time` and `read_time_range`.
Neither passes over the file. Each finds its place through the
checkpoints and reads a few lines. The names of the fields are settled
here, for all three interfaces.

Read these first, and take the decisions from them:

- `docs/prompts/step-3/README.md`: "Before you start", "Six changes to the
  plan's first outline", and the tables "Time arguments", "The clock and
  the interval" and "The five questions". Those are the choices. This
  prompt is the procedure.
- `docs/architecture.md`: "Results" and "One question, four names".
- `docs/mcp-notes.md`: "What step 5 should do differently". The clients
  hand the model the structured result, so the JSON is what an assistant
  reads.

Then read in `core/src/`: `describe.rs` and `read_lines.rs`, for the shape
of a question and its result, and what prompts 2 and 3 added: the time
arguments, the ends of an interval and the walk.

Where this prompt and a README table disagree, stop and report it.

## The shape of a question

As in step 2: a plain function that takes the store, the path as the
caller wrote it, and its options, and returns a result or an error. The
result derives `Serialize`. A field that is absent is left out of the
JSON. A time that a caller passes is text in the options, and the core
reads it.

What all five results of this step share. Build it once:

- **`file`:** the path as the caller wrote it.
- **`time_format`:** the format as the text that a time format takes back,
  such as `datetime@start`.
- **`interval`,** in the four questions that take one: `from` and `to` as
  they were read, each only when it was given, then `first_line`,
  `last_line` and `records`. An interval with no record has `records` of 0
  and no lines.
- **`notes`:** whole sentences, in the order of the table below.
- **A time** is written in the form of all times, with `Z` when the times
  of the file have a zone.
- **A duration** is a type that holds whole microseconds. It serializes
  as a JSON number of seconds: 90,000,000 microseconds are `90.0`, and
  8,805,000 are `8.805`. The commands of prompt 9 print it from the
  microseconds.
- **A record:** `line`, `time`, `text`, and `cut_bytes` when the text was
  cut. The text is made by the function that `read_lines` uses. Do not
  write a second one.

The notes, each only when it applies:

| When | Note |
|---|---|
| A time was read in the zone of the file, and that zone is an offset | `A time without a zone was read in the zone of the file, +02:00.` |
| The family is `syslog` | The note of `describe` about the year, in its two forms |
| `read_time_range`, and records of the interval are out of order | `3 records of the interval are earlier than a record before them. They are listed where they stand in the file.` |
| The interval holds no record | `The interval holds no record. The file covers 2026-03-14T09:15:01.207 to 2026-03-14T09:18:25.649.` |

The two times of the last note are the first record and the latest time of
the file.

## `find_time`

The options: the time as text, `context`, and the two options of the
store.

This is the result for `testdata/datetime.log`, the time `09:17:00` and a
`context` of 1, and the order of the fields:

```json
{
  "file": "testdata/datetime.log",
  "time_format": "datetime@start",
  "asked": "2026-03-14T09:17:00",
  "found": "after",
  "offset_seconds": 39.617,
  "record": {
    "line": 27,
    "time": "2026-03-14T09:17:39.617",
    "text": "2026-03-14 09:17:39,617 [worker-2] INFO  Lock on table payments acquired after 97 s"
  },
  "truncated": false,
  "lines": [
    { "line": 26, "text": "2026-03-14 09:16:09,617 [worker-2] WARN  Lock on table payments still held, next check in 90 s" },
    { "line": 27, "text": "2026-03-14 09:17:39,617 [worker-2] INFO  Lock on table payments acquired after 97 s" },
    { "line": 28, "text": "2026-03-14 09:17:39,632 [worker-2] INFO  Writing 890 rows to table payments" }
  ],
  "notes": []
}
```

- **The record** is the first one at or after the time asked. That is the
  first record of the interval that starts at the time and has no end, so
  prompt 3 finds it.
- **After every record:** the record is the last one of the file, `found`
  is `before`, and `offset_seconds` is under zero.
- **`found`** is `at` when the time of the record equals the time asked,
  to the microsecond.
- **`offset_seconds`** is the time of the record minus the time asked.
- **`context`** is 0 to 50, and 5 when not given. A value outside is an
  error that names the limits.
- **`lines`** are the lines from `context` before the first line of the
  record to `context` after it, as far as the file has them. They are read
  as `read_lines` reads them, with its default byte limit.
- **`truncated`** is true when that limit left lines out.

## `read_time_range`

The options: `from`, `to`, `contains`, `limit`, `max_bytes`, `start_line`,
and the two options of the store. Every one can be left out.

This is the result for `testdata/datetime.log` from `09:16` to `09:17:40`
with a `limit` of 2:

```json
{
  "file": "testdata/datetime.log",
  "time_format": "datetime@start",
  "interval": {
    "from": "2026-03-14T09:16:00",
    "to": "2026-03-14T09:17:40",
    "first_line": 24,
    "last_line": 28,
    "records": 5
  },
  "total": 5,
  "returned": 2,
  "truncated": true,
  "next_line": 26,
  "records": [
    { "line": 24, "time": "2026-03-14T09:16:02.617", "text": "2026-03-14 09:16:02,617 [worker-2] WARN  Table payments is locked by backup-job, waiting" },
    { "line": 25, "time": "2026-03-14T09:16:05.607", "text": "2026-03-14 09:16:05,607 [scheduler] WARN  Job morning-import has run longer than the planned 60 s" }
  ],
  "notes": []
}
```

- **`contains`** is written back after `interval`, when it was given. An
  empty text is an error.
- **A record matches** when its first line holds the text, byte for byte.
  Look in the bytes that the line reader hands on, not in the text that
  was cut for the answer.
- **`total`** is the number of records that match, from `start_line` on.
  Without `contains` it comes from the counts of the ends and needs no
  reading. With `contains` the walk reads the rest of the interval and
  counts.
- **`returned`** is the number of records in the answer, and `truncated`
  is true when it is smaller than `total`.
- **`next_line`** is the first line of the next record that matches and
  was not returned. It is left out when there is none. Passed as
  `start_line`, it gives the next answer.
- **`start_line`** is 1 or more. The answer starts at the first record of
  the interval that starts at or after that line. A line after the
  interval gives no records and a `total` of 0.
- **`more_lines`** of a record is the number of lines under it. It is left
  out when there are none. The last record of an answer needs a read up to
  the next record.
- **`limit`** is 1 to 1,000, and 50 when not given. **`max_bytes`** is 1
  to 262,144, and 8,192 when not given. It limits the sum of the texts,
  and the first record is always returned. A value outside is an error
  that names the limits.
- **`interval.records`** counts every record of the interval, whatever
  `contains` and `start_line` say.

How it reads:

1. Ask the store for the index.
2. Read the two times against the index, and find the two ends.
3. With `start_line`: find that line through the checkpoints, as
   `read_lines` does, and start the walk at the first record at or after
   it.
4. Walk. Stop when the answer is full, unless `contains` still has to be
   counted.

## Errors

- **`to` at or before `from`:** `to is not after from: 2026-03-14T09:17:00
  and 2026-03-14T09:16:00. Pass a later to, or leave one of them out`.
  The two times are written as they were read.
- **A file without timestamps:** the two messages of prompt 2.
- **A value outside its limits:** the message that `read_lines` has.
- **An empty `contains`:** `contains is empty. Pass the text to look for,
  or leave it out`.

An interval with no record is not an error. It is an empty answer with a
note.

## Tests

`find_time`:

- **The JSON for `datetime.log`** has the values above, and its keys in
  that order. The example keeps each line on one line to stay short:
  pretty-printing gives every field a line of its own. So compare the
  parsed values, and the order of the keys as they stand in the text. This
  test fixes the names and the order.
- **Every record of every file,** for each file of `testdata/` that has a
  family: asked for the time of record i, as the ISO text that the core
  writes, the answer is the first record with that time or a later one by
  the clock, and `found` is `at`. A naive calculation in the test says
  which. Syslog files are asked with the year of their facts.
- **Between two records:** `found` is `after`, and the offset is the
  difference.
- **Before the first record:** the first record, `after`.
- **After the last record:** the last record, `before`, and an offset
  under zero.
- **Two records with the same time:** `same_time_lines` of the facts of
  the five easy logs. Asked for that time, the answer is the first of the
  two.
- **`context`:** 0 gives one line. 5 near line 1 and near the last line
  gives fewer lines and no error. 51 is an error.
- **The record has a stack trace:** on `stacktrace.log`, the lines after
  it are lines of the trace.
- **A long line near the record:** a file made in the test where the line
  before the record has 20,000 bytes. `truncated` is true or the line is
  cut, and the record is in the answer.
- **`access.log`:** asked for `09:16`, the answer is the first record at
  or after `07:16:00Z`, and the note about the zone is there. Asked with
  `Z`, the note is not there.
- **`late-burst.log`:** asked for the time of the first line of the burst,
  the answer is not a line of the burst.
- **`no-timestamps.txt`:** the error.

`read_time_range`, against a naive calculation:

- **The JSON for `datetime.log`,** as above.
- **Every pair of records of `datetime.log` as the ends,** with a `limit`
  of 1,000: the lines of the records, in order, and `total`, `returned`
  and `interval.records`.
- **Paging.** `datetime.log` with a `limit` of 7, and again with a
  `max_bytes` of 300: asking again with `next_line` as `start_line` until
  it is absent gives every record of the interval once.
- **`contains`:** `ERROR` on each of the five easy logs gives what a naive
  search of the first lines gives. `total` counts every match of the
  interval, also when `limit` is 1.
- **`contains` and paging together:** `INFO` on `datetime.log` with a
  `limit` of 5.
- **`contains` is bytes:** `error` in lower case finds nothing in
  `datetime.log`. A text with `ā` finds the line of `iso8601.log` that
  `non_ascii_line` names.
- **`more_lines`:** on `stacktrace.log`, every record has the lines under
  it that the facts give. The last record of an answer with a `limit` of 1
  has them too.
- **`start_line`:** before the interval, on a record, on a line under a
  record, on the last record, after the interval.
- **No `from`, no `to`, and neither.**
- **An empty interval:** inside the 90 seconds of `datetime.log`. No
  records, a `total` of 0, and the note with the two times of the file.
- **`to` before `from`, and equal to it:** the error.
- **`out-of-order.log` and `late-burst.log`:** the records of an interval
  are in the order of the file, each with its own time, and the note says
  how many are out of order.
- **`iso-offset.log`:** the times end with `Z`. `from` without a zone is
  read in `+02:00`, and the note says so once, also when both ends were
  read that way.
- **A generated log of 4 MB:** an interval of ten minutes in the middle.
  The records equal the naive ones, and the bytes read from the file are
  far under its size.
- **A file that grows:** ask for the last minute, add records, ask again.
  The second answer has the new records.
- **The options:** each wrong one with its message.

## The speed

One test that is ignored by default. On `target/bench/gen-1gb.log`, with
the index already in the store: `find_time` at a hundred times spread over
the file, and `read_time_range` for a hundred intervals of one second with
the default limits. It prints the slowest and the median of each in
milliseconds. It skips with a message when the file is not there.

```powershell
cargo test --release -p liepa-log-core -- --ignored --nocapture
```

`read_lines` answers in under 1 ms there. Report the numbers. An answer
over 10 ms needs a reason.

## Rules

- `core` gains no dependency. `memchr` has a search for a text in bytes.
- No gap, no statistics, no timeline. Those are prompts 5 to 7.
- No regular expression, and no option to ignore the letter case.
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

1. Return the nearest record and not the first at or after the time, and
   see the tests of `find_time` fail.
2. Let `total` count only the records that were returned, and see the
   paging test fail.
3. Start the next page at the line after the last record and not at the
   next record that matches, and see `contains` with paging fail.
4. Rename one field of `interval`, and see the JSON test fail.

## Report back

- The JSON of `find_time` for `stacktrace.log` at `09:16:35`, and for
  `access.log` at `09:16`.
- The JSON of `read_time_range` for `stacktrace.log` with no ends and a
  `limit` of 4, and for `late-burst.log` over the burst.
- The times on the 1 GB file.
- Every error message and every note, as a list.
- Whether the two JSON examples of this prompt were right. They were
  calculated by hand.
- Anything you had to decide that the README tables did not settle.
