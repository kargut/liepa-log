# Prompt 9: The five commands

The core answers five questions about time, and nobody can ask them yet.
Replace five of the ten stubs with real commands: `at`, `range`, `gaps`,
`stats` and `timeline`. Each prints text for a person, or with `--json`
the result of the core as it is.

Read these first, and take the decisions from them:

- `docs/prompts/step-3/README.md`: "Before you start" and the tables "Time
  arguments", "The five questions" and "The commands". Those are the
  choices. This prompt is the procedure.
- `docs/architecture.md`: "The parts" and "One question, four names".

Then read:

- `app/src/main.rs`, `app/src/command.rs`, `app/src/describe.rs` and
  `app/src/lines.rs`: how a command takes its arguments, writes an answer,
  says what it left out, and ends.
- `app/tests/cli.rs`, `app/tests/describe.rs` and `app/tests/lines.rs`,
  for the helpers that run the binary.
- The five functions of prompts 4 to 7 in `core/src/`, with their options,
  results and errors.

Where this prompt and a README table disagree, stop and report it.

## The arguments

```
liepa-log at <FILE> <TIME> [--context <N>]
liepa-log range <FILE> [--from <TIME>] [--to <TIME>] [--contains <TEXT>]
                       [--limit <N>] [--max-bytes <N>] [--start-line <N>]
liepa-log gaps <FILE> [--from <TIME>] [--to <TIME>] [--limit <N>]
                      [--min-seconds <SECONDS>]
liepa-log stats <FILE> [--from <TIME>] [--to <TIME>] [--limit <N>]
liepa-log timeline <FILE> [--from <TIME>] [--to <TIME>] [--bucket <WIDTH>]
```

All five also take `--time-format <FORMAT>`, `--year <YEAR>` and `--json`,
as `describe` does.

- **A time is passed to the core as text.** The core reads it, so the
  message for a wrong one is the core's. A time with a space needs quotes
  in the shell, and that is the user's business.
- **`--from` and `--to`** are the same two options in four commands.
  Write them once, as `command.rs` has the options of the time format.
- **Numbers are parsed by clap.** A value that is a number and outside
  its limits goes to the core, which has the message. `--min-seconds`
  takes a number with a point.
- **The bucket width** is read by the core.
- **The help of each option** is one line. The help of a time shows two
  forms: `2026-03-14T11:52:02` and `11:52`. The help of `--bucket` shows
  `1m` and says that the width is chosen when it is left out.
- **The file** is passed to the core as it was written.

Each command gets its own module. `main.rs` keeps the list of commands
and the five stubs that are left: `list`, `similar`, `search`, `mcp` and
`serve`.

## Text output

A duration is written in seconds, with 0, 3 or 6 digits after the point,
the fewest that lose nothing, and ` s` after it: `90 s`, `8.805 s`,
`0.000250 s`. Make it from the whole microseconds that a duration of the
core holds, not from a floating point number, and write the function
once.

Numbers are printed plain, with no separator. Times are printed as the
result has them.

### `at`

For `testdata/datetime.log 09:17:00 --context 1`:

```
asked: 2026-03-14T09:17:00
found: line 27, 2026-03-14T09:17:39.617, 39.617 s after the time asked
26  2026-03-14 09:16:09,617 [worker-2] WARN  Lock on table payments still held, next check in 90 s
27  2026-03-14 09:17:39,617 [worker-2] INFO  Lock on table payments acquired after 97 s
28  2026-03-14 09:17:39,632 [worker-2] INFO  Writing 890 rows to table payments
```

- The `found` line ends with `at the time asked`, with `<duration> after
  the time asked` or with `<duration> before the time asked`.
- The lines are printed as `lines` prints them, cut lines too.
- Each note follows the `found` line as `note: <the note>`.
- When the lines were truncated, one line goes to stderr:
  `liepa-log: at: 3 of 11 lines fit in 8192 bytes`.

### `range`

For `testdata/datetime.log --from 09:16 --to 09:17:40`:

```
24  2026-03-14 09:16:02,617 [worker-2] WARN  Table payments is locked by backup-job, waiting
25  2026-03-14 09:16:05,607 [scheduler] WARN  Job morning-import has run longer than the planned 60 s
26  2026-03-14 09:16:09,617 [worker-2] WARN  Lock on table payments still held, next check in 90 s
27  2026-03-14 09:17:39,617 [worker-2] INFO  Lock on table payments acquired after 97 s
28  2026-03-14 09:17:39,632 [worker-2] INFO  Writing 890 rows to table payments
```

- One line for each record: the number of its first line, two spaces, the
  text.
- A record with lines under it ends with a space and `[+9 lines]`, or
  `[+1 line]`. A cut line has its `[+<n> bytes]` before that.
