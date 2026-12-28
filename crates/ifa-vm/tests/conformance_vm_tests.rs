#![cfg(feature = "std")]

use std::fs;
use std::path::{Path, PathBuf};

use ifa_types::IfaValue;
use ifa_vm::compiler::Compiler;
use ifa_vm::native::OduRegistry;
use ifa_vm::parser::parse;
use ifa_vm::vm::IfaVM;

/// Registry granting read access to `dir`, for tests that import modules.
///
/// `IfaVM::new()` attaches no policy, and effectful bytecode is refused
/// without one; module imports are effectful.
fn module_registry(dir: &Path) -> Box<dyn OduRegistry> {
    let mut registry = ifa_std::vm_registry::StdRegistry::new();
    let mut caps = ifa_types::capability::CapabilitySet::new();
    caps.grant(ifa_types::capability::Ofun::ReadFiles {
        root: dir.to_path_buf(),
    });
    caps.grant(ifa_types::capability::Ofun::Stdio);
    registry.set_capabilities(caps);
    Box::new(registry)
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("crates/ifa-vm should have two parents")
        .to_path_buf()
}

fn parse_expectations(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("# expect:") {
            out.push(rest.trim().to_string());
        } else if !trimmed.starts_with('#') {
            break;
        }
    }
    out
}

fn parse_expectation(source: &str) -> Option<String> {
    parse_expectations(source).into_iter().next()
}

fn parse_expected_value(raw: &str) -> IfaValue {
    let s = raw.trim();
    if s == "ofo" || s.eq_ignore_ascii_case("null") {
        return IfaValue::null();
    }
    if s == "otito" || s.eq_ignore_ascii_case("true") {
        return IfaValue::bool(true);
    }
    if s == "eke" || s.eq_ignore_ascii_case("false") {
        return IfaValue::bool(false);
    }
    if let Some(stripped) = s.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
        return IfaValue::str(stripped);
    }
    if let Ok(i) = s.parse::<i64>() {
        return IfaValue::Int(i);
    }
    if let Ok(f) = s.parse::<f64>() {
        return IfaValue::Float(f);
    }
    IfaValue::str(s)
}

fn collect_ifa_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).expect("read_dir failed") {
        let entry = entry.expect("dir entry failed");
        let path = entry.path();
        if path.is_dir() {
            files.extend(collect_ifa_files(&path));
        } else if path.extension().and_then(|e| e.to_str()) == Some("ifa") {
            files.push(path);
        }
    }
    files.sort();
    files
}

#[test]
fn conformance_vm_defined_programs() {
    let root = repo_root();
    let dir = root.join("tests").join("conformance").join("vm");

    let files = collect_ifa_files(&dir);
    assert!(
        !files.is_empty(),
        "no conformance programs found under {}",
        dir.display()
    );

    for path in files {
        let fname = path.file_name().and_then(|n| n.to_str());
        if fname == Some("import_helper.ifa") {
            continue;
        }
        let source = fs::read_to_string(&path).expect("failed to read .ifa");
        let expectations = parse_expectations(&source);
        if expectations.len() > 1 {
            // Multi-line `# expect:` fixtures assert on stdout via `ifa test` / `conformance_tier1`,
            // rather than a single VM return value.
            continue;
        }
        let expect = match expectations.into_iter().next() {
            Some(e) => e,
            None => {
                panic!(
                    "conformance fixture {} is missing `# expect:` header",
                    path.display()
                );
            }
        };

        let program = parse(&source).unwrap_or_else(|e| {
            panic!("parse failed for {}: {e}", path.display());
        });
        let relative_path = path.strip_prefix(&root).unwrap_or(&path);
        let normalized_path = relative_path.to_string_lossy().replace('\\', "/");

        let baba = ifa_babalawo::check_program(&program, &normalized_path);
        if baba.has_errors() {
            let locs: Vec<String> = baba
                .diagnostics
                .iter()
                .filter(|d| d.severity == ifa_babalawo::Severity::Error)
                .map(|d| format!("[at {}:{}]", d.error.file.replace('\\', "/"), d.error.line))
                .collect();
            if expect.starts_with("[at") && locs.iter().any(|l| l.contains(&expect)) {
                continue;
            }
            panic!("babalawo failed for {}: {}", path.display(), baba.format());
        }

        let compiler = Compiler::new(&normalized_path);
        let bytecode = compiler.compile(&program).unwrap_or_else(|e| {
            panic!("compile failed for {}: {e}", path.display());
        });

        let mut registry = ifa_std::vm_registry::StdRegistry::new();
        let mut caps = ifa_types::capability::CapabilitySet::new();
        caps.grant(ifa_types::capability::Ofun::ReadFiles {
            root: std::path::PathBuf::from("/"),
        });
        caps.grant(ifa_types::capability::Ofun::Stdio);
        registry.set_capabilities(caps);

        let mut vm = IfaVM::with_file(&path).with_registry(Box::new(registry));
        match vm.execute_to_completion(&bytecode) {
            Ok(got) => {
                let expected_value = parse_expected_value(&expect);
                assert_eq!(got, expected_value, "wrong result for {}", path.display());
            }
            Err(err) => {
                let err_str = err.to_string().replace('\\', "/");
                if expect.starts_with("[at") {
                    assert!(
                        err_str.contains(&expect),
                        "Expected error to contain '{}' for {}, but got '{}'",
                        expect,
                        path.display(),
                        err_str
                    );
                } else {
                    panic!(
                        "vm error for {}: {err} (code={:?})",
                        path.display(),
                        err.error_code()
                    );
                }
            }
        }
    }
}

#[test]
fn conformance_vm_errors_are_catchable() {
    // Sanity: the VM recovery mechanism should catch runtime errors raised inside gbiyanju
    // and allow deterministic "error becomes value" behavior at source level.
    let source = r#"
    # expect: 1
    gbiyanju {
        ayanmo x = 1 / 0;
        pada 0;
    } gba (e) {
        pada 1;
    }
    "#;

    let expect = parse_expectation(source).unwrap();
    let expected_value = parse_expected_value(&expect);

    let program = parse(source).expect("parse failed");
    let compiler = Compiler::new("conformance_vm_errors_are_catchable");
    let bytecode = compiler.compile(&program).expect("compile failed");
    let mut vm = IfaVM::new();
    let got = vm.execute(&bytecode).expect("vm failed");
    assert_eq!(got, expected_value);
}

#[test]
fn conformance_vm_catch_preserves_thrown_value() {
    let source = r#"
    # expect: "boom"
    gbiyanju {
        ta "boom";
        pada "nope";
    } gba (e) {
        pada e;
    }
    "#;

    let expect = parse_expectation(source).unwrap();
    let expected_value = parse_expected_value(&expect);

    let program = parse(source).expect("parse failed");
    let compiler = Compiler::new("conformance_vm_catch_preserves_thrown_value");
    let bytecode = compiler.compile(&program).expect("compile failed");
    let mut vm = IfaVM::new();
    let got = vm.execute(&bytecode).expect("vm failed");
    assert_eq!(got, expected_value);
}

