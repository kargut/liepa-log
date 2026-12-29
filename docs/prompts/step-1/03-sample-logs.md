# Prompt 3: Sample logs

Write five small invented log files, one for each timestamp family that
liepa-log reads, and the known facts of each. Steps 2 and 3 test the
timestamp parsers and the time questions against these files. A person must
be able to check any of them by reading it. This prompt writes no Rust code.

Read these first:

- `docs/prompts/step-1/README.md`: "Before you start" and the table "The
  sample logs". Those are the choices. This prompt is the procedure.
- `docs/architecture.md`: "Lines and records" and "Timestamps".

## The files

All five are under `testdata/`. Each has 40 to 60 lines. Every line is one
record. Times only go up. Lines end with `\n`, the last line too. The text
is UTF-8.

All five describe the same invented morning: 14 March 2026, starting a few
seconds after 09:15:00. Each file tells a small story of its own that a
reader can follow, such as a service that starts, serves requests, loses a
database connection and recovers.

| File | A line looks like | Notes |
|---|---|---|
| `iso8601.log` | `2026-03-14T09:15:02.123Z INFO order-service Started in 812 ms` | ISO 8601 with milliseconds and `Z` |
| `datetime.log` | `2026-03-14 09:15:02,123 [main] INFO  Started in 812 ms` | A space between date and time, a comma before the milliseconds, no zone |
| `syslog.log` | `Mar 14 09:15:02 demo-host orderd[4312]: Started in 812 ms` | No year, no fractions, no zone |
| `access.log` | `203.0.113.7 - - [14/Mar/2026:09:15:02 +0200] "GET /orders/17 HTTP/1.1" 200 5123` | The timestamp is not at the start of the line. It has a zone |
| `epoch.log` | `1773479702123 level=info msg="Started in 812 ms"` | Milliseconds since 1970 in UTC. Calculate the numbers, do not copy this one |

Rules for the content:

- **Levels.** Each file but `access.log` has INFO, WARN and ERROR records,
  and at least three ERROR records. In `access.log` the status codes play
  that part: at least three responses with a 5xx code.
- **One planted gap of exactly 90 seconds** in each file, somewhere in the
  middle third. Every other gap between neighbouring records is under 10
  seconds.
- **Two records with the same time** in each file, next to each other.
- **One repeated message** in each file: the same text five times, where
  only a number changes, such as `Retry 3 of 5`.
- **One line with a letter outside ASCII** in `iso8601.log`, such as a
  customer name with `ā` or `š`. The name is invented.
- **Numbers in messages** vary: durations, counts, identifiers.
- **Hosts, domains and addresses** come only from the reserved example
  ranges named in the README.
- **Nothing real:** no company, product, person, e-mail address, token or
  password, and nothing that looks like one.

## The facts

Beside each log, `<name>.facts.txt`, with these keys in this order, one
`key: value` on a line:

```
family: iso8601
lines: 48
records: 48
first_time: 2026-03-14T09:15:02.123Z
last_time: 2026-03-14T09:21:40.017Z
gap_after_line: 23
gap_seconds: 90
same_time_lines: 11, 12
repeated_text: Retry <n> of 5
repeated_count: 5
errors: 4
non_ascii_line: 31
```

- `family` is one of `iso8601`, `datetime`, `syslog`, `access`, `epoch`.
- `first_time` and `last_time` are written exactly as the file writes them.
  For `epoch.log` add a second line for each, `first_time_utc` and
  `last_time_utc`, in ISO 8601.
- `gap_after_line` is the line of the record before the 90 seconds.
- `errors` counts the ERROR records, or the 5xx responses in `access.log`.
- `non_ascii_line` is `none` in the four files that have no such line.

The numbers above are an example of the form. Yours come from your files.

## `testdata/README.md`

Short: what the five files are, the form of a facts file, that every byte is
invented, and that `.gitattributes` keeps git from changing the line ends
here. Say which hard cases are not in these files and belong to step 2:
stack traces, Windows line ends, a file with no timestamps, a file that
grows, and lines out of order.

## Check the facts

Do not trust your own counting. Check every facts file with a short Python
script that reads the log and calculates each value: the line count, the
first and the last time, every gap between neighbouring records, the lines
with equal times and the error count. Fix the log or the facts until they
agree. For `epoch.log`, check that the first number is 14 March 2026,
09:15 and some seconds, in UTC.

Delete the script when you are done. It is not part of the project.

Also check, with a command and not by eye:

- No file has a `\r` in it.
- Every file ends with one `\n`.
- `git check-attr text testdata/iso8601.log` reports `text: unset`.

## Rules

- No Rust code, and no change outside `testdata/`.
- No file over 60 lines.
- Do not commit.

## Report back

- The ten files and the README, with the line count of each log.
- The output of your check for each file.
- The story of each file in one sentence.
- Anything in the five formats that you were unsure of.
