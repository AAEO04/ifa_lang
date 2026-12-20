//! # Bytecode Module
//!
//! OpCode definitions and .ifab bytecode format for Ifá-Lang VM.

use crate::IfaValue;
use crate::error::{IfaError, IfaResult};

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

#[cfg(all(feature = "alloc", not(feature = "std")))]
use alloc::{format, string::String, string::ToString, vec::Vec};
#[cfg(feature = "std")]
use std::io::{Cursor, Read, Write};
#[cfg(feature = "std")]
use std::{string::String, string::ToString, vec::Vec};

/// Memory pool sizing
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub enum OponSize {
    Kekere,
    #[default]
    Arinrin,
    Nla,
    Ailopin,
}

impl OponSize {
    pub fn limits(&self) -> (Option<usize>, Option<usize>) {
        match self {
            OponSize::Kekere => (Some(256), Some(64)),
            OponSize::Arinrin => (Some(4096), Some(512)),
            OponSize::Nla => (Some(65536), Some(4096)),
            OponSize::Ailopin => (None, None),
        }
    }

    pub fn from_u8(val: u8) -> Self {
        match val {
            0 => OponSize::Kekere,
            1 => OponSize::Arinrin,
            2 => OponSize::Nla,
            _ => OponSize::Ailopin,
        }
    }

    pub fn to_u8(self) -> u8 {
        match self {
            OponSize::Kekere => 0,
            OponSize::Arinrin => 1,
            OponSize::Nla => 2,
            OponSize::Ailopin => 3,
        }
    }

    /// GC collection policy for this memory tier.
    /// Returns (check_interval_ticks, suspect_threshold).
    #[inline(always)]
    pub const fn gc_policy(&self) -> (u64, usize) {
        match self {
            OponSize::Kekere => (128, 8),
            OponSize::Arinrin => (512, 32),
            OponSize::Nla => (2048, 128),
            OponSize::Ailopin => (4096, 256),
        }
    }

    #[inline(always)]
    pub const fn gc_mask(&self) -> usize {
        match self {
            OponSize::Kekere => 127,
            OponSize::Arinrin => 511,
            OponSize::Nla => 2047,
            OponSize::Ailopin => 4095,
        }
    }
}

/// Debug symbol entry mapping a stack slot within a function to its source variable name.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct LocalSymbol {
    /// Entry IP of the enclosing function (`0` for top-level script).
    pub fn_start_ip: u32,
    /// Instruction offset where the binding becomes live (inclusive).
    pub start_offset: u32,
    /// Instruction offset where the binding goes out of scope (exclusive).
    pub end_offset: u32,
    /// Frame-relative stack slot index (`base_ptr + slot`).
    pub slot: u16,
    /// Source variable name.
    pub name: String,
}

/// Debug symbol entry mapping a captured closure upvalue slot to its source variable name.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct UpvalueSymbol {
    /// Entry IP of the closure function.
    pub fn_start_ip: u32,
    /// Index in `ClosureData::env` (`0..capture_count`).
    pub index: u16,
    /// Source variable name.
    pub name: String,
}

/// Bytecode chunk - a compiled unit of code
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct Bytecode {
    /// Raw bytecode bytes
    pub code: Vec<u8>,
    /// Constant pool (unified).
    /// Private to preserve the `Send + Sync` invariant: only primitive/string
    /// values may be added via `add_constant` or deserialized via `from_bytes`.
    constants: Vec<IfaValue>,
    /// Legacy string pool (kept for backward compat, populated from constants)
    pub strings: Vec<String>,
    /// Exported symbol names (module exports)
    pub exports: Vec<String>,
    /// Bytecode format version
    pub version: u16,
    /// Source file name (for debugging)
    pub source_name: String,
    /// Line number mapping (offset -> line)
    pub lines: Vec<(usize, u32)>,
    /// Debug local variable symbol table
    #[cfg_attr(feature = "serde", serde(default))]
    pub local_symbols: Vec<LocalSymbol>,
    /// Debug closure upvalue symbol table
    #[cfg_attr(feature = "serde", serde(default))]
    pub upvalue_symbols: Vec<UpvalueSymbol>,
    /// Entry point offset
    pub entry_point: usize,
    /// Opon (Memory) configuration directive
    pub opon_size: OponSize,
    /// Runtime Èèwọ̀ taboo pairs `(source_domain_id, target_domain_id)`
    #[cfg_attr(feature = "serde", serde(default))]
    pub taboos: Vec<(u8, u8)>,
    /// Start IPs of pure `ìrántí` (memoized) functions
    #[cfg_attr(feature = "serde", serde(default))]
    pub memo_fns: Vec<u32>,
    /// Function frame spans `(start_ip, end_ip, frame_size)` for static slot validation.
    #[cfg_attr(feature = "serde", serde(default))]
    pub fn_frames: Vec<ifa_bytecode::FnFrameSpan>,
    /// Optional SHA-256 hash of the `.ifa` source file that produced this bytecode.
    #[cfg_attr(feature = "serde", serde(default))]
    pub source_hash: Option<[u8; 32]>,
    /// Optional `IfaVM` / compiler package version pin (e.g. "1.3.1").
    #[cfg_attr(feature = "serde", serde(default))]
    pub vm_version: Option<String>,
}

