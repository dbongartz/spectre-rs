//! Runs the real binary, since most of what can go wrong is in how it talks to the outside.

use std::io::Write;
use std::process::{Command, Output, Stdio};

const SECRET: &str = "banana colored duckling\n";

fn command(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_spectre-rs"));
    command
        .args(args)
        .env_remove("SPECTRE_USERNAME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn run_with(mut command: Command, stdin: &[u8]) -> Output {
    let mut child = command.spawn().unwrap();
    // Fails if the program exits without reading its input, which some tests want it to.
    let _ = child.stdin.take().unwrap().write_all(stdin);
    child.wait_with_output().unwrap()
}

/// Derives a result for the user and secret of the official test suite.
fn derive(args: &[&str], stdin: &[u8]) -> Output {
    let mut command = command(&["-u", "Robert Lee Mitchell", "--secret-stdin"]);
    command.args(args);
    run_with(command, stdin)
}

fn stdout(output: &Output) -> &str {
    std::str::from_utf8(&output.stdout).unwrap()
}

fn stderr(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}

#[test]
fn prints_only_the_result() {
    for (args, expected) in [
        (&["spectre.app"][..], "ReqoCenuXonu1?\n"),
        (&["-t", "pin", "spectre.app"], "3648\n"),
        (&["-t", "x", "spectre.app"], "FB22U#U*LPFWlWxaxK2.\n"),
        (&["-p", "ident", "spectre.app"], "wesruqori\n"),
        (&["-p", "rec", "spectre.app"], "zowp quy roxzuyu qim\n"),
        (&["-c", "4294967294", "spectre.app"], "LoqiWarcFetd6(\n"),
    ] {
        let output = derive(args, SECRET.as_bytes());
        assert!(output.status.success(), "{args:?}: {}", stderr(&output));
        assert_eq!(stdout(&output), expected, "{args:?}");
        assert_eq!(stderr(&output), "", "{args:?}");
    }
}

#[test]
fn accepts_any_line_ending_and_ignores_later_lines() {
    for ending in ["", "\n", "\r\n", "\nsecond line\n"] {
        let secret = format!("banana colored duckling{ending}");
        let output = derive(&["spectre.app"], secret.as_bytes());
        assert_eq!(stdout(&output), "ReqoCenuXonu1?\n", "{ending:?}");
    }
}

#[test]
fn rejects_unusable_input() {
    for (args, stdin, message) in [
        (&["a.com"][..], &b""[..], "no secret"),
        (&["a.com"], b"\n", "cannot be empty"),
        (&["a.com"], b"p\xe4ss\n", "not valid UTF-8"),
        (&["a.com"], &[b'a'; 5000], "longer than"),
        (&[" "], b"secret\n", "Site name cannot be empty"),
        (&[], b"secret\n", "--secret-stdin needs"),
        // Other clients take counter 0 to mean "use the time".
        (&["-c", "0", "a.com"], b"secret\n", "--counter"),
    ] {
        let output = derive(args, stdin);
        assert!(!output.status.success(), "{args:?}");
        assert_eq!(stdout(&output), "", "{args:?}");
        assert!(
            stderr(&output).contains(message),
            "{args:?}: {}",
            stderr(&output)
        );
    }
}

#[test]
fn help_and_errors_name_the_arguments() {
    let help = run_with(command(&["--help"]), b"");
    assert!(stdout(&help).contains("Usage: spectre-rs"));
    let error = run_with(command(&["--bogus"]), b"");
    assert!(stderr(&error).contains("--bogus"));
}

#[test]
fn a_closed_pipe_is_an_error_not_a_panic() {
    let mut child = command(&["-u", "alice", "--secret-stdin", "a.com"])
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    child.stdin.take().unwrap().write_all(b"secret\n").unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(!stderr(&output).contains("panicked"));
}
