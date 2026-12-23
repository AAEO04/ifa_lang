//! Headless Ifá-VM guest module for OmniBox (`wasm32-unknown-unknown`).
//!
//! This crate compiles a minimal `IfaVM` without WASI, filesystem, or OS threads.
//! All side effects cross a single host import (`crossroads::call`).

use ifa_types::{IfaError, IfaResult, IfaValue};
use ifa_vm::bytecode::Bytecode;
use ifa_vm::native::{OduRegistry, VmContext};
use ifa_vm::vm::IfaVM;
use serde::{Deserialize, Serialize};

/// Reserved method name sent over `crossroads::call` for opcode-level effect checks.
pub const CROSSROADS_CHECK_EFFECT: &str = "__check_effect__";
/// Reserved method name sent over `crossroads::call` for runtime Èèwọ̀ taboo registration.
pub const CROSSROADS_REGISTER_TABOO: &str = "__register_taboo__";

/// Outcome returned by `run_bytecode` from the Wasm guest to OmniBox.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GuestRunResult {
    /// Formatted final value if execution succeeded.
    pub ok: Option<String>,
    /// Error message if execution failed.
    pub error: Option<String>,
    /// Hex-encoded `WitnessLog` chain head after execution.
    pub witness_head: Option<String>,
}

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "crossroads")]
unsafe extern "C" {
    #[link_name = "call"]
    fn crossroads_host_call(
        domain_id: u32,
        method_ptr: u32,
        method_len: u32,
        args_ptr: u32,
        args_len: u32,
        out_ptr: u32,
        out_cap: u32,
    ) -> i32;
}

fn invoke_crossroads(domain_id: u32, method: &str, args_bytes: &[u8]) -> IfaResult<Vec<u8>> {
    #[cfg(target_arch = "wasm32")]
    {
        let mut cap = 4096usize;
        loop {
            let mut out = vec![0u8; cap];
            let rc = unsafe {
                crossroads_host_call(
                    domain_id,
                    method.as_ptr() as u32,
                    method.len() as u32,
                    args_bytes.as_ptr() as u32,
                    args_bytes.len() as u32,
                    out.as_mut_ptr() as u32,
                    out.len() as u32,
                )
            };
            if rc >= 0 {
                let len = rc as usize;
                out.truncate(len);
                return Ok(out);
            }
            // Convention: negative return < -1 means -(required_capacity)
            let needed = (-rc) as usize;
            if needed > cap && needed <= 16 * 1024 * 1024 {
                cap = needed;
                continue;
            }
            return Err(IfaError::Runtime(format!(
                "crossroads host rejected {method} on domain {domain_id} (code {rc})"
            )));
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (domain_id, method, args_bytes);
        Err(IfaError::Runtime(
            "crossroads host is only available inside OmniBox wasm32 guest".to_string(),
        ))
    }
}

/// `OduRegistry` implementation that forwards every Odù call and effect check
/// across the single `crossroads::call` host gate.
#[derive(Clone, Default)]
pub struct CrossroadsRegistry;

impl OduRegistry for CrossroadsRegistry {
    fn call(
        &self,
        domain_id: u8,
        method_name: &str,
        args: Vec<IfaValue>,
        ctx: &mut VmContext,
    ) -> IfaResult<IfaValue> {
        let payload = (ctx.vm.ticks as u64, args);
        let args_bytes = bincode::serialize(&payload)
            .map_err(|e| IfaError::Runtime(format!("Failed to serialize args: {e}")))?;
        let resp = invoke_crossroads(domain_id as u32, method_name, &args_bytes)?;
        let decoded: std::result::Result<IfaValue, String> = bincode::deserialize(&resp)
            .map_err(|e| IfaError::Runtime(format!("Invalid crossroads response: {e}")))?;
        decoded.map_err(IfaError::Runtime)
    }

    fn register_taboo(&self, source_domain: u8, target_domain: u8) {
        let _ = invoke_crossroads(
            source_domain as u32,
            CROSSROADS_REGISTER_TABOO,
            &[target_domain],
        );
    }

    fn check_effect(&self, domain_id: u8) -> IfaResult<()> {
        let resp = invoke_crossroads(domain_id as u32, CROSSROADS_CHECK_EFFECT, &[])?;
        let decoded: std::result::Result<(), String> = bincode::deserialize(&resp)
            .map_err(|e| IfaError::Runtime(format!("Invalid check_effect response: {e}")))?;
        decoded.map_err(IfaError::Runtime)
    }

    fn clone_registry(&self) -> Box<dyn OduRegistry> {
        Box::new(self.clone())
    }
}

/// Execute serialized `Bytecode` inside a headless `IfaVM` with witness recording.
pub fn execute_guest_bytecode(bytecode_bytes: &[u8], fuel: u64, quantum: u64) -> GuestRunResult {
    let bytecode: Bytecode = match bincode::deserialize(bytecode_bytes) {
        Ok(bc) => bc,
        Err(e) => {
            return GuestRunResult {
                ok: None,
                error: Some(format!("Invalid bytecode payload: {e}")),
                witness_head: None,
            };
        }
    };

    let mut vm = IfaVM::new()
        .with_witness_record(&bytecode)
        .with_registry(Box::new(CrossroadsRegistry));
    if fuel > 0 {
        vm.set_fuel(fuel);
    }
    if quantum > 0 {
        vm = vm.with_task_quantum(quantum as usize);
    }

    let exec_res = vm.execute_to_completion(&bytecode);
    let witness_head = vm
        .witness_log()
        .map(|log| log.chain_head.iter().map(|b| format!("{b:02x}")).collect());

    match exec_res {
        Ok(val) => {
            let ok = if matches!(val, IfaValue::Null) {
                None
            } else {
                Some(val.to_string())
            };
            GuestRunResult {
                ok,
                error: None,
                witness_head,
            }
        }
        Err(e) => {
            let bt = vm.format_backtrace(&bytecode);
            GuestRunResult {
                ok: None,
                error: Some(format!("{e}\nBacktrace:\n{bt}")),
                witness_head,
            }
        }
    }
}

/// Allocate `len` bytes in guest linear memory for the OmniBox host.
#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut buf = Vec::<u8>::with_capacity(len.max(1));
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

/// Free a buffer previously returned by `alloc`.
///
/// # Safety
/// `ptr` must have been allocated by `alloc(len)` and not yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        unsafe {
            let _ = Vec::from_raw_parts(ptr, 0, len.max(1));
        }
    }
}

