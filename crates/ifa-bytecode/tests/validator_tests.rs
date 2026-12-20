use ifa_bytecode::{ErrorCode, OpCode, validate_bytecode};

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
