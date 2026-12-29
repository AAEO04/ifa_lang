# Ifá Standard Library (ifa-std)

The **Ifá Standard Library** is the collection of core domains (Odù) that provide high-level functionality to Ifá-Lang programs. It acts as the "Service Layer" of the language, bridging the gap between user code and the raw power of the underlying hardware.

## Architectural Note: The `ifa-infra` Transition
As part of the **Hardening Phase**, the standard library is currently transitioning. High-performance, low-level Rust primitives (LSM-Trees, Task Graphs, WGPU wrappers) are being moved to the **`ifa-infra`** crate. `ifa-std` will remain as the idiomatic Ifá-Lang interface to these services.

## Core Domains (Odù)

The standard library is organized into the **16 canonical Odù domains** (`0–15` in `OduDomain`) plus **`Coop` (Domain 16)**, the non-Odù FFI host bridge:

- **Ògbe (Domain 0) - The Source**: System lifecycle, CLI args, host metrics.
- **Òdí (Domain 3) - The Seal**: Handles filesystem access and SQLite integration (`database` feature).
- **Ọ̀bàrà (Domain 6) - The Multiplier**: Math and data-parallel CPU compute (`parallel` feature via Rayon).
- **Ọ̀ṣẹ́ (Domain 14) - The Painter**: Handles TUI rendering (`tui` feature).
- **Àjọṣe (`Coop`, Domain 16)**: Non-Odù FFI host bridge, L2-gated by `Ofun::Bridge` (`wasm_ffi` feature).
- **Ọpẹlẹ (`Opele`)**: Reserved compound-Odù pseudo-domain (the 240 derived Odù). No method surface yet.

Compute, storage and system work live *inside* these domains rather than as separate hardware domains. The low-level Rust substrates they delegate to (`CpuContext`, `GpuContext`, `OduStore`, `SysRuntime`) live in `ifa-infra`.

## Hardware Philosophy

### 1. Unified Memory Awareness (UMA)
`ifa-std` is designed to be hardware-aware, enabling buffer sharing and GPU compute orchestration via `ifa-infra`.

### 2. Capability-Based Security
Access to effectful standard library domains is gated by `Ofun` `CapabilitySet` checks in `StdRegistry` and `Esu` (`TabooMatrix`). A module cannot access the filesystem (`Òdí`), network (`Òtúrá`), or bridges (`Coop`) unless granted.

### 3. Graceful Degradation
If a GPU is not available, compute workloads can fall back to CPU execution.

## Usage

Standard library domains are invoked directly or imported via `ìbà` (`iba`):

```ifa
ìbà Odi;

ayanmo content = Odi.ka("data.txt");
```

## Internal Structure

- `src/odu/`: The 16 Odù domains — `ogbe.rs`, `oyeku.rs`, `iwori.rs`, `odi.rs`, `irosu.rs`, `owonrin.rs`, `obara.rs`, `okanran.rs`, `ogunda.rs`, `osa.rs`, `ika.rs`, `oturupon.rs`, `otura.rs`, `irete.rs`, `ose.rs`, `ofun.rs`.
- `src/hardware/`: Hardware/runtime bridges into `ifa-infra` (`cpu.rs`, `gpu.rs`, `storage.rs`, `sys.rs`) — *not* `OduDomain` variants.
- `src/vm_registry.rs`: `StdRegistry` dispatch and `Coop` (Domain 16) host/Wasm FFI.
- `src/opele.rs`: Cryptographic divination chain.

## Bytecode Format

Bytecode emitted for these domains uses `.ifab` format **version 5** (`ifa-bytecode`, `format.rs:7`). The embedded `.bin` format uses magic `IFAE` and version 2.
