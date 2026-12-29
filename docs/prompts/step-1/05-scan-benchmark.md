# Prompt 5: Scan benchmark

The architecture gives exact answers by reading every line of the asked
interval, with no index of every record on disk. That works only if a pass
over a large file is fast. Measure it: how many seconds a pass over 1 GB
takes on this machine, when the pass finds every line end and parses every
timestamp. The result is a decision, written down. This prompt builds
nothing in `core/` or `app/`.

Read these first:

- `docs/prompts/step-1/README.md`: "Before you start", "Three changes to the
  plan's first outline" and the table "The scan benchmark". Those are the
  choices. This prompt is the procedure.
- `docs/architecture.md`: "Reading a file", all of it. The benchmark tests
  the sentence that starts "This rests on one assumption".

## Before you start

- The file `target/bench/gen-1gb.log` and its `.facts.json` come from
  prompt 4. If they are missing, write them with the command at the end of
  that prompt.
- Look up the current stable versions of `memchr`, `regex` and `serde_json`
  on crates.io.

## The program

`spikes/scan-bench/`, a Cargo project of its own with its own `Cargo.toml`
and `Cargo.lock`. It is not a member of the workspace. It may be rough. It
is not kept as product code, and nothing in `core/` is copied from it
without a review.

One pass reads the file from start to end with plain reads into one buffer
that is reused. No memory mapping. One thread. A line that crosses the end
of the buffer is handled without reading the file twice.

Four variants of the pass:

- **A, read only.** Reads every byte and adds up the count.
- **B, line ends.** A, and finds every `\n` with `memchr`. Reports the
  lines.
- **C, timestamps by hand.** B, and for every line that starts with a
  timestamp, parses `2026-03-14 09:15:02.123` from its fixed places into
  microseconds in a 64-bit integer. A line that starts with a space belongs
  to the record above. Reports the lines, the records, the first and the
  last time, and the largest gap with the line before it.
- **D, timestamps by regular expression.** As C, but a compiled `regex`
  decides for every line whether it starts with a timestamp, before the
  same parsing.

The program takes the file, the variant, the buffer size and the number of
runs. It times each pass with `std::time::Instant`, opens the file again for
each run, and prints one line for each run and a summary: the minimum, the
median and the MB per second.

## The check

Before any number counts: variant C on the 1 GB file must report the
`lines`, the `records`, the `first_time`, the `last_time` and the largest
gap of the facts file, with the same `after_line`. The program reads the
facts file and prints `check: ok` or what differs. A variant that is fast
and wrong is not a result.

## What to measure

Build with `--release`. Close other heavy programs first, and say what was
still running.

1. **Warm the file:** one pass that is not timed.
2. **Variants A, B, C and D** with a 1 MB buffer, five runs each.
3. **Variant C** with 64 KB, 1 MB and 8 MB, five runs each.
4. **The peak memory** of one run of variant C, as Windows reports it.
5. **The same four variants on a 100 MB file** written with
   `liepa-log gen --size 100MB --seed 1`, to see whether the time grows in
   step with the size.

Do not change a Windows setting, and do not turn off virus scanning. Report
whether real-time protection is on, if you can read that without changing
it.

## The cold run

A cold pass needs the file out of the system's cache. On Windows that takes
a restart.

- Do not try to empty the cache with a tool.
- Give me one command that runs a single pass of variant C and prints its
  seconds. I restart the machine, run it before anything else, and give you
  the number.
- If I say that I will not restart now, write "not measured" for the cold
  time and go on.

## The decision

The number that decides is the median of the five warm runs of variant C
with its best buffer size.

- **Under 3.0 seconds:** the index stays in memory, as the architecture
  describes.
- **3.0 seconds or more:** step 2 adds an index file on disk with the time
  of every record. Stop after writing the report. Do not redesign the index
  in this prompt.

## The report

Write `docs/scan-benchmark.md`. Keep it short, and write it as the other
documents in `docs/` are written:

- **A status line** with the date.
- **The question,** in two sentences.
- **The machine:** processor, memory, disk, Windows version, the Rust
  version.
- **The file:** bytes, lines, records, the seed and the hash from prompt 4.
- **The table:** variant, buffer, minimum, median, MB per second, for the
  1 GB file and for the 100 MB file.
- **The check:** that variant C matched the facts.
- **What the numbers say:** the cost of finding line ends, of parsing by
  hand, and of the regular expression, each as the difference between two
  variants.
- **The cold run,** or "not measured".
- **The decision,** in one sentence, with the number behind it.
- **What this does not show:** other timestamp formats, very long lines, a
  slow disk, a file that is being written, a machine with less memory.
- **How to run it again:** the commands.

Then, if the decision is "in memory":

- In `docs/architecture.md`, replace the paragraph that starts "This rests
  on one assumption" with the measured result and a link to the report.
  Replace it. Do not add a second paragraph beside it.
- Set the buffer size that won as a sentence in "Files that change", where
  buffered reads are named.
- In "Not decided yet", take out the entry on an index file, or reword it
  to what the cold run left open.

Change no other document.

## Rules

- Nothing under `core/`, `app/` or `testgen/` changes.
- The spike has its own dependencies. Add none to the workspace.
- No generated log is added to git.
- Do not commit.

## Report back

- The table.
- The decision.
- What surprised you.
- The cold-run command, if I have not run it yet.
