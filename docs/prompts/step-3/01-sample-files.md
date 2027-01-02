# Prompt 1: Sample files

Step 3 counts levels and reads a time of day, and no sample log tests
either well. The nineteen logs write their levels in one plain way, and all
of them but one stay inside one day. Write two small invented logs: one
where the level is hard to find, and one that crosses midnight. Then add
the level counts to the facts of the five easy logs. A person must be able
to check every number by reading the file. This prompt writes no Rust code.

Read these first:

- `docs/prompts/step-3/README.md`: "Before you start" and the tables "Time
  arguments" and "Levels". Those are the choices. This prompt is the
  procedure.
- `testdata/README.md`, all of it.
- `testdata/datetime.log` and `testdata/stacktrace.log` with their facts,
  for the form.

## The two files

Both are under `testdata/`. Lines end with `\n`, the last line too. The
text is UTF-8, every line is a record, and times only go up.

### `levels.log`

The `datetime` family at the start of the line, without a zone, on the
morning of 14 March 2026 from 09:15. About 30 lines. It tells a small
story, as the other files do: a service that several programs log through,
each with its own way to write a level.

Every row of this table is in the file at least once:

| A line with | Counts as |
|---|---|
| `FATAL`, and `CRITICAL` | Errors |
| `ERROR`, and `ERR` | Errors |
| `WARN`, and `WARNING` | Warnings |
| `INFO` | Info |
| `DEBUG`, and `TRACE` | Debug |
| A level in lower case, and one with only a capital first letter | Its level |
| A level in square brackets, such as `[warn]` | Its level |
| A level after `level=`, and one in quotes after `"level":` | Its level |
| A level with a colon right after it, such as `ERROR:` | Its level |
| No level word at all | No level |

And each of these traps, on a line of its own:

| The trap | Counts as |
|---|---|
| `INFO` as the level, and the word `error` later in the message, inside the 64 bytes after the timestamp | Info |
| A thread named `[error-handler]` before the level `INFO` | Info |
| No level, and `error_count=0` in the message | No level |
| No level, and the path `/var/demo/log/error.log` in the message | No level |
| No level, and the word `errors` in the message | No level |
| No level, and `GET /debug/vars` in the message | No level |
| No level, and the word `ERROR` more than 64 bytes after the timestamp | No level |

Rules for the content:

- **Nothing real:** no company, product, person, e-mail address, token or
  password. Hosts, domains and addresses come only from `example.com`,
  `192.0.2.0/24`, `198.51.100.0/24` and `203.0.113.0/24`.
- **No line has two of the cases above.**
- **A trap line has its trap inside the 64 bytes after the timestamp,**
  except the last one of the table. Count the bytes.

### `two-days.log`

The `datetime` family at the start of the line, without a zone. 16 lines,
from 23:58 on 14 March 2026 to 00:03 on 15 March. It tells a small story
of a job that runs over midnight. One gap of exactly 45 seconds lies
across midnight: the record before it is on the 14th, and the record after
it is on the 15th. Every other gap is under 30 seconds. Every line has one
of the levels `INFO`, `WARN` and `ERROR`, in capitals, right after the
time.

## The facts

Beside each file, `<name>.facts.txt`, as `key: value` lines. The first
eight keys are the ones every facts file has, in the same order: `family`,
`place`, `lines`, `records`, `first_time`, `last_time`, `first_time_iso`
and `last_time_iso`. `testdata/README.md` says what each means.

Then, in both files, five keys that say what the timeline counts:

```
level_errors: 6
level_warnings: 4
level_info: 9
level_debug: 3
level_none: 8
```

The five add up to `records`.

Then the keys of the file:

| File | More keys |
|---|---|
| `levels.log` | `trap_lines`: the lines of the seven traps, with commas. `far_word_line`: the line of the last trap |
| `two-days.log` | `first_day: 2026-03-14`, `last_day: 2026-03-15`, `midnight_after_line`: the last line of the 14th, `gap_after_line` and `gap_seconds: 45` |

Line numbers start at 1.

## The facts of the five easy logs

The tests of step 3 walk the folder and compare the timeline of every file
that has the level keys. So the five facts files of step 1 get the same
five keys, after `errors`. Add them, and change no line that is there.

- **`iso8601`, `datetime`, `syslog` and `epoch`:** `level_errors` equals
  the `errors` that is there. If your count differs, stop and report it.
  Do not change the log.
- **`access.log`:** all of its 52 records are in `level_none`, and the
  other four keys are 0. Its `errors` counts the responses with a 5xx
  status, and a status is not a level. If your check finds a level word in
  one of its lines, stop and report it.

The five logs themselves do not change.

## `testdata/README.md`

Bring it in line:

- The first sentence counts the logs.
- A third table, "The files of step 3", with the file, the family and
  place, the lines, and what it is for, in one short phrase each. Prompt 3
  adds one more row to it.
- The section "The facts files" names the five level keys, and says which
  words count as which level, in one sentence that points to the table
  "Levels" of `docs/prompts/step-3/README.md`.
- The table "Keys that only some facts files have" gets the new keys.

## Check the facts

Do not trust your own counting. Check every facts file that has the level
keys with a short Python script. It reads the bytes, finds the timestamp
of each line with its own small parser, and looks for a level by the rules
of the README table "Levels": first in the 64 bytes before the timestamp,
then in the 64 bytes after it, whole words only, and the word that starts
first decides. It calculates again: the lines, the records, the first and
the last time in both forms, the five level counts, and the keys of each
file. Fix the file or the facts until they agree.

Also check, with a command and not by eye:

- Every trap of `levels.log` is on the line that `trap_lines` names, and
  the script gives each the level of the table.
- The word `ERROR` of the last trap starts more than 64 bytes after the
  end of its timestamp.
- The longest gap of `two-days.log` is 45 seconds, and no other gap is 30
  seconds or more.
- Both files end with one `\n` and hold no `\r`.
- `git status` shows no change in the nineteen logs that were there, and
  `git diff` shows only added lines in the five facts files of step 1.

Then run the tests of step 2. They walk this folder, and the two new files
must pass them as they are:

```powershell
cargo test --workspace --locked
```

Delete the script when you are done.

## Rules

- No Rust code, and no change outside `testdata/`.
- No file over 40 lines.
- Do not commit.

## Report back

- The two files, with the lines and the five level counts of each.
- The five level counts of each of the five easy logs.
- The output of your check for each file.
- Any line where you were unsure which level the rules give.
- Any hard case for levels that you think is missing.
