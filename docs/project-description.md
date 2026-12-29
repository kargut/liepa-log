# liepa-log: project description

Status: idea stage, no code yet. Last updated 2026-12-29.

## The idea

An AI assistant can grep a log file. It cannot read a 2 GB file, and grep
does not answer questions about time: what happened between 11:52 and 11:53,
where the log went silent for 40 seconds, which line repeats 90,000 times.

liepa-log is a log analysis tool in Rust for large local log files. It
answers those questions with line numbers, in a few hundred tokens, without
loading the file into the conversation.

One binary has three interfaces:

- **A command line,** for a person in a terminal and for scripts.
- **An MCP server,** for an AI assistant. MCP is the Model Context Protocol.
- **A local web UI,** for a person who wants to see the lines, the timeline
  and the gaps.

## Who it is for

A developer who debugs with an AI assistant and has log files on disk: on a
laptop, on a server, in WSL or in a container. No logging platform is
needed, and no log leaves the machine.

## Decisions made

- **Language:** Rust. One binary, no runtime to install.
- **Written from scratch.** It is not a port of acacia-log. The ideas that
  worked there are kept: timestamp detection, a line index, gap finding,
  similar-line counts and the timeline.
- **Local files only.** The tool reads files where they are. It does not
  collect, ship or store logs.
- **Read-only.** The first version writes nothing next to the logs and
  changes no file.
- **Every answer cites lines.** A result names the file and the line numbers
  it comes from, so a person or an assistant can check it.
- **Answers are exact, or they say that they are not.** A count is a count. A
  percentile from a histogram carries its error.
- **Answers are small.** Every result has a limit and reports how much was
  left out.
- **Allowed folders.** The tool reads only under the folders named at
  startup, because logs hold secrets.
- **The web UI is served by the tool itself,** on `127.0.0.1`, and opens in
  Chrome. See [architecture.md](architecture.md).

## What it answers

Ten questions, each one a command, an MCP tool and a page request.

| Question | Tool |
|---|---|
| Which log files are in this folder? | `list_logs` |
| What is in this file: size, lines, timestamp format, first and last time? | `describe_log` |
| What are lines 48,200 to 48,260? | `read_lines` |
| What was logged at 11:52:02? | `find_time` |
| What happened between 11:52 and 11:53? | `read_time_range` |
| Where did the log go silent the longest? | `find_gaps` |
| How long do records usually take: median, p95, p99? | `gap_stats` |
| How many records, errors and warnings per minute? | `timeline` |
| Which lines repeat the most? | `similar_lines` |
| How often does this pattern occur, and where? | `search_log` |

A record is one log entry: a line that starts with a timestamp, plus the
lines under it that have none, such as a stack trace. A gap is the time
between one record and the next.

## Out of scope

- Collecting logs, alerting and dashboards.
- Logging platforms: Loki, Elasticsearch, Splunk, CloudWatch, Datadog. Their
  vendors ship MCP servers of their own.
- A desktop application with an installer.
- Converting or rewriting log files.

## Market notes (checked 2026-12-29)

Figures come from the GitHub, npm and PyPI public counters on that day.
Download counts at this level are mostly mirrors and bots, so real use is
lower.

MCP servers and viewers for local log files:

| Project | What it is | GitHub stars | Downloads, last month |
|---|---|---|---|
| ULogViewer | Desktop log viewer since 2021, now "agent-native" | 601 | not checked |
| log-mcp | MCP server for log files, no commits since February 2026 | 102 | not checked |
| codesdevs-log-analyzer | MCP server: parsing, error analysis, 9+ formats | 5 | 162 (PyPI) |
| log-analyzer-mcp | MCP server with time-window search | not checked | 122 (PyPI) |
| @modular-intelligence/log-analysis | MCP server with gap anomalies and a timeline | not checked | 82 (npm) |
| log-essence | Patterns, secret redaction, compression for LLMs | 4 | 58 (PyPI) |

MCP servers for logging platforms, for scale:

| Project | Platform | GitHub stars |
|---|---|---|
| mcp-grafana | Grafana, Loki and others | 3,826 |
| Log-Analyzer-with-MCP (awslabs) | AWS CloudWatch | 174 |
| mcp-victorialogs | VictoriaLogs | 120 |

What the numbers say:

- **No server for local files leads.** There are many small ones. The
  largest has 102 stars and is not maintained.
- **Demand is small too.** The servers above get 60 to 160 downloads a month.
  acacia-log, the VS Code extension this project follows, has about 200
  installs in total.
- **The usage is with the platforms,** and the vendors own that part.
- **The real competitor is the assistant itself.** It already has grep and a
  file reader. A log tool earns its place only where those fail: files too
  large to read, questions about time, and counts over the whole file.
- **Registries are crowded.** The official MCP registry listed about 98,000
  servers in December 2026, by one vendor's count. Most usage goes to a few
  servers at the top.

## What success looks like

- **In the blind run:** an assistant with the liepa-log tools answers more of
  a fixed list of questions correctly, and with fewer tokens, than the same
  assistant with only grep and a file reader. Step 5 of the
  [plan](plan.md) runs this test.
- **After release:** several hundred downloads a month and a star count that
  grows. That is clearly above the 60 to 160 a month of the servers in the
  table.

## Open questions

- **Does an assistant choose these tools over grep?** This decides whether
  the project works. The blind run in step 5 answers it before the web UI is
  built.
- **Is a full scan fast enough?** Exact answers need a pass over every line.
  Step 1 measures it on a 1 GB file.
- **Timestamps without a year or a zone.** Syslog lines carry no year. Many
  application logs carry no zone.
- **Lines out of order.** Loggers with several threads write some records
  late. Search by time has to tolerate that.
- **Rotated and compressed files.** `app.log`, `app.log.1` and
  `app.log.2.gz` are one log to a person. The first version reads one plain
  file at a time.
- **Files that are still growing.** The index has to follow a file that the
  application is writing.
- **JSON logs.** One JSON object per line has fields, not only text. The
  first version reads the timestamp and treats the rest as text.

## Sources

- MCP specification, revision 2026-07-28: https://modelcontextprotocol.io/specification/2026-07-28/changelog
- MCP Rust SDK: https://github.com/modelcontextprotocol/rust-sdk
- MCP Apps extension: https://modelcontextprotocol.io/extensions/apps/overview
- ULogViewer: https://github.com/carina-studio/ULogViewer
- log-mcp: https://github.com/ascii766164696D/log-mcp
- codesdevs-log-analyzer: https://pypi.org/project/codesdevs-log-analyzer/
- log-analyzer-mcp: https://pypi.org/project/log-analyzer-mcp/
- @modular-intelligence/log-analysis: https://www.npmjs.com/package/@modular-intelligence/log-analysis
- log-essence: https://pypi.org/project/log-essence/
- mcp-grafana: https://github.com/grafana/mcp-grafana
- Log-Analyzer-with-MCP: https://github.com/awslabs/Log-Analyzer-with-MCP
- mcp-victorialogs: https://github.com/VictoriaMetrics/mcp-victorialogs
- Registry size, a vendor's count: https://tray.ai/blog/mcp-statistics-2027/
