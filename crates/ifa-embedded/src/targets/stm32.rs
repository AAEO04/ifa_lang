//! STM32 Peripheral MMIO Register Mappings & Drivers (STM32F4 / Cortex-M4, RM0090)
//!
//! Concrete `no_std` / `no_alloc` register-level drivers for GPIO (`MODER`, `IDR`, `ODR`, `BSRR`),
//! UART (`USART1`/`USART2` `SR`, `DR`, `BRR`, `CR1`), and hardware timers (`TIM2` 32-bit counter).

use crate::targets::RawMmio;
use crate::{DelayUs, EmbeddedError, InputPin, MmioBus, OutputPin, Serial};
use ifa_bytecode::embedded::EmbeddedGrant;

pub const STM32_MMIO_BASE: u32 = 0x4000_0000;
pub const STM32_MMIO_END: u32 = 0x5FFF_FFFF;
pub const STM32_DEFAULT_BAUD: u32 = 115_200;
/// Power-on reset HSI internal oscillator clock on STM32F4 (16 MHz, RM0090 §7.2).
pub const STM32_HSI_HZ: u32 = 16_000_000;
/// Default unconfigured reset clock (16 MHz HSI). Configure PLL explicitly before assuming 168 MHz.
pub const STM32_CLOCK_HZ: u32 = STM32_HSI_HZ;
pub const STM32_MAX_PLL_HZ: u32 = 168_000_000;

// --- RCC Register Map (RM0090 §7.3) ---
pub const RCC_BASE: u32 = 0x4002_3800;
pub const RCC_AHB1ENR: u32 = RCC_BASE + 0x30;
pub const RCC_APB1ENR: u32 = RCC_BASE + 0x40;
pub const RCC_APB2ENR: u32 = RCC_BASE + 0x44;
pub const RCC_AHB1ENR_GPIOAEN: u32 = 1 << 0;
pub const RCC_APB1ENR_TIM2EN: u32 = 1 << 0;
pub const RCC_APB1ENR_USART2EN: u32 = 1 << 17;
pub const RCC_APB2ENR_USART1EN: u32 = 1 << 4;

// --- GPIO Register Map (RM0090 §8.4, Ports A..H at 0x0400 stride) ---
pub const GPIOA_BASE: u32 = 0x4002_0000;
pub const GPIOB_BASE: u32 = 0x4002_0400;
pub const GPIOC_BASE: u32 = 0x4002_0800;
pub const GPIO_PORT_STRIDE: u32 = 0x0400;
pub const GPIO_MODER_OFFSET: u32 = 0x00;
pub const GPIO_PUPDR_OFFSET: u32 = 0x0C;
pub const GPIO_IDR_OFFSET: u32 = 0x10;
pub const GPIO_ODR_OFFSET: u32 = 0x14;
pub const GPIO_BSRR_OFFSET: u32 = 0x18;
pub const GPIO_AFRL_OFFSET: u32 = 0x20;
pub const GPIO_AFRH_OFFSET: u32 = 0x24;
pub const GPIO_AF7_USART: u32 = 7;

// --- USART Register Map (RM0090 §30.6) ---
pub const USART1_BASE: u32 = 0x4001_1000;
pub const USART2_BASE: u32 = 0x4000_4400;
pub const USART_SR_OFFSET: u32 = 0x00;
pub const USART_DR_OFFSET: u32 = 0x04;
pub const USART_BRR_OFFSET: u32 = 0x08;
pub const USART_CR1_OFFSET: u32 = 0x0C;
pub const USART_SR_RXNE: u32 = 1 << 5;
pub const USART_SR_TC: u32 = 1 << 6;
pub const USART_SR_TXE: u32 = 1 << 7;
pub const USART_CR1_RE: u32 = 1 << 2;
pub const USART_CR1_TE: u32 = 1 << 3;
pub const USART_CR1_UE: u32 = 1 << 13;

// --- TIM2 32-bit General-Purpose Timer (RM0090 §18.4) ---
pub const TIM2_BASE: u32 = 0x4000_0000;
pub const TIM_CR1_OFFSET: u32 = 0x00;
pub const TIM_EGR_OFFSET: u32 = 0x14;
pub const TIM_CNT_OFFSET: u32 = 0x24;
pub const TIM_PSC_OFFSET: u32 = 0x28;
pub const TIM_ARR_OFFSET: u32 = 0x2C;
pub const TIM_CR1_CEN: u32 = 1 << 0;
pub const TIM_EGR_UG: u32 = 1 << 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stm32Variant {
    F1,
    F4,
    H7,
}

pub struct Stm32Target {
    pub mmio_base: u32,
    pub clock_hz: u32,
    pub baud_rate: u32,
    pub variant: Stm32Variant,
}

