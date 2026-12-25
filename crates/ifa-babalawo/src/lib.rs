//! # Ifá-Lang Babalawo
//!
//! The Babalawo (Priest) - Compile-time error checker with proverb-based messages.
//! Ported from legacy/src/errors.py

#![forbid(unsafe_code)]

pub mod capability_check;
mod checks;
mod diagnose;
pub mod effects;
mod history;
pub mod infer;
mod inference;
mod iwa;
mod metadata;
mod movement;
mod scope;
mod taboo;
pub mod taint;
mod target_check;
mod wisdom;

pub use capability_check::{CAPABILITY_UNDECLARED, report_undeclared};
pub use checks::{
    BabalawoConfig, LintContext, analyze_program, check_program, check_program_with_config,
};
pub use diagnose::{
    Babalawo, Diagnostic, LintError, Mitigation, RuleDoc, RuleExplanation, Severity, all_rule_docs,
    explain_rule,
};
pub use history::{StateHistoryBuffer, StateSnapshot};
pub use infer::{
    CapabilityRequirement, infer_capabilities, infer_capabilities_in, infer_requirements,
    infer_requirements_in,
};
pub use inference::infer_expression_type;
pub use iwa::{IwaEngine, LIFECYCLE_RULES, ResourceDebt};
pub use metadata::{
    OduMethodDescriptor, domain_has_method, list_methods_for_domain, validate_odu_call,
};
pub use movement::{MoveCheckResult, MoveState, MoveTracker};
pub use scope::{Scope, ScopeChain, VarInfo};
pub use taboo::{Taboo, TabooEnforcer, TabooViolation};
pub use wisdom::{ERROR_TO_ODU, ODU_WISDOM, OduWisdom};

// Re-export Odu from core for tests
pub use ifa_types::OduDomain as Odu;
