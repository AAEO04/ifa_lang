# Security Policy & Architecture

## 1. Scope & Assets

Ifá-Lang's security model targets **governed execution of untrusted or AI-generated scripts** on top of a deny-by-default VM, paired with verifiable execution receipts.

| Asset | Location | Security Role |
|---|---|---|
| Bytecode & `.ifab` format | `crates/ifa-bytecode`, `crates/ifa-types/src/bytecode.rs` | Opcode validation (`validate_bytecode`), `source_hash`, `vm_version` |
| Capability policy (`Ofun`, `OduGrid`) | `crates/ifa-sandbox`, `crates/ifa-types/src/capability.rs` | Deny-by-default authority across FS, net, env, exec, time, random, stdio, crypto, bridges |
| Runtime VM & `Ẹbọ` budgets | `crates/ifa-vm/src/vm.rs`, `ebo.rs` | Fuel conservation, cooperative quantum, epoch-scoped `Ptr` bounds, `TabooMatrix` |
| Witness receipts | `crates/ifa-vm/src/witness.rs` | Hash-chained `WitnessLog`, Ed25519 signing, `--replay-witness`, `is_secret` redaction |
| OmniBox Wasm sandbox | `crates/ifa-sandbox/src/omnibox.rs`, `crates/ifa-wasm-guest` | `wasm32` isolation + single `crossroads` host gate + scaled Wasmtime fuel |
| Governed embeddings | `crates/ifa-sdk`, `crates/ifa-py`, `crates/ifa-wasm` | Host-controlled `CapabilitySet`, `FuelBudget`, `WitnessLog`, and bridge registration |
| Packed bundles (`IFAPACK\0`) | `crates/ifa-cli/src/main.rs`, `crates/ifa-runner-core`, `crates/ifa-types/src/pack.rs` | Self-executing bundle with policy trailer, `ifa pack --sign`, `ifa pack-verify`, `IFA_PACK_TRUST_KEY`, slim `ifa-runner-core` stub |

## 2. Trust Boundaries

1. **Untrusted script → `ifa-parser` / `ifa-babalawo`:** Source text is untrusted. Both `parse` (`MAX_PARSE_DEPTH = 128` in `crates/ifa-parser/src/parser.rs`) and `check_statement`/`check_expression` (`MAX_CHECK_*_DEPTH = 128` in `crates/ifa-babalawo/src/checks/`) enforce recursion caps to fail cleanly instead of overflowing the host thread stack.
2. **Untrusted bytecode → `IfaVM` / `OmniBox`:** All effectful Odù and `Coop` calls pass through `StdRegistry::require` / `crossroads` against the host-granted `CapabilitySet` (intersected with `[capabilities]` in `ifa.toml` when present).

### `ifa.toml` Capability Semantics by Command

| Command | How `ifa.toml` `[capabilities]` is applied | Rationale |
|---|---|---|
| `ifa run`, `ifa runb`, `ifa pack` | **Ceiling:** `CLI --allow-* ∩ ifa.toml` (when `[capabilities]` table is present) | Untrusted/CI execution cannot exceed manifest-declared authority even with broader CLI flags. |
| `ifa test`, `ifa repl`, `ifa oja run`, `ifa oja test` | **Grant:** `manifest_or_stdio_caps` (`ifa.toml` grants capabilities, else `Stdio` + entry read) | Ergonomic dev-runner behavior for commands without `--allow-*` flags. |
| `ifa debug` (DAP) | **Base + workspace read:** `declared_capabilities + Stdio + ReadFiles(program_dir)` | Allows debugger launch of local scripts with manifest capabilities. |
3. **Host ↔ Foreign Bridge (`Coop.host` / `Coop.load`):** Native Rust host callbacks registered via `StdRegistry::register_bridge_fn` require explicit `Ofun::Bridge { language, target }`, charge `FuelBudget`, and redact outputs when `is_secret = true`. `Coop.load` runs Wasm modules inside shared `OmniBox` instances with persistent `Store`/`Instance` state and sub-tick fuel accounting.
4. **Native AOT (`ifa build`) vs Governed VM (`ifa run` / `ifa runb` / `ifa pack`):** `ifa build` transpiles to Rust and does **not** enforce `FuelBudget`, `WitnessLog`, `TabooMatrix`, or `Coop` (`Coop.*` emits `compile_error!`). Treat `ifa build` as a trusted/dev export path; use the VM or `--sandbox wasm` for untrusted code.

