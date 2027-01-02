# Scan benchmark

Status: measured on 2026-12-29. The cold run is not measured.

## The question

The [architecture](architecture.md) answers questions about gaps and counts
by reading every line of the asked interval, with no index of every record
on disk. How many seconds does a pass over 1 GB take on the development
laptop, when it finds every line end and parses every timestamp?

## The machine

- **Processor:** AMD Ryzen 9 5900HS, 8 cores, 16 threads. The pass uses one
  thread.
- **Memory:** 32 GB, about 15 GB free during the runs.
- **Disk:** Intel SSDPEKNU010TZ, an NVMe SSD of 1 TB, NTFS.
- **System:** Windows 11 Home 26H2, build 26300.10251.
- **Rust:** 1.100.1, `x86_64-pc-windows-msvc`, Cargo's default release
  profile.
- **Power:** on battery, with the power scheme "Performance".
- **Virus scanning:** the real-time protection of Microsoft Defender was on.
- **Still running:** Chrome, Cursor, the Claude desktop app, GitHub Desktop,
  Steam's web helper and Task Manager. Nothing was closed. Together they
  used about 5% of the processor before the runs.

## The file

`target/bench/gen-1gb.log`, from `liepa-log gen --size 1GB --seed 1`:

- **Bytes:** 1,073,741,832
- **Lines:** 12,408,222
- **Records:** 12,356,312
- **Longest line:** 108 bytes
- **SHA-256:**
  `081EF1404E051D4F7EF5113B0F93286F48F9B228E630CC2EC6762BF7EE289CA2`

A second run of the generator on the day of the measurement wrote a file
with the same hash.

The 100 MB file is `target/bench/gen-100mb.log`, from the same command with
`--size 100MB`: 104,857,618 bytes, 1,211,740 lines and 1,206,683 records.

## The program

[`spikes/scan-bench/`](../spikes/scan-bench/) reads the file with plain
reads into one buffer, on one thread. It has four variants:

- **A, read only.** Reads every byte and counts them.
- **B, line ends.** A, and finds every `\n` with `memchr`.
- **C, timestamps by hand.** B, and parses `2026-03-14 09:15:02.123` from
  its fixed places into microseconds, for every line that starts a record.
  It keeps the first and the last time and the largest gap. This is the pass
  of the architecture.
- **D, timestamps by regular expression.** As C, but a compiled `regex`
  decides for every line whether it starts with a timestamp.

## The table

All times are in seconds, with the file in the system's cache. Each row is
five runs. 1 MB is 1,048,576 bytes, and the MB per second is taken at the
median.

The 1 GB file:

| Variant | Buffer | Minimum | Median | MB per second |
|---|---|---|---|---|
| A, read only | 1 MB | 0.147 | 0.152 | 6,735 |
| B, line ends | 1 MB | 0.250 | 0.251 | 4,077 |
| C, by hand | 1 MB | 0.404 | 0.411 | 2,490 |
| D, regular expression | 1 MB | 0.886 | 0.894 | 1,146 |
| C, by hand | 64 KB | 0.464 | 0.467 | 2,195 |
| C, by hand | 1 MB | 0.403 | 0.406 | 2,522 |
| C, by hand | 8 MB | 0.428 | 0.431 | 2,374 |

Variant C with 1 MB was measured twice: once with the other variants and
once with the other buffer sizes.

The 100 MB file:

| Variant | Buffer | Minimum | Median | MB per second |
|---|---|---|---|---|
| A, read only | 1 MB | 0.014 | 0.015 | 6,799 |
| B, line ends | 1 MB | 0.025 | 0.025 | 4,032 |
| C, by hand | 1 MB | 0.039 | 0.040 | 2,513 |
| D, regular expression | 1 MB | 0.086 | 0.086 | 1,157 |

**The first seconds after a pause are slower.** When the laptop has been
idle, every pass in the first two seconds of work takes longer: variant A
0.26 seconds and variant C 0.53 seconds for 1 GB. After that the times drop
to the ones in the table and stay there. So each row was measured right
after 14 passes of variant A that were not timed, and not after one pass, as
first planned. A single pass of variant C after 25 seconds of idle time took
0.53 seconds. That is the time of a first question.

