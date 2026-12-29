//! # Ìwà Engine - Resource Lifecycle Validation
//!
//! Ensures every opening action has a corresponding closing action.
//! "The Babalawo at the Gate" - ported from legacy/src/validator.py

use once_cell::sync::Lazy;
use std::collections::HashMap;

/// Lifecycle rules: opener -> closer
/// Resources that are opened must be closed
pub static LIFECYCLE_RULES: Lazy<HashMap<&'static str, Option<&'static str>>> = Lazy::new(|| {
    let mut m = HashMap::new();

    // File I/O (Òdí)
    m.insert("odi.si", Some("odi.pa")); // Open -> Close
    m.insert("odi.open", Some("odi.close"));
    m.insert("odi.ko", None); // Write is auto-closing

    // Network (Òtúrá)
    m.insert("otura.de", Some("otura.pa")); // Bind -> Close
    m.insert("otura.so", Some("otura.pa")); // Connect -> Close
    m.insert("otura.si_san", Some("otura.pa")); // Stream -> Close
    m.insert("otura.open_stream", Some("otura.close"));

    // Buffers (Ìká)
    m.insert("ika.apoti_baiti", Some("ika.pa_apoti_baiti"));
    m.insert("ika.buf", Some("ika.buf_close"));

    // Memory (Ògúndá/Ìrẹtẹ̀)
    m.insert("ogunda.ge", Some("irete.tu")); // Alloc -> Free
    m.insert("ogunda.da", Some("irete.tu")); // Create -> Free

    // Objects (Òfún)
    m.insert("ofun.da", Some("ofun.pa")); // Create -> Delete

    // System (Ogbè/Ọ̀yẹ̀kú)
    m.insert("ogbe.bi", Some("oyeku.duro")); // Init -> Halt
    m.insert("ogbe.bere", Some("oyeku.duro")); // Start -> Stop

    // Graphics (no close needed)
    m.insert("ose.nu", None);

    // Loops
    m.insert("iwori.yipo", Some("iwori.pada")); // Loop -> Return

    // Ẹbọ-aware (Sacrifice blocks)
    m.insert("ebo.begin", Some("ebo.sacrifice"));
    m.insert("ase.begin", Some("ase.end"));

    m
});

/// Resources that auto-close at program end
pub static AUTO_CLOSE: &[&str] = &["ogbe.bi", "ogbe.bere"];

/// A resource debt - something opened that needs closing
#[derive(Debug, Clone, PartialEq)]
pub struct ResourceDebt {
    pub var_name: Option<String>,
    pub opener: String,
    pub required: String,
    pub line: usize,
    pub column: usize,
}

/// Access mode for a buffer view in `ailewu`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    ReadView,
    WriteView,
    DeviceInFlight,
}

/// Active view obligation on a mapped, SIMD, or GPU buffer
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewDebt {
    pub view_var: Option<String>,
    pub buffer_var: String,
    pub mode: ViewMode,
    pub line: usize,
    pub column: usize,
    pub epoch_depth: usize,
}

/// The Ìwà Engine - ensures resource lifecycle balance and buffer-view aliasing
#[derive(Debug, Clone)]
pub struct IwaEngine {
    pub strict_mode: bool,
    /// Resource lifecycle debts (open -> close)
    pub debt_ledger: Vec<ResourceDebt>,
    /// Active buffer views (`ReadView` / `WriteView` / `DeviceInFlight`)
    pub view_ledger: Vec<ViewDebt>,
    pub closed_vars: std::collections::HashSet<String>,
    pub aliased_vars: std::collections::HashSet<String>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl Default for IwaEngine {
    fn default() -> Self {
        Self::new(true)
    }
}

impl IwaEngine {
    pub fn new(strict_mode: bool) -> Self {
        Self {
            strict_mode,
            debt_ledger: Vec::new(),
            view_ledger: Vec::new(),
            closed_vars: std::collections::HashSet::new(),
            aliased_vars: std::collections::HashSet::new(),
            errors: Vec::new(),
            warnings: Vec::new(),
        }
    }

    /// Acquire a view (`ReadView`, `WriteView`, or `DeviceInFlight`) on `buffer_var`.
    pub fn acquire_view(
        &mut self,
        view_var: Option<String>,
        buffer_var: &str,
        mode: ViewMode,
        line: usize,
        column: usize,
        epoch_depth: usize,
    ) -> Result<(), String> {
        for existing in self
            .view_ledger
            .iter()
            .filter(|v| v.buffer_var == buffer_var)
        {
            match (existing.mode, mode) {
                (ViewMode::ReadView, ViewMode::ReadView) => {}
                (ViewMode::DeviceInFlight, _) | (_, ViewMode::DeviceInFlight) => {
                    return Err(format!(
                        "Buffer '{}' has an in-flight device/GPU view (from line {})",
                        buffer_var, existing.line
                    ));
                }
                _ => {
                    return Err(format!(
                        "Buffer '{}' already has an active {:?} at line {}, cannot acquire {:?}",
                        buffer_var, existing.mode, existing.line, mode
                    ));
                }
            }
        }

        self.view_ledger.push(ViewDebt {
            view_var,
            buffer_var: buffer_var.to_string(),
            mode,
            line,
            column,
            epoch_depth,
        });
        Ok(())
    }

