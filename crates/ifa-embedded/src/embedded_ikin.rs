//! # Embedded Ikin - The Flash Nuts
//!
//! `Ikin` adapted for `no_std` / `no_alloc`.
//! Stores immutable string literals in a contiguous Flash byte slice so MCUs can
//! push and print strings with zero RAM allocation.
//!
//! "The Immutable Words are carved in stone (Flash), not written in sand (RAM)."

use crate::EmbeddedError;
use core::str;
use ifa_bytecode::embedded::{EMBEDDED_HEADER_LEN, EMBEDDED_MAGIC, EMBEDDED_VERSION};

/// The Flash Nuts - Code-Space Constant Pool
#[derive(Debug, Clone, Copy)]
pub struct EmbeddedIkin<'a> {
    /// Either:
    /// - Raw Pascal entries `[len_0: u8, bytes_0..., len_1: u8, bytes_1...]` when `offsets` is `Some`, or
    /// - Self-contained Flash blob `[count: u16 LE][offset_0: u16 LE, ...][len_0: u8, bytes_0...]`
    ///   when `offsets` is `None`.
    table: &'a [u8],

    /// Optional external offset table (`u16` offsets into `table`).
    /// When `None`, `table` carries its own little-endian `[u16 count, u16 offsets..., data]` header.
    offsets: Option<&'a [u16]>,
}

impl<'a> EmbeddedIkin<'a> {
    /// Empty Flash string pool.
    pub const fn empty() -> Self {
        EmbeddedIkin {
            table: &[],
            offsets: Some(&[]),
        }
    }

    /// Create wrapper around pre-flashed data (with optional external offset slice).
    pub fn new(table: &'a [u8], offsets: Option<&'a [u16]>) -> Self {
        EmbeddedIkin { table, offsets }
    }

    /// Parse and validate a self-contained Flash `Ikin` blob emitted by `EmbeddedCodegen`:
    /// `[count: u16 LE][offset_0: u16 LE, ...][len_0: u8, bytes_0...]`
    pub fn from_blob(blob: &'a [u8]) -> Result<Self, EmbeddedError> {
        if blob.is_empty() {
            return Ok(Self::empty());
        }
        if blob.len() < 2 {
            return Err(EmbeddedError::InvalidBytecode);
        }
        let count = u16::from_le_bytes([blob[0], blob[1]]) as usize;
        let data_start = 2usize
            .checked_add(count.checked_mul(2).ok_or(EmbeddedError::InvalidBytecode)?)
            .ok_or(EmbeddedError::InvalidBytecode)?;
        if blob.len() < data_start {
            return Err(EmbeddedError::InvalidBytecode);
        }
        Ok(EmbeddedIkin {
            table: blob,
            offsets: None,
        })
    }

    /// Number of strings in this pool.
    pub fn len(&self) -> usize {
        if let Some(offsets) = self.offsets {
            offsets.len()
        } else if self.table.len() >= 2 {
            u16::from_le_bytes([self.table[0], self.table[1]]) as usize
        } else {
            0
        }
    }

    /// True when the pool contains zero strings.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Consult (Read) a string from Flash in O(1) without heap allocation.
    pub fn consult(&self, index: usize) -> Result<&'a str, EmbeddedError> {
        let (start, len) = if let Some(offsets) = self.offsets {
            if index >= offsets.len() {
                return Err(EmbeddedError::MemoryOutOfBounds);
            }
            let entry_pos = offsets[index] as usize;
            if entry_pos >= self.table.len() {
                return Err(EmbeddedError::MemoryOutOfBounds);
            }
            let len = self.table[entry_pos] as usize;
            (entry_pos + 1, len)
        } else {
            if self.table.len() < 2 {
                return Err(EmbeddedError::MemoryOutOfBounds);
            }
            let count = u16::from_le_bytes([self.table[0], self.table[1]]) as usize;
            if index >= count {
                return Err(EmbeddedError::MemoryOutOfBounds);
            }
            let data_start = 2 + count * 2;
            let off_pos = 2 + index * 2;
            if data_start > self.table.len() || off_pos + 2 > self.table.len() {
                return Err(EmbeddedError::InvalidBytecode);
            }
            let rel_offset =
                u16::from_le_bytes([self.table[off_pos], self.table[off_pos + 1]]) as usize;
            let entry_pos = data_start
                .checked_add(rel_offset)
                .ok_or(EmbeddedError::MemoryOutOfBounds)?;
            if entry_pos >= self.table.len() {
                return Err(EmbeddedError::MemoryOutOfBounds);
            }
            let len = self.table[entry_pos] as usize;
            (entry_pos + 1, len)
        };

        if start
            .checked_add(len)
            .map_or(true, |end| end > self.table.len())
        {
            return Err(EmbeddedError::MemoryOutOfBounds);
        }

        str::from_utf8(&self.table[start..start + len]).map_err(|_| EmbeddedError::InvalidBytecode)
    }
}

/// Parsed standalone embedded `.bin` image (`IFAE` header + `Ikin` pool + 32-bit code).
#[derive(Debug, Clone, Copy)]
pub struct EmbeddedImage<'a> {
    /// Whether the input carried an explicit `IFAE` container header.
    pub has_header: bool,
    /// Flash string constant pool sliced directly from the image.
    pub ikin: EmbeddedIkin<'a>,
    /// 32-bit instruction stream slice.
    pub code: &'a [u8],
}

impl<'a> EmbeddedImage<'a> {
    /// Parse an `IFAE` binary container, or treat raw headerless bytes as a pure instruction slice.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, EmbeddedError> {
        if bytes.len() >= 4 && bytes[0..4] == EMBEDDED_MAGIC {
            if bytes.len() < EMBEDDED_HEADER_LEN {
                return Err(EmbeddedError::InvalidBytecode);
            }
            let version = bytes[4];
            if version != EMBEDDED_VERSION {
                return Err(EmbeddedError::InvalidBytecode);
            }
            let ikin_len = u16::from_le_bytes([bytes[6], bytes[7]]) as usize;
            let code_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;

            let ikin_end = EMBEDDED_HEADER_LEN
                .checked_add(ikin_len)
                .ok_or(EmbeddedError::InvalidBytecode)?;
            let code_end = ikin_end
                .checked_add(code_len)
                .ok_or(EmbeddedError::InvalidBytecode)?;
            if code_end > bytes.len() {
                return Err(EmbeddedError::InvalidBytecode);
            }

            let ikin = EmbeddedIkin::from_blob(&bytes[EMBEDDED_HEADER_LEN..ikin_end])?;
            let code = &bytes[ikin_end..code_end];
            Ok(EmbeddedImage {
                has_header: true,
                ikin,
                code,
            })
        } else {
            Ok(EmbeddedImage {
                has_header: false,
                ikin: EmbeddedIkin::empty(),
                code: bytes,
            })
        }
    }
}
