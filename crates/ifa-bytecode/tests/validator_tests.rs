use ifa_bytecode::{
    ErrorCode, OpCode, collect_odu_domain_mask, validate_bytecode, validate_bytecode_capabilities,
};

#[test]
fn valid_empty_bytecode_passes() {
    assert_eq!(validate_bytecode(&[]), Ok(()));
}

#[test]
fn valid_sequence_with_jump_passes() {
    let mut code = vec![OpCode::PushNull as u8, OpCode::Jump as u8];
    code.extend_from_slice(&6u32.to_le_bytes());
    code.push(OpCode::Return as u8);
    assert_eq!(validate_bytecode(&code), Ok(()));
}

#[test]
fn invalid_opcode_fails() {
    assert_eq!(validate_bytecode(&[0xFE]), Err(ErrorCode::InvalidOpCode));
}

#[test]
fn truncated_jump_operand_fails() {
    let code = vec![OpCode::Jump as u8, 0x00, 0x00];
    assert_eq!(validate_bytecode(&code), Err(ErrorCode::InvalidBytecode));
}

#[test]
fn out_of_bounds_jump_target_fails() {
    let mut code = vec![OpCode::Jump as u8];
    code.extend_from_slice(&999u32.to_le_bytes());
    assert_eq!(validate_bytecode(&code), Err(ErrorCode::InvalidBytecode));
}

#[test]
fn mid_instruction_jump_target_fails() {
    let mut code = vec![OpCode::PushInt as u8];
    code.extend_from_slice(&42i64.to_le_bytes());
    code.push(OpCode::Jump as u8);
    code.extend_from_slice(&2u32.to_le_bytes());
    assert_eq!(validate_bytecode(&code), Err(ErrorCode::InvalidBytecode));
}

#[test]
fn truncated_make_closure_fails() {
    let code = vec![OpCode::MakeClosure as u8];
    assert_eq!(validate_bytecode(&code), Err(ErrorCode::InvalidBytecode));
}

#[test]
fn many_jumps_validate_fast() {
    let mut code = Vec::with_capacity(20_000 * 5 + 1);
    for i in 0..20_000u32 {
        code.push(OpCode::Jump as u8);
        let next = (i + 1) * 5;
        code.extend_from_slice(&next.to_le_bytes());
    }
    code.push(OpCode::Return as u8);
    assert_eq!(validate_bytecode(&code), Ok(()));
}

#[test]
fn capability_verifier_tracks_and_enforces_odu_domains() {
    // CallOdu: domain_id=12 (Otura/Network), method_idx=0, arity=1
    let mut code = vec![OpCode::PushNull as u8, OpCode::CallOdu as u8, 12, 0, 0, 1];
    code.push(OpCode::Return as u8);

    let mask = collect_odu_domain_mask(&code).expect("valid bytecode");
    assert_eq!(mask, 1u32 << 12);
    assert_eq!(
        validate_bytecode_capabilities(&code, 1u32 << 12),
        Ok(1u32 << 12)
    );
    assert_eq!(
        validate_bytecode_capabilities(&code, 1u32 << 4),
        Err(ErrorCode::InvalidBytecode)
    );
}

#[test]
fn fn_frame_local_slot_bounds_checked() {
    use ifa_bytecode::{FnFrameSpan, validate_bytecode_frames};

    // LoadLocal slot 1; Return (4 bytes)
    let ok_code = vec![OpCode::LoadLocal as u8, 1, 0, OpCode::Return as u8];
    let ok_frames = [FnFrameSpan {
        start_ip: 0,
        end_ip: 4,
        frame_size: 2,
    }];
    assert_eq!(validate_bytecode_frames(&ok_code, &ok_frames), Ok(()));

    // LoadLocal slot 2 exceeds frame_size 2 -> InvalidBytecode
    let bad_code = vec![OpCode::LoadLocal as u8, 2, 0, OpCode::Return as u8];
    assert_eq!(
        validate_bytecode_frames(&bad_code, &ok_frames),
        Err(ErrorCode::InvalidBytecode)
    );
}

#[test]
fn stack_effect_at_reads_operand_arities() {
    use ifa_bytecode::stack_effect_at;

    // Call with argc=2 -> pops 3 (callee + 2 args), pushes 1
    let call_code = [OpCode::Call as u8, 2];
    assert_eq!(stack_effect_at(&call_code, 0), Ok((3, 1)));

    // BuildMap with 3 pairs -> pops 6, pushes 1
    let map_code = [OpCode::BuildMap as u8, 3];
    assert_eq!(stack_effect_at(&map_code, 0), Ok((6, 1)));

    // CallOduFast with arity=2 -> pops 2, pushes 1
    let odu_code = [OpCode::CallOduFast as u8, 6, 0x06, 0x01, 2];
    assert_eq!(stack_effect_at(&odu_code, 0), Ok((2, 1)));
}

