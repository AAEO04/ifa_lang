//! ESP32 / ESP32-C3 Peripheral MMIO Register Mappings & Drivers
//!
//! Concrete `no_std` / `no_alloc` register-level drivers supporting both classic ESP32 (`0x3FF4_0000`)
//! and RISC-V ESP32-C3 (`0x6000_0000`, `riscv32imc-unknown-none-elf`):
//! - GPIO (`GPIO_OUT_W1TS`, `GPIO_OUT_W1TC`, `GPIO_ENABLE_W1TS`, `GPIO_IN`)
//! - UART0 (`UART_FIFO`, `UART_STATUS`, `UART_CLKDIV`)
//! - Hardware Timer (`TIMG0` / `SYSTIMER`)

use crate::targets::RawMmio;
use crate::{DelayUs, EmbeddedError, InputPin, MmioBus, OutputPin, Serial};
use ifa_bytecode::embedded::EmbeddedGrant;

pub const ESP32_MMIO_BASE: u32 = 0x3FF0_0000;
pub const ESP32_MMIO_END: u32 = 0x3FF7_FFFF;
pub const ESP32C3_MMIO_BASE: u32 = 0x6000_0000;
pub const ESP32C3_MMIO_END: u32 = 0x600C_FFFF;

pub const ESP32_DEFAULT_BAUD: u32 = 115_200;
pub const ESP32_CLOCK_HZ: u32 = 160_000_000; // 160 MHz (ESP32-C3 / ESP32 standard CPU clock)

// --- Peripheral Base Addresses ---
#[cfg(target_arch = "riscv32")]
pub const ACTIVE_MMIO_BASE: u32 = ESP32C3_MMIO_BASE;
#[cfg(not(target_arch = "riscv32"))]
pub const ACTIVE_MMIO_BASE: u32 = ESP32_MMIO_BASE;

pub const ESP_UART0_OFFSET: u32 = 0x0004_0000; // 0x3FF4_0000 on ESP32; 0x6000_0000 on C3 handled via variant
pub const ESP_GPIO_OFFSET: u32 = 0x0004_4000; // 0x3FF4_4000 on ESP32; 0x6000_4000 on C3

// --- GPIO Register Offsets (ESP32 & ESP32-C3 TRM §IO_MUX / GPIO) ---
pub const GPIO_OUT_OFFSET: u32 = 0x04;
pub const GPIO_OUT_W1TS_OFFSET: u32 = 0x08;
pub const GPIO_OUT_W1TC_OFFSET: u32 = 0x0C;
pub const GPIO_ENABLE_OFFSET: u32 = 0x20;
pub const GPIO_ENABLE_W1TS_OFFSET: u32 = 0x24;
pub const GPIO_ENABLE_W1TC_OFFSET: u32 = 0x28;
pub const GPIO_IN_OFFSET: u32 = 0x3C;

// --- UART0 Register Offsets (ESP32 / ESP32-C3 TRM §UART) ---
pub const UART_FIFO_OFFSET: u32 = 0x00;
pub const UART_CLKDIV_OFFSET: u32 = 0x14;
pub const UART_STATUS_OFFSET: u32 = 0x1C;
pub const UART_FIFO_CAPACITY: u32 = 128;

// --- Timer Group 0 Register Offsets ---
pub const TIMG0_T0CONFIG_OFFSET: u32 = 0x00;
pub const TIMG0_T0LO_OFFSET: u32 = 0x04;
pub const TIMG0_T0UPDATE_OFFSET: u32 = 0x0C;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Esp32Variant {
    Esp32,
    Esp32C3,
}

impl Esp32Variant {
    pub const fn default_for_arch() -> Self {
        #[cfg(target_arch = "riscv32")]
        {
            Self::Esp32C3
        }
        #[cfg(not(target_arch = "riscv32"))]
        {
            Self::Esp32
        }
    }

    pub const fn gpio_base(self) -> u32 {
        match self {
            Self::Esp32 => 0x3FF4_4000,
            Self::Esp32C3 => 0x6000_4000,
        }
    }

    pub const fn uart0_base(self) -> u32 {
        match self {
            Self::Esp32 => 0x3FF4_0000,
            Self::Esp32C3 => 0x6000_0000,
        }
    }

    pub const fn timg0_base(self) -> u32 {
        match self {
            Self::Esp32 => 0x3FF5_F000,
            Self::Esp32C3 => 0x6001_F000,
        }
    }
}

pub struct Esp32Target {
    pub mmio_base: u32,
    pub clock_hz: u32,
    pub baud_rate: u32,
    pub variant: Esp32Variant,
}

