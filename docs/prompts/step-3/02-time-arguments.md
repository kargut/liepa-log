# Prompt 2: Time arguments

Every question of this step starts with a time that somebody wrote: "what
happened between 11:52 and 11:53". The file writes its times one way, a
person writes them another way, and an assistant copies them from an
earlier answer. Build the one function that turns such a text into a time
of the file. It needs the index of the file, because a time of day needs
the day and a syslog time needs the year. This prompt answers no question
yet.

Read these first, and take the decisions from them:

- `docs/prompts/step-3/README.md`: "Before you start", "Six changes to the
  plan's first outline" and the table "Time arguments". Those are the
  choices. This prompt is the procedure.
- `docs/prompts/step-2/README.md`: the tables "Time" and "The five
  families". They say what a parser of a family reads.
- `docs/architecture.md`: "Timestamps" and "Results".

Then read in `core/src/`: `time.rs`, `timestamp.rs`, `format.rs`,
`detect.rs` for what the example of a detection holds, `index.rs` for the
totals, `describe.rs` for how it finds the zone of a file, and `error.rs`.

Where this prompt and a README table disagree, stop and report it.

## What goes in and what comes out

In: the text, and the index of the file.

Out: the time, in the scale of the file's times, and whether the zone of
the file was filled in. The results of the later prompts need the second
for a note.

The function reads no file. Everything it needs is in the index: the
family, the zone of the file, and the first and the last record.

## The four forms

Try them in this order. The whole text must be used: no space before it,
none after it, and nothing left over.

1. **The file's own form.** The parser of the file's family, at byte 0 of
   the text, must use every byte. `14/Mar/2026:09:15:02 +0200` for an
   `access` file, `Mar 14 09:15:02` for a `syslog` file, `1773479702` or
   `1773479702250` for an `epoch` file.
2. **Date and time.** `2026-03-14`, then `T`, `t` or one space, then
   `11:52` or `11:52:02`. After the seconds, an optional fraction of 1 to 9
   digits behind `.` or `,`. Then an optional zone: `Z`, `z`, `+02:00`,
   `+0200` or `+02`. A zone can follow the minutes too. The date has `-`
   between its parts.
3. **Date alone.** `2026-03-14`: midnight at the start of that day. No
   zone.
4. **Time of day.** `11:52`, `11:52:02` or `11:52:02.250`. No zone.

What the parsers of step 2 give you, and what they do not:

- They read whole timestamps with seconds. Forms 2 to 4 leave parts out, so
  they need a small reader of their own. Use the pieces that
  `timestamp.rs` has for digits, fractions and zones, and make them
  visible inside the crate where they are private. Do not write a second
  reader for a zone.
- The hour is 00 to 23, the minute 00 to 59, the second 00 to 60. The date
  exists, and the year is 1990 to 2100. A fraction finer than a
  microsecond is cut.

## The zone

The zone of a file is the zone of its example timestamp: none, UTC or an
offset. `describe` works it out today, with a second source for a format
that was given and matched no sampled line. Move that to one place, and
let `describe` and this prompt both ask there. So does the question
whether the times of a file are written back with `Z`.

| The text | The file's times | Read as |
|---|---|---|
| Has a zone | Have a zone | Converted to UTC |
| Has no zone | Have none | As written |
| Has no zone | Have a zone | In the zone of the file, then converted to UTC. The function says that it filled the zone in |
| Has a zone | Have none | An error |

A time in the file's own form goes the same way. An `epoch` time is UTC
and needs nothing.

## The day and the year

**A time of day** gets the day of the first record, in the zone of the
file. It is accepted when the last record is on the same day, in that
zone. A file whose first record is at 22:10 UTC and that writes `+02:00`
starts on the next day: check the arithmetic with such a file.

**A syslog time** has no year. Try each year from the year of the first
record to the year of the last, and leave out a year in which the day does
not exist. Take the year that puts the time inside the file: at or after
the first record and at or before the last. When no year does, take the one
that puts it nearest to the file, and of two that are equally near the
later one. When the day exists in none of the years, that is the error for
a day that does not exist.

## Errors

Each gets a message that says what to do next. These are the messages. A
test compares each, whole.

| When | Message |
|---|---|
| The text is none of the four forms | `"<text>" is not a time. Write it as the file does, or as 2026-03-14T11:52:02, 2026-03-14 11:52, 2026-03-14 or 11:52` |
| The text is empty | The same |
| A day or a time that does not exist, such as `2026-02-30` or `25:00` | `"<text>" is not a time: 2026-02-30 does not exist` and `"<text>" is not a time: the hour is 00 to 23`. One clause for each part that can be wrong |
| A year outside 1990 to 2100 | `"<text>" is not a time: the year is 1990 to 2100` |
| A time of day, and the file covers more than one day | `"11:52" has no date, and the file covers 2026-03-14 to 2026-03-15. Write the date too, as in 2026-03-14T11:52` |
| A zone, and the file's times have none | `"<text>" has a zone, and the times of the file have none. Write the time without a zone` |
| The file has no format | `<file> has no timestamps that liepa-log found, so it has no times to ask for. Pass a time format, or read the file by lines` |
| The file has a format and no record | `<file> has no line with a timestamp of the format <format>, so it has no times to ask for. Pass another time format, or read the file by lines` |

