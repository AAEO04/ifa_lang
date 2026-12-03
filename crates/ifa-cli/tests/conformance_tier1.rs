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

fn run_test_file(path: &Path, engine: &str) {
    let content = fs::read_to_string(path).unwrap();
    let expected = parse_expected(&content);
    if expected.is_empty() {
        return; // Skip files without an expect header
    }

    let bin = get_ifa_binary();
    let mut cmd = Command::new(&bin);
    cmd.env("RUST_LOG", "error");

    match engine {
        "ast" => {
            cmd.arg("run").arg(path);
        }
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
                let stdout = String::from_utf8_lossy(&compile_output.stdout).trim().to_string();
                let stderr = String::from_utf8_lossy(&compile_output.stderr).trim().to_string();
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
                    return; // Test successfully produced the expected compile-time error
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
            // Transpile and build native binary
            let exe_name = if cfg!(windows) {
                "test_bin.exe"
            } else {
                "test_bin"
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

    // Cleanup bytecode and exe
    if engine == "vm" {
        let _ = fs::remove_file(path.with_extension("ifab"));
    } else if engine == "build" {
        let exe_name = if cfg!(windows) {
            "test_bin.exe"
        } else {
            "test_bin"
        };
        let _ = fs::remove_file(path.parent().unwrap().join(exe_name));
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
    if !base_path.exists() {
        return;
    }
    let entries = fs::read_dir(base_path).unwrap();
    for entry in entries {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("ifa") {
            println!("Running file: {}", path.display());
            for engine in &engines {
                println!("  Engine: {}", engine);
                run_test_file(&path, engine);
            }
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
