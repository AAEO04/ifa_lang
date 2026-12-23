#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if ifa_bytecode::validate_bytecode(data).is_ok() {
        let mut bc = ifa_vm::Bytecode::new("fuzz");
        bc.code = data.to_vec();
        let mut vm = ifa_vm::IfaVM::sandboxed(200);
        let _ = vm.execute(&bc);
    }
    if let Ok(bc) = ifa_vm::Bytecode::from_bytes(data)
        && ifa_bytecode::validate_bytecode(&bc.code).is_ok()
    {
        let mut vm = ifa_vm::IfaVM::sandboxed(200);
        let _ = vm.execute(&bc);
    }
});