/// Run serialized `Bytecode` and write `bincode(&GuestRunResult)` into `out_ptr..out_ptr+out_cap`.
///
/// Returns `>= 0` (bytes written) on success, or `-(required_bytes)` if `out_cap` is too small.
///
/// # Safety
/// `bc_ptr` must be valid for `bc_len` bytes and `out_ptr` must be valid for `out_cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn run_bytecode(
    bc_ptr: *const u8,
    bc_len: usize,
    fuel: u64,
    quantum: u64,
    out_ptr: *mut u8,
    out_cap: usize,
) -> i32 {
    let bc_slice = unsafe { std::slice::from_raw_parts(bc_ptr, bc_len) };
    let result = execute_guest_bytecode(bc_slice, fuel, quantum);
    let encoded = match serde_json::to_vec(&result) {
        Ok(v) => v,
        Err(_) => return -1,
    };
    if encoded.len() > out_cap {
        return -(encoded.len() as i32);
    }
    let out_slice = unsafe { std::slice::from_raw_parts_mut(out_ptr, out_cap) };
    out_slice[..encoded.len()].copy_from_slice(&encoded);
    encoded.len() as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use ifa_vm::bytecode::OpCode;

    #[test]
    fn pure_bytecode_executes_and_records_witness_head() {
        let mut bc = Bytecode::new("guest_test.ifa");
        bc.code.push(OpCode::PushInt as u8);
        bc.code.extend_from_slice(&42i64.to_le_bytes());
        bc.code.push(OpCode::Return as u8);
        let bytes = bincode::serialize(&bc).unwrap();

        let res = execute_guest_bytecode(&bytes, 10_000, 0);
        assert_eq!(res.error, None);
        assert_eq!(res.ok.as_deref(), Some("42"));
        assert!(res.witness_head.is_some());
    }

    #[test]
    fn runtime_error_includes_backtrace() {
        let mut bc = Bytecode::new("guest_err_test.ifa");
        bc.code.push(OpCode::PushInt as u8);
        bc.code.extend_from_slice(&1i64.to_le_bytes());
        bc.code.push(OpCode::PushInt as u8);
        bc.code.extend_from_slice(&0i64.to_le_bytes());
        bc.code.push(OpCode::Div as u8);
        bc.code.push(OpCode::Return as u8);
        let bytes = bincode::serialize(&bc).unwrap();

        let res = execute_guest_bytecode(&bytes, 10_000, 0);
        let err = res.error.expect("expected division by zero error");
        assert!(
            err.contains("Backtrace:"),
            "expected backtrace in guest error, got: {err}"
        );
    }
}
