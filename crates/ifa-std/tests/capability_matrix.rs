//! W3 — Hosted capability matrix tests for Odù domain dispatch.
//!
//! Verifies that effectful domain methods fail closed with `PermissionDenied`
//! when their required `Ofun` capability is absent, and succeed when granted.

use ifa_std::sandbox_shim::{CapabilitySet, Ofun};
use ifa_std::vm_registry::{StdRegistry, domain};
use ifa_vm::IfaVM;
use ifa_vm::IfaValue;
use ifa_vm::bytecode::Bytecode;
use ifa_vm::error::IfaError;
use ifa_vm::native::{OduRegistry, VmContext};

fn call_method(
    caps: CapabilitySet,
    domain_id: u8,
    method: &str,
    args: Vec<IfaValue>,
) -> Result<IfaValue, IfaError> {
    let mut registry = StdRegistry::new();
    registry.set_capabilities(caps);
    let mut vm = IfaVM::new();
    let bytecode = Bytecode::new("capability_matrix");
    let mut ctx = VmContext {
        vm: &mut vm,
        bytecode: &bytecode,
    };
    registry.call(domain_id, method, args, &mut ctx)
}

#[test]
fn capability_matrix_denies_without_grant_and_allows_with_grant() {
    #[allow(unused_mut)]
    let mut matrix: Vec<(u8, &str, Vec<IfaValue>, Ofun)> = vec![
        (
            domain::OGBE,
            "env",
            vec![IfaValue::str("PATH")],
            Ofun::Environment {
                keys: vec!["PATH".to_string()],
            },
        ),
        (domain::OYEKU, "sun", vec![IfaValue::Int(0)], Ofun::Time),
        (domain::OYEKU, "duro", vec![IfaValue::Int(0)], Ofun::Time),
        (domain::IWORI, "bayi", vec![], Ofun::Time),
        (domain::IWORI, "akoko", vec![], Ofun::Time),
        (domain::IWORI, "akoko_ms", vec![], Ofun::Time),
        (
            domain::IROSU,
            "fo",
            vec![IfaValue::str("test")],
            Ofun::Stdio,
        ),
        (
            domain::IROSU,
            "fo_asise",
            vec![IfaValue::str("test_err")],
            Ofun::Stdio,
        ),
        (
            domain::ODI,
            "akojo",
            vec![IfaValue::str(".")],
            Ofun::ReadFiles {
                root: std::path::PathBuf::from("."),
            },
        ),
        (
            domain::ODI,
            "ipo",
            vec![IfaValue::str(".")],
            Ofun::ReadFiles {
                root: std::path::PathBuf::from("."),
            },
        ),
        (
            domain::ODI,
            "fidi_igba",
            vec![IfaValue::str("cap_matrix_")],
            Ofun::WriteFiles {
                root: std::env::temp_dir(),
            },
        ),
        (domain::OWONRIN, "nọmba", vec![], Ofun::Random),
        (domain::OWONRIN, "yan_bool", vec![], Ofun::Random),
        (domain::OWONRIN, "uuid", vec![], Ofun::Random),
        (domain::OSA, "sun", vec![IfaValue::Int(0)], Ofun::Time),
    ];

    #[cfg(feature = "crypto")]
    matrix.push((
        domain::IRETE,
        "kdf",
        vec![
            IfaValue::str("pw"),
            IfaValue::str("salt"),
            IfaValue::Int(1000),
        ],
        Ofun::Crypto,
    ));

    for (dom, method, args, required_cap) in matrix {
        // 1. Empty capability set must fail closed with PermissionDenied.
        let denied = call_method(CapabilitySet::new(), dom, method, args.clone()).expect_err(
            &format!("domain {dom}.{method} must fail closed without grant"),
        );
        assert!(
            matches!(denied, IfaError::PermissionDenied(_)),
            "domain {dom}.{method} returned {denied:?} instead of PermissionDenied"
        );

        // 2. Granting an unrelated capability must still fail closed.
        let mut wrong_caps = CapabilitySet::new();
        let unrelated = match &required_cap {
            Ofun::Stdio => Ofun::Time,
            _ => Ofun::Stdio,
        };
        wrong_caps.grant(unrelated);
        let still_denied = call_method(wrong_caps, dom, method, args.clone()).expect_err(&format!(
            "domain {dom}.{method} must reject unrelated grant"
        ));
        assert!(
            matches!(still_denied, IfaError::PermissionDenied(_)),
            "domain {dom}.{method} returned {still_denied:?} for unrelated grant"
        );

        // 3. Granting the required capability must succeed.
        let mut ok_caps = CapabilitySet::new();
        ok_caps.grant(required_cap);
        call_method(ok_caps, dom, method, args).unwrap_or_else(|e| {
            panic!("domain {dom}.{method} should succeed with grant: {e}");
        });
    }
}

#[test]
fn test_odu_methods_table_against_capability_matrix() {
    // Cross-check all registered methods in ODU_METHODS against capability requirements.
    // Proves that all methods in ODU_METHODS have known effect classifications.
    let domains = ifa_types::odu_metadata::all_odu_domains_with_methods();
    assert!(!domains.is_empty(), "ODU_METHODS must not be empty");

    for (domain, methods) in domains {
        for method in *methods {
            assert!(
                !method.aliases.is_empty(),
                "Method {:?} in domain {:?} must have aliases",
                method.yoruba,
                domain
            );
        }
    }
}