impl Default for Esp32Target {
    fn default() -> Self {
        let variant = Esp32Variant::default_for_arch();
        Self {
            mmio_base: ACTIVE_MMIO_BASE,
            clock_hz: ESP32_CLOCK_HZ,
            baud_rate: ESP32_DEFAULT_BAUD,
            variant,
        }
    }
}

/// Concrete MMIO bus for ESP32 (`0x3FF0_0000..=0x3FF7_FFFF`) and ESP32-C3 (`0x6000_0000..=0x600C_FFFF`)
/// with `EmbeddedGrant` peripheral isolation (`W4`, blocking SPI0/SPI1 Flash & GDMA unless `RAW_ALL`).
#[derive(Debug, Clone, Copy)]
pub struct Esp32MmioBus {
    pub base: u32,
    pub grants: EmbeddedGrant,
    raw: RawMmio,
}

impl Default for Esp32MmioBus {
    fn default() -> Self {
        Self::new()
    }
}

impl Esp32MmioBus {
    pub fn new() -> Self {
        Self::with_grants(EmbeddedGrant::SAFE_PERIPHERALS)
    }

    pub fn with_grants(grants: EmbeddedGrant) -> Self {
        Self {
            base: ACTIVE_MMIO_BASE,
            grants,
            raw: RawMmio::new(),
        }
    }

    #[inline]
    pub const fn allows_addr(&self, addr: u32) -> bool {
        let in_window = (addr >= ESP32_MMIO_BASE && addr <= ESP32_MMIO_END)
            || (addr >= ESP32C3_MMIO_BASE && addr <= ESP32C3_MMIO_END);
        if !in_window {
            return false;
        }
        if (self.grants.0 & EmbeddedGrant::RAW_ALL.0) != 0 {
            return true;
        }
        // GPIO blocks (0x3FF4_4000 / 0x6000_4000)
        if (addr >= 0x3FF4_4000 && addr < 0x3FF4_5000)
            || (addr >= 0x6000_4000 && addr < 0x6000_5000)
        {
            return self.grants.allows(EmbeddedGrant::GPIO);
        }
        // UART0 blocks (0x3FF4_0000 / 0x6000_0000)
        if (addr >= 0x3FF4_0000 && addr < 0x3FF4_1000)
            || (addr >= 0x6000_0000 && addr < 0x6000_1000)
        {
            return self.grants.allows(EmbeddedGrant::UART);
        }
        // TIMG0 blocks (0x3FF5_F000 / 0x6001_F000)
        if (addr >= 0x3FF5_F000 && addr < 0x3FF6_0000)
            || (addr >= 0x6001_F000 && addr < 0x6002_0000)
        {
            return self.grants.allows(EmbeddedGrant::TIMER);
        }
        false
    }
}

/// Disarm the boot-enabled hardware watchdogs (`MWDT0`, `MWDT1`, `RWDT`, and `SWD`) on ESP32-C3 / ESP32
/// so bare-metal execution does not reset-loop when taking control from the ROM bootloader.
pub fn esp32_disable_boot_watchdogs(variant: Esp32Variant) {
    const WDT_WKEY: u32 = 0x50D8_3AA1;
    const SWD_WKEY: u32 = 0x8F1D_312A;
    let mut bus = Esp32MmioBus::with_grants(EmbeddedGrant::RAW_ALL);
    match variant {
        Esp32Variant::Esp32C3 => {
            // TIMG0 MWDT0 (0x6001_F048 config0, 0x6001_F064 wprotect)
            bus.write(0x6001_F064, WDT_WKEY);
            bus.write(0x6001_F048, 0);
            // TIMG1 MWDT1 (0x6002_0048 config0, 0x6002_0064 wprotect)
            bus.write(0x6002_0064, WDT_WKEY);
            bus.write(0x6002_0048, 0);
            // RTC_CNTL RWDT (0x6000_8090 config0, 0x6000_80A4 wprotect) & SWD (0x6000_80AC / 0x6000_80B0)
            bus.write(0x6000_80A4, WDT_WKEY);
            bus.write(0x6000_8090, 0);
            bus.write(0x6000_80B0, SWD_WKEY);
            let swd = bus.read(0x6000_80AC) | (1 << 30); // SWD_AUTO_FEED_EN
            bus.write(0x6000_80AC, swd);
        }
        Esp32Variant::Esp32 => {
            // TIMG0 MWDT0 (0x3FF5_F048 config0, 0x3FF5_F064 wprotect)
            bus.write(0x3FF5_F064, WDT_WKEY);
            bus.write(0x3FF5_F048, 0);
            // RTC_CNTL RWDT (0x3FF4_808C config0, 0x3FF4_80A4 wprotect)
            bus.write(0x3FF4_80A4, WDT_WKEY);
            bus.write(0x3FF4_808C, 0);
        }
    }
}

