//! Comprehensive tests for ifa-babalawo wisdom system
//!
//! Tests the Babalawo static analysis components:
//! - Wisdom lookup
//! - Taboo enforcement (Èèwọ̀)
//! - Resource lifecycle (Ìwà)

use ifa_babalawo::*;

mod wisdom_lookup_tests {
    use super::*;

    #[test]
    fn test_odu_wisdom_exists() {
        // Verify we can look up wisdom for major Odù
        assert!(ODU_WISDOM.contains_key("OGBE"));
        assert!(ODU_WISDOM.contains_key("OYEKU"));
        assert!(ODU_WISDOM.contains_key("IWORI"));
    }

    #[test]
    fn test_error_mapping() {
        // Verify common errors map to Odù
        assert_eq!(ERROR_TO_ODU.get("UNINITIALIZED"), Some(&"OGBE"));
        assert_eq!(ERROR_TO_ODU.get("DIVISION_BY_ZERO"), Some(&"OTURUPON"));

        // Verify mapped Odù exists in wisdom DB
        let odu = ERROR_TO_ODU.get("UNINITIALIZED").unwrap();
        let wisdom = ODU_WISDOM.get(odu).unwrap();
        assert!(!wisdom.proverbs.is_empty());
        assert!(!wisdom.advice.is_empty());
    }
}

mod taboo_tests {
    use super::*;

    #[test]
    fn test_taboo_enforcer_creation() {
        let enforcer = TabooEnforcer::new();
        assert!(enforcer.is_clean());
    }

    #[test]
    fn test_wildcard_taboo() {
        let mut enforcer = TabooEnforcer::new();
        // Block all network calls (Otura)
        enforcer.add_wildcard_taboo("otura");

        let allowed = enforcer.check_call("ose", "otura", 1, 1);
        assert!(!allowed);
        assert!(!enforcer.is_clean());

        // Output should mention violation
        let violations = enforcer.get_violations();
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].callee, "otura");
    }

    #[test]
    fn test_specific_taboo() {
        let mut enforcer = TabooEnforcer::new();
        // UI (ose) cannot call Database (odi)
        enforcer.add_taboo("ose", "UI", "odi", "", false);

        enforcer.set_context("UI");
        let allowed = enforcer.check_call("ose", "odi", 1, 1);
        assert!(!allowed);

        // But Backend can (different context)
        enforcer.set_context("Backend");
        // We need a fresh check or just inspect the return
        let allowed_backend = enforcer.check_call("backend", "odi", 2, 1);
        assert!(allowed_backend);
    }
}

mod iwa_tests {
    use super::*;

    #[test]
    fn test_resource_lifecycle() {
        let mut engine = IwaEngine::new(true);

        // Open a file (Odi.si)
        engine.open_resource("Odi", "si", 10, 1);
        assert!(!engine.is_balanced());

        // Check unstructured debt
        let debt = engine.unclosed_resources();
        assert_eq!(debt.len(), 1);
        assert_eq!(debt[0].required, "odi.pa");

        // Close the file (Odi.pa)
        let closed = engine.close_resource("Odi", "pa");
        assert!(closed);
        assert!(engine.is_balanced());
    }

    #[test]
    fn test_unbalanced_resource() {
        let mut engine = IwaEngine::new(true);
        engine.open_resource("Otura", "so", 1, 1); // Connect

        assert!(!engine.check_balance());
        // Verify it complains (implicit via check_balance return false)
    }

    #[test]
    fn test_auto_close_resources() {
        let mut engine = IwaEngine::new(true);
        // "ogbe.bi" is in AUTO_CLOSE list
        engine.open_resource("ogbe", "bi", 1, 1);

        // Should be considered balanced because it auto-closes
        assert!(engine.is_balanced());
    }

