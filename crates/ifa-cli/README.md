# Ifá-Lang CLI (ifa-cli)

The `ifa` command-line interface is the primary toolchain for developing, building, and deploying Ifá-Lang programs. It provides a unified interface for the interpreter, compiler, package manager, and developer tools.

## Installation

```bash
cargo install --path crates/ifa-cli
```

## Core Commands

### 1. Running Programs

- **`ifa run <file>`**: Compiles a `.ifa` source file to bytecode and runs it on `ifa-vm` (after `ifa-babalawo` analysis).
  - `--allow-read <path>`: Grant read access to specific directories (entry file/dir read is granted by default, intersected with `ifa.toml`).
  - `--allow-net <domain>`: Grant network access to specific domains.
  - `--sandbox wasm`: Run in the OmniBox WASM sandbox for maximum isolation.
  - `--fuel <ticks>`, `--quantum <ticks>`, `--witness <path>`: Governance, deterministic scheduling, and witness receipts.
- **`ifa runb <file.ifab>`**: Runs pre-compiled `.ifab` bytecode on `ifa-vm` (re-parses matching `.ifa` source for Babalawo integrity verification unless `--force` is passed).
- **`ifa repl`**: Starts an interactive VM session (`ifa.toml` capabilities or `Stdio`-only).

### 2. Building & Deployment

- **`ifa build <file>`**: Transpiles Ifá source to a native Rust binary (trusted/dev AOT path; rejects VM-only governance directives).
  - `--project`: Generates a standalone Cargo project instead of compiling directly.
  - `--target <triple>`: Cross-compile for different architectures.
- **`ifa pack <file>`**: Bundles `.ifab` bytecode + `Ofun` capability/fuel policy into a self-executing `IFAPACK\0` binary (with optional `--sign` Ed25519 signature; selects `ifa-runner-core` when available and no heavy domains are used).
- **`ifa pack-verify <file>`**: Inspects or verifies an `IFAPACK\0` bundle (`--trust-key` / `IFA_PACK_TRUST_KEY`).
- **`ifa flash <file> --target <mcu>`**: Compiles and flashes a program to an embedded device (e.g., `esp32`, `stm32`, `rp2040`).
- **`ifa bytecode <file>`**: Compiles source to a standalone `.ifab` bytecode file.
- **`ifa disasm <file.ifab>`**: Disassembles `.ifab` bytecode.

### 3. Package Management (Ọjà)

- **`ifa oja init`**: Initializes a new Ifá project with a domain template.
- **`ifa oja add <pkg>`**: Adds a dependency.
- **`ifa oja install`**: Resolves, verifies, and locks project dependencies (`.oja/lib` + `oja.lock`).
- **`ifa oja run` / `ifa oja test` / `ifa oja sign` / `ifa oja audit`**: Builds/runs/tests/verifies project packages.

### 4. Developer Tools

- **`ifa check <file>`**: Parses and runs Babalawo static analysis.
- **`ifa babalawo <path>`**: Runs the static analysis engine (`--strict`, `--format`, `--fast`).
- **`ifa lsp`**: Starts the Language Server for IDE integration (VS Code, Vim, etc.).
- **`ifa fmt <file>`**: Formats source code according to the canonical Ifá style.
- **`ifa test [path]`**: Runs all tests (`*_test.ifa` / `test_*.ifa`) in the current project.
- **`ifa doc <input> <output>`**: Generates HTML documentation from `.ifa` sources.
- **`ifa debug --file <path>`**: Starts the Debug Adapter Protocol (DAP) server.
- **`ifa deploy`**: Zero-config deployment scanner.

## Security Model
The CLI enforces **Capability-Based Security**. Programs cannot access network, write files, spawn processes, or read arbitrary env/files without explicit grants. `ifa run`, `ifa runb`, and `ifa pack` intersect CLI `--allow-*` flags with `[capabilities]` in `ifa.toml` (when present) as a ceiling.
