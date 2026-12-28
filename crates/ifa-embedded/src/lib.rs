//! # Ifá-Embedded
//!
//! Minimal no_std runtime for embedded Ifá-Lang applications.
//!
//! ## Features
//!
//! - **HAL Traits**: Generic GPIO, Serial, Timer traits for hardware abstraction
//! - **EmbeddedVm**: Minimal bytecode interpreter with fixed-size stack
//! - **Target Support**: ESP32, STM32, RP2040 (via feature flags)
//!
//! ## Usage
//!
//! ```ignore
//! use ifa_embedded::{EmbeddedVm, EmbeddedConfig};
//!
//! let mut vm = EmbeddedVm::new(EmbeddedConfig::default());
//! let result = vm.run(&bytecode);
//! ```

#![cfg_attr(not(test), no_std)]

#[cfg(feature = "alloc")]
extern crate alloc;

#[cfg(feature = "alloc")]
use alloc::string::String;
use core::fmt::{self, Write as _};
use heapless::Vec as HVec;
use ifa_bytecode::OpCode;

pub use embedded_ikin::EmbeddedImage;

/// Fixed-depth call frame for subroutines on embedded targets
#[derive(Debug, Clone, Copy)]
pub struct CallFrame {
    /// Return instruction pointer
    pub return_ip: usize,
    /// Stack index where this frame's locals/parameters start
    pub locals_base: usize,
}

// Embedded optimizations with Ikin & Iroke
// Embedded optimizations with Ikin & Iroke
pub mod embedded_ikin;
pub mod embedded_iroke;

#[cfg(any(feature = "esp32", feature = "stm32", feature = "rp2040"))]
pub mod targets;

// --- IoT Extensions (Tier 1) ---
#[cfg(feature = "iot")]
pub mod iot;

#[cfg(feature = "storage")]
pub mod storage;

pub use ifa_types::slab;

// =============================================================================
// ERRORS
// =============================================================================

/// Embedded runtime errors
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddedError {
    /// Stack overflow
    StackOverflow,
    /// Stack underflow
    StackUnderflow,
    /// Unknown opcode encountered
    UnknownOpcode(u8),
    /// Division by zero
    DivisionByZero,
    /// Memory access out of bounds
    MemoryOutOfBounds,
    /// Invalid bytecode format
    InvalidBytecode,
    /// HAL error
    HalError(&'static str),
    /// Call stack overflow
    CallStackOverflow,
}

impl fmt::Display for EmbeddedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StackOverflow => write!(f, "Stack overflow"),
            Self::StackUnderflow => write!(f, "Stack underflow"),
            Self::UnknownOpcode(op) => write!(f, "Unknown opcode: 0x{:02X}", op),
            Self::DivisionByZero => write!(f, "Division by zero"),
            Self::MemoryOutOfBounds => write!(f, "Memory access out of bounds"),
            Self::InvalidBytecode => write!(f, "Invalid bytecode format"),
            Self::HalError(msg) => write!(f, "HAL error: {}", msg),
            Self::CallStackOverflow => write!(f, "Call stack overflow"),
        }
    }
}

pub type EmbeddedResult<T> = Result<T, EmbeddedError>;

/// VM Exit Status
#[derive(Debug, Clone, PartialEq)] // Added PartialEq for tests
#[cfg_attr(not(feature = "alloc"), derive(Copy))]
pub enum VmExit {
    /// Program halted normally
    Halted(EmbeddedValue),
    /// Execution yielded (can be resumed)
    /// Parameter is duration hint in microseconds
    Yield(u32),
}

// =============================================================================
// HAL TRAITS
// =============================================================================

/// Input pin trait (read-only GPIO)
pub trait InputPin {
    /// Read the pin state (true = high, false = low)
    fn is_high(&self) -> bool;

    /// Read the pin state (true = low, false = high)
    fn is_low(&self) -> bool {
        !self.is_high()
    }
}

/// Output pin trait (writable GPIO)
pub trait OutputPin {
    /// Set pin high
    fn set_high(&mut self);

    /// Set pin low
    fn set_low(&mut self);

    /// Toggle pin state
    fn toggle(&mut self);
}

/// Serial/UART trait
pub trait Serial {
    /// Write a single byte (blocking)
    fn write_byte(&mut self, byte: u8) -> EmbeddedResult<()>;

    /// Read a single byte if available (non-blocking)
    fn read_byte(&mut self) -> Option<u8>;

    /// Check if data is available to read
    fn available(&self) -> bool;

    /// Write a slice of bytes
    fn write_bytes(&mut self, data: &[u8]) -> EmbeddedResult<()> {
        for byte in data {
            self.write_byte(*byte)?;
        }
        Ok(())
    }
}

/// Delay/Timer trait
pub trait DelayUs {
    /// Delay for the given number of microseconds
    fn delay_us(&mut self, us: u32);

    /// Delay for the given number of milliseconds
    fn delay_ms(&mut self, ms: u32) {
        self.delay_us(ms * 1000);
    }
}

/// MMIO Bus trait for hardware register access
/// MMIO Bus trait for hardware register access
pub trait MmioBus {
    /// Read 32-bit value from address
    fn read(&mut self, addr: u32) -> u32;
    /// Read 16-bit value
    fn read_u16(&mut self, addr: u32) -> u16 {
        self.read(addr) as u16
    }
    /// Read 8-bit value
    fn read_u8(&mut self, addr: u32) -> u8 {
        self.read(addr) as u8
    }

    /// Write 32-bit value to address
    fn write(&mut self, addr: u32, val: u32);
    /// Write 16-bit value
    fn write_u16(&mut self, addr: u32, val: u16) {
        self.write(addr, val as u32);
    }
    /// Write 8-bit value
    fn write_u8(&mut self, addr: u32, val: u8) {
        self.write(addr, val as u32);
    }

