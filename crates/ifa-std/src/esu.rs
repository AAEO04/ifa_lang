//! # Èṣù Middleware
//!
//! Capability enforcement layer for storage and networking domains.
//!
//! Òfún still defines the capability vocabulary; Èṣù owns the live world state
//! and enforces access at the crossroads before I/O proceeds.

use crate::sandbox_shim::{CapabilitySet, Ofun};
use ifa_vm::error::{IfaError, IfaResult};
use std::sync::{Arc, Mutex};

/// 16×16 runtime Èèwọ̀ taboo matrix keyed by `OduDomain::dispatch_id()`.
///
/// `forbidden_sources[target]` is a 16-bit bitmask of source domains that may not
/// precede a call into `target` within the same execution context.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabooMatrix(pub [u16; 16]);

impl TabooMatrix {
    /// Record a `(source_domain -> target_domain)` taboo pair (`0..16`).
    #[inline]
    pub fn add_pair(&mut self, source_domain: u8, target_domain: u8) {
        if source_domain < 16 && target_domain < 16 {
            self.0[target_domain as usize] |= 1u16 << source_domain;
        }
    }

    /// Check whether `history_mask` contains any domain forbidden before `target_domain`.
    #[inline]
    pub const fn violates(&self, history_mask: u16, target_domain: u8) -> bool {
        if target_domain < 16 {
            (history_mask & self.0[target_domain as usize]) != 0
        } else {
            false
        }
    }
}

#[derive(Clone, Default)]
pub struct Esu {
    world_state: Arc<Mutex<CapabilitySet>>,
    taboo_state: Arc<Mutex<(TabooMatrix, u16)>>,
}

impl Esu {
    pub fn new(capabilities: CapabilitySet) -> Self {
        Self {
            world_state: Arc::new(Mutex::new(capabilities)),
            taboo_state: Arc::new(Mutex::new((TabooMatrix::default(), 0))),
        }
    }

    pub fn from_world(capabilities: CapabilitySet) -> Self {
        Self::new(capabilities)
    }

    /// Fork an isolated `Esu` for a child registry/actor, preserving both
    /// `CapabilitySet` and registered `TabooMatrix` + current `history_mask`.
    pub fn fork(&self) -> Self {
        let caps = self.world_state();
        let taboo = match self.taboo_state.lock() {
            Ok(g) => *g,
            Err(poisoned) => *poisoned.into_inner(),
        };
        Self {
            world_state: Arc::new(Mutex::new(caps)),
            taboo_state: Arc::new(Mutex::new(taboo)),
        }
    }

    pub fn world_state(&self) -> CapabilitySet {
        match self.world_state.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub fn enforce_crossroads(&self, requested_cap: &Ofun, call_site: &str) -> IfaResult<()> {
        let guard = match self.world_state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };

        if guard.check(requested_cap) {
            Ok(())
        } else {
            Err(IfaError::PermissionDenied(format!(
                "Èṣù blocked '{}' at the crossroads: needs the `{}` capability",
                call_site,
                requested_cap.family()
            )))
        }
    }

    pub fn ju(&self, cap: Ofun) {
        let mut guard = match self.world_state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.revoke(&cap);
    }

    pub fn ju_match<F>(&self, f: F)
    where
        F: FnMut(&Ofun) -> bool,
    {
        let mut guard = match self.world_state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.remove_matching(f);
    }

    pub fn grant(&self, cap: Ofun) {
        let mut guard = match self.world_state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.grant(cap);
    }

    pub fn allows(&self, requested_cap: &Ofun) -> bool {
        let guard = match self.world_state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.check(requested_cap)
    }

    /// O(1) L1 Odù grid check for `(domain_id, method_id)`.
    pub fn allows_odu(&self, domain_id: u8, method_id: u8) -> bool {
        let guard = match self.world_state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.allows_odu(domain_id, method_id)
    }

    /// O(1) L1 Odù grid check for an effect-class bitmask in `domain_id`'s lane.
    pub fn allows_odu_mask(&self, domain_id: u8, required_mask: u16) -> bool {
        let guard = match self.world_state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.allows_odu_mask(domain_id, required_mask)
    }

    /// O(1) L1 Odù grid check for any method in `domain_id`.
    pub fn allows_odu_domain(&self, domain_id: u8) -> bool {
        let guard = match self.world_state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.allows_odu_domain(domain_id)
    }

