//! # Ọpẹlẹ Module - Divination Chain
//!
//! The Ọpẹlẹ is the divination chain used in Ifá tradition.
//! This module provides:
//! - `OpeleChain`: Append-only, tamper-evident log structure
//! - `Odu`: 256 Odu pattern representation (8-bit = 2 legs of 4 bits each)

use std::time::{SystemTime, UNIX_EPOCH};

// =============================================================================
// OPELE CHAIN - Tamper-evident append-only log
// =============================================================================

/// A single link in the Ọpẹlẹ chain
#[derive(Debug, Clone)]
pub struct ChainEntry {
    /// The data stored in this link
    pub data: String,
    /// Index in the chain
    pub index: u64,
    /// Hash of the previous entry
    prev_hash: [u8; 32],
    /// Hash of this entry (data + prev_hash + index)
    hash: [u8; 32],
    /// Timestamp when this link was cast
    pub timestamp: u64,
}

/// Ọpẹlẹ Chain - Append-only verifiable sequence
///
/// Like the divination chain, each link depends on the previous,
/// creating an unbroken sequence of truth.
#[derive(Debug)]
pub struct OpeleChain {
    entries: Vec<ChainEntry>,
    root_hash: [u8; 32],
}

impl OpeleChain {
    /// Create a new empty chain
    pub fn new() -> Self {
        OpeleChain {
            entries: Vec::new(),
            root_hash: [0u8; 32],
        }
    }

    /// Cast a new link into the chain
    /// Returns &mut Self for simple chaining: chain.cast("a").cast("b")
    pub fn cast(&mut self, data: &str) -> &mut Self {
        let index = self.entries.len() as u64;
        let prev_hash = self.root_hash;
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let hash = self.compute_hash(data, &prev_hash, index, timestamp);

        let entry = ChainEntry {
            data: data.to_string(),
            index,
            prev_hash,
            hash,
            timestamp,
        };

        self.root_hash = hash;
        self.entries.push(entry);
        self
    }

    /// Verify the chain integrity
    /// Returns true if all links hash correctly
    pub fn verify(&self) -> bool {
        let mut expected_prev = [0u8; 32];

        for entry in &self.entries {
            if entry.prev_hash != expected_prev {
                return false;
            }

            let computed =
                self.compute_hash(&entry.data, &entry.prev_hash, entry.index, entry.timestamp);

            if computed != entry.hash {
                return false;
            }

            expected_prev = entry.hash;
        }

        expected_prev == self.root_hash || self.entries.is_empty()
    }

    /// Get the root hash (Merkle root)
    pub fn root(&self) -> [u8; 32] {
        self.root_hash
    }

    /// Get the number of entries
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Check if chain is empty
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Get all entries
    pub fn entries(&self) -> &[ChainEntry] {
        &self.entries
    }

    /// Get entry by index
    pub fn get(&self, index: usize) -> Option<&ChainEntry> {
        self.entries.get(index)
    }

    /// Secure hash function using SHA-256 (via ring)
    #[cfg(feature = "crypto")]
    fn compute_hash(&self, data: &str, prev: &[u8; 32], index: u64, ts: u64) -> [u8; 32] {
        use ring::digest::{Context, SHA256};

        let mut context = Context::new(&SHA256);
        context.update(data.as_bytes());
        context.update(prev);
        context.update(&index.to_le_bytes());
        context.update(&ts.to_le_bytes());

        let digest = context.finish();
        let mut hash = [0u8; 32];
        hash.copy_from_slice(digest.as_ref());
        hash
    }

    /// Simple hash fallback (non-crypto) for WASM/Playground
    #[cfg(not(feature = "crypto"))]
    fn compute_hash(&self, data: &str, prev: &[u8; 32], index: u64, ts: u64) -> [u8; 32] {
        let mut h: u64 = 0xcbf29ce484222325;
        for b in data.as_bytes() {
            h = h.wrapping_mul(0x100000001b3) ^ (*b as u64);
        }
        for b in prev {
            h = h.wrapping_mul(0x100000001b3) ^ (*b as u64);
        }
        h = h.wrapping_mul(0x100000001b3) ^ index;
        h = h.wrapping_mul(0x100000001b3) ^ ts;

        let mut hash = [0u8; 32];
        hash[0..8].copy_from_slice(&h.to_le_bytes());
        hash
    }
}

impl Default for OpeleChain {
    fn default() -> Self {
        Self::new()
    }
}

// =============================================================================
// ODU SYSTEM - 256 Patterns
// =============================================================================

/// The 16 principal Odù (Oju Odù)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PrincipalOdu {
    Ogbe = 0,      // 1111
    Oyeku = 1,     // 0000
    Iwori = 2,     // 0110
    Odi = 3,       // 1001
    Irosu = 4,     // 1100
    Owonrin = 5,   // 0011
    Obara = 6,     // 1000
    Okanran = 7,   // 0001
    Ogunda = 8,    // 1110
    Osa = 9,       // 0111
    Ika = 10,      // 0100
    Oturupon = 11, // 0010
    Otura = 12,    // 1011
    Irete = 13,    // 1101
    Ose = 14,      // 1010
    Ofun = 15,     // 0101
}