    /// Checked 32-bit read; traps on out-of-range, unaligned, or denied MMIO access.
    fn try_read(&mut self, addr: u32) -> EmbeddedResult<u32> {
        Ok(self.read(addr))
    }
    /// Checked 16-bit read; traps on out-of-range, unaligned, or denied MMIO access.
    fn try_read_u16(&mut self, addr: u32) -> EmbeddedResult<u16> {
        if addr & 1 != 0 {
            return Err(EmbeddedError::HalError("Unaligned 16-bit MMIO read"));
        }
        Ok(self.read_u16(addr))
    }
    /// Checked 8-bit read; traps on out-of-range or denied MMIO access.
    fn try_read_u8(&mut self, addr: u32) -> EmbeddedResult<u8> {
        Ok(self.read_u8(addr))
    }
    /// Checked 32-bit write; traps on out-of-range, unaligned, or denied MMIO access.
    fn try_write(&mut self, addr: u32, val: u32) -> EmbeddedResult<()> {
        self.write(addr, val);
        Ok(())
    }
    /// Checked 16-bit write; traps on out-of-range, unaligned, or denied MMIO access.
    fn try_write_u16(&mut self, addr: u32, val: u16) -> EmbeddedResult<()> {
        if addr & 1 != 0 {
            return Err(EmbeddedError::HalError("Unaligned 16-bit MMIO write"));
        }
        self.write_u16(addr, val);
        Ok(())
    }
    /// Checked 8-bit write; traps on out-of-range or denied MMIO access.
    fn try_write_u8(&mut self, addr: u32, val: u8) -> EmbeddedResult<()> {
        self.write_u8(addr, val);
        Ok(())
    }
}

// =============================================================================
// CONFIGURATION
// =============================================================================

/// Embedded VM configuration
#[derive(Debug, Clone, Copy)]
pub struct EmbeddedConfig {
    /// Base address for MMIO (addresses >= this are routed to bus)
    pub mmio_base: u32,
}

impl Default for EmbeddedConfig {
    fn default() -> Self {
        EmbeddedConfig {
            mmio_base: 0x4000_0000,
        }
    }
}

impl EmbeddedConfig {
    /// Minimal config for very constrained devices (< 2KB RAM)
    pub fn minimal() -> Self {
        EmbeddedConfig {
            mmio_base: 0, // No MMIO on minimal
        }
    }

    /// Standard config for typical MCUs (8-32KB RAM)
    pub fn standard() -> Self {
        EmbeddedConfig {
            mmio_base: 0x4000_0000,
        }
    }

    /// Extended config for capable devices (64KB+ RAM)
    pub fn extended() -> Self {
        EmbeddedConfig {
            mmio_base: 0x4000_0000,
        }
    }
}

// =============================================================================
// EMBEDDED VALUE (Simplified for no_std)
// =============================================================================

// Adaptive Integer/Float types for 32/64 bit support
#[cfg(any(target_pointer_width = "64", feature = "force_64bit"))]
pub type IfaInt = i64;
#[cfg(any(target_pointer_width = "64", feature = "force_64bit"))]
pub type IfaFloat = f64;

#[cfg(not(any(target_pointer_width = "64", feature = "force_64bit")))]
pub type IfaInt = i32;
#[cfg(not(any(target_pointer_width = "64", feature = "force_64bit")))]
pub type IfaFloat = f32;

/// Simplified value type for embedded contexts
#[derive(Debug, Clone, PartialEq, Default)]
// Removed Copy if Alloc is used? No, must check.
// If we add String (which is not Copy), EmbeddedValue cannot be Copy.
// This is a breaking change for stack-only usage if we force it.
// SOLUTION: Derive Copy only if alloc feature is NOT enabled OR manually manage it?
// Rust requirement: Enum can only be Copy if all variants are Copy.
// So if 'alloc' is on, EmbeddedValue is NOT Copy.
// This changes semantics of passing by value vs reference.
// FOR NOW: We keep it Copy-compatible if alloc is off.
#[cfg_attr(not(feature = "alloc"), derive(Copy))]
pub enum EmbeddedValue {
    /// Null/None
    #[default]
    Null,
    /// Boolean
    Bool(bool),
    /// Integer (32 or 64 bit)
    Int(IfaInt),
    /// Float (32 or 64 bit)
    Float(IfaFloat),
    /// Pointer to Opon memory address (index)
    Ptr(u32),
    /// Index into Flash Constant Pool (Ikin)
    FlashString(u16),

    // --- Tier 1 (Alloc) Variants ---
    #[cfg(feature = "alloc")]
    String(String),
    #[cfg(feature = "alloc")]
    Blob(alloc::vec::Vec<u8>),
}

impl EmbeddedValue {
    /// Check if value is truthy
    pub fn is_truthy(&self) -> bool {
        match self {
            EmbeddedValue::Null => false,
            EmbeddedValue::Bool(b) => *b,
            EmbeddedValue::Int(n) => *n != 0 as IfaInt,
            // D8: NaN is falsy per spec §5
            EmbeddedValue::Float(f) => *f != 0.0 && !f.is_nan(),
            // D7: Null pointer (0x0) is falsy per spec §5
            EmbeddedValue::Ptr(p) => *p != 0,
            EmbeddedValue::FlashString(_) => true,
            #[cfg(feature = "alloc")]
            EmbeddedValue::String(s) => !s.is_empty(),
            #[cfg(feature = "alloc")]
            EmbeddedValue::Blob(b) => !b.is_empty(),
        }
    }
}

// Need to handle Copy semantics in VM if not Copy
// Manual Copy implementation removed to avoid conflict with derive(Copy)
// impl Copy for EmbeddedValue where String: Copy, alloc::vec::Vec<u8>: Copy {}
// If alloc is enabled, EmbeddedValue is Clone-only.
// VM operations that did `self.stack.push(val)` where val is Copy will work fine (Move).
// But `peek().copied()` will fail.
// We need to update VM to use `cloned()` instead of `copied()`.