## 3. Controls & Honest Limits

- **String literals in `ifa build`:** Transpiled string literals and interpolated strings are emitted via Rust `{:?}` escaping (`crates/ifa-transpiler/src/transpiler/expressions.rs`), preventing statement breakout.
- **`IFAPACK\0` signing:** `ifa pack --sign` signs the manifest trailer with Ed25519. **Honest limit:** verifying against a key embedded in the same trailer only detects accidental corruption. Real tamper rejection requires an external trust root via `ifa pack-verify <bundle> --trust-key <pub>` or runtime `IFA_PACK_TRUST_KEY=<pub>`. Standalone binaries on a writable disk still rely on OS code signing (Authenticode / `codesign` / `fs-verity`) to protect the native executable stub itself.
- **Bytecode `.ifab` standalone:** `ifa runb` re-parses the matching `.ifa` source for Babalawo verification and checks `source_hash` / `vm_version` unless `--force` is passed.
- **Replay & handles:** `WitnessLog` maps `ResourceToken` values deterministically during record/replay and hashes/redacts secret outputs, rather than re-opening foreign resources during `--replay-witness`.
- **`unsafe` surface:** `ifa-bytecode` enforces `#![forbid(unsafe_code)]`. `unsafe` usage in the workspace is confined to low-level VM/runtime/FFI boundaries (e.g., `crates/ifa-vm/src/actor.rs`, `crates/ifa-infra/src/gpu.rs`, `crates/ifa-types/src/value_union.rs`).

## 4. Security Verification Coverage

- Capability enforcement: `crates/ifa-sandbox/tests/capability_tests.rs`, `crates/ifa-std/tests/capability_matrix.rs`, `crates/ifa-std/tests/effect_enforcement.rs`, `crates/ifa-vm/tests/effect_gate.rs`
- Wasm sandbox & differential witness parity: `crates/ifa-sandbox/src/omnibox.rs`, `crates/ifa-cli/tests/cli_integration_tests.rs` (`test_cli_sandbox_wasm_fails_closed`, `test_cli_native_vs_wasm_sandbox_differential_witness`)
- Pack trust root & witness signing: `crates/ifa-cli/tests/cli_integration_tests.rs` (`test_cli_pack_verify_enforces_external_trust_root`, `test_cli_signed_witness_and_runb_replay`)
- Transpiler escaping & state invariants: `crates/ifa-transpiler/src/transpiler/mod.rs` (`test_string_literal_injection_and_escapes_are_properly_quoted`), `crates/ifa-vm/tests/state_invariants.rs`, `crates/ifa-vm/tests/generative.rs`
- Nesting DoS bounds: `crates/ifa-parser/src/parser.rs` (`test_parse_rejects_excessive_nesting_without_stack_overflow`), `crates/ifa-babalawo/src/checks/mod.rs` (`test_babalawo_rejects_excessive_ast_depth_without_stack_overflow`)

## 5. Reporting a Vulnerability

Do **not** open a public issue with exploit details for unpatched vulnerabilities in `ifa-sandbox`, `ifa-vm`, `ifa-transpiler`, `ifa-sdk`, or `ifa-cli` bundle verification. Report security issues privately to the repository maintainers with:
1. Affected crate(s) and commit hash (`git rev-parse HEAD`).
2. Minimal `.ifa` or host-API reproduction.
3. Capability/sandbox flags used and expected vs. actual behavior.
