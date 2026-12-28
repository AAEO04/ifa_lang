//! Embedded OpCodes & Binary Image Header
//!
//! Minimal instruction set and Flash container header for the embedded target.

/// Magic header for standalone 32-bit embedded bytecode images (`"IFAE"`).
///
/// Byte `0x49` is unassigned in `OpCode`, so `EmbeddedVm` can unambiguously
/// distinguish packaged `.bin` images (containing an `Ikin` Flash string table)
/// from raw headerless instruction slices.
pub const EMBEDDED_MAGIC: [u8; 4] = *b"IFAE";

/// Binary format version for embedded `.bin` images (v2: fixed arrays, static records, `Opon` regions).
pub const EMBEDDED_VERSION: u8 = 2;

/// Fixed byte length of the embedded `.bin` header:
/// `[magic: 4][version: 1][flags: 1][ikin_len: 2 LE][code_len: 4 LE]`.
pub const EMBEDDED_HEADER_LEN: usize = 12;

/// Zero-allocation peripheral capability bitmask for Tier 0 embedded targets (`W4`).
///
/// Restricts MMIO pointer reads/writes to approved peripheral windows so untrusted
/// or buggy `.ifa` bytecode cannot overwrite Flash controller (`FLASH_CR`) or DMA registers.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmbeddedGrant(pub u8);

impl EmbeddedGrant {
    /// No peripheral MMIO access permitted.
    pub const NONE: Self = Self(0);
    /// GPIO port registers permitted.
    pub const GPIO: Self = Self(1 << 0);
    /// UART / serial registers permitted.
    pub const UART: Self = Self(1 << 1);
    /// Hardware timer registers permitted.
    pub const TIMER: Self = Self(1 << 2);
    /// Unrestricted raw MMIO access across the entire peripheral window.
    pub const RAW_ALL: Self = Self(1 << 7);
    /// Standard safe peripheral set (`GPIO | UART | TIMER`), excluding DMA and Flash erase/program.
    pub const SAFE_PERIPHERALS: Self = Self((1 << 0) | (1 << 1) | (1 << 2));

    /// Check whether all bits in `required` are present in `self`.
    #[inline]
    pub const fn allows(self, required: Self) -> bool {
        (self.0 & Self::RAW_ALL.0) != 0 || (self.0 & required.0) == required.0
    }
}

/// Embedded opcodes - minimal subset for constrained devices
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EmbeddedOpCode {
    /// Push null
    PushNull = 0x05,
    /// Push integer (followed by 4 bytes, little-endian)
    PushInt = 0x08,
    /// Push float (followed by 4 bytes, little-endian)
    PushFloat = 0x09,
    /// Push true
    PushTrue = 0x06,
    /// Push false
    PushFalse = 0x07,

    /// Pop and discard
    Pop = 0x02,
    /// Duplicate top
    Dup = 0x03,

    /// Add
    Add = 0x20,
    /// Subtract
    Sub = 0x21,
    /// Multiply
    Mul = 0x22,
    /// Divide
    Div = 0x23,
    /// Modulo
    Mod = 0x24,
    /// Arithmetic negate
    Neg = 0x25,

    /// Equal
    Eq = 0x40,
    /// Not equal
    Ne = 0x41,
    /// Less than
    Lt = 0x42,
    /// Less than or equal
    Le = 0x43,
    /// Greater than
    Gt = 0x44,
    /// Greater than or equal
    Ge = 0x45,

    /// Logical NOT
    Not = 0x33,

    /// Load local variable (followed by 1-byte index)
    LoadLocal = 0x18,
    /// Store local variable (followed by 1-byte index)
    StoreLocal = 0x19,

    /// Jump (followed by 2-byte offset, little-endian)
    Jump = 0x50,
    /// Jump if true (followed by 2-byte offset, little-endian)
    JumpIfTrue = 0x51,
    /// Jump if false (followed by 2-byte offset, little-endian)
    JumpIfFalse = 0x52,
    /// Call subroutine (followed by 2-byte target IP + 1-byte arg count)
    Call = 0x53,
    /// Return from subroutine
    Return = 0x54,

    /// Halt execution
    Halt = 0x55,

    // ===================================
    // POINTER OPS
    // ===================================
    /// Push Ref/Address (followed by 4 byte address/index)
    Ref = 0x1C,
    /// Dereference (Read): Pop addr -> Push value (32-bit load)
    Deref = 0x12,
    /// Store Dereference (Write): Pop addr, Pop val -> Write val to address (32-bit store)
    StoreDeref = 0x16,
    /// Load constant string from Flash memory (followed by 2-byte index)
    PushStr = 0x0A,

    // Sized pointer ops
    /// Store 8-bit value to address
    Store8 = 0x14,
    /// Store 16-bit value to address
    Store16 = 0x15,
    /// Read 8-bit value from address
    Load8 = 0x10,
    /// Read 16-bit value from address
    Load16 = 0x11,

    /// Yield execution (pause without resetting)
    /// Followed by 4 byte duration hint (u32 microseconds), or 0 for indefinite
    Yield = 0x56,

    /// Print value followed by newline over attached Serial
    Print = 0x80,
    /// Print value without trailing newline over attached Serial
    PrintRaw = 0x81,

    /// Begin an Ẹbọ memory epoch (pops name from stack)
    EpochBegin = 0x5D,
    /// End the current Ẹbọ memory epoch — reclaims region allocations
    EpochEnd = 0x5E,
    /// Allocate a fixed-size aggregate (`[T; N]` / static struct) in `Opon`
    BuildList = 0x70,
    /// Bounds-checked index/field read from an `Opon` region `Ptr`
    GetIndex = 0x72,
    /// Bounds-checked index/field write to an `Opon` region `Ptr`
    SetIndex = 0x73,
    /// Length of an `Opon` region `Ptr`
    Len = 0x74,
}

