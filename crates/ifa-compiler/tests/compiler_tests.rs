use ifa_bytecode::{OpCode, validate_bytecode};
use ifa_compiler::Compiler;
use ifa_parser::parse;
use ifa_types::Bytecode;

fn compile_ok(src: &str) -> Bytecode {
    let program = parse(src).expect("parse should succeed");
    let bytecode = Compiler::new("compiler_test")
        .compile(&program)
        .expect("compile should succeed");
    assert_eq!(
        validate_bytecode(&bytecode.code),
        Ok(()),
        "compiled bytecode must pass validator"
    );
    bytecode
}

#[test]
fn test_compile_var_decl() {
    let bc = compile_ok("ayanmo x = 42;");
    assert!(!bc.code.is_empty());
    assert!(bc.strings.iter().any(|s| s == "x"));
}

#[test]
fn test_compile_empty_program() {
    let bc = compile_ok("");
    assert!(!bc.code.is_empty());
}

#[test]
fn test_compile_if_else_branching() {
    let bc = compile_ok(
        r#"
        ayanmo a = 10;
        ayanmo out = 0;
        ti (a > 5) {
            out = 100;
        } bibẹkọ {
            out = 200;
        }
        "#,
    );
    assert!(bc.code.contains(&(OpCode::JumpIfFalse as u8)));
    assert!(bc.code.contains(&(OpCode::Jump as u8)));
}

#[test]
fn test_compile_while_with_break_and_continue() {
    let bc = compile_ok(
        r#"
        ayanmo i = 0;
        nigba (i < 10) {
            i += 1;
            ti (i == 3) {
                tesiwaju;
            }
            ti (i == 6) {
                da;
            }
        }
        "#,
    );
    assert!(bc.code.contains(&(OpCode::Jump as u8)));
    assert!(bc.code.contains(&(OpCode::JumpIfFalse as u8)));
}

#[test]
fn test_compile_closure_and_upvalues() {
    let bc = compile_ok(
        r#"
        ese make_counter(start) {
            ayanmo count = start;
            ese inc() {
                count = count + 1;
                pada count;
            }
            pada inc;
        }
        "#,
    );
    assert!(bc.code.contains(&(OpCode::MakeClosure as u8)));
}

#[test]
fn test_compile_match_statement() {
    let bc = compile_ok(
        r#"
        ayanmo code = 404;
        ayanmo msg = "";
        yàn (code) {
            200 => { msg = "ok"; }
            404 => { msg = "not_found"; }
            _ => { msg = "other"; }
        }
        "#,
    );
    assert!(bc.strings.iter().any(|s| s == "not_found"));
}

#[test]
fn test_compile_try_catch() {
    let bc = compile_ok(
        r#"
        gbiyanju {
            ayanmo x = 1 / 0;
        } gba (err) {
            ayanmo y = 0;
        }
        "#,
    );
    assert!(bc.code.contains(&(OpCode::TryBegin as u8)));
    assert!(bc.code.contains(&(OpCode::TryEnd as u8)));
}

#[test]
fn test_compile_ayanfe_const_decl() {
    let bc = compile_ok("ayanfe PI = 3;");
    assert!(!bc.code.is_empty());
    assert_eq!(bc.code.last().copied(), Some(OpCode::Halt as u8));
}

#[test]
fn test_disassemble_compiled_program() {
    let bc = compile_ok("ayanmo x = 1 + 2;\nIrosu.fo(x);\n");
    let listing = ifa_bytecode::disassemble_bytecode(&bc.code).expect("disassemble");
    assert!(listing.contains("Halt"), "expected Halt in:\n{listing}");
    assert!(
        listing.contains("CallOdu") || listing.contains("CallDomain"),
        "expected Odu call opcode in:\n{listing}"
    );
}

#[test]
fn test_validate_stack_depths_on_defer_early_return() {
    let bc = compile_ok(
        r#"
        ayanmo count = 0;
        ese f(early) {
            defer { count = count + 1; }
            ti (early) { pada 10; }
            pada 20;
        }
        ese h(early) {
            defer { count = count + 10; }
            ti (early) { pada 1; }
            ayanmo _tail = 2;
        }
        ayanmo a = f(otito);
        ayanmo b = f(iro);
        h(otito);
        h(iro);
        pada count;
        "#,
    );
    assert_eq!(
        ifa_bytecode::validate_stack_depths(&bc.code, &bc.fn_frames),
        Ok(())
    );
}
