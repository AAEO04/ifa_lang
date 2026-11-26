//! Declared-versus-used capability checking.
//!
//! These lock the two halves of W2: the inference pass sees every effectful
//! call (including nested bodies), and the comparison reports exactly the
//! requirements the manifest does not cover.

use ifa_babalawo::capability_check::CAPABILITY_UNDECLARED;
use ifa_babalawo::{Babalawo, CapabilityRequirement, Severity, infer_requirements, report_undeclared};
use ifa_parser::parse;
use ifa_types::capability::{CapabilitySet, Ofun};

fn requirements(src: &str) -> Vec<CapabilityRequirement> {
    let program = parse(src).unwrap_or_else(|e| panic!("parse failed for {src:?}: {e}"));
    infer_requirements(&program)
}

fn has(reqs: &[CapabilityRequirement], expected: &Ofun) -> bool {
    reqs.iter().any(|r| &r.capability == expected)
}

fn read(root: &str) -> Ofun {
    Ofun::ReadFiles {
        root: root.into(),
    }
}

fn write(root: &str) -> Ofun {
    Ofun::WriteFiles {
        root: root.into(),
    }
}

#[test]
fn odi_read_methods_require_read() {
    for src in [
        r#"Odi.ka("data.txt");"#,
        r#"Odi.ka_bytes("data.txt");"#,
        r#"Odi.ka_ila("data.txt");"#,
        r#"Odi.read("data.txt");"#,
        r#"Odi.wa("data.txt");"#,
        r#"Odi.exists("data.txt");"#,
        r#"Odi.ls("src");"#,
        r#"Odi.size("data.txt");"#,
    ] {
        let reqs = requirements(src);
        assert!(
            reqs.iter()
                .any(|r| r.capability.family() == "read" && !r.over_approximated),
            "{src} should need a literal read grant, got {reqs:?}"
        );
    }
}

#[test]
fn odi_write_methods_require_write() {
    for src in [
        r#"Odi.ko("out.txt", "hi");"#,
        r#"Odi.fi("out.txt", "hi");"#,
        r#"Odi.write("out.txt", "hi");"#,
        r#"Odi.pa_faili("out.txt");"#,
        r#"Odi.seda_apoti("build");"#,
    ] {
        let reqs = requirements(src);
        assert!(
            reqs.iter()
                .any(|r| r.capability.family() == "write" && !r.over_approximated),
            "{src} should need a literal write grant, got {reqs:?}"
        );
    }
}

#[test]
fn odi_in_memory_database_needs_nothing() {
    let reqs = requirements("Odi.so_db_iranti();");
    assert!(reqs.is_empty(), "in-memory DB needs no authority: {reqs:?}");
}

