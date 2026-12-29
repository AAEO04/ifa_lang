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
  - `--allow-write`, `--allow-env`, `--allow-exec`, `--allow-time`, `--allow-crypto`, `--allow-random`, `--allow-js`, `--allow-python`, `--allow-wasm`: Further capability grants.
  - `--sandbox wasm`: Run in the OmniBox WASM sandbox for maximum isolation (requires the `ifa_wasm_guest.wasm` artifact; no script arguments yet).
  - `--fuel <ticks>`, `--quantum <ticks>`, `--witness <path>`: Governance, deterministic scheduling, and witness receipts.
  - `--sign-witness`, `--sign-key`, `--replay`, `--verify-key`: Ed25519 witness signing and deterministic replay.
- **Bare-filename shorthand**: `ifa hello.ifa` is equivalent to `ifa run hello.ifa` — a leading argument that isn't a known subcommand implies `run`.
- **`ifa runb <file.ifab>`**: Runs pre-compiled `.ifab` bytecode on `ifa-vm` (re-parses matching `.ifa` source for Babalawo integrity verification unless `--force` is passed).
- **`ifa repl`**: Starts an interactive VM session (`ifa.toml` capabilities or `Stdio`-only). Dot-commands: `.help`, `.clear`, `.vars`, `.odu`, `.quit`.
- **`ifa sandbox run <file> --timeout <secs>`**: Runs a program in the OmniBox container (default timeout 30s). Also `ifa sandbox demo` and `ifa sandbox list`.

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

- **`ifa oja init [name] --domain <template>`**: Initializes a new Ifá project with a domain template (default name `ifa-project`, default domain `basic`; templates: `basic`, `fullstack`, `game`, `ml`, `iot`).
- **`ifa oja add <url> --alias <name>`**: Adds a dependency (Git URL or package path) under an alias.
- **`ifa oja remove <name>`**: Removes a dependency.
- **`ifa oja install`**: Resolves, verifies, and locks project dependencies (`.oja/lib` + `oja.lock`).
- **`ifa oja update`**: Re-resolves dependencies and regenerates `oja.lock`.
- **`ifa oja build --release`** / **`ifa oja run`** / **`ifa oja test`**: Builds, runs, and tests the project.
- **`ifa oja list`** / **`ifa oja tree`** / **`ifa oja search <query>`**: Inspect dependencies, the resolution tree, and the registry.
- **`ifa oja sign --key <f>`** / **`ifa oja audit`**: Sign the lockfile (`oja.lock`, Ed25519, PKCS#8) and audit dependencies.
- **`ifa oja upgrade`**: Upgrades the `ifa` CLI binary itself to the latest version. **`ifa oja publish`**: Publishes the package to the registry (git tag).

### 4. Developer Tools

- **`ifa check <file>`**: Parses and runs Babalawo static analysis. Verdicts are cached in `.ifa_cache/check/<path-hash>.result` (`src/cache.rs`) and invalidated only by the source file's mtime — edits to `ifa.toml` or a `--target` change do **not** invalidate a cached verdict.
- **`ifa babalawo <path>`**: Runs the static analysis engine (`--strict`, `--format`, `--fast`, `--taboo`).
- **`ifa explain [CODE]`**: Prints a diagnostic rule's title, remedy, and examples. `ifa explain --list` prints all **47** rules.
- **`ifa verify <witness> <file>`**: Verifies a witness log against an `.ifa` source (signature + deterministic replay). `--verify-key` supplies a trusted Ed25519 key.
- **`ifa witness-diff <a.witness> <b.witness>`**: Compares two recorded runs and reports the first divergence.
- **`ifa lsp`**: Starts the Language Server for IDE integration (VS Code, Vim, etc.).
- **`ifa fmt <file>`**: Formats source code according to the canonical Ifá style (`--check`; `--unstable` is accepted but inert).
- **`ifa test [path]`**: Runs all tests (`*_test.ifa` / `test_*.ifa`) in the current project. Omitting `path` walks the CWD.
- **`ifa doc <input> <output>`**: Generates HTML documentation from `.ifa` sources.
- **`ifa debug --file <path>`**: Starts the Debug Adapter Protocol (DAP) server.
- **`ifa deploy`**: Zero-config deployment scanner.
- **`ifa version`**, **`ifa self-update`**: Print version info / update the binary in place.

### 5. Àṣẹ Certificates

- **`ifa cert keygen --out-priv <f> --out-pub <f>`**: Generate an Ed25519 keypair.
- **`ifa cert mint --issuer-key <f> --subject-pub <f> -o <f>`**: Mint a capability certificate (`--fuel`, `--ttl-secs`, `--expires-at`, plus the full `--allow-*` set and `--deny-odu`).
- **`ifa cert delegate --parent-chain <f> ...`**: Attenuate a parent certificate into a narrower one.
- **`ifa cert verify <file> --trust-key <f>`**: Verify a certificate chain.

## Security Model
The CLI enforces **Capability-Based Security**. Programs cannot access network, write files, spawn processes, or read arbitrary env/files without explicit grants. `ifa run`, `ifa runb`, and `ifa pack` intersect CLI `--allow-*` flags with `[capabilities]` in `ifa.toml` (when present) as a ceiling.

## Environment Variables

| Variable | Purpose |
| :--- | :--- |
| `IFA_STACK_SIZE` | CLI worker-thread stack size |
| `IFA_PACK_TRUST_KEY` | Trusted Ed25519 key for pack/cert verification |
| `IFA_PACK_INSPECT` | Inspect a packed bundle without executing |
| `IFA_PACK_WITNESS` | Record a witness from a packed bundle |
| `IFA_PACK_REPLAY` | Replay the witness embedded in a packed bundle |
| `IFA_FIRMWARE_TEMPLATE_DIR` | Locate `ifa-firmware-template` for `ifa flash` |
| `IFA_BYTECODE_PATH` | Payload channel into the firmware container build |
| `CARGO_NET_OFFLINE` | Offline mode for `ifa build` |
