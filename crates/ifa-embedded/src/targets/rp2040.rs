//! RP2040 Peripheral MMIO Register Mappings & Drivers (RP2040 Datasheet §2.3, §2.19, §4.2, §4.6)
//!
//! Concrete `no_std` / `no_alloc` register-level drivers for Single-Cycle IO GPIO (`SIO` + `IO_BANK0`),
//! ARM PrimeCell PL011 UART (`UART0`), and the 1 MHz microsecond hardware timer (`TIMERAWL`).

use crate::targets::RawMmio;
use crate::{DelayUs, EmbeddedError, InputPin, MmioBus, OutputPin, Serial};
use ifa_bytecode::embedded::EmbeddedGrant;

pub const RP2040_MMIO_BASE: u32 = 0x4000_0000;
pub const RP2040_APB_END: u32 = 0x4FFF_FFFF;
pub const RP2040_DEFAULT_BAUD: u32 = 115_200;
/// External 12 MHz crystal oscillator present on Raspberry Pi Pico / RP2040 reference boards.
pub const RP2040_XOSC_HZ: u32 = 12_000_000;
pub const RP2040_CLOCK_HZ: u32 = RP2040_XOSC_HZ;

// --- RESETS Subsystem (§2.14.3) ---
pub const RESETS_BASE: u32 = 0x4000_C000;
pub const RESETS_RESET: u32 = RESETS_BASE;
pub const RESETS_RESET_CLR: u32 = RESETS_BASE + 0x3000; // Atomic bit-clear alias
pub const RESETS_RESET_DONE: u32 = RESETS_BASE + 0x08;
pub const RESET_IO_BANK0: u32 = 1 << 5;
pub const RESET_PADS_BANK0: u32 = 1 << 8;
pub const RESET_TIMER: u32 = 1 << 21;
pub const RESET_UART0: u32 = 1 << 22;

// --- XOSC & Clocks (§2.15, §2.16) ---
pub const CLOCKS_CLK_REF_CTRL: u32 = 0x4000_8030;
pub const CLOCKS_CLK_SYS_CTRL: u32 = 0x4000_803C;
pub const CLOCKS_CLK_PERI_CTRL: u32 = 0x4000_8048;
pub const XOSC_CTRL: u32 = 0x4002_4000;
pub const XOSC_STATUS: u32 = 0x4002_4004;
pub const XOSC_STARTUP: u32 = 0x4002_400C;
pub const WATCHDOG_TICK: u32 = 0x4005_802C;

// --- IO_BANK0 & PADS_BANK0 Pad Muxing (§2.19.6) ---
pub const IO_BANK0_BASE: u32 = 0x4001_4000;
pub const PADS_BANK0_BASE: u32 = 0x4001_C000;
pub const IO_FUNCSEL_UART: u32 = 2;
pub const IO_FUNCSEL_SIO: u32 = 5;

// --- Single-Cycle IO Block (SIO, §2.3.1.7) ---
pub const SIO_BASE: u32 = 0xD000_0000;
pub const SIO_END: u32 = 0xD000_01FF;
pub const SIO_GPIO_IN: u32 = SIO_BASE + 0x004;
pub const SIO_GPIO_OUT: u32 = SIO_BASE + 0x010;
pub const SIO_GPIO_OUT_SET: u32 = SIO_BASE + 0x014;
pub const SIO_GPIO_OUT_CLR: u32 = SIO_BASE + 0x018;
pub const SIO_GPIO_OUT_XOR: u32 = SIO_BASE + 0x01C;
pub const SIO_GPIO_OE: u32 = SIO_BASE + 0x020;
pub const SIO_GPIO_OE_SET: u32 = SIO_BASE + 0x024;
pub const SIO_GPIO_OE_CLR: u32 = SIO_BASE + 0x028;

// --- PL011 UART0 (§4.2.8) ---
pub const UART0_BASE: u32 = 0x4003_4000;
pub const UART_DR_OFFSET: u32 = 0x00;
pub const UART_FR_OFFSET: u32 = 0x18;
pub const UART_IBRD_OFFSET: u32 = 0x24;
pub const UART_FBRD_OFFSET: u32 = 0x28;
pub const UART_LCR_H_OFFSET: u32 = 0x2C;
pub const UART_CR_OFFSET: u32 = 0x30;
pub const UART_FR_RXFE: u32 = 1 << 4;
pub const UART_FR_TXFF: u32 = 1 << 5;
pub const UART_LCR_H_FEN: u32 = 1 << 4;
pub const UART_LCR_H_WLEN8: u32 = 0b11 << 5;
pub const UART_CR_UARTEN: u32 = 1 << 0;
pub const UART_CR_TXE: u32 = 1 << 8;
pub const UART_CR_RXE: u32 = 1 << 9;

