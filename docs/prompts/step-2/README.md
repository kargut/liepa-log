# Step 2 prompts

Prompts for an AI coding agent that together complete
[Step 2 of the plan](../../plan.md#step-2-read-a-file-timestamps-records-and-the-index).
Run each in a fresh session, in this order, and review the result before
starting the next. Start a session with: "Do
docs/prompts/step-2/01-hard-files.md".

| # | Prompt | Produces | Needs |
|---|--------|----------|-------|
| 1 | [Hard files](01-hard-files.md) | Fourteen small invented logs for the hard cases, each with its facts. Three more keys in the facts of step 1 | Nothing |
| 2 | [Time and the five parsers](02-time-and-parsers.md) | `core`: the time type, the calendar, one parser for each family | Nothing |
| 3 | [The line reader](03-line-reader.md) | `core`: lines from a file through one buffer, 1 MB for lines and 64 KB behind them, with offsets | Prompt 2 |
| 4 | [Detection](04-detection.md) | `core`: the format of a file and its place in the line, the override, the syslog year | Prompts 1 to 3 |
| 5 | [The index](05-index.md) | `core`: the pass, the checkpoints, the totals, the store that follows a file | Prompt 4 |
| 6 | [Describe and lines](06-describe-and-lines.md) | `core`: the first two questions, with limits | Prompt 5 |
| 7 | [The two commands](07-commands.md) | `liepa-log describe` and `liepa-log lines`, as text and as JSON | Prompt 6 |
| 8 | [Whole-step checks and docs](08-step-checks.md) | Tests on every sample file, the 1 GB measurement, the documents brought in line | Everything above |

Prompt 1 writes only under `testdata/`, so it can run beside prompt 2 or 3.
Prompts 2 to 7 all edit `core/`, so none of them runs beside another.

These prompts were written from the code at commit `932621d` and have not
been run. Where a prompt names a function, a file or a test that the code
does not have, the code is right: stop and report it.

## Where the decisions are

- [architecture.md](../../architecture.md): "Reading a file" and "Results".
- [scan-benchmark.md](../../scan-benchmark.md): what a pass costs, and how
  the throwaway pass was written.
- [mcp-notes.md](../../mcp-notes.md): what step 5 needs from the core.
- This file: what step 2 settles. Change a table here before running a
  prompt if you disagree, and change the prompt so the two agree. The prompt
  is the procedure. The table is the decision.

The prompts of step 1 are a record of those sessions. Do not take a rule
from them.

## Before you start

The machine is the one of step 1: Windows 11 with PowerShell, Rust 1.100.1,
Python 3.14.4 for checks that are not kept. `gh` is not installed.

What step 1 left:

- **`core/`** holds one function, `version()`.
- **`app/`** lists twelve commands. Each runs a stub, except the hidden
  `gen`.
- **`testgen/`** writes a log with planted facts:
  `write_log(&Options, writer)` returns `Facts`. `core` does not depend on
  it yet.
- **`testdata/`** holds five logs, one for each timestamp family, each with
  a facts file. `testdata/README.md` describes them.
- **`target/bench/gen-1gb.log`** and `gen-100mb.log`, with their
  `.facts.json`, are on this machine and not in git. If they are missing,
  the commands that write them are at the end of `scan-benchmark.md`.
- **`spikes/scan-bench/`** is the throwaway pass that was measured.

Rules for every prompt:

- **No prompt commits or pushes.** I review and commit after each prompt.
- **No prompt installs a program.**
- **Look up current versions** on crates.io before adding a crate.
- **Step 2 adds two crates to `core`: `memchr` and `serde`.** `core` also
  uses `liepa-log-testgen` in its tests. No `regex`, no `jiff`, no `tokio`.
- **The core is synchronous and has no unsafe code.**
- **No regular expression runs per line,** and none is needed in this step.
- **Nothing is copied from `spikes/` without a review.** The spike knew its
  one format and trusted its file.
- **Build only what the prompt asks for.** No question about time, no
  search, no MCP. Those are steps 3 to 5.
- **No real logs.** All sample data is invented, with hosts and addresses
  from the reserved example ranges.
- **Stop and report** when a decision below does not work in practice.

## Five changes to the plan's first outline

The plan and the architecture were brought in line with these when the
prompts were written.

**`--time-format` names a family and a place, not a pattern.**
`--time-format datetime@8` says: the `datetime` family, at byte 8 of the
line. A pattern language would be a second, slower way to parse. It waits
until a real log needs it.

**`--year` names the year of a syslog file.** The plan takes the year from
the file's modified time. A copied or downloaded log has a new modified
time, so the user needs a way to say the year.

**`lines --last N`.** "What are the last lines" is the first thing asked
about a log. With the index it costs nothing.

**No `jiff` in the core.** The calendar arithmetic is thirty lines, and the
spike measured it. The core takes a time as written and converts a zone to
UTC by adding minutes. Nothing in steps 2 to 4 needs time zones by name.

**A line is never held whole when it is longer than 1 MB.** The spike let
its buffer grow. A file with one line of 2 GB would then need 2 GB of
memory. The reader keeps the first 1 MB of such a line, skips the rest and
counts all of it.

## Decisions these prompts settle

### Time

| Decision | Choice | Why |
|----------|--------|-----|
| Stored as | Microseconds since 1970-01-01 00:00:00, in a 64-bit integer | The architecture's rule |
| A time with a zone | Converted to UTC | Two files can be compared |
| A time without a zone | Taken as written | The file does not say more |
| Finer than a microsecond | Cut, not rounded | A time is never moved forward |
| Valid years | 1990 to 2100. Outside them it is not a timestamp | A number in a message is not a time |
| Valid dates | The day exists in that month and year. Second 60 is read as the second after 59 | A wrong date is text |
| Written back | ISO 8601 with `T`: `2026-03-14T09:15:02`. The fraction has 0, 3 or 6 digits, the fewest that lose nothing. `Z` at the end when the file's times have a zone | One form in every result |
| The calendar | Written in `core`, with its own tests | See the five changes above |

### The five families

Each family has one parser. It reads a timestamp that starts at a given byte
and says how many bytes it used.

| Family | Reads | Zone |
|--------|-------|------|
| `iso8601` | `2026-03-14T09:15:02`, `T` or `t`. A fraction of 1 to 9 digits after `.` or `,` | Optional: `Z`, `z`, `+02:00`, `+0200`, `+02` |
| `datetime` | `2026-03-14 09:15:02` and `2026/03/14 09:15:02`, with the same fractions | Optional, the same forms, after no space or one |
| `syslog` | `Mar 14 09:15:02` and `Mar  4 09:15:02`. English month names. No year | None |
| `access` | `14/Mar/2026:09:15:02 +0200` | Required |
| `epoch` | 10 digits are seconds, with an optional `.` and 1 to 9 digits. 13 digits are milliseconds. No digit before or after | Always UTC |

### The place in the line

| Place | Means | Written in `--time-format` |
|-------|-------|----------------------------|
| Start | Byte 0 of the line | `@start` |
| Column | A fixed byte, from 1 to 64 | `@8` |
| Bracket | Right after the first `[` in the first 256 bytes | `@bracket` |

### Detection

| Decision | Choice | Why |
|----------|--------|-----|
| The sample | Three blocks of 64 KB: at the start, in the middle and at the end. A file under 192 KB is sampled whole | The architecture's rule |
| Lines of a block | Every complete line that is not empty. The first line of the middle and the end block is dropped, because it may start in the middle | A half line parses wrongly |
| What a line votes for | For each family, the first place where it parses: byte 0, then right after the first `[`, then bytes 1 to 64. A line that parses after the first `[` votes for the bracket place and for that column | The place is not known before the sample is read |
| The winner | The family and place with the most lines. On a tie: start before column before bracket, then the families in the order of the table above | One answer for one file |
| Accepted when | At least 3 lines matched, or every line of a file with fewer than 3. And at least 5% of the sampled lines | A log full of stack traces still passes. A text with three dates in it does not |
| Reported | The family, the place, the zone, one timestamp as written, the sampled lines and the matched lines | The architecture's "share of lines that matched" |
| Not accepted | The file has no format. It is read by lines only | A file without timestamps is still readable |
| `--time-format <family>` | That family. The place is still detected, among the lines that parse | The usual fix |
| `--time-format <family>@<place>` | That family at that place. Nothing is detected | The full override |

### Records

| Decision | Choice | Why |
|----------|--------|-----|
| A record starts | At a line where the family parses at the place | The architecture's rule |
| Any other line | Belongs to the record above it. An empty line too | A stack trace has empty lines |
| Lines before the first record | Belong to no record. They are counted | A banner is not a record |
| Out of order | A record that is earlier than the record before it. It is counted | The architecture's rule |
| The year of a syslog file | The last record gets the newest year in which it is not after the file's modified time, with one day of room for the zone. Each step from December into January, going back through the file, is one year earlier | The plan's rule |
| `--year N` | The year of the last record, in place of the modified time | See the five changes above |
| A second pass | When the pass ends in another year than it guessed, it runs again from that year | A year changes which days exist |

### The line reader

| Decision | Choice | Why |
|----------|--------|-----|
| Reads | `File::read` into one buffer that is used again and never grows: 1 MB for lines, and 64 KB behind them. No memory mapping | The architecture's rule, and the fastest size measured |
| The 64 KB | Hold bytes that are read and belong to no line yet: the first three bytes of a file, and what is read while the rest of a line over 1 MB is skipped. A line never uses them | The first 1 MB of a long line must stay in place while its end is looked for |
| A line ends | At `\n`. A `\r` before it is not part of the line. A `\r` alone ends nothing | Windows and Unix files read the same |
| The last line | Counts when it has no line end | Many files end so |
| An empty file | Has 0 lines | |
| UTF-8 byte order mark | Skipped. It is not part of line 1 | Line 1 must parse |
| UTF-16 byte order mark | The file is refused: `is UTF-16. liepa-log reads UTF-8` | Windows PowerShell 5 writes such files with `>` |
| A line over 1 MB | Its first 1 MB is handed on. The rest is read through the 64 KB, counted and not kept | See the five changes above |
| How far | To the size the file had when it was opened, read from the open file | A writer that never stops must not hold the pass |
| Stopping | A function is asked once before each read of the file: for each buffer, for the three bytes at the start, and again after a read that was interrupted. When it says stop, the pass ends with an error and keeps nothing | The architecture's "a pass can be cancelled". A read is where a pass can wait |

### The index

| Decision | Choice | Why |
|----------|--------|-----|
| A checkpoint | For lines 1, 4,097, 8,193 and so on: the line, the offset of its first byte, and the highest time of the records that start before it | The search by time of step 3 needs times that never go down |
| Totals | Bytes, lines, records, the first and the last record with line, time and the timestamp as written, records out of order, the longest line, lines with `\r\n`, lines before the first record | What `describe` reports |
| A file is known by | Its path, size, modified time and first 4 KB | The architecture's rule |
| Same size and modified time | The index is used as it is. The file is not read | The fast case |
| Grew, and the first 4 KB are the same | The pass goes on from the end of the last complete line | A log that is being written |
| A last line with no line end | Counted now, and read again when the file has grown | It may be half written |
| Anything else | A new index | A rotated or rewritten file |
| The store | Keeps one index for each file. Two callers that ask for the same file at the same time wait for one pass | The architecture's "one pass per file" |
| Leaving the store | Nothing is removed yet | A server that runs for days is step 5's question |

### The two questions

| Decision | Choice | Why |
|----------|--------|-----|
| `describe` | One object: the file as it was named, bytes, lines, records, the line ends, the longest line, the format with its sample counts, the first and the last record, the counts of odd lines, and notes | The first thing an assistant asks |
| No modified time in it | Left out | The same file gives the same answer on every machine |
| A file with no format | Described all the same, with a note that says what to do | The architecture's rule |
| `read_lines` by number | `start`, from 1, and `count` | The plan's command |
| `read_lines` from the end | `last`: the last N lines. It does not go with `start` or `count` | See the five changes above |
| `count` and `last` | 50 when not given. 1,000 at most | One default answer stays under 8 KB for lines of usual length |
| The byte limit | The texts of one answer add up to at most `max_bytes`: 8,192 when not given, 262,144 at most. The first line is always returned | The architecture's 8 KB |
| A long line | Cut after 2,000 characters, on a character boundary. `cut_bytes` says how many bytes were left out | 2,000 characters fit in 8,192 bytes |
| Invalid UTF-8 | Replaced with U+FFFD | The architecture's rule |
| `total`, `returned`, `truncated` | `total` is the lines that were asked for and exist. `returned` is the lines in the answer. `truncated` is true when `returned` is smaller | The architecture's three |
| `next_line` | The line to ask for to go on. Absent when the answer ends with the last line of the file | An assistant can page without arithmetic |
| A `start` after the end | An empty answer with the number of lines in the file, not an error | The caller learns the size |

### The commands

| Decision | Choice | Why |
|----------|--------|-----|
| `describe` | `liepa-log describe <FILE> [--time-format F] [--year N] [--json]` | The plan's command |
| `lines` | `liepa-log lines <FILE> [--start N] [--count N] [--last N] [--max-bytes N] [--time-format F] [--year N] [--json]`. `--last` does not go with `--start` or `--count` | The plan's command |
| The file in the answer | As it was written on the command line | The same command gives the same bytes |
| Text output | `describe`: one `name: value` on a line. `lines`: the line number, two spaces, the text. What was left out goes to stderr | A person reads it. A pipe gets clean lines |
| `--json` | The result of the core, pretty-printed, with one line end | The architecture's "the JSON is the same in all three interfaces" |
| Exit codes | 0, and 1 with `liepa-log: <command>: <message>` on stderr. 2 is clap's, for wrong arguments | As `gen` does it |
| Roots | Not yet. Step 4 adds `--root` | The plan's order |
| The other ten commands | Still stubs | |

## Left for later

- **A pattern for `--time-format`,** for formats outside the five families.
- **A timestamp after a prefix of changing length,** such as an unpadded
  level before the time.
- **Epoch in microseconds and nanoseconds.**
- **Month names in other languages.**
- **Fields of JSON logs.** A JSON line whose first key is the time parses
  today, at a column.
- **The modified time in `describe`,** and how old a log is.
- **Removing indexes from the store.**
- **JSON schemas for the results.** Step 5 needs them for the MCP tools.
- **Rotated and compressed files.**

## Step 2 is done when

- [ ] `describe` reports the facts of each of the five sample logs and of
      each hard file.
- [ ] A file with stack traces has fewer records than lines, and the lines
      before the first record are counted.
- [ ] A file with Windows line ends reads as the same lines as its Unix
      twin.
- [ ] A file with no timestamps is described and read by lines, with a note
      that says what to do.
- [ ] A file that grows between two calls keeps its index, and the second
      call reads only the new bytes.
- [ ] A syslog file that crosses New Year has the right year on both sides.
- [ ] `--time-format` and `--year` override what detection and the modified
      time say.
- [ ] `lines` answers by number and from the end, cuts a long line, and
      says what it left out.
- [ ] `describe` on the 1 GB file reports the planted totals in under 0.82
      seconds warm, twice the 0.41 seconds of step 1.
- [ ] `lines` near the end of the 1 GB file answers in under 100 ms once
      the index exists.
- [ ] `core` has no unsafe code, no async code, and no dependency but
      `memchr` and `serde`.
- [ ] `architecture.md`, `plan.md` and the root `README.md` agree with the
      code.
- [ ] CI passes on GitHub on both systems.
