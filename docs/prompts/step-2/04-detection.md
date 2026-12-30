# Prompt 4: Detection

Before the core can find records, it has to know how this file writes its
times, and where in the line. Build detection: read a sample of the file,
let every line vote, and name the family and the place, or say that the file
has no timestamps. Build the override beside it, for the file where the vote
goes wrong.

Read these first, and take the decisions from them:

- `docs/prompts/step-2/README.md`: "Before you start", "Five changes to the
  plan's first outline", and the tables "The five families", "The place in
  the line" and "Detection". Those are the choices. This prompt is the
  procedure.
- `docs/architecture.md`: "Timestamps".
- `testdata/README.md`, for the files and their facts.

Then read `core/src/` as prompts 2 and 3 left it: the five parsers, and the
error type.

Where this prompt and a README table disagree, stop and report it.

## The format of a file

A format is a family and a place. With it comes one function that the pass
of prompt 5 calls for every line: given a format and the bytes of a line,
find the timestamp, or say that the line has none.

- **Start:** the family parses at byte 0.
- **Column n:** the line is longer than n bytes, and the family parses at
  byte n.
- **Bracket:** the first `[` is within the first 256 bytes, and the family
  parses right after it.

This function runs twelve million times for 1 GB. It allocates nothing, and
for a line that is not a record it gives up after a few bytes.

## The sample

- Three blocks of 64 KB: at byte 0, around the middle, and at the end. A
  file under 192 KB is read whole.
- The blocks are read with a seek and a read. The line reader of prompt 3
  is not needed here.
- A UTF-8 byte order mark at byte 0 is skipped. A UTF-16 mark is the same
  error as in the line reader.
- The first line of the middle block and of the end block is dropped. The
  last line of the start block and of the middle block is dropped when the
  block ends inside it.
- A `\r` before a `\n` is not part of the line.
- Empty lines are not sampled.
- At most 1,000 lines of each block count.

## The vote

For each sampled line and each of the five families, find the first place
where the family parses, in this order: byte 0, then right after the first
`[`, then bytes 1 to 64. The line votes:

- **At byte 0:** for that family at the start.
- **Right after the first `[`, at byte p:** for that family at the bracket.
  When p is 64 or less, for that family at column p too.
- **At byte p, from 1 to 64:** for that family at column p.

A line gives each family at most one of these three. The `syslog` parser has
no year here: a line votes when the month, the day and the time of day
parse.

Then the README table decides: the winner, the tie, and when it is
accepted.

## What detection returns

- The format, or none.
- The zone of the first sampled line that matched the format: none, UTC or
  an offset.
- That line's timestamp as written.
- The number of sampled lines, and the number that matched the format.
- Whether the format was detected or given.

## The override

The text of `--time-format` is parsed here, so that all three interfaces
read it the same way:

- `datetime`: the family. The place is detected: only that family votes,
  and one matching line is enough.
- `datetime@start`, `datetime@8`, `access@bracket`: the family and the
  place. Nothing votes. The sample is still read, for the counts and the
  example.

What is refused, each with a message that shows the accepted form:

- A family that is not one of the five. The message lists the five.
- `@0`: the message says `@start`.
- A column over 64, a place that is neither a number nor `start` nor
  `bracket`, an empty family, a second `@`.
- A family alone, when no sampled line has a timestamp of that family.

The format can be written back as the same text: `datetime@8`. A result
shows it in that form, so a caller can pass it on.

## Tests

One helper reads a facts file of `testdata/` into keys and values. Later
prompts use it too, so put it where the test files of `core` can share it.

- **The five logs of step 1:** the family of the facts, the place (`start`
  for four, `bracket` for `access.log`), and every line matched.
- **The hard files:** for each file whose facts name a family, the family
  and the place of its facts. In `stacktrace.log` fewer lines matched than
  were sampled. `nginx-error.log` is at the start, not at the bracket.
  `bracket.log` is at column 1, not at the bracket.
- **`no-timestamps.txt`** has no format, and its counts say how many lines
  were sampled.
- **`utf16.log`** is refused.
- **A generated log of 4 MB,** written to a temporary file: `datetime` at
  the start. Three blocks were read, and fewer lines matched than were
  sampled, because of the stack traces.
- **The 5% rule.** A file made in the test with 1 record line in 10: a
  format. With 1 in 40: none.
- **The 3 line rule.** Files of one and of two lines with a timestamp in
  each: a format. A file of 30 lines of text with two timestamps: none.
- **An empty file** has no format and no sampled lines.
- **A line that crosses the start of the middle block** does not vote. Make
  a file where that half line would parse as `epoch` if it did.
- **The tie.** A file where every line is `[2026-03-14 09:15:02] text`:
  column 1.
- **The override:** each accepted form, and each refused one with its
  message. `syslog@start` on `datetime.log` is accepted and matches no
  line. `epoch` alone on `datetime.log` is refused.
- **Writing a format back** and parsing it again gives the same format, for
  every family and every kind of place.
- **The function for the pass:** for each kind of place, a line that has
  the timestamp there, one that has it one byte off, and one that is too
  short.

## Rules

- `core` gains no dependency in this prompt.
- No pass over the whole file, no index, no year for syslog. Those are
  prompt 5.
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

1. Let the first line of the middle block vote, and see its test fail.
2. Turn the tie around, so that the bracket wins, and see `bracket.log`
   fail.
3. Drop the 5% rule, and see the 1 in 40 file get a format.

## Report back

- For every file in `testdata/`: the format, the sampled and the matched
  lines.
- Any file where a second family or place got more than a tenth of the
  votes.
- Anything you had to decide that the README tables did not settle.