// --- 1 MHz Microsecond Timer (§4.6.5) ---
pub const TIMER_BASE: u32 = 0x4005_4000;
pub const TIMER_TIMERAWL: u32 = TIMER_BASE + 0x28;

pub struct Rp2040Target {
    pub mmio_base: u32,
    pub clock_hz: u32,
    pub baud_rate: u32,
    pub dual_core: bool,
}

impl Default for Rp2040Target {
    fn default() -> Self {
        Self {
            mmio_base: RP2040_MMIO_BASE,
            clock_hz: RP2040_CLOCK_HZ,
            baud_rate: RP2040_DEFAULT_BAUD,
            dual_core: true,
        }
    }
}

/// Concrete MMIO bus covering RP2040 APB peripherals (`0x4000_0000..=0x4FFF_FFFF`)
/// and Single-Cycle IO (`0xD000_0000..=0xD000_01FF`), gated by `EmbeddedGrant` (`W4`).
#[derive(Debug, Clone, Copy)]
pub struct Rp2040MmioBus {
    pub base: u32,
    pub grants: EmbeddedGrant,
    raw: RawMmio,
}

impl Default for Rp2040MmioBus {
    fn default() -> Self {
        Self::new()
    }
}

impl Rp2040MmioBus {
    pub fn new() -> Self {
        Self::with_grants(EmbeddedGrant::SAFE_PERIPHERALS)
    }

    pub fn with_grants(grants: EmbeddedGrant) -> Self {
        #[allow(unused_mut)]
        let mut raw = RawMmio::new();
        #[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
        {
            raw.write32(UART0_BASE + UART_FR_OFFSET, UART_FR_RXFE);
            raw.write32(XOSC_STATUS, 1 << 31); // XOSC STABLE bit ready in simulation
            raw.write32(RESETS_RESET_DONE, 0xFFFF_FFFF);
        }
        Self {
            base: RP2040_MMIO_BASE,
            grants,
            raw,
        }
    }

    #[inline]
    pub const fn allows_addr(&self, addr: u32) -> bool {
        let in_window = (addr >= RP2040_MMIO_BASE && addr <= RP2040_APB_END)
            || (addr >= SIO_BASE && addr <= SIO_END);
        if !in_window {
            return false;
        }
        if (self.grants.0 & EmbeddedGrant::RAW_ALL.0) != 0 {
            return true;
        }
        // SIO & IO_BANK0 / PADS_BANK0 GPIO windows
        if (addr >= SIO_BASE && addr <= SIO_END)
            || (addr >= IO_BANK0_BASE && addr < PADS_BANK0_BASE + 0x1000)
        {
            return self.grants.allows(EmbeddedGrant::GPIO);
        }
        // UART0 window
        if addr >= UART0_BASE && addr < UART0_BASE + 0x1000 {
            return self.grants.allows(EmbeddedGrant::UART);
        }
        // 1 MHz TIMER window
        if addr >= TIMER_BASE && addr < TIMER_BASE + 0x1000 {
            return self.grants.allows(EmbeddedGrant::TIMER);
        }
        false
    }
}

/// Start the 12 MHz XOSC, route `clk_ref` / `clk_peri`, configure the 1 MHz watchdog tick,
/// and release the requested peripherals from hardware reset (`RESETS.RESET`).
pub fn rp2040_unreset_and_init_clocks(unreset_mask: u32) {
    let mut bus = Rp2040MmioBus::with_grants(EmbeddedGrant::RAW_ALL);
    // 1. Start 12 MHz XOSC (range 1..15MHz = 0xAA0, enable = 0xFAB << 12)
    if (bus.read(XOSC_STATUS) & (1 << 31)) == 0 {
        bus.write(XOSC_STARTUP, 47); // ~1ms startup delay
        bus.write(XOSC_CTRL, (0xFAB << 12) | 0xAA0);
        let mut spins = 0u32;
        while (bus.read(XOSC_STATUS) & (1 << 31)) == 0 && spins < 100_000 {
            spins += 1;
            core::hint::spin_loop();
        }
    }
    // 2. Switch clk_ref to XOSC (src = 0x2) and enable clk_peri (bit 11, auxsrc = XOSC 0x4 << 5)
    bus.write(CLOCKS_CLK_REF_CTRL, 0x2);
    bus.write(CLOCKS_CLK_SYS_CTRL, 0x0); // clk_sys = clk_ref (12 MHz XOSC)
    bus.write(CLOCKS_CLK_PERI_CTRL, (1 << 11) | (0x4 << 5));
    // 3. Enable 1 MHz tick generator (12 cycles per us) for TIMERAWL
    bus.write(WATCHDOG_TICK, (1 << 9) | 12);
    // 4. Deassert peripheral reset bits via atomic clear alias (0x4000_F000) and wait for RESET_DONE
    bus.write(RESETS_RESET_CLR, unreset_mask);
    let mut spins = 0u32;
    while (bus.read(RESETS_RESET_DONE) & unreset_mask) != unreset_mask && spins < 100_000 {
        spins += 1;
        core::hint::spin_loop();
    }
}

