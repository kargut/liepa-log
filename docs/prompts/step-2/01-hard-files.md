# Prompt 1: Hard files

The five sample logs of step 1 are easy on purpose: every line is a record,
and times only go up. Step 2 reads real files, and real files are not like
that. Write fourteen small invented logs, one for each hard case, and the
known facts of each. A person must be able to check any of them by reading
it. This prompt writes no Rust code.

Read these first:

- `docs/prompts/step-2/README.md`: "Before you start" and the tables "Time",
  "The five families", "The place in the line", "Records" and "The line
  reader". Those are the choices. This prompt is the procedure.
- `testdata/README.md` and one log with its facts, such as
  `testdata/datetime.log` and `testdata/datetime.facts.txt`, for the form.

## The files

All are under `testdata/`. Each has at most 40 lines. Unless the table says
otherwise: lines end with `\n`, the last line too, the text is UTF-8, times
only go up, and the morning is 14 March 2026 from 09:15.

| File | Family and place | What is hard |
|---|---|---|
| `stacktrace.log` | `datetime` at the start, a comma before the milliseconds | Two lines of a start banner before the first record. Twelve records. Two of them have a stack trace under them, of 6 and of 9 lines, and one trace has an empty line inside. One record has a message that runs on for two more lines |
| `crlf.log` | `iso8601` at the start, with `Z` | 20 lines, and every one ends with `\r\n` |
| `no-newline.log` | `datetime` at the start | 10 lines. The last one has no line end |
| `no-timestamps.txt` | none | 18 lines of plain text, such as notes on settings. Two lines have a date in the middle of a sentence, at different places. One line starts with the ten digits `0000481516` |
| `bom.log` | `iso8601` at the start, with `Z` | The file starts with the three bytes of the UTF-8 byte order mark. 8 lines |
| `utf16.log` | none | UTF-16, little endian, with its byte order mark. 5 lines that would be `iso8601` in UTF-8 |
| `invalid-utf8.log` | `datetime` at the start | 8 lines. Line 3 has the single byte `0xFF` inside its message. Line 6 ends with the byte `0xC4` and nothing after it |
| `bracket.log` | `datetime` at column 1 | 15 lines like `[2026-03-14 09:15:02] INFO Started in 640 ms` |
| `nginx-error.log` | `datetime` at the start, with `/` in the date | 15 lines like `2026/03/14 09:15:02 [error] 4312#0: *17 upstream timed out`. The `[` after the time is a trap for the bracket place |
| `level-first.log` | `datetime` at column 6 | 15 lines like `INFO  2026-03-14 09:15:02.123 Started`. The level is padded to five characters and followed by one space |
| `syslog-newyear.log` | `syslog` at the start | 16 lines from `Dec 31 23:58` to `Jan  1 00:03`. The day of `Jan  1` is padded with a space. The last record is in 2027 |
| `out-of-order.log` | `iso8601` at the start, with `Z` | 20 lines. Three records are each earlier than the record before them, by under a second |
| `epoch-seconds.log` | `epoch` at the start | 12 lines like `1773479702.250 worker-2 Job 17 done`: seconds with three digits after the point |
| `iso-offset.log` | `iso8601` at the start | 12 lines like `2026-03-14T11:15:02.123456+02:00 INFO Started`: microseconds, and a zone of two hours, so the first record is at 09:15 in UTC |

Rules for the content:

- **Each file tells a small story,** as the step 1 files do.
- **Nothing real:** no company, product, person, e-mail address, token or
  password. Hosts, domains and addresses come only from `example.com`,
  `192.0.2.0/24`, `198.51.100.0/24` and `203.0.113.0/24`.
- **Stack trace lines** start with four spaces and `at `, and name invented
  functions. One trace has a `Caused by:` line that starts at byte 0.
- **No line in `stacktrace.log` but a record start** has a timestamp at
  byte 0. One trace line holds a date in its text, as a trap.
- **Calculate the epoch numbers.** Do not copy the one in the table.

## The facts