#[test]
fn conformance_vm_tailcall_emits_and_executes() {
    // This test verifies both emission (compiler) and execution (VM does not panic on TailCall).
    let source = r#"
    ese g(x) { pada x + 1; }
    ese f(x) { pada g(x); }
    pada f(41);
    "#;

    let program = parse(source).expect("parse failed");
    let compiler = Compiler::new("conformance_vm_tailcall_emits_and_executes");
    let bytecode = compiler.compile(&program).expect("compile failed");

    // Emission check
    assert!(
        bytecode.code.contains(&(ifa_vm::OpCode::TailCall as u8)),
        "expected TailCall opcode byte to be present"
    );

    // Execution check
    let mut vm = IfaVM::new();
    let got = vm.execute(&bytecode).expect("vm failed");
    assert_eq!(got, IfaValue::Int(42));
}

#[test]
fn conformance_vm_repl_globals_persist_across_executes() {
    // VM REPL contract: globals persist across REPL submissions in a single session.
    let source1 = r#"
    ayanmo x = 3;
    "#;
    let source2 = r#"
    pada x + 1;
    "#;

    let program1 = parse(source1).expect("parse failed");
    let program2 = parse(source2).expect("parse failed");
    let compiler = Compiler::new("conformance_vm_repl_globals_persist_across_executes");
    let bytecode1 = compiler.compile(&program1).expect("compile failed");
    let compiler2 = Compiler::new("conformance_vm_repl_globals_persist_across_executes");
    let bytecode2 = compiler2.compile(&program2).expect("compile failed");

    let mut vm = IfaVM::new();
    let _ = vm.execute(&bytecode1).expect("vm failed");
    let got = vm.execute(&bytecode2).expect("vm failed");
    assert_eq!(got, IfaValue::Int(4));
}

#[test]
fn conformance_vm_closure_captures_outer() {
    let source = r#"
    ese make_adder(x) {
        ese add(y) { pada x + y; }
        pada add;
    }

    ayanmo f = make_adder(5);
    pada f(3);
    "#;

    let program = parse(source).expect("parse failed");
    let compiler = Compiler::new("conformance_vm_closure_captures_outer");
    let bytecode = compiler.compile(&program).expect("compile failed");
    let mut vm = IfaVM::new();
    let got = vm.execute(&bytecode).expect("vm failed");
    assert_eq!(got, IfaValue::Int(8));
}

#[test]
fn conformance_vm_match_compiles_and_executes() {
    let source = r#"
    # expect: 20
    ayanmo x = 2;
    ayanmo out = 0;
    yàn(x) {
        1 => { out = 10; }
        2 => { out = 20; }
        _ => { out = 30; }
    }
    pada out;
    "#;

    let expect = parse_expectation(source).unwrap();
    let expected_value = parse_expected_value(&expect);

    let program = parse(source).expect("parse failed");
    let compiler = Compiler::new("conformance_vm_match_compiles_and_executes");
    let bytecode = compiler.compile(&program).expect("compile failed");
    let mut vm = IfaVM::new();
    let got = vm.execute(&bytecode).expect("vm failed");
    assert_eq!(got, expected_value);
}

#[test]
fn conformance_vm_return_from_catch_still_runs_finally() {
    let source = r#"
    ayanmo y = 0;
    ese f() {
        gbiyanju {
            ayanmo _boom = 1 / 0;
        } gba (e) {
            pada 1;
        } nipari {
            y = 2;
        }
    }
    ayanmo _r = f();
    pada y;
    "#;

    let program = parse(source).expect("parse failed");
    let compiler = Compiler::new("conformance_vm_return_from_catch_still_runs_finally");
    let bytecode = compiler.compile(&program).expect("compile failed");
    let mut vm = IfaVM::new();
    let got = vm.execute(&bytecode).expect("vm failed");
    assert_eq!(got, IfaValue::Int(2));
}

#[test]
fn conformance_vm_top_level_return_in_try_finally_halts_cleanly() {
    let source = r#"
    ayanmo x = 0;
    gbiyanju {
        pada 42;
    } gba (e) {
        x = 99;
    } nipari {
        x = 7;
    }
    "#;

    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("top_level_return_in_try_finally")
        .compile(&program)
        .expect("compile failed");
    let mut vm = IfaVM::new();
    let got = vm.execute(&bytecode).expect("vm failed");
    assert_eq!(got, IfaValue::Int(42));
    assert_eq!(vm.get_global("x"), Some(&IfaValue::Int(7)));
}

#[test]
fn conformance_vm_nested_finally_runs_outermost_before_return_completes() {
    let source = r#"
    ayanmo y = 0;
    ese f() {
        gbiyanju {
            gbiyanju {
                ayanmo _boom = 1 / 0;
            } gba (e) {
                pada 7;
            } nipari {
                y = 1;
            }
        } gba (outer) {
            pada 9;
        } nipari {
            y = 2;
        }
    }
    ayanmo _r = f();
    pada y;
    "#;

    let program = parse(source).expect("parse failed");
    let compiler =
        Compiler::new("conformance_vm_nested_finally_runs_outermost_before_return_completes");
    let bytecode = compiler.compile(&program).expect("compile failed");
    let mut vm = IfaVM::new();
    let got = vm.execute(&bytecode).expect("vm failed");
    assert_eq!(got, IfaValue::Int(2));
}

#[test]
fn conformance_vm_return_from_try_without_finally_does_not_leak_recovery_frame() {
    let source = r#"
    ayanmo caught = 0;
    ese f() {
        gbiyanju {
            pada 1;
        } gba (e) {
            caught = 1;
        }
        pada 0;
    }
    ayanmo _r = f();
    ta "boom";
    "#;

    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("return_from_try_no_finally")
        .compile(&program)
        .expect("compile failed");
    let mut vm = IfaVM::new();
    let err = vm
        .execute(&bytecode)
        .expect_err("ta 'boom' must fail uncaught");
    assert!(err.to_string().contains("boom"), "unexpected error: {err}");
    assert_eq!(vm.get_global("caught"), Some(&IfaValue::Int(0)));
}

#[test]
fn conformance_vm_break_and_continue_from_try_in_loop_clean_locals_and_frames() {
    let source = r#"
    ayanmo fin_count = 0;
    ayanmo caught = 0;
    ayanmo sum = 0;
    ayanmo i = 0;
    nigbati (i < 4) {
        i = i + 1;
        ayanmo outer_local = 10;
        gbiyanju {
            ayanmo inner_local = 5;
            ti (i == 2) {
                continue;
            }
            ti (i == 4) {
                break;
            }
            sum = sum + outer_local + inner_local;
        } gba (e) {
            caught = caught + 1;
        } nipari {
            fin_count = fin_count + 1;
        }
    }
    ta "after_loop_boom";
    "#;

    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("loop_break_continue_try")
        .compile(&program)
        .expect("compile failed");
    let mut vm = IfaVM::new();
    let err = vm
        .execute(&bytecode)
        .expect_err("ta after loop must not be swallowed");
    assert!(err.to_string().contains("after_loop_boom"));
    assert_eq!(vm.get_global("caught"), Some(&IfaValue::Int(0)));
    // Iterations 1 (normal), 2 (continue), 3 (normal), 4 (break) -> 4 finally executions
    assert_eq!(vm.get_global("fin_count"), Some(&IfaValue::Int(4)));
    // Iterations 1 and 3 each add 10 + 5 = 15 -> 30
    assert_eq!(vm.get_global("sum"), Some(&IfaValue::Int(30)));
}

