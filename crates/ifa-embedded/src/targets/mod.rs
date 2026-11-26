//! Target-specific hardware configurations, peripheral MMIO register maps, and HAL drivers.
//!
//! On bare-metal MCU architectures (`arm`, `riscv32`, `xtensa`), `RawMmio` executes direct
//! `core::ptr::read_volatile` / `core::ptr::write_volatile` register operations.
//! On host architectures (during `cargo test` and simulation), `RawMmio` is backed by a
//! shared lock-free register bus (`SIM_MMIO_SLOTS`) so `EmbeddedVm`'s `MmioBus` and peripheral
//! drivers (`*GpioPin`, `*Serial`, `*Delay`) observe the exact same hardware register state
//! without split-brain copies or heap allocation.

#[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
use core::sync::atomic::{AtomicU32, Ordering};

#[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
const SIM_MMIO_CAPACITY: usize = 256;

#[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
struct SimSlot {
    addr: AtomicU32,
    val: AtomicU32,
}

#[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
#[allow(clippy::declare_interior_mutable_const)]
const EMPTY_SLOT: SimSlot = SimSlot {
    addr: AtomicU32::new(0),
    val: AtomicU32::new(0),
};

#[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
static SIM_MMIO_BUS: [SimSlot; SIM_MMIO_CAPACITY] = [EMPTY_SLOT; SIM_MMIO_CAPACITY];

/// Architecture-adaptive MMIO register accessor (`no_std`, `no_alloc`).
#[derive(Debug, Clone, Copy, Default)]
pub struct RawMmio;

impl RawMmio {
    pub const fn new() -> Self {
        Self
    }

    /// Clear all simulated hardware registers (no-op on real MCU silicon).
    pub fn reset_sim_bus() {
        #[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
        {
            for slot in &SIM_MMIO_BUS {
                slot.addr.store(0, Ordering::SeqCst);
                slot.val.store(0, Ordering::SeqCst);
            }
        }
    }

    #[inline]
    pub fn read32(&self, addr: u32) -> u32 {
        #[cfg(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa"))]
        {
            // SAFETY: Caller target bus validates `addr` falls within the MCU's MMIO window
            // and is 4-byte aligned.
            unsafe { core::ptr::read_volatile((addr & !0x3) as *const u32) }
        }
        #[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
        {
            let aligned = addr & !0x3;
            if aligned == 0 {
                return 0;
            }
            for slot in &SIM_MMIO_BUS {
                if slot.addr.load(Ordering::Acquire) == aligned {
                    return slot.val.load(Ordering::Acquire);
                }
            }
            0
        }
    }

    #[inline]
    pub fn write32(&mut self, addr: u32, val: u32) {
        #[cfg(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa"))]
        {
            // SAFETY: Caller target bus validates `addr` falls within the MCU's MMIO window
            // and is 4-byte aligned.
            unsafe { core::ptr::write_volatile((addr & !0x3) as *mut u32, val) }
        }
        #[cfg(not(any(target_arch = "arm", target_arch = "riscv32", target_arch = "xtensa")))]
        {
            let aligned = addr & !0x3;
            if aligned == 0 {
                return;
            }
            // First pass: update existing slot
            for slot in &SIM_MMIO_BUS {
                if slot.addr.load(Ordering::Acquire) == aligned {
                    slot.val.store(val, Ordering::Release);
                    return;
                }
            }
            // Second pass: claim empty slot via CAS
            for slot in &SIM_MMIO_BUS {
                match slot.addr.compare_exchange(
                    0,
                    aligned,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                ) {
                    Ok(_) => {
                        slot.val.store(val, Ordering::Release);
                        return;
                    }
                    Err(existing) if existing == aligned => {
                        slot.val.store(val, Ordering::Release);
                        return;
                    }
                    Err(_) => continue,
                }
            }
        }
    }

    #[inline]
    pub fn modify32<F: FnOnce(u32) -> u32>(&mut self, addr: u32, f: F) {
        let cur = self.read32(addr);
        self.write32(addr, f(cur));
    }
}

#[cfg(feature = "esp32")]
pub mod esp32;

#[cfg(feature = "stm32")]
pub mod stm32;

#[cfg(feature = "rp2040")]
pub mod rp2040;
