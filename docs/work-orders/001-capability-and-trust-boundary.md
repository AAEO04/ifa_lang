# Work Order 001 — Capability enforcement and trust boundary

Status: **W0, W1 and W2 shipped. W3 is next.**
Basis: verification pass over the tree at v1.3.1 (`Cargo.toml:3`). Every
file:line below was read, not inferred.

Ordering rule: W0 is free, W1 is the actual vulnerability, W2 is the
compile-time half the spec already promises, W3 is the regression lock,
W4 is the second vulnerability.

---

## W0 — Repo hygiene — DONE

1. `ROADMAP.md:127-145` — the fabricated email attributed to
   `torvalds@linux-foundation.org` is gone. The technical content is kept
   as prose, prefixed with "This is a fictional internal review note
   written by this project's contributors. It is not a real email and is
   not attributable to any person."
2. Untracked (kept on disk): `clippy_out.txt`, `data.db`, `parse_test.rs`,
   `fix_debt.py`, `verify_patch.ifa`, `test.ifa`. All six are now
   `.gitignore`d.
3. `Cargo.lock` — correction to the earlier finding: it was **never
   tracked**, it was only ignored. Left ignored. Tracking it is the right
   call for a binary workspace, but that is a 235 KB commit and a
   deliberate decision, not a hygiene fix.

**Remaining:** decide whether the deleted files should also leave the
working tree, and whether `data.db` in history matters (`git log --all --
data.db`).

---

## W1 — Close the fail-open capability default — DONE

### W1a. `check_effect` no longer fails open

`crates/ifa-std/src/vm_registry.rs` — the old body was:

```rust
9 | 8 | 18 => return Ok(()),
_ => return Ok(()),        // default allow
```

It now maps each domain to a real decision, with the fallthrough denying:

| Domain | Requirement |
|---|---|
| Irosu (4) | `Ofun::Stdio` |
| Odi (3) | any `Ofun::ReadFiles` grant (the path is unknown at the opcode) |
| Otura (12) | any `Ofun::Network` grant |
| Osa, Ogunda, Oyeku, Cpu | internal — no grant needed |
| anything else | **denied** |

The invented capabilities are gone: `ReadFiles { root: "/" }` and
`Network { domains: ["*"] }` are no longer constructed at the check site,
so a check can no longer succeed by fabricating a wildcard.

Supporting change: `Esu::allows_any` (`crates/ifa-std/src/esu.rs`) checks
a predicate against the live grant set without cloning it per opcode.

### W1b. VM refuses effectful bytecode with no policy attached

`IfaVM::new()` sets `registry: None` (`crates/ifa-vm/src/vm.rs:392,459`),
and the per-opcode check is `if let Some(registry) = &self.registry`. A
library embedder therefore got zero enforcement, silently.

`execute` now runs a pre-flight after validation:

- new `ifa_bytecode::any_opcode(bytecode, predicate)` — an allocation-free
  instruction-boundary walk sharing `validate_bytecode`'s traversal rules
  (`crates/ifa-bytecode/src/validator.rs`), usable on `no_std`;
- new `OduDomain::is_internal_effect()` (`crates/ifa-types/src/domain.rs`)
  for the Osa/Ogunda/Oyeku/Cpu set;
- if no registry is attached and any opcode needs host authority, `execute`
  returns `PermissionDenied`.

Arithmetic-only programs still run, so `proptest_roundtrip` and
`semantic_parity` are unaffected.

### W1c. CLI grants read access to the program directory, not the filesystem

`crates/ifa-cli/src/main.rs` (`run` and `runb` default branches) now grants
`ReadFiles { root: <program dir> }` before any `--allow-read` entries.
Previously imports were allowed by the fabricated `"/"` grant inside
`check_effect`.

### Tests added

`crates/ifa-std/tests/effect_enforcement.rs` — 6 tests: stdio denied by
default, stdio allowed with grant, import needs a read grant, network
needs a network grant (and is not satisfied by a different family),
internal domains need nothing, and **every unmapped domain is denied even
when all capabilities are granted** (the regression lock against
`_ => return Ok(())`).

`crates/ifa-vm/tests/effect_gate.rs` — 2 tests: effectful bytecode without
a registry is `PermissionDenied`; arithmetic still executes.