#[test]
fn conformance_vm_throw_in_try_with_finally_runs_catch_then_finally_once() {
    // Covers Bug A (ta skipping catch when nipari exists) and Bug #6 (sentinel leak after catch).
    let source = r#"
    ayanmo trace = 0;
    gbiyanju {
        ta "boom";
    } gba (e) {
        trace = trace * 10 + 1;
    } nipari {
        trace = trace * 10 + 2;
    }
    ta "second_boom";
    "#;

    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("throw_in_try_with_finally")
        .compile(&program)
        .expect("compile failed");
    let mut vm = IfaVM::new();
    let err = vm
        .execute(&bytecode)
        .expect_err("second_boom must fail uncaught");
    assert!(err.to_string().contains("second_boom"));
    // Catch (1) then Finally (2) once -> 12 (not 122 from leaked sentinel!)
    assert_eq!(vm.get_global("trace"), Some(&IfaValue::Int(12)));
}

#[test]
fn conformance_vm_inner_return_does_not_hijack_outer_finally() {
    // Covers Bug B: inner() returning inside outer()'s try/nipari.
    let source = r#"
    ayanmo trace = 0;
    ese inner() {
        trace = trace * 10 + 1;
        pada 42;
    }
    ese outer() {
        gbiyanju {
            ayanmo v = inner();
            trace = trace * 10 + 2;
            pada v;
        } gba (e) {
            trace = trace * 10 + 9;
        } nipari {
            trace = trace * 10 + 3;
        }
    }
    ayanmo res = outer();
    pada res * 1000 + trace;
    "#;

    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("inner_return_outer_finally")
        .compile(&program)
        .expect("compile failed");
    let mut vm = IfaVM::new();
    let got = vm.execute(&bytecode).expect("vm failed");
    // res = 42, trace = 1 (inner) -> 2 (after inner) -> 3 (outer finally once) = 123
    assert_eq!(got, IfaValue::Int(42123));
}

#[test]
fn conformance_vm_finally_calling_fn_with_own_try_finally_preserves_pending_return() {
    // Covers Bug C: f() returns 1 in try; its finally calls g() which has its own try/finally return.
    let source = r#"
    ayanmo log = 0;
    ese g() {
        gbiyanju {
            pada 99;
        } gba (e) {
            pada 88;
        } nipari {
            log = log * 10 + 2;
        }
    }
    ese f() {
        gbiyanju {
            pada 1;
        } gba (e) {
            pada 0;
        } nipari {
            log = log * 10 + 1;
            ayanmo _x = g();
            log = log * 10 + 3;
        }
        pada 3;
    }
    ayanmo r = f();
    pada r * 1000 + log;
    "#;

    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("nested_call_in_finally")
        .compile(&program)
        .expect("compile failed");
    let mut vm = IfaVM::new();
    let got = vm.execute(&bytecode).expect("vm failed");
    // r must remain 1 (not fall through to 3), log = 123
    assert_eq!(got, IfaValue::Int(1123));
}

#[test]
fn conformance_vm_tail_call_in_try_does_not_leak_recovery_frame() {
    // Covers Bug D: `pada g();` inside try must not TCO-bypass TryEnd.
    let source = r#"
    ayanmo caught = 0;
    ese g() {
        pada 7;
    }
    ese f() {
        gbiyanju {
            pada g();
        } gba (e) {
            caught = 1;
            pada 0;
        }
    }
    ayanmo r = f();
    ta "uncaught_after_tco";
    "#;

    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("tco_in_try")
        .compile(&program)
        .expect("compile failed");
    let mut vm = IfaVM::new();
    let err = vm
        .execute(&bytecode)
        .expect_err("ta after f() must not be swallowed");
    assert!(err.to_string().contains("uncaught_after_tco"));
    assert_eq!(vm.get_global("caught"), Some(&IfaValue::Int(0)));
}

#[test]
fn conformance_vm_defer_runs_on_both_early_return_and_fallthrough() {
    // Covers Bug E: compiling an early return must not clear deferred cleanups for fallthrough.
    let source = r#"
    ayanmo count = 0;
    ese f(early) {
        defer {
            count = count + 1;
        }
        ti (early) {
            pada 10;
        }
        pada 20;
    }
    ese h(early) {
        defer {
            count = count + 10;
        }
        ti (early) {
            pada 1;
        }
        ayanmo _tail = 2;
    }
    ayanmo a = f(otito);
    ayanmo b = f(iro);
    h(otito);
    h(iro);
    pada count;
    "#;

    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("defer_early_and_fallthrough")
        .compile(&program)
        .expect("compile failed");
    let mut vm = IfaVM::new();
    let got = vm.execute(&bytecode).expect("vm failed");
    // f(true): +1, f(false): +1, h(true): +10, h(false) fallthrough: +10 => 22
    assert_eq!(got, IfaValue::Int(22));
}

#[test]
fn conformance_vm_throw_inside_finally_supersedes_pending_return() {
    let source = r#"
    ese f() {
        gbiyanju {
            gbiyanju {
                pada 1;
            } gba (inner_e) {
                pada 2;
            } nipari {
                ta "from_finally";
            }
        } gba (outer_e) {
            pada 77;
        }
    }
    pada f();
    "#;

    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("throw_in_finally_supersedes_return")
        .compile(&program)
        .expect("compile failed");
    let mut vm = IfaVM::new();
    let got = vm.execute(&bytecode).expect("vm failed");
    assert_eq!(got, IfaValue::Int(77));
}

#[test]
fn conformance_vm_return_inside_abnormal_finally_cleans_pending_finally() {
    let source = r#"
    ese f() {
        gbiyanju {
            pada 1;
        } gba (e) {
            pada 0;
        } nipari {
            pada 99;
        }
    }
    pada f();
    "#;
    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("return_inside_abnormal_finally")
        .compile(&program)
        .expect("compile failed");
    let mut vm = IfaVM::new();
    let got = vm.execute(&bytecode).expect("vm failed");
    assert_eq!(got, IfaValue::Int(99));
    assert!(vm.ctx.pending_finally.is_empty());
    assert!(vm.ctx.recovery_stack.is_empty());
}

#[test]
fn conformance_vm_return_inside_defer_compiles_and_runs_without_recursion() {
    let source = r#"
    ese f() {
        defer {
            pada 77;
        }
        pada 10;
    }
    pada f();
    "#;
    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("return_inside_defer")
        .compile(&program)
        .expect("compile failed");
    let mut vm = IfaVM::new();
    let got = vm.execute(&bytecode).expect("vm failed");
    assert_eq!(got, IfaValue::Int(77));
    assert!(vm.ctx.pending_finally.is_empty());
    assert!(vm.ctx.recovery_stack.is_empty());
}

#[test]
fn conformance_vm_top_level_return_call_halts_without_fallthrough() {
    let source = r#"
    ayanmo ran_after = 0;
    ese helper(x) { pada x + 1; }
    ti (otito) {
        pada helper(41);
    }
    ran_after = 1;
    "#;
    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("top_level_return_call")
        .compile(&program)
        .expect("compile failed");
    let mut vm = IfaVM::new();
    let got = vm.execute(&bytecode).expect("vm failed");
    assert_eq!(got, IfaValue::Int(42));
    assert_eq!(vm.get_global("ran_after"), Some(&IfaValue::Int(0)));
    assert!(vm.ctx.stack.is_empty());
}

