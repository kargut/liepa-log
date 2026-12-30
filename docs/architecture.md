# liepa-log: architecture

Status: decided, no code yet. Last updated 2026-12-30.

The idea and the scope are in
[project-description.md](project-description.md). The order of the work is
in [plan.md](plan.md).

## The decision

liepa-log is one Rust binary with four parts:

- **A core library in Rust.** It reads files, finds timestamps, builds the
  index and answers every question.
- **Three thin interfaces over the core:** a command line, an MCP server and
  an HTTP server.
- **A web UI in TypeScript,** built with Vite and stored inside the binary.
  The HTTP server serves it to Chrome on `127.0.0.1`.

There is no database, no background service and no second process.

## Why this split

- **One answer, three ways to ask.** A question has one function in the
  core. The command line, the MCP tool and the page all call it, so they
  never disagree.
- **The rules are testable without a client.** The core is a plain Rust
  crate. `cargo test` checks timestamps, gaps and counts on small files with
  known answers.
- **One binary to install.** An MCP client starts `liepa-log mcp`. Nothing
  else has to run first.
- **The UI works where the logs are.** On a server, in WSL or in a
  container, one forwarded port shows the pages. A desktop window does not
  travel that way.
- **An assistant can hand over a link.** A tool result names a file and a
  line. The same server shows that line in the browser.

## The parts

### Core (Rust library)

The core holds everything that decides an answer:

- Which timestamp format a file uses, and where in the line it sits.
- What a record is, and which lines belong to it.
- The index of a file.
- The ten questions listed in the project description.
- Limits: how many lines a result holds, and what it reports as left out.

The core does not know that MCP, HTTP or a terminal exist. It has no async
code and no network code. Its results are plain structs that serialize to
JSON.

### Command line

`liepa-log <command> <file>` runs one question and prints the answer as
text, or as JSON with `--json`. It is also the fastest way to test the core
by hand.

### MCP server

`liepa-log mcp` speaks MCP over stdio. Each of the ten questions is one
tool. The server keeps the indexes of the files it has seen, so a second
question about the same file is fast.

### HTTP server and web UI

`liepa-log serve` listens on `127.0.0.1` and serves two things: a JSON API
with the same ten questions, and the web UI. `liepa-log mcp` starts the same
listener, so the links in its answers open. The plan builds this part after
the MCP server: until then, MCP answers carry no links.

The interfaces hold no analysis. If a number changes an answer, it lives in
the core.

## One question, four names

| Question | Core function | Command | MCP tool | HTTP |
|---|---|---|---|---|
| Files in a folder | `list_logs` | `list` | `list_logs` | `GET /api/logs` |
| What is in a file | `describe` | `describe` | `describe_log` | `GET /api/describe` |
| Lines by number | `read_lines` | `lines` | `read_lines` | `GET /api/lines` |
| The line at a time | `find_time` | `at` | `find_time` | `GET /api/at` |
| Records in an interval | `read_time_range` | `range` | `read_time_range` | `GET /api/range` |
| Longest gaps | `find_gaps` | `gaps` | `find_gaps` | `GET /api/gaps` |
| Gap statistics | `gap_stats` | `stats` | `gap_stats` | `GET /api/stats` |
| Counts over time | `timeline` | `timeline` | `timeline` | `GET /api/timeline` |
| Most repeated lines | `similar_lines` | `similar` | `similar_lines` | `GET /api/similar` |
| Pattern counts | `search` | `search` | `search_log` | `GET /api/search` |

The JSON is the same in all three interfaces: the `--json` output, the
structured content of the MCP result and the HTTP response.

## Reading a file

### Lines and records

- **A line** is what ends with `\n` or `\r\n`. Line numbers start at 1.
- **A record** starts at a line that has a timestamp in the detected place.
  Lines without one belong to the record above them.
- **Results cite lines.** A record is named by the number of its first line.
- **Text is UTF-8.** Bytes that are not valid UTF-8 are replaced in the
  output and never stop a scan.