impl MmioBus for Rp2040MmioBus {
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
            match addr {
                RESETS_RESET_CLR => {
                    let cur = self.raw.read32(RESETS_RESET) & !val;
                    self.raw.write32(RESETS_RESET, cur);
                    self.raw.write32(RESETS_RESET_DONE, !cur);
                    return;
                }
                SIO_GPIO_OUT_SET => {
                    let out = self.raw.read32(SIO_GPIO_OUT) | val;
                    self.raw.write32(SIO_GPIO_OUT, out);
                    self.raw.write32(SIO_GPIO_IN, out);
                    return;
                }
                SIO_GPIO_OUT_CLR => {
                    let out = self.raw.read32(SIO_GPIO_OUT) & !val;
                    self.raw.write32(SIO_GPIO_OUT, out);
                    self.raw.write32(SIO_GPIO_IN, out);
                    return;
                }
                SIO_GPIO_OUT_XOR => {
                    let out = self.raw.read32(SIO_GPIO_OUT) ^ val;
                    self.raw.write32(SIO_GPIO_OUT, out);
                    self.raw.write32(SIO_GPIO_IN, out);
                    return;
                }
                SIO_GPIO_OE_SET => {
                    let oe = self.raw.read32(SIO_GPIO_OE) | val;
                    self.raw.write32(SIO_GPIO_OE, oe);
                    return;
                }
                SIO_GPIO_OE_CLR => {
                    let oe = self.raw.read32(SIO_GPIO_OE) & !val;
                    self.raw.write32(SIO_GPIO_OE, oe);
                    return;
                }
                _ => {}
            }
        }
        self.raw.write32(addr, val);
    }

    fn try_read(&mut self, addr: u32) -> crate::EmbeddedResult<u32> {
        if !self.allows_addr(addr) {
            return Err(crate::EmbeddedError::HalError(
                "RP2040 MMIO read denied or out of range",
            ));
        }
        if addr & 0x3 != 0 {
            return Err(crate::EmbeddedError::HalError(
                "Unaligned 32-bit RP2040 MMIO read",
            ));
        }
        Ok(self.raw.read32(addr))
    }

    fn try_write(&mut self, addr: u32, val: u32) -> crate::EmbeddedResult<()> {
        if !self.allows_addr(addr) {
            return Err(crate::EmbeddedError::HalError(
                "RP2040 MMIO write denied or out of range",
            ));
        }
        if addr & 0x3 != 0 {
            return Err(crate::EmbeddedError::HalError(
                "Unaligned 32-bit RP2040 MMIO write",
            ));
        }
        self.write(addr, val);
        Ok(())
    }
}

/// RP2040 GPIO driver using `RESETS` unreset + `IO_BANK0` function select + `SIO` atomic registers.
pub struct Rp2040GpioPin {
    pin: u8,
    is_output: bool,
    bus: Rp2040MmioBus,
}

impl Rp2040GpioPin {
    pub fn new(pin: u8, is_output: bool) -> Self {
        rp2040_unreset_and_init_clocks(RESET_IO_BANK0 | RESET_PADS_BANK0);
        let mut bus = Rp2040MmioBus::new();
        let pin = pin.min(29);
        // Clear pad output-disable (bit 7) and enable input (bit 6) in PADS_BANK0 (0x04 + pin * 4)
        let pad_addr = PADS_BANK0_BASE + 0x04 + (pin as u32) * 4;
        bus.write(pad_addr, 1 << 6);
        // Select SIO function (5) in IO_BANK0 GPIO_CTRL register (offset 0x04 + pin * 8)
        let ctrl_addr = IO_BANK0_BASE + 0x04 + (pin as u32) * 8;
        bus.write(ctrl_addr, IO_FUNCSEL_SIO);
        if is_output {
            bus.write(SIO_GPIO_OE_SET, 1u32 << pin);
        } else {
            bus.write(SIO_GPIO_OE_CLR, 1u32 << pin);
        }
        Self {
            pin,
            is_output,
            bus,
        }
    }

    pub fn bus_mut(&mut self) -> &mut Rp2040MmioBus {
        &mut self.bus
    }
}