impl Default for Stm32Target {
    fn default() -> Self {
        Self {
            mmio_base: STM32_MMIO_BASE,
            clock_hz: STM32_CLOCK_HZ,
            baud_rate: STM32_DEFAULT_BAUD,
            variant: Stm32Variant::F4,
        }
    }
}

/// Concrete MMIO bus for STM32 peripheral space (`0x4000_0000..=0x5FFF_FFFF`)
/// with `EmbeddedGrant` peripheral isolation (`W4`).
#[derive(Debug, Clone, Copy)]
pub struct Stm32MmioBus {
    pub base: u32,
    pub grants: EmbeddedGrant,
    raw: RawMmio,
}

impl Default for Stm32MmioBus {
    fn default() -> Self {
        Self::new()
    }
}

impl Stm32MmioBus {
    pub fn new() -> Self {
        Self::with_grants(EmbeddedGrant::SAFE_PERIPHERALS)
    }

    /// Create an STM32 MMIO bus constrained to the specified peripheral grant mask.
    pub fn with_grants(grants: EmbeddedGrant) -> Self {
        #[allow(unused_mut)]
        let mut raw = RawMmio::new();
        // On host simulation, initialize USART1/USART2 status registers with TXE | TC ready
        #[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
        {
            raw.write32(USART1_BASE + USART_SR_OFFSET, USART_SR_TXE | USART_SR_TC);
            raw.write32(USART2_BASE + USART_SR_OFFSET, USART_SR_TXE | USART_SR_TC);
        }
        Self {
            base: STM32_MMIO_BASE,
            grants,
            raw,
        }
    }

    /// Check whether `addr` is permitted by `self.grants` (blocks `FLASH_CR`, `DMA1`/`DMA2`,
    /// and `RCC` writes from `.ifa` scripts unless `EmbeddedGrant::RAW_ALL` is granted).
    #[inline]
    pub const fn allows_addr(&self, addr: u32) -> bool {
        if addr < STM32_MMIO_BASE || addr > STM32_MMIO_END {
            return false;
        }
        if (self.grants.0 & EmbeddedGrant::RAW_ALL.0) != 0 {
            return true;
        }
        // GPIOA..GPIOH: 0x4002_0000 .. 0x4002_1FFF
        if addr >= GPIOA_BASE && addr < GPIOA_BASE + 8 * GPIO_PORT_STRIDE {
            return self.grants.allows(EmbeddedGrant::GPIO);
        }
        // USART1 (0x4001_1000..0x4001_13FF) and USART2 (0x4000_4400..0x4000_47FF)
        if (addr >= USART1_BASE && addr < USART1_BASE + 0x400)
            || (addr >= USART2_BASE && addr < USART2_BASE + 0x400)
        {
            return self.grants.allows(EmbeddedGrant::UART);
        }
        // TIM2 (0x4000_0000..0x4000_03FF)
        if addr >= TIM2_BASE && addr < TIM2_BASE + 0x400 {
            return self.grants.allows(EmbeddedGrant::TIMER);
        }
        false
    }
}

impl MmioBus for Stm32MmioBus {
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
            // Model STM32 GPIOx_BSRR atomic bit-set / bit-reset behavior on ODR/IDR in simulation
            if (GPIOA_BASE..GPIOA_BASE + 8 * GPIO_PORT_STRIDE).contains(&addr)
                && (addr - GPIOA_BASE) % GPIO_PORT_STRIDE == GPIO_BSRR_OFFSET
            {
                let port_base = addr - GPIO_BSRR_OFFSET;
                let set_mask = val & 0xFFFF;
                let reset_mask = (val >> 16) & 0xFFFF;
                let odr = (self.raw.read32(port_base + GPIO_ODR_OFFSET) | set_mask) & !reset_mask;
                self.raw.write32(port_base + GPIO_ODR_OFFSET, odr);
                self.raw.write32(port_base + GPIO_IDR_OFFSET, odr);
                return;
            }
        }
        self.raw.write32(addr, val);
    }

    fn try_read(&mut self, addr: u32) -> crate::EmbeddedResult<u32> {
        if !self.allows_addr(addr) {
            return Err(crate::EmbeddedError::HalError(
                "STM32 MMIO read denied or out of range",
            ));
        }
        if addr & 0x3 != 0 {
            return Err(crate::EmbeddedError::HalError(
                "Unaligned 32-bit STM32 MMIO read",
            ));
        }
        Ok(self.raw.read32(addr))
    }

    fn try_write(&mut self, addr: u32, val: u32) -> crate::EmbeddedResult<()> {
        if !self.allows_addr(addr) {
            return Err(crate::EmbeddedError::HalError(
                "STM32 MMIO write denied or out of range",
            ));
        }
        if addr & 0x3 != 0 {
            return Err(crate::EmbeddedError::HalError(
                "Unaligned 32-bit STM32 MMIO write",
            ));
        }
        self.write(addr, val);
        Ok(())
    }
}