// SAFETY: Bytecode constants only contain primitives and strings (no IfaGc cycles).
// It is safely shared across actor threads.
unsafe impl Send for Bytecode {}
unsafe impl Sync for Bytecode {}

impl Bytecode {
    /// Create new empty bytecode
    pub fn new(source_name: &str) -> Self {
        Bytecode {
            code: Vec::new(),
            constants: Vec::new(),
            strings: Vec::new(),
            exports: Vec::new(),
            version: ifa_bytecode::format::VERSION,
            source_name: source_name.to_string(),
            lines: Vec::new(),
            local_symbols: Vec::new(),
            upvalue_symbols: Vec::new(),
            entry_point: 0,
            opon_size: OponSize::default(),
            taboos: Vec::new(),
            memo_fns: Vec::new(),
            fn_frames: Vec::new(),
            source_hash: None,
            vm_version: None,
        }
    }

    /// Read-only slice of the constant pool.
    pub fn constants(&self) -> &[IfaValue] {
        &self.constants
    }

    /// Add a constant to the pool and return its index.
    ///
    /// Enforces the `Send + Sync` safety invariant of `Bytecode`: only primitive
    /// and string literals (never `IfaGc`-backed values) may enter the pool.
    pub fn add_constant(&mut self, val: IfaValue) -> u32 {
        assert!(
            matches!(
                val,
                IfaValue::Null
                    | IfaValue::Bool(_)
                    | IfaValue::Int(_)
                    | IfaValue::Float(_)
                    | IfaValue::Str(_)
            ),
            "Bytecode constant pool cannot hold non-Send/GC values"
        );
        let idx = self.constants.len() as u32;
        self.constants.push(val);
        idx
    }