#[test]
fn conformance_vm_propagate_error_unwraps_ok_and_throws_err() {
    let mut ok_vm = IfaVM::new();
    ok_vm.set_global("okv", IfaValue::ire(IfaValue::Int(41)));
    let mut ok_bytecode =
        ifa_vm::bytecode::Bytecode::new("conformance_vm_propagate_error_unwraps_ok");
    ok_bytecode.strings.push("okv".to_string());
    ok_bytecode.code = vec![
        ifa_vm::OpCode::LoadGlobal as u8,
        0,
        0,
        ifa_vm::OpCode::PropagateError as u8,
        ifa_vm::OpCode::Return as u8,
    ];
    let ok_got = ok_vm.execute(&ok_bytecode).expect("vm failed");
    assert_eq!(ok_got, IfaValue::Int(41));

    let mut err_vm = IfaVM::new();
    err_vm.set_global("failv", IfaValue::ibi(IfaValue::str("boom")));
    let mut err_bytecode =
        ifa_vm::bytecode::Bytecode::new("conformance_vm_propagate_error_throws_err");
    err_bytecode.strings.push("failv".to_string());
    err_bytecode.code = vec![
        ifa_vm::OpCode::TryBegin as u8,
        10,
        0,
        0,
        0,
        ifa_vm::OpCode::LoadGlobal as u8,
        0,
        0,
        ifa_vm::OpCode::PropagateError as u8,
        ifa_vm::OpCode::TryEnd as u8,
        ifa_vm::OpCode::PushInt as u8,
        7,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        ifa_vm::OpCode::Return as u8,
    ];
    let err_got = err_vm.execute(&err_bytecode).expect("vm failed");
    assert_eq!(err_got, IfaValue::Int(7));
}

#[test]
fn conformance_vm_import_executes_module() {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    let root = std::env::temp_dir().join(format!(
        "ifa_vm_import_{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis()
    ));
    fs::create_dir_all(&root).unwrap();

    let module_path = root.join("a.ifa");
    let main_path = root.join("main.ifa");

    fs::write(
        &module_path,
        r#"
        fi ese foo(x) { pada x + 1; }
        "#,
    )
    .unwrap();

    fs::write(
        &main_path,
        r#"
        iba a;
        pada a.foo(2);
        "#,
    )
    .unwrap();

    let source = fs::read_to_string(&main_path).unwrap();
    let program = parse(&source).expect("parse failed");
    let compiler = Compiler::new(main_path.to_string_lossy().as_ref());
    let bytecode = compiler.compile(&program).expect("compile failed");

    let mut vm = IfaVM::with_file(&main_path).with_registry(module_registry(&root));
    let got = vm.execute(&bytecode).expect("vm failed");
    assert_eq!(got, IfaValue::Int(3));
}

#[test]
fn conformance_vm_import_reloads_on_change() {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    let root = std::env::temp_dir().join(format!(
        "ifa_vm_import_reload_{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis()
    ));
    fs::create_dir_all(&root).unwrap();

    let module_path = root.join("a.ifa");
    let main_path = root.join("main.ifa");

    fs::write(
        &module_path,
        r#"
        fi ese foo() { pada 1; }
        "#,
    )
    .unwrap();

    fs::write(
        &main_path,
        r#"
        iba a;
        pada a.foo();
        "#,
    )
    .unwrap();

    let source = fs::read_to_string(&main_path).unwrap();
    let program = parse(&source).expect("parse failed");
    let compiler = Compiler::new(main_path.to_string_lossy().as_ref());
    let bytecode = compiler.compile(&program).expect("compile failed");

    let mut vm = IfaVM::with_file(&main_path).with_registry(module_registry(&root));
    let got1 = vm.execute(&bytecode).expect("vm failed");
    assert_eq!(got1, IfaValue::Int(1));

    fs::write(
        &module_path,
        r#"
        fi ese foo() { pada 2; }
        "#,
    )
    .unwrap();

    let got2 = vm.execute(&bytecode).expect("vm failed");
    assert_eq!(got2, IfaValue::Int(2));
}

#[test]
fn conformance_vm_ori_limit_triggers_warning() {
    // This test ensures that the `#ori` directive compiles, sets the VM state,
    // and correctly executes a block that would trigger the profiler's warning.
    let source = r#"
    #ori 1;
    ayanmo x = 0;
    nigbati (x < 100000) {
        x = x + 1;
    }
    pada x;
    "#;

    let program = parse(source).expect("parse failed");
    let compiler = Compiler::new("conformance_vm_ori_limit_triggers_warning");
    let bytecode = compiler.compile(&program).expect("compile failed");

    // Emission check
    assert!(
        bytecode.code.contains(&(ifa_vm::OpCode::SetOriLimit as u8)),
        "expected SetOriLimit opcode byte to be present"
    );

    let mut vm = IfaVM::new();
    let got = vm.execute(&bytecode).expect("vm failed");
    assert_eq!(got, IfaValue::Int(100000));
}

#[test]
fn conformance_vm_fuel_budget_halts_infinite_loop() {
    let source = r#"
    ayanmo x = 0;
    nigba (otito) {
        x = x + 1;
    }
    pada x;
    "#;

    let program = parse(source).expect("parse failed");
    let compiler = Compiler::new("conformance_vm_fuel_budget_halts_infinite_loop");
    let bytecode = compiler.compile(&program).expect("compile failed");

    let mut vm = IfaVM::new().with_fuel(250);
    let err = vm
        .execute(&bytecode)
        .expect_err("infinite loop should exhaust fuel");
    let err_msg = err.to_string();
    assert!(
        err_msg.contains("Ẹbọ fuel exhausted (budget: 250, spent: 250)"),
        "expected FuelExhausted(250, 250), got: {err_msg}"
    );
}

#[test]
fn conformance_vm_deterministic_tick_scheduling() {
    let source = r#"
    ayanmo log = [];
    daro ese worker(tag) {
        ayanmo i = 0;
        nigba (i < 3) {
            log.fikun(tag);
            i = i + 1;
        }
        pada tag;
    }
    ayanmo a = worker("A");
    ayanmo b = worker("B");
    ayanmo ra = reti a;
    ayanmo rb = reti b;
    pada [ra, rb, log];
    "#;

    let program = parse(source).expect("parse failed");
    let compiler = Compiler::new("conformance_vm_deterministic_tick_scheduling");
    let bytecode = compiler.compile(&program).expect("compile failed");

    let mut runs = Vec::new();
    for _ in 0..3 {
        let mut vm = IfaVM::new().with_task_quantum(5);
        let got = vm.execute_to_completion(&bytecode).expect("vm failed");
        runs.push(got);
    }

    assert_eq!(runs[0], runs[1]);
    assert_eq!(runs[1], runs[2]);
}

