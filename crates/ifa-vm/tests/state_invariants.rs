#![cfg(feature = "std")]
//! Layer 1 — VM State-Invariant Audit.
//!
//! Terminal contract after top-level `execute_to_completion(&bytecode)`:
//! - Normal completion (`Ok(_)`):
//!   `recovery_stack`, `pending_finally`, `frames`, and `stack` MUST all be empty.
//!   (Note: `loop_stack` is excluded because `OpCode::JumpIfFalse` pushes on every truthy `if`.)
//! - Uncaught error (`Err(_)`):
//!   Top-level unwinding MUST still drain `recovery_stack` and `pending_finally` (`is_empty()`).
//!   (Operand `stack` / `frames` may retain values for diagnostics on uncaught errors.)
//!
//! Mid-run invariant (also enforced per-opcode when `IFA_STRICT_STATE=1` in debug builds):
//! - Every `RecoveryFrame` has `call_depth <= frames.len()` and `stack_depth <= stack.len()`.
//! - Every `PendingFinally` has `call_depth <= frames.len()` and `recovery_depth <= recovery_stack.len()`.

use ifa_sandbox::{CapabilitySet, Ofun};
use ifa_std::vm_registry::StdRegistry;
use ifa_vm::{IfaVM, compile};
use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn collect_ifa_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let entries = fs::read_dir(dir).unwrap_or_else(|e| {
        panic!("failed to read {}: {e}", dir.display());
    });
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(collect_ifa_files(&path));
        } else if path.extension().and_then(|e| e.to_str()) == Some("ifa") {
            out.push(path);
        }
    }
    out.sort();
    out
}

fn full_caps() -> CapabilitySet {
    let mut caps = CapabilitySet::new();
    caps.grant(Ofun::Stdio);
    caps.grant(Ofun::Time);
    caps.grant(Ofun::Random);
    caps.grant(Ofun::ReadFiles { root: repo_root() });
    caps
}

/// Compile and execute `source`, returning a list of terminal VM state invariant violations.
/// Returns `Err(reason)` only if `source` fails to parse or compile.
fn audit(source: &str, source_name: &str) -> Result<Vec<String>, String> {
    let mut bytecode = compile(source).map_err(|e| format!("compile error: {e}"))?;
    bytecode.source_name = source_name.to_string();

    let mut registry = StdRegistry::new();
    registry.set_capabilities(full_caps());
    let mut vm = IfaVM::new().with_registry(Box::new(registry));
    vm.set_fuel(500_000);

    let outcome = vm.execute_to_completion(&bytecode);
    let mut violations = Vec::new();

    if !vm.ctx.recovery_stack.is_empty() {
        violations.push(format!(
            "recovery_stack leaked {} frame(s)",
            vm.ctx.recovery_stack.len()
        ));
    }
    if !vm.ctx.pending_finally.is_empty() {
        violations.push(format!(
            "pending_finally leaked {} entry/entries",
            vm.ctx.pending_finally.len()
        ));
    }
    if !vm.ctx.epoch_stack.is_empty() {
        violations.push(format!(
            "epoch_stack leaked {} epoch(s)",
            vm.ctx.epoch_stack.len()
        ));
    }

    if outcome.is_ok() {
        if !vm.ctx.frames.is_empty() {
            violations.push(format!(
                "frames leaked {} frame(s) on Ok return",
                vm.ctx.frames.len()
            ));
        }
        if !vm.ctx.stack.is_empty() {
            violations.push(format!(
                "operand stack leaked {} value(s) on Ok return",
                vm.ctx.stack.len()
            ));
        }
    }

    Ok(violations)
}

fn assert_clean(name: &str, source: &str) {
    let violations = audit(source, name).unwrap_or_else(|e| {
        panic!("{name} failed to compile: {e}");
    });
    assert!(
        violations.is_empty(),
        "{name} violated state invariants: {violations:?}"
    );
}

#[test]
fn state_invariants_hold_across_control_flow_interactions() {
    let cases: &[(&str, &str)] = &[
        (
            "bug_a_throw_in_try_catch_finally.ifa",
            r#"
            ayanmo trace = 0;
            gbiyanju {
                trace = trace * 10 + 1;
                ta "boom";
            } gba (e) {
                trace = trace * 10 + 2;
            } nipari {
                trace = trace * 10 + 3;
            }
            "#,
        ),
        (
            "bug_b_inner_return_inside_outer_try_finally.ifa",
            r#"
            ese inner() { pada 10; }
            ese outer() {
                ayanmo x = 0;
                gbiyanju {
                    x = inner();
                    pada x + 1;
                } gba (_e) {
                    pada 0;
                } nipari {
                    x = x + 100;
                }
            }
            ayanmo r = outer();
            "#,
        ),
        (
            "bug_c_finally_calling_fn_with_own_try_finally.ifa",
            r#"
            ese g() {
                gbiyanju { pada 2; } gba (_e) { pada 0; } nipari { ayanmo y = 0; }
            }
            ese f() {
                gbiyanju { pada 1; } gba (_e) { pada 0; } nipari { ayanmo z = g(); }
            }
            ayanmo r = f();
            "#,
        ),
        (
            "bug_d_tail_call_in_try.ifa",
            r#"
            ese g() { ta "boom"; }
            ese f() {
                gbiyanju { pada g(); } gba (e) { pada 77; }
            }
            ayanmo r = f();
            "#,
        ),
        (
            "bug_e_defer_early_return_and_fallthrough.ifa",
            r#"
            ayanmo count = 0;
            ese f(flag) {
                defer { count = count + 1; }
                ti flag { pada 1; }
                pada 2;
            }
            ayanmo a = f(otito);
            ayanmo b = f(iro);
            "#,
        ),
        (
            "uncaught_throw_inside_nested_try_finally.ifa",
            r#"
            ese f() {
                gbiyanju {
                    gbiyanju { ta "unhandled"; } gba (_e1) { ta "rethrow"; } nipari { ayanmo a = 1; }
                } gba (_e2) {
                    ta "outer_rethrow";
                } nipari {
                    ayanmo b = 2;
                }
            }
            f();
            "#,
        ),
        (
            "loop_break_continue_inside_try_finally.ifa",
            r#"
            ayanmo i = 0;
            ayanmo acc = 0;
            nigba i < 5 {
                i = i + 1;
                gbiyanju {
                    ti i == 2 { tesiwaju; }
                    ti i == 4 { da; }
                    acc = acc + i;
                } gba (_e) {
                    acc = acc + 0;
                } nipari {
                    acc = acc + 10;
                }
            }
            "#,
        ),
    ];

    for (name, src) in cases {
        assert_clean(name, src);
    }
}