// =============================================================================
// OPCODES (Subset for embedded)
// =============================================================================

// Moved to `ifa-bytecode::embedded::EmbeddedOpCode`.

// =============================================================================
// EMBEDDED VM
// =============================================================================

/// Bounds-checked fixed aggregate region inside `Opon` RAM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OponRegion {
    base: u32,
    len: u16,
}

/// Minimal embedded VM with fixed-size stack
///
/// Uses heapless collections for deterministic memory usage.
pub struct EmbeddedVm<'a, const OPON_SIZE: usize, const STACK_SIZE: usize> {
    /// Value stack (fixed size)
    stack: HVec<EmbeddedValue, STACK_SIZE>,
    /// Call frame stack (fixed depth for functions)
    frames: HVec<CallFrame, 16>,
    /// Local variables (fixed size)
    locals: HVec<EmbeddedValue, 32>,
    /// Opon (Memory) for pointer operations (fixed size)
    opon: HVec<EmbeddedValue, OPON_SIZE>,
    /// Bounds-checked aggregate region descriptors inside `opon`
    regions: HVec<OponRegion, 32>,
    /// Nested Ẹbọ epoch restore marks `(opon_len, regions_len)`
    epoch_marks: HVec<(usize, usize), 16>,
    /// Instruction pointer
    ip: usize,
    /// Running flag
    running: bool,
    /// Check for MMIO
    config: EmbeddedConfig,
    /// Optional MMIO bus
    mmio: Option<&'a mut dyn MmioBus>,
    /// Optional Serial UART output for `Print` / `PrintRaw`
    serial: Option<&'a mut dyn Serial>,
    /// Optional Flash Constant Pool
    pub ikin: Option<embedded_ikin::EmbeddedIkin<'a>>,
}

impl<'a, const OPON_SIZE: usize, const STACK_SIZE: usize> EmbeddedVm<'a, OPON_SIZE, STACK_SIZE> {
    /// Create a new embedded VM
    pub fn new(config: EmbeddedConfig) -> Self {
        EmbeddedVm {
            stack: HVec::new(),
            frames: HVec::new(),
            locals: HVec::new(),
            opon: HVec::new(),
            regions: HVec::new(),
            epoch_marks: HVec::new(),
            ip: 0,
            running: false,
            config,
            mmio: None,
            serial: None,
            ikin: None,
        }
    }

    /// Attach MMIO bus
    pub fn attach_mmio(&mut self, bus: &'a mut dyn MmioBus) {
        self.mmio = Some(bus);
    }

    /// Attach Serial UART peripheral for `Irosu.fo` / `Irosu.so` diagnostics
    pub fn attach_serial(&mut self, serial: &'a mut dyn Serial) {
        self.serial = Some(serial);
    }

    /// Attach Flash Constant Pool (Ikin)
    pub fn attach_ikin(&mut self, ikin: embedded_ikin::EmbeddedIkin<'a>) {
        self.ikin = Some(ikin);
    }

