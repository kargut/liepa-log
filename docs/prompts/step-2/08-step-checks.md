# Prompt 8: Whole-step checks and docs

Seven prompts built step 2 in pieces, and each tested its own piece. Nobody
has yet asked whether the step as a whole does what the plan says. Check
every line of "Step 2 is done when" against a test or a measurement, measure
the two limits on the 1 GB file, and bring the documents in line with what
was built. This prompt adds tests and changes documents. It changes code
only to fix what a check finds.

Read these first:

- `docs/prompts/step-2/README.md`, all of it. The checklist at its end is
  the subject of this prompt.
- `docs/plan.md`: step 2, and the first lines of steps 3 to 5.
- `docs/architecture.md`: "Reading a file", "Results", "Repository layout",
  "Dependencies" and "Not decided yet".
- `docs/scan-benchmark.md`, all of it.
- `testdata/README.md` and the root `README.md`.

Then read the code of the step: `core/src/`, `core/tests/`, the two command
modules in `app/src/`, and `app/tests/`.

## The checklist

For each line of "Step 2 is done when", name the test that proves it. Where
no test does, write it. Where a test claims it and proves less, make it
prove it. Keep the list for the report.

Checks that the earlier prompts did not have:

- **Every log has its facts.** One test fails when a log in `testdata/`
  has no facts file, or a facts file has no log. The tests that walk the
  folder then read every one of them.
- **Windows and Unix twins.** For each of the five logs of step 1: a copy
  with `\r\n` in place of every `\n` has the same lines, records and times,
  and the same text for every line.
- **One file, three ways.** For a generated log of 4 MB: reading every line
  in answers of 1,000 lines, in answers of 7 lines, and from the end in
  answers of 50 gives the same texts as a naive split of the bytes.
- **The generator's facts through the command.** `liepa-log gen` writes 2 MB
  to a temporary folder, `liepa-log describe --json` reads it, and the
  lines, the records, the first and the last time and the longest line
  equal the facts file that `gen` wrote.
- **Two systems.** CI runs on Windows and on Linux. Read every test of the
  step for what passes on one only: a path with `\`, a temporary folder, a
  modified time, a file that is still open when it is replaced, the line
  ends of a text written in the test. Fix what you find.

## The two limits

Build with `--release`. Close programs that use the disk.

`describe` on 1 GB:

```powershell
cargo build --release --locked
```

```powershell
Measure-Command { .\target\release\liepa-log.exe describe target\bench\gen-1gb.log --json | Out-Null }
```

- Run it once and drop that run. Then run it seven times and take the
  median.
- Compare the JSON with `target/bench/gen-1gb.log.facts.json`: the bytes,
  the lines, the records, the first and the last time, the longest line.
  Out of order is 0.
- Run the ignored test of prompt 5 too. It measures the pass without the
  start of the process and the printing.
- **The limit is 0.82 seconds** at the median, for the command.

`lines` near the end of 1 GB:

- Run the ignored test of prompt 6. It measures `read_lines` once the index
  exists. **The limit is 100 ms.**
- Measure the command too, with `--last 50`, in the same way as `describe`.
  One command is one process, and the index lives in the process. So the
  command pays for a pass each time, and its time is near that of
  `describe`. The limit of 100 ms is for the server of step 5, which keeps
  the index. Write both numbers down and say which is which.

If a limit is not met: find where the time goes, with a measurement and not
a guess, and report it. Change the code only when the cause is one thing
and the fix is small. Do not change a decision of the README to meet a
number.

If the 1 GB file is missing, write it with the commands at the end of
`docs/scan-benchmark.md`, and say so in the report.

## The documents

**`docs/scan-benchmark.md`** gets a new section at the end, "The pass of
step 2": the date, the two commands, a table with the minimum and the
median of each measurement beside variant C of step 1, and two or three
sentences on the difference. The status line at the top stays. The text
above the new section is a record and does not change.

**`docs/architecture.md`:**

- "The index (proposed, to be tested)" becomes "The index". Search the
  repository for links to the old heading and fix them.
- The paragraph on the measured pass gets the numbers of the real pass.
- Read "Reading a file" and "Results" line by line against the code. Where
  the code does something the text does not say, or the other way round,
  fix the text when the README of this step decided it, and report it when
  nobody did.
- "Repository layout" and "Dependencies" name what is there.
- "Not decided yet" loses what step 2 settled.

**`docs/plan.md`:** step 2 changes only where the code differs from its
bullets. Do not mark it as done: I do that. If steps 3 to 5 rest on
something that step 2 built in another way, list it in the report and leave
those steps as they are.

**Root `README.md`:** the section "Development" says which commands work,
with one example of `describe` and one of `lines` on a file in `testdata/`
and the real output of each. The sentence that says none of the commands is
built yet goes.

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
rg -n "unsafe|async |tokio|regex|memmap" core/src
```

Every hit is a comment, or there is none.

```powershell
git status --short
```

Then confirm that two of the new tests can fail, restoring after each:

1. Add an empty file `testdata/extra.log`, and see the facts test fail.
2. In the Windows twin test, leave one `\r` in a text by hand, and see it
   fail.

## Report back

- The checklist of "Step 2 is done when", each line with the name of its
  test or its measured number. Say plainly which line is not met.
- The last line, CI on GitHub, is mine: it runs after I push. List what you
  found and fixed for the second system.
- The table of the measurements.
- Every bug that a check found, with its fix.
- Every place where the code and a document disagreed, and which one
  changed.
- What steps 3 to 5 should know that the plan does not say yet.
