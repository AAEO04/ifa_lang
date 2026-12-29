# Compatibility Guide

Ifá-Lang targets **source compatibility** across supported profiles and **explicit versioned binary compatibility** for compiled bytecode containers.

## 1. Binary Formats

| Container | Magic | Version | Header | Notes |
|---|---|---|---|---|
| `.ifab` (Hosted VM) | `IFA\0` | `5` | 15 bytes (`BytecodeHeader`) | `ifa_bytecode::format::VERSION == 5`. v4 headers are rejected (`UnsupportedVersion`). |
| `IFAE` (Embedded) | `IFAE` | `2` | 12 bytes | `ifa_bytecode::embedded::EMBEDDED_VERSION == 2` (`Ikin` Flash string pool + static records). |
| `IFAPACK\0` (Bundle) | `IFAPACK\0` | — | Self-executing trailer | Bundles `.ifab` + capability/witness policy (`ifa pack` / `ifa pack-verify`). |

> **Standalone `.ifab` rule:** `ifa runb <file.ifab>` currently re-parses the matching `.ifa` source for Babalawo verification before executing.

## 2. Runtime Profile Matrix

| Feature | `ifa-vm` (`Native64`) | `ifa-embedded` (`Embedded32`) | `ifa-wasm` (Browser) |
|---|---|---|---|
| **OpCodes** | Full `OpCode` set | `no_std` subset (`OpCode::is_supported_on`) | Core VM subset (no native FS/OS) |
| **Numbers** | 64-bit `Int(i64)` / `Float(f64)` | 32-bit `i32` / `f32` (software float on Cortex-M0+) | 64-bit `Int` / `Float` |
| **Strings** | `Box<String>` (full UTF-8) | `Ikin` Flash-interned UTF-8 | `Box<String>` (full UTF-8) |
| **Lists** | `IfaGc<Vec<IfaValue>>` | `heapless::Vec` / static arrays | `IfaGc<Vec<IfaValue>>` |
| **Maps** | `IfaGc<IndexMap<CompactString, IfaValue>>` (insertion-ordered) | Rejected by Babalawo `target_check` | `IfaGc<IndexMap<CompactString, IfaValue>>` |
| **Control flow** | Closures, `try`/`catch`, `async`/`await`, modules | Functions, loops, scalars, `struct` records, MMIO | Closures, `try`/`catch`, governed `run_governed` |

For exact opcode and feature-flag matrices, see [Target Profiles](docs/book/vol2/ch36-target-profiles.html) and [Binary & Wire Formats](docs/book/vol2/ch38-binary-formats.html).

## 3. Versioning Policy (`1.3.1`)

Ifá-Lang follows [Semantic Versioning 2.0.0](https://semver.org/):
- **Major (`1.x -> 2.x`):** Breaking changes to `.ifab` binary layout or core language syntax.
- **Minor (`1.2 -> 1.3`):** New `OpCode`s, Odù standard library additions, or new CLI subcommands.
- **Patch (`1.3.0 -> 1.3.1`):** Bug fixes and backwards-compatible runtime/tooling improvements.