    /// Release a view by view variable name or buffer name.
    pub fn release_view(&mut self, name: &str) -> bool {
        let before = self.view_ledger.len();
        self.view_ledger
            .retain(|v| v.view_var.as_deref() != Some(name) && v.buffer_var != name);
        self.view_ledger.len() < before
    }

    /// Release all `DeviceInFlight` views (e.g. on `Gpu.sync()`).
    pub fn release_device_views(&mut self) {
        self.view_ledger
            .retain(|v| v.mode != ViewMode::DeviceInFlight);
    }

    /// Release any views acquired at an epoch depth deeper than `max_depth`.
    pub fn release_views_above_epoch(&mut self, max_depth: usize) {
        self.view_ledger.retain(|v| v.epoch_depth <= max_depth);
    }

    /// Check whether `name` is an active view variable.
    pub fn is_active_view(&self, name: &str) -> bool {
        self.view_ledger
            .iter()
            .any(|v| v.view_var.as_deref() == Some(name))
    }

    /// Check whether any views are currently held (e.g. across a yield/await).
    pub fn has_active_views(&self) -> bool {
        !self.view_ledger.is_empty()
    }

    /// Check if a host read or write to `buffer_var` conflicts with an active view.
    pub fn check_buffer_access(&self, buffer_var: &str, is_write: bool) -> Result<(), String> {
        for existing in self
            .view_ledger
            .iter()
            .filter(|v| v.buffer_var == buffer_var)
        {
            match existing.mode {
                ViewMode::DeviceInFlight => {
                    return Err(format!(
                        "Cannot access buffer '{}' while GPU/device kernel is in flight (line {}) before Gpu.sync()",
                        buffer_var, existing.line
                    ));
                }
                ViewMode::WriteView => {
                    return Err(format!(
                        "Cannot access buffer '{}' while exclusive WriteView is active (line {})",
                        buffer_var, existing.line
                    ));
                }
                ViewMode::ReadView if is_write => {
                    return Err(format!(
                        "Cannot mutate buffer '{}' while ReadView is active (line {})",
                        buffer_var, existing.line
                    ));
                }
                ViewMode::ReadView => {}
            }
        }
        Ok(())
    }

    /// Resolve (forgive) a debt if the resource has been moved out of the current scope
    pub fn resolve_debt_by_move(&mut self, var_name: &str) {
        self.debt_ledger
            .retain(|d| d.var_name.as_deref() != Some(var_name));
    }

    pub fn snapshot(&self) -> Self {
        self.clone()
    }

    pub fn apply(&mut self, other: &Self) {
        self.debt_ledger = other.debt_ledger.clone();
        self.view_ledger = other.view_ledger.clone();
        self.errors.extend(other.errors.clone());
        self.warnings.extend(other.warnings.clone());
    }

    pub fn merge_branches(then_engine: &Self, else_engine: &Self) -> Self {
        let mut merged = then_engine.clone();

        // Merge debts: if a resource is opened in one branch but not another, it's a mismatch.
        // For simplicity, we keep the union of debts so it forces closure, but we could add a MaybeOpened state.
        for debt in &else_engine.debt_ledger {
            if !merged.debt_ledger.contains(debt) {
                merged.debt_ledger.push(debt.clone());
            }
        }

        for view in &else_engine.view_ledger {
            if !merged.view_ledger.contains(view) {
                merged.view_ledger.push(view.clone());
            }
        }

        merged.errors.extend(else_engine.errors.clone());
        merged.warnings.extend(else_engine.warnings.clone());

        merged
    }

    /// Normalize Yoruba text to ASCII for matching
    pub fn normalize(text: &str) -> String {
        text.to_lowercase()
            .replace('ọ', "o")
            .replace('ẹ', "e")
            .replace('ṣ', "s")
            .replace(['à', 'á', 'â'], "a")
            .replace(['è', 'é', 'ê'], "e")
            .replace(['ì', 'í', 'î'], "i")
            .replace(['ò', 'ó', 'ô'], "o")
            .replace(['ù', 'ú', 'û'], "u")
    }

    /// Record opening a resource
    pub fn open_resource(&mut self, domain: &str, method: &str, line: usize, col: usize) {
        let key = format!("{}.{}", Self::normalize(domain), Self::normalize(method));

        if let Some(Some(closer)) = LIFECYCLE_RULES.get(key.as_str()) {
            self.debt_ledger.push(ResourceDebt {
                var_name: None,
                opener: key,
                required: closer.to_string(),
                line,
                column: col,
            });
        }
    }

