//! Ifa VM Bytecode Definitions
//!
//! This crate defines the binary interface between the Ifa compiler and all Ifa runtimes.
//! It is intentionally minimal and has zero dependencies to ensure:
//! - no_std compatibility for embedded targets
//! - Binary stability (opcode values never change)
//! - Fast compilation
//!
//! # Stability Guarantee
//!
//! Opcode discriminant values are part of the public API and will never change.
//! Adding new opcodes is permitted; changing existing values is a breaking change.

#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

#[cfg(feature = "alloc")]
extern crate alloc;

#[cfg(feature = "std")]
extern crate std;

/// Error types and handling for bytecode execution.
pub mod error;
pub use error::{ErrorCode, InvalidOpCode};

/// Bytecode validation
pub mod validator;
pub use validator::{FnFrameSpan, any_opcode};
#[cfg(feature = "alloc")]
pub use validator::{
    collect_odu_domain_mask, collect_opcodes, disassemble_bytecode, stack_effect_at,
    validate_bytecode, validate_bytecode_capabilities, validate_bytecode_frames,
    validate_stack_depths, validate_typed_bytecode,
};

/// Target profile determining operand widths and supported instruction set
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum TargetProfile {
    /// 64-bit desktop / hosted profile (i64, f64, full opcode set)
    Native64,
    /// 32-bit embedded profile for microcontrollers (i32, f32, bounded, no dynamic allocation)
    Embedded32,
}

/// Embedded Opcode Definition
pub mod embedded;

/// Binary file format
#[cfg(feature = "alloc")]
pub mod format;
#[cfg(feature = "alloc")]
pub use format::{BytecodeHeader, FormatError, MAGIC, VERSION};

