//! Tests of the command line. Each one runs the built binary.

use std::process::{Command, Output};

/// The twelve commands, in the order the help lists them.
const COMMANDS: [&str; 12] = [
    "list", "describe", "lines", "at", "range", "gaps", "stats", "timeline", "similar", "search",
    "mcp", "serve",
];

/// The ten commands that are not built yet. `describe` and `lines` have tests of their own.
const STUBS: [&str; 10] = [
    "list", "at", "range", "gaps", "stats", "timeline", "similar", "search", "mcp", "serve",
];

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_liepa-log"))
        .args(args)
        .output()
        .expect("the binary starts")
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("the output is UTF-8")
}

fn stub_line(command: &str) -> String {
    format!("liepa-log: '{command}' is not implemented yet\n")
}

#[test]
fn version_prints_the_name_and_the_number() {
    let output = run(&["--version"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stdout), "liepa-log 0.1.0\n");
}

#[test]
fn help_lists_the_twelve_commands_in_order() {
    let output = run(&["--help"]);
    assert_eq!(output.status.code(), Some(0));

    // The first word of each line under "Commands:", without clap's own `help`.
    let listed: Vec<&str> = text(&output.stdout)
        .lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_whitespace().next())
        .filter(|name| *name != "help")
        .collect();
    assert_eq!(listed, COMMANDS);
}

#[test]
fn the_ten_commands_that_are_left_are_stubs() {
    // The stubs are the twelve commands without the two that are built, in their order.
    let left: Vec<&str> = COMMANDS
        .into_iter()
        .filter(|command| !["describe", "lines"].contains(command))
        .collect();
    assert_eq!(left, STUBS);

    for command in STUBS {
        let output = run(&[command]);
        assert_eq!(output.status.code(), Some(1), "exit code of '{command}'");
        assert_eq!(text(&output.stdout), "", "stdout of '{command}'");
        assert_eq!(
            text(&output.stderr),
            stub_line(command),
            "stderr of '{command}'"
        );
    }
}

#[test]
fn a_stub_ignores_its_arguments() {
    let output = run(&["gaps", "app.log", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stdout), "");
    assert_eq!(text(&output.stderr), stub_line("gaps"));
}

#[test]
fn no_command_fails() {
    let output = run(&[]);
    assert!(!output.status.success());
}
