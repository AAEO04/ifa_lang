# Ifá-Lang Cybersecurity Roadmap

This roadmap tracks concrete security hardening items grounded in `crates/` and [docs/claims.md](claims.md).

## Completed Baseline

- **Transpiler string-literal injection fix:** Escaped string and interpolated literals with `{:?}` in `crates/ifa-transpiler/src/transpiler/expressions.rs` + regression test.
- **Governed `Coop` & OmniBox FFI:** Shared `OmniBox` engine, persistent `OmniBoxInstance`, two-way `FuelBudget` accounting, `Ẹbọ`-scoped resource cleanup, deterministic `WitnessLog` `ResourceToken` mapping, and `Ofun::Bridge { language, target }`.
- **External `IFAPACK` trust root:** Added `ifa pack --emit-pub`, `ifa pack-verify --trust-key`, and runtime `IFA_PACK_TRUST_KEY` enforcement in `crates/ifa-cli/src/main.rs`.
- **Parser & Babalawo nesting caps:** Bounded recursion depth (`256`) in `ifa-parser` and `ifa-babalawo` to prevent stack-overflow DoS on untrusted inputs.
- **Governed embeddings:** Shipped `crates/ifa-sdk`, `crates/ifa-py`, and `ifa-wasm::run_governed` exposing explicit grants, fuel, and witness receipts.

## Phase 1 — Bytecode & Policy Integrity

1. **Versioned `.ifab` / `WitnessLog` / `IFAPACK` format milestone:** Introduce an explicit format version header and compatibility checks across `.ifab`, `WitnessLog`, and `PackManifest` before adding `BytecodeFnData.frame_size` or ISA changes.
2. **Bytecode slot validation (`frame_size`):** Validate local-slot indices statically in `ifa-bytecode` / `ifa-types` and pre-reserve frame slots on call entry.
3. **Àṣẹ capability certificate chains:** Implement signed `{subject_key, grid, deny_mask, fuel_slice, expiry, parent_hash}` delegation chains verified at load time.

## Phase 2 — Fuzzing & Differential Hardening

1. **Expanded parser/loader/transpiler fuzz targets:** Extend `crates/ifa-vm/tests/generative.rs` and `ifa-bytecode/tests/loader_fuzz_props.rs` to fuzz untrusted `.ifab` trailers, deep control-flow interactions, and transpiler roundtrips.
2. **CI security gates:** Keep `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace`, and `rustsec` audit green across Linux/macOS/Windows in `.github/workflows/ci.yml`.

## Phase 3 — Defensive & Auditable Security Tooling

1. **Scoped red-team / verification scripts:** Run hostile PoC scripts inside `ifa-sdk` / `ifa-py` / `--sandbox wasm` with `FuelBudget`, empty/minimal `CapabilitySet`, and signed `WitnessLog` evidence trails.
2. **OS-level bundle signing docs:** Document pairing `ifa pack --sign` + `IFA_PACK_TRUST_KEY` with platform code signing (Authenticode / `codesign` / `fs-verity`) for standalone executables.