    /// Parse an `IFAE` binary container, attach its Flash `Ikin` pool to this VM,
    /// and return the executable 32-bit instruction slice.
    pub fn load_image(&mut self, image_bytes: &'a [u8]) -> EmbeddedResult<&'a [u8]> {
        let img = embedded_ikin::EmbeddedImage::parse(image_bytes)?;
        if img.has_header {
            self.ikin = Some(img.ikin);
        }
        Ok(img.code)
    }

    /// Reset VM state
    pub fn reset(&mut self) {
        self.stack.clear();
        self.frames.clear();
        self.locals.clear();
        self.opon.clear();
        self.ip = 0;
        self.running = false;
    }

    /// Push value onto stack
    fn push(&mut self, value: EmbeddedValue) -> EmbeddedResult<()> {
        self.stack
            .push(value)
            .map_err(|_| EmbeddedError::StackOverflow)
    }

    /// Pop value from stack
    fn pop(&mut self) -> EmbeddedResult<EmbeddedValue> {
        self.stack.pop().ok_or(EmbeddedError::StackUnderflow)
    }

    /// Peek at top of stack
    fn peek(&self) -> EmbeddedResult<EmbeddedValue> {
        self.stack
            .last()
            .cloned()
            .ok_or(EmbeddedError::StackUnderflow)
    }

    /// Read u8 from bytecode
    fn read_u8(&mut self, code: &[u8]) -> EmbeddedResult<u8> {
        if self.ip >= code.len() {
            return Err(EmbeddedError::InvalidBytecode);
        }
        let byte = code[self.ip];
        self.ip += 1;
        Ok(byte)
    }

    /// Start execution from beginning
    /// Resets VM state.
    pub fn start(&mut self, code: &[u8]) -> EmbeddedResult<VmExit> {
        self.reset();
        self.resume_with_hook(code, || false)
    }

    /// Get reference to a local variable by index
    pub fn get_local(&self, idx: usize) -> Option<&EmbeddedValue> {
        self.locals.get(idx)
    }

    /// Read all current locals
    pub fn locals(&self) -> &[EmbeddedValue] {
        &self.locals
    }

    /// Resume execution (legacy)
    pub fn resume(&mut self, code: &[u8]) -> EmbeddedResult<VmExit> {
        self.resume_with_hook(code, || false)
    }
    /// Read i32 from bytecode (little-endian)
    fn read_i32(&mut self, code: &[u8]) -> EmbeddedResult<i32> {
        if self.ip + 4 > code.len() {
            return Err(EmbeddedError::InvalidBytecode);
        }
        let bytes = [
            code[self.ip],
            code[self.ip + 1],
            code[self.ip + 2],
            code[self.ip + 3],
        ];
        self.ip += 4;
        Ok(i32::from_le_bytes(bytes))
    }

    /// Read u32 (for addresses) from bytecode (little-endian)
    fn read_u32(&mut self, code: &[u8]) -> EmbeddedResult<u32> {
        if self.ip + 4 > code.len() {
            return Err(EmbeddedError::InvalidBytecode);
        }
        let bytes = [
            code[self.ip],
            code[self.ip + 1],
            code[self.ip + 2],
            code[self.ip + 3],
        ];
        self.ip += 4;
        Ok(u32::from_le_bytes(bytes))
    }

    /// Read f32 from bytecode (little-endian)
    fn read_f32(&mut self, code: &[u8]) -> EmbeddedResult<f32> {
        if self.ip + 4 > code.len() {
            return Err(EmbeddedError::InvalidBytecode);
        }
        let bytes = [
            code[self.ip],
            code[self.ip + 1],
            code[self.ip + 2],
            code[self.ip + 3],
        ];
        self.ip += 4;
        Ok(f32::from_le_bytes(bytes))
    }

    /// Read u16 from bytecode (little-endian) for jump offsets
    fn read_u16(&mut self, code: &[u8]) -> EmbeddedResult<u16> {
        if self.ip + 2 > code.len() {
            return Err(EmbeddedError::InvalidBytecode);
        }
        let bytes = [code[self.ip], code[self.ip + 1]];
        self.ip += 2;
        Ok(u16::from_le_bytes(bytes))
    }

    /// Execute bytecode (Legacy API, returns Result<EmbeddedValue>)
    /// If program yields, this will return Ok(Null) which might be confusing.
    /// Used for existing tests.
    #[deprecated(note = "Use start() which returns VmExit")]
    pub fn run(&mut self, code: &[u8]) -> EmbeddedResult<EmbeddedValue> {
        match self.start(code)? {
            VmExit::Halted(val) => Ok(val),
            VmExit::Yield(_) => Ok(EmbeddedValue::Null), // Lossy conversion for compat
        }
    }

    /// Start execution from beginning with Iroke Poller
    pub fn run_with_iroke<P>(&mut self, code: &[u8], poller: &mut P) -> EmbeddedResult<VmExit>
    where
        P: crate::embedded_iroke::IrokePoller,
    {
        self.reset();
        self.resume_with_hook(code, || poller.should_yield())
    }

    /// Resume execution with a polling hook
    /// The hook returns `true` if execution should yield immediately.
    /// Optimized to only poll on branching instructions to minimize interrupt latency overhead.
    pub fn resume_with_hook<F>(&mut self, raw_code: &[u8], mut hook: F) -> EmbeddedResult<VmExit>
    where
        F: FnMut() -> bool,
    {
        let image = embedded_ikin::EmbeddedImage::parse(raw_code)?;
        let code = image.code;
        let inline_ikin = if image.has_header {
            Some(image.ikin)
        } else {
            None
        };

        self.running = true;

        while self.running && self.ip < code.len() {
            let opcode_byte = self.read_u8(code)?;
            let opcode =
                OpCode::from_u8(opcode_byte).ok_or(EmbeddedError::UnknownOpcode(opcode_byte))?;

            // Poll Iroke only on potentially long-running boundaries (jumps/loops)
            match opcode {
                OpCode::Jump | OpCode::JumpIfTrue | OpCode::JumpIfFalse if hook() => {
                    // Revert IP so we re-execute the jump after yielding
                    self.ip -= 1;
                    return Ok(VmExit::Yield(0));
                }
                _ => {}
            }

            match opcode {
                OpCode::PushNull => {
                    self.push(EmbeddedValue::Null)?;
                }
                OpCode::PushInt => {
                    let value = self.read_i32(code)?;
                    self.push(EmbeddedValue::Int(value as IfaInt))?;
                }
                OpCode::PushFloat => {
                    let value = self.read_f32(code)?;
                    self.push(EmbeddedValue::Float(value as IfaFloat))?;
                }
                OpCode::PushTrue => {
                    self.push(EmbeddedValue::Bool(true))?;
                }
                OpCode::PushFalse => {
                    self.push(EmbeddedValue::Bool(false))?;
                }
                OpCode::Pop => {
                    self.pop()?;
                }
                OpCode::Dup => {
                    let value = self.peek()?;
                    self.push(value)?;
                }
                OpCode::Add => {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    let result = match (a, b) {
                        (EmbeddedValue::Int(x), EmbeddedValue::Int(y)) => {
                            EmbeddedValue::Int(x.wrapping_add(y))
                        }
                        (EmbeddedValue::Float(x), EmbeddedValue::Float(y)) => {
                            EmbeddedValue::Float(x + y)
                        }
                        (EmbeddedValue::Int(x), EmbeddedValue::Float(y)) => {
                            EmbeddedValue::Float(x as IfaFloat + y)
                        }
                        (EmbeddedValue::Float(x), EmbeddedValue::Int(y)) => {
                            EmbeddedValue::Float(x + y as IfaFloat)
                        }
                        _ => EmbeddedValue::Null,
                    };
                    self.push(result)?;
                }
                OpCode::Sub => {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    let result = match (a, b) {
                        (EmbeddedValue::Int(x), EmbeddedValue::Int(y)) => {
                            EmbeddedValue::Int(x.wrapping_sub(y))
                        }
                        (EmbeddedValue::Float(x), EmbeddedValue::Float(y)) => {
                            EmbeddedValue::Float(x - y)
                        }
                        _ => EmbeddedValue::Null,
                    };
                    self.push(result)?;
                }
                OpCode::Mul => {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    let result = match (a, b) {
                        (EmbeddedValue::Int(x), EmbeddedValue::Int(y)) => {
                            EmbeddedValue::Int(x.wrapping_mul(y))
                        }
                        (EmbeddedValue::Float(x), EmbeddedValue::Float(y)) => {
                            EmbeddedValue::Float(x * y)
                        }
                        _ => EmbeddedValue::Null,
                    };
                    self.push(result)?;
                }
                OpCode::Div => {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    let result = match (a, b) {
                        (EmbeddedValue::Int(x), EmbeddedValue::Int(y)) => {
                            if y == 0 {
                                return Err(EmbeddedError::DivisionByZero);
                            }
                            EmbeddedValue::Int(x.wrapping_div(y))
                        }
                        (EmbeddedValue::Float(x), EmbeddedValue::Float(y)) => {
                            if y == 0.0 {
                                return Err(EmbeddedError::DivisionByZero);
                            }
                            EmbeddedValue::Float(x / y)
                        }
                        _ => EmbeddedValue::Null,
                    };
                    self.push(result)?;
                }
                OpCode::Mod => {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    let result = match (a, b) {
                        (EmbeddedValue::Int(x), EmbeddedValue::Int(y)) => {
                            if y == 0 {
                                return Err(EmbeddedError::DivisionByZero);
                            }
                            EmbeddedValue::Int(x.wrapping_rem(y))
                        }
                        _ => EmbeddedValue::Null,
                    };
                    self.push(result)?;
                }
                OpCode::Neg => {
                    let a = self.pop()?;
                    let result = match a {
                        EmbeddedValue::Int(x) => EmbeddedValue::Int(x.wrapping_neg()),
                        EmbeddedValue::Float(x) => EmbeddedValue::Float(-x),
                        _ => EmbeddedValue::Null,
                    };
                    self.push(result)?;
                }
                OpCode::Eq => {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    self.push(EmbeddedValue::Bool(a == b))?;
                }
                OpCode::Ne => {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    self.push(EmbeddedValue::Bool(a != b))?;
                }
                OpCode::Lt => {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    let result = match (a, b) {
                        (EmbeddedValue::Int(x), EmbeddedValue::Int(y)) => x < y,
                        (EmbeddedValue::Float(x), EmbeddedValue::Float(y)) => x < y,
                        _ => false,
                    };
                    self.push(EmbeddedValue::Bool(result))?;
                }
                OpCode::Le => {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    let result = match (a, b) {
                        (EmbeddedValue::Int(x), EmbeddedValue::Int(y)) => x <= y,
                        (EmbeddedValue::Float(x), EmbeddedValue::Float(y)) => x <= y,
                        _ => false,
                    };
                    self.push(EmbeddedValue::Bool(result))?;
                }
                OpCode::Gt => {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    let result = match (a, b) {
                        (EmbeddedValue::Int(x), EmbeddedValue::Int(y)) => x > y,
                        (EmbeddedValue::Float(x), EmbeddedValue::Float(y)) => x > y,
                        _ => false,
                    };
                    self.push(EmbeddedValue::Bool(result))?;
                }
                OpCode::Ge => {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    let result = match (a, b) {
                        (EmbeddedValue::Int(x), EmbeddedValue::Int(y)) => x >= y,
                        (EmbeddedValue::Float(x), EmbeddedValue::Float(y)) => x >= y,
                        _ => false,
                    };
                    self.push(EmbeddedValue::Bool(result))?;
                }
                OpCode::Not => {
                    let value = self.pop()?;
                    self.push(EmbeddedValue::Bool(!value.is_truthy()))?;
                }
                OpCode::LoadLocal => {
                    let rel_index = self.read_u8(code)? as usize;
                    let base = self.frames.last().map(|f| f.locals_base).unwrap_or(0);
                    let index = base + rel_index;
                    let value = self
                        .locals
                        .get(index)
                        .cloned()
                        .unwrap_or(EmbeddedValue::Null);
                    self.push(value)?;
                }
                OpCode::StoreLocal => {
                    let rel_index = self.read_u8(code)? as usize;
                    let base = self.frames.last().map(|f| f.locals_base).unwrap_or(0);
                    let index = base + rel_index;
                    let value = self.pop()?;
                    if index >= self.locals.capacity() {
                        return Err(EmbeddedError::StackOverflow);
                    }
                    while self.locals.len() <= index {
                        self.locals
                            .push(EmbeddedValue::Null)
                            .map_err(|_| EmbeddedError::StackOverflow)?;
                    }
                    self.locals[index] = value;
                }
                OpCode::PushStr => {
                    let index = self.read_u16(code)?;
                    let active_ikin = self.ikin.as_ref().or(inline_ikin.as_ref());
                    let Some(ikin) = active_ikin else {
                        return Err(EmbeddedError::HalError("No Ikin attached"));
                    };
                    // Validate Flash string entry eagerly so bad indices fail fast
                    let _ = ikin.consult(index as usize)?;
                    self.push(EmbeddedValue::FlashString(index))?;
                }
                OpCode::Print | OpCode::PrintRaw => {
                    let val = self.pop()?;
                    let active_ikin = self.ikin.as_ref().or(inline_ikin.as_ref());
                    match val {
                        EmbeddedValue::FlashString(idx) => {
                            let Some(ikin) = active_ikin else {
                                return Err(EmbeddedError::HalError("No Ikin attached"));
                            };
                            let text = ikin.consult(idx as usize)?;
                            if let Some(serial) = &mut self.serial {
                                serial.write_bytes(text.as_bytes())?;
                                if opcode == OpCode::Print {
                                    serial.write_byte(b'\n')?;
                                }
                            }
                        }
                        other => {
                            if let Some(serial) = &mut self.serial {
                                let mut buf = heapless::String::<32>::new();
                                match other {
                                    EmbeddedValue::Null => {
                                        let _ = buf.push_str("null");
                                    }
                                    EmbeddedValue::Bool(b) => {
                                        let _ = buf.push_str(if b { "true" } else { "false" });
                                    }
                                    EmbeddedValue::Int(n) => {
                                        let _ = write!(buf, "{}", n);
                                    }
                                    EmbeddedValue::Float(f) => {
                                        let _ = write!(buf, "{}", f);
                                    }
                                    EmbeddedValue::Ptr(p) => {
                                        let _ = write!(buf, "0x{:08X}", p);
                                    }
                                    EmbeddedValue::FlashString(_) => {}
                                    #[cfg(feature = "alloc")]
                                    EmbeddedValue::String(s) => {
                                        serial.write_bytes(s.as_bytes())?;
                                    }
                                    #[cfg(feature = "alloc")]
                                    EmbeddedValue::Blob(b) => {
                                        let _ = write!(buf, "<blob:{}B>", b.len());
                                    }
                                }
                                if !buf.is_empty() {
                                    serial.write_bytes(buf.as_bytes())?;
                                }
                                if opcode == OpCode::Print {
                                    serial.write_byte(b'\n')?;
                                }
                            }
                        }
                    }
                }
                OpCode::Jump => {
                    let offset = self.read_u16(code)? as usize;
                    self.ip = offset;
                }
                OpCode::JumpIfTrue => {
                    let offset = self.read_u16(code)? as usize;
                    let condition = self.pop()?;
                    if condition.is_truthy() {
                        self.ip = offset;
                    }
                }
                OpCode::JumpIfFalse => {
                    let offset = self.read_u16(code)? as usize;
                    let condition = self.pop()?;
                    if !condition.is_truthy() {
                        self.ip = offset;
                    }
                }
                OpCode::Call => {
                    // Call target_ip (u16) + arg_count (u8)
                    let target_ip = self.read_u16(code)? as usize;
                    let arg_count = self.read_u8(code)? as usize;
                    if arg_count > 16 {
                        return Err(EmbeddedError::StackOverflow);
                    }
                    let mut args = heapless::Vec::<EmbeddedValue, 16>::new();
                    for _ in 0..arg_count {
                        let _ = args.push(self.pop()?);
                    }
                    let locals_base = self.locals.len();
                    while let Some(val) = args.pop() {
                        self.locals
                            .push(val)
                            .map_err(|_| EmbeddedError::CallStackOverflow)?;
                    }
                    self.frames
                        .push(CallFrame {
                            return_ip: self.ip,
                            locals_base,
                        })
                        .map_err(|_| EmbeddedError::CallStackOverflow)?;
                    self.ip = target_ip;
                }
                OpCode::Return => {
                    if let Some(frame) = self.frames.pop() {
                        self.locals.truncate(frame.locals_base);
                        self.ip = frame.return_ip;
                    } else {
                        // Top level return halts the VM
                        self.running = false;
                    }
                }
                OpCode::Halt => {
                    self.running = false;
                }
                OpCode::Ref => {
                    // Push pointer to address
                    let addr = self.read_u32(code)?;
                    self.push(EmbeddedValue::Ptr(addr))?;
                }
                OpCode::Load32 => {
                    let addr_val = self.pop()?;
                    if let EmbeddedValue::Ptr(addr) = addr_val {
                        // Check if MMIO
                        if addr >= self.config.mmio_base {
                            if let Some(bus) = &mut self.mmio {
                                let val = bus.try_read(addr)?;
                                self.push(EmbeddedValue::Int(val as IfaInt))?;
                            } else {
                                return Err(EmbeddedError::HalError("MMIO bus not attached"));
                            }
                        } else {
                            let val = self
                                .opon
                                .get(addr as usize)
                                .cloned()
                                .unwrap_or(EmbeddedValue::Null);
                            self.push(val)?;
                        }
                    } else {
                        return Err(EmbeddedError::HalError("Deref requires Ptr"));
                    }
                }
                OpCode::Store32 => {
                    let addr_val = self.pop()?;
                    let val = self.pop()?;

                    if let EmbeddedValue::Ptr(addr) = addr_val {
                        // Check if MMIO
                        if addr >= self.config.mmio_base {
                            if let Some(bus) = &mut self.mmio {
                                // Convert value to u32
                                let bus_val = match val {
                                    EmbeddedValue::Int(i) => i as u32,
                                    EmbeddedValue::Float(f) => f as u32,
                                    EmbeddedValue::Bool(b) => u32::from(b),
                                    _ => 0,
                                };
                                bus.try_write(addr, bus_val)?;
                            } else {
                                return Err(EmbeddedError::HalError("MMIO bus not attached"));
                            }
                        } else {
                            let idx = addr as usize;
                            // Auto-grow opon if needed/possible (within OPON_SIZE limit)
                            if idx >= self.opon.len() {
                                // Check if within capacity
                                if idx < self.opon.capacity() {
                                    while self.opon.len() <= idx {
                                        let _ = self.opon.push(EmbeddedValue::Null);
                                    }
                                } else {
                                    return Err(EmbeddedError::MemoryOutOfBounds);
                                }
                            }
                            self.opon[idx] = val;
                        }
                    } else {
                        return Err(EmbeddedError::HalError("StoreDeref requires Ptr"));
                    }
                }
                OpCode::Store8 | OpCode::Store16 => {
                    let addr_val = self.pop()?;
                    let val = self.pop()?;
                    if let EmbeddedValue::Ptr(addr) = addr_val {
                        // Check if MMIO
                        if addr >= self.config.mmio_base {
                            if let Some(bus) = &mut self.mmio {
                                let int_val = match val {
                                    EmbeddedValue::Int(i) => i as u32,
                                    EmbeddedValue::Float(f) => f as u32,
                                    EmbeddedValue::Bool(b) => u32::from(b),
                                    _ => 0,
                                };

                                if opcode == OpCode::Store8 {
                                    bus.try_write_u8(addr, int_val as u8)?;
                                } else {
                                    bus.try_write_u16(addr, int_val as u16)?;
                                }
                            } else {
                                return Err(EmbeddedError::HalError("MMIO bus not attached"));
                            }
                        } else {
                            let idx = addr as usize;
                            if idx >= self.opon.len() {
                                if idx < self.opon.capacity() {
                                    while self.opon.len() <= idx {
                                        let _ = self.opon.push(EmbeddedValue::Null);
                                    }
                                } else {
                                    return Err(EmbeddedError::MemoryOutOfBounds);
                                }
                            }

                            let truncated = match val {
                                EmbeddedValue::Int(i) => {
                                    if opcode == OpCode::Store8 {
                                        EmbeddedValue::Int((i & 0xFF) as IfaInt)
                                    } else {
                                        EmbeddedValue::Int((i & 0xFFFF) as IfaInt)
                                    }
                                }
                                v => v,
                            };
                            self.opon[idx] = truncated;
                        }
                    } else {
                        return Err(EmbeddedError::HalError("Store8/16 requires Ptr"));
                    }
                }
                OpCode::Load8 | OpCode::Load16 => {
                    let addr_val = self.pop()?;
                    if let EmbeddedValue::Ptr(addr) = addr_val {
                        if addr >= self.config.mmio_base {
                            if let Some(bus) = &mut self.mmio {
                                let val = if opcode == OpCode::Load8 {
                                    bus.try_read_u8(addr)? as u32
                                } else {
                                    bus.try_read_u16(addr)? as u32
                                };
                                self.push(EmbeddedValue::Int(val as IfaInt))?;
                            } else {
                                return Err(EmbeddedError::HalError("MMIO bus not attached"));
                            }
                        } else {
                            // Read from RAM - just return full value
                            let val = self
                                .opon
                                .get(addr as usize)
                                .cloned()
                                .unwrap_or(EmbeddedValue::Null);
                            self.push(val)?;
                        }
                    } else {
                        return Err(EmbeddedError::HalError("Deref8/16 requires Ptr"));
                    }
                }
                OpCode::Yield => {
                    let duration = self.read_u32(code)?;
                    self.running = false; // Stop loop, but don't reset
                    return Ok(VmExit::Yield(duration));
                }
                OpCode::EpochBegin => {
                    let _ = self.pop()?;
                    self.epoch_marks
                        .push((self.opon.len(), self.regions.len()))
                        .map_err(|_| EmbeddedError::MemoryOutOfBounds)?;
                }
                OpCode::EpochEnd => {
                    if let Some((opon_len, regions_len)) = self.epoch_marks.pop() {
                        self.opon.truncate(opon_len);
                        self.regions.truncate(regions_len);
                    }
                }
                OpCode::BuildList => {
                    let count = self.read_u8(code)? as usize;
                    let mut items: HVec<EmbeddedValue, 255> = HVec::new();
                    for _ in 0..count {
                        let v = self.pop()?;
                        items
                            .push(v)
                            .map_err(|_| EmbeddedError::MemoryOutOfBounds)?;
                    }
                    let base = self.opon.len();
                    if base + count > self.opon.capacity()
                        || self.regions.len() >= self.regions.capacity()
                    {
                        return Err(EmbeddedError::MemoryOutOfBounds);
                    }
                    while let Some(v) = items.pop() {
                        self.opon
                            .push(v)
                            .map_err(|_| EmbeddedError::MemoryOutOfBounds)?;
                    }
                    self.regions
                        .push(OponRegion {
                            base: base as u32,
                            len: count as u16,
                        })
                        .map_err(|_| EmbeddedError::MemoryOutOfBounds)?;
                    self.push(EmbeddedValue::Ptr(base as u32))?;
                }
                OpCode::GetIndex => {
                    let idx_val = self.pop()?;
                    let ptr_val = self.pop()?;
                    let (EmbeddedValue::Ptr(base), EmbeddedValue::Int(idx)) = (ptr_val, idx_val)
                    else {
                        return Err(EmbeddedError::HalError("GetIndex requires (Ptr, Int)"));
                    };
                    let region = self
                        .regions
                        .iter()
                        .find(|r| r.base == base)
                        .copied()
                        .ok_or(EmbeddedError::HalError("Invalid aggregate Ptr"))?;
                    if idx < 0 || (idx as usize) >= region.len as usize {
                        return Err(EmbeddedError::MemoryOutOfBounds);
                    }
                    let val = self.opon[base as usize + idx as usize];
                    self.push(val)?;
                }
                OpCode::SetIndex => {
                    let val = self.pop()?;
                    let idx_val = self.pop()?;
                    let ptr_val = self.pop()?;
                    let (EmbeddedValue::Ptr(base), EmbeddedValue::Int(idx)) = (ptr_val, idx_val)
                    else {
                        return Err(EmbeddedError::HalError("SetIndex requires (Ptr, Int, Val)"));
                    };
                    let region = self
                        .regions
                        .iter()
                        .find(|r| r.base == base)
                        .copied()
                        .ok_or(EmbeddedError::HalError("Invalid aggregate Ptr"))?;
                    if idx < 0 || (idx as usize) >= region.len as usize {
                        return Err(EmbeddedError::MemoryOutOfBounds);
                    }
                    self.opon[base as usize + idx as usize] = val;
                }
                OpCode::Len => {
                    let ptr_val = self.pop()?;
                    let EmbeddedValue::Ptr(base) = ptr_val else {
                        return Err(EmbeddedError::HalError("Len requires Ptr"));
                    };
                    let region = self
                        .regions
                        .iter()
                        .find(|r| r.base == base)
                        .copied()
                        .ok_or(EmbeddedError::HalError("Invalid aggregate Ptr"))?;
                    self.push(EmbeddedValue::Int(region.len as IfaInt))?;
                }
                _ => return Err(EmbeddedError::UnknownOpcode(opcode_byte)),
            }
        }

        // Return top of stack or Null
        Ok(VmExit::Halted(
            self.stack.last().cloned().unwrap_or(EmbeddedValue::Null),
        ))
    }
}

impl<'a, const OPON_SIZE: usize, const STACK_SIZE: usize> Default
    for EmbeddedVm<'a, OPON_SIZE, STACK_SIZE>
{
    fn default() -> Self {
        Self::new(EmbeddedConfig::default())
    }
}

// =============================================================================
// TESTS
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use ifa_bytecode::embedded::EmbeddedOpCode;

