use ifa_bytecode::embedded::EmbeddedOpCode;
use ifa_embedded::{EmbeddedConfig, EmbeddedValue, EmbeddedVm, VmExit};
use ifa_vm::{Bytecode, IfaVM, IfaValue, OpCode};

fn transpile_for_embedded(bc: &Bytecode) -> Vec<u8> {
    let mut out = Vec::new();
    let mut ip = 0;

    while ip < bc.code.len() {
        let op_byte = bc.code[ip];
        ip += 1;

        let op = OpCode::from_u8(op_byte)
            .unwrap_or_else(|| panic!("Unknown std opcode: {op_byte:#04x}"));

        match op {
            OpCode::PushInt => {
                let val_bytes: [u8; 8] = bc.code[ip..ip + 8].try_into().unwrap();
                let val = i64::from_le_bytes(val_bytes);
                ip += 8;
                out.push(EmbeddedOpCode::PushInt as u8);
                out.extend_from_slice(&(val as i32).to_le_bytes());
            }
            OpCode::Add => out.push(EmbeddedOpCode::Add as u8),
            OpCode::Sub => out.push(EmbeddedOpCode::Sub as u8),
            OpCode::Mul => out.push(EmbeddedOpCode::Mul as u8),
            OpCode::Div => out.push(EmbeddedOpCode::Div as u8),
            OpCode::Halt => out.push(EmbeddedOpCode::Halt as u8),
            _ => {
                if let Some(size) = op.operand_bytes() {
                    ip += size;
                } else {
                    panic!("Cannot skip variable length opcode {:?}", op);
                }
            }
        }
    }

    out
}

fn run_std(code: &[u8]) -> IfaValue {
    let mut vm = IfaVM::new();
    let mut bc = Bytecode::new("semantic_parity");
    bc.code = code.to_vec();
    vm.execute(&bc).expect("standard VM should succeed")
}

fn run_embedded(code: &[u8]) -> EmbeddedValue {
    let mut vm = EmbeddedVm::<256, 64>::new(EmbeddedConfig::standard());
    match vm.start(code).expect("embedded VM should succeed") {
        VmExit::Halted(value) => value,
        other => panic!("unexpected embedded exit: {:?}", other),
    }
}

fn build_std_program(lhs: i64, rhs: i64, op: OpCode) -> Bytecode {
    let mut bc = Bytecode::new("semantic_parity");
    bc.code.push(OpCode::PushInt as u8);
    bc.code.extend_from_slice(&lhs.to_le_bytes());
    bc.code.push(OpCode::PushInt as u8);
    bc.code.extend_from_slice(&rhs.to_le_bytes());
    bc.code.push(op as u8);
    bc.code.push(OpCode::Halt as u8);
    bc
}

#[test]
fn standard_and_embedded_agree_on_basic_arithmetic() {
    let cases = [
        (10, 20, OpCode::Add, 30),
        (42, 17, OpCode::Sub, 25),
        (6, 7, OpCode::Mul, 42),
        (84, 7, OpCode::Div, 12),
    ];

    for (lhs, rhs, op, expected) in cases {
        let bc = build_std_program(lhs, rhs, op);
        let embedded = transpile_for_embedded(&bc);

        let std_result = run_std(&bc.code);
        let embedded_result = run_embedded(&embedded);

        assert_eq!(std_result, IfaValue::Int(expected));
        assert_eq!(embedded_result, EmbeddedValue::Int(expected as _));
    }
}

