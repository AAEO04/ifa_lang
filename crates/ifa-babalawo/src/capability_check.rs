//! Declared-versus-used capability checking.
//!
//! [`crate::infer`] answers *what authority does this program use?*; this
//! module compares that against `ifa.toml [capabilities]`. Any requirement the
//! declaration does not cover is `CAPABILITY_UNDECLARED`.
//!
//! The hosted tiers treat it as a warning because the runtime still fails
//! closed at the call site. The embedded tier has no runtime fallback
//! (`IFA_LANG_RUNTIME_SPEC.md:2936` — compile-time only), so the caller passes
//! [`Severity::Error`] there and the build stops.

use crate::diagnose::{Babalawo, Severity};
use crate::infer::CapabilityRequirement;
use ifa_types::capability::CapabilitySet;

/// Diagnostic code for authority the program uses but never declared.
pub const CAPABILITY_UNDECLARED: &str = "CAPABILITY_UNDECLARED";

/// Report every requirement the declaration does not cover.
///
/// Deduplicated per capability so a loop calling `Odi.ka` fifty times produces
/// one diagnostic at the first call site.
pub fn report_undeclared(
    baba: &mut Babalawo,
    requirements: &[CapabilityRequirement],
    declared: &CapabilitySet,
    filename: &str,
    severity: Severity,
) {
    let mut reported: Vec<(String, bool)> = Vec::new();

    for req in requirements {
        if declared.check(&req.capability) {
            continue;
        }

        // A capability with an unresolved target is reported once per
        // (capability, over-approximation) pair, not once per call.
        let key = req.capability.to_string();
        if reported.contains(&(key.clone(), req.over_approximated)) {
            continue;
        }
        reported.push((key, req.over_approximated));

        let message = if req.over_approximated {
            format!(
                "uses {cap} but the target cannot be resolved statically; declare a broad \
                 `{family}` entry in ifa.toml [capabilities] or pass a literal",
                cap = req.capability,
                family = req.capability.family(),
            )
        } else {
            format!(
                "requires {cap} but ifa.toml [capabilities] does not cover it; \
                 add it under `{family}`",
                cap = req.capability,
                family = req.capability.family(),
            )
        };

        baba.add_at(
            severity,
            CAPABILITY_UNDECLARED,
            &message,
            filename,
            req.span.clone(),
        );
    }
}
