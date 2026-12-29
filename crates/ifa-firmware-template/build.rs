//! Build script for `ifa-firmware-template`.
//!
//! 1. Embeds compiled `.bin` bytecode from `IFA_BYTECODE_PATH` into `OUT_DIR/payload.bin`
//!    without mutating the source tree (falling back to a valid minimal `IFAE` halt image).
//! 2. Emits target-specific bare-metal linker scripts (`STM32`, `RP2040` SRAM, `ESP32-C3`)
//!    with full 64-byte Cortex-M exception vector table assertions when `target_os = "none"`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn default_halt_image() -> Vec<u8> {
    let mut buf = Vec::with_capacity(13);
    buf.extend_from_slice(b"IFAE");
    buf.push(2); // version (EMBEDDED_VERSION = 2)
    buf.push(0); // flags
    buf.extend_from_slice(&0u16.to_le_bytes()); // ikin_len = 0
    buf.extend_from_slice(&1u32.to_le_bytes()); // code_len = 1
    buf.push(0x55); // OpCode::Halt
    buf
}

fn emit_bare_metal_linker_script(out_dir: &Path) {
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let is_rp2040 = env::var("CARGO_FEATURE_RP2040").is_ok();
    let is_esp32 = env::var("CARGO_FEATURE_ESP32").is_ok();

    let script = if arch == "riscv32" || is_esp32 {
        // ESP32-C3 RISC-V memory map (converted via `esptool.py --chip esp32c3 elf2image`)
        r#"
MEMORY
{
    ROM  (rx)  : ORIGIN = 0x42000020, LENGTH = 4096K
    RAM  (rwx) : ORIGIN = 0x3FC80000, LENGTH = 320K
}

ENTRY(_start)

SECTIONS
{
    .text :
    {
        . = ALIGN(4);
        KEEP(*(.init))
        *(.text .text.*)
        *(.rodata .rodata.*)
    } > ROM

    .data :
    {
        . = ALIGN(4);
        _sdata = .;
        *(.data .data.* .sdata .sdata.*)
        . = ALIGN(4);
        _edata = .;
    } > RAM AT > ROM
    _sidata = LOADADDR(.data);

    .bss (NOLOAD) :
    {
        . = ALIGN(4);
        _sbss = .;
        *(.bss .bss.* .sbss .sbss.* COMMON)
        . = ALIGN(4);
        _ebss = .;
    } > RAM

    _stack_start = ORIGIN(RAM) + LENGTH(RAM);
}
"#
    } else if is_rp2040 {
        // RP2040 Cortex-M0+ direct SRAM execution (`picotool load -f -x -t elf`):
        // Avoids any board-specific 256-byte QSPI `boot2` flash stage2 dependency while
        // preserving the full 16-entry (64-byte) ARMv6-M exception vector table at 0x20000000.
        r#"
MEMORY
{
    SRAM_CODE (rwx) : ORIGIN = 0x20000000, LENGTH = 128K
    RAM       (rwx) : ORIGIN = 0x20020000, LENGTH = 128K
}

ENTRY(Reset)

SECTIONS
{
    .vector_table ORIGIN(SRAM_CODE) :
    {
        LONG(ORIGIN(RAM) + LENGTH(RAM));
        KEEP(*(.vector_table.reset_vector));
        KEEP(*(.vector_table.exceptions));
    } > SRAM_CODE

    .text :
    {
        . = ALIGN(4);
        *(.text .text.*)
        *(.rodata .rodata.*)
    } > SRAM_CODE

    .data :
    {
        . = ALIGN(4);
        _sdata = .;
        *(.data .data.*)
        . = ALIGN(4);
        _edata = .;
    } > RAM AT > SRAM_CODE
    _sidata = LOADADDR(.data);

    .bss (NOLOAD) :
    {
        . = ALIGN(4);
        _sbss = .;
        *(.bss .bss.* COMMON)
        . = ALIGN(4);
        _ebss = .;
    } > RAM
}

ASSERT(SIZEOF(.vector_table) == 0x40, "Cortex-M vector table must be exactly 64 bytes (SP + Reset + 14 exceptions)");
"#
    } else {
        // STM32F4 Cortex-M4 Flash (0x0800_0000) + 128K SRAM (0x2000_0000)
        // Full 16-entry (64-byte) ARMv7-M system exception vector table at 0x0800_0000..0x0800_0040.
        r#"
MEMORY
{
    FLASH (rx)  : ORIGIN = 0x08000000, LENGTH = 512K
    RAM   (rwx) : ORIGIN = 0x20000000, LENGTH = 128K
}

ENTRY(Reset)

SECTIONS
{
    .vector_table ORIGIN(FLASH) :
    {
        LONG(ORIGIN(RAM) + LENGTH(RAM));
        KEEP(*(.vector_table.reset_vector));
        KEEP(*(.vector_table.exceptions));
    } > FLASH

    .text :
    {
        . = ALIGN(4);
        *(.text .text.*)
        *(.rodata .rodata.*)
    } > FLASH

    .data :
    {
        . = ALIGN(4);
        _sdata = .;
        *(.data .data.*)
        . = ALIGN(4);
        _edata = .;
    } > RAM AT > FLASH
    _sidata = LOADADDR(.data);

    .bss (NOLOAD) :
    {
        . = ALIGN(4);
        _sbss = .;
        *(.bss .bss.* COMMON)
        . = ALIGN(4);
        _ebss = .;
    } > RAM
}

ASSERT(SIZEOF(.vector_table) == 0x40, "Cortex-M vector table must be exactly 64 bytes (SP + Reset + 14 exceptions)");
"#
    };

    let link_path = out_dir.join("ifa_memory_link.x");
    fs::write(&link_path, script).expect("failed to write bare-metal linker script");
    println!("cargo:rustc-link-search={}", out_dir.display());
    println!("cargo:rustc-link-arg=-Tifa_memory_link.x");
}

fn main() {
    println!("cargo:rerun-if-env-changed=IFA_BYTECODE_PATH");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));

    let payload_bytes = if let Ok(custom_path) = env::var("IFA_BYTECODE_PATH") {
        println!("cargo:rerun-if-changed={}", custom_path);
        fs::read(&custom_path)
            .unwrap_or_else(|e| panic!("Failed to read IFA_BYTECODE_PATH '{}': {}", custom_path, e))
    } else {
        default_halt_image()
    };

    fs::write(out_dir.join("payload.bin"), payload_bytes)
        .expect("Failed to write staged payload.bin to OUT_DIR");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "none" {
        emit_bare_metal_linker_script(&out_dir);
    }
}