#[test]
fn validate_stack_depths_accepts_valid_and_rejects_underflow_or_mismatch() {
    use ifa_bytecode::validate_stack_depths;

    // Valid: PushInt(1), PushInt(2), Add, Pop, Halt
    let mut ok_code = Vec::new();
    ok_code.push(OpCode::PushInt as u8);
    ok_code.extend_from_slice(&1i64.to_le_bytes());
    ok_code.push(OpCode::PushInt as u8);
    ok_code.extend_from_slice(&2i64.to_le_bytes());
    ok_code.push(OpCode::Add as u8);
    ok_code.push(OpCode::Pop as u8);
    ok_code.push(OpCode::Halt as u8);
    assert_eq!(validate_stack_depths(&ok_code, &[]), Ok(()));

    // Underflow: PushInt(1), Add (needs 2) -> InvalidBytecode
    let mut underflow = Vec::new();
    underflow.push(OpCode::PushInt as u8);
    underflow.extend_from_slice(&1i64.to_le_bytes());
    underflow.push(OpCode::Add as u8);
    underflow.push(OpCode::Halt as u8);
    assert_eq!(
        validate_stack_depths(&underflow, &[]),
        Err(ErrorCode::InvalidBytecode)
    );

    // Mismatched merge depth: PushTrue, JumpIfFalse -> Halt (depth 0) else PushTrue -> Halt
    // JumpIfFalse @ 1 -> target 12 (Halt at depth 0), fallthrough 6 pushes 1 then Jump -> 12 (depth 1 != 0)
    let mut mismatch = Vec::new();
    mismatch.push(OpCode::PushTrue as u8); // 0
    mismatch.push(OpCode::JumpIfFalse as u8); // 1..6
    mismatch.extend_from_slice(&12u32.to_le_bytes());
    mismatch.push(OpCode::PushTrue as u8); // 6
    mismatch.push(OpCode::Jump as u8); // 7..12
    mismatch.extend_from_slice(&12u32.to_le_bytes());
    mismatch.push(OpCode::Halt as u8); // 12
    assert_eq!(
        validate_stack_depths(&mismatch, &[]),
        Err(ErrorCode::InvalidBytecode)
    );
}

#[test]
fn validate_typed_bytecode_rejects_non_numeric_sub_and_non_ptr_load() {
    use ifa_bytecode::validate_typed_bytecode;

    // Valid: PushInt(10), PushInt(3), Sub, Pop, Halt
    let mut ok_code = Vec::new();
    ok_code.push(OpCode::PushInt as u8);
    ok_code.extend_from_slice(&10i64.to_le_bytes());
    ok_code.push(OpCode::PushInt as u8);
    ok_code.extend_from_slice(&3i64.to_le_bytes());
    ok_code.push(OpCode::Sub as u8);
    ok_code.push(OpCode::Pop as u8);
    ok_code.push(OpCode::Halt as u8);
    assert_eq!(validate_typed_bytecode(&ok_code, &[]), Ok(()));

    // Invalid: PushInt(10), PushTrue, Sub -> InvalidBytecode (Bool is not numeric)
    let mut bad_sub = Vec::new();
    bad_sub.push(OpCode::PushInt as u8);
    bad_sub.extend_from_slice(&10i64.to_le_bytes());
    bad_sub.push(OpCode::PushTrue as u8);
    bad_sub.push(OpCode::Sub as u8);
    bad_sub.push(OpCode::Pop as u8);
    bad_sub.push(OpCode::Halt as u8);
    assert_eq!(
        validate_typed_bytecode(&bad_sub, &[]),
        Err(ErrorCode::InvalidBytecode)
    );

    // Invalid: PushInt(0x1000), Load32 -> InvalidBytecode (Int is not Ptr)
    let mut bad_load = Vec::new();
    bad_load.push(OpCode::PushInt as u8);
    bad_load.extend_from_slice(&0x1000i64.to_le_bytes());
    bad_load.push(OpCode::Load32 as u8);
    bad_load.push(OpCode::Pop as u8);
    bad_load.push(OpCode::Halt as u8);
    assert_eq!(
        validate_typed_bytecode(&bad_load, &[]),
        Err(ErrorCode::InvalidBytecode)
    );

    // Valid: Ref(0x1000), Load32, Pop, Halt
    let mut ok_load = Vec::new();
    ok_load.push(OpCode::Ref as u8);
    ok_load.extend_from_slice(&0x1000u32.to_le_bytes());
    ok_load.push(OpCode::Load32 as u8);
    ok_load.push(OpCode::Pop as u8);
    ok_load.push(OpCode::Halt as u8);
    assert_eq!(validate_typed_bytecode(&ok_load, &[]), Ok(()));
}
