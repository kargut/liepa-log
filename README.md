# liepa-log
Log analysis tool in Rust for large local log files: jump to a timestamp, find the longest gaps, count similar lines. One binary is the CLI, the MCP server for AI assistants and a local web UI.

[![CI](https://github.com/kargut/liepa-log/actions/workflows/ci.yml/badge.svg)](https://github.com/kargut/liepa-log/actions/workflows/ci.yml)

## Development

Building needs Rust 1.100 or newer, installed with [rustup](https://rustup.rs).

The four commands, as CI runs them:

```powershell
cargo build --workspace --locked
cargo test --workspace --locked
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
```

`core/` holds the analysis, `app/` holds the command line, and `testgen/` holds the generator of test logs.

`liepa-log gen` writes a test log with planted facts, the same file for the same seed and size, and this command writes 10 MB of it:

```powershell
cargo run --release --quiet -- gen --size 10MB --seed 1 target/gen-10mb.log
```

Two of the twelve commands work: `describe` and `lines`. `liepa-log --help`
lists all twelve, and the other ten answer "not implemented yet":
[docs/plan.md](docs/plan.md) has the order of the work.

`describe` says what is in a file:

```powershell
cargo run --release --quiet -- describe testdata/datetime.log
```

```
file: testdata/datetime.log
bytes: 3842
lines: 50
records: 50
line ends: lf
longest line: 101 bytes
time format: datetime@start (detected, 50 of 50 sampled lines)
zone: none
first record: line 1, 2026-03-14T09:15:01.207
last record: line 50, 2026-03-14T09:18:25.649
out of order: 0
lines before the first record: 0
```

`lines` prints lines by number with `--start` and `--count`, or the last
lines of the file with `--last`:

```powershell
cargo run --release --quiet -- lines testdata/datetime.log --last 3
```

```
48  2026-03-14 09:18:17,711 [scheduler] INFO  Next run of morning-import in 24 hours
49  2026-03-14 09:18:25,331 [main] INFO  Peak memory 212 MB
50  2026-03-14 09:18:25,649 [main] INFO  Exit code 0
```

Both print JSON with `--json`. `--time-format` names the timestamp format
when detection is wrong, as in `datetime@8`, and `--year` names the year of
a syslog file, whose timestamps have none.
