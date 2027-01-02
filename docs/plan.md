# Plan

Steps 1 to 5 take liepa-log from an empty repository to a command line tool
and an MCP server that answer the ten questions of the
[project description](project-description.md). The web UI comes after them,
on purpose: step 5 ends with a blind run that shows whether an AI assistant
uses the tools at all. That answer is needed before the UI is worth
building.

Design decisions are recorded in [architecture.md](architecture.md).

## Step 1: Set up the project and test the two riskiest assumptions

- **Workspace:** a Cargo workspace with three crates, `core` (library),
  `app` (binary `liepa-log`) and `testgen` (the generator below), on Rust
  1.100. `rustfmt` and `clippy` with warnings as errors.
- **CI:** GitHub Actions on Windows and Linux runs the format check, clippy
  and the tests.
- **Skeleton:** `liepa-log --version` and `liepa-log --help` work. The
  commands of the later steps are listed and answer "not implemented yet".
- **Sample logs:** five small invented files in `testdata/`, one for each
  timestamp family in the architecture. Each has a text file next to it
  with its known answers: lines, records, first and last time.
- **Generator:** `liepa-log gen --size 1GB --seed 1 <file>` writes a log
  with planted facts, prints them and writes them beside the file: the
  lines of the long gaps, and how often each repeated line occurs. The same
  seed gives the same file. The command is hidden from the help. The
  generator is a crate of its own, because the core's tests use it.
- **Assumption 1, the pass is fast enough:** a throwaway program in
  `spikes/` reads the 1 GB file with buffered reads, finds every line end
  and parses the timestamp of every line. Measure the seconds on Windows:
  five warm runs, and one cold run after a restart. Write the numbers to
  `docs/scan-benchmark.md`.
- **The rule for the result:** the warm median decides. Under 3 seconds, the
  index stays in memory as the architecture describes. At 3 seconds or
  more, step 2 adds an index file on disk with the time of every record,
  and the architecture is updated first.
- **Assumption 2, the SDK talks to real clients:** a throwaway MCP server
  in `spikes/` with one tool, `version`, built on `rmcp` over stdio. Connect
  it from Claude Code and from one other client. Note which protocol
  revision each one negotiates, in `docs/mcp-notes.md`.
- **Prompts:** [docs/prompts/step-1](prompts/step-1/README.md).

**Done when:** CI passes on both systems, the benchmark is written down and
the index decision is made, and the `version` tool answers in two MCP
clients.

## Step 2: Read a file: timestamps, records and the index

- **Detection:** sample a block at the start, the middle and the end of the
  file. Try the five format families. Return the format, its place in the
  line and the share of lines that matched.
- **Parsers:** one hand-written parser for each family. No regular
  expression runs per line.
- **Syslog has no year.** The last record gets the newest year in which it
  is not after the file's modified time. Where the months run from December
  into January, the records before that point get the year before. `--year`
  names the year when the modified time is wrong.
- **Zones:** a time with a zone is converted to UTC. A time without one is
  taken as written.
- **Override:** `--time-format` names the family and its place in the
  line, such as `datetime@8`, when detection is wrong.
- **Records:** a line with a timestamp in the detected place starts a
  record. The lines under it belong to it.
- **The pass:** buffered reads, never memory mapping. It keeps a checkpoint
  for every 4,096th line, the totals and the count of records out of order.
  A line over 1 MB is counted in full and never held whole.
- **File identity:** path, size, modified time and the first 4 KB. A file
  that grew continues from the old end. A file that shrank is indexed again.
- **Reading lines:** `read_lines` seeks to the checkpoint before the first
  line asked for. It reads by line number, or the last lines of the file.
  Invalid UTF-8 is replaced. A line longer than 2,000 characters is cut in
  the output, with a mark.
- **Limits:** the result of `read_lines` carries `total`, `returned` and
  `truncated`. `describe` is one object and leaves nothing out.
- **Commands:** `liepa-log describe <file>` and
  `liepa-log lines <file>` with `--start N --count N` or `--last N`, both
  with `--json`.
- **Prompts:** [docs/prompts/step-2](prompts/step-2/README.md).

**Done when:** tests pass for each of the five sample files, for a file with
stack traces, a file with Windows line ends, a file with no timestamps and a
file that grows between two calls. `describe` on the 1 GB file reports the
planted totals within twice the time measured in step 1, and `lines` near
the end of that file answers in under 100 ms once the index exists.

## Step 3: Answer the questions about time

- **Time arguments:** a full timestamp in the file's own format, or a date
  and a time as in ISO 8601, where the seconds can be left out. A date
  alone is midnight. A time of day alone is accepted when the file covers
  one day. A time without a zone is read in the zone of the file.
- **The clock:** the latest time of the records so far. Gaps, intervals and
  buckets are measured from it, so a record that is written late makes no
  gap that was not there.
- **`find_time`:** binary search over the checkpoints, then one block. It
  returns the first record at or after the time and a few lines around it.
- **`read_time_range`:** the records between two times, with an optional
  text that their first line must hold, up to the limit. It reports how
  many records the interval holds in total. A checkpoint counts the records
  before it, so this needs no pass.
- **`find_gaps`:** the N longest gaps, from a pass over every record. Each
  gap has the line and the text of the record before it, both times and the
  duration. A minimum duration can be given.