impl MmioBus for Esp32MmioBus {
    fn read(&mut self, addr: u32) -> u32 {
        if !self.allows_addr(addr) {
            return 0;
        }
        self.raw.read32(addr)
    }

    fn write(&mut self, addr: u32, val: u32) {
        if !self.allows_addr(addr) {
            return;
        }
        #[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
        {
            for gpio_base in [
                Esp32Variant::Esp32.gpio_base(),
                Esp32Variant::Esp32C3.gpio_base(),
            ] {
                if addr == gpio_base + GPIO_OUT_W1TS_OFFSET {
                    let out = self.raw.read32(gpio_base + GPIO_OUT_OFFSET) | val;
                    self.raw.write32(gpio_base + GPIO_OUT_OFFSET, out);
                    self.raw.write32(gpio_base + GPIO_IN_OFFSET, out);
                    return;
                }
                if addr == gpio_base + GPIO_OUT_W1TC_OFFSET {
                    let out = self.raw.read32(gpio_base + GPIO_OUT_OFFSET) & !val;
                    self.raw.write32(gpio_base + GPIO_OUT_OFFSET, out);
                    self.raw.write32(gpio_base + GPIO_IN_OFFSET, out);
                    return;
                }
                if addr == gpio_base + GPIO_ENABLE_W1TS_OFFSET {
                    let en = self.raw.read32(gpio_base + GPIO_ENABLE_OFFSET) | val;
                    self.raw.write32(gpio_base + GPIO_ENABLE_OFFSET, en);
                    return;
                }
                if addr == gpio_base + GPIO_ENABLE_W1TC_OFFSET {
                    let en = self.raw.read32(gpio_base + GPIO_ENABLE_OFFSET) & !val;
                    self.raw.write32(gpio_base + GPIO_ENABLE_OFFSET, en);
                    return;
                }
            }
        }
        self.raw.write32(addr, val);
    }

    fn try_read(&mut self, addr: u32) -> crate::EmbeddedResult<u32> {
        if !self.allows_addr(addr) {
            return Err(crate::EmbeddedError::HalError(
                "ESP32 MMIO read denied or out of range",
            ));
        }
        if addr & 0x3 != 0 {
            return Err(crate::EmbeddedError::HalError(
                "Unaligned 32-bit ESP32 MMIO read",
            ));
        }
        Ok(self.raw.read32(addr))
    }

    fn try_write(&mut self, addr: u32, val: u32) -> crate::EmbeddedResult<()> {
        if !self.allows_addr(addr) {
            return Err(crate::EmbeddedError::HalError(
                "ESP32 MMIO write denied or out of range",
            ));
        }
        if addr & 0x3 != 0 {
            return Err(crate::EmbeddedError::HalError(
                "Unaligned 32-bit ESP32 MMIO write",
            ));
        }
        self.write(addr, val);
        Ok(())
    }
}

/// ESP32 / ESP32-C3 GPIO driver mapped to `GPIO_OUT_W1TS`, `GPIO_OUT_W1TC`, and `GPIO_IN`.
pub struct Esp32GpioPin {
    pin: u8,
    is_output: bool,
    variant: Esp32Variant,
    bus: Esp32MmioBus,
}

impl Esp32GpioPin {
    pub fn new(pin: u8, is_output: bool) -> Self {
        Self::with_variant(Esp32Variant::default_for_arch(), pin, is_output)
    }

    pub fn with_variant(variant: Esp32Variant, pin: u8, is_output: bool) -> Self {
        let mut bus = Esp32MmioBus::new();
        let pin = pin.min(31);
        let gpio_base = variant.gpio_base();
        if is_output {
            bus.write(gpio_base + GPIO_ENABLE_W1TS_OFFSET, 1u32 << pin);
        } else {
            bus.write(gpio_base + GPIO_ENABLE_W1TC_OFFSET, 1u32 << pin);
        }
        Self {
            pin,
            is_output,
            variant,
            bus,
        }
    }

    pub fn bus_mut(&mut self) -> &mut Esp32MmioBus {
        &mut self.bus
    }
}

impl InputPin for Esp32GpioPin {
    fn is_high(&self) -> bool {
        let in_reg = self
            .bus
            .raw
            .read32(self.variant.gpio_base() + GPIO_IN_OFFSET);
        ((in_reg >> self.pin) & 1) != 0
    }
}

impl OutputPin for Esp32GpioPin {
    fn set_high(&mut self) {
        if self.is_output {
            self.bus.write(
                self.variant.gpio_base() + GPIO_OUT_W1TS_OFFSET,
                1u32 << self.pin,
            );
        }
    }

