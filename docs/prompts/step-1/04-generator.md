# Prompt 4: Generator

Tests need log files whose answers are known before the tool reads them,
at any size. Build a generator that writes a log with planted facts: gaps at
known lines, lines repeated a known number of times, a token in known
records. The same seed and size give the same bytes, on every machine and
after every dependency update. The generator is a crate of its own, and
`liepa-log gen` is its command.

Read these first, and take the decisions from them:

- `docs/prompts/step-1/README.md`: "Before you start", "Three changes to the
  plan's first outline" and the table "The generator". Those are the
  choices. This prompt is the procedure.
- `docs/architecture.md`: "Lines and records", "Repository layout" and
  "Testing".

Then read the root `Cargo.toml`, `app/src/` and `app/tests/cli.rs`. Where
this prompt and a README table disagree, stop and report it.

Look up the current stable versions of `serde` and `serde_json` on crates.io
before adding them.

## The crate

`testgen/`, the library `liepa-log-testgen`. It inherits the package
settings and the lints from the workspace and is added to the workspace
members. Its only dependency is `serde` with the `derive` feature, for the
facts.

The public surface is small:

- **Options:** the size in bytes and the seed.
- **A function that writes the log** to any `std::io::Write` and returns the
  facts. It does not open files. It holds no more than one record in memory.
- **`Facts`:** a plain struct that derives `Serialize`.
- **A function that parses a size:** `"1GB"` to a number of bytes.

No module, function or variable is named `gen`: it is a reserved word in
edition 2024.

## The file

Every rule is in the README table. The details it leaves open:

- **Random numbers.** SplitMix64, written in the crate, seeded with the
  seed. Every random choice takes its numbers from that one generator, in a
  fixed order. Use no floating point where it decides a byte of the output.
- **Records are counted from 1.** "Every 250th record" is every record whose
  number divides by 250.
- **Which rule wins** when several fall on one record, the first that
  applies: the 10,000th, the 1,000th, the 250th, the planted token, a stack
  trace, an ordinary record.
- **The planted token.** At each eighteenth of the size, from 1/18 to
  17/18, the first record after that point that is not a planted repeat
  becomes
  `ERROR [worker-<n>] upstream call failed code=DEMO-TIMEOUT-7F3A attempt=<n>`.
  It has no stack trace.
- **The planted gaps.** When the bytes written pass 10, 30, 50, 70 and 90%
  of the size, the next record is 60, 30, 120, 45 and 90 seconds after the
  one before it, in that order. The order is mixed on purpose: by duration
  and by place in the file are two different orders.
- **Planted repeats** are INFO records. The `<n>` in them changes.
- **Ordinary records.** At least 20 message templates, with numbers,
  identifiers, durations and addresses from the reserved example ranges. No
  template holds the words `heartbeat`, `cache refresh` or `config
  reloaded`, or the token.
- **Threads:** `main`, `scheduler` and `worker-1` to `worker-8`.
- **Stack traces.** The first line is an ERROR record like any other. The
  lines under it start with four spaces and `at `, and name invented
  functions.
- **A small file** may be too short for every planted fact. The generator
  still writes it, and the facts say what the file really holds.
- **Line ends** are `\n`. The file ends with one.

## The facts

`Facts` serializes to JSON with these keys, in this order:

```json
{
  "seed": 1,
  "size_requested": 1048576,
  "bytes": 1048702,
  "lines": 10873,
  "records": 10841,
  "first_time": "2026-03-14 00:00:00.000",
  "last_time": "2026-03-14 00:09:41.377",
  "levels": { "INFO": 8650, "DEBUG": 1301, "WARN": 655, "ERROR": 235 },
  "stack_traces": 5,
  "longest_line_bytes": 141,
  "gaps": [
    { "after_line": 1088, "next_line": 1089, "seconds": 60 }
  ],
  "repeats": [
    { "pattern": "heartbeat ok seq=<n>", "count": 43, "first_line": 250, "last_line": 10790 }
  ],
  "token": { "text": "DEMO-TIMEOUT-7F3A", "count": 17, "lines": [603, 1207] }
}
```

The numbers are an example of the form. `gaps` is in file order and has up
to five entries. `repeats` has three. `after_line` is the first line of the
record before the gap, and `next_line` the first line of the record after
it. Line numbers start at 1.

## The command

`liepa-log gen --size <SIZE> --seed <N> [--force] <FILE>`, in `app`:

- **Hidden.** `liepa-log --help` does not list it. `liepa-log gen --help`
  works.
- **`--size`:** a number of bytes, or a number with `KB`, `MB` or `GB`.
  Powers of 1,024. Upper and lower case. `0`, a negative number, a fraction
  and a unit alone are refused with a message that shows the accepted form.
- **`--seed`:** a number. The default is 1.
- **The file** is written through a buffer. Missing parent folders are
  created.
- **An existing file is refused** without `--force`, and is left as it was.
- **The facts** are written to `<FILE>.facts.json`, and the same text is
  printed to stdout.
- **One line to stderr** at the end: the bytes, the seconds and the MB per
  second.

`app` gains `serde_json` for this. Add both crates to
`[workspace.dependencies]`.

## Tests

In `testgen`, on files of 1 to 4 MB held in memory:

- The same seed and size twice give equal bytes. Another seed gives other
  bytes.
- The size rule: the file is at least the size, it ends with `\n`, it has no
  `\r`, and it ends at the end of a record.
- **The facts are true.** A check written for the test, which shares no code
  with the generator, reads the bytes and calculates every fact again: the
  lines, the records, the first and the last time, the count of each level,
  the stack traces, the longest line, the five largest gaps with their
  lines, each repeat's count and first and last line, and the token's lines.
  The test needs a small parser for the generator's own timestamp. It stays
  in the test. The parsers of the tool are step 2, in `core`.
- The sixth largest gap is under 1 second.
- The size parser: `1000`, `64KB`, `512mb`, `1GB`, and each refused form.
- A file of 8 KB is written and its facts are true for it.

In `app/tests/`, running the binary:

- `gen --size 256KB --seed 7 <file in a temporary folder>` exits with 0. The
  facts file exists, parses as JSON and equals stdout.
- A second run without `--force` exits with a non-zero code and leaves the
  file's bytes as they were. With `--force` it succeeds.
- `--help` does not name `gen`. The test of the twelve commands still
  passes unchanged.
- The test removes what it wrote.

## Docs

- Add one sentence on `liepa-log gen` to the "Development" section of the
  root `README.md`, with the command that writes a 10 MB file.
- Add `testgen/` to that section's sentence on the layout.

Change no file under `docs/`.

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

Then write the 1 GB file of the benchmark, in a release build, and leave it
there for prompt 5:

```powershell
cargo run --release --quiet -- gen --size 1GB --seed 1 --force target/bench/gen-1gb.log
```

Run it twice and confirm that the two files are equal byte for byte, with
`Get-FileHash`. Report the hash, the seconds and the facts.

Then confirm the tests can fail, restoring the code after each:

1. Make one planted gap a second longer, and see the facts test fail.
2. Take one random number from somewhere else than the seeded generator,
   and see the equal-bytes test fail.

## Rules

- No timestamp detection, no index and no reading of logs in `core`. This
  prompt does not touch `core`.
- No dependency but `serde` and `serde_json`.
- Do not commit. Do not add the generated file to git: `target` is ignored.

## Report back

- The files you created and changed.
- The seconds and the MB per second for 1 GB, and the hash.
- The facts of the 1 GB file.
- Anything you had to decide that the README table did not settle.
