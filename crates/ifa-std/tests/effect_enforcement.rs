//! Capability enforcement on effectful opcodes.
//!
//! These tests lock the fail-closed behaviour: an effectful domain with no
//! matching grant must be denied, and an unknown domain must never be allowed
//! by default.

use ifa_std::sandbox_shim::{CapabilitySet, Ofun};
use ifa_std::vm_registry::{domain, StdRegistry};
use ifa_vm::error::IfaError;
use ifa_vm::native::OduRegistry;

fn registry_with(caps: CapabilitySet) -> StdRegistry {
    let mut registry = StdRegistry::new();
    registry.set_capabilities(caps);
    registry
}

fn is_permission_denied(err: &IfaError) -> bool {
    matches!(err, IfaError::PermissionDenied(_))
}

#[test]
fn stdio_is_denied_without_grant() {
    let registry = registry_with(CapabilitySet::new());
    let err = registry
        .check_effect(domain::IROSU)
        .expect_err("Stdio must be denied by default");
    assert!(is_permission_denied(&err), "got {err:?}");
}

#[test]
fn stdio_is_allowed_with_grant() {
    let mut caps = CapabilitySet::new();
    caps.grant(Ofun::Stdio);
    assert!(registry_with(caps).check_effect(domain::IROSU).is_ok());
}

#[test]
fn import_requires_a_read_grant() {
    let denied = registry_with(CapabilitySet::new());
    assert!(denied.check_effect(domain::ODI).is_err());

    let mut caps = CapabilitySet::new();
    caps.grant(Ofun::ReadFiles {
        root: std::path::PathBuf::from("."),
    });
    assert!(
        registry_with(caps).check_effect(domain::ODI).is_ok(),
        "any read grant must satisfy the import gate"
    );
}

#[test]
fn network_requires_a_network_grant() {
    let denied = registry_with(CapabilitySet::new());
    assert!(denied.check_effect(domain::OTURA).is_err());

    let mut caps = CapabilitySet::new();
    caps.grant(Ofun::Network {
        domains: vec!["api.example.com".to_string()],
    });
    assert!(registry_with(caps).check_effect(domain::OTURA).is_ok());

    // A grant for a different capability family must not satisfy it.
    let mut caps = CapabilitySet::new();
    caps.grant(Ofun::Stdio);
    assert!(registry_with(caps).check_effect(domain::OTURA).is_err());
}

#[test]
fn internal_domains_need_no_grant() {
    let registry = registry_with(CapabilitySet::new());
    for id in [
        domain::OYEKU,
        domain::OGUNDA,
        domain::OSA,
        domain::CPU,
    ] {
        assert!(
            registry.check_effect(id).is_ok(),
            "domain {id} is VM-internal and must not need a grant"
        );
    }
}

#[test]
fn unknown_effectful_domain_is_denied() {
    // Even with every capability granted, a domain with no mapping must fail
    // closed. This is the regression lock against `_ => return Ok(())`.
    let mut caps = CapabilitySet::new();
    caps.grant(Ofun::Stdio);
    caps.grant(Ofun::Time);
    caps.grant(Ofun::Random);
    caps.grant(Ofun::Crypto);
    caps.grant(Ofun::ReadFiles {
        root: std::path::PathBuf::from("/"),
    });
    caps.grant(Ofun::Network {
        domains: vec!["*".to_string()],
    });
    let registry = registry_with(caps);

    for id in [2u8, 5, 6, 7, 10, 11, 13, 14, 15, 19, 20, 29, 99, 255] {
        assert!(
            registry.check_effect(id).is_err(),
            "domain {id} has no capability mapping and must be denied"
        );
    }
}