- Nothing else goes to stdout: a pipe gets clean lines.
- When the answer is truncated, one line goes to stderr:
  `liepa-log: range: 50 of 812 records shown. Go on with --start-line 4810`.
- When no record is in the answer, stdout is empty and the note of the
  core goes to stderr: `liepa-log: range: The interval holds no record.
  The file covers ...`. The exit code is 0.
- Every other note goes to stderr too, each as its own line, after the
  answer.

### `gaps`

For `testdata/datetime.log --limit 2`:

```
90 s  line 26 to 27  2026-03-14T09:16:09.617 to 2026-03-14T09:17:39.617
26  2026-03-14 09:16:09,617 [worker-2] WARN  Lock on table payments still held, next check in 90 s
8.805 s  line 23 to 24  2026-03-14T09:15:53.812 to 2026-03-14T09:16:02.617
23  2026-03-14 09:15:53,812 [worker-1] INFO  Finished invoices-0313.csv: 2400 rows written, 0 rejected
```

- Two lines for each gap. The first has the duration, the two lines and
  the two times, with two spaces between the three parts. The second is
  the record before the gap, as `lines` prints a line.
- When the answer is truncated, one line goes to stderr:
  `liepa-log: gaps: the 2 longest of 49 gaps`. With `--min-seconds`:
  `the 10 longest of 31 gaps of 0.500 s or more`.
- The notes go to stderr, as in `range`.

### `stats`

For `testdata/datetime.log`:

```
file: testdata/datetime.log
time format: datetime@start
records: 50
gaps: 49
out of order: 0
min: 0 s
max: 90 s
mean: 4.172286 s
p50: 1.880 s
p90: 6.460 s
p95: 7.630 s
p99: 89.700 s
percentile error: 1%
outliers: 1 gap of 9.961472 s or more
90 s  line 26 to 27  2026-03-14T09:16:09.617 to 2026-03-14T09:17:39.617
26  2026-03-14 09:16:09,617 [worker-2] WARN  Lock on table payments still held, next check in 90 s
```

- One `name: value` on a line, as `describe` prints. After `time format`
  come `from:` and `to:`, each only when it was given, and `lines: 24 to
  28` when one of them was.
- The outliers follow their line in the form of `gaps`. `outliers: 0 gaps
  of 9.961472 s or more` has nothing under it.
- With no gap, the output ends after `gaps: 0`.
- Each note follows as `note: <the note>`, at the end.
- When the list of outliers is truncated, one line goes to stderr:
  `liepa-log: stats: the 10 longest of 57 outliers`.

### `timeline`

For `testdata/datetime.log`, the first 13 lines of 52:

```
file: testdata/datetime.log
time format: datetime@start
bucket: 5s (chosen)
records: 50
errors: 4
warnings: 7
info: 39
debug: 0
without level: 0
time                 records  errors  warnings  info  debug
2026-03-14T09:15:00        4       0         0     4      0
2026-03-14T09:15:05        5       0         0     5      0
2026-03-14T09:15:10        2       0         1     1      0
```

- The head is `name: value` lines, with `from:`, `to:` and `lines:` as in
  `stats`. The bucket says `(chosen)` or `(given)`.
- Each note follows the head as `note: <the note>`, before the table.
- The table has one row for each bucket. A column is as wide as its
  longest cell, the name included. The time is at the left, the numbers
  are at the right of their columns, and two spaces stand between two
  columns. No line ends with a space.
- With no bucket, the table is left out, the name line too.

## JSON output

`serde_json::to_string_pretty` of the result, and one `\n`. Nothing else
goes to stdout, and nothing goes to stderr on success.

## Writing

As in `describe` and `lines`, with the functions of `command.rs`:

- **Bytes, not the console's encoding.** UTF-8 with `\n`, on both
  systems.
- **One buffered writer** over the locked stdout.
- **A closed pipe is not an error.** `println!` is not used.
- **An error of the core** is printed as `liepa-log: <command>:
  <message>` on stderr, with exit code 1.

## Tests

Change `app/tests/cli.rs`:

- The help still lists twelve commands in the same order.
- The test of the stubs covers the five that are left.

New test files in `app/tests/`, one for each command. The tests run the
binary from the folder of the `app` crate, so the sample files are at
`../testdata/`. Use forward slashes.

`at`:

- The text for `../testdata/datetime.log 09:17:00 --context 1` equals the
  block above, byte for byte.
- `--json` for the same call parses, ends with one `\n`, and has the
  record of line 27.
- A time in the file's own form, in quotes: `"2026-03-14 09:16:05,607"`
  is found `at the time asked`, on line 25.
