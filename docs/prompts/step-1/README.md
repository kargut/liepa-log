# Step 1 prompts

Prompts for an AI coding agent that together complete
[Step 1 of the plan](../../plan.md#step-1-set-up-the-project-and-test-the-two-riskiest-assumptions).
Run each in a fresh session, in this order, and review the result before
starting the next. Start a session with: "Do
docs/prompts/step-1/01-workspace.md".

| # | Prompt | Produces | Needs |
|---|--------|----------|-------|
| 1 | [Workspace](01-workspace.md) | The Cargo workspace, the `core` and `app` crates, a command line that lists every command, tests | Nothing |
| 2 | [CI](02-ci.md) | GitHub Actions on Windows and Linux: format, clippy, tests | Prompt 1 |
| 3 | [Sample logs](03-sample-logs.md) | Five small invented logs in `testdata/`, each with its known facts | Prompt 1 |
| 4 | [Generator](04-generator.md) | `liepa-log gen`: a log of any size with planted facts | Prompt 1 |
| 5 | [Scan benchmark](05-scan-benchmark.md) | Seconds for a pass over 1 GB, and the index decision, in `docs/scan-benchmark.md` | Prompt 4 |
| 6 | [MCP spike](06-mcp-spike.md) | A throwaway MCP server with one tool, tried in two clients, and `docs/mcp-notes.md` | Prompt 1 |

Prompt 3 writes only under `testdata/`, so it can run beside prompt 2.
Prompts 4 and 6 both add crates and edit `Cargo.toml` files, so neither runs
beside another prompt.

These prompts were written from the repository at commit `b9976e0`, which
holds only documents. They have not been run. Where a prompt and the machine
disagree, the machine is right: stop and report it.

## Where the decisions are

- [project-description.md](../../project-description.md): what the tool is
  and the ten questions it answers.
- [architecture.md](../../architecture.md): the parts, the index and the
  repository layout.
- This file: what step 1 settles. Change a table here before running a
  prompt if you disagree, and change the prompt so the two agree. The prompt
  is the procedure. The table is the decision.

## Before you start

Facts about this machine, checked on 2026-12-29:

- **System:** Windows 11 with PowerShell. Every command in a prompt, and
  every command a prompt writes into a document, must work there.
- **Rust:** `rustc` and `cargo` 1.100.1, toolchain
  `x86_64-pc-windows-msvc`, installed with `rustup` 1.29.3. `rustfmt` and
  `clippy` are installed.
- **Python 3.14.4** is on `PATH`. A prompt may use it for a check that is
  not kept. The project does not depend on it.
- **Node.js 24.15** is installed. Step 1 does not use it.
- **Not installed:** `gh`, `actionlint` and the `claude` command line.
- **Hardware:** Ryzen 9 5900HS, 32 GB of memory, an NVMe SSD with about
  550 GB free.

Rules for every prompt:

- **No prompt commits or pushes.** I review and commit after each prompt.
  Prompt 2 pushes once, after asking.
- **No prompt installs a program.** If a tool is missing, stop and tell me
  what to install and from where.
- **Look up current versions.** Check crates.io and the crate's own
  documentation for the API before writing code against a crate. Do not
  write it from memory.
- **Build only what the prompt asks for.** Step 1 holds no analysis: no
  timestamp detection, no index and no MCP tools except the one in prompt 6.
- **No real logs.** All sample data is invented. Names of hosts and domains
  come from the reserved example ranges: `example.com`, `192.0.2.0/24`,
  `198.51.100.0/24` and `203.0.113.0/24`.
- **Stop and report** when a decision below does not work in practice. Do
  not work around it.

## Three changes to the plan's first outline

The plan and the architecture were brought in line with these when the
prompts were written.

**The generator is a crate of its own.** The plan had two crates. The core's
tests in steps 2 to 4 need generated files, and `core` cannot depend on
`app`. So the generator is a third crate, `testgen`. `app` uses it for the
`gen` command, and `core` uses it in tests only.

**The two throwaway programs live in `spikes/`,** outside the workspace.
They are kept as a record of what was measured. CI does not build them.

**The warm number decides.** The plan asked for cold and warm times. A cold
run on Windows needs a restart. So the rule uses the warm time, and the cold
time is measured once by hand and reported beside it.

## Decisions these prompts settle

### The workspace

| Decision | Choice | Why |
|----------|--------|-----|
| Layout | A workspace at the root. `core/` is the library `liepa-log-core`. `app/` is the binary `liepa-log` | The architecture's layout |
| Shared settings | Version `0.1.0`, edition 2024, `rust-version = "1.100"`, license MIT, `publish = false`, all in `[workspace.package]` | One place. Publishing is decided in step 6 |
| Lints | `unsafe_code = "forbid"` and clippy's `all` group, in `[workspace.lints]`. Every crate inherits them | No unsafe code is needed to read a file |
| Dependencies | Listed once in `[workspace.dependencies]`. Prompt 1 adds only `clap` | One version of each crate |
| `Cargo.lock` | Committed | The project ships a binary |
| `spikes/` | Excluded from the workspace | A spike has its own dependencies and may stop compiling |
| Line ends | `.gitattributes`: `* text=auto eol=lf`, and `testdata/** -text` | Windows must not rewrite the sample logs |
| The word `gen` | No module, function or variable is named `gen`. The command is still `liepa-log gen` | `gen` is a reserved word in edition 2024 |

### The command line

| Decision | Choice | Why |
|----------|--------|-----|
| Commands | `list`, `describe`, `lines`, `at`, `range`, `gaps`, `stats`, `timeline`, `similar`, `search`, `mcp`, `serve` | The architecture's table, and the two servers |
| A command that is not built yet | It accepts any arguments, prints `liepa-log: '<command>' is not implemented yet` to stderr and exits with code 1 | The help shows the whole tool from the first day |
| `--version` | Prints `liepa-log 0.1.0`. The number comes from a function in `core` | Proves that `app` calls `core` |
| Tests | The built binary is run with `std::process::Command`. No test crate is added | Nothing to keep up to date |

### CI

| Decision | Choice | Why |
|----------|--------|-----|
| Systems | `ubuntu-latest` and `windows-latest`, `fail-fast: false` | Development is on Windows. Linux is where many logs are |
| Toolchain | Stable, from the `rustup` that the runners have. No third-party toolchain action | Fewer actions to trust |
| Checks | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked` | The plan's three checks |
| Cache | None | The build is small. It is added when CI is slow |
| Permissions | `contents: read` | CI writes nothing |

### The sample logs

| Decision | Choice | Why |
|----------|--------|-----|
| Files | `iso8601.log`, `datetime.log`, `syslog.log`, `access.log`, `epoch.log` | One for each timestamp family of the architecture |
| Size | 40 to 60 lines each | A person can check them by reading |
| Shape | Every line is one record. Times only go up. Lines end with `\n`, and the last line has one | The hard cases are step 2's files |
| One planted gap | Each file has one gap of exactly 90 seconds. Every other gap is under 10 seconds | Step 3 has a known answer |
| Facts | `<name>.facts.txt` beside each log, as `key: value` lines | The plan's text file |
| Not here | Stack traces, Windows line ends, a file with no timestamps, a file that grows, lines out of order | Step 2 and step 3 write those |

### The generator

| Decision | Choice | Why |
|----------|--------|-----|
| Crate | `testgen/`, the library `liepa-log-testgen`. Its only dependency is `serde`, for the facts | See the three changes above |
| Command | `liepa-log gen --size <SIZE> --seed <N> [--force] <FILE>`, hidden from the help | The plan's command |
| Size | A number of bytes, or a number with `KB`, `MB` or `GB`, in powers of 1,024. The file ends with the record that reaches the size and is never cut inside a record | A whole file, a little over the size |
| Random numbers | SplitMix64, written in the crate | A crate update never changes the file |
| The line | `2026-03-14 09:15:02.123 INFO  [worker-3] <message>`: date, time with milliseconds, the level padded to five characters, a thread name, the message | The second timestamp family, without a zone |
| Time | Starts at `2026-03-14 00:00:00.000`. Each record is 1 to 40 ms after the one before | Normal gaps stay far below the planted ones |
| Levels | INFO 80%, DEBUG 12%, WARN 6%, ERROR 2% | A timeline with something in it |
| Stack traces | One record in 2,000 is an ERROR with 5 to 12 more lines, each starting with four spaces | Lines and records differ |
| Planted gaps | Five, where the bytes written pass 10, 30, 50, 70 and 90% of the size: 60, 30, 120, 45 and 90 seconds, in that order | `find_gaps` has an exact answer. By duration and by place are two different orders |
| Planted repeats | `heartbeat ok seq=<n>` on every 250th record, `cache refresh completed in <n> ms` on every 1,000th, `config reloaded from /etc/demo/app.toml` on every 10,000th. Where two fall on one record, the rarer one wins | `similar_lines` has exact counts |
| Planted token | `DEMO-TIMEOUT-7F3A` in 17 ERROR records, one after each eighteenth of the size | `search_log` has an exact count and lines |
| Facts | Printed as JSON, and written to `<FILE>.facts.json` | Tests and the blind run read them |
| An existing file | Refused without `--force` | A generator must not replace a real log |

### The scan benchmark

| Decision | Choice | Why |
|----------|--------|-----|
| Program | `spikes/scan-bench/`, a Cargo project of its own | Throwaway |
| File | `target/bench/gen-1gb.log`, from `liepa-log gen --size 1GB --seed 1` | `target` is ignored by git already |
| Variants | A: read only. B: read and find every line end. C: B and the timestamp of every line parsed by hand. D: B and the timestamp found by a regular expression | C is the pass of the architecture. D puts a number on its rule against a regular expression per line |
| Buffer | Variant C with 64 KB, 1 MB and 8 MB | The buffer size is a guess until measured |
| Runs | Release build, one thread, five runs of each, minimum and median | One run proves nothing |
| The check | Variant C must report the lines, the records and the largest gap of the facts file | A fast program that does no work is not a result |
| The number that decides | The median of the five warm runs of variant C, with its best buffer | See the three changes above |
| The rule | Under 3.0 seconds: the index stays in memory. 3.0 or more: step 2 adds an index file, and the architecture is changed first | The plan's rule |
| Cold | One run of variant C after a restart, by me | It needs a restart |

### The MCP spike

| Decision | Choice | Why |
|----------|--------|-----|
| Program | `spikes/mcp-hello/`, a Cargo project of its own, on `rmcp` over stdio | Throwaway |
| Tool | `version`: no input, returns the name and the version as text and as structured content, marked read-only | The smallest tool that uses what step 5 needs |
| Logging | To stderr and to `target/mcp-spike.log`: every request's method and protocol revision | stdout carries the protocol |
| Without a client | A script sends the requests by hand and stores what comes back | Shows what the SDK does by itself |
| Clients | Claude Code, and one more that I name | The plan's two clients |
| Client settings | I add the server to each client and call the tool. The agent gives me the exact lines | A client's settings are mine |
| Notes | `docs/mcp-notes.md` | Step 5 reads it |

## Left for later

- **A build cache in CI.**
- **A pinned toolchain file.** `rust-version` is enough while one person
  builds.
- **Release builds and a name on crates.io.** Step 6.
- **A cold pass that is fast.** If the cold time is far above the warm one,
  the index file comes back as a question of its own.

## Step 1 is done when

- [ ] `cargo build`, `cargo test`, the format check and clippy pass on this
      machine.
- [ ] `liepa-log --version` prints `liepa-log 0.1.0`, and `liepa-log --help`
      lists the twelve commands.
- [ ] CI passes on GitHub on Windows and on Linux.
- [ ] `testdata/` holds five logs and their facts, and a person has read
      one of them against its facts.
- [ ] `liepa-log gen` writes the same file twice for the same seed, and its
      facts are true for that file.
- [ ] `docs/scan-benchmark.md` holds the numbers, the check against the
      facts, and the decision on the index.
- [ ] The `version` tool has answered in two MCP clients, and
      `docs/mcp-notes.md` says which protocol revision each one used.
- [ ] `architecture.md` and `plan.md` agree with what was measured.