/// STM32 GPIO Pin driver mapped to `GPIOx_MODER`, `GPIOx_IDR`, `GPIOx_ODR`, and `GPIOx_BSRR`.
pub struct Stm32GpioPin {
    port: u8,
    pin: u8,
    is_output: bool,
    bus: Stm32MmioBus,
}

impl Stm32GpioPin {
    pub fn new(pin: u8, is_output: bool) -> Self {
        Self::with_port(0, pin & 0x0F, is_output)
    }

    pub fn with_port(port: u8, pin: u8, is_output: bool) -> Self {
        let mut bus = Stm32MmioBus::with_grants(EmbeddedGrant::RAW_ALL);
        let pin = pin & 0x0F;
        let port = port & 0x07;
        // Enable GPIOx clock in RCC_AHB1ENR
        let ahb1 = bus.read(RCC_AHB1ENR);
        bus.write(RCC_AHB1ENR, ahb1 | (1 << port));

        // Configure MODER (2 bits per pin: 01 = general purpose output, 00 = input)
        let port_base = GPIOA_BASE + (port as u32) * GPIO_PORT_STRIDE;
        let shift = (pin as u32) * 2;
        let mut moder = bus.read(port_base + GPIO_MODER_OFFSET) & !(0b11 << shift);
        if is_output {
            moder |= 0b01 << shift;
        }
        bus.write(port_base + GPIO_MODER_OFFSET, moder);
        bus.grants = EmbeddedGrant::SAFE_PERIPHERALS;

        Self {
            port,
            pin,
            is_output,
            bus,
        }
    }

    #[inline]
    pub const fn port_base(&self) -> u32 {
        GPIOA_BASE + (self.port as u32) * GPIO_PORT_STRIDE
    }

    pub fn bus_mut(&mut self) -> &mut Stm32MmioBus {
        &mut self.bus
    }
}

impl InputPin for Stm32GpioPin {
    fn is_high(&self) -> bool {
        let idr = self.bus.raw.read32(self.port_base() + GPIO_IDR_OFFSET);
        ((idr >> self.pin) & 1) != 0
    }
}

impl OutputPin for Stm32GpioPin {
    fn set_high(&mut self) {
        if self.is_output {
            self.bus
                .write(self.port_base() + GPIO_BSRR_OFFSET, 1u32 << self.pin);
        }
    }

    fn set_low(&mut self) {
        if self.is_output {
            self.bus
                .write(self.port_base() + GPIO_BSRR_OFFSET, 1u32 << (self.pin + 16));
        }
    }

    fn toggle(&mut self) {
        if self.is_output {
            let odr = self.bus.read(self.port_base() + GPIO_ODR_OFFSET);
            if ((odr >> self.pin) & 1) != 0 {
                self.set_low();
            } else {
                self.set_high();
            }
        }
    }
}

/// STM32 USART driver (`USART2` / `USART1`) with zero heap allocation.
pub struct Stm32Serial {
    usart_base: u32,
    baud: u32,
    bus: Stm32MmioBus,
    #[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
    tx_log: heapless::Vec<u8, 256>,
}

impl Stm32Serial {
    /// Initialize `USART2` (`PA2` TX / `PA3` RX, ST-LINK VCP on STM32 Nucleo) using the
    /// actual 16 MHz HSI reset clock (`APBx` prescaler = 1 at reset -> `PCLK1 = 16 MHz`).
    pub fn new(baud: u32) -> Self {
        Self::with_usart(USART2_BASE, STM32_HSI_HZ, baud)
    }