/// The canonical Ifa VM instruction set.
///
/// Each variant has a fixed byte value that defines the binary encoding.
/// These values are **stable** - changing them breaks compatibility with
/// existing `.ifab` bytecode files.
#[repr(u8)]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum OpCode {
    // === Stack Operations (0x01-0x0F) ===
    /// Push a constant (generic 8-bit index)
    Push = 0x01,
    /// Pop the top value from the stack
    Pop = 0x02,
    /// Duplicate the top stack value
    Dup = 0x03,
    /// Swap the top two stack values
    Swap = 0x04,

    /// Push Null value
    PushNull = 0x05,
    /// Push True boolean
    PushTrue = 0x06,
    /// Push False boolean
    PushFalse = 0x07,

    /// Push Integer (followed by 8 bytes)
    PushInt = 0x08,
    /// Push Float (followed by 8 bytes)
    PushFloat = 0x09,
    /// Push String (followed by generic index)
    PushStr = 0x0A,

    // === Memory Operations (0x10-0x1F) ===
    // Standardized from ifa-embedded's Deref8/Store8 → Load8/Store8
    /// Load 8-bit value from memory address on stack
    Load8 = 0x10,
    /// Load 16-bit value from memory address on stack
    Load16 = 0x11,
    /// Load 32-bit value from memory address on stack
    Load32 = 0x12,
    /// Load 64-bit value from memory address on stack
    Load64 = 0x13,

    /// Store 8-bit value to memory address on stack
    Store8 = 0x14,
    /// Store 16-bit value to memory address on stack
    Store16 = 0x15,
    /// Store 32-bit value to memory address on stack
    Store32 = 0x16,
    /// Store 64-bit value to memory address on stack
    Store64 = 0x17,

    /// Load from Local Variable (followed by 2-byte index)
    LoadLocal = 0x18,
    /// Store to Local Variable (followed by 2-byte index)
    StoreLocal = 0x19,
    /// Load from Global Variable (followed by 2-byte name index)
    LoadGlobal = 0x1A,
    /// Store to Global Variable (followed by 2-byte name index)
    StoreGlobal = 0x1B,

    /// Get Reference/Address (generic)
    Ref = 0x1C,

    /// Load captured upvalue (followed by 2-byte upvalue index)
    LoadUpvalue = 0x1D,
    /// Store captured upvalue (followed by 2-byte upvalue index)
    StoreUpvalue = 0x1E,
    /// Move from Local: load and zero slot (followed by 2-byte index)
    MoveLocal = 0x1F,

    // === Arithmetic Operations (0x20-0x2F) ===
    /// Add top two stack values
    Add = 0x20,
    /// Subtract top two stack values
    Sub = 0x21,
    /// Multiply top two stack values
    Mul = 0x22,
    /// Divide top two stack values
    Div = 0x23,
    /// Modulo of top two stack values
    Mod = 0x24,
    /// Negate top stack value
    Neg = 0x25,
    /// Power (exponentiation)
    Pow = 0x26,
    /// Concatenate two strings
    Concat = 0x27,

    // === Bitwise Operations (0x30-0x3F) ===
    /// Bitwise AND
    And = 0x30,
    /// Bitwise OR
    Or = 0x31,
    /// Bitwise XOR
    Xor = 0x32,
    /// Bitwise NOT
    Not = 0x33,
    /// Shift left
    Shl = 0x34,
    /// Shift right (logical)
    Shr = 0x35,
    /// Shift right (arithmetic)
    Sar = 0x36,

    // === Comparison Operations (0x40-0x4F) ===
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

    // === Control Flow (0x50-0x5F) ===
    /// Unconditional jump
    Jump = 0x50,
    /// Jump if true
    JumpIfTrue = 0x51,
    /// Jump if false
    JumpIfFalse = 0x52,
    /// Call function
    Call = 0x53,
    /// Return from function
    Return = 0x54,
    /// Halt execution
    Halt = 0x55,
    /// Yield execution
    Yield = 0x56,
    /// Tail-call a function (followed by 1-byte arg count)
    TailCall = 0x57,
    /// Await a future (unwrap async value)
    Await = 0x58,
    /// Move from Global: load and remove global entry (followed by 2-byte name index)
    MoveGlobal = 0x59,
    /// Move from captured upvalue: load and zero upvalue (followed by 2-byte upvalue index)
    MoveUpvalue = 0x5A,
    /// E6: Statically resolved domain and method CallOdu (followed by 1-byte domain id, 2-byte method id, 1-byte arg count)
    CallOduFast = 0x5B,
    /// H4: Execute a parallel map/for over an iterable using a closure
    ParallelFor = 0x5C,
    /// Begin an Ẹbọ memory epoch (pops name from stack)
    /// All allocations within the epoch are released on EpochEnd
    EpochBegin = 0x5D,
    /// End the current Ẹbọ memory epoch — releases all allocations
    EpochEnd = 0x5E,
    /// Allocate a value in the current Ẹbọ epoch (or static region) and push `IfaValue::Ptr`
    Alloc = 0x5F,

    // === Type Operations (0x60-0x6F) ===
    /// Convert to Integer
    ToInt = 0x60,
    /// Convert to Float
    ToFloat = 0x61,
    /// Convert to String
    ToString = 0x62,
    /// Convert to Boolean
    ToBool = 0x63,

    // === Collections & High Level (0x70-0x7F) ===
    /// Build a list from stack items
    BuildList = 0x70,
    /// Build a map from stack items
    BuildMap = 0x71,
    /// Get index from collection
    GetIndex = 0x72,
    /// Set index in collection
    SetIndex = 0x73,
    /// Get length of collection
    Len = 0x74,
    /// Append to collection
    Append = 0x75,
    /// Push list literal (legacy)
    PushList = 0x76,
    /// Push map literal (legacy)
    PushMap = 0x77,
    /// Get object field (followed by 2-byte name index)
    GetField = 0x78,
    /// Set object field (followed by 2-byte name index)
    SetField = 0x79,

    /// Build a set from stack items
    BuildSet = 0x7A,
    /// Add an item to a set
    SetAdd = 0x7B,
    /// Check if set contains an item
    SetHas = 0x7C,
    /// Remove an item from a set
    SetRemove = 0x7D,

    // === IO & System (0x80-0x8F) ===
    /// Print to stdout
    Print = 0x80,
    /// Print raw (no newline)
    PrintRaw = 0x81,
    /// Read from stdin
    Input = 0x82,
    /// Import module
    Import = 0x83,
    /// Define a class
    DefineClass = 0x84,

    // === Advanced Calls (0x90-0x9F) ===
    /// Call object method
    CallMethod = 0x90,
    /// Call system Odu
    CallOdu = 0x91,
    /// Push function reference
    PushFn = 0x92,
    /// Build a closure by capturing upvalues (variable-length operand)
    MakeClosure = 0x93,

    // === Exception Handling (0xA0-0xAF) ===
    /// Begin try block (followed by 4-byte jump offset to catch)
    TryBegin = 0xA0,
    /// End try block (successful exit)
    TryEnd = 0xA1,
    /// Throw exception (top of stack)
    Throw = 0xA2,
    /// Mark that a finally block exists (followed by 4-byte IP of finally code)
    /// The VM stores this in the RecoveryFrame so Return/Throw can run cleanup.
    FinallyBegin = 0xA3,
    /// Signal end of finally block; resume the suspended continuation
    /// (normal return value or error re-propagation)
    FinallyEnd = 0xA4,
    /// Error propagation operator: equivalent to Rust’s `?`.
    /// Pops a value. If it is a `UserError`, re-raises it (propagating out of
    /// the current function). Otherwise pushes the value back unchanged.
    PropagateError = 0xA5,
    /// Assert runtime type (followed by 1-byte type ID)
    AssertType = 0xA6,
    /// Set Ori limit (followed by 8-byte limit in ms)
    SetOriLimit = 0xA7,
    /// Wrap top of stack in `ResultPayload::Ire(val)`
    MakeIre = 0xA8,
    /// Wrap top of stack in `ResultPayload::Ibi(val)`
    MakeIbi = 0xA9,
    /// Pop top of stack and push `Bool(true)` if `ResultPayload::Ire`, else `Bool(false)`
    IsIre = 0xAA,
    /// Pop top of stack and push `Bool(true)` if `ResultPayload::Ibi`, else `Bool(false)`
    IsIbi = 0xAB,
    /// Unwrap `ResultPayload::{Ire, Ibi}(inner)` -> `inner` (or pass through non-Result)
    UnwrapResult = 0xAC,

    // === Superinstructions (0xB0-0xBF) ===
    /// Fused `LoadLocal(slot: u16) + PushInt(imm: i64) + Add + StoreLocal(slot)`
    AddLocalInt = 0xB0,
    /// Fused `LoadLocal(slot: u16) + PushInt(imm: i64) + Sub`
    SubLocalInt = 0xB1,
    /// Fused `LoadLocal(slot: u16) + PushInt(imm: i64) + Lt + JumpIfFalse(target: u32)`
    LtLocalIntJumpIfFalse = 0xB2,
}