#[test]
fn production_embedded_codegen_matches_vm_on_core_programs() {
    let programs = [
        (
            "arithmetic_and_locals",
            r#"
ayanmo a = 10;
ayanmo b = 32;
pada a + b * 2 - 4;
"#,
            70i64,
        ),
        (
            "conditional_branch",
            r#"
ayanmo x = 15;
ti (x > 10) {
    pada 100;
} bibẹkọ {
    pada 200;
}
"#,
            100i64,
        ),
        (
            "while_loop_sum",
            r#"
ayanmo i = 1;
ayanmo sum = 0;
nigba (i <= 5) {
    sum = sum + i;
    i = i + 1;
}
pada sum;
"#,
            15i64,
        ),
        (
            "function_call",
            r#"
ese add_mul(x, y) {
    pada (x + y) * 3;
}
pada add_mul(4, 6);
"#,
            30i64,
        ),
        (
            "fixed_array_index_and_assign",
            r#"
ayanmo arr = [10, 20, 30];
arr[1] = 25;
pada arr[0] + arr[1] + arr[2];
"#,
            65i64,
        ),
        (
            "static_record_fields",
            r#"
ayanmo pt = { "x": 12, "y": 30 };
pt.x = pt.x + 8;
pada pt.x + pt.y;
"#,
            50i64,
        ),
        (
            "typed_struct_across_functions",
            r#"
struct Point { x: Int, y: Int }
ese sum_pt(pt: Point) {
    pada pt.x + pt.y;
}
ayanmo p: Point = { "y": 30, "x": 12 };
pada sum_pt(p);
"#,
            42i64,
        ),
    ];

    for (name, source, expected) in programs {
        let ast =
            ifa_parser::parse(source).unwrap_or_else(|e| panic!("parse failed for {name}: {e}"));

        // 1. Standard VM
        let compiler = ifa_compiler::Compiler::new(name);
        let vm_bc = compiler
            .compile(&ast)
            .unwrap_or_else(|e| panic!("VM compile failed for {name}: {e}"));
        let mut std_vm = IfaVM::new();
        let vm_res = std_vm
            .execute(&vm_bc)
            .unwrap_or_else(|e| panic!("VM execution failed for {name}: {e}"));

        // 2. Production EmbeddedCodegen + EmbeddedVm
        let codegen =
            ifa_compiler::embedded::EmbeddedCodegen::new(ifa_types::target::Target::EmbeddedTier0);
        let image = codegen
            .compile(&ast)
            .unwrap_or_else(|e| panic!("EmbeddedCodegen failed for {name}: {e}"));
        let mut emb_vm = EmbeddedVm::<256, 64>::new(EmbeddedConfig::standard());
        let code = emb_vm
            .load_image(&image)
            .unwrap_or_else(|e| panic!("load_image failed for {name}: {e:?}"));
        let emb_res = match emb_vm
            .start(code)
            .unwrap_or_else(|e| panic!("EmbeddedVm failed for {name}: {e:?}"))
        {
            VmExit::Halted(v) => v,
            other => panic!("unexpected embedded exit for {name}: {other:?}"),
        };

        assert_eq!(vm_res, IfaValue::Int(expected), "VM mismatch on {name}");
        assert_eq!(
            emb_res,
            EmbeddedValue::Int(expected as _),
            "Embedded mismatch on {name}"
        );
    }
}

#[test]
fn production_embedded_codegen_matches_vm_on_div_by_zero_and_comparisons() {
    let parity_cases = [
        ("modulo_and_neg", "ayanmo x = -17;\npada x % 5;", -2i64),
        (
            "comparison_branch",
            r#"
ayanmo a = 7;
ayanmo b = 7;
ti (a == b && a <= 7 && a >= 7 && !(a != b)) {
    ti (a == 0 || (a == 7 && (1 == 1 || (10 / 0 == 1)))) {
        ti (!(a != 7 && (10 / 0 == 1))) {
            pada 1;
        }
    }
}
pada 0;
"#,
            1i64,
        ),
    ];

    for (name, source, expected) in parity_cases {
        let ast =
            ifa_parser::parse(source).unwrap_or_else(|e| panic!("parse failed for {name}: {e}"));

        let vm_bc = ifa_compiler::Compiler::new(name)
            .compile(&ast)
            .unwrap_or_else(|e| panic!("VM compile failed for {name}: {e}"));
        let mut std_vm = IfaVM::new();
        let vm_res = std_vm
            .execute(&vm_bc)
            .unwrap_or_else(|e| panic!("VM execution failed for {name}: {e}"));

        let codegen =
            ifa_compiler::embedded::EmbeddedCodegen::new(ifa_types::target::Target::EmbeddedTier0);
        let image = codegen
            .compile(&ast)
            .unwrap_or_else(|e| panic!("EmbeddedCodegen failed for {name}: {e}"));
        let mut emb_vm = EmbeddedVm::<256, 64>::new(EmbeddedConfig::standard());
        let code = emb_vm.load_image(&image).expect("load_image failed");
        let emb_res = match emb_vm.start(code).expect("EmbeddedVm failed") {
            VmExit::Halted(v) => v,
            other => panic!("unexpected embedded exit: {other:?}"),
        };

        assert_eq!(vm_res, IfaValue::Int(expected), "VM mismatch on {name}");
        assert_eq!(
            emb_res,
            EmbeddedValue::Int(expected as _),
            "Embedded mismatch on {name}"
        );
    }

    // Division by zero must fail on both backends
    let div_zero = ifa_parser::parse("pada 10 / 0;").expect("parse failed");
    let vm_bc = ifa_compiler::Compiler::new("div_zero")
        .compile(&div_zero)
        .expect("VM compile failed");
    let mut std_vm = IfaVM::new();
    assert!(
        std_vm.execute(&vm_bc).is_err(),
        "VM must reject div by zero"
    );

    let codegen =
        ifa_compiler::embedded::EmbeddedCodegen::new(ifa_types::target::Target::EmbeddedTier0);
    let image = codegen
        .compile(&div_zero)
        .expect("EmbeddedCodegen compile failed");
    let mut emb_vm = EmbeddedVm::<256, 64>::new(EmbeddedConfig::standard());
    let code = emb_vm.load_image(&image).expect("load_image failed");
    assert_eq!(
        emb_vm.start(code),
        Err(ifa_embedded::EmbeddedError::DivisionByZero)
    );
}

