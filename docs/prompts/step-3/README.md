# Step 3 prompts

Prompts for an AI coding agent that together complete
[Step 3 of the plan](../../plan.md#step-3-answer-the-questions-about-time).
Run each in a fresh session, in this order, and review the result before
starting the next. Start a session with: "Do
docs/prompts/step-3/01-sample-files.md".

| # | Prompt | Produces | Needs |
|---|--------|----------|-------|
| 1 | [Sample files](01-sample-files.md) | Two more small invented logs, and the level counts in the facts of the five easy ones | Nothing |
| 2 | [Time arguments](02-time-arguments.md) | `core`: a time as a caller writes it becomes a time of the file | Prompt 1 |
| 3 | [The clock and the interval](03-clock-and-interval.md) | `core`: gaps from the latest time so far, the two ends of an interval, the walk over its records. One more sample log | Prompt 2 |
| 4 | [Find a time, read a range](04-find-time-and-range.md) | `core`: `find_time` and `read_time_range` | Prompt 3 |
| 5 | [The longest gaps](05-gaps.md) | `core`: `find_gaps` | Prompt 4 |
| 6 | [Gap statistics](06-gap-stats.md) | `core`: `gap_stats`, with the histogram and the outliers | Prompt 5 |
| 7 | [Levels and the timeline](07-levels-and-timeline.md) | `core`: the level of a record, and `timeline` | Prompt 4 |
| 8 | [One pass for the first question](08-one-pass.md) | `core`: gaps, statistics and the timeline ride on the pass that builds the index | Prompts 5 to 7 |
| 9 | [The five commands](09-commands.md) | `liepa-log at`, `range`, `gaps`, `stats` and `timeline`, as text and as JSON | Prompt 8 |
| 10 | [Whole-step checks and docs](10-step-checks.md) | Tests of the step as a whole, the 1 GB measurements, the documents brought in line | Everything above |

Prompt 1 writes only under `testdata/`, and the tests of prompt 2 read what
it wrote. Prompts 2 to 8 all edit `core/`. So no prompt of this step runs
beside another.

These prompts were written from the code at commit `57bf9cf` and have not
been run. Where a prompt names a function, a file or a test that the code
does not have, the code is right: stop and report it.

## Where the decisions are

- [architecture.md](../../architecture.md): "The index", "Lines out of
  order" and "Results".
- [scan-benchmark.md](../../scan-benchmark.md): "The pass of step 2", for
  what one pass costs today.
- [mcp-notes.md](../../mcp-notes.md): what step 5 needs from the core.
- [The README of step 2](../step-2/README.md): the tables "Time", "The five
  families", "Records" and "The index". They still hold, except where this
  file says otherwise.
- This file: what step 3 settles. Change a table here before running a
  prompt if you disagree, and change the prompt so the two agree. The prompt
  is the procedure. The table is the decision.

The prompts of steps 1 and 2 are a record of those sessions. Do not take a
rule from them.

## Before you start

The machine is the one of steps 1 and 2: Windows 11 with PowerShell, Rust
1.100.1, Python 3.14.4 for checks that are not kept. `gh` is not installed.

What step 2 left:

- **`core/`** reads a file. `Store::index` returns the index of a file and
  follows the file when it grows. `pass` walks the lines of a part of a
  file and hands each to a `Visitor`, with the time of every record.
  `describe` and `read_lines` are the first two questions.
- **An index** holds one checkpoint for line 1 and for every 4,096th line
  after it: the line, its offset, and the highest time of the records that
  start before it. It also holds the totals, the detected format and what
  the file looked like.
- **`app/`** lists twelve commands. `describe` and `lines` are built, and
  `app/src/command.rs` holds what commands share. Ten commands run a stub.
- **`testgen/`** writes a log with planted facts: five gaps with their
  lines, the count of each level, three repeated messages and a token.
- **`testdata/`** holds nineteen logs, each with a facts file.
  `testdata/README.md` describes them.
- **`target/bench/gen-1gb.log`** and `gen-100mb.log`, with their
  `.facts.json`, are on this machine and not in git. If they are missing,
  the commands that write them are at the end of `scan-benchmark.md`.

Rules for every prompt:

- **No prompt commits or pushes.** I review and commit after each prompt.
- **No prompt installs a program.**
- **Step 3 adds no crate,** to `core` or to `app`. No `regex`, no `jiff`,
  no `tokio`. `memchr` finds a text in a line.
- **The core is synchronous and has no unsafe code.**
- **No regular expression runs per line,** and none is needed in this step.
- **No floating point decides a count, a bucket or an order.** Times and
  durations are whole microseconds until they are written into a result.
- **Build only what the prompt asks for.** No similar lines, no search, no
  `--root`, no MCP. Those are steps 4 and 5.
- **No real logs.** All sample data is invented, with hosts and addresses
  from the reserved example ranges.
- **Stop and report** when a decision below does not work in practice.

## Six changes to the plan's first outline

The plan and the architecture were brought in line with these when the
prompts were written.

**A gap is measured from the latest time so far, not from the record
before.** A logger with several threads writes some records late. Take
three records at 09:15:40, 09:15:10 and 09:15:41. Measured from the record
before, the third has a gap of 31 seconds, and the log was silent for one.
So the file has a clock: the latest time of the records so far. The gap of
a record is its time minus the clock before it, and zero when that is
negative. Such a record is out of order. The index of step 2 compared with
the record before, so prompt 3 changes that one comparison and the note of
`describe`.

**`find_time` returns the first record at or after the time, not the
nearest.** Asked for 11:52:02, the nearest record is at 11:52:01.950, and
the records of that second start at 11:52:02.118. A person who asks what
was logged at 11:52:02 wants the second one. The lines around it show what
came before.

**The pattern of `range` is plain text.** `--contains` finds the records
whose first line holds the text, byte for byte. The `regex` crate comes in
step 4, with its size limit and its tests. Step 4 decides whether `range`
takes a pattern too.

**The timeline chooses from seventeen bucket widths and shows at most 60
buckets.** The plan had four widths and 200 buckets. With four widths, a
log of four hours gets four buckets, because 240 minutes are over the
limit. And one bucket is about 100 bytes of JSON, so 200 of them are twice
the 8 KB of the architecture. A caller who names the width gets up to
1,000 buckets.

**The first question rides on the pass that builds the index.** One
command is one process, and the index lives in the process. `gaps` on a
file of 1 GB would pay for two passes of 0.53 seconds each, against a
limit of 0.82. So the pass that builds the index hands its records to the question
too. This is also what an assistant meets first: a server that was just
started, and one question about a large file.

**A checkpoint also counts the records before it.** `range` reports how
many records an interval holds. With the count in the checkpoints, that
costs two short reads and not a pass.

## Decisions these prompts settle

### Time arguments

A caller writes a time as text: `--from`, `--to`, and the time of `at`. The
core reads the text, so all three interfaces read it the same way.

| Form | Example | Read as |
|------|---------|---------|
| The file's own form | `14/Mar/2026:09:15:02 +0200`, `Mar 14 09:15:02`, `1773479702` | By the parser of the file's family. The whole text is the timestamp |
| Date and time | `2026-03-14T11:52:02`, `2026-03-14 11:52` | `T`, `t` or one space. The seconds can be left out. A fraction of 1 to 9 digits and a zone are optional, as in the `iso8601` family |
| Date alone | `2026-03-14` | Midnight at the start of that day |
| Time of day | `11:52`, `11:52:02`, `11:52:02.250` | On the day of the file. No zone |

| Decision | Choice | Why |
|----------|--------|-----|
| Time of day | Accepted when the first and the last record are on the same day. Otherwise an error that names both days | The plan's rule |
| A time with a zone | Converted to UTC, as the file's times are | One scale |
| No zone, in a file whose times have a zone | Read in the zone of the file: the one `describe` reports. When that is an offset, a note says so | A person who reads `09:15:02 +0200` in the file and asks for 09:16 means the file's 09:16 |
| A zone, in a file whose times have none | An error | The file does not say where its times are |
| The day of the file | The day of the first record, in the zone of the file | The same zone as the argument |
| A syslog time without a year | The year, from the year of the first record to the year of the last, that puts it inside the file. When none does, the year that puts it nearest to the file | The file has the years by now |
| Finer than a microsecond | Cut | As in a file |
| Not a time | An error that shows the four forms with examples | Errors say what to do next |
| In the result | Every time that was asked is written back in the form of all times: `2026-03-14T11:52:00` | The caller sees how it was read |

### The clock and the interval

| Decision | Choice | Why |
|----------|--------|-----|
| The clock | The latest time of the records so far | See the six changes above |
| The gap of a record | Its time minus the clock before it. Zero when the record is earlier than the clock | A gap is never negative, and never made up |
| Out of order | A record that is earlier than the clock before it. The index, `describe` and the questions of this step count the same records | One meaning in every answer |
| The record before a gap | The record that set the clock. It is the record right before, except after records out of order | Its time and the duration add up |
| An interval | `from` and `to`, each optional. `from` is inside, `to` is outside | Two intervals that meet share no record |
| A record is in an interval | When the clock, with this record, is at or after `from` and before `to` | The clock never goes back, so an interval is one run of lines. A late record stays where it stands in the file |
| No `from`, no `to` | From the first record, through the last | |
| `to` at or before `from` | An error | |
| The lines of an interval | From the first line of its first record to the line before the next record after it. Lines before the first record of the file are in no interval | Lines under a record belong to it |
| Finding an end | Binary search over the checkpoints, then at most 4,096 lines read | The architecture's rule |
| A checkpoint gains | The records that start before its line | See the six changes above |
| Gaps of an interval | Between two records that are both in it. N records have N − 1 gaps | The first record has no record before it in the interval |
| A file without timestamps | An error that says why, and what to pass | The architecture's rule |

### The five questions

Every result names the file as the caller wrote it, the time format as the
text that `--time-format` takes, the interval, and notes.

| Decision | Choice | Why |
|----------|--------|-----|
| The interval in a result | `from` and `to` as they were read, when given. The first and the last line, and the records in it | The caller sees what was answered |
| A record in a result | The number of its first line, its time, and the text of that line | Results cite lines |
| Text | As `read_lines` makes it: invalid UTF-8 replaced, cut after 2,000 characters, with `cut_bytes` | One rule |
| Text in `find_gaps` and `gap_stats` | Cut after 200 characters | Ten gaps stay under 8 KB whatever the lines are |
| A duration | Seconds as a JSON number, from whole microseconds | An assistant reads `90.0` |
| Notes | Whole sentences, as in `describe`: the zone an argument was read in, the year of a syslog file, records out of order, an interval with nothing in it | What is odd is a note, not an error |

`find_time`:

| Decision | Choice | Why |
|----------|--------|-----|
| Returns | The first record at or after the time. When the time is after every record, the last record | See the six changes above |
| `found` | `at` when the record has the time asked, `after` or `before` otherwise | The caller sees a miss at once |
| `offset_seconds` | The time of the record minus the time asked | |
| Lines around it | `context` lines before the first line of the record and as many after: 5 when not given, 0 to 50 | "A few lines around it" |
| Their bytes | As `read_lines` returns those lines with its default byte limit. `truncated` says when lines were left out. The record itself is always in the result | One rule |

`read_time_range`:

| Decision | Choice | Why |
|----------|--------|-----|
| Returns | The records of the interval, in the order of the file. Each has `more_lines` when lines stand under it | A stack trace is read with `read_lines` |
| `contains` | Only the records whose first line holds this text, byte for byte | See the six changes above |
| `limit` | 50 records when not given, 1,000 at most | As `read_lines` |
| `max_bytes` | 8,192 when not given, 262,144 at most. The first record is always returned | As `read_lines` |
| `start_line` | Go on from the first record at or after this line | Two records can have the same time, so a time cannot name the place |
| `total`, `returned`, `truncated` | `total` is the records that match, from `start_line` on. `next_line` is the `start_line` to go on with | The architecture's three |
| The interval's count | All records of the interval, whatever `contains` and `start_line` say | The plan's "in total" |

`find_gaps`:

| Decision | Choice | Why |
|----------|--------|-----|
| Returns | The longest gaps, the longest first. Of two equal gaps, the earlier in the file first | One answer for one file |
| `limit` | 10 gaps when not given, 100 at most | |
| `min_seconds` | Only gaps of at least this. A number, 0 or more | The plan's minimum |
| A gap | Its seconds, the record before it with line, time and text, and the record after it with line and time | The plan's list |
| `total` | The gaps of the interval that are at least the minimum | |
| The texts | Read after the pass, for the gaps that stay | A pass copies no line |

`gap_stats`:

| Decision | Choice | Why |
|----------|--------|-----|
| Exact | The count, the minimum, the maximum, the mean, and the records out of order | The plan's list |
| The mean | The sum of the gaps in microseconds, divided by the count and rounded half up to a whole microsecond | A second calculation gets the same number |
| The histogram | Whole numbers only. A gap under 128 microseconds has a bucket of its own. Above that, a bucket is named by the place of the highest bit and the six bits after it | No logarithm for each record. A bucket is at most 1/64 wide |
| A percentile | Nearest rank: the gap at place ⌈p × count / 100⌉ of the sorted gaps. Reported as the middle of its bucket, rounded half up to four significant digits, and never outside the minimum and the maximum | More digits would claim what the histogram does not know. Three are too few: the rounding adds up to 0.5% to the 0.8% of the bucket, and can move a value out of its bucket |
| The stated error | `percentile_error` is 0.01: a percentile is within 1% of the gap at that rank | The architecture's rule |
| Reported | p50, p90, p95 and p99 | The plan's list |
| Outliers | Tukey's upper fence: q3 + 1.5 × (q3 − q1), with q1 and q3 as p25 and p75. The fence is then moved up to the edge of its bucket | The count over the fence is exact, and the result names the fence that was used |
| A lower fence | None | A gap is never under zero |
| The outliers listed | The longest first: 10 when not given, 100 at most, with their total | As `find_gaps` |
| Fewer than two records | No gap: the count is 0, the other values are left out, and a note says why | |

`timeline`:

| Decision | Choice | Why |
|----------|--------|-----|
| A bucket | Counts five things: records, errors, warnings, info and debug | The plan's list |
| The widths | `1s`, `5s`, `15s`, `30s`, `1m`, `5m`, `15m`, `30m`, `1h`, `3h`, `6h`, `12h`, `1d`, `7d`, `28d`, `364d`, `3640d` | Each is a whole multiple of the one before. Buckets join into wider ones with nothing lost, so one pass is enough when nobody knows yet how long the file is |
| Where a bucket starts | At a whole multiple of its width, counted from 1970-01-01 00:00:00. In UTC when the file's times have a zone, as written otherwise | `1h` starts on the hour |
| Which bucket | The bucket of the clock at the record | A late record cannot fall before the interval |
| When nobody names a width | The narrowest with at most 60 buckets | See the six changes above |
| A named width | One of the seventeen. More than 1,000 buckets is an error that names the narrowest width that fits | Nothing is clamped |
| The buckets shown | Every one from the bucket of the first record to the bucket of the last, the empty ones too | A silence is visible |
| Totals | The same five counts for the whole interval, and the records without a level | The counts add up to the records |

### Levels

| Decision | Choice | Why |
|----------|--------|-----|
| The words | `FATAL`, `CRITICAL`, `ERROR` and `ERR` count as errors. `WARN` and `WARNING` as warnings. `INFO` as info. `DEBUG` and `TRACE` as debug. In any letter case | The plan's six words, and three spellings that are as common |
| A whole word | The byte before it and the byte after it is not a letter, a digit or one of `_`, `-`, `.` and `/` | `error_count`, `error-handler`, `error.log` and `/debug/vars` are not levels |
| Where | Only in the first line of a record. First in the 64 bytes before the timestamp, when it is not at byte 0. Then in the 64 bytes after it | The plan's "near the timestamp". A level before the time wins over a word in the message |
| Which word | The one that starts first | `INFO  retry after error` is info |
| No word | The record counts as a record, and in no level | An access log has no level |

### The first question and the index

| Decision | Choice | Why |
|----------|--------|-----|
| Who rides | `find_gaps`, `gap_stats` and `timeline`, when they are asked without `from` and `to` | The whole file is what the pass reads |
| When | The store has no index that still fits the file, and builds one with a pass from line 1 | |
| When not | The index was there. The file only grew. A syslog file needed its second pass. Another caller's pass built the index. Then the question makes its own pass | The answer is the same either way |
| With an interval | The index first, then the interval | An end of an interval can need the first and the last record |
| `find_time` and `read_time_range` | Never ride. They read a few lines | |

### The commands

| Decision | Choice | Why |
|----------|--------|-----|
| `at` | `liepa-log at <FILE> <TIME> [--context N]` | The plan's command |
| `range` | `liepa-log range <FILE> [--from T] [--to T] [--contains TEXT] [--limit N] [--max-bytes N] [--start-line N]` | |
| `gaps` | `liepa-log gaps <FILE> [--from T] [--to T] [--limit N] [--min-seconds S]` | |
| `stats` | `liepa-log stats <FILE> [--from T] [--to T] [--limit N]` | |
| `timeline` | `liepa-log timeline <FILE> [--from T] [--to T] [--bucket WIDTH]` | |
| All five | Take `--time-format`, `--year` and `--json`, as `describe` does | |
| Text output | For a person. A duration is written in seconds with 0, 3 or 6 digits after the point, the fewest that lose nothing: `90 s`, `8.805 s` | As times are written |
| `--json` | The result of the core, pretty-printed, with one line end | The architecture's rule |
| Exit codes | 0, and 1 with `liepa-log: <command>: <message>` on stderr. 2 is clap's | As `describe` and `lines` |
| The other five commands | Still stubs | |

## Left for later

- **A pattern for `range`.** Step 4 has the `regex` crate.
- **A file whose zone changes,** such as across the start of summer time.
  A time without a zone is read in the zone of the example timestamp.
- **A time of day for a file that covers two days.**
- **More level words:** `NOTICE`, `SEVERE`, `PANIC`, `EMERG`, syslog
  priorities such as `<34>`, and levels as numbers.
- **Levels in the fields of JSON logs.** A level inside the 64 bytes is
  found today.
- **Calendar buckets:** weeks from Monday, and months.
- **A gap across an end of an interval.**
- **Other percentiles,** and a lower fence.
- **Durations as `90s` or `5m`** in `--min-seconds`.
- **Riding for a question with an interval.**
- **Several threads for one pass.**
- **JSON schemas for the results.** Step 5 needs them for the MCP tools.

## Step 3 is done when

- [ ] A time is read in the file's own form, as a date and a time, as a
      date alone, and as a time of day when the file covers one day.
- [ ] `at` returns the first record at or after a time, with the lines
      around it, on each of the five sample logs.
- [ ] `range` returns the records of an interval, says how many the
      interval holds, and pages with `--start-line`.
- [ ] On a generated file, `gaps` returns exactly the planted gaps with
      their lines.
- [ ] A record that is written late makes no gap that was not there.
- [ ] `stats` matches a second calculation that holds all durations in
      memory: the exact values are equal, and the percentiles are within
      the stated error.
- [ ] The `timeline` counts add up to the record count, and the level
      counts equal the planted ones.
- [ ] Each of the five commands answers on the 1 GB file in under 0.82
      seconds warm, twice the 0.41 seconds of step 1.
- [ ] A question about time on a file without timestamps says why it
      cannot answer.
- [ ] `core` has no unsafe code, no async code, and no dependency but
      `memchr` and `serde`.
- [ ] `architecture.md`, `plan.md` and the root `README.md` agree with the
      code.
- [ ] CI passes on GitHub on both systems.
