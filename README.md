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

`core/` holds the analysis, and `app/` holds the command line.

`liepa-log --help` lists every command, and none of them is built yet: [docs/plan.md](docs/plan.md) has the order of the work.