    #[test]
    fn test_default_config() {
        let config = EmbeddedConfig::default();
        // assert_eq!(config.stack_size, 64); // Removed
        assert_eq!(config.mmio_base, 0x4000_0000);
    }

    #[test]
    fn test_minimal_config() {
        let config = EmbeddedConfig::minimal();
        // assert_eq!(config.stack_size, 16); // Removed
        assert_eq!(config.mmio_base, 0);
    }

    #[test]
    fn test_vm_push_int_halt() {
        let mut vm = EmbeddedVm::<256, 64>::default();
        // PushInt(42), Halt
        let bytecode = [
            EmbeddedOpCode::PushInt as u8,
            42,
            0,
            0,
            0,                          // 42 as i32 little-endian
            EmbeddedOpCode::Halt as u8, // Halt
        ];
        let result = vm.start(&bytecode).unwrap();
        assert_eq!(result, VmExit::Halted(EmbeddedValue::Int(42)));
    }

    #[test]
    fn test_vm_add() {
        let mut vm = EmbeddedVm::<256, 64>::default();
        // PushInt(10), PushInt(32), Add, Halt
        let bytecode = [
            EmbeddedOpCode::PushInt as u8,
            10,
            0,
            0,
            0, // PushInt(10)
            EmbeddedOpCode::PushInt as u8,
            32,
            0,
            0,
            0,                          // PushInt(32)
            EmbeddedOpCode::Add as u8,  // Add
            EmbeddedOpCode::Halt as u8, // Halt
        ];
        let result = vm.start(&bytecode).unwrap();
        assert_eq!(result, VmExit::Halted(EmbeddedValue::Int(42)));
    }