#[test]
fn odi_sqlite_needs_both_read_and_write() {
    let reqs = requirements(r#"Odi.so_db("app.db");"#);
    assert!(has(&reqs, &read("app.db")), "got {reqs:?}");
    assert!(has(&reqs, &write("app.db")), "got {reqs:?}");
}

#[test]
fn local_import_requires_read() {
    let reqs = requirements("iba helper;");
    assert_eq!(reqs.len(), 1, "got {reqs:?}");
    assert_eq!(reqs[0].capability.family(), "read");
}

#[test]
fn std_import_needs_nothing() {
    let reqs = requirements("iba std.otura;");
    assert!(reqs.is_empty(), "built-in domains are not files: {reqs:?}");
}

#[test]
fn otura_requires_the_host_not_the_url() {
    let reqs = requirements(r#"Otura.gba("https://api.example.com/v1/items");"#);
    assert!(
        has(
            &reqs,
            &Ofun::Network {
                domains: vec!["api.example.com".into()]
            }
        ),
        "got {reqs:?}"
    );
}

#[test]
fn otura_runtime_wildcard_methods_are_over_approximated() {
    let reqs = requirements("Otura.de(addr);");
    let network = reqs
        .iter()
        .find(|r| r.capability.family() == "network")
        .expect("network requirement");
    assert!(network.over_approximated, "got {network:?}");
}

#[test]
fn ogunda_collection_helpers_do_not_require_exec() {
    let reqs = requirements("Ogunda.da(1, 2, 3);");
    assert!(
        !reqs.iter().any(|r| r.capability.family() == "exec"),
        "collection helpers are pure: {reqs:?}"
    );
}

#[test]
fn ogunda_spawn_requires_exec() {
    let reqs = requirements(r#"Ogunda.sise("git", ["status"]);"#);
    assert!(
        has(
            &reqs,
            &Ofun::Execute {
                programs: vec!["git".into()]
            }
        ),
        "got {reqs:?}"
    );
}

#[test]
fn irete_requires_crypto() {
    let reqs = requirements(r#"Irete.sha256("x");"#);
    assert!(has(&reqs, &Ofun::Crypto), "got {reqs:?}");
}

#[test]
fn irosu_requires_stdio() {
    let reqs = requirements(r#"Irosu.fo("hi");"#);
    assert!(has(&reqs, &Ofun::Stdio), "got {reqs:?}");
}

#[test]
fn dynamic_path_is_reported_as_over_approximated() {
    let reqs = requirements("Odi.ka(path);");
    let read_req = reqs
        .iter()
        .find(|r| r.capability.family() == "read")
        .expect("read requirement");
    assert!(read_req.over_approximated, "got {read_req:?}");
}

#[test]
fn traversal_reaches_function_bodies() {
    let reqs = requirements(
        r#"
        fi ese load(path) {
            Odi.ka(path);
            pada 1;
        }
        "#,
    );
    assert!(
        reqs.iter().any(|r| r.capability.family() == "read"),
        "a read inside a function body must be found: {reqs:?}"
    );
}

#[test]
fn declared_root_covers_a_literal_path() {
    let mut declared = CapabilitySet::new();
    declared.grant(read("."));

    let mut baba = Babalawo::new();
    report_undeclared(
        &mut baba,
        &requirements(r#"Odi.ka("data.txt");"#),
        &declared,
        "test.ifa",
        Severity::Warning,
    );

    assert!(
        baba.diagnostics.is_empty(),
        "a `.` root covers data.txt: {:?}",
        baba.diagnostics
    );
}

#[test]
fn undeclared_read_is_reported() {
    let mut baba = Babalawo::new();
    report_undeclared(
        &mut baba,
        &requirements(r#"Odi.ka("data.txt");"#),
        &CapabilitySet::new(),
        "test.ifa",
        Severity::Warning,
    );

    assert_eq!(baba.diagnostics.len(), 1, "got {:?}", baba.diagnostics);
    let diagnostic = &baba.diagnostics[0];
    assert_eq!(diagnostic.error.code, CAPABILITY_UNDECLARED);
    assert_eq!(diagnostic.severity, Severity::Warning);
    assert!(
        diagnostic.error.message.contains("read"),
        "message should name the family: {}",
        diagnostic.error.message
    );
}

#[test]
fn embedded_severity_is_error() {
    let mut baba = Babalawo::new();
    report_undeclared(
        &mut baba,
        &requirements(r#"Odi.ka("data.txt");"#),
        &CapabilitySet::new(),
        "test.ifa",
        Severity::Error,
    );

    assert!(baba.has_errors(), "embedded must fail the build");
    assert_eq!(baba.diagnostics[0].severity, Severity::Error);
}

#[test]
fn repeated_calls_are_reported_once() {
    let mut baba = Babalawo::new();
    report_undeclared(
        &mut baba,
        &requirements(
            r#"
            Odi.ka("data.txt");
            Odi.ka("data.txt");
            Odi.ka("data.txt");
            "#,
        ),
        &CapabilitySet::new(),
        "test.ifa",
        Severity::Warning,
    );

    assert_eq!(
        baba.diagnostics.len(),
        1,
        "one diagnostic per capability, got {:?}",
        baba.diagnostics
    );
}

#[test]
fn declaration_for_another_family_does_not_satisfy() {
    let mut declared = CapabilitySet::new();
    declared.grant(Ofun::Stdio);
    declared.grant(Ofun::Time);

    let mut baba = Babalawo::new();
    report_undeclared(
        &mut baba,
        &requirements(r#"Odi.ka("data.txt");"#),
        &declared,
        "test.ifa",
        Severity::Warning,
    );

    assert_eq!(
        baba.diagnostics.len(),
        1,
        "stdio/time do not cover filesystem reads"
    );
}
