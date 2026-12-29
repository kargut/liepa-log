# Sample logs

Five small invented logs, one for each timestamp family that liepa-log
reads. Steps 2 and 3 test the timestamp parsers and the time questions
against them. Each file is short enough to check by reading.

Every byte here is invented. No line comes from a real system. Hosts and
addresses use only the reserved example ranges: `example.com`,
`192.0.2.0/24`, `198.51.100.0/24` and `203.0.113.0/24`.

## The files

All five describe the same morning, 14 March 2026, starting a few seconds
after 09:15:00.

| File | Family | Lines | The story |
|---|---|---|---|
| `iso8601.log` | ISO 8601 with milliseconds and `Z` | 48 | An order service loses its database, gives up after five attempts and recovers |
| `datetime.log` | Date, space, time, a comma before the milliseconds, no zone | 50 | An import job loads three CSV files and waits for a table lock |
| `syslog.log` | Syslog: no year, no fractions, no zone | 44 | A backup pauses while the host runs on battery, and finishes when power returns |
| `access.log` | Web server format with a zone, not at the start of the line | 52 | A shop answers visitors, fails with five 5xx responses and comes back |
| `epoch.log` | Milliseconds since 1970 in UTC | 46 | A thumbnail worker fails two uploads, sleeps on an empty queue and wakes up |

In every file:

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
lines: 48
records: 48
first_time: 2026-03-14T09:15:03.482Z
last_time: 2026-03-14T09:19:10.642Z
gap_after_line: 27
gap_seconds: 90
same_time_lines: 13, 14
repeated_text: Reconnect attempt <n> failed
repeated_count: 5
errors: 4
non_ascii_line: 11
```

- `family` is one of `iso8601`, `datetime`, `syslog`, `access`, `epoch`.
- `first_time` and `last_time` are written exactly as the file writes them.
  `epoch.facts.txt` has a second line after each, `first_time_utc` and
  `last_time_utc`, in ISO 8601.
- `gap_after_line` is the line of the record before the 90 seconds.
- `repeated_text` has `<n>` where the number changes.
- `errors` counts the ERROR records. In `access.log` it counts the
  responses with a 5xx status. In `epoch.log` the level is written
  `level=error`.
- `non_ascii_line` is `none` in the four files that have no such line.

Line numbers start at 1.

## Two things to know before writing a test

- **`access.log` has the zone `+0200`.** Its first record is at 09:15:02
  local time, which is 07:15:02 in UTC.
- **`syslog.log` writes the level as the first word of the message,** such
  as `upsmon[811]: WARN Battery at 96 percent`. Plain syslog has no level
  in the line.

## Line ends

`.gitattributes` has the line `testdata/** -text`. Git does not change the
line ends of anything in this folder, on any system.

## Not in these files

These hard cases belong to step 2, which writes its own files for them:

- Stack traces, where a record has more than one line.
- Windows line ends.
- A file with no timestamps.
- A file that grows while it is read.
- Lines out of order.
