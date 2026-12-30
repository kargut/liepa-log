# Prompt 6: Describe and lines

An assistant that is handed a log asks two things first: what is this file,
and show me some of it. Build those two questions in the core: `describe`
and `read_lines`. Each returns one result that the command line, the MCP
server and the HTTP server will all print as the same JSON, so the names of
the fields are settled here.

Read these first, and take the decisions from them:

- `docs/prompts/step-2/README.md`: "Before you start", "Five changes to the
  plan's first outline", and the tables "Time" and "The two questions".
  Those are the choices. This prompt is the procedure.
- `docs/architecture.md`: "Lines and records", "Results" and "One question,
  four names".
- `docs/mcp-notes.md`: "The tool" and "What step 5 should do differently".
  The clients hand the model the structured result, so the JSON is what an
  assistant reads.

Then read `core/src/` as prompts 2 to 5 left it: the store, the index, the
line reader and the error type.

Look up the current stable version of `serde` on crates.io. The workspace
already names it for `app` and `testgen`.

Where this prompt and a README table disagree, stop and report it.

## The shape of a question

Both questions are plain functions. Each takes the store, a path as the
caller wrote it, and its options, and returns a result or an error. The
result is a struct that derives `Serialize`. A field that is absent is left
out of the JSON, with one exception: `format` is `null` for a file without
timestamps, so that an assistant sees the fact.

## `describe`

This is the result for `testdata/datetime.log`, and the order of the fields:

```json
{
  "file": "testdata/datetime.log",
  "bytes": 3842,
  "lines": 50,
  "records": 50,
  "line_ends": "lf",
  "longest_line_bytes": 101,
  "format": {
    "time_format": "datetime@start",
    "family": "datetime",
    "place": "start",
    "zone": "none",
    "example": "2026-03-14 09:15:01,207",
    "source": "detected",
    "sampled_lines": 50,
    "matched_lines": 50
  },
  "first_record": {
    "line": 1,
    "time": "2026-03-14T09:15:01.207",
    "text": "2026-03-14 09:15:01,207"
  },
  "last_record": {
    "line": 50,
    "time": "2026-03-14T09:18:25.649",
    "text": "2026-03-14 09:18:25,649"
  },
  "out_of_order": 0,
  "lines_before_first_record": 0,
  "notes": []
}
```

- **`file`** is the path as the caller wrote it.
- **`line_ends`** is `lf`, `crlf`, `mixed`, or `none` for a file with no
  line end at all.
- **`longest_line_bytes`** does not count the line end.
- **`time_format`** is the text that `--time-format` takes back.
- **`place`** is `start`, `column 8` or `bracket`.
- **`zone`** is `none`, `utc`, or an offset such as `+02:00`.
- **`source`** is `detected` or `given`.
- **`time`** is in the form of the README table "Time", row "Written
  back". **`text`** is the timestamp as the file writes it, with invalid
  UTF-8 replaced.
- **`first_record` and `last_record`** are left out when the file has no
  record.

The notes are whole sentences, in this order, each only when it applies:

| When | Note |
|---|---|
| The file has no format | `No timestamps found in the sampled lines. Pass a time format, or read the file by lines.` |
| The family is `syslog` and the year came from the modified time | `The timestamps have no year. The last record was given the year 2026, from the file's modified time. Pass a year when that is wrong.` |
| The family is `syslog` and the year was given | `The timestamps have no year. The last record was given the year 2026, as asked.` |
| Records are out of order | `3 records are earlier than the record before them.` |
| The file is empty | `The file is empty.` |

## `read_lines`

The options: `start`, `count`, `last` and `max_bytes`, each optional, and
the two options of the store.

- **Neither `start` nor `last`:** from line 1.
- **`start`** is 1 or more. Zero is an error that says lines are numbered
  from 1.
- **`last`** is the last N lines of the file. With `start` it is an error.
  With `count` it is an error too.
- **`count` and `last`** are 1 to 1,000. `max_bytes` is 1 to 262,144. A
  value outside is an error that names the limit. Nothing is clamped
  without a word.

This is the result for the last three lines of a file, where the middle one
is long:

```json
{
  "file": "testdata/example.log",
  "lines_in_file": 50,
  "total": 3,
  "returned": 3,
  "truncated": false,
  "lines": [
    { "line": 48, "text": "2026-03-14 09:18:20,114 [main] INFO  Closing" },
    { "line": 49, "text": "2026-03-14 09:18:22,930 [main] DEBUG payload=", "cut_bytes": 5120 },
    { "line": 50, "text": "2026-03-14 09:18:25,649 [main] INFO  Exit code 0" }
  ]
}
```

- **`total`** is the number of lines that were asked for and exist. Lines
  48 to 97 of a file of 50 lines are 3.
- **`returned`** is the number of lines in the answer.
- **`truncated`** is true when `returned` is smaller than `total`. Only the
  byte limit does that.
- **`next_line`** is the number of the line after the last one returned. It
  is left out when that was the last line of the file.
