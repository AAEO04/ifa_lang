# Ifá-Embedded Observable Behavior Contract (`EmbeddedVm`)

This 1-page specification defines the observable execution contract for `ifa-embedded` (`EmbeddedVm` + `IFAE` v2) and how it relates to hosted `IfaVM`.

## 1. Numeric Widths & Overflow
| Type | 32-bit MCU default | 64-bit host / `force_64bit` | Overflow / Wraparound |
|---|---|---|---|
| `IfaInt` | `i32` | `i64` | Two's-complement wraparound (`wrapping_add`, `wrapping_sub`, `wrapping_mul`, `wrapping_neg`, `wrapping_div`, `wrapping_rem`) |
| `IfaFloat` | `f32` | `f64` | IEEE-754 arithmetic |

- **Division / Modulo by zero:** `Int` (`y == 0`) and `Float` (`y == 0.0`) return `Err(EmbeddedError::DivisionByZero)`.
- **`IfaVM` parity boundary:** Hosted `IfaVM` always uses `i64` / `f64`. Programs relying on 64-bit integer range must enable `force_64bit` (or stay within `i32` bounds).

## 2. Memory, `ailewu` Pointers & MMIO
- **Fixed capacities:** `EmbeddedVm<OPON_SIZE, STACK_SIZE>` uses fixed `heapless::Vec` storage (`no_alloc`). Call-frame depth is bounded by `64` frames (`CallStackOverflow` on overflow).
- **No `Int ↔ Ptr` coercion:** `Ptr(u32)` is a distinct value variant; `Load*` / `Store*` require `EmbeddedValue::Ptr` (`HalError` otherwise).
- **Local `Opon` RAM (`addr < config.mmio_base`):**
  - `Store*` grows `opon` up to `OPON_SIZE` and returns `Err(EmbeddedError::MemoryOutOfBounds)` if `addr as usize >= OPON_SIZE`.
  - `Load*` out-of-bounds returns `EmbeddedValue::Null`.
- **Peripheral MMIO (`addr >= config.mmio_base`):**
  - Dispatched through `MmioBus::try_read*` / `try_write*`.
  - Requires an attached `MmioBus` (`HalError("MMIO bus not attached")`), a valid `EmbeddedGrant` bit (`GPIO`, `UART`, `TIMER`, or `RAW_ALL`), an in-window peripheral address, and natural alignment for 16-bit (`addr & 1 == 0`) and 32-bit (`addr & 3 == 0`) accesses — otherwise traps with `Err(EmbeddedError::HalError(_))`.

- **Aggregates (`IFAE` v2 fixed arrays & static records):**
  - `[e0, e1, ...]` (≤ 255 elements) and static string-keyed records `{ "x": ..., "y": ... }` allocate contiguous `OponRegion` slots inside `opon` and pass `EmbeddedValue::Ptr(base)` on the stack (no heap `Vec` or field-name strings in bytecode).
  - `GetIndex` / `SetIndex` verify `Ptr(base)` belongs to a live `OponRegion` and trap with `Err(EmbeddedError::MemoryOutOfBounds)` if `idx < 0 || idx >= region.len`.
  - `EpochBegin` / `EpochEnd` reclaim `opon` and `regions` back to the saved mark on scope exit.

## 3. Supported Language Profile (`Target::EmbeddedTier0`)
- **Allowed:** `IfaInt`, `IfaFloat`, `Bool`, `Null`, fixed-size `[T; N]` arrays (≤ 255), static string-keyed records (≤ 255 fields), `ailewu` blocks, `ti`/`bibẹkọ`, `nigba` (`while`) loops, top-level `ese` functions, `EmbeddedIkin` Flash strings (`IFAE` v2 container), cooperative `IrokePoller` yields.
- **Rejected statically by Babalawo:** Closures, `async`/`reti`, `try`/`catch`, `import`, dynamic `Map`s / `Set`s, arrays/records > 255 elements, and ungranted `OduDomain`s.
- **Interrupt rule:** ISRs stay native Rust; `IrokePoller` signals `EmbeddedVm` to yield cooperatively between instructions.
