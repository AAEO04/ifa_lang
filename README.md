# Ifá-Lang: we are still working on the name  
maybe ifascript would have gone better or ba script ?
ill leave you 

**Ifá-Lang** is a high-performance, high-assurance systems programming language that bridges ancient philosophical principles with modern heterogeneous computing. It is designed for developers who demand both the speed of raw hardware and the safety of capability-based sandboxing.

## 🏛️ The Philosophy: Wisdom & Action

Ifá-Lang architecture is divided into two inseparable halves:
- **Ikin (The Wisdom)**: The **ifa-babalawo** analysis engine. It performs static analysis, scope validation, type inference, and Ìwà (balance) verification *before* execution.
- **Iroke (The Action)**: The **ifa-vm** execution engine. A high-speed, stack-based VM that dispatches to the standard library's Odù domains (16 + `Coop`), delegating heavy lifting to the `ifa-infra` hardware substrates.

## 🚀 Key Features

- **Unified VM Architecture**: A single, high-performance execution path for both REPL sessions and production binaries.
- **Bounded Memory (`#opon`) & Capability Security (`Ofun`)**: Explicit heap sizing profiles (`#opon kekere|arinrin|nla|ailopin`) combined with fine-grained capability enforcement via the Òfún domain and `CapabilitySet` on hosted tiers.
- **16 Odù Domains + `Coop`**: Standard library organized into 16 functional domains from **Ògbe** (system lifecycle) to **Òfún** (permissions), plus `Coop` (Domain 16) for FFI bridging. **Ọpẹlẹ** is reserved for the 240 derived Odù and has no method surface yet.
- **Ìwà Pẹ̀lẹ́ Diagnostics**: Error messages enriched with Yoruba proverbs via the `iwa_pele` system, guiding developers toward better architectural "character".
- **Àṣẹ Certificates & Witness Replay**: `ifa cert` mints/delegates capability-attenuating certificates; `ifa witness-diff` reports the first divergence between two recorded runs.

## 📦 Workspace Structure

The project is organized into a modular Rust workspace:

- **`crates/ifa-vm`**: The high-performance "Iroke" execution engine — the single execution path.
- **`crates/ifa-parser`** / **`crates/ifa-compiler`**: logos + pest parsing, then AST-to-Bytecode "Forge".
- **`crates/ifa-babalawo`**: The "Priest" — static analysis, type inference, and 47 documented diagnostic rules (`ifa explain`).
- **`crates/ifa-bytecode`**: The stable binary interface definition — 106 `OpCode` variants, 45 `EmbeddedOpCode` variants, `.ifab` format **v5**.
- **`crates/ifa-types`**: Shared type system (`IfaValue`) and the `OduDomain` enum (16 Odù + `Coop` + `Opele`).
- **`crates/ifa-std`**: The Standard Library domains (16 Odù + `Coop`), backed by `ifa-infra`.
- **`crates/ifa-infra`**: Native host substrates (`CpuContext`, `GpuContext`, `OduStore`, `SysRuntime`).
- **`crates/ifa-sandbox`**: Capability security (`Ofun`) and the Wasmtime-based OmniBox sandbox.
- **`crates/ifa-cli`**: The `ifa` command-line tool (25 subcommands).
- **`crates/ifa-embedded`**, **`crates/ifa-wasm`**, **`crates/ifa-sdk`**, **`crates/ifa-py`**: Embedded, browser, and Python bindings.

## 📥 Quick Start

### Installation
```bash
# Install the CLI via Cargo
cargo install ifa-cli --git https://github.com/AAEO04/ifa_lang
```

### Running Your First Program
```ifa
ìbà Irosu; # Import the Console domain

Irosu.fo("Ẹ kú àbọ̀ sí Ifá-Lang!"); # Print a greeting
ase; # End of ritual
```

```bash
ifa run hello.ifa
```

A bare filename implies `run`, so `ifa hello.ifa` is equivalent.

### CLI Surface

`ifa` exposes 25 subcommands — the full reference is `docs/book/vol2/ch34-cli-reference.html`:

| Group | Commands |
| :--- | :--- |
| Execute | `run`, `runb`, `repl`, `sandbox` |
| Compile | `bytecode`, `disasm`, `build`, `pack`, `pack-verify`, `flash` |
| Analyze | `check`, `babalawo`, `explain`, `verify`, `witness-diff` |
| Certificates | `cert keygen` / `mint` / `delegate` / `verify` |
| Packages | `oja init|add|remove|build|run|test|search|publish|audit|upgrade` |
| Tooling | `fmt`, `test`, `lsp`, `debug`, `doc`, `deploy` |
| System | `version`, `self-update` |

## 🛠️ Modern Architecture Highlights

### The Opon (Calabash) Managed Heap
The `Opon` is the VM's memory manager with variable sizing (kekere/arinrin/nla/ailopin), supporting both embedded and desktop targets. Combined with `Ebo` epochs for scoped allocation and `defer` for resource cleanup.

### Storage via Òdí
The **Òdí** domain (Domain 3) handles file access (`ka`/`ko`/`fi`/`pa`) and, with the `database` feature, SQLite integration. Async key-value persistence is provided by `ifa-infra`'s `OduStore` (behind `ifa-storage`'s `persistence` feature) or a host `StorageBackend` — these are *substrates*, not `OduDomain` variants.

### Compute via Obara & `ifa-infra`
Math and data-parallel CPU compute live in **Ọ̀bàrà** (Domain 6, `parallel` feature). GPU compute is available through `ifa-infra`'s `GpuContext` behind the `gpu` / `gpu_native` features (buffer allocation, compute pipeline dispatch, synchronization) — again a substrate, not a domain.

## 🛠️ Development

1. Open the repository in VS Code.
2. Run `npm install` in `vscode_extension`.
3. Press `F5` to launch a Debug Extension Host.

```bash
# Run tests
cargo test --workspace
```

## 📜 License

MIT License - Created by Charon

---

**Àṣẹ!** *(It is done!)*
