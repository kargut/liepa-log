# Prompt 1: Workspace

The repository holds only documents. Set up the Cargo workspace with the
`core` library and the `app` binary, and a command line that already lists
every command of the tool. No command does anything yet. At the end
`liepa-log --help` shows the whole tool, and the format check, clippy and
the tests pass.

Read these first, and take the decisions from them:

- `docs/prompts/step-1/README.md`: "Before you start", and the tables "The
  workspace" and "The command line". Those are the choices. This prompt is
  the procedure.
- `docs/architecture.md`: "The parts", "One question, four names" and
  "Repository layout".

Where this prompt and a README table disagree, stop and report it.

## Before you write

- Run `rustc --version`, `cargo --version` and `cargo clippy --version`. If
  one fails, stop and tell me.
- Look up the current stable version of `clap` on crates.io, and read how
  its derive API declares subcommands in that version.

## The workspace

1. **Root `Cargo.toml`.**
   - `[workspace]` with `resolver = "3"`, members `core` and `app`, and
     `exclude = ["spikes"]`.
   - `[workspace.package]`: `version = "0.1.0"`, `edition = "2024"`,
     `rust-version = "1.100"`, `license = "MIT"`,
     `repository = "https://github.com/kargut/liepa-log"` and
     `publish = false`.
   - `[workspace.lints.rust]`: `unsafe_code = "forbid"`.
   - `[workspace.lints.clippy]`: the `all` group at `warn`.
   - `[workspace.dependencies]`: `clap` with the `derive` feature.

2. **`core/`: the library `liepa-log-core`.**
   - It inherits the package settings and the lints from the workspace.
   - No dependencies.
   - One public function, `version()`, that returns the crate version as a
     `&'static str`.
   - A crate comment of three lines: what the core is, and that it knows
     nothing of the command line, MCP or HTTP.
   - One unit test: `version()` is `0.1.0`.

3. **`app/`: the binary `liepa-log`.**
   - It inherits the package settings and the lints, and depends on
     `liepa-log-core` by path and on `clap`.
   - The binary is named `liepa-log`.

4. **`.gitattributes`** with the two lines of the README table.

5. **`.gitignore`.** It already ignores `target`. Check that `Cargo.lock` is
   not ignored. Add nothing else.

## The command line

- The top level has `--version` and `--help`. The version text is
  `liepa-log <version>`, and the number comes from
  `liepa_log_core::version()`.
- The about line is the first sentence of the repository's `README.md`.
- Twelve subcommands, in this order, each with a one-line description:

  | Command | Description |
  |---|---|
  | `list` | List the log files in a folder |
  | `describe` | Show size, lines, timestamp format, first and last time |
  | `lines` | Print lines by number |
  | `at` | Find the record at a time |
  | `range` | Print the records between two times |
  | `gaps` | Find the longest gaps between records |
  | `stats` | Show gap statistics: median, p95, p99 |
  | `timeline` | Count records, errors and warnings over time |
  | `similar` | Count the most repeated lines |
  | `search` | Count pattern matches and show where they are |
  | `mcp` | Run the MCP server over stdio |
  | `serve` | Run the local web UI |

- Every subcommand accepts any arguments after its name and ignores them.
  So `liepa-log describe app.log --json` runs the stub too.
- A stub prints `liepa-log: '<command>' is not implemented yet` to stderr
  and exits with code 1. It prints nothing to stdout.
- Put the stub in one function. A later step replaces one command at a time.
- `liepa-log` with no command prints the help and exits with a non-zero
  code.

## Tests

In `app/tests/cli.rs`, running the built binary with
`std::process::Command`. Cargo gives its path in
`CARGO_BIN_EXE_liepa-log`.

- `--version` prints exactly `liepa-log 0.1.0` and a line end, and exits
  with 0.
- `--help` exits with 0, and its output names each of the twelve commands.
  Keep the twelve names in one list in the test.
- For each of the twelve: the command alone exits with 1, stdout is empty,
  and stderr is the stub line with that command's name.
- `describe app.log --json` exits with 1 and prints the stub line.
- No command at all exits with a non-zero code.

## README

Add a section "Development" to the root `README.md`, after the description:

- The prerequisite: Rust 1.100 or newer, installed with `rustup`.
- The four commands: build, test, format check and clippy, as CI will run
  them.
- One sentence on the layout: `core/` holds the analysis, `app/` holds the
  command line.
- One sentence that the commands are listed and not built yet, with a link
  to `docs/plan.md`.

Leave the first two lines of the README as they are.

## Rules

- Add no dependency but `clap`. No `tokio`, `serde`, `rmcp` or `axum` yet.
- No analysis code, no file reading, no `testdata/`, no CI, no `spikes/`.
  Those are later prompts.
- No module, function or variable is named `gen`.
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
cargo run --quiet -- --help
```

Then confirm the tests can fail, restoring the code after each:

1. Remove one subcommand, and see the help test and that command's stub
   test fail.
2. Make a stub exit with 0, and see its test fail.

## Report back

- The files you created.
- The `clap` version you used.
- The help text as it prints.
- Anything you had to decide that the README tables did not settle.
