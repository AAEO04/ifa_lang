# Risk Log — Ifá-Lang Crates (Cross-Cutting)

Per NPR 7123.1 Technical Risk Management.

## Risk Scoring
- **L** = Likelihood (1–5), **I** = Impact (1–5), **RPN** = L × I (Risk Priority Number)

| ID | Risk | Crate(s) | L | I | RPN | Mitigation | Status |
|----|------|-----------|---|---|-----|------------|--------|
| RSK-01 | **Limited unit test coverage in parser/compiler**: `ifa-transpiler` has 13 unit tests, while `ifa-parser` and `ifa-compiler` still rely primarily on VM/CLI integration tests | ifa-parser, ifa-compiler | 3 | 4 | 12 | Add dedicated unit tests for `ifa-parser` and `ifa-compiler`; keep conformance suite covering compile-level errors | Partially Mitigated |
| RSK-02 | **ifa-cli subcommands partially untested**: Core subcommands (`check`, `run`, `runb`, `fmt`, `test`, `flash`, `debug`, `sandbox`, `pack`, `pack-verify`, `build`) have integration tests in `cli_integration_tests.rs`; `doc`/`deploy`/`repl` remain untested | ifa-cli | 2 | 4 | 8 | Maintain `cli_integration_tests.rs` and add coverage for remaining subcommands (`doc`, `deploy`, `repl`) | Partially Mitigated |
| RSK-03 | **ifa-infra zero tests**: Hardware abstraction (CPU/GPU/Storage/Kernel) completely untested | ifa-infra | 3 | 4 | 12 | Add unit tests for ComputeBackend, fallback tests for GPU (mock wgpu device), storage roundtrip | Open |
| RSK-04 | **ifa-macros zero tests**: Proc macros (Ebo, iwa_pele, ajose, Observable) have no expansion or error tests | ifa-macros | 3 | 3 | 9 | Add trybuild integration tests for macro expansion; add compile-fail tests for error paths | Open |
| RSK-05 | **Opcodes added without updating all consumers**: New opcode in ifa-bytecode may not be handled in ifa-vm, ifa-embedded, or ifa-compiler | ifa-bytecode → all | 2 | 5 | 10 | Exhaustive match arms + `feature_manifest.rs` `KNOWN_UNEMITTED_OPCODES` gate + cross-runtime tests | Partially Mitigated |
| RSK-06 | **Binary format stability violation**: Accidental change to OpCode discriminant values breaks all existing `.ifab` files | ifa-bytecode | 1 | 5 | 5 | Critical opcode stability test + CI check (existing) | ✅ Mitigated |
| RSK-07 | **Cross-runtime semantic drift**: ifa-embedded and ifa-vm produce different results for the same bytecode | ifa-embedded, ifa-vm | 2 | 4 | 8 | Cross-runtime & semantic parity tests (existing, EM-R08) | ✅ Mitigated |
| RSK-08 | **Capability bypass**: Bug in sandbox allows code to access resources without capability grant | ifa-sandbox | 2 | 5 | 10 | Deny-by-default enforced; `security_tests.rs` + `capability_tests.rs` + `ifa-vm/tests/layer2_capabilities.rs` VM-dispatch suite | Partially Mitigated |
| RSK-09 | **WASM playground untested**: Browser integration has no automated tests | ifa-wasm | 3 | 3 | 9 | Add wasm-bindgen-test or Playwright integration test suite | Open |
| RSK-10 | **Installer fails silently**: Core install/uninstall logic has no tests | ifa-installer-core, ifa-installer-gui | 3 | 4 | 12 | Add integration tests using temp directories; test headless mode | Open |
| RSK-11 | **Regressions in Babalawo diagnostics**: Changes to static analysis produce false positives/negatives | ifa-babalawo | 2 | 3 | 6 | Existing `type_tests` + `wisdom_tests` + `effects_tests` + `rule_fixtures.rs` | Partially Mitigated |
| RSK-12 | **StdLib domain implementation drift**: Domain implementations or AOT transpiler diverge from VM | ifa-std, ifa-transpiler | 2 | 3 | 6 | 60-test `ifa-std` unit suite + `capability_matrix.rs` + `ifa-transpiler` `StdRegistry` fallback bridge (`__ifa_call_odu`) | Partially Mitigated |

## Risk Trends
- **Highest risk**: RSK-01 (compilation pipeline) and RSK-02 (CLI) — these are the most user-facing and most untested.
- **Critical safety risks**: RSK-06 (binary format stability) and RSK-08 (capability bypass) — both partially mitigated.
- **Infrastructure risks**: RSK-03 (ifa-infra) and RSK-10 (installer) — no tests but lower user impact.

## Top Risk Reduction Priorities
1. Add ifa-parser + ifa-compiler dedicated tests (RSK-01)
2. Add ifa-cli subcommand integration tests (RSK-02)
3. Add ifa-infra compute backend tests (RSK-03)
4. Add ifa-installer-core integration tests (RSK-10)