`crates/ifa-vm/tests/conformance_vm_tests.rs` — the two import tests now
attach a read-scoped registry (`module_registry(&root)`), which is the
correct usage under the new rule.

---

## Baseline failures (pre-existing, not caused by W1)

Verified by stashing only the W1 source edits and re-running at the same
tree state. These fail identically before and after:

| Test | Failure |
|---|---|
| `conformance_vm_nested_finally_runs_outermost_before_return_completes` | `Compile("Invalid Bytecode: InvalidBytecode")` |
| `conformance_vm_return_from_catch_still_runs_finally` | same |
| `conformance_vm_errors_are_catchable` | assertion mismatch |
| `conformance_vm_defined_programs` | wrong result for `defined_06_06_comparison_type_error.ifa` |
| `conformance_vm_ori_limit_triggers_warning` | assertion mismatch |

The first two are a compiler/validator disagreement on `try`/`finally`
bytecode — `validate_bytecode` rejects bytecode the compiler emits. That
belongs to W5 and is the strongest argument for W5's stack-effect pass.

Also pre-existing: `cargo test -p ifa-cli` cannot build in this
environment because `pyo3-ffi` has no Python toolchain. (The earlier
CLI-side stack overflow on `ifa run tests/conformance/vm/imports.ifa` is
fixed in W2 — see "Incidental fix" below.)

---

## W2 — Compile-time capability checking — DONE

`IFA_LANG_RUNTIME_SPEC.md:2936` says the embedded tier enforces
capabilities "at compile time only… verified by the Babalawo". Before this
work that half was missing: `infer_capabilities` had exactly one caller
(`crates/ifa-cli/src/deploy.rs:36`), `CAPABILITY_UNDECLARED` appeared
**zero times** in `crates/`, and nothing parsed a `[capabilities]` table.

### W2a. Inference over every effectful call site

`crates/ifa-babalawo/src/infer.rs` now exposes
`CapabilityRequirement { capability: Ofun, span, over_approximated }` and
`infer_requirements(program)` / `infer_requirements_in(program, base_dir)`.
It walks every `Statement`, `ExprKind`, `MatchPattern` and `AssignTarget`,
so a read inside a function body, match arm or closure is found.
`infer_capabilities` is kept as a thin wrapper for `deploy.rs`.

The domain map is checked against the runtime surface in
`crates/ifa-std/src/odu/`, not against the documentation:

| Call site | Requirement |
|---|---|
| `Odi` read methods (`ka`, `ka_bytes`, `ka_ila`, `read`, `wa`, `exists`, `ls`, `size`) | `ReadFiles { root: <literal> }` |
| `Odi` write methods (`ko`, `fi`, `write`, `pa_faili`, `seda_apoti`) | `WriteFiles { root: <literal> }` |
| `Odi.so_db` | read **and** write on the database file |
| `Odi.so_db_iranti` | none (memory only) |
| `Otura` network methods | `Network { domains: [host] }` from a literal URL |
| `Ogunda.sise`/`sise_ka`/`bere`/`ayika` | `Execute { programs: [...] }` |
| other `Ogunda` helpers (`da`, `map`, `filter`, `reduce`) | none — pure |
| `Oyeku.sun`/`sun_ms`, wall-clock `Iwori` methods | `Time` |
| `Irete` | `Crypto` |
| `Irosu` | `Stdio` |
| non-`std` `iba` import | `ReadFiles` under the importing file's directory |

Unresolved arguments over-approximate (`root: "/"`, wildcard domains) and
set `over_approximated`, so the diagnostic says "cannot resolve statically"
instead of pretending the literal matched. Over-approximated requirements
are reported once per capability, never once per call site.

### W2b. Comparing declared against required

New `crates/ifa-babalawo/src/capability_check.rs`:
`report_undeclared(baba, requirements, declared, filename, severity)`
emits `CAPABILITY_UNDECLARED` (Odù `Òdí`, `wisdom.rs`) for each distinct
requirement that `CapabilitySet::check` does not cover. It uses the new
`Babalawo::add_at` (`diagnose.rs`) so the configured severity is used
verbatim — strict mode must not silently promote a hosted warning into an
error that changes the documented contract.

Severity follows the tier, because only one tier has a runtime fallback:

| Tier | Undeclared capability | No manifest at all |
|---|---|---|
| `native` | `Warning` (runtime fails closed, W1) | skipped — nothing to compare |
| `embedded` | `Error` | hard error, before parsing |

### W2c. `[capabilities]` in the manifest, and the CLI wiring

`crates/ifa-cli/src/oja.rs` gains `CapabilityDeclarations`
(`stdio`/`time`/`random`/`crypto` booleans plus `read`/`write`/`network`/
`env`/`exec`/`bridge` lists), `to_capability_set()`, and a `capabilities`
field on `IfaManifest` that `skip_serializing_if` omits when empty, so
existing manifests round-trip byte-identically. `oja init` now appends a
**commented** template (`scaffold_manifest`): a scaffolded project
documents the table without granting anything.

`crates/ifa-cli/src/main.rs`:

- `ifa check <file> --target native|embedded` (`Check { file, target }`).
- `find_manifest` walks up from the source file to the filesystem root,
  accepting `ifa.toml` or `Iwe.toml` (the name `oja init` writes). A
  manifest that fails to parse is an error, not a silently skipped check —
  a typo must not disable the audit.
- `declared_capabilities` adds `Stdio` implicitly, matching
  `infer_capabilities`, so printing never warns.
- The `check` result cache is bypassed whenever a manifest exists: its key
  is the source file, so it cannot see an edit to `ifa.toml`. Found by
  testing, not by reading: the embedded fail-closed check originally ran
  *after* the cache lookup, so `--target embedded` on an uncached-but-
  previously-checked file reported "cached success". The embedded gate now
  runs first, and the hosted cache is only consulted for `native`.

`ifa check` only. `ifa run` is unchanged; the runtime gate from W1 remains
the enforcement point there.

### Tests added

`crates/ifa-babalawo/tests/capability_tests.rs` (19 tests): each domain
family above, in-memory DB needing nothing, `Ogunda` helpers not needing
`Exec`, over-approximation for dynamic paths and wildcard `Otura`
methods, traversal into function bodies, `.` root covering a literal path,
one diagnostic per capability, embedded severity being an error, and a
declaration for another family not satisfying the requirement.

`crates/ifa-cli/src/oja.rs` unit tests (4): the table parses every family,
unspecified families stay denied, an empty table is not serialized, and
the scaffold template grants nothing.

### Acceptance, as run

| Case | Result |
|---|---|
| `ifa check main.ifa` with `Odi.ka("data.txt")`, manifest without `read` | warning `Òdí` "requires read(data.txt)", exit 0 |
| same file, `read = ["."]` declared | no diagnostics, exit 0 |
| `ifa check --target embedded`, undeclared | **1 error**, exit 1 |
| `ifa check --target embedded`, declared | clean, exit 0 |
| `ifa check --target embedded`, no manifest | hard error before parsing |
| `ifa check --target embedded`, no manifest, after a cached hosted run | still hard-error (the cache cannot vouch for another tier) |
| scaffolded `Iwe.toml` (template commented out) | both tiers clean for a Stdio-only program; `read` stays denied |

### Incidental fix: the CLI could not survive a call expression

While verifying the acceptance cases, `ifa check`, `ifa run`, `ifa
babalawo` and `ifa doc` all aborted with `STATUS_STACK_OVERFLOW` on
ordinary programs such as `ayanmo x = Odi.ka("data.txt");` — the exact
program `CAPABILITY_UNDECLARED` is meant to reject. Two separate causes,
both pre-existing:

1. The parser, the Babalawo analyzer and the compiler are recursive
   descent. A call in value position nests ~26 parser frames; Windows
   gives the main thread ~1 MiB, and debug-build frames are large. The
   CLI now runs its whole body on a worker thread with a 64 MiB stack
   (`IFA_STACK_SIZE` overrides it), which is reserved address space, not
   resident memory.
2. `cargo test -p ifa-babalawo` needs ≥ 4 MiB per test thread in a debug
   build (verified: 2 MiB overflows, 4 MiB passes). That is a pre-existing
   test-harness limitation, not a code defect; run the suite with
   `RUST_MIN_STACK=4194304`.

Without (1) the feature this section describes was unreachable from the
command line, so it is part of the W2 change rather than a follow-up.