    /// Check whether `(domain_id, method_id)` is not explicitly denied.
    pub fn allows_odu_method(&self, domain_id: u8, method_id: u16) -> bool {
        let guard = match self.world_state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.allows_odu_method(domain_id, method_id)
    }

    /// Attenuate the L1 Odù capability grid via bitwise AND.
    pub fn attenuate_odu(&self, mask: ifa_types::capability::OduGrid) {
        let mut guard = match self.world_state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.attenuate_odu(mask);
    }

    /// Register a runtime Èèwọ̀ taboo pair (`source_domain -> target_domain` in `0..16`).
    pub fn add_runtime_taboo(&self, source_domain: u8, target_domain: u8) {
        let mut guard = match self.taboo_state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.0.add_pair(source_domain, target_domain);
    }

    /// Enforce runtime Èèwọ̀ history mask at the crossroads and record `domain_id`.
    pub fn check_and_record_odu(&self, domain_id: u8, call_site: &str) -> IfaResult<()> {
        if domain_id >= 16 {
            return Ok(());
        }
        let mut guard = match self.taboo_state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        let (matrix, history_mask) = &mut *guard;
        if matrix.violates(*history_mask, domain_id) {
            return Err(IfaError::PermissionDenied(format!(
                "Èèwọ̀ runtime taboo blocked '{}' (domain {}) due to prior domain history {:#06x}",
                call_site, domain_id, *history_mask
            )));
        }
        *history_mask |= 1u16 << domain_id;
        Ok(())
    }

    /// True if any granted capability matches `predicate`.
    ///
    /// Used where the exact capability is not knowable at the check site
    /// (for example an import path, which is only known once resolved).
    pub fn allows_any<F>(&self, predicate: F) -> bool
    where
        F: Fn(&Ofun) -> bool,
    {
        let guard = match self.world_state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard
            .all()
            .iter()
            .any(|cap| matches!(cap, Ofun::All) || predicate(cap))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox_shim::CapabilitySet;

    #[test]
    fn test_enforce_crossroads_blocks_missing_capability() {
        let esu = Esu::new(CapabilitySet::default());

        let err = esu
            .enforce_crossroads(
                &Ofun::ReadFiles {
                    root: std::path::PathBuf::from("/tmp"),
                },
                "test",
            )
            .expect_err("missing capability should be blocked");

        assert!(matches!(err, ifa_vm::error::IfaError::PermissionDenied(_)));
    }

    #[test]
    fn test_revocation_updates_shared_world_state() {
        let mut caps = CapabilitySet::default();
        caps.grant(Ofun::WriteFiles {
            root: std::path::PathBuf::from("/tmp"),
        });

        let esu = Esu::new(caps);
        assert!(esu.allows(&Ofun::WriteFiles {
            root: std::path::PathBuf::from("/tmp"),
        }));

        esu.ju(Ofun::WriteFiles {
            root: std::path::PathBuf::from("/tmp"),
        });

        assert!(!esu.allows(&Ofun::WriteFiles {
            root: std::path::PathBuf::from("/tmp"),
        }));
    }

    #[test]
    fn test_esu_odu_grid_l1_attenuation() {
        let mut caps = CapabilitySet::default();
        caps.grant(Ofun::Stdio);
        let esu = Esu::new(caps);

        assert!(esu.allows_odu(4, 1));
        assert!(esu.allows_odu_domain(4));

        let mut mask = ifa_types::capability::OduGrid::ALL;
        mask.revoke(4, 1);
        esu.attenuate_odu(mask);

        assert!(!esu.allows_odu(4, 1));
        assert!(esu.allows_odu(4, 2));
    }

    #[test]
    fn test_esu_runtime_taboo_matrix_blocks_forbidden_pair() {
        let esu = Esu::new(CapabilitySet::default());
        // Èèwọ̀: Ose (14) -> Odi (3)
        esu.add_runtime_taboo(14, 3);

        assert!(esu.check_and_record_odu(14, "Ose.ya").is_ok());
        let err = esu
            .check_and_record_odu(3, "Odi.si")
            .expect_err("Odi after Ose must violate runtime taboo");
        assert!(matches!(err, ifa_vm::error::IfaError::PermissionDenied(_)));
    }

    #[test]
    fn test_allows_any_with_ofun_all() {
        let mut caps = CapabilitySet::default();
        caps.grant_all();
        let esu = Esu::new(caps);

        assert!(esu.allows_any(|cap| matches!(cap, Ofun::Network { .. })));
    }
}