impl PrincipalOdu {
    pub fn name(&self) -> &'static str {
        match self {
            PrincipalOdu::Ogbe => "Ogbe",
            PrincipalOdu::Oyeku => "Oyeku",
            PrincipalOdu::Iwori => "Iwori",
            PrincipalOdu::Odi => "Odi",
            PrincipalOdu::Irosu => "Irosu",
            PrincipalOdu::Owonrin => "Owonrin",
            PrincipalOdu::Obara => "Obara",
            PrincipalOdu::Okanran => "Okanran",
            PrincipalOdu::Ogunda => "Ogunda",
            PrincipalOdu::Osa => "Osa",
            PrincipalOdu::Ika => "Ika",
            PrincipalOdu::Oturupon => "Oturupon",
            PrincipalOdu::Otura => "Otura",
            PrincipalOdu::Irete => "Irete",
            PrincipalOdu::Ose => "Ose",
            PrincipalOdu::Ofun => "Ofun",
        }
    }

    pub fn binary(&self) -> &'static str {
        match self {
            PrincipalOdu::Ogbe => "1111",
            PrincipalOdu::Oyeku => "0000",
            PrincipalOdu::Iwori => "0110",
            PrincipalOdu::Odi => "1001",
            PrincipalOdu::Irosu => "1100",
            PrincipalOdu::Owonrin => "0011",
            PrincipalOdu::Obara => "1000",
            PrincipalOdu::Okanran => "0001",
            PrincipalOdu::Ogunda => "1110",
            PrincipalOdu::Osa => "0111",
            PrincipalOdu::Ika => "0100",
            PrincipalOdu::Oturupon => "0010",
            PrincipalOdu::Otura => "1011",
            PrincipalOdu::Irete => "1101",
            PrincipalOdu::Ose => "1010",
            PrincipalOdu::Ofun => "0101",
        }
    }

    pub fn from_index(i: u8) -> Self {
        match i % 16 {
            0 => PrincipalOdu::Ogbe,
            1 => PrincipalOdu::Oyeku,
            2 => PrincipalOdu::Iwori,
            3 => PrincipalOdu::Odi,
            4 => PrincipalOdu::Irosu,
            5 => PrincipalOdu::Owonrin,
            6 => PrincipalOdu::Obara,
            7 => PrincipalOdu::Okanran,
            8 => PrincipalOdu::Ogunda,
            9 => PrincipalOdu::Osa,
            10 => PrincipalOdu::Ika,
            11 => PrincipalOdu::Oturupon,
            12 => PrincipalOdu::Otura,
            13 => PrincipalOdu::Irete,
            14 => PrincipalOdu::Ose,
            _ => PrincipalOdu::Ofun,
        }
    }
}

/// Full Odu (combination of two principal Odu = 256 patterns)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Odu {
    /// Right leg (first cast)
    pub right: PrincipalOdu,
    /// Left leg (second cast)
    pub left: PrincipalOdu,
}

impl Odu {
    /// Create Odu from two legs
    pub fn new(right: PrincipalOdu, left: PrincipalOdu) -> Self {
        Odu { right, left }
    }

    /// Create from 8-bit value (0-255)
    pub fn from_byte(value: u8) -> Self {
        let right = PrincipalOdu::from_index(value & 0x0F);
        let left = PrincipalOdu::from_index((value >> 4) & 0x0F);
        Odu { right, left }
    }

    /// Convert to 8-bit value
    pub fn to_byte(&self) -> u8 {
        (self.right as u8) | ((self.left as u8) << 4)
    }

    /// Get the compound name
    pub fn name(&self) -> String {
        if self.right == self.left {
            format!("{} Meji", self.right.name())
        } else {
            format!("{} {}", self.right.name(), self.left.name())
        }
    }

    /// Check if this is a principal Odu (Meji)
    pub fn is_principal(&self) -> bool {
        self.right == self.left
    }

    /// Get the category of this Odu
    pub fn category(&self) -> OduCategory {
        if self.is_principal() {
            OduCategory::OjuOdu
        } else {
            OduCategory::OmoOdu
        }
    }
}

/// Category of an Odu pattern
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OduCategory {
    OjuOdu, // The 16 Meji (principal) — both legs equal
    OmoOdu, // The 240 derived — legs differ
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_chain_creation() {
        let mut chain = OpeleChain::new();
        assert!(chain.is_empty());

        chain.cast("First entry");
        assert_eq!(chain.len(), 1);
        assert!(chain.verify());
    }

    #[test]
    fn test_chain_integrity() {
        let mut chain = OpeleChain::new();
        chain.cast("Entry 1").cast("Entry 2").cast("Entry 3");

        assert_eq!(chain.len(), 3);
        assert!(chain.verify());
    }

    #[test]
    fn test_odu_from_byte() {
        let odu = Odu::from_byte(0);
        assert_eq!(odu.right, PrincipalOdu::Ogbe);
        assert_eq!(odu.left, PrincipalOdu::Ogbe);
        assert!(odu.is_principal());

        let odu = Odu::from_byte(0x10);
        assert_eq!(odu.right, PrincipalOdu::Ogbe);
        assert_eq!(odu.left, PrincipalOdu::Oyeku);
        assert!(!odu.is_principal());
    }

    #[test]
    fn test_odu_roundtrip() {
        for i in 0..=255u8 {
            let odu = Odu::from_byte(i);
            assert_eq!(odu.to_byte(), i);
        }
    }

    #[test]
    fn test_all_256_odu() {
        for i in 0..=255u8 {
            let odu = Odu::from_byte(i);
            let name = odu.name();
            assert!(!name.is_empty());
        }
    }
}