impl EmbeddedOpCode {
    /// Parse opcode from byte
    pub fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0x05 => Some(EmbeddedOpCode::PushNull),
            0x08 => Some(EmbeddedOpCode::PushInt),
            0x09 => Some(EmbeddedOpCode::PushFloat),
            0x06 => Some(EmbeddedOpCode::PushTrue),
            0x07 => Some(EmbeddedOpCode::PushFalse),
            0x02 => Some(EmbeddedOpCode::Pop),
            0x03 => Some(EmbeddedOpCode::Dup),
            0x20 => Some(EmbeddedOpCode::Add),
            0x21 => Some(EmbeddedOpCode::Sub),
            0x22 => Some(EmbeddedOpCode::Mul),
            0x23 => Some(EmbeddedOpCode::Div),
            0x24 => Some(EmbeddedOpCode::Mod),
            0x25 => Some(EmbeddedOpCode::Neg),
            0x40 => Some(EmbeddedOpCode::Eq),
            0x41 => Some(EmbeddedOpCode::Ne),
            0x42 => Some(EmbeddedOpCode::Lt),
            0x43 => Some(EmbeddedOpCode::Le),
            0x44 => Some(EmbeddedOpCode::Gt),
            0x45 => Some(EmbeddedOpCode::Ge),
            0x33 => Some(EmbeddedOpCode::Not),
            0x18 => Some(EmbeddedOpCode::LoadLocal),
            0x19 => Some(EmbeddedOpCode::StoreLocal),
            0x50 => Some(EmbeddedOpCode::Jump),
            0x51 => Some(EmbeddedOpCode::JumpIfTrue),
            0x52 => Some(EmbeddedOpCode::JumpIfFalse),
            0x53 => Some(EmbeddedOpCode::Call),
            0x54 => Some(EmbeddedOpCode::Return),
            0x55 => Some(EmbeddedOpCode::Halt),
            0x1C => Some(EmbeddedOpCode::Ref),
            0x12 => Some(EmbeddedOpCode::Deref),
            0x16 => Some(EmbeddedOpCode::StoreDeref),
            0x0A => Some(EmbeddedOpCode::PushStr),
            0x14 => Some(EmbeddedOpCode::Store8),
            0x15 => Some(EmbeddedOpCode::Store16),
            0x10 => Some(EmbeddedOpCode::Load8),
            0x11 => Some(EmbeddedOpCode::Load16),
            0x56 => Some(EmbeddedOpCode::Yield),
            0x80 => Some(EmbeddedOpCode::Print),
            0x81 => Some(EmbeddedOpCode::PrintRaw),
            0x5D => Some(EmbeddedOpCode::EpochBegin),
            0x5E => Some(EmbeddedOpCode::EpochEnd),
            0x70 => Some(EmbeddedOpCode::BuildList),
            0x72 => Some(EmbeddedOpCode::GetIndex),
            0x73 => Some(EmbeddedOpCode::SetIndex),
            0x74 => Some(EmbeddedOpCode::Len),
            _ => None,
        }
    }
}