**Peak memory.** One run of variant C on the 1 GB file had a peak working
set of 5.5 MB with the 1 MB buffer, 4.5 MB with 64 KB and 12.5 MB with 8 MB.
The numbers are the `PeakWorkingSet64` of the process, read from PowerShell
while it ran.

## The check

Variant C reported the same numbers as `gen-1gb.log.facts.json`: the bytes,
the lines, the records, the longest line, the first time
`2026-03-14 00:00:00.000`, the last time `2026-03-16 22:27:01.692`, and the
largest gap of 120 seconds after line 6,204,399, with the next record at
line 6,204,400. The program printed `check: ok` in every run, for every
variant, on both files.

Two more checks, so that the check itself is trusted:

- **It can fail.** With one line more, another last time and another line
  for the gap in a facts file, the program printed `check: FAILED` and the
  three differences.
- **Lines that cross the end of the buffer are read right.** With a buffer
  of 100 bytes, which is shorter than the longest line, the pass over 1 GB
  still matched the facts.

## What the numbers say

For 1 GB and 12.4 million lines, at the median:

- **Reading:** 0.15 seconds. This is the copy from the system's cache into
  the buffer.
- **Finding line ends:** 0.10 seconds more (B minus A).
- **Parsing by hand:** 0.16 seconds more (C minus B). That is 13
  nanoseconds a line.
- **The regular expression:** 0.48 seconds more (D minus C). That is 39
  nanoseconds a line, three times the cost of the parsing it stands before.
  The rule "no regular expression runs per line" halves the time of a pass.
- **The time grows in step with the size.** The 1 GB file is 10.24 times
  the 100 MB file, and every variant took 10.1 to 10.3 times as long.
- **The buffer size matters little.** 1 MB is the fastest. 8 MB is 6%
  slower and 64 KB is 15% slower. A second set of runs gave the same order,
  with 8 MB 1% slower and 64 KB 13% slower.

## The cold run

Not measured. It needs a restart of the machine, and then this command
before anything else:

```powershell
C:\work\liepa-log\spikes\scan-bench\target\release\scan-bench.exe C:\work\liepa-log\target\bench\gen-1gb.log C 1MB 1
```

The line `run 1:` holds the seconds.

## The decision

The index stays in memory: the median of five warm runs of variant C with a
1 MB buffer is 0.41 seconds, and the limit was 3.0 seconds.

## What this does not show

- **Other timestamp formats.** The parser reads one format with fixed
  places. Syslog and the web server format have month names, and a time
  with a zone needs a conversion.
- **Detection.** The benchmark knows the format. The core finds it first.
- **Very long lines.** The longest line here is 108 bytes. A file with
  fewer and longer lines has fewer timestamps for each GB, and a line longer
  than the buffer makes the buffer grow.
- **A slow disk.** Every number here is from the system's cache. A cold
  pass is as fast as the disk, and a network drive or a hard disk is far
  slower than this SSD.
- **A file that is being written.**
- **A machine with less memory.** A file that does not fit in the cache is
  read from the disk on every pass.
- **The other work of a pass.** Gap statistics need a histogram, and
  similar lines need a count for each pattern. Neither is in variant C.
- **Mains power.** The laptop ran on battery.

## How to run it again

From the root of the repository, in PowerShell. Write the two files:

```powershell
cargo run --release --quiet -- gen --size 1GB --seed 1 --force target/bench/gen-1gb.log
```

```powershell
cargo run --release --quiet -- gen --size 100MB --seed 1 --force target/bench/gen-100mb.log
```

Build the benchmark:

```powershell
cargo build --release --locked --manifest-path spikes/scan-bench/Cargo.toml
```

Run the four variants, and then the three buffer sizes. The first command
in each loop is the passes that are not timed:

