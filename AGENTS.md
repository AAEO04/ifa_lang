# AGENTS.md — Ifá-Lang

Only facts verifiable from `crates/` source code are included.

## Entrypoint & CLI

Binary `ifa` defined in `crates/ifa-cli/Cargo.toml:9-11` (`[[bin]]`), entry at `src/main.rs`.

Commands (all from `crates/ifa-cli/src/main.rs`):

| Command | Notes |
|---------|-------|
| `ifa run <file>` | Compiles to bytecode and executes on `ifa-vm`. Bare filename auto-inserts `run` (line 374-383). |
| `ifa bytecode <file>` | Compile to `.ifab`. |
| `ifa runb <file.ifab>` | **Requires matching `.ifa` source** for Babalawo verification (lines 611-632). |
| `ifa check <file>` | Parses + runs Babalawo static analysis. |
| `ifa explain [CODE]` | Print Babalawo diagnostic rule explanation, remedy, and examples (`--list` to list all codes). |
| `ifa cert` | Issue / inspect Àṣẹ certificates. |
| `ifa flash <file.ifa>` | Compile and flash `.ifa` source onto a connected embedded target. |
| `ifa sandbox` | Run the OmniBox Wasm sandbox. |
| `ifa verify <witness> <file>` | Verify a witness log against an `.ifa` source file (signature + deterministic replay). |
| `ifa version` | Print version information. |
| `ifa self-update` | Update the `ifa` binary in place. |
| `ifa fmt <file>` | Formats `.ifa` source (`--unstable` accepted as optional flag). |
| `ifa test [path]` | Matches `*_test.ifa` / `test_*.ifa` (lines 1346-1353). |
| `ifa babalawo <path>` | `--strict`, `--format json/compact/verbose`, `--fast`. |
| `ifa lsp` | LSP server (stdin/stdout). |
| `ifa repl` | Interactive REPL. |
| `ifa build <file>` | [Experimental, ungoverned] Transpile → Rust → native binary (rejects `taboo:`, `Osa` actor/channel calls, `defer` in `gbiyanju`; prefer `ifa pack`). |
| `ifa pack <file>` | Bundle `.ifab` + capability/witness policy (`--sign` Ed25519, `--cert-chain` Àṣẹ) into a self-executing binary (`IFA_PACK_WITNESS` / `IFA_PACK_REPLAY` bind `cert_chain_hash`). |
| `ifa pack-verify <file>` | Inspect or verify an `IFAPACK\0` bundle (`--trust-key` / `IFA_PACK_TRUST_KEY`). |
| `ifa disasm <file.ifab>` | Disassemble `.ifab` bytecode. |
| `ifa witness-diff <a.witness> <b.witness>` | Compare two recorded `.witness` runs and report the first divergence. |
| `ifa oja <cmd>` | Package manager (init/add/remove/build/run/test/search/publish/audit/upgrade). |
| `ifa deploy` | Zero-config deployment scanner. |
| `ifa debug --file <path>` | Debug Adapter Protocol. |
| `ifa doc <input> <output>` | HTML docs from `.ifa` sources. |

## Test structure (within `crates/`)

| Crate | Tests |
|-------|-------|
| `ifa-vm` | `tests/` — conformance (VM + transpiler), closures, tailcalls, safety, async, okanran, handlers, `proptest_roundtrip`. Bench: `opcode_dispatch`. |
| `ifa-cli` | `tests/conformance_tier1.rs`, `tests/cli_integration_tests.rs` — runs `ifa` binary against `.ifa` files with `# expect:` comments and CLI subcommands. |
| `ifa-embedded` | `tests/cross_runtime.rs`, `semantic_parity.rs`, `yield_tests.rs`, `mmio_tests.rs`, `embedded_ptr_tests.rs`. |
| `ifa-babalawo` | `tests/type_tests.rs`, `wisdom_tests.rs`. |
| `ifa-sandbox` | `tests/security_tests.rs`, `capability_tests.rs`. |
| `ifa-std` | `tests/capability_matrix.rs`, `tests/effect_enforcement.rs`, `tests/coop_ffi_tests.rs`. |
| `ifa-bytecode` | `tests/stack_effects.rs`, `tests/validator_tests.rs`. |
| Property-based | proptest dev-dep in `ifa-vm/Cargo.toml` (line 75). |

