//! # Iroke - The Tapper (Dispatcher)
//!
//! Iroke implements the high-performance dispatch loop for the Ifá-Lang VM.
//! It replaces the previous "BatchSorter" design with a direct, inline dispatcher.
//!
//! "We tap the board to invoke the presence." - Cultural Metaphor for Instruction Fetch.

use crate::bytecode::{Bytecode, OpCode};
use crate::error::{IfaError, IfaResult};
use crate::vm::IfaVM;

/// The Tapper - Drives the VM Cycle using a register-cached instruction pointer.
///
/// It "taps" (fetches) the next instruction from the bytecode.
/// This function is marked `always_inline` to ensure it is embedded directly into the loop.
#[inline(always)]
pub fn tap_at(vm: &mut IfaVM, bytecode: &Bytecode, ip: &mut usize) -> IfaResult<OpCode> {
    // 1. Check for Interrupts (GC, Signals) - "Clearing the Board"
    // We check using the dynamic GC interval mask to amortize the cost.
    if vm.gc_enabled && vm.ticks > 0 && (vm.ticks & vm.opon_size.gc_mask()) == 0 {
        ifa_types::gc::collect_cycles();
    }

    if let Some(ref mut fuel) = vm.fuel
        && let Err((budget, spent)) = fuel.consume(1)
    {
        return Err(IfaError::FuelExhausted { budget, spent });
    }
    vm.ticks = vm.ticks.wrapping_add(1);

    // 2. Fetch (Tap) the next instruction
    if *ip >= bytecode.code.len() {
        return Err(IfaError::Runtime(
            "Instruction Pointer Out of Bounds".into(),
        ));
    }

    let byte = bytecode.code[*ip];
    *ip += 1;

    // 3. Decode
    OpCode::from_u8(byte)
        .ok_or_else(|| IfaError::Runtime(format!("Invalid OpCode: 0x{:02X}", byte)))
}

/// Convenience wrapper for callers that keep `ip` in `vm.ctx.ip`.
#[inline(always)]
pub fn tap(vm: &mut IfaVM, bytecode: &Bytecode) -> IfaResult<OpCode> {
    let mut ip = vm.ctx.ip;
    let res = tap_at(vm, bytecode, &mut ip);
    vm.ctx.ip = ip;
    res
}
