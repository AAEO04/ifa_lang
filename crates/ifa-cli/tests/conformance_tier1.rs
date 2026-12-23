use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn get_ifa_binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_ifa"))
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

fn parse_expected_err(content: &str) -> Vec<String> {
    content
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("# expect-err:")
                .map(|s| s.trim().to_string())
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct EngineResult {
    engine: String,
    success: bool,
    exit_code: Option<i32>,
    compile_error: bool,
    program_stdout: String,
    program_stderr: String,
}

fn extract_vm_program_stdout(raw_stdout: &str) -> String {
    let lines: Vec<&str> = raw_stdout.lines().collect();
    let end = lines
        .iter()
        .position(|l| l.trim() == "---")
        .unwrap_or(lines.len());
    let is_banner = |l: &str| {
        let t = l.trim();
        t.is_empty()
            || t.starts_with("Running")
            || t.starts_with("Parsed ")
            || t.starts_with('⚡')
            || t.starts_with('⚠')
    };
    let start = lines[..end]
        .iter()
        .position(|l| {
            l.starts_with("Running") || l.starts_with("Parsed ") || l.trim().starts_with('⚡')
        })
        .map(|i| i + 1)
        .unwrap_or(0);
    // Skip any leading banner lines like "Running bytecode...", "⚡ Running bytecode...", or empty separator
    let body: Vec<&str> = lines[start..end]
        .iter()
        .copied()
        .skip_while(|l| is_banner(l))
        .collect();
    body.join("\n").trim().to_string()
}

fn extract_build_program_stdout(raw_stdout: &str) -> String {
    let mut lines: Vec<&str> = raw_stdout.lines().collect();
    while let Some(last) = lines.last() {
        let t = last.trim();
        if t.is_empty() || t == "Àṣẹ! (Success)" {
            lines.pop();
        } else {
            break;
        }
    }
    lines.join("\n").trim().to_string()
}

fn run_test_file(path: &Path, engine: &str) -> Option<EngineResult> {
    let content = fs::read_to_string(path).unwrap();
    let expected = parse_expected(&content);
    let expected_exit = parse_expected_exit(&content);
    let expected_err = parse_expected_err(&content);
    if expected.is_empty() && expected_exit.is_none() && expected_err.is_empty() {
        return None; // Skip helper files without an expect header
    }

    let bin = get_ifa_binary();
    let mut cmd = Command::new(&bin);
    cmd.env("RUST_LOG", "error");

    match engine {
        "vm" => {
            // First compile to bytecode
            let bytecode_path = path.with_extension("ifab");
            let mut compile_cmd = Command::new(&bin);
            compile_cmd
                .arg("bytecode")
                .arg(path)
                .arg("-o")
                .arg(&bytecode_path);
            let compile_output = compile_cmd.output().expect("Failed to compile to bytecode");
            if !compile_output.status.success() {
                let stdout = String::from_utf8_lossy(&compile_output.stdout)
                    .trim()
                    .to_string();
                let stderr = String::from_utf8_lossy(&compile_output.stderr)
                    .trim()
                    .to_string();
                let combined_lines: Vec<&str> = stdout
                    .lines()
                    .chain(stderr.lines())
                    .map(|l| l.trim())
                    .collect();

                let mut matched_all = true;
                for exp in &expected {
                    let exp_norm = exp.replace('\\', "/");
                    let matched = combined_lines.iter().any(|line| {
                        let line_norm = line.replace('\\', "/");
                        line_norm == exp_norm
                            || line_norm.ends_with(&exp_norm)
                            || line_norm.contains(&exp_norm)
                            || (exp_norm.starts_with("[at ")
                                && exp_norm.ends_with(']')
                                && line_norm.contains(&exp_norm[4..exp_norm.len() - 1]))
                    });
                    if !matched {
                        matched_all = false;
                        break;
                    }
                }
                if matched_all {
                    let _ = fs::remove_file(&bytecode_path);
                    return Some(EngineResult {
                        engine: engine.to_string(),
                        success: false,
                        exit_code: compile_output.status.code(),
                        compile_error: true,
                        program_stdout: String::new(),
                        program_stderr: stderr,
                    }); // Test successfully produced the expected compile-time error
                }
                panic!(
                    "Failed to compile bytecode for {}.\nSTDOUT:\n{}\nSTDERR:\n{}",
                    path.display(),
                    stdout,
                    stderr
                );
            }

            cmd.arg("runb").arg(&bytecode_path).arg("--force");
        }
        "build" => {
            // Transpile and build native binary with a per-fixture name to avoid
            // colliding in ifa build's shared target cache across parallel tests.
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("test_bin");
            let exe_name = if cfg!(windows) {
                format!("{stem}_test_bin.exe")
            } else {
                format!("{stem}_test_bin")
            };
            let exe_path = path.parent().unwrap().join(exe_name);

            let mut build_cmd = Command::new(&bin);
            build_cmd
                .arg("build")
                .arg(path)
                .arg("-o")
                .arg(&exe_path)
                .arg("--offline");
            let build_output = build_cmd.output().expect("Failed to build native binary");
            assert!(
                build_output.status.success(),
                "Failed to build native binary for {}.\nSTDOUT:\n{}\nSTDERR:\n{}",
                path.display(),
                String::from_utf8_lossy(&build_output.stdout),
                String::from_utf8_lossy(&build_output.stderr)
            );

            cmd = Command::new(&exe_path);
        }
        _ => panic!("Unknown engine: {}", engine),
    }

    let output = cmd.output().expect("Failed to execute ifa command");
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let combined_lines: Vec<&str> = stdout
        .lines()
        .chain(stderr.lines())
        .map(|l| l.trim())
        .collect();

    for exp in &expected {
        let exp_norm = exp.replace('\\', "/");
        let unquoted_exp = exp_norm
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(&exp_norm);
        assert!(
            combined_lines.iter().any(|line| {
                let line_norm = line.replace('\\', "/");
                line_norm == exp_norm
                    || line_norm == unquoted_exp
                    || line_norm.ends_with(&exp_norm)
                    || line_norm.ends_with(unquoted_exp)
                    || line_norm.contains(&exp_norm)
                    || (exp_norm.starts_with("[at ")
                        && exp_norm.ends_with(']')
                        && line_norm.contains(&exp_norm[4..exp_norm.len() - 1]))
            }),
            "[{}] Failed on {}: Expected line matching '{}' in output.\nSTDOUT:\n{}\nSTDERR:\n{}",
            engine,
            path.display(),
            exp,
            stdout,
            stderr
        );
    }

    for exp_err in &expected_err {
        let exp_norm = exp_err.replace('\\', "/");
        assert!(
            stderr
                .lines()
                .any(|l| l.replace('\\', "/").contains(&exp_norm)),
            "[{engine}] Failed on {}: Expected stderr containing '{exp_err}'.\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}",
            path.display()
        );
    }

    if let Some(want_code) = expected_exit {
        assert_eq!(
            output.status.code(),
            Some(want_code),
            "[{engine}] Exit code mismatch on {}.\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}",
            path.display()
        );
    } else if expected_err.is_empty()
        && !expected
            .iter()
            .any(|e| e.contains("Error") || e.contains("error") || e.starts_with("[at "))
    {
        assert!(
            output.status.success(),
            "[{engine}] Unexpected non-zero exit ({:?}) on {}.\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}",
            output.status.code(),
            path.display()
        );
    }

    // Cleanup bytecode and exe
    if engine == "vm" {
        let _ = fs::remove_file(path.with_extension("ifab"));
    } else if engine == "build" {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("test_bin");
        let exe_name = if cfg!(windows) {
            format!("{stem}_test_bin.exe")
        } else {
            format!("{stem}_test_bin")
        };
        let _ = fs::remove_file(path.parent().unwrap().join(exe_name));
    }

    let program_stdout = if engine == "vm" {
        extract_vm_program_stdout(&stdout)
    } else {
        extract_build_program_stdout(&stdout)
    };

    Some(EngineResult {
        engine: engine.to_string(),
        success: output.status.success(),
        exit_code: output.status.code(),
        compile_error: false,
        program_stdout,
        program_stderr: stderr,
    })
}

fn compare_engine_results(path: &Path, results: &[EngineResult]) {
    if results.len() < 2 {
        return;
    }
    let baseline = &results[0];
    for other in &results[1..] {
        assert_eq!(
            baseline.success,
            other.success,
            "Differential exit status mismatch on {}: {} (success={}) vs {} (success={})",
            path.display(),
            baseline.engine,
            baseline.success,
            other.engine,
            other.success
        );
        assert_eq!(
            baseline.exit_code,
            other.exit_code,
            "Differential exit code mismatch on {}: {} ({:?}) vs {} ({:?})",
            path.display(),
            baseline.engine,
            baseline.exit_code,
            other.engine,
            other.exit_code
        );
        assert_eq!(
            baseline.compile_error,
            other.compile_error,
            "Differential compile-error mismatch on {}: {} vs {}",
            path.display(),
            baseline.engine,
            other.engine
        );
        if baseline.success && other.success {
            assert_eq!(
                baseline.program_stdout,
                other.program_stdout,
                "Differential stdout mismatch on {} between {} and {}",
                path.display(),
                baseline.engine,
                other.engine
            );
        } else if !baseline.success && !other.success {
            assert_eq!(
                baseline.program_stderr.is_empty(),
                other.program_stderr.is_empty(),
                "Differential stderr presence mismatch on {} between {} and {}",
                path.display(),
                baseline.engine,
                other.engine
            );
        }
    }
}

fn discover_and_run(dir: &str, engines: Vec<&str>) {
    // Navigate to workspace root from crates/ifa-cli
    let base_path = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap())
        .parent()
        .unwrap() // goes to 'crates'
        .parent()
        .unwrap() // goes to 'ifa_lang'
        .to_path_buf();

    let base_path = base_path.join("tests").join("conformance").join(dir);
    assert!(
        base_path.exists(),
        "conformance directory missing: {}",
        base_path.display()
    );
    let entries = fs::read_dir(base_path).unwrap();
    for entry in entries {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("ifa") {
            println!("Running file: {}", path.display());
            let mut results = Vec::new();
            for engine in &engines {
                println!("  Engine: {}", engine);
                if let Some(res) = run_test_file(&path, engine) {
                    results.push(res);
                }
            }
            compare_engine_results(&path, &results);
        }
    }
}

#[test]
fn test_conformance_shared() {
    // Shared tests MUST pass on both the VM and AOT Transpiler
    discover_and_run("shared", vec!["vm", "build"]);
}

#[test]
fn test_tier1_vm() {
    discover_and_run("vm", vec!["vm"]);
}

#[test]
#[ignore = "slow + requires transpiler Tier-A parity (top-level pada, closures, indexing)"]
fn test_tier1_vm_differential_build() {
    discover_and_run("vm", vec!["vm", "build"]);
}