impl InputPin for Rp2040GpioPin {
    fn is_high(&self) -> bool {
        ((self.bus.raw.read32(SIO_GPIO_IN) >> self.pin) & 1) != 0
    }
}

impl OutputPin for Rp2040GpioPin {
    fn set_high(&mut self) {
        if self.is_output {
            self.bus.write(SIO_GPIO_OUT_SET, 1u32 << self.pin);
        }
    }

    fn set_low(&mut self) {
        if self.is_output {
            self.bus.write(SIO_GPIO_OUT_CLR, 1u32 << self.pin);
        }
    }

    fn toggle(&mut self) {
        if self.is_output {
            self.bus.write(SIO_GPIO_OUT_XOR, 1u32 << self.pin);
        }
    }
}

/// RP2040 PL011 UART0 driver (`no_std`, `no_alloc`).
pub struct Rp2040Serial {
    baud: u32,
    bus: Rp2040MmioBus,
    #[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
    tx_log: heapless::Vec<u8, 256>,
}

impl Rp2040Serial {
    pub fn new(baud: u32) -> Self {
        // Release IO_BANK0, PADS_BANK0, and UART0 from reset and start 12 MHz XOSC clk_peri
        rp2040_unreset_and_init_clocks(RESET_IO_BANK0 | RESET_PADS_BANK0 | RESET_UART0);
        let mut bus = Rp2040MmioBus::new();
        // Mux GP0 (UART0 TX) and GP1 (UART0 RX) to FUNCSEL_UART (2)
        bus.write(PADS_BANK0_BASE + 0x04, 1 << 6);
        bus.write(PADS_BANK0_BASE + 0x08, 1 << 6);
        bus.write(IO_BANK0_BASE + 0x04, IO_FUNCSEL_UART);
        bus.write(IO_BANK0_BASE + 0x0C, IO_FUNCSEL_UART);

        // Baud rate divisor from 12 MHz XOSC clk_peri: div = (8 * clk_peri) / baud
        if let Some(baud_rate_div) = (8 * RP2040_XOSC_HZ).checked_div(baud) {
            let ibrd = baud_rate_div >> 7;
            let fbrd = (baud_rate_div & 0x7F).div_ceil(2);
            bus.write(UART0_BASE + UART_IBRD_OFFSET, ibrd);
            bus.write(UART0_BASE + UART_FBRD_OFFSET, fbrd);
        }
        bus.write(
            UART0_BASE + UART_LCR_H_OFFSET,
            UART_LCR_H_WLEN8 | UART_LCR_H_FEN,
        );
        bus.write(
            UART0_BASE + UART_CR_OFFSET,
            UART_CR_UARTEN | UART_CR_TXE | UART_CR_RXE,
        );

        Self {
            baud,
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

impl Serial for Rp2040Serial {
    fn write_byte(&mut self, byte: u8) -> Result<(), EmbeddedError> {
        let mut spins = 0u32;
        while (self.bus.read(UART0_BASE + UART_FR_OFFSET) & UART_FR_TXFF) != 0 {
            spins += 1;
            if spins > 100_000 {
                return Err(EmbeddedError::HalError("RP2040 UART0 TXFF timeout"));
            }
            core::hint::spin_loop();
        }
        self.bus.write(UART0_BASE + UART_DR_OFFSET, byte as u32);
        #[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
        {
            let _ = self.tx_log.push(byte);
        }
        Ok(())
    }

    fn read_byte(&mut self) -> Option<u8> {
        if self.available() {
            Some((self.bus.read(UART0_BASE + UART_DR_OFFSET) & 0xFF) as u8)
        } else {
            None
        }
    }

    fn available(&self) -> bool {
        (self.bus.raw.read32(UART0_BASE + UART_FR_OFFSET) & UART_FR_RXFE) == 0
    }
}

/// RP2040 microsecond delay backed by the 1 MHz `TIMERAWL` hardware register (`0x4005_4028`).
pub struct Rp2040Delay {
    bus: Rp2040MmioBus,
}

impl Default for Rp2040Delay {
    fn default() -> Self {
        Self::new()
    }
}

impl Rp2040Delay {
    pub fn new() -> Self {
        rp2040_unreset_and_init_clocks(RESET_TIMER);
        Self {
            bus: Rp2040MmioBus::new(),
        }
    }
}

impl DelayUs for Rp2040Delay {
    fn delay_us(&mut self, us: u32) {
        let start = self.bus.read(TIMER_TIMERAWL);
        #[cfg(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa"))]
        {
            while self.bus.read(TIMER_TIMERAWL).wrapping_sub(start) < us {
                core::hint::spin_loop();
            }
        }
        #[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
        {
            self.bus.write(TIMER_TIMERAWL, start.wrapping_add(us));
        }
    }
}
