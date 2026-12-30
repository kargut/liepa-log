# Prompt 2: Time and the five parsers

Every question about time rests on reading a timestamp right. Build the time
type of the core, its calendar, and one parser for each of the five
families. A parser gets the bytes of a line and a place to start, and says
what time is written there and how many bytes it used. This prompt reads no
file.

Read these first, and take the decisions from them:

- `docs/prompts/step-2/README.md`: "Before you start", "Five changes to the
  plan's first outline", and the tables "Time" and "The five families".
  Those are the choices. This prompt is the procedure.
- `docs/architecture.md`: "Timestamps".
- `docs/scan-benchmark.md`: "What the numbers say". Parsing by hand cost 13
  nanoseconds a line there.

Then read `core/src/lib.rs`, and in `spikes/scan-bench/src/main.rs` the
functions `parse_timestamp`, `days_from_civil` and `format_timestamp`. They
are a starting point and not the answer: they read one format, with no zone
and a fixed fraction.

Where this prompt and a README table disagree, stop and report it.

## The time

- **A type for a time:** microseconds since 1970-01-01 00:00:00 in a 64-bit
  integer. It is ordered and copied freely.
- **The calendar,** by hand: days from a date and a date from days, in the
  proleptic Gregorian calendar, and the number of days of a month in a year.
- **Writing a time back** in the form of the README table, row "Written
  back". The caller says whether the file's times have a zone.
- **Valid years** are 1990 to 2100, for every family.

## What a parser returns

For a timestamp that starts at the given byte:

- **The time,** already in UTC when the text has a zone.
- **The zone as written:** none, UTC (`Z`), or an offset.
- **The bytes it used,** so the caller can show the timestamp as written.

Or nothing, when the bytes are not a timestamp of that family. A parser
never panics, whatever bytes it gets and wherever it starts, and it reads
no byte outside the line.

The `syslog` parser cannot return a time: it has no year. It returns the
month, the day and the time of day. A second function makes a time from
those and a year, and says when that day does not exist in that year.

## The five parsers

The README table says what each family reads. The details it leaves open:

- **Digits only where digits belong.** `2026-03-14T09:15:0x` is not a
  timestamp.
- **The fraction** has 1 to 9 digits. Digits after the sixth are cut. With
  a tenth digit the bytes are not a timestamp.
- **A zone of `+02`** is two hours. `+0230` and `+02:30` are two and a half.
  An offset over 18 hours is not a zone, and then the bytes before it still
  are a timestamp, with no zone.
- **`datetime` and a zone:** `2026-03-14 09:15:02 +0200` and
  `2026-03-14 09:15:02.123+02:00` both have one. In
  `2026-03-14 09:15:02 INFO` the text after the space is not a zone.
- **What comes after a timestamp** is the caller's business, with one
  exception: a number of the timestamp must not go on. `2026-03-14
  09:15:021` is not a timestamp, and neither is an `epoch` number with one
  more digit after it.
- **`epoch`** must not have a digit before it either. The caller passes the
  whole line and the place, so the parser can look one byte back.
- **`syslog` months** are `Jan` to `Dec`, with a capital first letter. The
  day is two digits, or a space and one digit.
- **`access`** needs its zone. `14/Mar/2026:09:15:02` alone is not a
  timestamp of this family.

Keep each parser in one function that a reader can follow from top to
bottom. No regular expression, no `str::parse`, no allocation.

## The public surface

`core` shows what the later prompts need and nothing more: the time type and
its writing, the family as an enum with its name as text, the zone, and one
function that parses a given family at a given place. Say in a doc comment
on each what it promises.

## Tests

Unit tests beside the code, and one test file for the families.

The calendar:

- Known days: 1970-01-01 is day 0. 2000-03-01, 2024-02-29, 2026-03-14 and
  2100-12-31 each against a number calculated in the test's comment.
- Every day from 1990-01-01 to 2100-12-31 goes to a number and back to the
  same date, and the numbers go up by one.
- 2024-02-29 and 2028-02-29 exist. 2026-02-29, 2100-02-29, a day 31 in
  April and a month 13 do not.

Writing back: a whole second, 123 milliseconds, 123,456 microseconds and
120 milliseconds, each with and without a zone.

Each family, as a table of cases in the test:

- Every form in the README table, with its expected time written out as
  ISO text.
- The first timestamp of each of the five logs in `testdata/`, copied into
  the test as text, with these expected times:

  | Log | First timestamp | Expected |
  |---|---|---|
  | `iso8601.log` | `2026-03-14T09:15:03.482Z` | `2026-03-14T09:15:03.482Z` |
  | `datetime.log` | `2026-03-14 09:15:01,207` | `2026-03-14T09:15:01.207` |
  | `access.log` | `14/Mar/2026:09:15:02 +0200` | `2026-03-14T07:15:02Z` |
  | `epoch.log` | `1773479705640` | `2026-03-14T09:15:05.640Z` |
  | `syslog.log` | `Mar 14 09:15:04`, with the year 2026 | `2026-03-14T09:15:04` |

- A zone that moves the time over midnight, over the end of a month and over
  New Year.
- Nine fraction digits are cut to six, and `.9999999` does not round up.
- Second 60.
- The edges of the valid years, on both sides.
- A timestamp at a place that is not 0, and at the very end of the line.
- The bytes used, for the shortest and the longest form of each family.
- What is refused: a letter where a digit belongs, a month 00, a day 32, an
  hour 24, a line that ends in the middle of the timestamp, an empty line,
  a place after the end of the line.
- `epoch`: 9, 11 and 12 digits are refused. 10 and 13 are read. A digit
  before or after refuses it.
- `syslog`: `Feb 29` with 2024 is a time, and with 2026 it is none.

One more test for "never panics": every parser, at every place from 0 to 80,
on a few hundred lines of bytes made with a small counter-based generator in
the test. The test only has to end.

## Rules

- `core` gains no dependency in this prompt.
- No file is read, and nothing is detected. Those are prompts 3 and 4.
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

1. Make 2100 a leap year, and see the calendar tests fail.
2. Round the fraction where it is cut, and see its test fail.
3. Add the offset of a zone where it is taken away, and see the `access`
   case fail.

## Report back

- The public items of `core`, each with its one-line doc comment.
- The number of test cases for each family.
- Any form of a family that you found in the wild and the table does not
  have.
- Anything you had to decide that the README tables did not settle.