---

## W3 — Capability matrix, hosted tiers (2–3 days)

Axis is `Ofun` × grant set × `SecurityProfile`
(`crates/ifa-sandbox/src/config.rs:6-15`). `#opon` is **not** on this axis
— it is memory sizing (`crates/ifa-vm/src/opon.rs:65`), "no direct policy
role" per `docs/spec/cheri-integration.md:61`.

One generated table: (domain method, required `Ofun`, probe program,
expected verdict). Each row asserts exit code, the specific
`PermissionDenied`, and no side effect. Unenforceable rows become `EXEMPT`
with a justification.

`effect_enforcement.rs` covers the opcode gate; this covers domain
*dispatch*, which is the other enforcement layer (`Esu` inside each odù).

**Acceptance** adding an effectful opcode without a row fails CI.

---

## W4 — Embedded: the boundary is the build (2–3 days)

`ifa-embedded` runs its own loop (`lib.rs:402`, `:495-510`) over
`EmbeddedOpCode` (`ifa-bytecode/src/embedded.rs:8-82`, byte-compatible
subset of `OpCode`). No validator, no `Ofun` in the graph, and `Ref`
(`lib.rs:676-680`) pushes an arbitrary `u32` written to MMIO for any
address `>= mmio_base` (`:685,712,757,818`).

`Ofun` cannot be used here: `crates/ifa-types/src/lib.rs:69-72` gates the
module behind `#[cfg(feature = "std")]`, and `capability.rs:1-16` needs
`PathBuf`/`Vec<String>`; Tier 0 is `no_std`/`no_alloc`. The vocabulary is
also wrong — `ReadFiles`/`Network`/`Execute` mean nothing on an MCU.

1. `EmbeddedGrant` — `#[repr(u8)] + Copy`, one variant per peripheral, in
   `ifa-bytecode::embedded`.
2. `Ref` operand becomes `(device: u8, offset: u16)` through a `const`
   device table; an undeclared device is a load-time error.
3. Allocation-free validator in `ifa-bytecode`, shared with the alloc
   version; called from `start()`.
4. `ifa build --target <tier>` emits device table + grant set into the
   image manifest, fed by W2's declared set.

**Acceptance** `Ref` with device id `0xFF` fails against a three-device
config; no absolute address in an embedded stream; `Ofun` still absent
from `ifa-embedded`'s dependency graph; rejection cases in `mmio_tests.rs`.

---

## W5 — Loader hardening + fuzzing (1 week)

A validator exists (`vm.rs:588` → `validator.rs`), checking opcodes,
operand lengths, instruction boundaries, and jump targets. Missing:
constant-pool index bounds (`vm.rs:1507,1529` are per-site), stack-depth
verification, and capability tags per `closed_effect_algebra.md`.

Start with the `try`/`finally` rejection above — a validator that rejects
valid compiler output is a correctness bug before it is a security one.
Then add the stack-effect pass (`crates/ifa-bytecode/tests/stack_effects.rs`
has the harness) and `crates/ifa-bytecode/fuzz/`. The only fuzz target
today is `crates/ifa-std/fuzz/fuzz_targets/ffi_args.rs`.

---

## W6 — Differential harness (1–2 wk)

28 tracked `.ifa` files, 24 conformance fixtures (`tests/conformance/`
`{ast,vm,shared}` — 4 AST). `proptest` is used in three properties
(`crates/ifa-vm/tests/proptest_roundtrip.rs`), none differential.

Declare the VM normative (`ROADMAP.md:38`,
`IFA_LANG_RUNTIME_SPEC.md:1756`) and test four surfaces: VM, transpiler,
`EmbeddedVm`, archived AST interpreter (documented as out of scope).
Reuse `crates/ifa-vm/src/oracle.rs` (test-gated at `lib.rs:40-41`) with a
cached build.

---

## W7 — Odù canonicalization (2–3 days)

1. `docs/odu_lattice_implementation.md` §B is corrupt (no Iwori row,
   duplicated name) and contradicts `crates/ifa-types/src/domain.rs:19-54`.
   Regenerate from `domain.rs`; never hand-maintain.