```powershell
$bench = "spikes\scan-bench\target\release\scan-bench.exe"
$file = "target\bench\gen-1gb.log"
foreach ($v in "A", "B", "C", "D") { & $bench $file A 1MB 14 | Out-Null; & $bench $file $v 1MB 5 }
foreach ($b in "64KB", "1MB", "8MB") { & $bench $file A 1MB 14 | Out-Null; & $bench $file C $b 5 }
```

The arguments are the file, the variant, the buffer size and the number of
runs. The program compares what it saw with `<file>.facts.json` and prints
`check: ok` or what differs.

## The pass of step 2

Measured on 2027-01-02, on the same machine and the same 1 GB file, with
Rust 1.100.1 and Cargo's release profile. The laptop was on mains power this
time, with the power scheme "Performance". Chrome, Cursor, the Claude desktop
app, Steam's web helper and Task Manager were running, and the real-time
protection of Microsoft Defender was on.

The two commands. Each was run once without a measurement and then seven
times:

```powershell
Measure-Command { .\target\release\liepa-log.exe describe target\bench\gen-1gb.log --json | Out-Null }
```

```powershell
Measure-Command { .\target\release\liepa-log.exe lines target\bench\gen-1gb.log --last 50 | Out-Null }
```

The three tests that are ignored in a normal run. Each reads plain bytes for
two seconds first:

```powershell
cargo test --release --locked -p liepa-log-core --test lines -- --ignored --nocapture speed_on_the_1_gb_file
```

```powershell
cargo test --release --locked -p liepa-log-core --test index -- --ignored --nocapture speed_of_the_index_on_the_1_gb_file
```

```powershell
cargo test --release --locked -p liepa-log-core --test read_lines -- --ignored --nocapture speed_of_read_lines_on_the_1_gb_file
```

All times are in seconds, with the file in the system's cache:

| Measurement | Runs | Minimum | Median |
|---|---|---|---|
| Variant B of step 1, line ends, on 2026-12-29 | 5 | 0.250 | 0.251 |
| Variant C of step 1, by hand, on 2026-12-29 | 5 | 0.404 | 0.411 |
| Variant B, run again on 2027-01-02 | 5 | 0.244 | 0.252 |
| Variant C, run again on 2027-01-02 | 5 | 0.420 | 0.421 |
| The line reader of the core alone | 5 | 0.262 | 0.265 |
| The pass that builds the index | 5 | 0.524 | 0.529 |
| `describe --json`, the command | 7 | 0.531 | 0.535 |
| `lines --last 50`, the command | 7 | 0.533 | 0.534 |

`read_lines` once the index exists, a hundred answers at each place, in
milliseconds:

| Lines asked for | Median | Slowest |
|---|---|---|
| The last 50 lines | 0.35 | 0.53 |
| 50 lines from the middle | 0.50 | 0.76 |
| 50 lines before a checkpoint | 0.51 | 0.61 |
| Line 1 | 0.47 | 0.78 |

- **`describe` is inside its limit:** 0.535 seconds at the median, and the
  limit is 0.82 seconds, twice the 0.41 seconds of variant C. Its JSON has
  the bytes, the lines, the records, the first and the last time and the
  longest line of `gen-1gb.log.facts.json`, and 0 records out of order.
- **`read_lines` is inside its limit:** the slowest answer for the last 50
  lines took 0.53 ms, and the limit is 100 ms. That limit is for a process
  that keeps the index, as the server of step 5 does.
- **`lines` as a command pays for a pass each time:** 0.534 seconds. One
  command is one process, and the index lives in the process.
- **The pass of step 2 is 0.11 seconds slower than variant C** run on the
  same day: 0.529 against 0.421 seconds, which is 26% more. The line reader
  alone costs what variant B costs, 0.265 against 0.252 seconds. So the
  difference is in what the pass does for each line after it is found:
  21 nanoseconds in the core and 14 in the spike. The parser of the core
  reads every form of its family and checks the date. The pass also keeps
  the checkpoints and more totals, and it stops at the size the file had
  when it was opened.
- **The start of the process and the printing cost 6 ms:** `describe` as a
  command against the pass alone.
- **3,030 checkpoints** stand for the 12,408,222 lines.