impl OpCode {
    /// Convert a byte to an OpCode.
    #[inline]
    pub const fn from_u8(byte: u8) -> Option<Self> {
        match byte {
            0x01 => Some(OpCode::Push),
            0x02 => Some(OpCode::Pop),
            0x03 => Some(OpCode::Dup),
            0x04 => Some(OpCode::Swap),
            0x05 => Some(OpCode::PushNull),
            0x06 => Some(OpCode::PushTrue),
            0x07 => Some(OpCode::PushFalse),
            0x08 => Some(OpCode::PushInt),
            0x09 => Some(OpCode::PushFloat),
            0x0A => Some(OpCode::PushStr),

            0x10 => Some(OpCode::Load8),
            0x11 => Some(OpCode::Load16),
            0x12 => Some(OpCode::Load32),
            0x13 => Some(OpCode::Load64),
            0x14 => Some(OpCode::Store8),
            0x15 => Some(OpCode::Store16),
            0x16 => Some(OpCode::Store32),
            0x17 => Some(OpCode::Store64),
            0x18 => Some(OpCode::LoadLocal),
            0x19 => Some(OpCode::StoreLocal),
            0x1A => Some(OpCode::LoadGlobal),
            0x1B => Some(OpCode::StoreGlobal),
            0x1C => Some(OpCode::Ref),
            0x1D => Some(OpCode::LoadUpvalue),
            0x1E => Some(OpCode::StoreUpvalue),
            0x1F => Some(OpCode::MoveLocal),

            0x20 => Some(OpCode::Add),
            0x21 => Some(OpCode::Sub),
            0x22 => Some(OpCode::Mul),
            0x23 => Some(OpCode::Div),
            0x24 => Some(OpCode::Mod),
            0x25 => Some(OpCode::Neg),
            0x26 => Some(OpCode::Pow),
            0x27 => Some(OpCode::Concat),

            0x30 => Some(OpCode::And),
            0x31 => Some(OpCode::Or),
            0x32 => Some(OpCode::Xor),
            0x33 => Some(OpCode::Not),
            0x34 => Some(OpCode::Shl),
            0x35 => Some(OpCode::Shr),
            0x36 => Some(OpCode::Sar),

            0x40 => Some(OpCode::Eq),
            0x41 => Some(OpCode::Ne),
            0x42 => Some(OpCode::Lt),
            0x43 => Some(OpCode::Le),
            0x44 => Some(OpCode::Gt),
            0x45 => Some(OpCode::Ge),

            0x50 => Some(OpCode::Jump),
            0x51 => Some(OpCode::JumpIfTrue),
            0x52 => Some(OpCode::JumpIfFalse),
            0x53 => Some(OpCode::Call),
            0x54 => Some(OpCode::Return),
            0x55 => Some(OpCode::Halt),
            0x56 => Some(OpCode::Yield),
            0x57 => Some(OpCode::TailCall),
            0x58 => Some(OpCode::Await),
            0x59 => Some(OpCode::MoveGlobal),
            0x5A => Some(OpCode::MoveUpvalue),
            0x5B => Some(OpCode::CallOduFast),
            0x5C => Some(OpCode::ParallelFor),
            0x5D => Some(OpCode::EpochBegin),
            0x5E => Some(OpCode::EpochEnd),
            0x5F => Some(OpCode::Alloc),

            0x60 => Some(OpCode::ToInt),
            0x61 => Some(OpCode::ToFloat),
            0x62 => Some(OpCode::ToString),
            0x63 => Some(OpCode::ToBool),

            0x70 => Some(OpCode::BuildList),
            0x71 => Some(OpCode::BuildMap),
            0x72 => Some(OpCode::GetIndex),
            0x73 => Some(OpCode::SetIndex),
            0x74 => Some(OpCode::Len),
            0x75 => Some(OpCode::Append),
            0x76 => Some(OpCode::PushList),
            0x77 => Some(OpCode::PushMap),
            0x78 => Some(OpCode::GetField),
            0x79 => Some(OpCode::SetField),
            0x7A => Some(OpCode::BuildSet),
            0x7B => Some(OpCode::SetAdd),
            0x7C => Some(OpCode::SetHas),
            0x7D => Some(OpCode::SetRemove),

            0x80 => Some(OpCode::Print),
            0x81 => Some(OpCode::PrintRaw),
            0x82 => Some(OpCode::Input),
            0x83 => Some(OpCode::Import),
            0x84 => Some(OpCode::DefineClass),

            0x90 => Some(OpCode::CallMethod),
            0x91 => Some(OpCode::CallOdu),
            0x92 => Some(OpCode::PushFn),
            0x93 => Some(OpCode::MakeClosure),

            0xA0 => Some(OpCode::TryBegin),
            0xA1 => Some(OpCode::TryEnd),
            0xA2 => Some(OpCode::Throw),
            0xA3 => Some(OpCode::FinallyBegin),
            0xA4 => Some(OpCode::FinallyEnd),
            0xA5 => Some(OpCode::PropagateError),
            0xA6 => Some(OpCode::AssertType),
            0xA7 => Some(OpCode::SetOriLimit),
            0xA8 => Some(OpCode::MakeIre),
            0xA9 => Some(OpCode::MakeIbi),
            0xAA => Some(OpCode::IsIre),
            0xAB => Some(OpCode::IsIbi),
            0xAC => Some(OpCode::UnwrapResult),
            0xB0 => Some(OpCode::AddLocalInt),
            0xB1 => Some(OpCode::SubLocalInt),
            0xB2 => Some(OpCode::LtLocalIntJumpIfFalse),

            _ => None,
        }
    }

