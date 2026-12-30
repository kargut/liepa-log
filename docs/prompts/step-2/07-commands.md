# Prompt 7: The two commands

The core can describe a file and read its lines, and nobody can ask it yet.
Replace two of the twelve stubs with real commands: `liepa-log describe`
and `liepa-log lines`. Each prints text for a person, or with `--json` the
result of the core as it is.

Read these first, and take the decisions from them:

- `docs/prompts/step-2/README.md`: "Before you start" and the tables "The
  two questions" and "The commands". Those are the choices. This prompt is
  the procedure.
- `docs/architecture.md`: "The parts" and "One question, four names".

Then read:

- `app/src/main.rs` and `app/src/generate.rs`, for how `gen` takes its
  arguments, reports an error and sets the exit code.
- `app/tests/cli.rs` and `app/tests/generate.rs`, for the helpers that run
  the binary.
- The two functions of prompt 6 in `core/src/`, with their options, results
  and errors.

Where this prompt and a README table disagree, stop and report it.

## The arguments

```
liepa-log describe <FILE> [--time-format <FORMAT>] [--year <YEAR>] [--json]
liepa-log lines <FILE> [--start <N>] [--count <N>] [--last <N>]
                       [--max-bytes <N>] [--time-format <FORMAT>]
                       [--year <YEAR>] [--json]
```

- **`--last` conflicts with `--start` and with `--count`** in clap, so the
  exit code is 2 and clap writes the message.
- **Numbers are parsed by clap.** A value that is a number and out of range
  goes to the core, which has the message.
- **The help of each option** is one line. The help of `--time-format`
  names the five families and shows `datetime@8`.
- **The file** is passed to the core as it was written.

Each command gets its own module beside `generate.rs`. `main.rs` keeps the
list of commands and the ten stubs that are left.

## Text output

`describe`, for `testdata/datetime.log`:

```
file: testdata/datetime.log
bytes: 3842
lines: 50
records: 50
line ends: lf
longest line: 101 bytes
time format: datetime@start (detected, 50 of 50 sampled lines)
zone: none
first record: line 1, 2026-03-14T09:15:01.207
last record: line 50, 2026-03-14T09:18:25.649
out of order: 0
lines before the first record: 0
```

- A file without a format has `time format: none` and no `zone`, `first
  record` or `last record` line.
- Each note follows as its own line: `note: <the note>`.
- Numbers are printed plain, with no separator.

`lines`:

```
48  2026-03-14 09:18:20,114 [main] INFO  Closing
49  2026-03-14 09:18:22,930 [main] DEBUG payload= [+5120 bytes]
50  2026-03-14 09:18:25,649 [main] INFO  Exit code 0
```

- The number, two spaces, the text. No padding.
- A cut line ends with a space and `[+<cut_bytes> bytes]`.
- When the answer is truncated, one line goes to stderr:
  `liepa-log: lines: 12 of 50 lines fit in 8192 bytes. Go on with --start 13`.
  An answer that is not truncated writes nothing to stderr.
- A start after the end prints nothing to stdout, and to stderr:
  `liepa-log: lines: the file has 50 lines`. The exit code is 0.

## JSON output

`serde_json::to_string_pretty` of the result, and one `\n`. Nothing else
goes to stdout, and nothing goes to stderr on success.

## Writing

- **Bytes, not the console's encoding.** The output is UTF-8, with `\n`,
  on both systems.
- **One buffered writer** over the locked stdout.
- **A closed pipe is not an error.** `liepa-log lines big.log | Select-Object
  -First 1` ends without a message and without a panic. `println!` panics
  there, so it is not used in these two commands.
- **An error of the core** is printed as `liepa-log: describe: <message>`
  or `liepa-log: lines: <message>` on stderr, with exit code 1.

## Tests

Change `app/tests/cli.rs`:

- The help still lists twelve commands in the same order.
- The test of the stubs covers the ten that are left.

New test files in `app/tests/`, one for each command. The tests run the
binary from the folder of the `app` crate, so the sample files are at
`../testdata/`. Use forward slashes, which both systems take.

`describe`:

- The text for `../testdata/datetime.log` equals the block above, with the
  path changed, byte for byte.
- `--json` for the same file parses as JSON, ends with one `\n`, and its
  fields equal the facts of the file.
- `--json` for `stacktrace.log`, `crlf.log` and `access.log`: the lines,
  the records and the format against their facts.
- `no-timestamps.txt`: exit code 0, `time format: none`, and the note.
- `syslog.log --year 2026`: the first record is in 2026, and the note says
  the year was given.
- `datetime.log --time-format datetime@start`: the source is `given`.
- `datetime.log --time-format epoch`: exit code 1, and the message.
- `--time-format nonsense`: exit code 1, and the message lists the five
  families.
- `utf16.log`, a missing file and a folder: exit code 1, each with its
  message, and nothing on stdout.
- No file argument: exit code 2.

`lines`:

- No option: the first lines of `datetime.log`, as `number  text`.
- `--start 48 --count 2`, `--last 3`, and `--start 48` on a file of 50
  lines.
- `--start 99`: nothing on stdout, the message on stderr, exit code 0.
- `--max-bytes 300`: the stderr line names the next start, and running
  again from there until no stderr line comes gives every line once.
- `--json --last 3`: parses, and `total`, `returned` and the line numbers
  are right.
- `invalid-utf8.log`: the output is valid UTF-8.
- `crlf.log`: the output has no `\r`.
- A file with a long line, written by the test: the line ends with
  `[+<n> bytes]`, and with `--json` the field is there.
- `--last 3 --start 1` and `--last 3 --count 2`: exit code 2.
- `--start 0` and `--count 1001`: exit code 1, each with its message.
- A closed pipe: start the binary on a generated file of 4 MB with
  `--count 1000 --max-bytes 262144`, read one line of its output and close
  the pipe. The process ends on its own, and stderr has no `panicked`.

## Rules

- `app` gains no dependency. If it needs one, stop and report it.
- No `--root`, and no check of folders. That is step 4.
- No colour, no pager, no progress line.
- The ten other commands stay stubs.
- Nothing under `core/` changes, with one exception: a message that reads
  badly behind `liepa-log: lines:` is reworded there, with its test.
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
cargo run --quiet -- describe testdata/stacktrace.log
```

```powershell
cargo run --quiet -- describe testdata/syslog-newyear.log --year 2027 --json
```

```powershell
cargo run --quiet -- lines testdata/invalid-utf8.log --last 3
```

```powershell
cargo run --quiet -- lines testdata/no-timestamps.txt --start 5 --count 4 --json
```

```powershell
cargo run --quiet -- describe testdata/utf16.log; $LASTEXITCODE
```

Then confirm the tests can fail, restoring the code after each:

1. Print `line ends` as `line_ends` in the text, and see the text test
   fail.
2. Write the stderr line of a truncated answer to stdout, and see the
   paging test fail.
3. Use `println!` in `lines`, and see the closed pipe test fail.

## Report back

- The output of `liepa-log describe --help` and `liepa-log lines --help`.
- The output of the five commands above.
- Whether the closed pipe test is steady: run it twenty times.
- Anything in the text output that reads badly to you.
- Anything you had to decide that the README tables did not settle.
