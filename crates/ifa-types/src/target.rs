use crate::capability::OduGrid;
use crate::domain::OduDomain;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Target {
    /// Full desktop/server — 88 opcodes, full stdlib, OS features
    #[default]
    Native,
    /// Browser WASM — same language, but constrained sandbox
    Wasm,
    /// Tier 0 (bare-metal MCU) — no_std, no alloc, fixed stack, HAL traits
    EmbeddedTier0,
    /// Tier 1 (RTOS/IoT) — alloc + strings/JSON/storage/GPIO abstractions
    EmbeddedTier1,
    /// Custom embedded board manifest — explicit 256-bit `OduGrid` of allowed domains
    EmbeddedCustom(OduGrid),
}

impl Target {
    pub fn allows_strings(&self) -> bool {
        !matches!(self, Target::EmbeddedTier0 | Target::EmbeddedCustom(_))
    }
    pub fn allows_closures(&self) -> bool {
        matches!(self, Target::Native | Target::Wasm)
    }
    pub fn allows_collections(&self) -> bool {
        !self.is_embedded()
    }
    pub fn allows_imports(&self) -> bool {
        !self.is_embedded()
    }
    pub fn allows_odu_domains(&self) -> bool {
        matches!(self, Target::Native | Target::Wasm)
    }
    pub fn allows_exceptions(&self) -> bool {
        matches!(self, Target::Native | Target::Wasm)
    }
    pub fn allows_async(&self) -> bool {
        matches!(self, Target::Native | Target::Wasm)
    }
    pub fn is_embedded(&self) -> bool {
        matches!(
            self,
            Target::EmbeddedTier0 | Target::EmbeddedTier1 | Target::EmbeddedCustom(_)
        )
    }
    pub fn max_local_index(&self) -> u16 {
        if self.is_embedded() { 255 } else { u16::MAX }
    }
    pub fn max_int_bits(&self) -> u8 {
        if self.is_embedded() { 32 } else { 64 }
    }

    /// Return the 256-bit `OduGrid` capability manifest for this target.
    pub fn default_odu_grid(&self) -> OduGrid {
        match self {
            Target::Native | Target::Wasm => OduGrid::ALL,
            Target::EmbeddedTier0 => {
                let mut g = OduGrid::EMPTY;
                for id in [0u8, 1, 2, 4, 5, 6, 7, 10, 11, 15] {
                    g.allow_domain(id);
                }
                g
            }
            Target::EmbeddedTier1 => {
                let mut g = Target::EmbeddedTier0.default_odu_grid();
                for id in [3u8, 12, 13] {
                    g.allow_domain(id);
                }
                g
            }
            Target::EmbeddedCustom(grid) => *grid,
        }
    }

    /// Check whether `domain` is enabled in this target's Odù capability manifest.
    pub fn allows_odu_domain(&self, domain: OduDomain) -> bool {
        let grid = self.default_odu_grid();
        match domain.dispatch_id() {
            Some(id) if id < 16 => {
                let word = (id as usize) / 4;
                let shift = ((id as usize) % 4) * 16;
                ((grid.0[word] >> shift) & 0xFFFF) != 0
            }
            // Storage (dispatch_id 20) backs MMIO read32/write32 on embedded targets.
            Some(20) if self.is_embedded() => true,
            _ => self.allows_odu_domains(),
        }
    }
}