The example in the fifth message is made from the first day of the file
and the text that was passed. The path in the last two is the path as the
caller wrote it. Those two are needed by every question of this step, so
make them easy to reach from the later prompts.

## Tests

Each test asks the store for the index of a file of `testdata/`, and then
reads times against it. Compare a time by writing it back as ISO text.

The forms:

- **The file's own form, for each of the five easy logs:** `first_time` of
  the facts reads as `first_time_iso`, and `last_time` as `last_time_iso`.
  The test walks every file of the folder that has a family, the hard
  files too. Syslog files are asked with the year of their facts.
- **Date and time,** on `datetime.log`: with `T`, with `t`, with a space,
  without seconds, with a fraction behind `.` and behind `,`, with nine
  digits of fraction.
- **Date alone,** on `datetime.log`: `2026-03-14` is midnight.
- **Time of day,** on `datetime.log`: `09:16`, `09:16:05` and
  `09:16:05.607` are on 14 March 2026.
- **What a time writes back reads as the same time:** for the first and
  the last record of every file with a family, `to_iso` and then this
  function.

The zone:

- **`iso8601.log`,** which writes `Z`: `2026-03-14T09:16:00Z`,
  `2026-03-14T11:16:00+02:00` and `2026-03-14T09:16:00` are one time. None
  of them reports a zone that was filled in with an offset.
- **`access.log`,** which writes `+0200`: `09:16` is
  `2026-03-14T07:16:00Z`, and the function says the zone was filled in.
  `2026-03-14T07:16:00Z` is the same time, with nothing filled in.
- **`iso-offset.log`:** its `first_time` reads as its `first_time_iso`, and
  `11:15:03` is `2026-03-14T09:15:03Z`.
- **`epoch.log`:** `1773479705640` and `2026-03-14T09:15:05.640` are one
  time.
- **A zone on `datetime.log`** is refused.
- **A file that starts late in the evening, in UTC.** Made in the test:
  records from `2026-03-14T23:50:00+02:00` to `2026-03-15T00:10:00+02:00`.
  In UTC that is one day, and in the zone of the file it is two. A time of
  day is refused.
- **The other way round.** Records from `2026-03-15T01:30:00+02:00` to
  `2026-03-15T02:30:00+02:00`: two days in UTC, one in the zone of the
  file. `01:45` is `2026-03-14T23:45:00Z`.

The day and the year:

- **`two-days.log`:** a time of day is refused, with the two days of its
  facts in the message. A date and a time are read.
- **`syslog.log` with the year 2026:** `Mar 14 09:16:00` is in 2026.
- **`syslog-newyear.log` with the year 2027:** `Dec 31 23:59:00` is in
  2026 and `Jan  1 00:00:00` is in 2027. `Jan  2 00:00:00`, which is after
  the last record, is in 2027, and `Dec 30 12:00:00`, which is before the
  first, is in 2026. A time of day is refused.
- **A leap day.** A syslog file made in the test with `Feb 28`, `Feb 29`
  and `Mar  1`, asked with the year 2024: `Feb 29 12:00:00` is read. Asked
  with the year 2026, where the file has two records, it is the error for
  a day that does not exist.

The errors:

- **Each message of the table,** whole.
- **Text that is nearly a time:** a space before it, a space after it,
  `2026-03-14T`, `2026-03-14 11`, `11:5`, `11:52:`, `11:52:02.`,
  `2026-3-14`, `11:52Z` and `2026-03-14Z`. Each is not a time.
- **`no-timestamps.txt`:** the message for a file with no format.
- **`datetime.log` with the format `syslog@start`:** the message for a
  file with no record.

`describe` must answer as before: its tests pass with no change to them.

## Rules

- `core` gains no dependency.
- No question about time, no interval, no pass. Those are the next
  prompts.
- No clock of the machine. A time is compared with the file and with
  nothing else.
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

1. Read a time without a zone as UTC in a file that writes `+02:00`, and
   see the `access.log` test fail.
2. Take the day of the first record in UTC, and see the two tests of files
   made with `+02:00` fail.
3. Give a syslog time the year of the last record without looking, and see
   the `syslog-newyear.log` test fail.
4. Let the parser of the family use only the start of the text, and see a
   "nearly a time" test fail.

## Report back

- The public items this prompt added to `core`, each with its one-line doc
  comment.
- Every error message, as a list.
- What you moved out of `describe.rs`, and where it is now.
- Any text that a person is likely to write and that is refused.
- Anything you had to decide that the README table did not settle.
