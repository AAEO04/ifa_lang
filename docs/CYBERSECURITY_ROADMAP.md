# Ifá-Lang Cybersecurity Roadmap

This roadmap tracks concrete security hardening items grounded in `crates/` and [docs/claims.md](claims.md).

## Completed Baseline

- **Transpiler string-literal injection fix:** Escaped string and interpolated literals with `{:?}` in `crates/ifa-transpiler/src/transpiler/expressions.rs` + regression test.
- **Governed `Coop` & OmniBox FFI:** Shared `OmniBox` engine, persistent `OmniBoxInstance`, two-way `FuelBudget` accounting, `Ẹbọ`-scoped resource cleanup, deterministic `WitnessLog` `ResourceToken` mapping, and `Ofun::Bridge { language, target }`.
- **External `IFAPACK` trust root:** Added `ifa pack --emit-pub`, `ifa pack-verify --trust-key`, and runtime `IFA_PACK_TRUST_KEY` enforcement in `crates/ifa-cli/src/main.rs`.
- **Parser & Babalawo nesting caps:** Bounded recursion depth (`256`) in `ifa-parser` and `ifa-babalawo` to prevent stack-overflow DoS on untrusted inputs.
- **Governed embeddings:** Shipped `crates/ifa-sdk`, `crates/ifa-py`, and `ifa-wasm::run_governed` exposing explicit grants, fuel, and witness receipts.
- **Àṣẹ capability certificate chains:** Implemented `AseCert` signed `{issuer_key, subject_key, capabilities, odu_grid, deny_grid, fuel_slice, expiry_unix_secs, parent_hash}` chains with `MAX_ASE_CHAIN_LEN` bound, `ifa cert {keygen, mint, delegate, verify}`, `ifa pack --cert-chain`, and load-time verification in `ifa` and `ifa-runner-core`.

## Phase 1 — Bytecode & Policy Integrity

1. **Versioned `.ifab` / `WitnessLog` / `IFAPACK` format milestone:** Introduce an explicit format version header and compatibility checks across `.ifab`, `WitnessLog`, and `PackManifest` before adding `BytecodeFnData.frame_size` or ISA changes.
2. **Bytecode slot validation (`frame_size`):** Validate local-slot indices statically in `ifa-bytecode` / `ifa-types` and pre-reserve frame slots on call entry.
3. **Source-to-sink taint / provenance checking in `ifa-babalawo` (planned):** Track `Unverified` inputs from untrusted sources (`Irosu.gbo`, `Otura.gba`, `Ogbe.ayika`, host/AI outputs) and flag unvalidated flows into sensitive sinks (`Ogunda.sise`, `Odi` paths, `Otura` egress) without changing VM opcodes.

## Phase 2 — Fuzzing & Differential Hardening

1. **Expanded parser/loader/transpiler fuzz targets:** Extend `crates/ifa-vm/tests/generative.rs` and `ifa-bytecode/tests/loader_fuzz_props.rs` to fuzz untrusted `.ifab` trailers, deep control-flow interactions, and transpiler roundtrips.
2. **CI security gates:** Keep `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace`, and `rustsec` audit green across Linux/macOS/Windows in `.github/workflows/ci.yml`.

## Phase 3 — Defensive & Auditable Security Tooling

1. **Scoped red-team / verification scripts:** Run hostile PoC scripts inside `ifa-sdk` / `ifa-py` / `--sandbox wasm` with `FuelBudget`, empty/minimal `CapabilitySet`, and signed `WitnessLog` evidence trails.
2. **OS-level bundle signing docs:** Document pairing `ifa pack --sign` + `IFA_PACK_TRUST_KEY` with platform code signing (Authenticode / `codesign` / `fs-verity`) for standalone executables.
