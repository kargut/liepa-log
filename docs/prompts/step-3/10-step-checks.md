# Prompt 10: Whole-step checks and docs

Nine prompts built step 3 in pieces, and each tested its own piece. Nobody
has yet asked whether the step as a whole does what the plan says. Check
every line of "Step 3 is done when" against a test or a measurement,
measure the five commands on the 1 GB file, and bring the documents in
line with what was built. This prompt adds tests and changes documents.
It changes code only to fix what a check finds.

Read these first:

- `docs/prompts/step-3/README.md`, all of it. The checklist at its end is
  the subject of this prompt.
- `docs/plan.md`: step 3, and the first lines of steps 4 and 5.
- `docs/architecture.md`: "One question, four names", "Reading a file",
  "Results", "Repository layout", "Dependencies" and "Not decided yet".
- `docs/scan-benchmark.md`: "The pass of step 2".
- `testdata/README.md` and the root `README.md`.

Then read the code of the step: what `core/src/` gained, `core/tests/`,
the five command modules in `app/src/`, and `app/tests/`.

## The checklist

For each line of "Step 3 is done when", name the test that proves it.
Where no test does, write it. Where a test claims it and proves less, make
it prove it. Keep the list for the report.

Checks that the earlier prompts did not have:

- **The five questions agree with each other.** For every file of
  `testdata/` with a family, and for a generated log of 4 MB:
  - `interval.records` of all four questions that have it equals the
    `records` of `describe`.
  - The `out_of_order` of `gap_stats` equals that of `describe`.
  - The first gap of `find_gaps` has the `max_seconds` of `gap_stats`.
  - `find_time` at the time of the `after` record of the longest gap
    returns that record, when no record before it has the same time.
  - `read_time_range` from the first time of a bucket of the timeline to
    the first time of the next one has as many records as the bucket
    counts. Check every bucket of the small files, and twenty of the
    generated one.
  - With a named width, the timeline of each half of a file, cut at the
    first time of a bucket, adds up to the timeline of the whole.
- **Windows and Unix twins.** For each of the five easy logs: a copy with
  `\r\n` in place of every `\n` gives the same JSON for all five
  questions, in every field but `file`.
- **A byte order mark** changes no answer: `bom.log` against a copy
  without its first three bytes.
- **The planted facts through the commands.** `liepa-log gen` writes 2 MB
  to a temporary folder. `gaps --json` has the five gaps of the facts
  file that `gen` wrote, `timeline --json` has its level counts in the
  totals, and `stats --json` has five outliers.
- **A file that grows between two questions,** for each of the five: the
  second answer knows the new records.
- **A file without timestamps,** for each of the five, through the core
  and through the command: the message says why and what to pass.
- **Every answer at its default limits is small.** For each of the five
  commands on the generated log of 4 MB, with `--json`: print the bytes
  of the answer, compact and not pretty-printed. The architecture aims at
  about 8 KB. Report each number. Do not change a limit to meet it: step 5
  measures again on the MCP server and decides.