## Crate architecture

**Foundation** (no_std compatible):
- `ifa-bytecode` — zero-deps `#![no_std]` `#![forbid(unsafe_code)]`; opcode instruction set + `.ifab` format.
- `ifa-types` — `IfaValue` (Box<String>, IfaGc<T>, thread-local) and `IfaShared` (Arc<str>, Arc<RwLock>, DashMap, Send+Sync). Depends on `ifa-bytecode`.

**Compilation pipeline**: `ifa-parser` (logos + pest) → `ifa-compiler` (AST → bytecode) → `ifa-bytecode`.

**Single execution path**: bytecode `ifa-vm` (`IfaVM`). The tree-walking `ifa-interpreter` crate has been archived — all execution goes through the compilation pipeline above.

**Standard library** (`ifa-std`): 16 Odù domains (IDs 0–15) + `Coop` (ID 16, FFI bridge) in `odu/`, feature-gated: `async_runtime`, `network`, `tui`, `crypto` (`crypto`, `network`, `parallel`, `database`, `dashmap` are in `default`). Always-available: ogbe (includes system info), oyeku, iwori, odi (includes KV persistence & MMIO intrinsics), irosu, owonrin, obara (includes data-parallel CPU ops), okanran, ogunda, ika, oturupon, ofun. Gated: osa (`async_runtime`), otura (`network`), ose (`tui`), irete (`crypto`). Hardware substrates in `hardware/` (`cpu`, `gpu` parked behind `gpu` feature, `storage`, `sys`). Cryptographic divination chain in `opele.rs`. Extensible host bridge via `StdRegistry::register_bridge_fn` / `Coop` (`wasm_ffi`). Application stacks (`ml`, `gamedev`, etc.) are external packages, not built into `ifa-std`.

**Capability security** (`ifa-sandbox`): `Ofun` enum (`ReadFiles`, `WriteFiles`, `Network`, `Execute`, `Environment`, `Time`, `Random`, `Stdio`, `Crypto`, `Bridge { language, target }`). Passed as `CapabilitySet` to `ifa-vm`.

**Embedded** (`ifa-embedded`): no_std, heapless. Target features: `esp32`, `stm32`, `rp2040`. `ifa-vm` as dep with `default-features = false`.

**WASM & Embeddings**: `ifa-wasm` (browser bindings via wasm-bindgen, including `run_governed`), `ifa-wasm-guest` (OmniBox Wasm sandbox guest), `ifa-sdk` (shared Rust embedding SDK), `crates/ifa-py` (PyO3 + maturin Python bindings, excluded from workspace).

**Other crates**: `ifa-runner-core` (slim IFAPACK runtime stub), `ifa-transpiler` (AST→Rust), `ifa-macros` (proc macros), `ifa-fmt` (formatter), `ifa-infra` (OS/GPU/persistence infra), `ifa-firmware-template`, `ifa-installer-core`, `ifa-installer-gui`.

## Feature flags

Granular: `native`, `parallel` (rayon), `sysinfo`, `gpu` (wgpu), `persistence`, `network` (reqwest), `audio` (rodio), `crypto`, `wasm`, `wasm_ffi`. See individual `Cargo.toml` files.

## Conventions & traps

- `.ifab` bytecode cannot run standalone: `ifa runb` re-parses the `.ifa` source for Babalawo integrity check before executing.
- `ifa-bytecode` uses workspace version (`1.3.1`) and workspace edition (`2024`).
- `IfaValue` uses `Box<String>` for strings and `IfaGc<T>` / `Arc<Mutex>` for heap variants. `IfaShared` uses `Arc<str>` / `Arc<RwLock>` / `DashMap`.