    /// Compute a stable, toolchain-independent 64-bit FNV-1a hash of the compiled bytecode.
    pub fn hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in &self.to_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    }

    /// Serialize to .ifab binary format
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut output = Vec::new();
        let mut constant_bytes = Vec::new();
        let mut strings = self.strings.clone();
        let mut index_map: std::collections::HashMap<String, u16> =
            std::collections::HashMap::new();
        for (i, s) in strings.iter().enumerate() {
            index_map.insert(s.clone(), i as u16);
        }
        for constant in &self.constants {
            if let IfaValue::Str(s) = constant {
                let string_value = s.to_string();
                index_map.entry(string_value.clone()).or_insert_with(|| {
                    strings.push(string_value);
                    (strings.len() - 1) as u16
                });
            }
        }
        for name in &self.exports {
            if !index_map.contains_key(name) {
                strings.push(name.clone());
                index_map.insert(name.clone(), (strings.len() - 1) as u16);
            }
        }
        let export_indices: Vec<u16> = self
            .exports
            .iter()
            .filter_map(|n| index_map.get(n).copied())
            .collect();

        // First, write the string pool count so the deserializer knows how many
        // strings belong to the pool vs. general constants.
        let string_count = strings.len() as u32;
        constant_bytes.extend_from_slice(&string_count.to_le_bytes());
        let export_count = export_indices.len() as u32;
        constant_bytes.extend_from_slice(&export_count.to_le_bytes());
        for idx in &export_indices {
            constant_bytes.extend_from_slice(&idx.to_le_bytes());
        }

        // Write the string pool entries first (these are indexed by u16 in bytecode)
        for s in &strings {
            constant_bytes.push(0x04); // Str tag
            let bytes = s.as_bytes();
            constant_bytes.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            constant_bytes.extend_from_slice(bytes);
        }

        // Then write the general constants
        let _ = self.write_constants(&mut constant_bytes);

        // Write header
        let header = ifa_bytecode::format::BytecodeHeader {
            magic: ifa_bytecode::format::MAGIC,
            version: self.version,
            instruction_size: self.code.len() as u32,
            constant_size: constant_bytes.len() as u32,
            opon_size: self.opon_size.to_u8(),
        };
        output.extend_from_slice(&header.to_bytes());
        output.extend_from_slice(&self.code);
        output.extend_from_slice(&constant_bytes);

        // Append source name & lines metadata
        let source_bytes = self.source_name.as_bytes();
        output.extend_from_slice(&(source_bytes.len() as u32).to_le_bytes());
        output.extend_from_slice(source_bytes);

        let line_count = self.lines.len() as u32;
        output.extend_from_slice(&line_count.to_le_bytes());
        for (offset, line) in &self.lines {
            output.extend_from_slice(&(*offset as u32).to_le_bytes());
            output.extend_from_slice(&line.to_le_bytes());
        }

        let sym_count = self.local_symbols.len() as u32;
        output.extend_from_slice(&sym_count.to_le_bytes());
        for sym in &self.local_symbols {
            output.extend_from_slice(&sym.fn_start_ip.to_le_bytes());
            output.extend_from_slice(&sym.start_offset.to_le_bytes());
            output.extend_from_slice(&sym.end_offset.to_le_bytes());
            output.extend_from_slice(&sym.slot.to_le_bytes());
            let name_bytes = sym.name.as_bytes();
            output.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            output.extend_from_slice(name_bytes);
        }

        let up_count = self.upvalue_symbols.len() as u32;
        output.extend_from_slice(&up_count.to_le_bytes());
        for up in &self.upvalue_symbols {
            output.extend_from_slice(&up.fn_start_ip.to_le_bytes());
            output.extend_from_slice(&up.index.to_le_bytes());
            let name_bytes = up.name.as_bytes();
            output.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            output.extend_from_slice(name_bytes);
        }

        let frame_count = self.fn_frames.len() as u32;
        output.extend_from_slice(&frame_count.to_le_bytes());
        for frame in &self.fn_frames {
            output.extend_from_slice(&frame.start_ip.to_le_bytes());
            output.extend_from_slice(&frame.end_ip.to_le_bytes());
            output.extend_from_slice(&frame.frame_size.to_le_bytes());
        }

        if self.source_hash.is_some() || self.vm_version.is_some() {
            output.extend_from_slice(b"IFAM");
            match self.source_hash {
                Some(h) => {
                    output.push(1);
                    output.extend_from_slice(&h);
                }
                None => output.push(0),
            }
            let ver_bytes = self.vm_version.as_deref().unwrap_or_default().as_bytes();
            output.extend_from_slice(&(ver_bytes.len() as u16).to_le_bytes());
            output.extend_from_slice(ver_bytes);
        }

        output
    }

    /// Deserialize from .ifab binary format
    pub fn from_bytes(bytes: &[u8]) -> IfaResult<Self> {
        use ifa_bytecode::format::BytecodeHeader;

        const MAX_BYTECODE_SIZE: usize = 64 * 1024 * 1024; // 64 MB limit
        if bytes.len() > MAX_BYTECODE_SIZE {
            return Err(IfaError::Custom(format!(
                "Bytecode size exceeds limit of {} bytes",
                MAX_BYTECODE_SIZE
            )));
        }

        let header = BytecodeHeader::from_bytes(bytes)
            .map_err(|_| IfaError::Custom("Invalid bytecode header".to_string()))?;

        let instructions_start: usize = 15;
        let instruction_size = header.instruction_size as usize;
        let constant_size = header.constant_size as usize;

        let instructions_end = instructions_start
            .checked_add(instruction_size)
            .ok_or_else(|| IfaError::Custom("Instruction size overflow".to_string()))?;

        let constants_start = instructions_end;
        let constants_end = constants_start
            .checked_add(constant_size)
            .ok_or_else(|| IfaError::Custom("Constant size overflow".to_string()))?;

        if bytes.len() < constants_end {
            return Err(IfaError::Custom("Bytecode file too short".to_string()));
        }

        let code = bytes[instructions_start..instructions_end].to_vec();
        let mut constants_reader = Cursor::new(&bytes[constants_start..constants_end]);

        // Read the string pool count
        let mut count_bytes = [0u8; 4];
        constants_reader
            .read_exact(&mut count_bytes)
            .map_err(|e| IfaError::Custom(format!("Failed to read string pool count: {}", e)))?;
        let string_count = u32::from_le_bytes(count_bytes) as usize;

        if string_count > 65536 {
            return Err(IfaError::Custom(
                "String pool count exceeds limit".to_string(),
            ));
        }

        let mut export_indices: Vec<u16> = Vec::new();
        if header.version >= 2 {
            let mut export_bytes = [0u8; 4];
            constants_reader
                .read_exact(&mut export_bytes)
                .map_err(|e| IfaError::Custom(format!("Failed to read export count: {}", e)))?;
            let export_count = u32::from_le_bytes(export_bytes) as usize;
            if export_count > 65536 {
                return Err(IfaError::Custom("Export count exceeds limit".to_string()));
            }
            for _ in 0..export_count {
                let mut idx_b = [0u8; 2];
                constants_reader
                    .read_exact(&mut idx_b)
                    .map_err(|e| IfaError::Custom(format!("{}", e)))?;
                export_indices.push(u16::from_le_bytes(idx_b));
            }
        }

        // Read string pool entries first (preserving their indices)
        let mut strings = Vec::with_capacity(string_count);
        for _ in 0..string_count {
            let mut tag = [0u8; 1];
            constants_reader
                .read_exact(&mut tag)
                .map_err(|e| IfaError::Custom(format!("Failed to read string tag: {}", e)))?;
            if tag[0] != 0x04 {
                return Err(IfaError::Custom(format!(
                    "Expected string tag 0x04, got 0x{:02x}",
                    tag[0]
                )));
            }
            let mut len_b = [0u8; 4];
            constants_reader
                .read_exact(&mut len_b)
                .map_err(|e| IfaError::Custom(format!("{}", e)))?;
            let str_len = u32::from_le_bytes(len_b) as usize;
            if str_len > 1_048_576 {
                return Err(IfaError::Custom("String in pool too large".to_string()));
            }
            let mut str_bytes = vec![0u8; str_len];
            constants_reader
                .read_exact(&mut str_bytes)
                .map_err(|e| IfaError::Custom(format!("{}", e)))?;
            let s = String::from_utf8(str_bytes).map_err(|e| IfaError::Custom(format!("{}", e)))?;
            strings.push(s);
        }

        // Read remaining general constants
        let constants = Self::read_constants(&mut constants_reader)?;

        let exports: Vec<String> = export_indices
            .iter()
            .filter_map(|i| strings.get(*i as usize).cloned())
            .collect();

        let mut source_name = "unknown.ifab".to_string();
        let mut lines = Vec::new();
        let mut local_symbols = Vec::new();
        let mut upvalue_symbols = Vec::new();
        let mut fn_frames = Vec::new();
        let mut source_hash = None;
        let mut vm_version = None;

        if bytes.len() >= constants_end + 4 {
            let mut offset = constants_end;
            let source_len = u32::from_le_bytes([
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ]) as usize;
            offset += 4;
            if bytes.len() >= offset + source_len + 4 {
                if let Ok(s) = String::from_utf8(bytes[offset..offset + source_len].to_vec()) {
                    source_name = s;
                }
                offset += source_len;

                let line_count = u32::from_le_bytes([
                    bytes[offset],
                    bytes[offset + 1],
                    bytes[offset + 2],
                    bytes[offset + 3],
                ]) as usize;
                offset += 4;

                if bytes.len() >= offset + line_count * 8 {
                    for _ in 0..line_count {
                        let instr_off = u32::from_le_bytes([
                            bytes[offset],
                            bytes[offset + 1],
                            bytes[offset + 2],
                            bytes[offset + 3],
                        ]) as usize;
                        let line_num = u32::from_le_bytes([
                            bytes[offset + 4],
                            bytes[offset + 5],
                            bytes[offset + 6],
                            bytes[offset + 7],
                        ]);
                        lines.push((instr_off, line_num));
                        offset += 8;
                    }

                    if bytes.len() >= offset + 4 {
                        let sym_count = u32::from_le_bytes([
                            bytes[offset],
                            bytes[offset + 1],
                            bytes[offset + 2],
                            bytes[offset + 3],
                        ]) as usize;
                        offset += 4;
                        if sym_count <= 65536 {
                            for _ in 0..sym_count {
                                if bytes.len() < offset + 16 {
                                    break;
                                }
                                let fn_start_ip = u32::from_le_bytes([
                                    bytes[offset],
                                    bytes[offset + 1],
                                    bytes[offset + 2],
                                    bytes[offset + 3],
                                ]);
                                let start_offset = u32::from_le_bytes([
                                    bytes[offset + 4],
                                    bytes[offset + 5],
                                    bytes[offset + 6],
                                    bytes[offset + 7],
                                ]);
                                let end_offset = u32::from_le_bytes([
                                    bytes[offset + 8],
                                    bytes[offset + 9],
                                    bytes[offset + 10],
                                    bytes[offset + 11],
                                ]);
                                let slot =
                                    u16::from_le_bytes([bytes[offset + 12], bytes[offset + 13]]);
                                let name_len =
                                    u16::from_le_bytes([bytes[offset + 14], bytes[offset + 15]])
                                        as usize;
                                offset += 16;
                                if bytes.len() < offset + name_len {
                                    break;
                                }
                                if let Ok(name) =
                                    String::from_utf8(bytes[offset..offset + name_len].to_vec())
                                {
                                    local_symbols.push(LocalSymbol {
                                        fn_start_ip,
                                        start_offset,
                                        end_offset,
                                        slot,
                                        name,
                                    });
                                }
                                offset += name_len;
                            }
                        }

                        if bytes.len() >= offset + 4 {
                            let up_count = u32::from_le_bytes([
                                bytes[offset],
                                bytes[offset + 1],
                                bytes[offset + 2],
                                bytes[offset + 3],
                            ]) as usize;
                            offset += 4;
                            if up_count <= 65536 {
                                for _ in 0..up_count {
                                    if bytes.len() < offset + 8 {
                                        break;
                                    }
                                    let fn_start_ip = u32::from_le_bytes([
                                        bytes[offset],
                                        bytes[offset + 1],
                                        bytes[offset + 2],
                                        bytes[offset + 3],
                                    ]);
                                    let index =
                                        u16::from_le_bytes([bytes[offset + 4], bytes[offset + 5]]);
                                    let name_len =
                                        u16::from_le_bytes([bytes[offset + 6], bytes[offset + 7]])
                                            as usize;
                                    offset += 8;
                                    if bytes.len() < offset + name_len {
                                        break;
                                    }
                                    if let Ok(name) =
                                        String::from_utf8(bytes[offset..offset + name_len].to_vec())
                                    {
                                        upvalue_symbols.push(UpvalueSymbol {
                                            fn_start_ip,
                                            index,
                                            name,
                                        });
                                    }
                                    offset += name_len;
                                }
                            }
                        }
                        if bytes.len() >= offset + 4 {
                            let frame_count = u32::from_le_bytes([
                                bytes[offset],
                                bytes[offset + 1],
                                bytes[offset + 2],
                                bytes[offset + 3],
                            ]) as usize;
                            offset += 4;
                            if frame_count <= 65536 {
                                for _ in 0..frame_count {
                                    if bytes.len() < offset + 10 {
                                        break;
                                    }
                                    let start_ip = u32::from_le_bytes([
                                        bytes[offset],
                                        bytes[offset + 1],
                                        bytes[offset + 2],
                                        bytes[offset + 3],
                                    ]);
                                    let end_ip = u32::from_le_bytes([
                                        bytes[offset + 4],
                                        bytes[offset + 5],
                                        bytes[offset + 6],
                                        bytes[offset + 7],
                                    ]);
                                    let frame_size =
                                        u16::from_le_bytes([bytes[offset + 8], bytes[offset + 9]]);
                                    offset += 10;
                                    fn_frames.push(ifa_bytecode::FnFrameSpan {
                                        start_ip,
                                        end_ip,
                                        frame_size,
                                    });
                                }
                            }
                        }
                    }
                }
            }
            if bytes.len() >= offset + 5 && &bytes[offset..offset + 4] == b"IFAM" {
                offset += 4;
                let has_hash = bytes[offset];
                offset += 1;
                if has_hash == 1 && bytes.len() >= offset + 32 {
                    let mut h = [0u8; 32];
                    h.copy_from_slice(&bytes[offset..offset + 32]);
                    source_hash = Some(h);
                    offset += 32;
                }
                if bytes.len() >= offset + 2 {
                    let vlen = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]) as usize;
                    offset += 2;
                    if vlen > 0
                        && bytes.len() >= offset + vlen
                        && let Ok(v) = String::from_utf8(bytes[offset..offset + vlen].to_vec())
                    {
                        vm_version = Some(v);
                    }
                }
            }
        }

        Ok(Self {
            code,
            constants,
            strings,
            exports,
            version: header.version,
            source_name,
            lines,
            local_symbols,
            upvalue_symbols,
            entry_point: 0,
            opon_size: OponSize::from_u8(header.opon_size),
            taboos: Vec::new(),
            memo_fns: Vec::new(),
            fn_frames,
            source_hash,
            vm_version,
        })
    }

    fn write_constants<W: Write>(&self, writer: &mut W) -> std::io::Result<()> {
        for c in &self.constants {
            match c {
                IfaValue::Null => writer.write_all(&[0x00])?,
                IfaValue::Bool(b) => {
                    writer.write_all(&[0x01])?;
                    writer.write_all(&[if *b { 1 } else { 0 }])?;
                }
                IfaValue::Int(i) => {
                    writer.write_all(&[0x02])?;
                    writer.write_all(&i.to_le_bytes())?;
                }
                IfaValue::Float(f) => {
                    writer.write_all(&[0x03])?;
                    writer.write_all(&f.to_le_bytes())?;
                }
                IfaValue::Str(s) => {
                    writer.write_all(&[0x04])?;
                    let bytes = s.as_bytes();
                    writer.write_all(&(bytes.len() as u32).to_le_bytes())?;
                    writer.write_all(bytes)?;
                }
                _ => {
                    // Skip unsupported types for bytecode serialization for now
                }
            }
        }
        Ok(())
    }

    fn read_constants<R: Read>(reader: &mut R) -> Result<Vec<IfaValue>, IfaError> {
        let mut constants = Vec::new();
        // Read until EOF? No, header says specific size byte-wise, but we don't know count.
        // Wait, the format stores LENGTH in header (bytes), not count.
        // So we read until EOF of the slice provided to Cursor.

        // We need to robustly read tag then data until reader is empty.
        // Or checking stream position?

        loop {
            if constants.len() > 65536 {
                return Err(IfaError::Custom(
                    "Constant pool size exceeds limit".to_string(),
                ));
            }

            let mut tag = [0u8; 1];
            match reader.read_exact(&mut tag) {
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break, // Done
                Err(e) => return Err(IfaError::Custom(e.to_string())),
            }

            match tag[0] {
                0x00 => constants.push(IfaValue::null()),
                0x01 => {
                    let mut b = [0u8; 1];
                    reader
                        .read_exact(&mut b)
                        .map_err(|e| IfaError::Custom(e.to_string()))?;
                    constants.push(IfaValue::bool(b[0] != 0));
                }
                0x02 => {
                    let mut b = [0u8; 8];
                    reader
                        .read_exact(&mut b)
                        .map_err(|e| IfaError::Custom(e.to_string()))?;
                    constants.push(IfaValue::int(i64::from_le_bytes(b)));
                }
                0x03 => {
                    let mut b = [0u8; 8];
                    reader
                        .read_exact(&mut b)
                        .map_err(|e| IfaError::Custom(e.to_string()))?;
                    constants.push(IfaValue::float(f64::from_le_bytes(b)));
                }
                0x04 => {
                    let mut len_b = [0u8; 4];
                    reader
                        .read_exact(&mut len_b)
                        .map_err(|e| IfaError::Custom(e.to_string()))?;
                    let str_len = u32::from_le_bytes(len_b) as usize;
                    if str_len > 1_048_576 {
                        return Err(IfaError::Custom("String constant too large".to_string()));
                    }
                    let mut str_bytes = vec![0u8; str_len];
                    reader
                        .read_exact(&mut str_bytes)
                        .map_err(|e| IfaError::Custom(e.to_string()))?;
                    let s = String::from_utf8(str_bytes)
                        .map_err(|e| IfaError::Custom(e.to_string()))?;
                    constants.push(IfaValue::str(s));
                }
                _ => return Err(IfaError::Custom("Invalid constant tag".to_string())),
            }
        }
        Ok(constants)
    }

    /// Get line number for instruction at offset
    pub fn get_line(&self, offset: usize) -> Option<u32> {
        for (off, line) in self.lines.iter().rev() {
            if *off <= offset {
                return Some(*line);
            }
        }
        None
    }

    /// Snap a requested breakpoint line to the nearest executable line at or after `requested_line`.
    pub fn resolve_breakpoint_line(&self, requested_line: u32) -> Option<u32> {
        let mut best_after: Option<u32> = None;
        for &(_, line) in &self.lines {
            if line == requested_line {
                return Some(line);
            }
            if line > requested_line {
                best_after = Some(match best_after {
                    Some(prev) => prev.min(line),
                    None => line,
                });
            }
        }
        best_after
    }

    /// Return all in-scope `(slot, name)` local variables for a function (`fn_start_ip`) at `ip`.
    /// When an inner scope shadows an outer binding of the same name, the innermost binding wins.
    pub fn locals_at(&self, fn_start_ip: usize, ip: usize) -> Vec<(u16, &str)> {
        let mut active: Vec<&LocalSymbol> = self
            .local_symbols
            .iter()
            .filter(|sym| {
                sym.fn_start_ip as usize == fn_start_ip
                    && (sym.start_offset as usize) <= ip
                    && ip < (sym.end_offset as usize)
            })
            .collect();
        // Sort by start_offset then slot so later/inner declarations override shadowed outer names
        active.sort_by_key(|s| (s.start_offset, s.slot));
        let mut dedup: Vec<(u16, &str)> = Vec::with_capacity(active.len());
        for sym in active {
            if let Some(existing) = dedup.iter_mut().find(|(_, n)| *n == sym.name.as_str()) {
                existing.0 = sym.slot;
            } else {
                dedup.push((sym.slot, sym.name.as_str()));
            }
        }
        dedup.sort_by_key(|(slot, _)| *slot);
        dedup
    }

    /// Return all captured `(upvalue_index, name)` bindings for a closure at `fn_start_ip`.
    pub fn upvalues_for(&self, fn_start_ip: usize) -> Vec<(u16, &str)> {
        let mut ups: Vec<(u16, &str)> = self
            .upvalue_symbols
            .iter()
            .filter(|u| u.fn_start_ip as usize == fn_start_ip)
            .map(|u| (u.index, u.name.as_str()))
            .collect();
        ups.sort_by_key(|(idx, _)| *idx);
        ups
    }

    /// Disassemble `self.code` into a human-readable instruction listing with source lines.
    pub fn disassemble(&self) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        let _ = writeln!(
            out,
            "== {} ({} bytes) ==",
            self.source_name,
            self.code.len()
        );

        let mut ip = 0usize;
        let mut count = 0usize;
        while ip < self.code.len() {
            let line_str = match self.get_line(ip) {
                Some(l) => format!("L{:<4}", l),
                None => "     ".to_string(),
            };
            let byte = self.code[ip];
            let Some(op) = ifa_bytecode::OpCode::from_u8(byte) else {
                let _ = writeln!(out, "  {ip:04}  {line_str}  <invalid 0x{byte:02X}>");
                ip += 1;
                continue;
            };
            count += 1;
            let op_start = ip + 1;
            let operand_len = match op.operand_bytes() {
                Some(n) => n,
                None => {
                    let _ = writeln!(out, "  {ip:04}  {line_str}  {op:?} <var-len>");
                    break;
                }
            };
            if op_start + operand_len > self.code.len() {
                let _ = writeln!(out, "  {ip:04}  {line_str}  {op:?} <truncated>");
                break;
            }
            let ops = &self.code[op_start..op_start + operand_len];
            let detail = match (op, operand_len) {
                (ifa_bytecode::OpCode::PushInt, 8) => {
                    format!("{}", i64::from_le_bytes(ops.try_into().unwrap()))
                }
                (ifa_bytecode::OpCode::PushFloat, 8) => {
                    format!("{}", f64::from_le_bytes(ops.try_into().unwrap()))
                }
                (
                    ifa_bytecode::OpCode::Jump
                    | ifa_bytecode::OpCode::JumpIfTrue
                    | ifa_bytecode::OpCode::JumpIfFalse
                    | ifa_bytecode::OpCode::TryBegin
                    | ifa_bytecode::OpCode::FinallyBegin
                    | ifa_bytecode::OpCode::Ref,
                    4,
                ) => format!("-> {:04}", u32::from_le_bytes(ops.try_into().unwrap())),
                (
                    ifa_bytecode::OpCode::LoadLocal
                    | ifa_bytecode::OpCode::StoreLocal
                    | ifa_bytecode::OpCode::MoveLocal,
                    2,
                ) => format!("slot {}", u16::from_le_bytes(ops.try_into().unwrap())),
                (
                    ifa_bytecode::OpCode::PushStr
                    | ifa_bytecode::OpCode::LoadGlobal
                    | ifa_bytecode::OpCode::StoreGlobal
                    | ifa_bytecode::OpCode::MoveGlobal,
                    2,
                ) => {
                    let idx = u16::from_le_bytes(ops.try_into().unwrap()) as usize;
                    match self.strings.get(idx) {
                        Some(s) => format!("#{idx} ({s:?})"),
                        None => format!("#{idx}"),
                    }
                }
                (ifa_bytecode::OpCode::Call | ifa_bytecode::OpCode::TailCall, 1) => {
                    format!("argc={}", ops[0])
                }
                (ifa_bytecode::OpCode::CallOdu, 4) => {
                    let idx = u16::from_le_bytes([ops[1], ops[2]]) as usize;
                    let name = self.strings.get(idx).map(|s| s.as_str()).unwrap_or("?");
                    format!("dom={} {} argc={}", ops[0], name, ops[3])
                }
                (ifa_bytecode::OpCode::CallOduFast, 4) => {
                    let mid = u16::from_be_bytes([ops[1], ops[2]]);
                    format!("dom={} mid=0x{mid:04X} argc={}", ops[0], ops[3])
                }
                (ifa_bytecode::OpCode::AddLocalInt | ifa_bytecode::OpCode::SubLocalInt, 10) => {
                    let slot = u16::from_le_bytes([ops[0], ops[1]]);
                    let imm = i64::from_le_bytes(ops[2..10].try_into().unwrap());
                    format!("slot {slot}, {imm}")
                }
                (ifa_bytecode::OpCode::LtLocalIntJumpIfFalse, 14) => {
                    let slot = u16::from_le_bytes([ops[0], ops[1]]);
                    let imm = i64::from_le_bytes(ops[2..10].try_into().unwrap());
                    let target = u32::from_le_bytes(ops[10..14].try_into().unwrap());
                    format!("slot {slot}, {imm} -> {target:04}")
                }
                (_, 0) => String::new(),
                (_, 1) => format!("{}", ops[0]),
                (_, 2) => format!("{}", u16::from_le_bytes(ops.try_into().unwrap())),
                (_, 4) => format!("{}", u32::from_le_bytes(ops.try_into().unwrap())),
                (_, 8) => format!("{}", u64::from_le_bytes(ops.try_into().unwrap())),
                _ => format!("{ops:02X?}"),
            };

            if detail.is_empty() {
                let _ = writeln!(out, "  {ip:04}  {line_str}  {op:?}");
            } else {
                let _ = writeln!(out, "  {ip:04}  {line_str}  {op:?} {detail}");
            }
            ip = op_start + operand_len;
        }
        let _ = writeln!(out, "== {count} instructions ==");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ifa_bytecode::OpCode;

    #[test]
    fn test_opcode_roundtrip() {
        let opcodes = [OpCode::Add, OpCode::Sub, OpCode::Mul, OpCode::Halt];
        for op in opcodes {
            let byte = op as u8;
            assert_eq!(OpCode::from_u8(byte).unwrap(), op);
        }
    }

    #[test]
    fn test_bytecode_serialize_v2() {
        let mut bc = Bytecode::new("test.ifa");
        bc.code = vec![0x01, 0x20, 0xFF]; // PushInt, Add, Halt
        bc.add_constant(IfaValue::int(42));
        bc.add_constant(IfaValue::str("hello"));

        let bytes = bc.to_bytes();
        let decoded = Bytecode::from_bytes(&bytes).unwrap();

        assert_eq!(decoded.code, bc.code);
        assert_eq!(decoded.constants.len(), 2);

        match &decoded.constants[0] {
            IfaValue::Int(i) => assert_eq!(*i, 42),
            _ => panic!("Expected Int"),
        }
        match &decoded.constants[1] {
            IfaValue::Str(s) => assert_eq!(s.as_ref(), "hello"),
            _ => panic!("Expected Str"),
        }

        // Check legacy strings population
        assert_eq!(decoded.strings.len(), 1);
        assert_eq!(decoded.strings[0], "hello");
    }

    #[test]
    fn test_local_symbols_and_breakpoint_roundtrip() {
        let mut bc = Bytecode::new("debug_test.ifa");
        bc.code = vec![0x00; 32];
        bc.lines = vec![(0, 2), (8, 5), (16, 9)];
        bc.local_symbols = vec![
            LocalSymbol {
                fn_start_ip: 8,
                start_offset: 8,
                end_offset: 28,
                slot: 0,
                name: "x".to_string(),
            },
            LocalSymbol {
                fn_start_ip: 8,
                start_offset: 14,
                end_offset: 24,
                slot: 1,
                name: "y".to_string(),
            },
        ];

        bc.upvalue_symbols = vec![UpvalueSymbol {
            fn_start_ip: 8,
            index: 0,
            name: "captured".to_string(),
        }];

        let bytes = bc.to_bytes();
        let decoded = Bytecode::from_bytes(&bytes).unwrap();
        assert_eq!(decoded.source_name, "debug_test.ifa");
        assert_eq!(decoded.lines, bc.lines);
        assert_eq!(decoded.local_symbols, bc.local_symbols);
        assert_eq!(decoded.upvalue_symbols, bc.upvalue_symbols);
        assert_eq!(decoded.upvalues_for(8), vec![(0, "captured")]);

        // Snap comment/blank line 3 -> line 5; exact line 5 -> 5; past EOF -> None
        assert_eq!(decoded.resolve_breakpoint_line(3), Some(5));
        assert_eq!(decoded.resolve_breakpoint_line(5), Some(5));
        assert_eq!(decoded.resolve_breakpoint_line(99), None);

        assert_eq!(decoded.locals_at(8, 10), vec![(0, "x")]);
        assert_eq!(decoded.locals_at(8, 16), vec![(0, "x"), (1, "y")]);
        assert_eq!(decoded.locals_at(0, 16), Vec::<(u16, &str)>::new());
    }

    #[test]
    fn test_source_hash_and_vm_version_roundtrip() {
        let mut bc = Bytecode::new("pinned.ifa");
        bc.code = vec![0x01, 0x00];
        bc.source_hash = Some([0xAB; 32]);
        bc.vm_version = Some("1.3.1".to_string());

        let bytes = bc.to_bytes();
        let decoded = Bytecode::from_bytes(&bytes).unwrap();
        assert_eq!(decoded.source_hash, Some([0xAB; 32]));
        assert_eq!(decoded.vm_version.as_deref(), Some("1.3.1"));
    }

    #[test]
    fn test_disassemble_formats_instructions() {
        let mut bc = Bytecode::new("dis.ifa");
        bc.code.push(ifa_bytecode::OpCode::PushInt as u8);
        bc.code.extend_from_slice(&42i64.to_le_bytes());
        bc.code.push(ifa_bytecode::OpCode::Return as u8);
        bc.lines.push((0, 1));
        bc.lines.push((9, 2));

        let text = bc.disassemble();
        assert!(text.contains("PushInt 42"));
        assert!(text.contains("Return"));
        assert!(text.contains("2 instructions"));
    }
}