#[test]
fn state_invariants_mid_run_per_opcode_step() {
    let source = r#"
        ese g() {
            gbiyanju { pada 2; } gba (_e) { pada 0; } nipari { ayanmo x = 1; }
        }
        ese f() {
            gbiyanju {
                ayanmo a = g();
                pada a + 1;
            } gba (e) {
                pada 0;
            } nipari {
                ayanmo b = g();
            }
        }
        ayanmo out = f();
    "#;
    let bytecode = compile(source).expect("compile failed");

    let mut registry = StdRegistry::new();
    registry.set_capabilities(full_caps());
    let mut vm = IfaVM::new().with_registry(Box::new(registry));
    vm.set_fuel(100_000);

    for step_idx in 0..10_000 {
        if vm.ctx.halted || vm.ctx.ip >= bytecode.code.len() {
            break;
        }
        let _ = vm.step(&bytecode);
        for (i, rf) in vm.ctx.recovery_stack.iter().enumerate() {
            assert!(
                rf.call_depth <= vm.ctx.frames.len(),
                "step {step_idx}: recovery_stack[{i}].call_depth ({}) > frames.len() ({})",
                rf.call_depth,
                vm.ctx.frames.len()
            );
            assert!(
                rf.stack_depth <= vm.ctx.stack.len(),
                "step {step_idx}: recovery_stack[{i}].stack_depth ({}) > stack.len() ({})",
                rf.stack_depth,
                vm.ctx.stack.len()
            );
        }
        for (i, pf) in vm.ctx.pending_finally.iter().enumerate() {
            assert!(
                pf.call_depth <= vm.ctx.frames.len(),
                "step {step_idx}: pending_finally[{i}].call_depth ({}) > frames.len() ({})",
                pf.call_depth,
                vm.ctx.frames.len()
            );
            assert!(
                pf.recovery_depth <= vm.ctx.recovery_stack.len(),
                "step {step_idx}: pending_finally[{i}].recovery_depth ({}) > recovery_stack.len() ({})",
                pf.recovery_depth,
                vm.ctx.recovery_stack.len()
            );
        }
    }

    assert!(vm.ctx.recovery_stack.is_empty());
    assert!(vm.ctx.pending_finally.is_empty());
}

#[test]
fn state_invariants_audit_all_conformance_corpus_files() {
    let root = repo_root();
    let mut files = Vec::new();
    files.extend(collect_ifa_files(
        &root.join("tests").join("conformance").join("shared"),
    ));
    files.extend(collect_ifa_files(
        &root.join("tests").join("conformance").join("vm"),
    ));
    assert!(!files.is_empty(), "expected conformance .ifa files");

    for path in files {
        if path.file_name().and_then(|n| n.to_str()) == Some("import_helper.ifa") {
            continue;
        }
        let source = fs::read_to_string(&path).expect("failed to read .ifa");
        let rel = path
            .strip_prefix(&root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");

        if let Ok(violations) = audit(&source, &rel) {
            assert!(
                violations.is_empty(),
                "state invariant violation(s) in {rel}: {violations:?}"
            );
        }
    }
}

#[test]
fn state_invariants_callee_slot_return_sp_no_stack_leak() {
    let source = r#"
        iranti ese sq(n) {
            pada n * n;
        }
        ese sum_tail(n, acc) {
            ti n <= 0 { pada acc; }
            pada sum_tail(n - 1, acc + n);
        }
        daro ese async_add(a, b) {
            pada a + b;
        }

        ayanmo i = 0;
        ayanmo total = 0;
        nigba i < 10 {
            total = total + sq(3);
            i = i + 1;
        }
        total = total + sum_tail(5, 0);
        ayanmo f = async_add(10, 20);
        total = total + reti f;
    "#;

    let program = ifa_parser::parse(source).expect("parse should succeed");
    let compiler = ifa_compiler::Compiler::new("callee_slot_test.ifa");
    let bytecode = compiler.compile(&program).expect("compile should succeed");
    let mut vm = ifa_vm::IfaVM::new();
    vm.execute(&bytecode).expect("execute should succeed");

    assert!(
        vm.ctx.stack.is_empty(),
        "value stack leaked slots after call_value/return_sp: {:?}",
        vm.ctx.stack
    );
    assert!(
        vm.ctx.frames.is_empty(),
        "frames not empty after completion: {:?}",
        vm.ctx.frames
    );
    assert_eq!(vm.get_global("total"), Some(&ifa_types::IfaValue::Int(135)));
}
