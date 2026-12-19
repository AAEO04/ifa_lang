//! Effectful bytecode must not run without a capability policy attached.
//!
//! `IfaVM::new()` attaches no `OduRegistry`, so `Ofun` enforcement has nothing
//! to consult. Rather than silently running the program, `execute` fails closed
//! for anything that needs host authority.

use ifa_compiler::Compiler;
use ifa_parser::parse;
use ifa_vm::error::IfaError;
use ifa_vm::vm::IfaVM;

fn compile(source: &str, name: &str) -> ifa_vm::Bytecode {
    let program = parse(source).expect("parse");
    Compiler::new(name).compile(&program).expect("compile")
}

#[test]
fn effectful_bytecode_without_registry_is_refused() {
    let bytecode = compile("iba import_helper;", "effect_gate.ifa");

    let mut vm = IfaVM::new();
    let err = vm
        .execute(&bytecode)
        .expect_err("effectful bytecode must not run without a policy");
    assert!(
        matches!(err, IfaError::PermissionDenied(_)),
        "expected PermissionDenied, got {err:?}"
    );
}

#[test]
fn arithmetic_bytecode_without_registry_still_runs() {
    // Internal-only effects (Halt) must not be caught by the gate.
    let bytecode = compile("ayanmo r = 1 + 2;", "arithmetic.ifa");

    let mut vm = IfaVM::new();
    vm.execute(&bytecode)
        .expect("arithmetic needs no capability");
    assert_eq!(vm.get_global("r").cloned(), Some(ifa_vm::IfaValue::Int(3)));
}