#[test]
fn embedded_vm_wraps_overflow_and_handles_min_div_neg_one() {
    use ifa_embedded::IfaInt;

    // IfaInt::MAX + 1 wraps to IfaInt::MIN
    let mut wrap_add = Vec::new();
    wrap_add.push(EmbeddedOpCode::PushInt as u8);
    wrap_add.extend_from_slice(&i32::MAX.to_le_bytes());
    wrap_add.push(EmbeddedOpCode::PushInt as u8);
    wrap_add.extend_from_slice(&1i32.to_le_bytes());
    wrap_add.push(EmbeddedOpCode::Add as u8);
    wrap_add.push(EmbeddedOpCode::Halt as u8);

    let got = run_embedded(&wrap_add);
    assert_eq!(
        got,
        EmbeddedValue::Int((i32::MAX as IfaInt).wrapping_add(1))
    );

    // i32::MIN / -1 must wrap cleanly without panicking
    let mut min_div = Vec::new();
    min_div.push(EmbeddedOpCode::PushInt as u8);
    min_div.extend_from_slice(&i32::MIN.to_le_bytes());
    min_div.push(EmbeddedOpCode::PushInt as u8);
    min_div.extend_from_slice(&(-1i32).to_le_bytes());
    min_div.push(EmbeddedOpCode::Div as u8);
    min_div.push(EmbeddedOpCode::Halt as u8);

    let div_got = run_embedded(&min_div);
    assert_eq!(
        div_got,
        EmbeddedValue::Int((i32::MIN as IfaInt).wrapping_div(-1))
    );
}

#[test]
fn embedded_vm_ailewu_ptr_ram_and_oob_trap() {
    // Store 77 at Opon RAM slot 3, then Load32 back
    let ok_code = [
        EmbeddedOpCode::PushInt as u8,
        77,
        0,
        0,
        0,
        EmbeddedOpCode::Ref as u8,
        3,
        0,
        0,
        0,
        EmbeddedOpCode::StoreDeref as u8,
        EmbeddedOpCode::Ref as u8,
        3,
        0,
        0,
        0,
        EmbeddedOpCode::Deref as u8,
        EmbeddedOpCode::Halt as u8,
    ];
    assert_eq!(run_embedded(&ok_code), EmbeddedValue::Int(77));

    // Store at Opon RAM slot 300 (> OPON_SIZE=256) must trap with MemoryOutOfBounds
    let oob_code = [
        EmbeddedOpCode::PushInt as u8,
        1,
        0,
        0,
        0,
        EmbeddedOpCode::Ref as u8,
        0x2C,
        0x01,
        0,
        0, // 300 LE
        EmbeddedOpCode::StoreDeref as u8,
        EmbeddedOpCode::Halt as u8,
    ];
    let mut vm = EmbeddedVm::<256, 64>::new(EmbeddedConfig::standard());
    assert_eq!(
        vm.start(&oob_code),
        Err(ifa_embedded::EmbeddedError::MemoryOutOfBounds)
    );
}

#[test]
fn embedded_codegen_ailewu_block_matches_vm() {
    let source = r#"
ayanmo x = 10;
ailewu {
    x = x + 5;
}
pada x;
"#;
    let ast = ifa_parser::parse(source).expect("parse ailewu");
    let vm_bc = ifa_compiler::Compiler::new("ailewu_parity")
        .compile(&ast)
        .expect("VM compile failed");
    let mut std_vm = IfaVM::new();
    let vm_res = std_vm.execute(&vm_bc).expect("VM exec failed");

    let codegen =
        ifa_compiler::embedded::EmbeddedCodegen::new(ifa_types::target::Target::EmbeddedTier0);
    let image = codegen.compile(&ast).expect("EmbeddedCodegen failed");
    let mut emb_vm = EmbeddedVm::<256, 64>::new(EmbeddedConfig::standard());
    let code = emb_vm.load_image(&image).expect("load_image failed");
    let emb_res = match emb_vm.start(code).expect("EmbeddedVm failed") {
        VmExit::Halted(v) => v,
        other => panic!("unexpected embedded exit: {other:?}"),
    };

    assert_eq!(vm_res, IfaValue::Int(15));
    assert_eq!(emb_res, EmbeddedValue::Int(15));
}

#[test]
fn ifae_v2_rejects_oob_array_access_and_v1_images() {
    let source = r#"
ayanmo arr = [1, 2, 3];
pada arr[5];
"#;
    let ast = ifa_parser::parse(source).expect("parse oob array");
    let codegen =
        ifa_compiler::embedded::EmbeddedCodegen::new(ifa_types::target::Target::EmbeddedTier0);
    let mut image = codegen.compile(&ast).expect("EmbeddedCodegen failed");

    let mut emb_vm = EmbeddedVm::<256, 64>::new(EmbeddedConfig::standard());
    let code = emb_vm.load_image(&image).expect("load_image failed");
    let err = emb_vm
        .start(code)
        .expect_err("out-of-bounds array index must trap");
    assert_eq!(err, ifa_embedded::EmbeddedError::MemoryOutOfBounds);

    // Downgrade IFAE header version to v1 -> must be rejected loudly.
    image[4] = 1;
    let mut emb_vm2 = EmbeddedVm::<256, 64>::new(EmbeddedConfig::standard());
    assert_eq!(
        emb_vm2.load_image(&image).unwrap_err(),
        ifa_embedded::EmbeddedError::InvalidBytecode
    );
}
