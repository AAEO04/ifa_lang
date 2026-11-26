//! Minimal `#![no_std]` / `no_alloc` firmware container for Ifá-Lang embedded execution.
//!
//! Bundles `ifa_embedded::EmbeddedVm`, disarms boot watchdogs / unresets peripheral clocks,
//! attaches the target MCU's `EmbeddedGrant::SAFE_PERIPHERALS`-isolated `MmioBus` and `Serial`
//! UART driver, loads the `IFAE` Flash image (`Ikin` constant pool + 32-bit bytecode), and runs.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

#[cfg(target_os = "none")]
use core::panic::PanicInfo;
use ifa_embedded::{EmbeddedConfig, EmbeddedResult, EmbeddedVm, VmExit};

/// Compiled `.bin` image (`IFAE` header + `Ikin` Flash string table + 32-bit bytecode)
static BYTECODE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.bin"));

/// Execute the embedded payload once with peripheral-isolated target drivers attached.
pub fn run_firmware_once() -> EmbeddedResult<VmExit> {
    #[cfg(feature = "esp32")]
    {
        use ifa_embedded::targets::esp32::{
            ACTIVE_MMIO_BASE, ESP32_DEFAULT_BAUD, Esp32MmioBus, Esp32Serial, Esp32Variant,
            esp32_disable_boot_watchdogs,
        };
        let variant = Esp32Variant::default_for_arch();
        esp32_disable_boot_watchdogs(variant);
        let mut bus = Esp32MmioBus::new(); // SAFE_PERIPHERALS (blocks SPI Flash / GDMA)
        let mut serial = Esp32Serial::with_variant(variant, ESP32_DEFAULT_BAUD);
        let mut vm = EmbeddedVm::<256, 64>::new(EmbeddedConfig {
            mmio_base: ACTIVE_MMIO_BASE,
        });
        vm.attach_mmio(&mut bus);
        vm.attach_serial(&mut serial);
        let code = vm.load_image(BYTECODE)?;
        return vm.start(code);
    }

    #[cfg(all(not(feature = "esp32"), feature = "rp2040"))]
    {
        use ifa_embedded::targets::rp2040::{
            RESET_IO_BANK0, RESET_PADS_BANK0, RESET_TIMER, RESET_UART0, RP2040_DEFAULT_BAUD,
            RP2040_MMIO_BASE, Rp2040MmioBus, Rp2040Serial, rp2040_unreset_and_init_clocks,
        };
        rp2040_unreset_and_init_clocks(
            RESET_IO_BANK0 | RESET_PADS_BANK0 | RESET_UART0 | RESET_TIMER,
        );
        let mut bus = Rp2040MmioBus::new(); // SAFE_PERIPHERALS
        let mut serial = Rp2040Serial::new(RP2040_DEFAULT_BAUD);
        let mut vm = EmbeddedVm::<256, 64>::new(EmbeddedConfig {
            mmio_base: RP2040_MMIO_BASE,
        });
        vm.attach_mmio(&mut bus);
        vm.attach_serial(&mut serial);
        let code = vm.load_image(BYTECODE)?;
        return vm.start(code);
    }

    #[cfg(all(not(feature = "esp32"), not(feature = "rp2040"), feature = "stm32"))]
    {
        use ifa_embedded::targets::stm32::{
            RCC_AHB1ENR, RCC_BASE, STM32_DEFAULT_BAUD, STM32_MMIO_BASE, Stm32MmioBus, Stm32Serial,
        };
        use ifa_bytecode::embedded::EmbeddedGrant;
        use ifa_embedded::MmioBus as _;
        // Enable GPIOA..GPIOC clocks upfront so `.ifa` GPIO MMIO writes take effect on real silicon
        {
            let mut init_bus = Stm32MmioBus::with_grants(EmbeddedGrant::RAW_ALL);
            let ahb1 = init_bus.read(RCC_AHB1ENR);
            init_bus.write(RCC_BASE + 0x30, ahb1 | 0b111);
        }
        let mut bus = Stm32MmioBus::new(); // SAFE_PERIPHERALS (blocks FLASH_CR / DMA / RCC)
        let mut serial = Stm32Serial::new(STM32_DEFAULT_BAUD);
        let mut vm = EmbeddedVm::<256, 64>::new(EmbeddedConfig {
            mmio_base: STM32_MMIO_BASE,
        });
        vm.attach_mmio(&mut bus);
        vm.attach_serial(&mut serial);
        let code = vm.load_image(BYTECODE)?;
        return vm.start(code);
    }

    #[cfg(not(any(feature = "esp32", feature = "rp2040", feature = "stm32")))]
    {
        let mut vm = EmbeddedVm::<256, 64>::new(EmbeddedConfig::default());
        let code = vm.load_image(BYTECODE)?;
        vm.start(code)
    }
}

