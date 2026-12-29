# Ifá VM (ifa-vm)

The **Ifá VM** is the high-performance execution engine for Ifá-Lang. It handles the **Iroke** (Action) role—taking the analyzed bytecode from the compiler and "striking" the hardware via the **ifa-infra** layer.

As of the Phase 2 Unification, this VM is the **singular execution path** for the entire language, powering everything from the interactive REPL to production-grade distributed clusters.

## Core Responsibilities

- **Bytecode Dispatch**: Rapidly fetches and executes opcodes using an optimized stack-based architecture.
- **Capability Enforcement**: Performs real-time `Ofun` capability checks before every effectful domain call.
- **Domain Dispatch**: Routes effectful calls through the attached `OduRegistry` to `ifa-std` domains.
- **REPL Hot-Patching**: Supports the dynamic injection of new bytecode into a running session without state loss.

## Performance Architecture

### 1. Iroke Dispatcher (vm_iroke.rs)
The core loop uses a "Tapper" pattern (Instruction Fetch) that is optimized for branch prediction and zero-overhead dispatch. 

### 2. The Ikin Constant Pool (vm_ikin.rs)
All strings and complex constants are interned into a shared pool. This reduces memory pressure and allows for O(1) comparison speeds.

### 3. Indirection Tables
To support the dynamic nature of a REPL without sacrificing production speed, the VM uses indirection slots for user-redefinable functions. 
*   **REPL Mode**: Calls go through the table, allowing for on-the-fly redefinitions.
*   **Production Mode**: Calls are direct to memory, maximizing hardware throughput.

## Security & Sandboxing

The VM is inherently "Capability-Aware." Before executing any "Effectful" instruction (like a file write or a network call), it verifies that the current context possesses the necessary `Ofun` capability.

If a program tries to call a domain it hasn't been granted access to, the VM halts execution with a detailed **Ìwòrì** (Mirror) diagnostic, explaining the violation.

## Hardware Integration

The VM does not talk to hardware directly — it dispatches through `OduRegistry` (e.g. `ifa_std::vm_registry::StdRegistry`). The heavy lifting is done by `ifa-infra`:

- **CPU**: Parallel task execution via Rayon (`parallel` feature), reached through **Ọ̀bàrà** (Domain 6).
- **GPU**: Compute and Graphics via WGPU (Metal/Vulkan/DX12) through `ifa-infra::GpuContext` (`gpu` / `gpu_native`).
- **Storage**: Persistence via `ifa-infra::OduStore` (`persistence` feature), reached through **Òdí** (Domain 3).

## Notable API

```rust
use ifa_vm::{IfaVM, Bytecode};

let mut vm = IfaVM::new();                    // vm.rs:445
vm.with_registry(Box::new(registry));         // attach an OduRegistry for effectful bytecode
vm.sandboxed(fuel);                           // fuel-metered construction
let result = vm.execute_to_completion(&bc)?;  // vm.rs:1008

// Deterministic snapshot / resume for witness replay
let snap: Vec<u8> = vm.snapshot(&bc)?;        // vm.rs:637
let resumed = IfaVM::resume(&snap, &bc)?;     // vm.rs:650
```

## Usage

### Running a Bytecode File
```bash
ifa runb path/to/program.ifab
```
*(Note: `ifa runb` re-parses the matching `.ifa` source for Babalawo verification unless `--force` is passed.)*

### Embedding in Rust
```rust
use ifa_vm::{IfaVM, Bytecode};

let mut vm = IfaVM::new();
// Attach an OduRegistry (e.g., ifa_std::vm_registry::StdRegistry) for effectful bytecode
let result = vm.execute_to_completion(&my_bytecode)?;
```

### Bytecode Format

`.ifab` files are **format version 5** (`ifa-bytecode::format::VERSION`). The embedded `.bin` format uses magic `IFAE` and version 2.