    /// Convert OpCode to byte.
    #[inline]
    pub const fn to_u8(self) -> u8 {
        self as u8
    }

    /// Get the mnemonic for the OpCode.
    pub const fn mnemonic(self) -> &'static str {
        match self {
            OpCode::Push => "push",
            OpCode::Pop => "pop",
            OpCode::Dup => "dup",
            OpCode::Swap => "swap",
            OpCode::PushNull => "push_null",
            OpCode::PushTrue => "push_true",
            OpCode::PushFalse => "push_false",
            OpCode::PushInt => "push_int",
            OpCode::PushFloat => "push_float",
            OpCode::PushStr => "push_str",

            OpCode::Load8 => "load8",
            OpCode::Load16 => "load16",
            OpCode::Load32 => "load32",
            OpCode::Load64 => "load64",
            OpCode::Store8 => "store8",
            OpCode::Store16 => "store16",
            OpCode::Store32 => "store32",
            OpCode::Store64 => "store64",
            OpCode::LoadLocal => "load_local",
            OpCode::StoreLocal => "store_local",
            OpCode::LoadGlobal => "load_global",
            OpCode::StoreGlobal => "store_global",
            OpCode::Ref => "ref",
            OpCode::LoadUpvalue => "load_upvalue",
            OpCode::StoreUpvalue => "store_upvalue",
            OpCode::MoveLocal => "move_local",

            OpCode::Add => "add",
            OpCode::Sub => "sub",
            OpCode::Mul => "mul",
            OpCode::Div => "div",
            OpCode::Mod => "mod",
            OpCode::Neg => "neg",
            OpCode::Pow => "pow",
            OpCode::Concat => "concat",

            OpCode::And => "and",
            OpCode::Or => "or",
            OpCode::Xor => "xor",
            OpCode::Not => "not",
            OpCode::Shl => "shl",
            OpCode::Shr => "shr",
            OpCode::Sar => "sar",

            OpCode::Eq => "eq",
            OpCode::Ne => "ne",
            OpCode::Lt => "lt",
            OpCode::Le => "le",
            OpCode::Gt => "gt",
            OpCode::Ge => "ge",

            OpCode::Jump => "jump",
            OpCode::JumpIfTrue => "jump_if_true",
            OpCode::JumpIfFalse => "jump_if_false",
            OpCode::Call => "call",
            OpCode::Return => "return",
            OpCode::Halt => "halt",
            OpCode::Yield => "yield",
            OpCode::TailCall => "tail_call",
            OpCode::Await => "await",
            OpCode::MoveGlobal => "move_global",
            OpCode::MoveUpvalue => "move_upvalue",

            OpCode::ToInt => "to_int",
            OpCode::ToFloat => "to_float",
            OpCode::ToString => "to_string",
            OpCode::ToBool => "to_bool",

            OpCode::BuildList => "build_list",
            OpCode::BuildMap => "build_map",
            OpCode::GetIndex => "get_index",
            OpCode::SetIndex => "set_index",
            OpCode::Len => "len",
            OpCode::Append => "append",
            OpCode::PushList => "push_list",
            OpCode::PushMap => "push_map",
            OpCode::GetField => "get_field",
            OpCode::SetField => "set_field",
            OpCode::BuildSet => "build_set",
            OpCode::SetAdd => "set_add",
            OpCode::SetHas => "set_has",
            OpCode::SetRemove => "set_remove",

            OpCode::Print => "print",
            OpCode::PrintRaw => "print_raw",
            OpCode::Input => "input",
            OpCode::Import => "import",
            OpCode::DefineClass => "define_class",

            OpCode::CallMethod => "call_method",
            OpCode::CallOdu => "call_odu",
            OpCode::PushFn => "push_fn",
            OpCode::MakeClosure => "make_closure",

            OpCode::TryBegin => "try_begin",
            OpCode::TryEnd => "try_end",
            OpCode::Throw => "throw",
            OpCode::FinallyBegin => "finally_begin",
            OpCode::FinallyEnd => "finally_end",
            OpCode::PropagateError => "propagate_error",
            OpCode::AssertType => "assert_type",
            OpCode::CallOduFast => "call_odu_fast",
            OpCode::ParallelFor => "parallel_for",
            OpCode::EpochBegin => "epoch_begin",
            OpCode::EpochEnd => "epoch_end",
            OpCode::Alloc => "alloc",
            OpCode::SetOriLimit => "set_ori_limit",
            OpCode::MakeIre => "make_ire",
            OpCode::MakeIbi => "make_ibi",
            OpCode::IsIre => "is_ire",
            OpCode::IsIbi => "is_ibi",
            OpCode::UnwrapResult => "unwrap_result",
            OpCode::AddLocalInt => "add_local_int",
            OpCode::SubLocalInt => "sub_local_int",
            OpCode::LtLocalIntJumpIfFalse => "lt_local_int_jump_if_false",
        }
    }

    /// Get the number of operand bytes under a specific target profile.
    ///
    /// Returns `None` if the opcode is unsupported under that profile.
    pub const fn operand_bytes_for_profile(self, profile: TargetProfile) -> Option<usize> {
        match profile {
            TargetProfile::Native64 => self.operand_bytes(),
            TargetProfile::Embedded32 => match self {
                // Zero-operand instructions supported on embedded
                OpCode::Pop
                | OpCode::Dup
                | OpCode::PushNull
                | OpCode::PushTrue
                | OpCode::PushFalse
                | OpCode::Add
                | OpCode::Sub
                | OpCode::Mul
                | OpCode::Div
                | OpCode::Mod
                | OpCode::Neg
                | OpCode::Eq
                | OpCode::Ne
                | OpCode::Lt
                | OpCode::Le
                | OpCode::Gt
                | OpCode::Ge
                | OpCode::Not
                | OpCode::Return
                | OpCode::Halt
                | OpCode::Load32
                | OpCode::Store32
                | OpCode::Load8
                | OpCode::Load16
                | OpCode::Store8
                | OpCode::Store16
                | OpCode::Print
                | OpCode::PrintRaw
                | OpCode::EpochBegin
                | OpCode::EpochEnd
                | OpCode::GetIndex
                | OpCode::SetIndex
                | OpCode::Len => Some(0),

                // 1-byte operands on embedded (e.g. 1-byte local index or fixed-array element count)
                OpCode::LoadLocal | OpCode::StoreLocal | OpCode::BuildList => Some(1),

                // 2-byte operands on embedded (jump offsets, string indices)
                OpCode::Jump | OpCode::JumpIfTrue | OpCode::JumpIfFalse | OpCode::PushStr => {
                    Some(2)
                }

                // 3-byte operand for Call: 2-byte target address + 1-byte arg count
                OpCode::Call => Some(3),

                // 4-byte operands on embedded (i32/f32 literals, 32-bit addresses, 4-byte yield hint)
                OpCode::PushInt | OpCode::PushFloat | OpCode::Ref | OpCode::Yield => Some(4),

                // All other opcodes are NOT supported on embedded profile (fail closed)
                _ => None,
            },
        }
    }

    /// Check if the opcode is supported under a target profile
    pub const fn is_supported_on(self, profile: TargetProfile) -> bool {
        match profile {
            TargetProfile::Native64 => true,
            TargetProfile::Embedded32 => self.operand_bytes_for_profile(profile).is_some(),
        }
    }

    /// Get the number of operand bytes.
    pub const fn operand_bytes(self) -> Option<usize> {
        match self {
            OpCode::Pop
            | OpCode::Dup
            | OpCode::Swap
            | OpCode::PushNull
            | OpCode::PushTrue
            | OpCode::PushFalse
            | OpCode::PushList
            | OpCode::PushMap
            | OpCode::Load8
            | OpCode::Load16
            | OpCode::Load32
            | OpCode::Load64
            | OpCode::Store8
            | OpCode::Store16
            | OpCode::Store32
            | OpCode::Store64
            | OpCode::Add
            | OpCode::Concat
            | OpCode::Sub
            | OpCode::Mul
            | OpCode::Div
            | OpCode::Mod
            | OpCode::Neg
            | OpCode::Pow
            | OpCode::And
            | OpCode::Or
            | OpCode::Xor
            | OpCode::Not
            | OpCode::Shl
            | OpCode::Shr
            | OpCode::Sar
            | OpCode::Eq
            | OpCode::Ne
            | OpCode::Lt
            | OpCode::Le
            | OpCode::Gt
            | OpCode::Ge
            | OpCode::Return
            | OpCode::Halt
            | OpCode::ToInt
            | OpCode::ToFloat
            | OpCode::ToString
            | OpCode::ToBool
            | OpCode::GetIndex
            | OpCode::SetIndex
            | OpCode::Len
            | OpCode::Append
            | OpCode::Print
            | OpCode::PrintRaw
            | OpCode::TryEnd
            | OpCode::Throw
            | OpCode::FinallyEnd
            | OpCode::PropagateError
            | OpCode::Input
            | OpCode::Yield
            | OpCode::Await
            | OpCode::ParallelFor
            | OpCode::SetAdd
            | OpCode::SetHas
            | OpCode::SetRemove
            | OpCode::EpochBegin
            | OpCode::EpochEnd
            | OpCode::Alloc
            | OpCode::MakeIre
            | OpCode::MakeIbi
            | OpCode::IsIre
            | OpCode::IsIbi
            | OpCode::UnwrapResult => Some(0),

            // Fixed length operands
            OpCode::Push
            | OpCode::Jump
            | OpCode::JumpIfTrue
            | OpCode::JumpIfFalse
            | OpCode::TryBegin
            | OpCode::FinallyBegin
            | OpCode::Ref => Some(4),
            OpCode::PushInt | OpCode::PushFloat => Some(8),
            OpCode::BuildList
            | OpCode::BuildMap
            | OpCode::BuildSet
            | OpCode::Call
            | OpCode::TailCall
            | OpCode::AssertType => Some(1),
            OpCode::LoadLocal
            | OpCode::StoreLocal
            | OpCode::MoveLocal
            | OpCode::LoadGlobal
            | OpCode::StoreGlobal
            | OpCode::MoveGlobal
            | OpCode::MoveUpvalue
            | OpCode::LoadUpvalue
            | OpCode::StoreUpvalue
            | OpCode::PushStr
            | OpCode::Import
            | OpCode::GetField
            | OpCode::SetField => Some(2),
            OpCode::CallMethod => Some(3),
            OpCode::CallOdu | OpCode::CallOduFast => Some(4),
            OpCode::PushFn | OpCode::SetOriLimit => Some(8),
            OpCode::AddLocalInt | OpCode::SubLocalInt => Some(10),
            OpCode::LtLocalIntJumpIfFalse => Some(14),

            // Variable length operands
            OpCode::DefineClass | OpCode::MakeClosure => None,
        }
    }

    /// Get the stack effect.
    pub const fn stack_effect(self) -> Option<(usize, usize)> {
        match self {
            // Stack operations
            OpCode::Push => Some((0, 1)),
            OpCode::Pop => Some((1, 0)),
            OpCode::Dup => Some((1, 2)),
            OpCode::Swap => Some((2, 2)),
            OpCode::PushNull
            | OpCode::PushTrue
            | OpCode::PushFalse
            | OpCode::PushInt
            | OpCode::PushFloat
            | OpCode::PushStr
            | OpCode::PushList
            | OpCode::PushMap
            | OpCode::PushFn => Some((0, 1)),

            // Memory operations
            OpCode::Load8 | OpCode::Load16 | OpCode::Load32 | OpCode::Load64 => Some((1, 1)), // [addr] -> [value]

            OpCode::LoadLocal
            | OpCode::MoveLocal
            | OpCode::LoadGlobal
            | OpCode::MoveGlobal
            | OpCode::LoadUpvalue
            | OpCode::MoveUpvalue => Some((0, 1)), // Locals/Globals/Upvalues load from env, not stack addr

            OpCode::Ref => Some((0, 1)), // Pushes address

            OpCode::Store8 | OpCode::Store16 | OpCode::Store32 | OpCode::Store64 => Some((2, 0)), // [addr, val] -> []
            OpCode::StoreLocal | OpCode::StoreGlobal | OpCode::StoreUpvalue => Some((1, 0)), // [val] -> [] (index in operand)

            // Arithmetic
            OpCode::Add
            | OpCode::Sub
            | OpCode::Mul
            | OpCode::Div
            | OpCode::Mod
            | OpCode::And
            | OpCode::Or
            | OpCode::Xor
            | OpCode::Shl
            | OpCode::Shr
            | OpCode::Sar
            | OpCode::Eq
            | OpCode::Ne
            | OpCode::Lt
            | OpCode::Le
            | OpCode::Gt
            | OpCode::Ge => Some((2, 1)),
            OpCode::Concat => Some((2, 1)),

            OpCode::Neg | OpCode::Not => Some((1, 1)),
            OpCode::Pow => Some((2, 1)),

            // Control flow
            OpCode::Jump => Some((0, 0)),
            OpCode::JumpIfTrue | OpCode::JumpIfFalse => Some((1, 0)),
            OpCode::Call | OpCode::TailCall | OpCode::CallMethod | OpCode::CallOdu => Some((0, 0)),
            OpCode::Return | OpCode::Halt => Some((0, 0)),
            OpCode::Yield => Some((0, 0)),
            OpCode::Await => Some((1, 1)),
            // Type conversions
            OpCode::ToInt | OpCode::ToFloat | OpCode::ToString | OpCode::ToBool => Some((1, 1)),

            // Collections
            OpCode::GetIndex => Some((2, 1)), // [col, idx] -> [val]
            OpCode::SetIndex => Some((3, 0)), // [col, idx, val] -> []
            OpCode::GetField => Some((1, 1)), // [obj] -> [val]
            OpCode::SetField => Some((2, 1)), // [obj, val] -> [obj] (for chaining)
            OpCode::Len => Some((1, 1)),      // [val] -> [int]
            OpCode::Append => Some((2, 1)),   // [list, val] -> [list]

            OpCode::SetAdd => Some((2, 1)),    // [set, val] -> [set]
            OpCode::SetHas => Some((2, 1)),    // [set, val] -> [bool]
            OpCode::SetRemove => Some((2, 1)), // [set, val] -> [set]

            OpCode::BuildList | OpCode::BuildMap | OpCode::BuildSet => None, // Variable input

            // IO
            OpCode::Print | OpCode::PrintRaw => Some((1, 0)),
            OpCode::Input => Some((0, 1)),
            OpCode::MakeClosure => Some((1, 1)),
            OpCode::Import => Some((0, 1)),
            OpCode::DefineClass => Some((0, 0)), // Side effects or dynamic.

            // Exception Handling
            OpCode::TryBegin => Some((0, 0)), // Pushes internal frame, no value stack effect
            OpCode::TryEnd => Some((0, 0)),   // Pops internal frame
            OpCode::Throw => Some((1, 0)),    // [err] -> [] (unwinds)
            OpCode::FinallyBegin => Some((0, 0)), // Registers finally IP in recovery frame
            OpCode::FinallyEnd => Some((0, 0)), // Resume continuation; no net stack effect
            OpCode::PropagateError => Some((1, 1)), // [val] -> [val] on Ire, unwind on Ibi
            OpCode::CallOduFast => Some((0, 0)),
            // ParallelFor pops iterable and closure, pushes list of results
            OpCode::ParallelFor => Some((2, 1)),
            OpCode::EpochBegin => Some((1, 0)), // Pops name from stack
            OpCode::EpochEnd => Some((0, 0)),
            OpCode::Alloc => Some((1, 1)),       // [val] -> [ptr]
            OpCode::AssertType => Some((1, 1)),  // [val] -> [val] (validation only)
            OpCode::SetOriLimit => Some((0, 0)), // Modifies VM state
            OpCode::MakeIre | OpCode::MakeIbi => Some((1, 1)),
            OpCode::IsIre | OpCode::IsIbi => Some((1, 1)),
            OpCode::UnwrapResult => Some((1, 1)),
            OpCode::AddLocalInt => Some((0, 0)),
            OpCode::SubLocalInt => Some((0, 1)),
            OpCode::LtLocalIntJumpIfFalse => Some((0, 0)),
        }
    }

    /// Get the stack effect description.
    pub const fn stack_effect_description(self) -> &'static str {
        match self {
            OpCode::Load8 | OpCode::Load16 | OpCode::Load32 | OpCode::Load64 => "[addr] → [value]",
            OpCode::Store8 | OpCode::Store16 | OpCode::Store32 | OpCode::Store64 => {
                "[addr, value] → []"
            }
            OpCode::Add => "[a, b] → [a+b]",
            OpCode::Concat => "[lhs, rhs] → [lhs++rhs]",
            _ => "Refer to stack_effect() values",
        }
    }
}

