//! Book example harness.
//!
//! Every code snippet printed in `docs/book/` has a matching `.ifa` fixture under
//! `tests/book_examples/`, carrying `# expect:` lines with the documented output.
//! This test runs each fixture through `ifa run` and compares stdout exactly, so a
//! book page can never drift from the VM.
//!
//! Discovery and directive rules mirror `conformance_tier1.rs`:
//!   `# expect: <line>`   — one expected stdout line (in order)
//!   `# expect-exit: <n>` — expected process exit code
//! Files without any directive are treated as helpers and skipped.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn ifa_binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_ifa"))
}

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("workspace root must resolve from crates/ifa-cli")
}

fn parse_expected(content: &str) -> Vec<String> {
    content
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("# expect:")
                .map(|s| s.trim().to_string())
        })
        .collect()
}

fn parse_expected_exit(content: &str) -> Option<i32> {
    content.lines().find_map(|line| {
        line.trim()
            .strip_prefix("# expect-exit:")
            .and_then(|s| s.trim().parse::<i32>().ok())
    })
}

fn parse_args(content: &str) -> Vec<String> {
    content
        .lines()
        .filter_map(|line| line.trim().strip_prefix("# args:"))
        .flat_map(|s| s.split_whitespace().map(str::to_string))
        .collect()
}

fn parse_stdin(content: &str) -> Option<String> {
    let lines: Vec<&str> = content
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("# stdin:")
                .map(|s| s.strip_prefix(' ').unwrap_or(s))
        })
        .collect();
    if lines.is_empty() {
        None
    } else {
        Some(format!("{}\n", lines.join("\n")))
    }
}

/// `ifa run` prints a banner, then the program output between two `---` lines.
fn extract_program_stdout(raw: &str) -> String {
    let lines: Vec<&str> = raw.lines().collect();
    let start = match lines.iter().position(|l| l.trim() == "---") {
        Some(i) => i + 1,
        None => return raw.trim().to_string(),
    };
    let end = lines[start..]
        .iter()
        .position(|l| l.trim() == "---")
        .map(|i| i + start)
        .unwrap_or(lines.len());
    lines[start..end].join("\n").trim().to_string()
}

fn collect_ifa_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_ifa_files(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("ifa") {
                out.push(path);
            }
        }
    }
}

fn indent(text: &str) -> String {
    if text.is_empty() {
        "    <empty>".to_string()
    } else {
        text.lines()
            .map(|l| format!("    {l}"))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[test]
fn book_examples_match_documented_output() {
    let root = workspace_root();
    let examples_dir = root.join("tests").join("book_examples");

    let mut files = Vec::new();
    collect_ifa_files(&examples_dir, &mut files);
    files.sort();

    let mut failures: Vec<String> = Vec::new();
    let mut checked = 0usize;

    for path in &files {
        let content = fs::read_to_string(path).expect("book example must be UTF-8");
        let expected = parse_expected(&content);
        let expected_exit = parse_expected_exit(&content);
        if expected.is_empty() && expected_exit.is_none() {
            continue; // helper file without expectations
        }

        let extra_args = parse_args(&content);
        let stdin_data = parse_stdin(&content);

        let mut cmd = Command::new(ifa_binary());
        cmd.arg("run")
            .args(&extra_args)
            .arg(path)
            .current_dir(&root)
            .env("RUST_LOG", "error")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let output = if let Some(input) = stdin_data {
            let mut child = cmd
                .stdin(Stdio::piped())
                .spawn()
                .expect("failed to spawn `ifa run`");
            if let Some(mut stdin) = child.stdin.take() {
                stdin
                    .write_all(input.as_bytes())
                    .expect("failed to write book example stdin");
            }
            child
                .wait_with_output()
                .expect("failed to wait on `ifa run`")
        } else {
            cmd.stdin(Stdio::null())
                .output()
                .expect("failed to spawn `ifa run`")
        };

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let actual = extract_program_stdout(&stdout);
        let expected_text = expected.join("\n");

        let exit_ok = match expected_exit {
            Some(code) => output.status.code() == Some(code),
            None => output.status.success(),
        };

        if !exit_ok || actual != expected_text {
            failures.push(format!(
                "{}\n  expected exit: {:?}, actual: {:?}\n  expected stdout:\n{}\n  actual stdout:\n{}\n  stderr:\n{}",
                path.strip_prefix(&root).unwrap_or(path).display(),
                expected_exit,
                output.status.code(),
                indent(&expected_text),
                indent(&actual),
                indent(stderr.trim()),
            ));
        }
        checked += 1;
    }

    assert!(
        checked >= 2,
        "expected at least 2 book examples with expectations under tests/book_examples/, found {checked}"
    );
    assert!(
        failures.is_empty(),
        "book examples failed ({} of {}):\n\n{}",
        failures.len(),
        checked,
        failures.join("\n\n")
    );
}