    #[test]
    fn test_end_to_end_taboo_directive_fires() {
        let source = r#"
taboo: Ose -> Odi;
ese draw() {
    Ose.clear();
    Odi.si("secret.txt");
}
"#;
        let program = ifa_parser::parse(source).expect("parse failed");
        let baba = check_program(&program, "taboo_test.ifa");
        assert!(
            baba.diagnostics
                .iter()
                .any(|d| d.error.code == "TABOO_VIOLATION"),
            "expected TABOO_VIOLATION diagnostic, got: {:?}",
            baba.diagnostics
                .iter()
                .map(|d| &d.error.code)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn test_ire_ibi_non_exhaustive_match_is_error() {
        let source = r#"
ayanmo res = ire(10);
yàn (res) {
    Ire(v) => {
        Irosu.fo(v);
    }
}
"#;
        let program = ifa_parser::parse(source).expect("parse failed");
        let baba = check_program(&program, "match_err.ifa");
        assert!(
            baba.has_errors()
                && baba.diagnostics.iter().any(
                    |d| d.severity == Severity::Error && d.error.code == "NON_EXHAUSTIVE_MATCH"
                ),
            "expected error-level NON_EXHAUSTIVE_MATCH diagnostic, got: {:?}",
            baba.diagnostics
                .iter()
                .map(|d| (&d.severity, &d.error.code))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn test_enum_non_exhaustive_match_is_error() {
        let source = r#"
iru Color { Red, Green, Blue }
ayanmo c = Color.Red;
yàn (c) {
    Color.Red => { Irosu.fo("red"); }
}
"#;
        let program = ifa_parser::parse(source).expect("parse failed");
        let baba = check_program(&program, "enum_match_err.ifa");
        assert!(
            baba.has_errors()
                && baba.diagnostics.iter().any(
                    |d| d.severity == Severity::Error && d.error.code == "NON_EXHAUSTIVE_MATCH"
                ),
            "expected error-level NON_EXHAUSTIVE_MATCH for enum, got: {:?}",
            baba.diagnostics
                .iter()
                .map(|d| (&d.severity, &d.error.code))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn test_ire_ibi_arm_var_does_not_leak() {
        let source = r#"
ayanmo res = ire(10);
yàn (res) {
    Ire(v) => {
        Irosu.fo(v);
    }
    Ibi(e) => {
        Irosu.fo(e);
    }
}
Irosu.fo(v);
"#;
        let program = ifa_parser::parse(source).expect("parse failed");
        let baba = check_program(&program, "match_leak.ifa");
        assert!(
            baba.diagnostics
                .iter()
                .any(|d| d.error.code == "UNDEFINED_VARIABLE" && d.error.message.contains("v")),
            "expected UNDEFINED_VARIABLE for leaked arm binding 'v', got: {:?}",
            baba.diagnostics
                .iter()
                .map(|d| (&d.error.code, &d.error.message))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn test_diagnostic_required_mitigation_and_iranti_pure_rule() {
        let source = r#"
iranti ese bad_memo(x) {
    Irosu.fo(x);
    pada x;
}
"#;
        let program = ifa_parser::parse(source).expect("parse failed");
        let mut baba = check_program(&program, "iranti_err.ifa");
        assert!(
            baba.diagnostics
                .iter()
                .any(|d| d.error.code == "EFFECT_VIOLATION"),
            "expected EFFECT_VIOLATION for effectful iranti function, got: {:?}",
            baba.diagnostics
                .iter()
                .map(|d| &d.error.code)
                .collect::<Vec<_>>()
        );

        assert_eq!(
            Mitigation::for_code("TABOO_VIOLATION"),
            Some(Mitigation::HumanApproval)
        );
        assert_eq!(
            Mitigation::for_code("UNCLOSED_RESOURCE"),
            Some(Mitigation::SnapshotFirst)
        );
        assert_eq!(
            Mitigation::for_code("NON_EXHAUSTIVE_MATCH"),
            Some(Mitigation::BudgetCap)
        );
        baba.error("TABOO_VIOLATION", "taboo", "f.ifa", 1, 1);
        assert!(
            baba.format_json()
                .contains("\"required_mitigation\": \"HumanApproval\"")
        );
    }
}