#[test]
fn conformance_vm_witness_record_and_replay_verifies_chain_head() {
    let source = r#"
    ayanmo r1 = Owonrin.yan_laarin(1, 100000);
    ayanmo r2 = Owonrin.yan_laarin(1, 100000);
    pada [r1, r2, r1 + r2];
    "#;

    let program = parse(source).expect("parse failed");
    let compiler = Compiler::new("conformance_vm_witness_record_and_replay");
    let bytecode = compiler.compile(&program).expect("compile failed");

    let mut registry = ifa_std::vm_registry::StdRegistry::new();
    let mut caps = ifa_types::capability::CapabilitySet::new();
    caps.grant(ifa_types::capability::Ofun::Random);
    registry.set_capabilities(caps);

    // 1. Record run with real RNG host calls
    let mut record_vm = IfaVM::new()
        .with_registry(Box::new(registry))
        .with_witness_record(&bytecode);
    let recorded_val = record_vm
        .execute_to_completion(&bytecode)
        .expect("record run failed");
    let recorded_log = record_vm
        .witness_log()
        .expect("witness log missing")
        .clone();
    assert_eq!(recorded_log.events.len(), 2);

    // 2. Replay run with NO registry attached (host I/O completely disabled)
    let replay_seed = ifa_vm::witness::WitnessLog::replay(
        recorded_log.bytecode_hash,
        recorded_log.events.clone(),
    );
    let mut replay_vm = IfaVM::new().with_witness_replay(replay_seed);
    let replayed_val = replay_vm
        .execute_to_completion(&bytecode)
        .expect("replay run failed without host registry");
    let replayed_log = replay_vm.witness_log().expect("replay log missing");

    assert_eq!(replayed_val, recorded_val);
    assert!(replayed_log.verify_head(&recorded_log.chain_head));
}

#[test]
fn conformance_vm_runtime_taboo_blocks_forbidden_sequence() {
    let source = r#"
    taboo: Irosu -> Owonrin;
    Irosu.fo("first");
    ayanmo r = Owonrin.yan_laarin(1, 10);
    pada r;
    "#;

    let program = parse(source).expect("parse failed");
    let compiler = Compiler::new("conformance_vm_runtime_taboo");
    let bytecode = compiler.compile(&program).expect("compile failed");
    assert!(!bytecode.taboos.is_empty(), "expected compiled taboo pair");

    let mut registry = ifa_std::vm_registry::StdRegistry::new();
    let mut caps = ifa_types::capability::CapabilitySet::new();
    caps.grant(ifa_types::capability::Ofun::Stdio);
    caps.grant(ifa_types::capability::Ofun::Random);
    registry.set_capabilities(caps);

    let mut vm = IfaVM::new().with_registry(Box::new(registry));
    let err = vm
        .execute_to_completion(&bytecode)
        .expect_err("Owonrin after Irosu must be blocked by runtime taboo");
    assert!(
        err.to_string().contains("runtime taboo"),
        "expected runtime taboo error, got: {err}"
    );
}

#[test]
fn conformance_vm_iranti_memoizes_pure_calls() {
    let source = r#"
    iranti ese fib(n) {
        ti n <= 1 { pada n; }
        pada fib(n - 1) + fib(n - 2);
    }
    pada fib(30);
    "#;
    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("iranti_fib")
        .compile(&program)
        .expect("compile failed");
    assert!(!bytecode.memo_fns.is_empty(), "expected memo_fns entry");

    let mut vm = IfaVM::new();
    let result = vm.execute_to_completion(&bytecode).expect("fib(30) failed");
    assert_eq!(result, IfaValue::int(832040));
    assert!(!vm.memo_cache.is_empty(), "expected populated memo_cache");
}

#[test]
fn conformance_vm_field_assignment_mutates_map() {
    let source = r#"
    ayanmo obj = { "x": 1, "nested": { "y": 10 } };
    obj.x = 42;
    obj.nested.y += 5;
    pada obj.x + obj.nested.y;
    "#;
    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("field_assign")
        .compile(&program)
        .expect("compile failed");

    let mut vm = IfaVM::new();
    let result = vm
        .execute_to_completion(&bytecode)
        .expect("field assignment failed");
    assert_eq!(result, IfaValue::int(57));
}

#[test]
fn conformance_vm_enum_and_destructuring_match() {
    let source = r#"
    iru Color {
        Red,
        Rgb(Int, Int, Int)
    }

    ayanmo c1 = Color.Red;
    ayanmo c2 = Color.Rgb(10, 20, 30);
    ayanmo pair = [3, 4];

    ayanmo score = 0;
    yàn (c1) {
        Color.Red => { score += 1; }
        _ => {}
    }
    yàn (c2) {
        Color.Rgb(r, g, b) ti r > 5 => { score += r + g + b; }
        _ => { score = -1; }
    }
    yàn (pair) {
        [a, b] => { score += a * b; }
        _ => {}
    }
    pada score;
    "#;
    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("enum_match")
        .compile(&program)
        .expect("compile failed");

    let mut vm = IfaVM::new();
    let result = vm
        .execute_to_completion(&bytecode)
        .expect("enum + destructuring match failed");
    assert_eq!(result, IfaValue::int(1 + 60 + 12));
}

#[test]
fn conformance_vm_rejects_removed_class_syntax() {
    assert!(
        parse("class Foo { }").is_err(),
        "class syntax must be removed"
    );
    assert!(
        parse("odu Foo { }").is_err(),
        "odu class syntax must be removed"
    );
}