    fn set_low(&mut self) {
        if self.is_output {
            self.bus.write(
                self.variant.gpio_base() + GPIO_OUT_W1TC_OFFSET,
                1u32 << self.pin,
            );
        }
    }

    fn toggle(&mut self) {
        if self.is_output {
            let out = self.bus.read(self.variant.gpio_base() + GPIO_OUT_OFFSET);
            if ((out >> self.pin) & 1) != 0 {
                self.set_low();
            } else {
                self.set_high();
            }
        }
    }
}

/// ESP32 / ESP32-C3 UART0 driver (`no_std`, `no_alloc`).
pub struct Esp32Serial {
    baud: u32,
    variant: Esp32Variant,
    bus: Esp32MmioBus,
    #[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
    tx_log: heapless::Vec<u8, 256>,
}

impl Esp32Serial {
    pub fn new(baud: u32) -> Self {
        Self::with_variant(Esp32Variant::default_for_arch(), baud)
    }

    pub fn with_variant(variant: Esp32Variant, baud: u32) -> Self {
        let mut bus = Esp32MmioBus::new();
        let uart_base = variant.uart0_base();
        if let Some(clkdiv) = 80_000_000u32.checked_div(baud) {
            bus.write(uart_base + UART_CLKDIV_OFFSET, clkdiv);
        }
        Self {
            baud,
            variant,
            bus,
            #[cfg(not(any(
                target_arch = "arm",
                target_arch = "riscv32",
                target_arch = "xtensa"
            )))]
            tx_log: heapless::Vec::new(),
        }
    }

    pub const fn baud(&self) -> u32 {
        self.baud
    }

    #[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
    pub fn tx_bytes(&self) -> &[u8] {
        &self.tx_log
    }
}

impl Serial for Esp32Serial {
    fn write_byte(&mut self, byte: u8) -> Result<(), EmbeddedError> {
        let uart_base = self.variant.uart0_base();
        let mut spins = 0u32;
        // TXFIFO_CNT is in bits [16..=23] of UART_STATUS_REG
        while ((self.bus.read(uart_base + UART_STATUS_OFFSET) >> 16) & 0xFF) >= UART_FIFO_CAPACITY {
            spins += 1;
            if spins > 100_000 {
                return Err(EmbeddedError::HalError("ESP32 UART0 TX FIFO full timeout"));
            }
            core::hint::spin_loop();
        }
        self.bus.write(uart_base + UART_FIFO_OFFSET, byte as u32);
        #[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
        {
            let _ = self.tx_log.push(byte);
        }
        Ok(())
    }

    fn read_byte(&mut self) -> Option<u8> {
        if self.available() {
            let uart_base = self.variant.uart0_base();
            Some((self.bus.read(uart_base + UART_FIFO_OFFSET) & 0xFF) as u8)
        } else {
            None
        }
    }

    fn available(&self) -> bool {
        let uart_base = self.variant.uart0_base();
        (self.bus.raw.read32(uart_base + UART_STATUS_OFFSET) & 0xFF) > 0
    }
}

/// ESP32 / ESP32-C3 microsecond delay backed by Timer Group 0 (`TIMG0_T0LO`).
pub struct Esp32Delay {
    variant: Esp32Variant,
    bus: Esp32MmioBus,
}

impl Default for Esp32Delay {
    fn default() -> Self {
        Self::new()
    }
}

impl Esp32Delay {
    pub fn new() -> Self {
        let variant = Esp32Variant::default_for_arch();
        let mut bus = Esp32MmioBus::new();
        let timg = variant.timg0_base();
        // Enable 1 MHz divider (80 MHz APB / 80) + counter enable (bit 31) + increase (bit 30)
        bus.write(
            timg + TIMG0_T0CONFIG_OFFSET,
            (1 << 31) | (1 << 30) | (80 << 13),
        );
        Self { variant, bus }
    }
}

impl DelayUs for Esp32Delay {
    fn delay_us(&mut self, us: u32) {
        let timg = self.variant.timg0_base();
        self.bus.write(timg + TIMG0_T0UPDATE_OFFSET, 1);
        let start = self.bus.read(timg + TIMG0_T0LO_OFFSET);
        #[cfg(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa"))]
        {
            loop {
                self.bus.write(timg + TIMG0_T0UPDATE_OFFSET, 1);
                if self.bus.read(timg + TIMG0_T0LO_OFFSET).wrapping_sub(start) >= us {
                    break;
                }
                core::hint::spin_loop();
            }
        }
        #[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
        {
            self.bus
                .write(timg + TIMG0_T0LO_OFFSET, start.wrapping_add(us));
        }
    }
}