    pub fn with_usart(usart_base: u32, pclk_hz: u32, baud: u32) -> Self {
        let mut bus = Stm32MmioBus::with_grants(EmbeddedGrant::RAW_ALL);

        // 1. Enable GPIOA clock so TX/RX pads can be muxed to AF7
        let ahb1 = bus.read(RCC_AHB1ENR);
        bus.write(RCC_AHB1ENR, ahb1 | RCC_AHB1ENR_GPIOAEN);

        // 2. Enable peripheral clock and mux GPIOA alternate function AF7
        if usart_base == USART1_BASE {
            let apb2 = bus.read(RCC_APB2ENR);
            bus.write(RCC_APB2ENR, apb2 | RCC_APB2ENR_USART1EN);
            // PA9 (TX) & PA10 (RX): MODER bits [19:18]=10, [21:20]=10; AFRH nibbles 1 & 2 = AF7
            let moder = (bus.read(GPIOA_BASE + GPIO_MODER_OFFSET) & !((0b11 << 18) | (0b11 << 20)))
                | (0b10 << 18)
                | (0b10 << 20);
            bus.write(GPIOA_BASE + GPIO_MODER_OFFSET, moder);
            let afrh = (bus.read(GPIOA_BASE + GPIO_AFRH_OFFSET) & !((0xF << 4) | (0xF << 8)))
                | (GPIO_AF7_USART << 4)
                | (GPIO_AF7_USART << 8);
            bus.write(GPIOA_BASE + GPIO_AFRH_OFFSET, afrh);
        } else {
            let apb1 = bus.read(RCC_APB1ENR);
            bus.write(RCC_APB1ENR, apb1 | RCC_APB1ENR_USART2EN);
            // PA2 (TX) & PA3 (RX): MODER bits [5:4]=10, [7:6]=10; AFRL nibbles 2 & 3 = AF7
            let moder = (bus.read(GPIOA_BASE + GPIO_MODER_OFFSET) & !((0b11 << 4) | (0b11 << 6)))
                | (0b10 << 4)
                | (0b10 << 6);
            bus.write(GPIOA_BASE + GPIO_MODER_OFFSET, moder);
            let afrl = (bus.read(GPIOA_BASE + GPIO_AFRL_OFFSET) & !((0xF << 8) | (0xF << 12)))
                | (GPIO_AF7_USART << 8)
                | (GPIO_AF7_USART << 12);
            bus.write(GPIOA_BASE + GPIO_AFRL_OFFSET, afrl);
        }

        // 3. Configure baud divisor (rounded to nearest integer) and enable UE | TE | RE
        let brr = (pclk_hz + (baud / 2)).checked_div(baud).unwrap_or(0);
        bus.write(usart_base + USART_BRR_OFFSET, brr);
        bus.write(
            usart_base + USART_CR1_OFFSET,
            USART_CR1_UE | USART_CR1_TE | USART_CR1_RE,
        );
        bus.grants = EmbeddedGrant::SAFE_PERIPHERALS;

        Self {
            usart_base,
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

impl Serial for Stm32Serial {
    fn write_byte(&mut self, byte: u8) -> Result<(), EmbeddedError> {
        let mut spins = 0u32;
        while (self.bus.read(self.usart_base + USART_SR_OFFSET) & USART_SR_TXE) == 0 {
            spins += 1;
            if spins > 100_000 {
                return Err(EmbeddedError::HalError("STM32 USART TXE timeout"));
            }
            core::hint::spin_loop();
        }
        self.bus
            .write(self.usart_base + USART_DR_OFFSET, byte as u32);
        #[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
        {
            let _ = self.tx_log.push(byte);
        }
        Ok(())
    }

    fn read_byte(&mut self) -> Option<u8> {
        if self.available() {
            Some((self.bus.read(self.usart_base + USART_DR_OFFSET) & 0xFF) as u8)
        } else {
            None
        }
    }

    fn available(&self) -> bool {
        (self.bus.raw.read32(self.usart_base + USART_SR_OFFSET) & USART_SR_RXNE) != 0
    }
}

/// STM32 microsecond delay backed by 32-bit `TIM2` hardware counter at 1 MHz.
pub struct Stm32Delay {
    bus: Stm32MmioBus,
}

impl Default for Stm32Delay {
    fn default() -> Self {
        Self::new(STM32_HSI_HZ)
    }
}

impl Stm32Delay {
    pub fn new(tim_clk_hz: u32) -> Self {
        let mut bus = Stm32MmioBus::with_grants(EmbeddedGrant::RAW_ALL);
        let apb1 = bus.read(RCC_APB1ENR);
        bus.write(RCC_APB1ENR, apb1 | RCC_APB1ENR_TIM2EN);
        let psc = (tim_clk_hz / 1_000_000).saturating_sub(1);
        bus.write(TIM2_BASE + TIM_PSC_OFFSET, psc);
        bus.write(TIM2_BASE + TIM_ARR_OFFSET, 0xFFFF_FFFF);
        bus.write(TIM2_BASE + TIM_EGR_OFFSET, TIM_EGR_UG);
        bus.write(TIM2_BASE + TIM_CR1_OFFSET, TIM_CR1_CEN);
        bus.grants = EmbeddedGrant::SAFE_PERIPHERALS;
        Self { bus }
    }
}

impl DelayUs for Stm32Delay {
    fn delay_us(&mut self, us: u32) {
        let start = self.bus.read(TIM2_BASE + TIM_CNT_OFFSET);
        #[cfg(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa"))]
        {
            while self
                .bus
                .read(TIM2_BASE + TIM_CNT_OFFSET)
                .wrapping_sub(start)
                < us
            {
                core::hint::spin_loop();
            }
        }
        #[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
        {
            self.bus
                .write(TIM2_BASE + TIM_CNT_OFFSET, start.wrapping_add(us));
        }
    }
}