- **Two systems.** CI runs on Windows and on Linux. Read every test of
  the step for what passes on one only: a path with `\`, a temporary
  folder, a modified time, the line ends of a text written in the test,
  quotes around a time with a space. Fix what you find.

## The limit

Build with `--release`. Close programs that use the disk.

```powershell
cargo build --release --locked
```

Each of these, once without a measurement and then seven times, with the
median taken:

```powershell
Measure-Command { .\target\release\liepa-log.exe at target\bench\gen-1gb.log "2026-03-15 12:00" --json | Out-Null }
```

```powershell
Measure-Command { .\target\release\liepa-log.exe range target\bench\gen-1gb.log --from "2026-03-15 12:00" --to "2026-03-15 12:01" --json | Out-Null }
```

```powershell
Measure-Command { .\target\release\liepa-log.exe gaps target\bench\gen-1gb.log --json | Out-Null }
```

```powershell
Measure-Command { .\target\release\liepa-log.exe stats target\bench\gen-1gb.log --json | Out-Null }
```

```powershell
Measure-Command { .\target\release\liepa-log.exe timeline target\bench\gen-1gb.log --json | Out-Null }
```

The generated log starts at midnight of 14 March 2026. Look at its last
time with `describe` first, and take a time inside the file if 15 March
at noon is not.

- **The limit is 0.82 seconds** at the median, for each of the five.
- **Compare each answer** with `target/bench/gen-1gb.log.facts.json`: the
  five gaps with their lines, five outliers, and the level counts. `at`
  and `range` return records of the minute that was asked.
- **Measure `describe` again** in the same way, on the same day. The
  numbers of step 2 were taken under other conditions.
- **Run the ignored tests** of prompts 3 to 8 too. They measure the
  questions without the start of the process and the printing.
- **One more number, outside the limit:** `stats` with a `--from` that is
  the first time of the file. It does not ride, so it pays for the index
  and for a walk. Write the number down and say what it is.

If a limit is not met: find where the time goes, with a measurement and
not a guess, and report it. Change the code only when the cause is one
thing and the fix is small. Do not change a decision of the README to
meet a number.

If the 1 GB file is missing, write it with the commands at the end of
`docs/scan-benchmark.md`, and say so in the report.

## The documents

**`docs/scan-benchmark.md`** gets a new section at the end, "The
questions of step 3": the date, the conditions, the commands, and a table
with the minimum and the median of each measurement beside the pass of
step 2. Then two or three sentences on what a question costs over the
pass, and on the one that does not ride. The text above the new section
is a record and does not change.

**`docs/architecture.md`:**

- The status line at the top says how many of the ten questions are
  answered.
- "The index": a checkpoint also counts the records before it. The
  paragraph on the measured pass gets the numbers of this step. The text
  says that the first question rides on the pass that builds the index,
  and when it does not.
- The last paragraph of "The index" before "Files that change", and the
  last one of "Lines out of order", speak of step 3 as still to come.
  Rewrite them as what is there.
- "Lines out of order" and "Results": read them line by line against the
  code. Where the code does something the text does not say, or the other
  way round, fix the text when the README of this step decided it, and
  report it when nobody did.
- "Results" says how a time is written as an argument, in two or three
  lines, and that a duration is a number of seconds.
- "Repository layout" and "Dependencies" name what is there.
- "Not decided yet" loses what step 3 settled, and gains what it found.

**`docs/plan.md`:** step 3 changes only where the code differs from its
bullets. Do not mark it as done: I do that. If steps 4 and 5 rest on
something that step 3 built in another way, list it in the report and
leave those steps as they are.

**Root `README.md`:** the section "Development" says which commands work.
It gets one example of `at`, one of `gaps` and one of `timeline` on a
file in `testdata/`, each with its real output, cut to a few lines where
it is long. The sentence that counts the working commands is brought up
to date.

**`testdata/README.md`:** check it against the files once more.

Write in the voice of the documents that are there: short sentences, no
contractions, no "might" or "could", wrapped at 78 characters.

## Rules

- No new feature. A check that finds a bug gets a fix and a test, and the
  report names it.
- No new dependency.
- Nothing under `spikes/` or `testgen/` changes.
- `docs/prompts/` does not change. Where a prompt of this step was wrong,
  say so in the report.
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

```powershell
cargo tree -p liepa-log-core --edges normal --locked
```

The tree shows `memchr`, `serde` and what `serde` needs, and nothing else.

```powershell
rg -n "unsafe|async |tokio|regex|memmap|f32|f64" core/src
```

Every hit of the first five is a comment, or there is none. Every hit of
`f64` is where a result is written or an option is read: list them in the
report. No `f64` is in a collector, in the histogram or in the choice of
a bucket.

```powershell
git status --short
```

Then confirm that two of the new tests can fail, restoring after each:

1. Count a record out of order by the record before it in `gap_stats`
   only, and see "the five questions agree" fail on a file made for it.
2. In the Windows twin test, leave one `\r` in a text by hand, and see it
   fail.

## Report back

- The checklist of "Step 3 is done when", each line with the name of its
  test or its measured number. Say plainly which line is not met.
- The last line, CI on GitHub, is mine: it runs after I push. List what
  you found and fixed for the second system.
- The table of the measurements.
- The bytes of each answer at its default limits.
- Every bug that a check found, with its fix.
- Every place where the code and a document disagreed, and which one
  changed.
- Every place where a prompt of this step was wrong.
- What steps 4 and 5 should know that the plan does not say yet.