    /// Record an Odù call driven directly by `odu_metadata::method_resource_mode_by_id`.
    pub fn record_odu_call(
        &mut self,
        domain_id: u8,
        method_id: u16,
        domain: &str,
        method: &str,
        line: usize,
        col: usize,
    ) {
        use ifa_types::odu_metadata::{ResourceMode, method_resource_mode_by_id};
        match method_resource_mode_by_id(domain_id, method_id) {
            ResourceMode::Produce => self.open_resource(domain, method, line, col),
            ResourceMode::Consume => {
                let _ = self.close_resource(domain, method);
            }
            ResourceMode::Use | ResourceMode::Value => {}
        }
    }

    /// Record closing a resource
    pub fn close_resource(&mut self, domain: &str, method: &str) -> bool {
        let key = format!("{}.{}", Self::normalize(domain), Self::normalize(method));

        // Find and remove matching debt
        if let Some(pos) = self.debt_ledger.iter().position(|d| d.required == key) {
            self.debt_ledger.remove(pos);
            true
        } else {
            false
        }
    }

    /// Check for unclosed resources
    pub fn check_balance(&mut self) -> bool {
        // Remove auto-close items
        self.debt_ledger
            .retain(|d| !AUTO_CLOSE.contains(&d.opener.as_str()));

        if self.debt_ledger.is_empty() {
            true
        } else {
            for debt in &self.debt_ledger {
                self.errors.push(format!(
                    "Resource '{}' opened at line {} was never closed (needs '{}')",
                    debt.opener, debt.line, debt.required
                ));
            }
            false
        }
    }

    /// Get unclosed resources
    pub fn unclosed_resources(&self) -> &[ResourceDebt] {
        &self.debt_ledger
    }

    /// Check if balanced
    pub fn is_balanced(&self) -> bool {
        self.debt_ledger
            .iter()
            .filter(|d| !AUTO_CLOSE.contains(&d.opener.as_str()))
            .count()
            == 0
    }

    /// Record that local variable `var` was explicitly closed at `line`.
    pub fn mark_var_closed(&mut self, var: &str, _line: usize) {
        self.errors.retain(|_| true); // keep existing diagnostics
        if !self.closed_vars.contains(var) {
            self.closed_vars.insert(var.to_string());
        }
    }

    /// Record that local variable `var` escaped into a dynamic container/closure
    /// (unknown aliasing; runtime enforcement remains authoritative).
    pub fn mark_var_aliased(&mut self, var: &str) {
        self.aliased_vars.insert(var.to_string());
    }

    /// Conservative local check for use-after-close on `var`.
    /// Returns `false` and records a definite error if `var` was closed and not aliased.
    pub fn check_var_use(&mut self, var: &str, op: &str, line: usize) -> bool {
        if self.closed_vars.contains(var) && !self.aliased_vars.contains(var) {
            self.errors.push(format!(
                "Definite use-after-close: '{var}' used in '{op}' at line {line} after being closed"
            ));
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_file_lifecycle() {
        let mut engine = IwaEngine::new(true);

        // Open file
        engine.open_resource("Odi", "si", 10, 1);
        assert_eq!(engine.debt_ledger.len(), 1);

        // Close file
        engine.close_resource("Odi", "pa");
        assert!(engine.is_balanced());
    }

    #[test]
    fn test_unclosed_file() {
        let mut engine = IwaEngine::new(true);

        engine.open_resource("Odi", "si", 10, 1);
        assert!(!engine.check_balance());
        assert!(!engine.errors.is_empty());
    }

    #[test]
    fn test_network_lifecycle() {
        let mut engine = IwaEngine::new(true);

        engine.open_resource("Otura", "de", 5, 1);
        engine.close_resource("Otura", "pa");

        assert!(engine.is_balanced());
    }

    #[test]
    fn test_view_debt_read_write_and_gpu_sync() {
        let mut engine = IwaEngine::new(true);

        // Multiple ReadViews allowed
        assert!(
            engine
                .acquire_view(Some("r1".into()), "buf", ViewMode::ReadView, 1, 1, 0)
                .is_ok()
        );
        assert!(
            engine
                .acquire_view(Some("r2".into()), "buf", ViewMode::ReadView, 2, 1, 0)
                .is_ok()
        );
        assert!(engine.check_buffer_access("buf", false).is_ok());
        assert!(engine.check_buffer_access("buf", true).is_err());

        // WriteView conflicts with active ReadView
        assert!(
            engine
                .acquire_view(Some("w".into()), "buf", ViewMode::WriteView, 3, 1, 0)
                .is_err()
        );

        // Releasing both ReadViews clears conflict
        assert!(engine.release_view("r1"));
        assert!(engine.release_view("r2"));
        assert!(
            engine
                .acquire_view(None, "buf", ViewMode::DeviceInFlight, 4, 1, 0)
                .is_ok()
        );
        assert!(engine.check_buffer_access("buf", false).is_err());

        engine.release_device_views();
        assert!(engine.check_buffer_access("buf", true).is_ok());
    }
}
