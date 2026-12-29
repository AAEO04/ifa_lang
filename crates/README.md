# Ifá-Lang Workspace (crates/)

This workspace contains the Rust implementation of the Ifá-Lang ecosystem. It is designed around a **Decoupled Architecture** to ensure high-performance, modularity, and cross-platform safety.

## 🏛️ Core Architecture

The system is divided into three distinct execution layers:

| Layer | Concept | Crates | Role |
| :--- | :--- | :--- | :--- |
| **Analysis** | **Ikin** (Wisdom) | `ifa-babalawo`, `ifa-parser` | Static analysis, constant evaluation, and safety validation. |
| **Translation** | **Forge** | `ifa-compiler`, `ifa-bytecode`, `ifa-transpiler` | Transforming AST into optimized execution formats. |
| **Execution** | **Iroke** (Action) | `ifa-vm`, `ifa-std`, `ifa-embedded` | Striking the hardware and enforcing sandboxed capabilities. |

## 📦 Crate Registry

### Core Execution
- **`ifa-vm`**: High-performance stack-based bytecode engine. The "Iroke" wand.
- **`ifa-compiler`**: AST-to-Bytecode compiler with support for incremental REPL injection.
- **`ifa-bytecode`**: The binary interface definition. 100% stable, `no_std` compatible.
- **`ifa-types`**: Shared type system (IfaValue) and Odù domain definitions.

### Frontend & Analysis
- **`ifa-parser`**: High-speed parser generating the canonical Abstract Syntax Tree.
- **`ifa-babalawo`**: LSP engine and Partial Evaluator. Handles "Constant Divination."
- **`ifa-fmt`**: Source code formatter and stylistic enforcer.

### Platforms & Tools
- **`ifa-std`**: The standard library (16 Odù domains + `Coop` FFI + `Opele` reserved), backed by `ifa-infra`.
- **`ifa-infra`**: Native host infrastructure (`CpuContext`, `GpuContext`, `OduStore`, `SysRuntime`, kernel sysinfo).
- **`ifa-cli`**: The unified command-line tool — 25 subcommands (`ifa run`, `check`, `pack`, `build`, `oja`, `repl`, `cert`, `witness-diff`, `explain`, …).
- **`ifa-runner-core`**: Minimal governed `IFAPACK\0` VM runtime stub (no parser, compiler, `wgpu`, or `wasmtime`).
- **`ifa-sandbox`**: Wasmtime-based `OmniBox` isolation sandbox for untrusted bytecode and `Coop.load`.
- **`ifa-wasm`** / **`ifa-wasm-guest`**: Browser `wasm-bindgen` bindings and OmniBox Wasm sandbox guest.
- **`ifa-sdk`** / **`ifa-py`**: Shared Rust embedding SDK and Python (PyO3) bindings.
- **`ifa-embedded`** / **`ifa-firmware-template`**: `no_std` runtime and firmware template for microcontrollers (`esp32`, `stm32`, `rp2040`).
- **`ifa-macros`** / **`ifa-installer-core`** / **`ifa-installer-gui`**: Procedural macros and cross-platform installers.

## 🛠️ Building & Testing

```bash
# Build the entire workspace
cargo build --workspace

# Run the full test suite (including drift tests)
cargo test --workspace

# Run the CLI locally
cargo run -p ifa-cli -- --help
```

## 📜 Standard Library (16 Odù + `Coop`)

The `ifa-std` crate implements the high-level API. Every domain has a stable ID (`vm_registry.rs`) and a 4-bit binary pattern (`OduDomain::binary()`):

| ID | Bits | Domain | Name | Purpose |
| :--- | :--- | :--- | :--- | :--- |
| 0 | `1111` | **Ògbe** | Source | System lifecycle, CLI args, host metrics |
| 1 | `0000` | **Ọ̀yẹ̀kú** | Exit | Process exit, sleep |
| 2 | `0110` | **Ìwòrì** | Time | Time and DateTime |
| 3 | `1001` | **Òdí** | Seal | Files, database, KV persistence |
| 4 | `1100` | **Ìrosù** | Console | Console I/O, logging, audio |
| 5 | `0011` | **Ọ̀wọ́nrín** | Random | Randomness |
| 6 | `1000` | **Ọ̀bàrà** | Multiplier | Math, data-parallel CPU compute |
| 7 | `0001` | **Ọ̀kànràn** | Errors | Errors, assertions |
| 8 | `1110` | **Ògúndá** | Arrays | Arrays, collections |
| 9 | `0111` | **Ọ̀sá** | Flow | Async, actors, parallelism |
| 10 | `0100` | **Ìká** | Strings | Strings, JSON, regex |
| 11 | `0010` | **Òtúúrúpọ̀n** | Parsing | Math (sub, div), parsing |
| 12 | `1011` | **Òtúrá** | Messenger | Networking, HTTP |
| 13 | `1101` | **Ìrẹtẹ̀** | Crypto | Cryptography, hashing, compression |
| 14 | `1010` | **Ọ̀ṣẹ́** | Painter | Graphics, TUI |
| 15 | `0101` | **Òfún** | Permissions | Permissions, reflection |
| 16 | — | **Àjọṣe (`Coop`)** | Bridge | Non-Odù FFI host bridge (L2-gated by `Ofun::Bridge`) |

**Ọpẹlẹ (`Opele`)** is a reserved pseudo-domain for the 240 derived Odù — no method surface yet.

Low-level substrates (`CpuContext`, `GpuContext`, `OduStore`, `SysRuntime`) live in `ifa-infra`, not in `OduDomain`.

## 🛡️ Security Model (#opon)

Ifá-Lang utilizes **Capability-Based Security**. Access to hardware (via `ifa-std` or `ifa-infra`) is gated by the **#opon** (Calabash) configuration.
1.  **Validation**: `ifa-babalawo` checks resource requirements at build-time.
2.  **Enforcement**: `ifa-vm` verifies capabilities in the hot-path before every domain call.

## 🚀 Performance Strategy

1.  **Zero-Copy UMA**: Optimized for Unified Memory architectures (Apple Silicon/APUs).
2.  **Constant Folding**: Babalawo evaluates constant expressions during the "Wisdom" phase.
3.  **Slab Allocation**: Using `ifa-infra` slab pools to avoid the system `malloc` in the VM.
