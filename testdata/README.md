# Sample logs

Twenty-two small invented logs. Five are easy: one for each timestamp family
that liepa-log reads, and every line is a record. Fourteen are hard: one for
each case that step 2 must read right. Three are for step 3: one where the
level is hard to find, one that crosses midnight, and one where a worker
writes its lines thirty seconds late. Steps 2 and 3 test the
line reader, the timestamp parsers and the time questions against them. Each
file is short enough to check by reading.

Every byte here is invented. No line comes from a real system. Hosts and
addresses use only the reserved example ranges: `example.com`,
`192.0.2.0/24`, `198.51.100.0/24` and `203.0.113.0/24`.

## The files

The five easy files all describe the same morning, 14 March 2026, starting
a few seconds after 09:15:00.

| File | Family | Lines | The story |
|---|---|---|---|
| `iso8601.log` | ISO 8601 with milliseconds and `Z` | 48 | An order service loses its database, gives up after five attempts and recovers |
| `datetime.log` | Date, space, time, a comma before the milliseconds, no zone | 50 | An import job loads three CSV files and waits for a table lock |
| `syslog.log` | Syslog: no year, no fractions, no zone | 44 | A backup pauses while the host runs on battery, and finishes when power returns |
| `access.log` | Web server format with a zone, not at the start of the line | 52 | A shop answers visitors, fails with five 5xx responses and comes back |
| `epoch.log` | Milliseconds since 1970 in UTC | 46 | A thumbnail worker fails two uploads, sleeps on an empty queue and wakes up |

In each of the five:

- Every line is one record, and times only go up.
- Lines end with `\n`, the last line too. The text is UTF-8.
- **One gap of exactly 90 seconds** is in the middle third. Every other gap
  between neighbouring records is under 10 seconds.
- **Two neighbouring records have the same time.** No other two do.
- **One text repeats five times,** and only one number in it changes. No
  other text repeats more than three times.
- **At least three records are errors.**

Only `iso8601.log` has a letter outside ASCII, on one line.

## The facts files

Beside each log is `<name>.facts.txt`: one `key: value` on a line, always
in this order.

```
family: iso8601
place: start
lines: 48
records: 48
first_time: 2026-03-14T09:15:03.482Z
last_time: 2026-03-14T09:19:10.642Z
first_time_iso: 2026-03-14T09:15:03.482Z
last_time_iso: 2026-03-14T09:19:10.642Z
gap_after_line: 27
gap_seconds: 90
same_time_lines: 13, 14
repeated_text: Reconnect attempt <n> failed
repeated_count: 5
errors: 4
level_errors: 4
level_warnings: 11
level_info: 33
level_debug: 0
level_none: 0
non_ascii_line: 11
```

- `family` is one of `iso8601`, `datetime`, `syslog`, `access`, `epoch`.
- `place` says where in the line the timestamp is: `start`, `column <n>` or
  `bracket`. It is `start` in four of the five, and `bracket` in
  `access.facts.txt`.
- `first_time` and `last_time` are written exactly as the file writes them.
  `epoch.facts.txt` has a second line after each, `first_time_utc` and
  `last_time_utc`, in ISO 8601.
- `first_time_iso` and `last_time_iso` are the same two times as liepa-log
  writes them back: ISO 8601 with `T`. A time with a zone is converted to
  UTC and ends with `Z`. A time without a zone has none. In
  `epoch.facts.txt` they come after `last_time_utc` and say the same as the
  two `_utc` keys.
- `gap_after_line` is the line of the record before the 90 seconds.
- `repeated_text` has `<n>` where the number changes.
- `errors` counts the ERROR records. In `access.log` it counts the
  responses with a 5xx status. In `epoch.log` the level is written
  `level=error`.
