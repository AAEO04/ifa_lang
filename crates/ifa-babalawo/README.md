# Ifá Babalawo (ifa-babalawo)

The **Babalawo** (Priest) is the static analysis, partial evaluation, and diagnostic engine for Ifá-Lang. It ensures that programs are not only syntactically correct but also architecturally sound, resource-balanced, and hardware-safe.

In the Ifá-Lang architecture, Babalawo fulfills the role of **Ikin** (The Palm Nuts)—providing the wisdom and analysis required before the **Iroke** (The VM) takes action.

## Core Responsibilities

- **Constant Divination (Partial Evaluation)**: Interprets and "folds" constant expressions at compile-time to minimize VM runtime overhead.
- **Ìwà Engine (Lifecycle Validation)**: Validates resource lifecycle symmetry (ensuring every `si`/`open` has a corresponding `pa`/`close`).
- **Capability Guard**: Validates effectful calls against the declared `Ofun` capability set — `CAPABILITY_UNDECLARED` is a warning on hosted tiers and an **error** on embedded.
- **Èèwọ̀ Enforcer**: Enforces architectural "taboos" (forbidden dependencies between modules).
- **Wisdom System**: Transforms dry technical errors into helpful, proverb-based diagnostics mapped to the Odù domains.

## Key Features

### 1. Constant Divination (The Ikin Role)
Babalawo contains a gas-limited symbolic interpreter. It can "pre-run" pure functions and mathematical expressions during compilation.
*   **Optimization**: `const x = 10 * 5` is evaluated by Babalawo so the VM only sees the result `50`.
*   **Safety**: Identifies potential division-by-zero or out-of-bounds errors before the code ever runs.

### 2. Symbolic Infrastructure Simulation
Before the VM touches the actual hardware via `ifa-infra`, Babalawo simulates the request.
*   It checks if your GPU task graph is valid.
*   It verifies that your `#opon` size is sufficient for the requested buffers.
*   **Result**: No more "Out of Memory" crashes at runtime; Babalawo catches them at build-time.

### 3. The Ìwà Engine (Lifecycle Validation)
The Ìwà engine tracks "Resource Debt". If a resource is acquired (e.g., opening a file in the `Òdí` domain), it must be released. The Babalawo raises an error if a program terminates with outstanding debt.

### 4. Èèwọ̀ (Architectural Taboos)
Define forbidden domain/module call sequences enforced statically by Babalawo and at runtime via `TabooMatrix`:
```ifa
#taboo Odi -> Otura
```

### 5. Proverb-Based Diagnostics
Diagnostics are categorized by Odù. If a loop is malformed, the Babalawo might invoke **Ìwòrì** (The Mirror):
> *"The river does not flow backwards. Check your loop conditions."*

### 6. The Rule Catalog (47 rules)
Every diagnostic has a documented rule entry in `diagnose.rs` (`RULE_DOCS`, lines 557–934) carrying a `code`, `title`, `summary`, `remedy`, and a failing/fixed example pair. All **47** are published in `docs/book/vol2/ch33-diagnostics.html`.

Query them from the CLI:
```bash
ifa explain --list          # all 47 rules
ifa explain VIEW_CONFLICT   # title, Odù, mitigation, remedy, examples
```

Severity: `.error` → hard failure; `.warning` → **promoted to error under `--strict`** (except `AILEWU_BLOCK`, which is informational by design). Strict mode is the `is_strict` flag on `BabalawoConfig` (`mod.rs:65-66`), set by the `abo;` directive or `ifa babalawo --strict`.

### 7. Taint Analysis & Mitigations
`taint.rs` tracks untrusted input (`Ogbe.args`, `Irosu.gbo`, `Odi.ka`, `Otura.gba`, …) into sensitive sinks and reports `TAINTED_SINK`.

Each rule maps to a mitigation class (`diagnose.rs:74-80`): **`HumanApproval`** (review required), **`SnapshotFirst`** (take a state snapshot before the risky op), or **`BudgetCap`** (bounded at runtime). `history.rs` provides `StateHistoryBuffer` / `StateSnapshot` for the `SnapshotFirst` class.

## Usage

### In Rust
```rust
use ifa_babalawo::{analyze_program, BabalawoConfig};

let config = BabalawoConfig::default();
let (baba, _ctx) = analyze_program(&ast, "my_script.ifa", config);

if baba.error_count() > 0 {
    println!("{}", baba.format());
}
```

## Diagnostics Summary
- **Errors (Aṣiṣe)**: Hard failures that prevent execution.
- **Warnings (Ìkìlọ̀)**: Potential issues like unused variables or unclosed resources (promoted to errors under `--strict`).
- **Wisdom (Ìmọ̀ràn)**: Contextual advice and proverbs to guide the developer.

## Usage

### From the CLI
```bash
ifa check main.ifa          # parse + static analysis for one file
ifa babalawo src/           # whole directory; --strict --format json --fast
ifa explain --list          # enumerate all 47 rule codes
```