- **Long lines are cut in the output,** with a mark, and counted in full.
  A line over 1 MB is never held whole in memory: the reader keeps its
  first 1 MB and counts the rest.

### Timestamps

- **Detection by sampling.** The core reads a block at the start, the middle
  and the end of the file and tries a table of known formats. The result is
  a format, its place in the line and the share of lines that matched.
- **The table starts with five families:** ISO 8601, `2026-12-29 11:52:02`
  with optional fractions, syslog (`Dec 29 11:52:02`), the web server format
  (`29/Dec/2026:11:52:02 +0200`) and epoch seconds or milliseconds.
- **Parsing is by hand.** Once the format and its place are known, a parser
  written for that format reads the digits. No regular expression runs per
  line. The calendar arithmetic is by hand too.
- **Syslog has no year.** It comes from the file's modified time, and the
  user can name it.
- **Times are compared inside a file,** never with the clock. A time without
  a zone is taken as written. A time with a zone is converted to UTC.
- **Stored as microseconds** in a 64-bit integer.
- **An override exists.** The user can name the family and its place in
  the line when detection is wrong.
- **A file without timestamps is still readable.** `read_lines`,
  `similar_lines` and `search_log` work. The questions about time say why
  they cannot answer.

### The index (proposed, to be tested)

The first question about a file starts one pass over all of it. The pass
keeps:

- **Checkpoints.** For every 4,096th line: the line number, the byte offset
  and the time of the record it belongs to. 100 million lines give about
  24,000 checkpoints, under 1 MB.
- **Totals.** Lines, records, the first and the last time, and how many
  records are out of order.

What the checkpoints are for:

- **A line by number:** seek to the checkpoint before it, then read at most
  4,096 lines.
- **A line by time:** binary search over the checkpoints, then read one
  block.

What the checkpoints are not for: statistics. acacia-log computed gaps from
an index of every 1,000th line, so its percentiles described the samples and
not the records. In liepa-log, gaps, statistics, the timeline and similar
lines come from a pass over every record in the asked interval.

- **Exact values:** counts, the longest gaps, the minimum, the maximum and
  the mean.
- **Percentiles** come from a histogram with a relative error of at most 1%.
  The result states that error.
- **Memory stays flat.** A pass holds one buffer, the histogram and the top
  entries, whatever the size of the file.

This rests on a fast pass, and step 1 of the plan measured it. A pass over
1 GB that finds every line end and parses every timestamp takes 0.41 seconds
on the development laptop with the file in the system's cache, and 0.53
seconds as the first work after an idle pause. The limit was 3 seconds, so
the index stays in memory. The numbers are in
[scan-benchmark.md](scan-benchmark.md).

### Files that change

- **A file is known by its path, size, modified time and first 4 KB.**
- **A file that grew** keeps its index. The pass continues from the old end.
- **A file that shrank or changed at the start** gets a new index.
- **Files are read with plain buffered reads,** not memory mapping. On
  Windows a mapped file blocks the application that writes it from rotating
  or deleting it.
- **The buffer has 1 MB for lines,** the fastest of the three sizes in the
  [scan benchmark](scan-benchmark.md), and 64 KB behind them. The 64 KB
  hold bytes that are read and belong to no line yet: the first three bytes
  of a file, and what is read while the rest of a line over 1 MB is
  skipped. The buffer is allocated once and never grows.

### Lines out of order

Loggers with several threads write some records late. Checkpoints store the
highest time seen so far, so the binary search stays valid. A gap is never
negative: a record that is earlier than the one before it has a gap of zero
and is counted as out of order.

## Results

- **Every result has a limit.** The default keeps one answer under about
  8 KB of text. The caller can raise it up to a fixed maximum.
- **Every result says what is missing:** `total`, `returned` and
  `truncated`.
- **Every result names its source:** the file, the line numbers and the
  format that was used.
- **Errors say what to do next.** "No timestamps found in the sampled
  lines. Pass a format, or use read_lines."

