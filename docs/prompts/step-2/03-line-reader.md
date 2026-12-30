# Prompt 3: The line reader

Everything the core does with a file starts with its lines: which bytes are
line 48,213, and where does it start. Build the one reader that hands out
the lines of a file through a single buffer, with 1 MB for lines, and with
the number and the offset of each. The pass of prompt 5 visits every line
with it, and `read_lines` of prompt 6 starts in the middle and stops early.
This prompt knows nothing of timestamps.

Read these first, and take the decisions from them:

- `docs/prompts/step-2/README.md`: "Before you start", "Five changes to the
  plan's first outline" and the table "The line reader". Those are the
  choices. This prompt is the procedure.
- `docs/architecture.md`: "Lines and records" and "Files that change".
- `docs/scan-benchmark.md`: "The table" and "The check". Variant B, which
  finds every line end, read 1 GB in 0.25 seconds.

Then read `core/src/` as prompt 2 left it, and in
`spikes/scan-bench/src/main.rs` the functions `pass_lines` and `read_some`.
The spike's loop is the starting point. Review it before you take anything
from it: it grows its buffer for a long line, it starts only at byte 0, it
does not know `\r`, and it cannot stop.

Look up the current stable version of `memchr` on crates.io.

Where this prompt and the README table disagree, stop and report it.

## What a line is

For every line, the reader gives:

- **Its number,** from 1.
- **The offset of its first byte** in the file.
- **Its bytes,** without the line end, and without a `\r` before the `\n`.
  At most the first 1 MB of them.
- **Its full length in bytes,** which is larger than the bytes given only
  for a line over 1 MB.
- **How it ended:** with `\n`, with `\r\n`, or with no line end. This is
  one value with three cases, not two flags.

## What the reader does

- **It reads from anything that implements `std::io::Read`.** A file is the
  usual case. Tests use bytes in memory.
- **One buffer.** It has 1 MB for lines, and a test can make that smaller.
  The longest line the reader hands on whole is as long as that part.
- **64 KB behind the lines.** They hold bytes that are read and belong to
  no line yet: the first three bytes of a file, and what is read while the
  rest of a long line is skipped. A line never uses them. The buffer is
  allocated once, with both parts, and never grows.
- **A line that crosses the end of the buffer** is not read twice: its
  first part moves to the start of the buffer, and the next read fills in
  behind it.
- **A line longer than the part for lines** is handed on as its first part.
  The rest is read through the 64 KB, counted and not kept. What was read
  past its line end stays there for the next line.
- **It starts at byte 0, or at a known line.** The caller gives the offset
  and the number of that line, after seeking there. This is how a
  checkpoint is used.
- **At byte 0 it looks for a byte order mark.** The three bytes of UTF-8
  are skipped, so line 1 starts at offset 3. The two bytes of UTF-16, in
  either order, are an error that names the encoding.
- **It reads up to a given offset** and no further, even when the file has
  more. A line that is cut by that offset is handed on as a last line with
  no line end.
- **It asks a function whether to stop,** once before each read of the
  source: for each buffer, for the three bytes at byte 0, and again after a
  read that was interrupted. On yes it ends with an error of its own kind.
- **A read that was interrupted is tried again.** A short read is not the
  end of the file.
- **It serves two callers:** one that visits every line as fast as
  possible, and one that stops after a few lines. Choose the shape that
  serves both, and say why.

No allocation for a line. No `BufRead::lines`, no `read_until`, no memory
mapping.

## Errors

This prompt starts the error type of the core: one enum, with `Display`
texts that a user can read, and the `std::error::Error` trait. It has three
cases so far: an I/O error, a file in UTF-16, and a pass that was stopped.
Later prompts add theirs. No error crate is added.

## Tests

The reference in the tests is a naive function that holds all bytes in
memory and splits them at `\n`. The reader must agree with it on every
input.

- **Made-up content,** from a small counter-based generator in the test:
  lines of 0 to 200 bytes, empty lines, some with `\r\n`, a `\r` in the
  middle of a line, with and without a last line end. For each of the
  buffer sizes 1, 2, 3, 7, 16, 64 and 4,096: the numbers, the offsets, the
  bytes, the lengths and the line ends equal the reference. With a buffer
  shorter than a line, the bytes are the first part and the length is full.
- **Starting at a known line.** For every line of one input: seek to its
  offset, start the reader there with its number, and get the same rest.
- **Reading up to an offset.** For every offset from 0 to the length of a
  small input: the lines equal the reference on the bytes before that
  offset.
- **Small inputs:** nothing, `\n`, `a`, `a\n`, `a\nb`, `\r\n`, `a\r`, the
  UTF-8 mark alone, the mark and one line.
- **UTF-16,** in both byte orders, is refused with the error that names it.
- **Stopping.** A function that says stop on its third call: the reader
  ends with the stop error, and the function was asked three times.
- **A reader that returns one byte at a time,** and one that returns
  `Interrupted` on every second call, give the same lines.
- **The files of `testdata/`:** for `crlf.log`, `no-newline.log` and
  `bom.log`, the lines and their line ends against their facts. Skip a file
  that is not there yet, and say so in the report.
- **A generated log.** `core` gains `liepa-log-testgen` as a development
  dependency. For a log of 4 MB: the lines and the longest line equal the
  facts, and the offset of every line is where the reference puts it.

## The speed

One test that is ignored by default. It reads `target/bench/gen-1gb.log`
with the reader, counts the lines, compares the count with the facts file
beside it, and prints the seconds of five runs. It skips with a message when
the file is not there.

```powershell
cargo test --release -p liepa-log-core -- --ignored --nocapture
```

Report the numbers beside variant B of the benchmark, 0.25 seconds. If the
reader is more than a third slower, say why before changing anything.

## Rules

- `core` gains `memchr`, and `liepa-log-testgen` for tests only.
- No timestamps, no detection, no index.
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

1. Move the carried part of a line one byte short, and see the made-up
   content tests fail for small buffers.
2. Count the `\r` as part of the line, and see the `\r\n` cases fail.
3. Let the buffer grow for a long line, and see the long-line case fail.

## Report back

- The shape you chose for the two callers, and why.
- The five times on the 1 GB file.
- What you took from the spike, and what you changed.
- Anything you had to decide that the README table did not settle.