    #[test]
    fn test_vm_div_by_zero() {
        let mut vm = EmbeddedVm::<256, 64>::default();
        // PushInt(10), PushInt(0), Div
        let bytecode = [
            EmbeddedOpCode::PushInt as u8,
            10,
            0,
            0,
            0, // PushInt(10)
            EmbeddedOpCode::PushInt as u8,
            0,
            0,
            0,
            0,                         // PushInt(0)
            EmbeddedOpCode::Div as u8, // Div
        ];
        let result = vm.start(&bytecode);
        assert!(matches!(result, Err(EmbeddedError::DivisionByZero)));
    }

    #[test]
    fn test_vm_comparison() {
        let mut vm = EmbeddedVm::<256, 64>::default();
        // PushInt(5), PushInt(10), Lt, Halt -> true
        let bytecode = [
            EmbeddedOpCode::PushInt as u8,
            5,
            0,
            0,
            0, // PushInt(5)
            EmbeddedOpCode::PushInt as u8,
            10,
            0,
            0,
            0,                          // PushInt(10)
            EmbeddedOpCode::Lt as u8,   // Lt
            EmbeddedOpCode::Halt as u8, // Halt
        ];
        let result = vm.start(&bytecode).unwrap();
        assert_eq!(result, VmExit::Halted(EmbeddedValue::Bool(true)));
    }