- **`gap_stats`:** count, minimum, maximum and mean, exact. Median, p90, p95
  and p99 from a histogram, with the error stated. Outliers by Tukey's
  upper fence, the longest first.
- **`timeline`:** counts per bucket: all records, errors, warnings, info and
  debug. The bucket is one of seventeen widths from a second to ten years,
  chosen so that the result has at most 60 buckets. The caller can set it,
  for up to 1,000 buckets.
- **Levels:** a small detector finds the level word near the timestamp:
  FATAL, ERROR, WARN, INFO, DEBUG, TRACE, in any letter case, and the
  spellings CRITICAL, ERR and WARNING.
- **Interval for everything:** `find_gaps`, `gap_stats` and `timeline` take
  an optional from and to.
- **Out of order:** a record that is earlier than the latest time before it
  has a gap of zero and is counted.
- **One pass:** the first question about a file rides on the pass that
  builds the index.
- **Commands:** `at`, `range`, `gaps`, `stats` and `timeline`, with
  `--json`.
- **Prompts:** [docs/prompts/step-3](prompts/step-3/README.md).

**Done when:** on a generated file, `gaps` returns exactly the planted gaps
with their lines. `stats` matches a second calculation that holds all
durations in memory, on a small file: exact values equal, percentiles within
the stated error. The `timeline` counts add up to the record count. Each
command answers on the 1 GB file within twice the time measured in step 1.

## Step 4: Answer the questions about content

- **`similar_lines`:** the first line of each record, without its timestamp,
  with the changing parts replaced by placeholders: numbers, hexadecimal
  ids, UUIDs and IP addresses. Count the records per pattern. Return the top
  N with the count, the first and the last line and time, and one example.
- **A cap on patterns:** at most 100,000 distinct patterns are kept. After
  that, new patterns are counted together as "other", and the result says
  so.
- **`search_log`:** one or more named patterns, given in the call or in a
  JSON file. For each: the count, and the first matches with their line
  numbers, up to the limit. Options: ignore case, and an interval.
- **Pattern safety:** the `regex` crate matches in time linear in the text.
  A size limit on the compiled pattern refuses the rest.
- **`list_logs`:** the files in a folder under the roots, with size and
  modified time. A name filter such as `*.log` is optional. No file is
  opened.
- **Roots:** `--root` is added here, for all commands. Every path is
  resolved, links included, and compared with the roots.
- **Commands:** `similar`, `search` and `list`, with `--json`.
- **Stored answers:** the `--json` output of all ten commands on the sample
  files is stored in `testdata/` and compared in the tests.

**Done when:** on a generated file, `similar` returns the planted repeated
lines with their exact counts, and `search` counts match the planted
numbers. A path outside the roots is refused, and so is a link that points
outside them. A file with 200,000 different lines answers with the cap
reported. The ten commands match their stored answers.

## Step 5: The MCP server and the blind run

- **Server:** `liepa-log mcp` over stdio, on `rmcp`, with the protocol
  revisions found in step 1.
- **Ten tools,** one for each question, with the names of the
  [architecture](architecture.md#one-question-four-names). Each has an input
  schema, an output schema, structured content and a short text.
- **Read-only:** every tool is marked as read-only.
- **Shared index:** the server keeps the index of each file it has seen. Two
  calls for the same file wait for the same pass.
- **Descriptions:** each tool says in two sentences when to use it and when
  grep is enough.
- **Errors are tool results** that say what to do next: the file is outside
  the roots, no timestamps were found, the pattern is too large.
- **Answer size:** with default limits, no tool answer is over 8 KB of text.
  A test checks it on the 1 GB file.
- **Test:** a test starts the server, calls every tool and compares the
  structured content with the stored answers of step 4.
- **`docs/connect.md`:** how to add the server to Claude Code, Claude
  Desktop, Cursor and VS Code.
- **Questions:** `eval/questions.md` holds 30 questions with known answers
  on three generated logs. Ten are about time, ten about content, and ten
  are ones that grep answers well.
- **The blind run, two arms:** the same assistant answers the 30 questions
  twice. In one arm it has only the liepa-log tools. In the other it has
  only its own file tools: grep and a file reader. It sees no source code
  and no answer.
- **Scoring:** correct answers, tokens used and tool calls, for each arm
  and each group of ten. Write the result and what the test does not show
  to `docs/eval-results.md`.
- **One round of fixes:** change the descriptions or the limits that the run
  showed to be wrong, and run the failed questions again.

**Done when:** all ten tools answer in two MCP clients, the server test
passes, and `docs/eval-results.md` holds both arms. If the liepa-log arm is
not better on the time and content questions, the steps after this one wait
until the reason is found and written down.

## After step 5

Outline only. These steps are detailed when step 5 is done.

- **Step 6: First release.** Decide the distribution, publish the binary,
  list the server in the MCP registries and start counting downloads.
- **Step 7: The HTTP server and the log view.** `liepa-log serve`, the
  cookie, the file list, the log view with the scrollbar mapped to line
  numbers, and the timeline strip.
- **Step 8: Reports and links.** The reports screen, links from MCP answers
  to the log view, and the `open_viewer` tool.