- A time after the last record: `before the time asked`.
- `syslog.log "Mar 14 09:16:00" --year 2026`: the note about the year is
  there.
- `access.log 09:16`: the note about the zone is there.
- `two-days.log 00:01`: exit code 1, and the message names both days.
- `datetime.log nonsense`: exit code 1, and the message shows the forms.
- `no-timestamps.txt 09:16`: exit code 1, and the message.
- No time argument: exit code 2.

`range`:

- The text for `--from 09:16 --to 09:17:40` equals the block above.
- `--limit 2`: two lines, and the stderr line names `--start-line 26`.
  Running again from there until no such line comes gives the five
  records once.
- `--contains ERROR` on `datetime.log`: four lines.
- `stacktrace.log` with no ends: the records with a stack trace end with
  `[+<n> lines]`, with the numbers of its facts.
- An empty interval: nothing on stdout, the note on stderr, exit code 0.
- `--from 09:17 --to 09:16`: exit code 1, and the message.
- `--json`: `interval.records`, `total`, `returned` and the lines.
- `--limit 0` and `--limit 1001`: exit code 1, each with its message.

`gaps`:

- The text for `--limit 2` equals the block above, and the stderr line is
  `liepa-log: gaps: the 2 longest of 49 gaps`.
- `--min-seconds 30`: one gap, and nothing on stderr.
- `--min-seconds 0.5 --limit 1`: the stderr line with `0.500 s or more`.
- `--min-seconds -1`: exit code 1, and the message.
- `late-burst.log`: the first gap is the one of its facts, and the note
  about records out of order is on stderr.
- `--json` for each of the five easy logs: the first gap is after
  `gap_after_line` and has `gap_seconds`.
- A file of one line: nothing on stdout, the note on stderr, exit code 0.

`stats`:

- The text for `datetime.log` equals the block above.
- `--from 09:17`: the `from:` line and the `lines:` line are there.
- `--json`: `gaps`, the minimum, the maximum and `percentile_error`.
- A file of one line: the output ends after `gaps: 0`, and the note
  follows it.

`timeline`:

- The text for `datetime.log` starts with the block above, has 52 lines,
  and no line ends with a space.
- `--bucket 1m`: four rows, and `bucket: 1m (given)`.
- `--bucket 2m`: exit code 1, and the message lists the widths.
- A file made by the test with a record at 09:00 and one at 10:00, with
  `--bucket 1s`: exit code 1, and the message names `5s`.
- `access.log`: the note that no level was found.
- `--json`: the buckets add up to `totals.records`.

All five:

- A closed pipe, for `range` and `timeline`: start the binary on a
  generated file of 4 MB with the highest limits, or with `--bucket 15s`,
  read one line of its output and close the pipe. The process ends on its
  own, and stderr has no `panicked`.
- `utf16.log`, a missing file and a folder: exit code 1, each with its
  message, and nothing on stdout. Once for each command.
- `--time-format nonsense`: exit code 1. Once for each command.

## Rules

- `app` gains no dependency. If it needs one, stop and report it.
- No `--root`, and no check of folders. That is step 4.
- No colour, no pager, no progress line, no chart in the terminal.
- The five other commands stay stubs.
- Nothing under `core/` changes, with one exception: a message that reads
  badly behind `liepa-log: <command>:` is reworded there, with its test.
  If a result lacks what the text output needs, stop and report it.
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
cargo run --quiet -- at testdata/stacktrace.log 09:16:35
```

```powershell
cargo run --quiet -- range testdata/late-burst.log --limit 8
```

```powershell
cargo run --quiet -- gaps testdata/syslog-newyear.log --year 2027 --limit 3
```

```powershell
cargo run --quiet -- stats testdata/syslog.log --year 2026
```

```powershell
cargo run --quiet -- timeline testdata/levels.log
```

```powershell
cargo run --quiet -- timeline testdata/two-days.log --bucket 1d --json
```

```powershell
cargo run --quiet -- at testdata/no-timestamps.txt 09:16; $LASTEXITCODE
```

Then confirm the tests can fail, restoring the code after each:

1. Print a duration from the floating point number with three digits,
   and see the `stats` text test fail on the mean.
2. Write the stderr line of a truncated `range` to stdout, and see the
   paging test fail.
3. Pad the last column of the timeline with a space, and see its text
   test fail.
4. Use `println!` in `timeline`, and see the closed pipe test fail.

## Report back

- The output of `--help` for each of the five commands.
- The output of the seven commands above.
- Whether the closed pipe tests are steady: run them twenty times.
- Whether the five text examples of this prompt were right. They were
  calculated by hand.
- Anything in the text output that reads badly to you.
- Anything you had to decide that the README tables did not settle.
