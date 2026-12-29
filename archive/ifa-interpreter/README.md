# Ifá Interpreter (ifa-interpreter)

> [!WARNING]
> **STATUS: ARCHIVED — not part of the workspace**
> This is the legacy "Tree-Walking" interpreter for Ifá-Lang. It lives in `archive/` and is **not** a member of the root workspace (21 members, none of them this crate), so `cargo build --workspace` and `cargo test --workspace` never touch it.

## Overview

The Ifá Interpreter was the original bootstrap engine for the language. It executes Ifá-Lang code by "walking" the Abstract Syntax Tree (AST) directly. It is significantly slower and less secure than the bytecode VM, and it is no longer used for anything.

## Why this crate is kept

- **Historical reference**: the original bootstrap engine, retained for archaeology.
- **Differential baseline**: if the VM and this interpreter ever disagree on a program, that points at a compiler bug. It is not wired into CI.

It does **not** back the REPL — `ifa repl` runs on `ifa-vm` like every other execution path.

## Migration Path

If you are writing new code or embedding Ifá-Lang in a Rust project, **do not use this crate.**

- Use **`ifa-compiler`** to generate `.ifab` bytecode files (format version 5).
- Use **`ifa-vm`** to execute that bytecode with native performance and hardened sandboxing.

## Status of the migration

Phase 2 Unification is **complete**: `ifa-vm` is the singular execution path for the whole language, from the REPL to production binaries. This crate is frozen — no further development, no workspace integration, no support.