/// Main bare-metal firmware entry point
#[no_mangle]
pub extern "C" fn ifa_entry() -> ! {
    let _ = run_firmware_once();
    loop {
        core::hint::spin_loop();
    }
}

// =============================================================================
// BARE-METAL STARTUP (ARM Cortex-M 64-byte Vector Table & RISC-V _start)
// =============================================================================

#[cfg(all(target_os = "none", target_arch = "arm"))]
mod bare_metal_arm {
    extern "C" {
        static mut _sbss: u32;
        static mut _ebss: u32;
        static mut _sdata: u32;
        static mut _edata: u32;
        static _sidata: u32;
    }

    #[no_mangle]
    pub unsafe extern "C" fn DefaultExceptionHandler() -> ! {
        loop {
            core::hint::spin_loop();
        }
    }

    #[no_mangle]
    pub unsafe extern "C" fn Reset() -> ! {
        // On RP2040 SRAM boot, point Cortex-M0+ VTOR (0xE000_ED08) at SRAM vector table (0x2000_0000)
        #[cfg(feature = "rp2040")]
        {
            core::ptr::write_volatile(0xE000_ED08 as *mut u32, 0x2000_0000);
        }

        // Zero .bss
        let mut bss = core::ptr::addr_of_mut!(_sbss);
        let ebss = core::ptr::addr_of_mut!(_ebss);
        while bss < ebss {
            core::ptr::write_volatile(bss, 0);
            bss = bss.add(1);
        }

        // Copy .data from LMA to SRAM
        let mut data = core::ptr::addr_of_mut!(_sdata);
        let edata = core::ptr::addr_of_mut!(_edata);
        let mut idata = core::ptr::addr_of!(_sidata);
        while data < edata {
            core::ptr::write_volatile(data, core::ptr::read_volatile(idata));
            data = data.add(1);
            idata = idata.add(1);
        }

        super::ifa_entry()
    }

    #[link_section = ".vector_table.reset_vector"]
    #[no_mangle]
    pub static RESET_VECTOR: unsafe extern "C" fn() -> ! = Reset;

    /// Exceptions 2..=15 (`0x08..0x40`): NMI, HardFault, MemManage, BusFault, UsageFault,
    /// Reserved x4, SVCall, DebugMon, Reserved, PendSV, SysTick.
    #[link_section = ".vector_table.exceptions"]
    #[no_mangle]
    pub static EXCEPTIONS: [Option<unsafe extern "C" fn() -> !>; 14] = [
        Some(DefaultExceptionHandler), // 2: NMI
        Some(DefaultExceptionHandler), // 3: HardFault
        Some(DefaultExceptionHandler), // 4: MemManage
        Some(DefaultExceptionHandler), // 5: BusFault
        Some(DefaultExceptionHandler), // 6: UsageFault
        None,                          // 7: Reserved
        None,                          // 8: Reserved
        None,                          // 9: Reserved
        None,                          // 10: Reserved
        Some(DefaultExceptionHandler), // 11: SVCall
        Some(DefaultExceptionHandler), // 12: DebugMon
        None,                          // 13: Reserved
        Some(DefaultExceptionHandler), // 14: PendSV
        Some(DefaultExceptionHandler), // 15: SysTick
    ];
}

#[cfg(all(target_os = "none", target_arch = "riscv32"))]
mod bare_metal_riscv {
    core::arch::global_asm!(
        ".section .init, \"ax\"",
        ".global _start",
        "_start:",
        "la sp, _stack_start",
        "j _ifa_riscv_init",
    );

    extern "C" {
        static mut _sbss: u32;
        static mut _ebss: u32;
        static mut _sdata: u32;
        static mut _edata: u32;
        static _sidata: u32;
    }

    #[no_mangle]
    pub unsafe extern "C" fn _ifa_riscv_init() -> ! {
        let mut bss = core::ptr::addr_of_mut!(_sbss);
        let ebss = core::ptr::addr_of_mut!(_ebss);
        while bss < ebss {
            core::ptr::write_volatile(bss, 0);
            bss = bss.add(1);
        }

        let mut data = core::ptr::addr_of_mut!(_sdata);
        let edata = core::ptr::addr_of_mut!(_edata);
        let mut idata = core::ptr::addr_of!(_sidata);
        while data < edata {
            core::ptr::write_volatile(data, core::ptr::read_volatile(idata));
            data = data.add(1);
            idata = idata.add(1);
        }

        super::ifa_entry()
    }
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[cfg(not(target_os = "none"))]
fn main() {
    let _ = run_firmware_once();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_firmware_payload_executes_cleanly() {
        let exit = run_firmware_once().expect("default firmware payload must execute");
        assert!(matches!(exit, VmExit::Halted(_)));
    }
}