- **A `start` after the end** gives no lines, a `total` of 0 and no
  `next_line`. `lines_in_file` tells the caller where the end is.

How the lines are read:

1. Ask the store for the index. This is where a changed file is noticed.
2. Find the last checkpoint at or before the first line asked for, seek to
   its offset, and start the line reader there. It reads at most 4,095
   lines before the first one asked for.
3. Read no further than the size the index knows.
4. Stop after the last line asked for, or when the next text would take
   the answer over `max_bytes`. The first line is always returned.

How a line becomes text:

- **At most 2,000 characters.** Work on the first 8,000 bytes of the line
  and no more, so that a line of 1 MB costs the same as a short one.
- **Invalid UTF-8 is replaced** with U+FFFD, one for each run of bytes that
  the standard library replaces.
- **A character that is cut by the 8,000 bytes** is not an invalid one. It
  is left out.
- **`cut_bytes`** is the full length of the line in bytes minus the bytes
  of the line that the text stands for. It is left out when nothing was
  cut. It counts the bytes that the line reader skipped in a line over
  1 MB.
- **The text has no line end** and no `\r` before it.

## Errors

Every error the two questions can return has a message that says what to do
next, as the architecture asks. Look at each message of the error type once
more with that question. A path in a message is the path as the caller
wrote it.

## Tests

`describe`:

- **Every file in `testdata/` with a facts file:** the lines, the records,
  the family, the place, and the first and the last record with line, time
  and text. The test walks the folder.
- **The JSON of `testdata/datetime.log`,** pretty-printed, equals the text
  above, byte for byte. This test fixes the names and the order.
- **`line_ends`:** `crlf.log` is `crlf`. `no-newline.log` is `lf`. A file
  made in the test with both is `mixed`. One line without an end is `none`.
- **The notes:** `no-timestamps.txt`, `syslog.log` with and without a
  year, `out-of-order.log`, an empty file. And no note for `datetime.log`.
- **`format` is `null`** in the JSON of `no-timestamps.txt`, and the record
  fields are not there.
- **`iso-offset.log`:** the zone is `+02:00`, and the times end with `Z`.
- **A given format:** `source` is `given`, and `time_format` is the text
  that was passed.

`read_lines`, against a naive split of the bytes:

- **By number:** the first lines, lines in the middle, the last line, a
  range that runs over the end, a start after the end.
- **From the end:** fewer than the file has, exactly as many, and more.
- **Around a checkpoint.** On a generated log of 4 MB: lines 4,095 to
  4,099, one at a time and as one range. And every line of a small file
  with checkpoints every 4 lines.
- **The byte limit.** `max_bytes` of 300 on `datetime.log`: the texts add
  up to 300 bytes at most, `truncated` is true, and asking again from
  `next_line` until it is absent gives every line of the file once.
- **The first line is always returned,** with a `max_bytes` of 1.
- **A long line.** A line of 3,000 characters `ā`, made in the test: the
  text has 2,000 characters and `cut_bytes` is 2,000. A line of exactly
  2,000 characters has no `cut_bytes`.
- **A line of 3 MB:** the text has 2,000 characters, and the text and
  `cut_bytes` add up to the length of the line.
- **`invalid-utf8.log`:** lines 3 and 6 each hold one U+FFFD, and the other
  lines hold none.
- **`crlf.log`:** no text has a `\r`. **`bom.log`:** the text of line 1
  starts with `2`.
- **`no-timestamps.txt`** is read like any other file.
- **An empty file:** no lines, `lines_in_file` of 0, no error.
- **A file that grows:** read the last 5, add 3 lines, read the last 5
  again. The answer ends with the new lines.
- **The options:** each wrong one with its message.
- **The JSON of one answer** with a cut line and a `next_line`, compared
  with text written in the test.

## The speed

One test that is ignored by default. On `target/bench/gen-1gb.log`, with the
index already in the store: the last 50 lines, lines from the middle, and
line 1, each a hundred times. It prints the slowest and the median of each.
It skips with a message when the file is not there.

```powershell
cargo test --release -p liepa-log-core -- --ignored --nocapture
```

The limit of the step is 100 ms for lines near the end. Report the numbers.

## Rules

- `core` gains `serde` with `derive`, through the workspace. Not
  `serde_json`: the JSON tests use it as a development dependency.
- No JSON schema. That is step 5.
- No command line. That is prompt 7.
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

1. Start the line reader at the checkpoint after the line asked for, and
   see the checkpoint tests fail.
2. Cut a long line at 2,000 bytes and not characters, and see the long-line
   test fail.
3. Rename one field of `describe`, and see the JSON test fail.
4. Return the line that goes over `max_bytes`, and see the byte limit test
   fail.

## Report back

- The JSON of `describe` for `stacktrace.log`, `syslog-newyear.log` and
  `no-timestamps.txt`.
- The JSON of `read_lines` for the last 3 lines of `invalid-utf8.log`.
- The times on the 1 GB file.
- Every error message, as a list.
- Anything you had to decide that the README tables did not settle.