- `level_errors`, `level_warnings`, `level_info`, `level_debug` and
  `level_none` say what the timeline of step 3 counts. Each record is in
  one of the five, so they add up to `records`. `FATAL`, `CRITICAL`, `ERROR`
  and `ERR` count as errors, `WARN` and `WARNING` as warnings, `INFO` as
  info, and `DEBUG` and `TRACE` as debug, in any letter case, and only as a
  whole word near the timestamp: the table
  ["Levels"](../docs/prompts/step-3/README.md#levels) of
  `docs/prompts/step-3/README.md` has the rules. In four of the five,
  `level_errors` equals `errors`. In `access.facts.txt` all 52 records are
  in `level_none`, because a status is not a level.
- `non_ascii_line` is `none` in the four files that have no such line.

`syslog.facts.txt` has one more key after `last_time_iso`:
`year_of_last_record: 2026`. A syslog line has no year.

Line numbers start at 1.

## Two things to know before writing a test

- **`access.log` has the zone `+0200`.** Its first record is at 09:15:02
  local time, which is 07:15:02 in UTC.
- **`syslog.log` writes the level as the first word of the message,** such
  as `upsmon[811]: WARN Battery at 96 percent`. Plain syslog has no level
  in the line.

## The hard files

Fourteen files, one for each hard case of step 2. Each has at most 40
lines. Unless the table says otherwise: every line is a record, lines end
with `\n`, the last line too, the text is UTF-8, times only go up, and the
morning is 14 March 2026 from 09:15.

| File | Family and place | Lines | What is hard |
|---|---|---|---|
| `stacktrace.log` | `datetime` at the start | 31 | Twelve records under a banner of two lines, with two stack traces and one message of three lines |
| `crlf.log` | `iso8601` at the start | 20 | Every line ends with `\r\n` |
| `no-newline.log` | `datetime` at the start | 10 | The last line has no line end |
| `no-timestamps.txt` | none | 18 | Plain text, with two dates inside sentences and one line that starts with ten digits |
| `bom.log` | `iso8601` at the start | 8 | The file starts with the UTF-8 byte order mark |
| `utf16.log` | none | 5 | UTF-16, little endian, with its byte order mark: the file is refused |
| `invalid-utf8.log` | `datetime` at the start | 8 | Two lines have a byte that is not UTF-8 |
| `bracket.log` | `datetime` at column 1 | 15 | The time stands between `[` and `]` at the start of the line |
| `nginx-error.log` | `datetime` at the start | 15 | `/` in the date, and a `[` right after the time |
| `level-first.log` | `datetime` at column 6 | 15 | A level of five characters before the time |
| `syslog-newyear.log` | `syslog` at the start | 16 | The year changes from 2026 to 2027 after line 8 |
| `out-of-order.log` | `iso8601` at the start | 20 | Three records are earlier than the record before them |
| `epoch-seconds.log` | `epoch` at the start | 12 | Seconds with three digits after the point |
| `iso-offset.log` | `iso8601` at the start | 12 | Microseconds, and the zone `+02:00` |

Each has its facts in `<name>.facts.txt`, where the name is the file name
without its extension. The first eight keys are the same in every file, in
this order: `family`, `place`, `lines`, `records`, `first_time`,
`last_time`, `first_time_iso`, `last_time_iso`. Two files differ:

- **`no-timestamps.facts.txt`** has `family: none`, `place: none`, `lines`
  and `records: 0`, and no time keys.
- **`utf16.facts.txt`** has only `refused: utf-16` and `lines: 5`.

Four things to know before writing a test:

- **`bracket.log` has the place `column 1`, not `bracket`.** Every line
  votes for both, and a column wins a tie. `access.log` has the place
  `bracket`, because its `[` is not at the same byte in every line.
- **`first_time` and `last_time` belong to the first and the last record of
  the file.** In `out-of-order.log` these are also the earliest and the
  latest time. Each record after a late one is later than every record
  before it.
- **`syslog-newyear.log` starts on 31 December 2026,** not on 14 March.
- **`iso-offset.log` starts at 11:15 as written,** which is 09:15 in UTC.

A file that grows, a line over 1 MB and the twins of the five easy files
with Windows line ends are not here. The tests build them.

A test fails when a log here has no facts file, or a facts file has no log.
This file is the only other file in the folder.

## The files of step 3

Three files, one for each thing that no other log tests well: a level that
is hard to find, a time of day that means two days, and a gap that was never
there. In all three, every line is a record, lines end with `\n`, the last
line too, and the text is UTF-8. In the first two, times only go up.

| File | Family and place | Lines | What it is for |
|---|---|---|---|
| `levels.log` | `datetime` at the start | 30 | Every way to write a level, and seven lines with a word that looks like a level and is none |
| `two-days.log` | `datetime` at the start | 16 | A job that runs over midnight, with a gap of 45 seconds across it |
| `late-burst.log` | `iso8601` at the start | 24 | Six lines in a row that were written thirty seconds late, and the record after them |

Their facts have the eight shared keys, then the five level keys, then the
keys of the file.

Four things to know before writing a test:

- **`levels.log` is the morning of 14 March 2026 from 09:15.** Nine
  programs log through one relay, and each writes its level in its own way:
  in capitals, in lower case, as `Warning`, as `[WARN]`, as `level=DEBUG`,
  as `"level":"ERROR"` and as `ERROR:`. No line has two of these.
- **`trap_lines` names the seven traps in this order:** `INFO` as the level
  and the word `error` later in the message. A thread named
  `[error-handler]` before the level `INFO`. Then five lines without a
  level, with `error_count=0`, with the path `/var/demo/log/error.log`,
  with the word `errors`, with `GET /debug/vars`, and with the word `ERROR`
  66 bytes after the timestamp. The first two count as info, and the other
  five have no level.
- **`two-days.log` writes whole seconds,** from 23:58:04 on 14 March 2026
  to 00:03:10 on 15 March. Line 6 is at 23:59:40 and line 7 is at 00:00:25.
  Every line has `INFO`, `WARN` or `ERROR` right after the time.
- **`late-burst.log` has a clock that its lines do not follow.** Two workers
  log through a gateway, with `Z` after the milliseconds, from 09:15:02 on
  14 March 2026. The buffer of `worker-b` holds its lines for thirty seconds
  and writes six of them at once: lines 14 to 19 are 28 to 31 seconds
  earlier than line 13, and among themselves their times go up. Line 20 is
  one second later than line 13. Measured from line 19 it would have a gap
  of 29.250 seconds, and the log was silent for one. The one silence that
  is real is the 12 seconds after line 8. Every other gap, measured from
  the latest time so far, is under 5 seconds. The first record has the
  earliest time of the file, and the last record the latest.

## Keys that only some facts files have

| Key | In the facts of | Means |
|---|---|---|
| `level_errors`, `level_warnings`, `level_info`, `level_debug`, `level_none` | The five easy logs, `levels.log`, `two-days.log`, `late-burst.log` | The records of each level, and the records without one. See "The facts files" |
| `trap_lines` | `levels.log` | The lines of the seven traps, with commas. Each has a word that looks like a level and is none |
| `far_word_line` | `levels.log` | The last trap: its `ERROR` starts more than 64 bytes after the timestamp, which is too far to be a level |
| `first_day`, `last_day` | `two-days.log` | The day of the first record and the day of the last |
| `midnight_after_line` | `two-days.log` | The last line of 14 March |
| `gap_after_line`, `gap_seconds` | `two-days.log` | The line of the record before the longest gap, and its 45 seconds. Every other gap is under 30 seconds |
| `gap_after_line`, `gap_seconds` | `late-burst.log` | The same two for the longest gap by the clock, the latest time of the records so far: 12 seconds. Every other such gap is under 5 seconds |
| `false_gap_after_line` | `late-burst.log` | The last line of the burst |
| `false_gap_seconds` | `late-burst.log` | The gap that the record after the burst would have, measured from that line and not from the clock. It is longer than `gap_seconds`, and no answer reports it |
| `lines_before_first_record` | `stacktrace.log` | The lines of the banner. They belong to no record |
| `record_lines` | `stacktrace.log` | The first line of every record, with commas |
| `longest_record_lines` | `stacktrace.log` | How many lines the longest record has, with its first line |
| `trap_line` | `stacktrace.log` | The trace line that has a date and a time in its text. It starts no record |
| `crlf_lines` | `crlf.log` | The lines that end with `\r\n` |
| `ends_with_line_end` | `no-newline.log` | `no` |
| `date_in_text_lines` | `no-timestamps.txt` | The two lines with a date and a time inside a sentence |
| `ten_digits_line` | `no-timestamps.txt` | The line that starts with `0000481516`. Read as seconds, that is a day in 1970, which is not a valid year |
| `byte_order_mark` | `bom.log` | `utf-8` |
| `refused` | `utf16.log` | `utf-16` |
| `invalid_lines` | `invalid-utf8.log` | The lines with a byte that is not UTF-8: `0xFF` inside line 3, and `0xC4` at the end of line 6 |
| `year_of_last_record` | `syslog.log`, `syslog-newyear.log` | The year a test must name, because the file does not |
| `newyear_after_line` | `syslog-newyear.log` | The last line of 2026 |
| `out_of_order` | `out-of-order.log`, `late-burst.log` | How many records are out of order: earlier than the latest time of the records before them |
| `out_of_order_lines` | `out-of-order.log`, `late-burst.log` | The lines of those records |

The keys of the hard case come after the eight shared keys. In
`syslog.facts.txt`, `year_of_last_record` comes after `last_time_iso`. In
the facts of the five easy logs, the level keys come after `errors`.

## Line ends

`.gitattributes` has the line `testdata/** -text`. Git does not change the
line ends of anything in this folder, on any system. `crlf.log` keeps its
`\r\n` because of it.

Five files have bytes that an editor changes without saying so: `crlf.log`,
`no-newline.log`, `bom.log`, `utf16.log` and `invalid-utf8.log`. Change them
with a script that writes bytes, and look at the result with a hex dump.