impl core::fmt::Display for OpCode {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.mnemonic())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opcode_size_is_one_byte() {
        assert_eq!(core::mem::size_of::<OpCode>(), 1);
    }

    #[test]
    fn opcode_roundtrip_all_valid() {
        for byte in 0u8..=255 {
            if let Some(op) = OpCode::from_u8(byte) {
                assert_eq!(
                    op.to_u8(),
                    byte,
                    "Roundtrip failed for opcode {}",
                    op.mnemonic()
                );
            }
        }
    }

    #[test]
    fn critical_opcodes_have_stable_values() {
        // These values are part of the binary format and must never change
        assert_eq!(OpCode::Push as u8, 0x01);
        assert_eq!(OpCode::Pop as u8, 0x02);
        assert_eq!(OpCode::Load8 as u8, 0x10);
        assert_eq!(OpCode::Store8 as u8, 0x14);
        assert_eq!(OpCode::Add as u8, 0x20);
        assert_eq!(OpCode::Concat as u8, 0x27);
        assert_eq!(OpCode::Jump as u8, 0x50);
        assert_eq!(OpCode::Call as u8, 0x53);
        assert_eq!(OpCode::Return as u8, 0x54);
        assert_eq!(OpCode::Halt as u8, 0x55);
    }

    #[test]
    fn invalid_bytes_return_none() {
        assert_eq!(OpCode::from_u8(0x00), None);
        assert_eq!(OpCode::from_u8(0xFF), None);
        assert_eq!(OpCode::from_u8(0x0B), None);
    }

    #[test]
    fn mnemonic_is_lowercase() {
        assert_eq!(OpCode::Push.mnemonic(), "push");
        assert_eq!(OpCode::JumpIfFalse.mnemonic(), "jump_if_false");
    }
}