#[test]
fn conformance_vm_oyeku_checkpoint_and_restore_in_memory_and_odustore() {
    // 1. In-memory Oyeku checkpoint & restore
    let mem_src = r#"
    ayanmo hp = 100;
    Oyeku.fipamo("slot1");
    hp = 15;
    Oyeku.pada_si("slot1");
    pada hp;
    "#;
    let program = parse(mem_src).expect("parse failed");
    let bytecode = Compiler::new("oyeku_mem")
        .compile(&program)
        .expect("compile failed");
    let mut vm = IfaVM::new().with_registry(Box::new(ifa_std::vm_registry::StdRegistry::new()));
    let val = vm
        .execute_to_completion(&bytecode)
        .expect("in-memory checkpoint failed");
    assert_eq!(val, IfaValue::int(100));

    // 2. Disk-backed Oyeku checkpoint & restore via ifa_infra::storage::OduStore
    let dir = std::env::temp_dir().join("ifa_oyeku_odustore_test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store_path = dir.join("checkpoints.ifas");
    let store_str = store_path.to_string_lossy().replace('\\', "/");

    let disk_src = format!(
        r#"
        ayanmo gold = 250;
        Oyeku.checkpoint("hero", "{store}");
        gold = 0;
        Oyeku.restore("hero", "{store}");
        pada gold;
        "#,
        store = store_str
    );
    let disk_prog = parse(&disk_src).expect("disk parse failed");
    let disk_bc = Compiler::new("oyeku_disk")
        .compile(&disk_prog)
        .expect("disk compile failed");
    let mut registry = ifa_std::vm_registry::StdRegistry::new();
    let mut caps = ifa_types::capability::CapabilitySet::new();
    caps.grant(ifa_types::capability::Ofun::ReadFiles { root: dir.clone() });
    caps.grant(ifa_types::capability::Ofun::WriteFiles { root: dir.clone() });
    registry.set_capabilities(caps);

    let mut disk_vm = IfaVM::new().with_registry(Box::new(registry));
    let disk_val = disk_vm
        .execute_to_completion(&disk_bc)
        .expect("OduStore checkpoint failed");
    assert_eq!(disk_val, IfaValue::int(250));
    let _ = std::fs::remove_dir_all(&dir);

    // 3. Top-level functions survive checkpoint/restore; post-checkpoint globals are cleared;
    //    unserializable runtime values fail loudly instead of being silently dropped.
    let fn_src = r#"
    ese add_one(x) { pada x + 1; }
    ayanmo score = 10;
    Oyeku.fipamo("s1");
    score = 99;
    Oyeku.pada_si("s1");
    pada add_one(score);
    "#;
    let fn_prog = parse(fn_src).expect("fn parse failed");
    let fn_bc = Compiler::new("oyeku_fn")
        .compile(&fn_prog)
        .expect("fn compile failed");
    let mut fn_vm = IfaVM::new().with_registry(Box::new(ifa_std::vm_registry::StdRegistry::new()));
    let fn_val = fn_vm
        .execute_to_completion(&fn_bc)
        .expect("fn checkpoint failed");
    assert_eq!(fn_val, IfaValue::int(11));

    let mut strict_vm = IfaVM::new();
    strict_vm.set_global("before", IfaValue::int(1));
    let snap = strict_vm.snapshot_state().expect("snapshot failed");
    strict_vm.set_global("after_only", IfaValue::int(2));
    strict_vm.restore_state(&snap).expect("restore failed");
    assert_eq!(
        strict_vm.get_global("before").cloned(),
        Some(IfaValue::int(1))
    );
    assert_eq!(strict_vm.get_global("after_only"), None);

    strict_vm.set_global("bad_handle", IfaValue::Break);
    let err = strict_vm
        .snapshot_state()
        .expect_err("expected unserializable global to fail");
    assert!(
        err.to_string().contains("bad_handle"),
        "unexpected error: {err}"
    );
}

#[test]
fn conformance_vm_ebo_epoch_unwinds_on_return_break_continue_and_throw() {
    let source = r#"
    ese ret_in_ebo() {
        ebo "ret" {
            pada 10;
        }
        pada 0;
    }

    ayanmo acc = ret_in_ebo();
    ayanmo i = 0;
    nigba (i < 4) {
        i += 1;
        ebo "loop" {
            ti i == 2 {
                tesiwaju;
            }
            ti i == 4 {
                da;
            }
            acc += i;
        }
    }

    gbiyanju {
        ebo "throw_ebo" {
            ta "boom";
        }
    } gba (e) {
        acc += 100;
    }

    pada acc;
    "#;
    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("ebo_exits")
        .compile(&program)
        .expect("compile failed");

    let mut vm = IfaVM::new();
    let result = vm
        .execute_to_completion(&bytecode)
        .expect("ebo exit paths failed");
    // 10 (ret) + 1 (i=1) + 3 (i=3) + 100 (catch) = 114
    assert_eq!(result, IfaValue::int(114));
    assert!(
        vm.ctx.epoch_stack.is_empty(),
        "epoch_stack leaked: {:?}",
        vm.ctx.epoch_stack
    );
    assert_eq!(vm.opon.memory_used(), 0);
}

#[test]
fn conformance_vm_ebo_and_finally_strict_lifo_order() {
    let source = r#"
    ayanmo trace = 0;
    ese inside_ebo() {
        ebo "outer" {
            gbiyanju {
                pada 42;
            } gba (_e) {
            } nipari {
                trace = trace * 10 + 1;
            }
        }
        pada 0;
    }
    ayanmo v = inside_ebo();
    gbiyanju {
        ebo "inner_ebo" {
            ta "err";
        }
    } gba (e) {
        trace = trace * 10 + 2;
    } nipari {
        trace = trace * 10 + 3;
    }
    pada [v, trace];
    "#;
    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("ebo_finally")
        .compile(&program)
        .expect("compile failed");

    let mut vm = IfaVM::new();
    let result = vm
        .execute_to_completion(&bytecode)
        .expect("ebo + finally failed");
    assert_eq!(
        result,
        IfaValue::list(vec![IfaValue::int(42), IfaValue::int(123)])
    );
    assert!(vm.ctx.epoch_stack.is_empty());
    assert_eq!(vm.opon.memory_used(), 0);
}

#[test]
fn conformance_vm_ebo_epoch_unwinds_on_uncaught_crash() {
    let source = r#"
    ebo "outer" {
        ebo "inner" {
            ta "fatal";
        }
    }
    "#;
    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("ebo_crash")
        .compile(&program)
        .expect("compile failed");

    let mut vm = IfaVM::new();
    let err = vm
        .execute_to_completion(&bytecode)
        .expect_err("expected uncaught throw");
    assert!(err.to_string().contains("fatal"), "unexpected error: {err}");
    assert!(
        vm.ctx.epoch_stack.is_empty(),
        "epoch_stack leaked after crash"
    );
    assert_eq!(vm.opon.memory_used(), 0);
}

#[test]
fn conformance_vm_interleaved_tasks_with_ebo_epochs_do_not_collide() {
    let source = r#"
    ayanmo log = [];
    daro ese worker(tag) {
        ebo tag {
            ayanmo i = 0;
            nigba (i < 3) {
                ebo "step" {
                    log.fikun(tag);
                }
                i += 1;
            }
        }
        pada tag;
    }
    ayanmo a = worker("A");
    ayanmo b = worker("B");
    ayanmo ra = reti a;
    ayanmo rb = reti b;
    pada [ra, rb, log];
    "#;
    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("ebo_tasks")
        .compile(&program)
        .expect("compile failed");

    let mut runs = Vec::new();
    for _ in 0..3 {
        let mut vm = IfaVM::new().with_task_quantum(2);
        let got = vm
            .execute_to_completion(&bytecode)
            .expect("interleaved epoch tasks failed");
        assert!(vm.ctx.epoch_stack.is_empty());
        assert_eq!(vm.opon.memory_used(), 0);
        runs.push(got);
    }
    assert_eq!(runs[0], runs[1]);
    assert_eq!(runs[1], runs[2]);
}

#[test]
fn conformance_vm_ptr_handle_and_bounds_and_second_class_rules() {
    use ifa_vm::bytecode::{Bytecode, OpCode};

    // 1. OpCode::Ref produces opaque Ptr(0, 0x4000_0000) and Load8 reads 0 for MMIO
    let mut bc_mmio = Bytecode::new("mmio_ptr");
    let mut code = vec![OpCode::Ref as u8];
    code.extend_from_slice(&0x4000_0000u32.to_le_bytes());
    code.push(OpCode::Load8 as u8);
    code.push(OpCode::Halt as u8);
    bc_mmio.code = code;

    let mut vm = IfaVM::new();
    let res = vm.execute_to_completion(&bc_mmio).expect("mmio ref failed");
    assert_eq!(res, IfaValue::int(0));

    // 2. Epoch-scoped Ptr allocation, Load8, arithmetic, OOB, Int laundering, and stale deref
    let mut vm2 = IfaVM::new();
    let epoch_id = vm2.opon.begin_epoch_id("ptr_test").unwrap();
    vm2.ctx.epoch_stack.push(epoch_id);
    let p0 = vm2.opon_alloc_ptr(IfaValue::int(42)).unwrap();
    let p1 = vm2.opon_alloc_ptr(IfaValue::int(99)).unwrap();

    // Storing a Ptr into Opon memory must fail (second-class rule)
    assert!(vm2.opon_alloc_ptr(p0.clone()).is_err());

    // Load8 on p0 -> 42
    let mut bc_load = Bytecode::new("ptr_load");
    bc_load.code = vec![OpCode::Load8 as u8, OpCode::Halt as u8];
    vm2.ctx.stack.push(p0.clone());
    assert_eq!(
        vm2.execute_to_completion(&bc_load).unwrap(),
        IfaValue::int(42)
    );

    // Ptr + 1 -> p1 -> 99
    let mut bc_add = Bytecode::new("ptr_add");
    bc_add.code = vec![
        OpCode::PushInt as u8,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        OpCode::Add as u8,
        OpCode::Load8 as u8,
        OpCode::Halt as u8,
    ];
    vm2.ctx.halted = false;
    vm2.ctx.ip = 0;
    vm2.ctx.stack.push(p0.clone());
    assert_eq!(
        vm2.execute_to_completion(&bc_add).unwrap(),
        IfaValue::int(99)
    );
    assert_eq!(p1, IfaValue::ptr(epoch_id, 1));

    // OOB Ptr + 2 -> Runtime error
    let mut bc_oob = Bytecode::new("ptr_oob");
    bc_oob.code = vec![
        OpCode::PushInt as u8,
        2,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        OpCode::Add as u8,
        OpCode::Load8 as u8,
        OpCode::Halt as u8,
    ];
    vm2.ctx.halted = false;
    vm2.ctx.ip = 0;
    vm2.ctx.stack.push(p0.clone());
    assert!(
        vm2.execute_to_completion(&bc_oob).is_err(),
        "OOB pointer load must fail"
    );

    // Int laundering into Load8 -> TypeError
    let mut bc_int_launder = Bytecode::new("int_launder");
    bc_int_launder.code = vec![
        OpCode::PushInt as u8,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        OpCode::Load8 as u8,
        OpCode::Halt as u8,
    ];
    vm2.ctx.halted = false;
    vm2.ctx.ip = 0;
    assert!(
        vm2.execute_to_completion(&bc_int_launder).is_err(),
        "Int cannot be dereferenced as Ptr"
    );

    // Overflow arithmetic -> Overflow error (which also unwinds active epochs!)
    let mut bc_ovf = Bytecode::new("ptr_ovf");
    bc_ovf.code = vec![OpCode::PushInt as u8];
    bc_ovf.code.extend_from_slice(&i64::MAX.to_le_bytes());
    bc_ovf.code.push(OpCode::Add as u8);
    bc_ovf.code.push(OpCode::Halt as u8);
    vm2.ctx.halted = false;
    vm2.ctx.ip = 0;
    vm2.ctx.stack.push(p0.clone());
    assert!(
        vm2.execute_to_completion(&bc_ovf).is_err(),
        "Ptr overflow must fail"
    );
    assert!(
        vm2.ctx.epoch_stack.is_empty(),
        "Overflow error should have unwound the active epoch"
    );
    assert_eq!(vm2.opon.memory_used(), 0);

    // Stale handle deref after epoch end must fail
    vm2.ctx.halted = false;
    vm2.ctx.ip = 0;
    vm2.ctx.stack.push(p0);
    assert!(
        vm2.execute_to_completion(&bc_load).is_err(),
        "Stale Ptr deref after epoch end must fail"
    );
}

#[test]
fn conformance_vm_ptr_interleaving_quantum_sweep() {
    let source = r#"
    daro ese task_a(n) {
        ebo "a" {
            ayanmo i = 0;
            ayanmo sum = 0;
            nigba (i < n) {
                ebo "a_inner" {
                    sum += i;
                }
                i += 1;
            }
            pada sum;
        }
    }
    daro ese task_b(n) {
        ebo "b" {
            ayanmo i = 0;
            ayanmo prod = 1;
            nigba (i < n) {
                ebo "b_inner" {
                    prod += i * 2;
                }
                i += 1;
            }
            pada prod;
        }
    }
    ayanmo fa = task_a(5);
    ayanmo fb = task_b(5);
    pada [reti fa, reti fb];
    "#;
    let program = parse(source).expect("parse failed");
    let bytecode = Compiler::new("quantum_sweep")
        .compile(&program)
        .expect("compile failed");

    let mut expected = None;
    for quantum in [1usize, 2, 3, 5, 11] {
        let mut vm = IfaVM::new().with_task_quantum(quantum);
        let got = vm
            .execute_to_completion(&bytecode)
            .expect("quantum sweep failed");
        assert!(vm.ctx.epoch_stack.is_empty());
        assert_eq!(vm.opon.memory_used(), 0);
        if let Some(ref exp) = expected {
            assert_eq!(&got, exp, "diverged at quantum={quantum}");
        } else {
            expected = Some(got);
        }
    }
    assert_eq!(
        expected,
        Some(IfaValue::list(vec![IfaValue::int(10), IfaValue::int(21)]))
    );
}

#[test]
fn conformance_vm_alloc_opcode_in_ailewu_ebo_end_to_end() {
    // 1. Outside ailewu, alloc(42) must fail to compile
    let bad_src = r#"
    ebo "e" {
        ayanmo p = alloc(42);
    }
    "#;
    let bad_ast = parse(bad_src).expect("parse failed");
    assert!(Compiler::new("bad_alloc").compile(&bad_ast).is_err());

    // 2. Inside ailewu + ebo, alloc(42) + deref (*p) works and cleans up on epoch exit
    let ok_src = r#"
    ayanmo out = 0;
    ailewu {
        ebo "e" {
            ayanmo p = alloc(42);
            out = *p;
        }
    }
    pada out;
    "#;
    let ok_ast = parse(ok_src).expect("parse failed");
    let bytecode = Compiler::new("ok_alloc")
        .compile(&ok_ast)
        .expect("compile failed");

    let mut vm = IfaVM::new();
    let res = vm
        .execute_to_completion(&bytecode)
        .expect("alloc + deref failed");
    assert_eq!(res, IfaValue::int(42));
    assert!(vm.ctx.epoch_stack.is_empty());
    assert_eq!(vm.opon.memory_used(), 0);
}

#[test]
fn conformance_vm_closure_odu_calls_pada_direct_and_chained_indexing() {
    // Regression tests for:
    // - #6: `pada Ogunda.yan(list, ese(x){...})` passing validate_bytecode_frames
    // - #7: Odu calls inside closures retaining registry access (no CallOduFast: no registry attached)
    // - #15: `ayanmo` local declarations inside closures
    // - #16: chained indexing `items[0]["quantity"]`
    let src = r#"
    ese filter_positive(xs) {
        pada Ogunda.yan(xs, ese(x) {
            ayanmo thresh = 0;
            pada x > thresh;
        });
    }

    ayanmo filtered = filter_positive([-2, 3, -1, 4, 5]);
    ayanmo sum = Ogunda.reduce(filtered, 0, ese(acc, x) {
        ayanmo next = Obara.fikun(acc, x);
        pada next;
    });

    ayanmo items = [{ "name": "rice", "quantity": 7 }];
    ayanmo qty = items[0]["quantity"];
    pada sum + qty;
    "#;

    let ast = parse(src).expect("parse failed");
    let baba = ifa_babalawo::check_program(&ast, "closure_odu_chained.ifa");
    assert!(
        !baba.has_errors(),
        "babalawo should accept local ayanmo in closures: {}",
        baba.format()
    );
    let bytecode = Compiler::new("closure_odu_chained")
        .compile(&ast)
        .expect("compile failed");

    let mut registry = ifa_std::vm_registry::StdRegistry::new();
    registry.set_capabilities(ifa_types::capability::CapabilitySet::new());
    let mut vm = IfaVM::new().with_registry(Box::new(registry));
    let res = vm
        .execute_to_completion(&bytecode)
        .expect("execution failed");
    // Obara.fikun returns Float: 3.0 + 4.0 + 5.0 + 7 = 19.0
    assert_eq!(res, IfaValue::float(19.0));
}

#[test]
fn conformance_vm_daro_async_tasks_drain_before_completion() {
    let src = r#"
    ayanmo ran = 0;
    daro ese worker() -> effects(Impure, Async) {
        ran = 42;
        pada ran;
    }
    worker();
    pada ran;
    "#;
    let ast = parse(src).expect("parse failed");
    let bytecode = Compiler::new("daro_drain")
        .compile(&ast)
        .expect("compile failed");

    let mut vm = IfaVM::new();
    let _ = vm
        .execute_to_completion(&bytecode)
        .expect("async drain failed");
    assert!(vm.globals().values.contains(&Some(IfaValue::int(42))));
}

#[test]
fn conformance_vm_jowo_timed_yield_sleeps() {
    let src = r#"
    jowo 80;
    pada 1;
    "#;
    let ast = parse(src).expect("parse failed");
    let bytecode = Compiler::new("jowo_sleep")
        .compile(&ast)
        .expect("compile failed");

    let mut registry = ifa_std::vm_registry::StdRegistry::new();
    let mut caps = ifa_types::capability::CapabilitySet::new();
    caps.grant(ifa_types::capability::Ofun::Time);
    registry.set_capabilities(caps);

    let mut vm = IfaVM::new().with_registry(Box::new(registry));
    let start = std::time::Instant::now();
    let res = vm
        .execute_to_completion(&bytecode)
        .expect("jowo timed yield failed");
    assert_eq!(res, IfaValue::int(1));
    assert!(
        start.elapsed() >= std::time::Duration::from_millis(60),
        "jowo 80 should sleep ~80ms, elapsed {:?}",
        start.elapsed()
    );
}

#[test]
fn conformance_vm_daro_async_tasks_shortest_first_completion() {
    let src = r#"
    ayanmo order = [];
    daro ese slow() -> effects(Impure, Async) {
        reti Osa.sun(250);
        Ogunda.fi(order, "slow");
        pada 1;
    }
    daro ese fast() -> effects(Impure, Async) {
        reti Osa.sun(30);
        Ogunda.fi(order, "fast");
        pada 2;
    }
    slow();
    fast();
    pada 0;
    "#;
    let ast = parse(src).expect("parse failed");
    let bytecode = Compiler::new("daro_shortest_first")
        .compile(&ast)
        .expect("compile failed");

    let mut registry = ifa_std::vm_registry::StdRegistry::new();
    let mut caps = ifa_types::capability::CapabilitySet::new();
    caps.grant(ifa_types::capability::Ofun::Time);
    registry.set_capabilities(caps);

    let mut vm = IfaVM::new().with_registry(Box::new(registry));
    let _ = vm
        .execute_to_completion(&bytecode)
        .expect("async shortest-first failed");
    let order = vm
        .globals()
        .values
        .iter()
        .flatten()
        .find(|v| matches!(v, IfaValue::List(_)))
        .expect("expected order list global");
    assert_eq!(
        order,
        &IfaValue::list(vec![IfaValue::str("fast"), IfaValue::str("slow"),])
    );
}

#[test]
fn conformance_vm_ewo_failure_throws_error_and_passing_ewo_continues() {
    let fail_src = r#"
    tenumo 1 == 2, "bad invariant";
    pada 99;
    "#;
    let fail_ast = parse(fail_src).expect("parse failed");
    let fail_bc = Compiler::new("ewo_fail")
        .compile(&fail_ast)
        .expect("compile failed");
    let mut vm = IfaVM::new();
    let err = vm
        .execute_to_completion(&fail_bc)
        .expect_err("failing tenumo must return Err so CLI exits non-zero");
    assert!(
        err.to_string().contains("bad invariant"),
        "unexpected tenumo error: {err}"
    );

    let pass_src = r#"
    tenumo 2 == 2, "should pass";
    ayanmo caught = "";
    gbiyanju {
        tenumo 1 == 0, "caught tenumo";
    } gba (e) {
        caught = e;
    }
    pada caught;
    "#;
    let pass_ast = parse(pass_src).expect("parse failed");
    let pass_bc = Compiler::new("ewo_pass_catch")
        .compile(&pass_ast)
        .expect("compile failed");
    let mut vm2 = IfaVM::new();
    let res = vm2
        .execute_to_completion(&pass_bc)
        .expect("passing/caught tenumo should succeed");
    assert_eq!(res, IfaValue::str("caught tenumo"));
}

#[test]
fn conformance_vm_parallel_for_preserves_ikin_fuel_and_order() {
    use ifa_vm::OpCode;
    use ifa_vm::bytecode::Bytecode;

    let mut bc = Bytecode::new("parallel_for_preserves_ikin_fuel");
    bc.strings = vec![
        "ok:".into(),
        "a".into(),
        "b".into(),
        "c".into(),
        "tag".into(),
    ];

    // Layout:
    // 0..5: Jump(fn_end)
    // fn_start (5): PushStr(0) [3B], LoadLocal(0) [3B], Add [1B], Return [1B] -> fn_end = 13
    let fn_start: u32 = 5;
    let fn_end: u32 = 13;
    let mut code = Vec::new();
    code.push(OpCode::Jump as u8);
    code.extend_from_slice(&fn_end.to_le_bytes());

    // Function body at ip = 5: "ok:" + x
    code.push(OpCode::PushStr as u8);
    code.extend_from_slice(&0u16.to_le_bytes());
    code.push(OpCode::LoadLocal as u8);
    code.extend_from_slice(&0u16.to_le_bytes());
    code.push(OpCode::Add as u8);
    code.push(OpCode::Return as u8);
    assert_eq!(code.len() as u32, fn_end);

    // Main at ip = 13: ["a", "b", "c"], tag, ParallelFor, Return
    for idx in [1u16, 2u16, 3u16] {
        code.push(OpCode::PushStr as u8);
        code.extend_from_slice(&idx.to_le_bytes());
    }
    code.push(OpCode::BuildList as u8);
    code.push(3);
    code.push(OpCode::PushFn as u8);
    code.extend_from_slice(&4u16.to_le_bytes());
    code.extend_from_slice(&fn_start.to_le_bytes());
    code.push(1); // arity
    code.push(0); // is_async
    code.push(OpCode::ParallelFor as u8);
    code.push(OpCode::Return as u8);
    bc.code = code;

    // 1. String constants (ikin) and fuel accounting both work on `self`.
    let mut vm = IfaVM::new().with_fuel(10_000);
    let res = vm
        .execute_to_completion(&bc)
        .expect("ParallelFor should preserve ikin strings");
    assert_eq!(
        res,
        IfaValue::list(vec![
            IfaValue::str("ok:a"),
            IfaValue::str("ok:b"),
            IfaValue::str("ok:c"),
        ])
    );
    assert!(
        vm.remaining_fuel().unwrap_or(10_000) < 10_000,
        "ParallelFor tasks must consume VM fuel"
    );

    // 2. Tight fuel budget halts inside ParallelFor tasks rather than bypassing fuel.
    let mut tight_vm = IfaVM::new().with_fuel(5);
    let err = tight_vm
        .execute_to_completion(&bc)
        .expect_err("tight fuel budget must fail inside ParallelFor");
    assert!(
        matches!(err, ifa_types::IfaError::FuelExhausted { .. }),
        "expected FuelExhausted, got {err}"
    );
}
