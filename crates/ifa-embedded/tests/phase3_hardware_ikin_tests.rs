//! Phase 3 Embedded Tests: `IFAE` Flash String Pool (`Ikin`), `Serial` Diagnostics,
//! `StoreLocal` Overflow Guard, Unified Host MMIO Bus, and `EmbeddedGrant` Peripheral Isolation.

#![cfg(all(feature = "esp32", feature = "stm32", feature = "rp2040"))]

use ifa_bytecode::OpCode;
use ifa_bytecode::embedded::{EMBEDDED_MAGIC, EMBEDDED_VERSION, EmbeddedGrant};
use ifa_embedded::embedded_ikin::{EmbeddedIkin, EmbeddedImage};
use ifa_embedded::targets::RawMmio;
use ifa_embedded::{EmbeddedConfig, EmbeddedError, EmbeddedVm, Serial, VmExit};

struct BufferSerial {
    out: Vec<u8>,
}

impl BufferSerial {
    fn new() -> Self {
        Self { out: Vec::new() }
    }
}

impl Serial for BufferSerial {
    fn write_byte(&mut self, byte: u8) -> Result<(), ifa_embedded::EmbeddedError> {
        self.out.push(byte);
        Ok(())
    }

    fn read_byte(&mut self) -> Option<u8> {
        None
    }

    fn available(&self) -> bool {
        false
    }
}

#[test]
fn test_store_local_out_of_bounds_errors_instead_of_hanging() {
    // Regression lock: `locals` has fixed capacity 32 (`0..=31`).
    // `StoreLocal(32)` previously caused an infinite loop in `EmbeddedVm`.
    let code: &[u8] = &[
        OpCode::PushInt as u8,
        7,
        0,
        0,
        0,
        OpCode::StoreLocal as u8,
        32,
        OpCode::Halt as u8,
    ];
    let mut vm = EmbeddedVm::<256, 64>::new(EmbeddedConfig::minimal());
    let res = vm.start(code);
    assert_eq!(res, Err(EmbeddedError::StackOverflow));
}

#[test]
fn test_ifae_image_ikin_pool_and_serial_print() {
    let mut ikin_blob = Vec::new();
    ikin_blob.extend_from_slice(&2u16.to_le_bytes()); // count = 2
    ikin_blob.extend_from_slice(&0u16.to_le_bytes()); // offset 0 -> 0
    ikin_blob.extend_from_slice(&10u16.to_le_bytes()); // offset 1 -> 1 + 9 = 10
    ikin_blob.push(9);
    ikin_blob.extend_from_slice(b"Hello MCU");
    ikin_blob.push(2);
    ikin_blob.extend_from_slice(b"OK");

    let code: &[u8] = &[
        OpCode::PushStr as u8,
        0,
        0,
        OpCode::PrintRaw as u8,
        OpCode::PushInt as u8,
        42,
        0,
        0,
        0,
        OpCode::Print as u8,
        OpCode::PushStr as u8,
        1,
        0,
        OpCode::Print as u8,
        OpCode::Halt as u8,
    ];

    let mut image = Vec::new();
    image.extend_from_slice(&EMBEDDED_MAGIC);
    image.push(EMBEDDED_VERSION); // version
    image.push(0); // flags
    image.extend_from_slice(&(ikin_blob.len() as u16).to_le_bytes());
    image.extend_from_slice(&(code.len() as u32).to_le_bytes());
    image.extend_from_slice(&ikin_blob);
    image.extend_from_slice(code);

    let parsed = EmbeddedImage::parse(&image).expect("IFAE header should parse");
    assert!(parsed.has_header);
    assert_eq!(parsed.ikin.len(), 2);
    assert_eq!(parsed.ikin.consult(0).unwrap(), "Hello MCU");
    assert_eq!(parsed.ikin.consult(1).unwrap(), "OK");

    let mut serial = BufferSerial::new();
    let mut vm = EmbeddedVm::<256, 64>::new(EmbeddedConfig::minimal());
    vm.attach_serial(&mut serial);

    let exit = vm
        .start(&image)
        .expect("VM execution with IFAE image should succeed");
    assert!(matches!(exit, VmExit::Halted(_)));
    assert_eq!(String::from_utf8(serial.out).unwrap(), "Hello MCU42\nOK\n");
}

#[test]
fn test_self_contained_ikin_bounds_validation() {
    let empty = EmbeddedIkin::from_blob(&[]).unwrap();
    assert!(empty.is_empty());
    assert!(empty.consult(0).is_err());

    assert!(EmbeddedIkin::from_blob(&[0x05]).is_err());
    assert!(EmbeddedIkin::from_blob(&[0x02, 0x00, 0x00]).is_err());
}