## The MCP server

- **SDK:** `rmcp`, the official Rust SDK.
- **Transport:** stdio. The client starts the process.
- **Protocol:** every revision the SDK knows, from 2024-11-05 to 2026-07-28,
  the current one. The client chooses. A client that sends its revision with
  every request gets 2026-07-28, which removed the session handshake. A
  client that starts with `initialize` gets 2025-11-25 or older. One server
  answers both, with no setting. liepa-log fits both: every tool call names
  its file, and the index kept in memory is only a speed-up. Step 1 tried
  this with a throwaway server: Claude Code used 2026-07-28 and Claude
  Desktop used 2025-11-25. The results are in [mcp-notes.md](mcp-notes.md).
- **All tools are read-only** and are marked so.
- **Two forms of each result:** structured content with a schema, and a
  short text for clients that show only text.
- **Roots, Sampling and Logging are not used.** The 2026-07-28 revision
  deprecates all three.
- **Tool descriptions say when to use the tool** and when grep is enough.
  The blind run in step 5 tests those descriptions.

## Allowed folders

- **`--root <folder>`** names a folder the tool reads under. It can be given
  several times.
- **Without `--root`, the root is the folder the process starts in.** Claude
  Code starts the server in the project folder, so it needs no setting.
- **Claude Desktop needs `--root` in the `args` of its settings.** It starts
  the server in `C:\WINDOWS\system32`, where the default is useless. See
  [mcp-notes.md](mcp-notes.md).
- **A refusal names the roots and says how to set them,** so the user of a
  client like Claude Desktop learns what to add.
- **Every path is resolved first,** links included, and then compared with
  the roots. A path outside them is refused, in all three interfaces.
- **The roots cannot be changed** by a tool call or a page request.

## The HTTP server (proposed, to be tested)

- **It listens on `127.0.0.1` only.** The port is free to choose. The
  default is a free port picked at start.
- **The API is read-only:** `GET` requests and nothing else.
- **A cookie guards every request.** The process makes a random secret at
  start. A browser without the cookie gets no data.
- **The browser gets the cookie from the tool.** `liepa-log serve` opens the
  default browser with a one-time code in the address. The server swaps the
  code for the cookie and redirects to the clean address.
- **Links in MCP answers carry no secret.** They look like
  `http://127.0.0.1:<port>/view?file=...&line=48213` and work in a browser
  that has the cookie. A tool `open_viewer` opens the browser the same way
  `serve` does, so the secret never appears in a conversation.
- **The `Host` header is checked,** so a web page on another site cannot
  reach the server through a DNS trick.

## The web UI

- **Stack:** TypeScript and Vite. No UI framework at the start: three
  screens do not need one.
- **Three screens:** the file list, the log view and the reports.
- **The log view never holds the file.** It asks the server for the lines in
  view, by line number.
- **The scrollbar is mapped to line numbers,** not to pixels. Browsers cap
  the height of an element, and at 18 pixels a line that cap is reached
  near one to two million lines.
- **A timeline strip sits above the lines.** It is drawn on a canvas from
  `/api/timeline`. A click jumps to that time.
- **The reports screen** shows gaps, statistics and similar lines. Every row
  links to its line in the log view.
- **The built pages are stored in the binary.** `cargo build` embeds
  `web/dist`. When that folder is missing, a one-line placeholder page is
  embedded, so `cargo test` needs no Node.js.
- **In development** the Vite server serves the pages and passes `/api` to
  the Rust server.

## Concurrency

- **The core is synchronous.** The MCP and HTTP servers run each core call
  on a blocking thread.
- **One pass per file.** Two requests for the same file wait for the same
  pass.
- **A pass can be cancelled.** It checks a flag between buffers. A client
  that goes away stops its pass.

## Repository layout (proposed)

