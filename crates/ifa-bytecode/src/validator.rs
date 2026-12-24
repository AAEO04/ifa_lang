use crate::{ErrorCode, OpCode};

#[cfg(feature = "alloc")]
use alloc::format;
#[cfg(feature = "alloc")]
use alloc::string::String;
#[cfg(feature = "alloc")]
use alloc::vec::Vec;

/// Maximum allowed bytecode length (16 MiB) to bound validation memory/time.
pub const MAX_CODE_LEN: usize = 16 * 1024 * 1024;
/// Maximum allowed jump instructions in a single bytecode unit.
pub const MAX_JUMPS: usize = 1_000_000;

/// Static function frame span `(start_ip, end_ip, frame_size)` for local-slot validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FnFrameSpan {
    /// Byte offset where the function body starts.
    pub start_ip: u32,
    /// Exclusive byte offset where the function body ends.
    pub end_ip: u32,
    /// Maximum local-variable slot count allocated by this function.
    pub frame_size: u16,
}

/// Validates bytecode instruction boundaries, jump targets, and local-slot bounds
/// against function frame spans.
#[cfg(feature = "alloc")]
pub fn validate_bytecode_frames(bytecode: &[u8], frames: &[FnFrameSpan]) -> Result<(), ErrorCode> {
    validate_bytecode(bytecode)?;
    if frames.is_empty() {
        return Ok(());
    }
    let len = bytecode.len();
    for frame in frames {
        if frame.start_ip >= frame.end_ip || (frame.end_ip as usize) > len {
            return Err(ErrorCode::InvalidBytecode);
        }
    }

    let mut ip = 0;
    while ip < len {
        let opcode = OpCode::from_u8(bytecode[ip]).ok_or(ErrorCode::InvalidOpCode)?;
        match opcode {
            OpCode::LoadLocal | OpCode::StoreLocal | OpCode::MoveLocal => {
                if ip + 2 >= len {
                    return Err(ErrorCode::InvalidBytecode);
                }
                let slot = u16::from_le_bytes([bytecode[ip + 1], bytecode[ip + 2]]);
                let enclosing = frames
                    .iter()
                    .filter(|f| ip >= f.start_ip as usize && ip < f.end_ip as usize)
                    .min_by_key(|f| f.end_ip - f.start_ip);
                if let Some(frame) = enclosing
                    && slot >= frame.frame_size
                {
                    return Err(ErrorCode::InvalidBytecode);
                }
            }
            OpCode::MakeClosure => {
                ip += 1;
                if ip >= len {
                    return Err(ErrorCode::InvalidBytecode);
                }
                let upvalues = bytecode[ip] as usize;
                ip += 1 + upvalues * 3;
                continue;
            }
            _ => {}
        }

        if let Some(operand_len) = opcode.operand_bytes() {
            ip += 1 + operand_len;
        } else {
            return Err(ErrorCode::InvalidOpCode);
        }
    }
    Ok(())
}

/// Validates the bytecode before execution.
/// Checks that all opcodes are valid, all operands are within bounds, and all jump targets point to a valid instruction start.
#[cfg(feature = "alloc")]
pub fn validate_bytecode(bytecode: &[u8]) -> Result<(), ErrorCode> {
    let mut ip = 0;
    let len = bytecode.len();
    if len > MAX_CODE_LEN {
        return Err(ErrorCode::InvalidBytecode);
    }

    // We use a Vec of usize to store valid instruction offsets
    let mut valid_offsets = Vec::new();
    let mut jumps = Vec::new(); // (jump_source_ip, jump_target_ip)

    while ip < len {
        valid_offsets.push(ip);
        let opcode_byte = bytecode[ip];
        let opcode = OpCode::from_u8(opcode_byte).ok_or(ErrorCode::InvalidOpCode)?;

        match opcode {
            OpCode::DefineClass => {
                // Not supported/emitted in current version
                return Err(ErrorCode::InvalidOpCode);
            }
            OpCode::MakeClosure => {
                ip += 1;
                if ip >= len {
                    return Err(ErrorCode::InvalidBytecode);
                }
                let upvalues = bytecode[ip] as usize;
                ip += 1 + upvalues * 3;
                continue;
            }
            OpCode::Jump
            | OpCode::JumpIfTrue
            | OpCode::JumpIfFalse
            | OpCode::TryBegin
            | OpCode::FinallyBegin => {
                if ip + 4 >= len {
                    return Err(ErrorCode::InvalidBytecode);
                }
                let target = u32::from_le_bytes([
                    bytecode[ip + 1],
                    bytecode[ip + 2],
                    bytecode[ip + 3],
                    bytecode[ip + 4],
                ]) as usize;
                jumps.push((ip, target));
                if jumps.len() > MAX_JUMPS {
                    return Err(ErrorCode::InvalidBytecode);
                }
            }
            OpCode::LtLocalIntJumpIfFalse => {
                if ip + 14 >= len {
                    return Err(ErrorCode::InvalidBytecode);
                }
                let target = u32::from_le_bytes([
                    bytecode[ip + 11],
                    bytecode[ip + 12],
                    bytecode[ip + 13],
                    bytecode[ip + 14],
                ]) as usize;
                jumps.push((ip, target));
                if jumps.len() > MAX_JUMPS {
                    return Err(ErrorCode::InvalidBytecode);
                }
            }
            _ => {}
        }

        if let Some(operand_len) = opcode.operand_bytes() {
            ip += 1 + operand_len;
        } else {
            // Should be unreachable since MakeClosure and DefineClass are the only ones returning None
            return Err(ErrorCode::InvalidOpCode);
        }
    }

    if ip != len {
        return Err(ErrorCode::InvalidBytecode);
    }

    // Verify that all jump targets land exactly on an instruction boundary.
    // `valid_offsets` is populated in strictly ascending `ip` order, so binary search is O(log n).
    for (_source_ip, target) in jumps {
        if valid_offsets.binary_search(&target).is_err() {
            return Err(ErrorCode::InvalidBytecode);
        }
    }

    Ok(())
}

