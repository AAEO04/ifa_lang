//! # Ọ̀gbè Domain (1111)
//!
//! The Initiator - System and Lifecycle
//!
//! CLI arguments, environment, and program initialization.

use crate::impl_odu_domain;
use std::env;

use crate::sandbox_shim::{CapabilitySet, Ofun};

/// Ọ̀gbè - The Initiator (System/Lifecycle)
#[derive(Default)]
pub struct Ogbe {
    capabilities: CapabilitySet,
}

impl_odu_domain!(Ogbe, "Ọ̀gbè", "1111", "The Initiator - System/Lifecycle");

impl Ogbe {
    pub fn new(capabilities: CapabilitySet) -> Self {
        Ogbe { capabilities }
    }

    /// Check env capability
    fn check_env(&self, key: &str) -> bool {
        self.capabilities.check(&Ofun::Environment {
            keys: vec![key.to_string()],
        })
    }

    /// Get CLI arguments (àwọn ohun)
    pub fn awon_ohun(&self) -> Vec<String> {
        env::args().collect()
    }

    /// Get environment variable (àyíká)
    pub fn ayika(&self, key: &str) -> Option<String> {
        if !self.check_env(key) {
            return None;
        }
        env::var(key).ok()
    }

    /// Get current working directory (ojú ọ̀nà)
    pub fn oju_ona(&self) -> Option<String> {
        env::current_dir()
            .ok()
            .and_then(|p| p.to_str().map(String::from))
    }

    /// Get OS name
    pub fn eto(&self) -> &'static str {
        env::consts::OS
    }

    /// Get architecture
    pub fn apere(&self) -> &'static str {
        env::consts::ARCH
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ogbe() {
        let ogbe = Ogbe::default();
        assert!(!ogbe.eto().is_empty());
        assert!(!ogbe.apere().is_empty());
    }
}