    #[test]
    fn test_vm_local_variables() {
        let mut vm = EmbeddedVm::<256, 64>::default();
        // PushInt(100), StoreLocal(0), PushInt(0), LoadLocal(0), Halt
        let bytecode = [
            EmbeddedOpCode::PushInt as u8,
            100,
            0,
            0,
            0, // PushInt(100)
            EmbeddedOpCode::StoreLocal as u8,
            0, // StoreLocal(0)
            EmbeddedOpCode::PushInt as u8,
            0,
            0,
            0,
            0, // PushInt(0)
            EmbeddedOpCode::LoadLocal as u8,
            0,                          // LoadLocal(0)
            EmbeddedOpCode::Halt as u8, // Halt
        ];
        let result = vm.start(&bytecode).unwrap();
        assert_eq!(result, VmExit::Halted(EmbeddedValue::Int(100)));
    }

    #[test]
    fn test_embedded_value_truthy() {
        assert!(!EmbeddedValue::Null.is_truthy());
        assert!(!EmbeddedValue::Bool(false).is_truthy());
        assert!(EmbeddedValue::Bool(true).is_truthy());
        assert!(!EmbeddedValue::Int(0).is_truthy());
        assert!(EmbeddedValue::Int(1).is_truthy());
        assert!(!EmbeddedValue::Float(0.0).is_truthy());
        assert!(EmbeddedValue::Float(1.5).is_truthy());
    }

    #[test]
    fn test_vm_call_and_return() {
        let mut vm = EmbeddedVm::<256, 64>::default();
        // Main:
        // [0..3]: Call target_ip=8, args=0 (OpCode::Call, 8, 0, 0)
        // [4..4]: Halt (OpCode::Halt)
        // Subroutine at offset 8:
        // [8..12]: PushInt(99)
        // [13..13]: Return (OpCode::Return)
        let bytecode = [
            OpCode::Call as u8,
            8,
            0, // target offset = 8 (u16 little-endian)
            0, // arg_count = 0
            OpCode::Halt as u8,
            0,
            0,
            0, // padding to offset 8
            OpCode::PushInt as u8,
            99,
            0,
            0,
            0, // PushInt(99)
            OpCode::Return as u8,
        ];
        let result = vm.start(&bytecode).unwrap();
        assert_eq!(result, VmExit::Halted(EmbeddedValue::Int(99)));
    }
}