2. Nibble order: `:20` documents `to_byte`, `:88-97` recommends the
   opposite and calls the current one "legacy". Keep `(right) | (left << 4)`
   (`opele.rs:291`) — no serialized artifacts depend on it and round-trip
   is exhaustively tested at `:873-878` — and amend the doc.
3. Add the 256×256 laws: complement involution, Ògbe/Òfún
   correspondence, XOR closure, tetragram↔odù bijection.
4. Bind each `PrincipalOdu` to exactly one `OduDomain` with an exhaustive
   `match`.

---

## W8 — Docs truth pass (1–2 days)

- `README.md:14` — "Capability-Based Security (`#opon`) … via the Ofún
  domain and `CapabilitySet`" implies runtime enforcement everywhere and
  conflates memory sizing with authority. Say *hosted tiers*, link
  `spec:2936`.
- `docs/spec/cheri-integration.md:80,243` — "proves" → "checks and rejects
  at runtime; over-approximates where noted".
- `docs/design/closed_effect_algebra.md:94` — "Disjointness Theorem" +
  "Proof Sketch" → "Disjointness *claim*", cross-linked to §5 of the same
  file.
- `IFA_LANG_POSITIONING.md:235` — "separate AST, VM, and transpiler paths"
  as a strength; `:9` correctly says archived. Drop or mark historical.
- `AGENTS.md:70` — claims ARCHITECTURE.md says `Rc<RefCell>`; it does not.
  Fix AGENTS.md.
- New `docs/what-is-proven.md`: claim × status (tested / exhaustively
  enumerated / unproven).

---

## W9 — Release profile + numbers (hours + 2 days)

`Cargo.toml:88-92` — `opt-level = "z"`, `lto = true`,
`codegen-units = 1`, `strip = true`, workspace-wide. Split `release`
(`3`/`thin`) from `embedded` (`"z"`); point the embedded CI matrix at the
latter. Publish results for `benchmarks/cross_language/{fib,loop_sum}`
against Lua/Python/Node. CI only runs `cargo bench --no-run`
(`.github/workflows/ci.yml:111-122`).

---

## Deferred

- Mutation testing on `ifa-babalawo` (4,652 src lines, 79 tests: 41 inline
  + 38 in `tests/`).
- `ifa prove` — no such subcommand exists.
- Lean/Coq mechanization.
- **Found while verifying W2, not fixed:** `oja init` writes a
  `src/main.ifa` whose body (`jẹ́ kí a sọ "…"`) the current grammar
  rejects (`expected update_op, try_op, …`), so a freshly scaffolded
  project does not parse. The capability template in `Iwe.toml` is correct
  and was verified with valid source. Also pre-existing: the `"game"`
  scaffold's `main_content` is Rust (`fn main`, `println!`, `#[cfg(test)]`)
  embedded in a raw string, not Ifá-Lang.

---

## Appendix — corrections to the earlier analysis

| Prior claim | Reality |
|---|---|
| `#opon` profiles are the capability axis | `#opon` = memory size (`opon.rs:65`); capabilities are `Ofun` + `SecurityProfile` |
| `ifa-vm` can spawn a process, so `#opon` is advisory | Only `oracle.rs`, gated `#[cfg(all(test, feature = "compiler"))]` |
| `ifa-types` is inert; unsafe there is "backwards" | It owns a tracing GC (`gc.rs`); 24 unsafe items, GC-related except `unsafe impl Send/Sync for Bytecode` |
| No validation pass before dispatch | `vm.rs:588` → `validator.rs` exists; it is shallow, not absent |
| POSITIONING advertises a live tree-walking interpreter | `:9` says archived; `:235` is the stale line |
| ARCHITECTURE.md describes `Rc<RefCell>` | No `RefCell` there; the claim is `AGENTS.md:70` |
| Three contradicting odù tables | Two credible tables (code vs doc §B) + one corrupt; `:20` vs `:88-97` self-contradiction |
| `Cargo.lock` is tracked while ignored | It was never tracked, only ignored |
| babalawo 5,870 LOC | 4,652 in `src/` |
| (W3 first draft) add a runtime `Ofun` layer to embedded | `Ofun` is `#[cfg(feature = "std")]` and needs `PathBuf`/`Vec`; Tier 0 is `no_std`/`no_alloc`. Boundary must be compile-time. |