```
Cargo.toml   Workspace
core/        Rust library: files, timestamps, index, the ten questions
app/         Rust binary liepa-log: command line, MCP server, HTTP server
testgen/     Rust library: the generator of logs with planted facts
web/         TypeScript frontend, built by Vite, embedded in the binary
testdata/    Small invented logs with known answers
eval/        Questions with known answers for the blind run
spikes/      Throwaway programs, outside the workspace
docs/        Project description, this file, the plan, the prompts
```

`app` depends on `core` and on `testgen`. `core` uses `testgen` in its
tests only. `testgen` depends on neither.

## Dependencies

Versions are the newest stable ones on crates.io on 2026-12-29. They are
pinned in `Cargo.lock` when the project is scaffolded.

| Crate | Version | Used for | Part |
|---|---|---|---|
| `memchr` | 2.8 | Finding line ends fast | core |
| `regex` | 1.13 | User patterns. Matching time is linear in the text, so a pattern cannot hang a scan | core |
| `serde`, `serde_json` | 1.0 | Results as JSON | core, app, testgen |
| `clap` | 4.6 | Command line | app |
| `rmcp` | 3.17 | MCP server | app |
| `tokio` | 1.55 | Async runtime for the two servers | app |
| `axum` | 0.8 | HTTP server | app |
| `rust-embed` | 8.14 | The web UI inside the binary | app |

The core has no crate for dates. It reads five formats and compares times
inside one file, and thirty lines of calendar arithmetic do that.

Rust is 1.100, the version installed on the development machine. Node.js is
needed only to build the web UI.

## Testing

- **Core:** unit tests on the small logs in `testdata/`. Each file has its
  answers written next to it.
- **A generator** writes a log of any size with planted facts: gaps at known
  lines, lines repeated a known number of times. The same seed gives the
  same file. Large files are generated, never committed.
- **Command line:** the `--json` output of each command is compared with a
  stored file.
- **MCP:** a test starts `liepa-log mcp`, calls every tool and checks the
  structured content against the same stored files.
- **Web UI:** unit tests for the scroll arithmetic. Browser tests come with
  the UI steps.
- **No real logs in the repository.** All sample data is invented.

## Alternatives considered

- **Keep acacia-log and add an MCP server in Node.js.** Less work. Rejected:
  the analysis is tied to the VS Code API in 26 of 34 files, the statistics
  are sampled, and an MCP client would need Node.js and the extension's
  build.
- **Tauri desktop application.** The same frontend in a native window.
  Rejected for now: packaging and signing work, and no way to reach logs on
  a remote machine. The frontend can be wrapped later without a rewrite.
- **A native Rust GUI such as egui.** Fast. Rejected: nothing in it can be
  reused in a browser or inside an MCP client.
- **A terminal UI.** Fits people on servers. Rejected for now: a second UI
  to maintain, and weak at charts.
- **Rust compiled to WebAssembly in the page,** as in liepa-drone. Rejected:
  the MCP server and the page would each hold their own copy of the index.
- **A search database such as SQLite, DuckDB or Tantivy.** Fast repeated
  queries. Rejected for now: it adds an import step and a second copy of
  logs that hold secrets. It comes back if a pass is too slow.
- **ripgrep as a helper process,** as acacia-log does. Rejected: a second
  program to install. The `regex` crate is the same engine.

## Not decided yet

- **An index file on disk for a cold pass.** A warm pass does not need one.
  The first pass after a restart reads from the disk and is not measured
  yet. If it is far above 3 seconds, the index file comes back for that
  case.
- **MCP over HTTP.** The HTTP server can serve MCP at `/mcp` for clients
  that connect to a running server. It waits until a client needs it.
- **MCP Apps.** This official MCP extension lets a tool show an HTML view
  inside the client. The timeline and the gap report fit it. It waits until
  the web UI exists and client support is checked.
- **Rotated and compressed files.** Reading `app.log.1` and `app.log.2.gz`
  as one log.
- **Following a growing file** in the log view.
- **Fields of JSON logs.**
- **Distribution.** A Rust binary reaches MCP users through release
  downloads, `cargo install` or a small npm package that fetches the binary.
  This is decided before the first release.
