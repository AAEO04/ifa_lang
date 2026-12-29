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

/// Collects the bitmask of Odù domain IDs (`1 << domain_id`) invoked by `CallOdu` / `CallOduFast`
/// instructions in `bytecode` after validating instruction boundaries and jump targets.
#[cfg(feature = "alloc")]
pub fn collect_odu_domain_mask(bytecode: &[u8]) -> Result<u32, ErrorCode> {
    validate_bytecode(bytecode)?;
    let mut mask = 0u32;
    let mut ip = 0usize;
    let len = bytecode.len();

    while ip < len {
        let opcode = OpCode::from_u8(bytecode[ip]).ok_or(ErrorCode::InvalidOpCode)?;
        match opcode {
            OpCode::CallOdu | OpCode::CallOduFast => {
                if ip + 4 >= len {
                    return Err(ErrorCode::InvalidBytecode);
                }
                let domain_id = bytecode[ip + 1];
                if domain_id >= 32 {
                    return Err(ErrorCode::InvalidBytecode);
                }
                mask |= 1u32 << domain_id;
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

    Ok(mask)
}

/// Verifies that every `CallOdu` / `CallOduFast` instruction in `bytecode` targets a domain
/// allowed by `allowed_domain_mask` (bit `1 << domain_id`). Returns the used domain mask.
#[cfg(feature = "alloc")]
pub fn validate_bytecode_capabilities(
    bytecode: &[u8],
    allowed_domain_mask: u32,
) -> Result<u32, ErrorCode> {
    let used = collect_odu_domain_mask(bytecode)?;
    if (used & !allowed_domain_mask) != 0 {
        return Err(ErrorCode::InvalidBytecode);
    }
    Ok(used)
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

/// Compute the `(pops, pushes)` operand-stack effect of the instruction at `ip`.
///
/// Unlike [`OpCode::stack_effect`], this reads variable-arity instruction operands
/// (`Call`, `CallMethod`, `CallOdu`, `CallOduFast`, `BuildList`, `BuildMap`, `BuildSet`).
pub fn stack_effect_at(bytecode: &[u8], ip: usize) -> Result<(usize, usize), ErrorCode> {
    if ip >= bytecode.len() {
        return Err(ErrorCode::InvalidBytecode);
    }
    let opcode = OpCode::from_u8(bytecode[ip]).ok_or(ErrorCode::InvalidOpCode)?;
    match opcode {
        OpCode::Call | OpCode::TailCall => {
            let argc = *bytecode.get(ip + 1).ok_or(ErrorCode::InvalidBytecode)? as usize;
            Ok((argc + 1, 1))
        }
        OpCode::CallMethod => {
            let argc = *bytecode.get(ip + 3).ok_or(ErrorCode::InvalidBytecode)? as usize;
            Ok((argc + 1, 1))
        }
        OpCode::CallOdu | OpCode::CallOduFast => {
            let arity = *bytecode.get(ip + 4).ok_or(ErrorCode::InvalidBytecode)? as usize;
            Ok((arity, 1))
        }
        OpCode::BuildList | OpCode::BuildSet => {
            let count = *bytecode.get(ip + 1).ok_or(ErrorCode::InvalidBytecode)? as usize;
            Ok((count, 1))
        }
        OpCode::BuildMap => {
            let count = *bytecode.get(ip + 1).ok_or(ErrorCode::InvalidBytecode)? as usize;
            Ok((count * 2, 1))
        }
        OpCode::MakeClosure => Ok((1, 1)),
        OpCode::Import => Ok((0, 1)),
        OpCode::Yield => Ok((0, 0)),
        OpCode::PropagateError => Ok((1, 1)),
        OpCode::Return => Ok((0, 0)),
        OpCode::Throw => Ok((1, 0)),
        OpCode::Halt => Ok((0, 0)),
        _ => opcode.stack_effect().ok_or(ErrorCode::InvalidOpCode),
    }
}

#[cfg(feature = "alloc")]
fn next_instruction_ip(bytecode: &[u8], ip: usize) -> Result<usize, ErrorCode> {
    let opcode = OpCode::from_u8(bytecode[ip]).ok_or(ErrorCode::InvalidOpCode)?;
    match opcode {
        OpCode::DefineClass => Err(ErrorCode::InvalidOpCode),
        OpCode::MakeClosure => {
            let upvalues = *bytecode.get(ip + 1).ok_or(ErrorCode::InvalidBytecode)? as usize;
            let next = ip + 2 + upvalues * 3;
            if next > bytecode.len() {
                return Err(ErrorCode::InvalidBytecode);
            }
            Ok(next)
        }
        _ => {
            let operand_len = opcode.operand_bytes().ok_or(ErrorCode::InvalidOpCode)?;
            let next = ip + 1 + operand_len;
            if next > bytecode.len() {
                return Err(ErrorCode::InvalidBytecode);
            }
            Ok(next)
        }
    }
}

#[cfg(feature = "alloc")]
fn verify_region_stack_depths(
    bytecode: &[u8],
    start: usize,
    end: usize,
    initial_depth: usize,
) -> Result<(), ErrorCode> {
    if start >= end {
        return Ok(());
    }
    let mut depths: Vec<Option<usize>> = alloc::vec![None; bytecode.len()];
    let mut worklist: Vec<(usize, usize)> = alloc::vec![(start, initial_depth)];

    while let Some((ip, depth)) = worklist.pop() {
        if ip < start || ip >= end {
            continue;
        }
        if let Some(prev) = depths[ip] {
            if prev != depth {
                return Err(ErrorCode::InvalidBytecode);
            }
            continue;
        }
        depths[ip] = Some(depth);

        let opcode = OpCode::from_u8(bytecode[ip]).ok_or(ErrorCode::InvalidOpCode)?;
        let (pops, pushes) = stack_effect_at(bytecode, ip)?;
        if depth < pops {
            return Err(ErrorCode::InvalidBytecode);
        }
        let next_depth = depth - pops + pushes;
        let fallthrough = next_instruction_ip(bytecode, ip)?;

        match opcode {
            OpCode::Halt | OpCode::Return | OpCode::TailCall | OpCode::Throw => {}
            OpCode::Jump => {
                let target = u32::from_le_bytes([
                    bytecode[ip + 1],
                    bytecode[ip + 2],
                    bytecode[ip + 3],
                    bytecode[ip + 4],
                ]) as usize;
                worklist.push((target, next_depth));
            }
            OpCode::JumpIfTrue | OpCode::JumpIfFalse => {
                let target = u32::from_le_bytes([
                    bytecode[ip + 1],
                    bytecode[ip + 2],
                    bytecode[ip + 3],
                    bytecode[ip + 4],
                ]) as usize;
                worklist.push((target, next_depth));
                worklist.push((fallthrough, next_depth));
            }
            OpCode::LtLocalIntJumpIfFalse => {
                let target = u32::from_le_bytes([
                    bytecode[ip + 11],
                    bytecode[ip + 12],
                    bytecode[ip + 13],
                    bytecode[ip + 14],
                ]) as usize;
                worklist.push((target, next_depth));
                worklist.push((fallthrough, next_depth));
            }
            OpCode::TryBegin => {
                let handler = u32::from_le_bytes([
                    bytecode[ip + 1],
                    bytecode[ip + 2],
                    bytecode[ip + 3],
                    bytecode[ip + 4],
                ]) as usize;
                worklist.push((handler, next_depth + 1));
                worklist.push((fallthrough, next_depth));
            }
            OpCode::FinallyBegin => {
                let handler = u32::from_le_bytes([
                    bytecode[ip + 1],
                    bytecode[ip + 2],
                    bytecode[ip + 3],
                    bytecode[ip + 4],
                ]) as usize;
                worklist.push((handler, next_depth));
                worklist.push((fallthrough, next_depth));
            }
            _ => {
                worklist.push((fallthrough, next_depth));
            }
        }
    }

    Ok(())
}

#[cfg(feature = "alloc")]
fn collect_push_fn_arities(bytecode: &[u8]) -> Result<Vec<(u32, usize)>, ErrorCode> {
    let mut out = Vec::new();
    let mut ip = 0;
    while ip < bytecode.len() {
        let opcode = OpCode::from_u8(bytecode[ip]).ok_or(ErrorCode::InvalidOpCode)?;
        if opcode == OpCode::PushFn {
            if ip + 8 >= bytecode.len() {
                return Err(ErrorCode::InvalidBytecode);
            }
            let start_ip = u32::from_le_bytes([
                bytecode[ip + 3],
                bytecode[ip + 4],
                bytecode[ip + 5],
                bytecode[ip + 6],
            ]);
            let arity = bytecode[ip + 7] as usize;
            out.push((start_ip, arity));
        }
        ip = next_instruction_ip(bytecode, ip)?;
    }
    Ok(out)
}

/// Validates instruction boundaries, jump targets, local-slot bounds, and
/// operand-stack heights across all reachable blocks in `bytecode`.
#[cfg(feature = "alloc")]
pub fn validate_stack_depths(bytecode: &[u8], frames: &[FnFrameSpan]) -> Result<(), ErrorCode> {
    validate_bytecode_frames(bytecode, frames)?;
    if bytecode.is_empty() {
        return Ok(());
    }
    if frames.is_empty() {
        return verify_region_stack_depths(bytecode, 0, bytecode.len(), 0);
    }
    let fn_arities = collect_push_fn_arities(bytecode)?;
    for frame in frames {
        let arity = fn_arities
            .iter()
            .find(|(start, _)| *start == frame.start_ip)
            .map(|(_, a)| *a)
            .unwrap_or(0);
        verify_region_stack_depths(
            bytecode,
            frame.start_ip as usize,
            frame.end_ip as usize,
            arity,
        )?;
    }
    // Also verify top-level entry from IP 0 up to the first frame (or end if top-level jumps past frames).
    verify_region_stack_depths(bytecode, 0, bytecode.len(), 0)
}

/// Abstract operand type tracked by [`validate_typed_bytecode`].
#[cfg(feature = "alloc")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StackType {
    Any,
    Int,
    Float,
    Bool,
    Str,
    Ptr,
    Null,
    Fn,
    List,
    Map,
    Set,
}

#[cfg(feature = "alloc")]
impl StackType {
    fn join(self, other: Self) -> Self {
        if self == other { self } else { Self::Any }
    }

    fn is_numeric(self) -> bool {
        matches!(self, Self::Any | Self::Int | Self::Float)
    }

    fn is_ptr(self) -> bool {
        matches!(self, Self::Any | Self::Ptr)
    }

    fn is_comparable(self) -> bool {
        matches!(self, Self::Any | Self::Int | Self::Float | Self::Str)
    }
}

#[cfg(feature = "alloc")]
fn join_stacks(a: &[StackType], b: &[StackType]) -> Result<Vec<StackType>, ErrorCode> {
    if a.len() != b.len() {
        return Err(ErrorCode::InvalidBytecode);
    }
    Ok(a.iter().zip(b.iter()).map(|(x, y)| x.join(*y)).collect())
}

#[cfg(feature = "alloc")]
fn step_stack_types(
    bytecode: &[u8],
    ip: usize,
    stack: &mut Vec<StackType>,
) -> Result<(), ErrorCode> {
    let opcode = OpCode::from_u8(bytecode[ip]).ok_or(ErrorCode::InvalidOpCode)?;
    match opcode {
        OpCode::PushNull => stack.push(StackType::Null),
        OpCode::PushTrue | OpCode::PushFalse => stack.push(StackType::Bool),
        OpCode::PushInt => stack.push(StackType::Int),
        OpCode::PushFloat => stack.push(StackType::Float),
        OpCode::PushStr => stack.push(StackType::Str),
        OpCode::PushFn | OpCode::MakeClosure => {
            if opcode == OpCode::MakeClosure {
                let upvalues = bytecode[ip + 1] as usize;
                let (pops, _) = (upvalues + 1, 1usize);
                if stack.len() < pops {
                    return Err(ErrorCode::InvalidBytecode);
                }
                stack.truncate(stack.len() - pops);
            }
            stack.push(StackType::Fn);
        }
        OpCode::Ref => stack.push(StackType::Ptr),
        OpCode::Dup => {
            let top = *stack.last().ok_or(ErrorCode::InvalidBytecode)?;
            stack.push(top);
        }
        OpCode::Swap => {
            let len = stack.len();
            if len < 2 {
                return Err(ErrorCode::InvalidBytecode);
            }
            stack.swap(len - 1, len - 2);
        }
        OpCode::Neg => {
            let v = stack.pop().ok_or(ErrorCode::InvalidBytecode)?;
            if !v.is_numeric() {
                return Err(ErrorCode::InvalidBytecode);
            }
            stack.push(v);
        }
        OpCode::Add => {
            let rhs = stack.pop().ok_or(ErrorCode::InvalidBytecode)?;
            let lhs = stack.pop().ok_or(ErrorCode::InvalidBytecode)?;
            let out = match (lhs, rhs) {
                (StackType::Ptr, _)
                | (_, StackType::Ptr)
                | (StackType::Fn, _)
                | (_, StackType::Fn) => {
                    return Err(ErrorCode::InvalidBytecode);
                }
                (StackType::Int, StackType::Int) => StackType::Int,
                (StackType::Float, StackType::Float | StackType::Int)
                | (StackType::Int, StackType::Float) => StackType::Float,
                (StackType::Str, _) | (_, StackType::Str) => StackType::Str,
                (StackType::List, StackType::List) => StackType::List,
                _ => StackType::Any,
            };
            stack.push(out);
        }
        OpCode::Sub | OpCode::Mul | OpCode::Div | OpCode::Mod | OpCode::Pow => {
            let rhs = stack.pop().ok_or(ErrorCode::InvalidBytecode)?;
            let lhs = stack.pop().ok_or(ErrorCode::InvalidBytecode)?;
            if !lhs.is_numeric() || !rhs.is_numeric() {
                return Err(ErrorCode::InvalidBytecode);
            }
            let out = match (lhs, rhs) {
                (StackType::Int, StackType::Int) => StackType::Int,
                (StackType::Float, StackType::Float | StackType::Int)
                | (StackType::Int, StackType::Float) => StackType::Float,
                _ => StackType::Any,
            };
            stack.push(out);
        }
        OpCode::Lt | OpCode::Le | OpCode::Gt | OpCode::Ge => {
            let rhs = stack.pop().ok_or(ErrorCode::InvalidBytecode)?;
            let lhs = stack.pop().ok_or(ErrorCode::InvalidBytecode)?;
            if !lhs.is_comparable() || !rhs.is_comparable() {
                return Err(ErrorCode::InvalidBytecode);
            }
            stack.push(StackType::Bool);
        }
        OpCode::Eq | OpCode::Ne => {
            let _ = stack.pop().ok_or(ErrorCode::InvalidBytecode)?;
            let _ = stack.pop().ok_or(ErrorCode::InvalidBytecode)?;
            stack.push(StackType::Bool);
        }
        OpCode::Not => {
            let _ = stack.pop().ok_or(ErrorCode::InvalidBytecode)?;
            stack.push(StackType::Bool);
        }
        OpCode::Load32 | OpCode::Load8 | OpCode::Load16 => {
            let addr = stack.pop().ok_or(ErrorCode::InvalidBytecode)?;
            if !addr.is_ptr() {
                return Err(ErrorCode::InvalidBytecode);
            }
            stack.push(StackType::Any);
        }
        OpCode::Store32 | OpCode::Store8 | OpCode::Store16 => {
            let addr = stack.pop().ok_or(ErrorCode::InvalidBytecode)?;
            let _val = stack.pop().ok_or(ErrorCode::InvalidBytecode)?;
            if !addr.is_ptr() {
                return Err(ErrorCode::InvalidBytecode);
            }
        }
        OpCode::BuildList | OpCode::PushList => {
            let (pops, _) = stack_effect_at(bytecode, ip)?;
            if stack.len() < pops {
                return Err(ErrorCode::InvalidBytecode);
            }
            stack.truncate(stack.len() - pops);
            stack.push(StackType::List);
        }
        OpCode::BuildMap | OpCode::PushMap => {
            let (pops, _) = stack_effect_at(bytecode, ip)?;
            if stack.len() < pops {
                return Err(ErrorCode::InvalidBytecode);
            }
            stack.truncate(stack.len() - pops);
            stack.push(StackType::Map);
        }
        OpCode::BuildSet => {
            let (pops, _) = stack_effect_at(bytecode, ip)?;
            if stack.len() < pops {
                return Err(ErrorCode::InvalidBytecode);
            }
            stack.truncate(stack.len() - pops);
            stack.push(StackType::Set);
        }
        _ => {
            let (pops, pushes) = stack_effect_at(bytecode, ip)?;
            if stack.len() < pops {
                return Err(ErrorCode::InvalidBytecode);
            }
            stack.truncate(stack.len() - pops);
            for _ in 0..pushes {
                stack.push(StackType::Any);
            }
        }
    }
    Ok(())
}

#[cfg(feature = "alloc")]
fn verify_region_stack_types(
    bytecode: &[u8],
    start_ip: usize,
    end_ip: usize,
    initial_depth: usize,
) -> Result<(), ErrorCode> {
    let mut visited: Vec<Option<Vec<StackType>>> = alloc::vec![None; bytecode.len() + 1];
    let mut worklist = Vec::new();
    worklist.push((start_ip, alloc::vec![StackType::Any; initial_depth]));

    while let Some((ip, mut stack)) = worklist.pop() {
        if ip >= end_ip || ip >= bytecode.len() {
            continue;
        }
        if let Some(prev) = &visited[ip] {
            let joined = join_stacks(prev, &stack)?;
            if &joined == prev {
                continue;
            }
            visited[ip] = Some(joined.clone());
            stack = joined;
        } else {
            visited[ip] = Some(stack.clone());
        }

        let opcode = OpCode::from_u8(bytecode[ip]).ok_or(ErrorCode::InvalidOpCode)?;
        if matches!(
            opcode,
            OpCode::Return | OpCode::Halt | OpCode::Throw | OpCode::FinallyEnd
        ) {
            step_stack_types(bytecode, ip, &mut stack)?;
            continue;
        }

        step_stack_types(bytecode, ip, &mut stack)?;
        let fallthrough = next_instruction_ip(bytecode, ip)?;

        match opcode {
            OpCode::Jump => {
                let target = u32::from_le_bytes([
                    bytecode[ip + 1],
                    bytecode[ip + 2],
                    bytecode[ip + 3],
                    bytecode[ip + 4],
                ]) as usize;
                worklist.push((target, stack));
            }
            OpCode::JumpIfFalse | OpCode::JumpIfTrue => {
                let target = u32::from_le_bytes([
                    bytecode[ip + 1],
                    bytecode[ip + 2],
                    bytecode[ip + 3],
                    bytecode[ip + 4],
                ]) as usize;
                worklist.push((target, stack.clone()));
                worklist.push((fallthrough, stack));
            }
            OpCode::LtLocalIntJumpIfFalse => {
                let target = u32::from_le_bytes([
                    bytecode[ip + 11],
                    bytecode[ip + 12],
                    bytecode[ip + 13],
                    bytecode[ip + 14],
                ]) as usize;
                worklist.push((target, stack.clone()));
                worklist.push((fallthrough, stack));
            }
            OpCode::TryBegin => {
                let handler = u32::from_le_bytes([
                    bytecode[ip + 1],
                    bytecode[ip + 2],
                    bytecode[ip + 3],
                    bytecode[ip + 4],
                ]) as usize;
                let mut handler_stack = stack.clone();
                handler_stack.push(StackType::Any);
                worklist.push((handler, handler_stack));
                worklist.push((fallthrough, stack));
            }
            OpCode::FinallyBegin => {
                let handler = u32::from_le_bytes([
                    bytecode[ip + 1],
                    bytecode[ip + 2],
                    bytecode[ip + 3],
                    bytecode[ip + 4],
                ]) as usize;
                worklist.push((handler, stack.clone()));
                worklist.push((fallthrough, stack));
            }
            _ => {
                worklist.push((fallthrough, stack));
            }
        }
    }

    Ok(())
}

/// Validates instruction boundaries, jump targets, local-slot bounds, operand-stack
/// heights, and provable operand types (e.g. rejecting non-numeric arithmetic or
/// non-pointer loads/stores) across all reachable blocks in `bytecode`.
#[cfg(feature = "alloc")]
pub fn validate_typed_bytecode(bytecode: &[u8], frames: &[FnFrameSpan]) -> Result<(), ErrorCode> {
    validate_stack_depths(bytecode, frames)?;
    if bytecode.is_empty() {
        return Ok(());
    }
    if frames.is_empty() {
        return verify_region_stack_types(bytecode, 0, bytecode.len(), 0);
    }
    let fn_arities = collect_push_fn_arities(bytecode)?;
    for frame in frames {
        let arity = fn_arities
            .iter()
            .find(|(start, _)| *start == frame.start_ip)
            .map(|(_, a)| *a)
            .unwrap_or(0);
        verify_region_stack_types(
            bytecode,
            frame.start_ip as usize,
            frame.end_ip as usize,
            arity,
        )?;
    }
    verify_region_stack_types(bytecode, 0, bytecode.len(), 0)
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