Beside each file, `<name>.facts.txt`, as `key: value` lines. The name is the
file name without its extension. Every file has these keys first, in this
order:

```
family: datetime
place: start
lines: 31
records: 12
first_time: 2026-03-14 09:15:02,118
last_time: 2026-03-14 09:16:40,907
first_time_iso: 2026-03-14T09:15:02.118
last_time_iso: 2026-03-14T09:16:40.907
```

- `family` is one of the five, or `none`.
- `place` is `start`, `column <n>` or `bracket`. It is `none` when the
  family is.
- `first_time` and `last_time` are written exactly as the file writes them.
- `first_time_iso` and `last_time_iso` are the same times in the form of
  the README table "Time", row "Written back": a zone is converted to UTC
  and ends with `Z`, and a time without a zone has none.
- A file with no format has `family`, `place`, `lines` and `records: 0`,
  and no time keys.

Then the keys of that file's hard case:

| File | More keys |
|---|---|
| `stacktrace.log` | `lines_before_first_record`, `record_lines` (the first line of every record, with commas), `longest_record_lines`, `trap_line` (the trace line with a date in it) |
| `crlf.log` | `crlf_lines` |
| `no-newline.log` | `ends_with_line_end: no` |
| `no-timestamps.txt` | `date_in_text_lines`, `ten_digits_line` |
| `bom.log` | `byte_order_mark: utf-8` |
| `utf16.log` | Only `refused: utf-16` and `lines: 5` |
| `invalid-utf8.log` | `invalid_lines` |
| `syslog-newyear.log` | `year_of_last_record: 2027`, `newyear_after_line` (the last line of 2026) |
| `out-of-order.log` | `out_of_order`, `out_of_order_lines` |

Line numbers start at 1.

## The facts of the five step 1 logs

The tests of step 2 walk the folder and read every facts file in one way.
So the five facts files of step 1 get the keys they do not have yet. Add
them, and change no line that is there:

- `place`, after `family`: `start` for four of them, `bracket` for
  `access.facts.txt`.
- `first_time_iso` and `last_time_iso`, after `last_time`. In
  `epoch.facts.txt` they stand beside `first_time_utc` and `last_time_utc`
  and say the same.
- `year_of_last_record: 2026`, in `syslog.facts.txt`.

The five logs themselves do not change.

## Writing exact bytes

Five files need bytes that an editor changes without saying so: `crlf.log`,
`no-newline.log`, `bom.log`, `utf16.log` and `invalid-utf8.log`. Write those
with a short Python script that writes bytes, and look at the result with a
hex dump of the first and the last 32 bytes.

## `testdata/README.md`

Bring it in line:

- A second table, "The hard files", with the file, the family and place,
  the lines, and what is hard, in one short phrase each.
- A section on the keys that only some facts files have.
- Take out the section "Not in these files". What is still not in a file
  moves to one sentence: a file that grows and a line over 1 MB are built by
  the tests.

In the part on the five files of step 1, only the list of keys changes: it
names the new ones.

## Check the facts

Do not trust your own counting. Check every facts file, the five of step 1
too, with a short Python script that reads the bytes and calculates each value
again: the lines, the records, the first and the last time in both forms, and
the keys of the hard case. The script needs its own small parser for each form
of timestamp. Fix the file or the facts until they agree.

Also check, with a command and not by eye:

- `crlf.log` has 20 `\r\n` and no `\n` without a `\r` before it.
- `no-newline.log` does not end with `\n`.
- `bom.log` starts with `EF BB BF`, and `utf16.log` with `FF FE`.
- No other file has a `\r`, and every other file ends with one `\n`.
- `git check-attr text testdata/crlf.log` reports `text: unset`.
- `git status` shows no change in the five logs of step 1, and `git diff`
  shows only added lines in their five facts files.

Delete both scripts when you are done.

## Rules

- No Rust code, and no change outside `testdata/`.
- No file over 40 lines.
- Do not commit.

## Report back

- The files, with the lines and the records of each.
- The output of your check for each file.
- Anything in a format that you were unsure of.
- Any hard case you think is missing.
