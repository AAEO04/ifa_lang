# Ifá Bytecode (ifa-bytecode)

The foundational crate for the Ifá-Lang runtime ecosystem. It defines the instruction set architecture (ISA), binary file format (`.ifab`), and standard error codes.

## Features

- **Standard OpCodes**: `OpCode` enum defining the VM instruction set with stable discriminants.
- **Binary Format**: `format` module defining the `.ifab` header, instruction section, and constant pool.
- **Error Codes**: `ErrorCode` enum for consistent error reporting across FFI and runtimes.
- **Stack Machine Semantics**: Documented stack effects for every instruction.
- **No-std Compatible**: Zero-dependency crate, perfect for `no_std` embedded targets.

## Instruction Set Architecture (ISA)

The ISA is divided into functional ranges. The hosted `OpCode` enum has **106 variants** (`lib.rs:64-313`):

| Range | Category | Count | Examples |
| :--- | :--- | :--- | :--- |
| `0x01-0x0A` | Stack Ops | 10 | `Push`, `Pop`, `Dup`, `Swap` |
| `0x10-0x1F` | Memory Ops | 16 | `Load8`, `Load16`, `Load32`, `Load64`, `StoreLocal` |
| `0x20-0x27` | Arithmetic | 8 | `Add`, `Sub`, `Mul`, `Div`, `Pow` |
| `0x30-0x36` | Bitwise | 7 | `And`, `Or`, `Xor`, `Not` |
| `0x40-0x45` | Comparison | 6 | `Eq`, `Ne`, `Lt`, `Le` |
| `0x50-0x5F` | Control Flow | 16 | `Jump`, `Call`, `Return`, `Await`, `TailCall`, `EpochBegin` |
| `0x60-0x63` | Type Conversions | 4 | `ToInt`, `ToFloat`, `ToString`, `ToBool` |
| `0x70-0x7D` | Collections | 14 | `BuildList`, `BuildMap`, `GetIndex`, `SetIndex` |
| `0x80-0x84` | IO | 5 | `Print`, `PrintRaw`, `Input`, `Import` |
| `0x90-0x93` | Advanced Calls | 4 | `CallMethod`, `CallOdu`, `PushFn`, `MakeClosure` |
| `0xA0-0xAC` | Exceptions | 13 | `TryBegin`, `TryEnd`, `Throw`, `FinallyBegin` |
| `0xB0-0xB2` | Superinstructions | 3 | `AddLocalInt`, `SubLocalInt`, `LtLocalIntJumpIfFalse` |

A separate **`EmbeddedOpCode`** enum (`embedded.rs:51-159`) carries **45 variants** for `ifa-embedded` targets, including pointer aliases `Deref` (`0x12`) and `StoreDeref` (`0x16`).

## Stack Machine Semantics

Ifá uses a **pure stack machine** model. Every instruction defines its "Stack Effect" — what it consumes and what it produces.

### Stack Notation
`[bottom, ..., top-1, top] -> [bottom, ..., result]`

### Examples:
- **`Add` (0x20)**: `[a, b] -> [a + b]`
- **`Load8` (0x10)**: `[addr] -> [u8_value]`
- **`StoreLocal` (0x19)**: `[value] -> []` (Index is an instruction operand)
- **`Call` (0x53)**: `[arg1, ..., argN, fn_ptr] -> [result]`

## Binary File Format (.ifab)

Compiled Ifá binaries (`.ifab`) are composed of a header followed by three major sections:

1. **Header**: Magic bytes `IFA\0`, **format version 5** (`format.rs:7`), and section sizes.
2. **Instruction Section**: Raw byte stream of OpCodes and their immediate operands.
3. **Constant Pool**: Tagged values (Strings, Large Integers, Floats) referenced by index.

The embedded target uses a separate format: magic `IFAE`, **version 2**, 12-byte header (`embedded.rs:10-17`).

### Constant Pool Encoding
Constants are prefixed with a type tag:
- `0x00`: Nil
- `0x01`: Bool
- `0x02`: Integer (i64, Little-Endian)
- `0x03`: Float (f64, Little-Endian)
- `0x04`: String (u32 length + UTF-8 payload)

## Error Codes

Standard 16-bit error codes ensure that a `StackOverflow` or `DivByZero` is interpreted the same way whether it's running in a desktop VM, a WASM sandbox, or on an ESP32.