/// Walk instruction boundaries and return every decoded `OpCode` in `bytecode`.
#[cfg(feature = "alloc")]
pub fn collect_opcodes(bytecode: &[u8]) -> Result<Vec<OpCode>, ErrorCode> {
    let mut ip = 0;
    let len = bytecode.len();
    let mut out = Vec::new();
    while ip < len {
        let opcode = OpCode::from_u8(bytecode[ip]).ok_or(ErrorCode::InvalidOpCode)?;
        out.push(opcode);
        if opcode == OpCode::MakeClosure {
            ip += 1;
            if ip >= len {
                return Err(ErrorCode::InvalidBytecode);
            }
            let upvalues = bytecode[ip] as usize;
            ip += 1 + upvalues * 3;
            continue;
        }
        if let Some(operand_len) = opcode.operand_bytes() {
            ip += 1 + operand_len;
        } else {
            return Err(ErrorCode::InvalidOpCode);
        }
    }
    if ip != len {
        return Err(ErrorCode::InvalidBytecode);
    }
    Ok(out)
}

/// Disassemble validated bytecode into a human-readable instruction listing.
#[cfg(feature = "alloc")]
pub fn disassemble_bytecode(bytecode: &[u8]) -> Result<String, ErrorCode> {
    use core::fmt::Write;
    let mut ip = 0;
    let len = bytecode.len();
    let mut out = String::new();

    while ip < len {
        let start_ip = ip;
        let opcode = OpCode::from_u8(bytecode[ip]).ok_or(ErrorCode::InvalidOpCode)?;
        if opcode == OpCode::MakeClosure {
            ip += 1;
            if ip >= len {
                return Err(ErrorCode::InvalidBytecode);
            }
            let upvalues = bytecode[ip] as usize;
            let end_ip = ip + 1 + upvalues * 3;
            if end_ip > len {
                return Err(ErrorCode::InvalidBytecode);
            }
            let _ = writeln!(out, "{start_ip:04x}: {opcode:?} (upvalues={upvalues})");
            ip = end_ip;
            continue;
        }
        let operand_len = opcode.operand_bytes().ok_or(ErrorCode::InvalidOpCode)?;
        let end_ip = ip + 1 + operand_len;
        if end_ip > len {
            return Err(ErrorCode::InvalidBytecode);
        }
        let operands = &bytecode[ip + 1..end_ip];
        if operands.is_empty() {
            let _ = writeln!(out, "{start_ip:04x}: {opcode:?}");
        } else {
            let hex: Vec<String> = operands.iter().map(|b| format!("{b:02x}")).collect();
            let _ = writeln!(out, "{start_ip:04x}: {opcode:?} [{}]", hex.join(" "));
        }
        ip = end_ip;
    }

    Ok(out)
}

#[cfg(all(test, feature = "alloc"))]
mod disassemble_tests {
    use super::*;

    #[test]
    fn disassemble_formats_offsets_and_operands() {
        let mut code = Vec::new();
        code.push(OpCode::PushInt.to_u8());
        code.extend_from_slice(&42i64.to_le_bytes());
        code.push(OpCode::Halt.to_u8());

        let listing = disassemble_bytecode(&code).expect("disassemble valid bytecode");
        assert!(listing.contains("0000: PushInt [2a 00 00 00 00 00 00 00]"));
        assert!(listing.contains("0009: Halt"));
    }
}

/// Walk instruction boundaries and report whether any opcode satisfies `predicate`.
///
/// Uses the same traversal rules as [`validate_bytecode`] but needs no
/// allocation, so it is usable on the `no_std` embedded tier. Call
/// [`validate_bytecode`] first when the bytecode is untrusted; this function
/// only reports, it does not verify.
pub fn any_opcode<F>(bytecode: &[u8], mut predicate: F) -> Result<bool, ErrorCode>
where
    F: FnMut(OpCode) -> bool,
{
    let mut ip = 0;
    let len = bytecode.len();

    while ip < len {
        let opcode = OpCode::from_u8(bytecode[ip]).ok_or(ErrorCode::InvalidOpCode)?;
        if predicate(opcode) {
            return Ok(true);
        }

        match opcode {
            OpCode::DefineClass => return Err(ErrorCode::InvalidOpCode),
            OpCode::MakeClosure => {
                ip += 1;
                if ip >= len {
                    return Err(ErrorCode::InvalidBytecode);
                }
                let upvalues = bytecode[ip] as usize;
                ip += 1 + upvalues * 3;
            }
            _ => match opcode.operand_bytes() {
                Some(operand_len) => ip += 1 + operand_len,
                None => return Err(ErrorCode::InvalidOpCode),
            },
        }
    }

    Ok(false)
}