#[cfg(feature = "stm32")]
#[test]
fn test_stm32_hsi_clock_af7_mux_shared_bus_and_peripheral_isolation() {
    use ifa_embedded::targets::stm32::*;
    use ifa_embedded::{DelayUs, InputPin, MmioBus, OutputPin, Serial};

    RawMmio::reset_sim_bus();

    let mut pin = Stm32GpioPin::with_port(0, 5, true); // PA5 (LED)
    assert!(!pin.is_high());

    // Write GPIOA_BSRR via a separate `Stm32MmioBus` attached to `EmbeddedVm` —
    // verifies there is no simulation split-brain between VM MMIO and `Stm32GpioPin`.
    let bsrr = GPIOA_BASE + GPIO_BSRR_OFFSET;
    let code: &[u8] = &[
        OpCode::PushInt as u8,
        32,
        0,
        0,
        0, // 1 << 5
        OpCode::Ref as u8,
        (bsrr & 0xFF) as u8,
        ((bsrr >> 8) & 0xFF) as u8,
        ((bsrr >> 16) & 0xFF) as u8,
        ((bsrr >> 24) & 0xFF) as u8,
        OpCode::Store32 as u8,
        OpCode::Halt as u8,
    ];
    let mut vm_bus = Stm32MmioBus::new();
    let mut vm = EmbeddedVm::<256, 64>::new(EmbeddedConfig {
        mmio_base: STM32_MMIO_BASE,
    });
    vm.attach_mmio(&mut vm_bus);
    vm.start(code).unwrap();

    assert!(
        pin.is_high(),
        "Stm32GpioPin must observe VM MMIO write on unified bus"
    );
    pin.toggle();
    assert!(!pin.is_high());

    // Verify 16 MHz HSI baud divisor (16_000_000 / 115_200 rounded = 139) + PA2/PA3 AF7 muxing
    let mut uart = Stm32Serial::new(115_200);
    let mut raw_inspector = Stm32MmioBus::with_grants(EmbeddedGrant::RAW_ALL);
    assert_eq!(raw_inspector.read(USART2_BASE + USART_BRR_OFFSET), 139);
    assert_eq!(
        (raw_inspector.read(GPIOA_BASE + GPIO_AFRL_OFFSET) >> 8) & 0xFF,
        0x77,
        "PA2 and PA3 must be muxed to AF7 (USART2)"
    );
    uart.write_bytes(b"IFA").unwrap();
    assert_eq!(uart.tx_bytes(), b"IFA");

    // Verify `SAFE_PERIPHERALS` blocks writes to STM32 `FLASH_CR` (0x4002_3C10) and `DMA1` (0x4002_6000)
    vm_bus.write(0x4002_3C10, 0xDEAD_BEEF);
    vm_bus.write(0x4002_6000, 0xCAFE_BABE);
    assert_eq!(
        raw_inspector.read(0x4002_3C10),
        0,
        "FLASH_CR write must be blocked"
    );
    assert_eq!(
        raw_inspector.read(0x4002_6000),
        0,
        "DMA1 write must be blocked"
    );

    let mut delay = Stm32Delay::default();
    delay.delay_us(250);
}

#[cfg(feature = "rp2040")]
#[test]
fn test_rp2040_unreset_xosc_sio_gpio_pl011_uart_and_isolation() {
    use ifa_embedded::targets::rp2040::*;
    use ifa_embedded::{DelayUs, InputPin, MmioBus, OutputPin, Serial};

    let mut pin = Rp2040GpioPin::new(25, true);
    assert!(!pin.is_high());
    pin.set_high();
    assert!(pin.is_high());
    pin.toggle();
    assert!(!pin.is_high());

    let mut uart = Rp2040Serial::new(115_200);
    uart.write_bytes(b"PICO").unwrap();
    assert_eq!(uart.tx_bytes(), b"PICO");

    // Verify `SAFE_PERIPHERALS` blocks writes to RP2040 RESETS / XOSC control registers from untrusted code
    let mut safe_bus = Rp2040MmioBus::new();
    safe_bus.write(RESETS_RESET, 0xFFFF_FFFF);
    let mut raw_inspector = Rp2040MmioBus::with_grants(EmbeddedGrant::RAW_ALL);
    assert_eq!(
        raw_inspector.read(RESETS_RESET),
        0,
        "RESETS_RESET write must be blocked"
    );

    let mut delay = Rp2040Delay::new();
    delay.delay_us(500);
}

#[cfg(feature = "esp32")]
#[test]
fn test_esp32_and_esp32c3_wdt_disarm_gpio_uart_and_isolation() {
    use ifa_embedded::targets::esp32::*;
    use ifa_embedded::{DelayUs, InputPin, MmioBus, OutputPin, Serial};

    for variant in [Esp32Variant::Esp32, Esp32Variant::Esp32C3] {
        esp32_disable_boot_watchdogs(variant);
        let mut pin = Esp32GpioPin::with_variant(variant, 2, true);
        pin.set_low();
        assert!(!pin.is_high());
        pin.set_high();
        assert!(pin.is_high());
        pin.toggle();
        assert!(!pin.is_high());

        let mut uart = Esp32Serial::with_variant(variant, 115_200);
        uart.write_bytes(b"ESP").unwrap();
        assert_eq!(uart.tx_bytes(), b"ESP");
    }

    // Verify `SAFE_PERIPHERALS` blocks SPI0 Flash controller (0x6000_2000) and GDMA (0x6003_F000)
    let mut safe_bus = Esp32MmioBus::new();
    safe_bus.write(0x6000_2000, 0x1234_5678);
    safe_bus.write(0x6003_F000, 0x8765_4321);
    let mut raw_inspector = Esp32MmioBus::with_grants(EmbeddedGrant::RAW_ALL);
    assert_eq!(
        raw_inspector.read(0x6000_2000),
        0,
        "SPI0 Flash write must be blocked"
    );
    assert_eq!(
        raw_inspector.read(0x6003_F000),
        0,
        "GDMA write must be blocked"
    );

    let mut delay = Esp32Delay::new();
    delay.delay_us(100);
}
